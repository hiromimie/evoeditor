//! v0.6.7 で足す Git の残りの操作 (04 §10.7.9、ADR-0086)。
//!
//! reflog、worktree、bisect、パッチの作成と適用、部分的な clone と sparse checkout。

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::ops::{NO_EDITOR, SEP, all_text, classify, text};
use super::{Error, Git, LogCommit, LogLine, Operation, Result, join, os_path, tail};

/// 作業ツリー (`git worktree`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    /// フォルダ
    pub path: PathBuf,
    /// ブランチ (切り離した HEAD なら `None`)
    pub branch: Option<String>,
    /// HEAD の短いハッシュ
    pub hash: String,
    /// 元の作業ツリーか (消せない)
    pub main: bool,
    /// 今の作業ツリーか
    pub current: bool,
    /// ロックしているか
    pub locked: bool,
    /// フォルダがなくなっているか (`worktree prune` で片付く)
    pub missing: bool,
}

/// 二分探索のコミットの印。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BisectMark {
    /// 良い
    Good,
    /// 悪い
    Bad,
    /// 飛ばす
    Skip,
}

/// 二分探索でまだ残っているコミット。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BisectCommit {
    /// コミット
    pub commit: LogCommit,
    /// 付いている印 (`Bad` か `Skip`)
    pub mark: Option<BisectMark>,
    /// 今取り出しているか
    pub current: bool,
}

/// 二分探索の状態 (`git bisect`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bisect {
    /// 良い版と悪い版の両方が決まっているか
    pub ready: bool,
    /// 原因の候補 (悪い版を含む。新しい順に [`BISECT_MAX`] 件まで)
    pub commits: Vec<BisectCommit>,
    /// 候補の数
    pub total: usize,
    /// あと何回ほど試すか
    pub steps: u32,
    /// 原因のコミット (見つかったとき)
    pub found: Option<LogCommit>,
    /// 残りが飛ばしたコミットだけで、これ以上は絞れないか
    pub only_skipped: bool,
}

/// 二分探索の候補を読む数。
pub const BISECT_MAX: usize = 500;

/// パッチにする手元の変更。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchSource {
    /// ステージした変更
    Staged,
    /// ステージしていない変更
    Unstaged,
    /// 両方 (HEAD との差)
    Both,
}

/// パッチのファイルの中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchInfo {
    /// メールの形 (`format-patch` で作ったもの。コミットとして当てられる) か
    pub mail: bool,
    /// コミットの数 (メールの形のとき)
    pub commits: usize,
    /// 変えるファイル (リポジトリの中の相対)
    pub files: Vec<String>,
}

/// clone のやり方 (部分的な clone)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloneMode {
    /// 全部
    Full,
    /// ファイルの中身は必要になったときに取る (`--filter=blob:none`)
    Blobless,
    /// さらに、最初は一番上のファイルだけを取り出す (`--sparse`)
    Sparse,
}

/// sparse checkout の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sparse {
    /// HEAD にあるフォルダ (リポジトリの中の相対。区切りは `/`。名前の順)
    pub dirs: Vec<String>,
    /// 取り出しているフォルダ (sparse checkout でなければ `None`)
    pub chosen: Option<Vec<String>>,
    /// フォルダ単位でない (パターンで決めている) か
    pub patterns: bool,
}

/// `.git` の下に置く、パッチを作る途中のフォルダ。
const PATCH_TMP: &str = "evoeditor-patches";

/// パス (リポジトリの中の相対) が、選んだフォルダで取り出される範囲か (cone の決まり)。
/// 選んだフォルダの下の全部と、その上のフォルダにじかに置いたファイルが入る。
pub fn in_cone(rel: &str, chosen: &[String]) -> bool {
    let Some((dir, _)) = rel.trim_end_matches('/').rsplit_once('/') else {
        return true;
    };
    chosen.iter().any(|c| {
        dir == c
            || dir
                .strip_prefix(c.as_str())
                .is_some_and(|r| r.starts_with('/'))
            || c.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
    })
}

/// git が `"..."` で囲んだパスを戻す (`core.quotePath=false` で出したもの)。
fn unquote(s: &str) -> String {
    let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return s.to_string();
    };
    let mut out = Vec::new();
    let mut it = inner.bytes().peekable();
    while let Some(b) = it.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match it.next() {
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(d @ b'0'..=b'7') => {
                let mut n = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(x @ b'0'..=b'7') = it.peek().copied() {
                        n = n * 8 + u32::from(x - b'0');
                        it.next();
                    }
                }
                out.push(n as u8);
            }
            Some(c) => out.push(c),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// パッチの形を調べる。返すのは、メールの形か、コミットの数、改行の CR を残すか。
///
/// `git am` は行末の CR を取り除く。CRLF のファイルを変えるパッチでは残さないと当たらない。
/// 見出しの行が LF のまま (メールで改行が変わっていない) なら、CR は本文の一部とみなして残す。
fn patch_shape(data: &[u8]) -> (bool, usize, bool) {
    let from_line = |l: &[u8]| {
        l.strip_prefix(b"From ")
            .is_some_and(|r| r.len() > 40 && r[..40].iter().all(u8::is_ascii_hexdigit))
    };
    let mut commits = 0;
    let (mut from, mut subject, mut in_head) = (false, false, true);
    let mut keep_cr = true;
    for (i, l) in data.split(|b| *b == b'\n').enumerate() {
        let bare = l.strip_suffix(b"\r").unwrap_or(l);
        if from_line(l) {
            commits += 1;
        }
        if in_head {
            if i == 0 && l.ends_with(b"\r") {
                keep_cr = false;
            }
            if bare.is_empty() {
                in_head = false;
            }
            let lower = bare.to_ascii_lowercase();
            from |= lower.starts_with(b"from: ");
            subject |= lower.starts_with(b"subject: ");
        }
    }
    let mail = commits > 0 || (from && subject);
    (mail, commits.max(usize::from(mail)), keep_cr)
}

fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => Error::Exists(path.display().to_string()),
            _ => Error::Other(e.to_string()),
        })?;
    f.write_all(data).map_err(|e| Error::Other(e.to_string()))
}

impl Git {
    /// git の版がこれ以上か。
    fn at_least(&self, v: (u32, u32)) -> bool {
        super::parse_version(self.version()).is_some_and(|x| x >= v)
    }

    // ---- reflog ----

    /// HEAD の動いた記録 (新しい順に `limit` 件まで)。`refs` に `HEAD@{n}`、`date` に動いた時刻。
    pub fn reflog(&self, workdir: &Path, limit: usize) -> Result<Vec<LogLine>> {
        if !self.has_head(workdir)? {
            return Ok(Vec::new());
        }
        let fmt = format!("--format=%H{SEP}%gd{SEP}%gs");
        let n = format!("-n{limit}");
        // `--date` を渡すと、`%gd` は番号の代わりに動いた時刻になる
        let out = self.run_ok(
            workdir,
            &[
                "log",
                "-g",
                "--date=format:%Y-%m-%d %H:%M",
                &fmt,
                &n,
                "HEAD",
                "--",
            ],
        )?;
        Ok(text(&out)
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.splitn(3, SEP).collect();
                (f.len() == 3).then_some(f)
            })
            .enumerate()
            .map(|(i, f)| LogLine {
                graph: String::new(),
                commit: Some(LogCommit {
                    hash: f[0].to_string(),
                    author: String::new(),
                    date: f[1]
                        .split_once("@{")
                        .map_or("", |(_, d)| d.trim_end_matches('}'))
                        .to_string(),
                    refs: format!("HEAD@{{{i}}}"),
                    subject: f[2].to_string(),
                }),
            })
            .collect())
    }

    // ---- worktree ----

    /// 作業ツリーの一覧 (元の作業ツリーが先頭)。
    pub fn worktrees(&self, workdir: &Path) -> Result<Vec<Worktree>> {
        let out = self.run_ok(workdir, &["worktree", "list", "--porcelain"])?;
        let mut v = parse_worktrees(&text(&out));
        let here = std::fs::canonicalize(workdir).ok();
        for w in &mut v {
            w.missing = !w.path.exists();
            w.current = here.is_some() && std::fs::canonicalize(&w.path).ok() == here;
        }
        Ok(v)
    }

    /// 作業ツリーを足す。`branch` が手元にあればそれを、remote にだけあれば追跡するブランチを
    /// 作って、どちらにもなければ `start` (なければ HEAD) から作って取り出す。`branch` が空なら
    /// `start` を切り離した HEAD で取り出す。
    pub fn worktree_add(
        &self,
        workdir: &Path,
        path: &Path,
        branch: &str,
        start: Option<&str>,
    ) -> Result<String> {
        let p = path.to_string_lossy().into_owned();
        if branch.is_empty() {
            return self.run_op(
                workdir,
                &[
                    "worktree",
                    "add",
                    "--detach",
                    "--",
                    &p,
                    start.unwrap_or("HEAD"),
                ],
            );
        }
        let local = format!("refs/heads/{branch}");
        if self
            .run(workdir, &["rev-parse", "-q", "--verify", &local])?
            .ok()
        {
            return self.run_op(workdir, &["worktree", "add", "--", &p, branch]);
        }
        let remote = match start {
            Some(_) => None,
            None => self
                .branches(workdir)?
                .into_iter()
                .find(|b| {
                    b.remote.as_ref().is_some_and(|r| {
                        b.name.strip_prefix(r.as_str()) == Some(&format!("/{branch}"))
                    })
                })
                .map(|b| b.name),
        };
        let mut args = vec!["worktree", "add", "-b", branch];
        if remote.is_some() {
            args.push("--track");
        }
        args.extend(["--", &p, remote.as_deref().or(start).unwrap_or("HEAD")]);
        self.run_op(workdir, &args)
    }

    /// 作業ツリーを消す。コミットしていない変更や未追跡のファイルがあれば `WorktreeDirty`
    /// (git に無理に消させない。ADR-0075)。
    pub fn worktree_remove(&self, workdir: &Path, path: &Path) -> Result<String> {
        let p = path.to_string_lossy().into_owned();
        // 変更があるかは git の文でなく状態で見る (文は言語で変わるため)
        if path.exists()
            && self
                .status(path)
                .is_ok_and(|s| !s.staged.is_empty() || !s.unstaged.is_empty())
        {
            return Err(Error::WorktreeDirty);
        }
        self.run_op(workdir, &["worktree", "remove", "--", &p])
    }

    /// フォルダのなくなった作業ツリーの記録を片付ける。
    pub fn worktree_prune(&self, workdir: &Path) -> Result<String> {
        self.run_op(workdir, &["worktree", "prune", "-v"])
    }

    /// 作業ツリーをロックする、外す (ロックすると消えず、片付けられない)。
    pub fn worktree_lock(&self, workdir: &Path, path: &Path, lock: bool) -> Result<String> {
        let p = path.to_string_lossy().into_owned();
        let verb = if lock { "lock" } else { "unlock" };
        self.run_op(workdir, &["worktree", verb, "--", &p])
    }

    // ---- bisect ----

    /// 二分探索の「悪い」「良い」の言葉 (外で `--term-old` などを決めていることがある)。
    fn bisect_terms(git_dir: &Path) -> (String, String) {
        let s = std::fs::read_to_string(git_dir.join("BISECT_TERMS")).unwrap_or_default();
        let mut it = s.lines().map(|l| l.trim().to_string());
        let or = |v: Option<String>, d: &str| v.filter(|s| !s.is_empty()).unwrap_or(d.into());
        (or(it.next(), "bad"), or(it.next(), "good"))
    }

    /// 二分探索の状態。探していなければ `None`。
    pub fn bisect(&self, workdir: &Path, git_dir: &Path) -> Result<Option<Bisect>> {
        if !git_dir.join("BISECT_LOG").exists() {
            return Ok(None);
        }
        let (bad_term, good_term) = Self::bisect_terms(git_dir);
        let out = self.run_ok(
            workdir,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/bisect",
            ],
        )?;
        let mut bad = None;
        let mut good = Vec::new();
        let mut skip = HashSet::new();
        for l in text(&out).lines() {
            let Some((name, hash)) = l.split_once(' ') else {
                continue;
            };
            let name = name.strip_prefix("refs/bisect/").unwrap_or(name);
            if name == bad_term {
                bad = Some(hash.to_string());
            } else if name.starts_with(&format!("{good_term}-")) {
                good.push(hash.to_string());
            } else if name.starts_with("skip-") {
                skip.insert(hash.to_string());
            }
        }
        let mut b = Bisect {
            ready: false,
            commits: Vec::new(),
            total: 0,
            steps: 0,
            found: None,
            only_skipped: false,
        };
        let (Some(bad), false) = (bad, good.is_empty()) else {
            return Ok(Some(b));
        };
        b.ready = true;
        let head = self.run_ok(workdir, &["rev-parse", "HEAD"])?;
        let head = text(&head).trim().to_string();
        let mut range = vec![bad.as_str(), "--not"];
        range.extend(good.iter().map(String::as_str));
        // 残りの数と回数は、git の文でなく配管のコマンドで読む
        let mut args = vec!["rev-list", "--bisect-vars"];
        args.extend(&range);
        let vars = self.run_ok(workdir, &args)?;
        for l in text(&vars).lines() {
            let num = |v: &str| v.trim_matches('\'').parse::<usize>().unwrap_or(0);
            match l.split_once('=') {
                Some(("bisect_all", v)) => b.total = num(v),
                Some(("bisect_steps", v)) => b.steps = num(v) as u32,
                _ => {}
            }
        }
        let fmt = format!("--format=%H{SEP}%an{SEP}%ad{SEP}%D{SEP}%s");
        let n = format!("-n{BISECT_MAX}");
        let mut args = vec!["log", &fmt, "--date=format:%Y-%m-%d %H:%M", &n];
        args.extend(&range);
        args.push("--");
        let out = self.run_ok(workdir, &args)?;
        for l in text(&out).lines() {
            let f: Vec<&str> = l.splitn(5, SEP).collect();
            if f.len() < 5 {
                continue;
            }
            b.commits.push(BisectCommit {
                mark: if f[0] == bad {
                    Some(BisectMark::Bad)
                } else if skip.contains(f[0]) {
                    Some(BisectMark::Skip)
                } else {
                    None
                },
                current: f[0] == head,
                commit: LogCommit {
                    hash: f[0].to_string(),
                    author: f[1].to_string(),
                    date: f[2].to_string(),
                    refs: f[3].to_string(),
                    subject: f[4].to_string(),
                },
            });
        }
        if b.total == 1 {
            b.found = b.commits.first().map(|c| c.commit.clone());
        } else {
            b.only_skipped =
                b.total == b.commits.len() && b.commits.iter().all(|c| c.mark.is_some());
        }
        Ok(Some(b))
    }

    /// 二分探索を始める。
    pub fn bisect_start(
        &self,
        workdir: &Path,
        git_dir: &Path,
        bad: &str,
        good: &str,
    ) -> Result<Option<Bisect>> {
        // `bisect start` は知らない版をファイルの名前とみなして始めてしまうので、先に確かめる
        for r in [bad, good] {
            if !self.rev_exists(workdir, r) {
                return Err(Error::NoRevision(r.to_string()));
            }
        }
        // 良い版の方が新しければ (または同じなら) 逆
        if self
            .run(
                workdir,
                &["merge-base", "--is-ancestor", "--end-of-options", bad, good],
            )?
            .ok()
        {
            return Err(Error::BisectOrder);
        }
        self.run_op(workdir, &["bisect", "start", bad, good, "--"])?;
        self.bisect(workdir, git_dir)
    }

    /// 今取り出しているコミットに印を付けて、次のコミットを取り出す。
    pub fn bisect_mark(
        &self,
        workdir: &Path,
        git_dir: &Path,
        mark: BisectMark,
    ) -> Result<Option<Bisect>> {
        let (bad, good) = Self::bisect_terms(git_dir);
        let verb = match mark {
            BisectMark::Good => good.as_str(),
            BisectMark::Bad => bad.as_str(),
            BisectMark::Skip => "skip",
        };
        let r = self.run_op(workdir, &["bisect", verb]);
        let st = self.bisect(workdir, git_dir)?;
        match r {
            Ok(_) => Ok(st),
            // 残りが飛ばしたコミットだけのとき、git は失敗で終わる
            Err(_)
                if st
                    .as_ref()
                    .is_some_and(|b| b.only_skipped || b.found.is_some()) =>
            {
                Ok(st)
            }
            Err(e) => Err(e),
        }
    }

    /// 二分探索をやめて、始める前の場所に戻る。
    pub fn bisect_reset(&self, workdir: &Path) -> Result<String> {
        self.run_op(workdir, &["bisect", "reset"])
    }

    // ---- パッチ ----

    /// コミットをパッチのファイルにする (`range` は1つの版か `A..B`)。`dir` に同じ名前の
    /// ファイルがあれば何も書かない。返すのは作ったファイル (マージのコミットだけなら空)。
    pub fn format_patch(
        &self,
        workdir: &Path,
        git_dir: &Path,
        range: &str,
        dir: &Path,
    ) -> Result<Vec<PathBuf>> {
        let io = |e: std::io::Error| Error::Other(e.to_string());
        let tmp = git_dir.join(PATCH_TMP);
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(io)?;
        let r = self.format_patch_into(workdir, range, &tmp, dir);
        let _ = std::fs::remove_dir_all(&tmp);
        r
    }

    fn format_patch_into(
        &self,
        workdir: &Path,
        range: &str,
        tmp: &Path,
        dir: &Path,
    ) -> Result<Vec<PathBuf>> {
        let io = |e: std::io::Error| Error::Other(e.to_string());
        let t = tmp.to_string_lossy().into_owned();
        let mut args = vec![
            "format-patch",
            "-q",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "-o",
            &t,
        ];
        if !range.contains("..") {
            args.push("-1");
        }
        args.extend(["--end-of-options", range]);
        self.run_op(workdir, &args)?;
        let mut names: Vec<OsString> = std::fs::read_dir(tmp)
            .map_err(io)?
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .collect();
        names.sort();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        std::fs::create_dir_all(dir).map_err(io)?;
        if let Some(n) = names.iter().find(|n| dir.join(n).exists()) {
            return Err(Error::Exists(dir.join(n).display().to_string()));
        }
        let mut out = Vec::new();
        for n in names {
            let to = dir.join(&n);
            write_new(&to, &std::fs::read(tmp.join(&n)).map_err(io)?)?;
            out.push(to);
        }
        Ok(out)
    }

    /// 手元の変更を1つのパッチのファイルにする。変更がなければ書かずに偽を返す。
    /// もうあるファイルには書かない。未追跡のファイルは入らない。
    pub fn diff_patch(&self, workdir: &Path, source: PatchSource, file: &Path) -> Result<bool> {
        let mut args = vec![
            "diff",
            "--binary",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ];
        match source {
            PatchSource::Staged => args.push("--cached"),
            PatchSource::Unstaged => {}
            PatchSource::Both => args.push("HEAD"),
        }
        args.push("--");
        let out = self.run_ok(workdir, &args)?;
        if out.stdout.is_empty() {
            return Ok(false);
        }
        write_new(file, &out.stdout)?;
        Ok(true)
    }

    /// パッチのファイルを調べる (当てない)。パッチとして読めなければ失敗。
    pub fn patch_info(&self, workdir: &Path, file: &Path) -> Result<PatchInfo> {
        let data = std::fs::read(file).map_err(|e| Error::Other(e.to_string()))?;
        let (mail, commits, _) = patch_shape(&data);
        let p = file.to_string_lossy().into_owned();
        let out = self.run_ok(workdir, &["apply", "--numstat", "-z", "--", &p])?;
        let mut files: Vec<String> = out
            .stdout
            .split(|b| *b == 0)
            .filter_map(|r| {
                let s = String::from_utf8_lossy(r);
                let name = s.splitn(3, '\t').nth(2)?.to_string();
                (!name.is_empty()).then_some(name)
            })
            .collect();
        files.dedup();
        Ok(PatchInfo {
            mail,
            commits,
            files,
        })
    }

    /// パッチの変更だけを作業ツリーに当てる。当たらなければ何も変えずに `PatchFailed`。
    /// `three_way` なら3方向で当て、合わない所は競合として残す (当てた変更はステージされる)。
    pub fn patch_apply(&self, workdir: &Path, file: &Path, three_way: bool) -> Result<String> {
        let p = file.to_string_lossy().into_owned();
        let mut args = vec!["apply"];
        if three_way {
            args.push("--3way");
        }
        args.extend(["--", &p]);
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let out = self.run_raw(Some(workdir), &args, None, NO_EDITOR, None)?;
        if out.ok() {
            return Ok(tail(&all_text(&out), 20));
        }
        if three_way
            && self
                .status(workdir)?
                .unstaged
                .iter()
                .any(|c| c.kind == super::ChangeKind::Conflicted)
        {
            return Err(Error::Conflicts);
        }
        match classify(&out) {
            Error::Failed(s) => Err(Error::PatchFailed(s)),
            e => Err(e),
        }
    }

    /// メールの形のパッチをコミットとして当てる (`git am --3way`)。競合なら `Conflicts`、
    /// 競合にもできずに止まったら `PatchStopped`。
    pub fn patch_am(&self, workdir: &Path, git_dir: &Path, file: &Path) -> Result<String> {
        // ステージした変更があると、git は途中の状態を残して断る
        if !self.status(workdir)?.staged.is_empty() {
            return Err(Error::HasStaged);
        }
        if !self.run(workdir, &["var", "GIT_COMMITTER_IDENT"])?.ok() {
            return Err(Error::NoIdentity);
        }
        let data = std::fs::read(file).map_err(|e| Error::Other(e.to_string()))?;
        let p = file.to_string_lossy().into_owned();
        let mut args = vec!["am", "--3way"];
        args.push(if patch_shape(&data).2 {
            "--keep-cr"
        } else {
            "--no-keep-cr"
        });
        args.extend(["--", &p]);
        self.am_result(git_dir, self.run_op(workdir, &args))
    }

    /// `am` の失敗を、止まったままか (続ける、やめるが要る) で分ける。
    pub(super) fn am_result(&self, git_dir: &Path, r: Result<String>) -> Result<String> {
        match r {
            Err(Error::Failed(s))
                if matches!(Self::operation(git_dir), Some(Operation::Am(..))) =>
            {
                Err(Error::PatchStopped(s))
            }
            r => r,
        }
    }

    // ---- 部分的な clone と sparse checkout ----

    /// 部分的に clone する (`Full` なら普通の clone)。
    pub fn clone_with(
        &self,
        parent: &Path,
        url: &str,
        name: &str,
        mode: CloneMode,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<PathBuf> {
        if super::url_has_secret(url) {
            return Err(Error::Other("URL contains a password".into()));
        }
        let mut args = vec!["clone", "--progress"];
        if mode != CloneMode::Full {
            args.push("--filter=blob:none");
        }
        if mode == CloneMode::Sparse {
            args.push("--sparse");
        }
        args.extend(["--", url, name]);
        self.run_remote(parent, &args, progress, cancel)?;
        Ok(parent.join(name))
    }

    /// 部分的な clone か (足りない中身を、git が必要なときに remote から取る)。
    pub fn is_partial(common_dir: &Path) -> bool {
        std::fs::read_to_string(common_dir.join("config")).is_ok_and(|s| {
            let s = s.to_ascii_lowercase();
            s.contains("promisor") || s.contains("partialclone")
        })
    }

    /// sparse checkout の状態と、HEAD にあるフォルダ。
    pub fn sparse(&self, workdir: &Path) -> Result<Sparse> {
        let mut dirs = Vec::new();
        if self.has_head(workdir)? {
            let out = self.run_ok(workdir, &["ls-tree", "-r", "-d", "-z", "HEAD"])?;
            for r in out.stdout.split(|b| *b == 0) {
                let s = String::from_utf8_lossy(r);
                // サブモジュール (`commit`) は選べない
                if let Some((meta, name)) = s.split_once('\t')
                    && meta.split(' ').nth(1) == Some("tree")
                {
                    dirs.push(name.to_string());
                }
            }
        }
        dirs.sort();
        let on = |k: &str| self.config_get(workdir, k).as_deref() == Some("true");
        if !on("core.sparseCheckout") {
            return Ok(Sparse {
                dirs,
                chosen: None,
                patterns: false,
            });
        }
        let patterns = !on("core.sparseCheckoutCone");
        let out = self.run_ok(
            workdir,
            &["-c", "core.quotePath=false", "sparse-checkout", "list"],
        )?;
        let chosen = text(&out).lines().map(unquote).collect();
        Ok(Sparse {
            dirs,
            chosen: Some(chosen),
            patterns,
        })
    }

    /// 選んだフォルダだけにしたとき、取り出す範囲の外になる「無視されたファイル」。
    /// git は、外したフォルダに無視されたファイルしか残らないと、フォルダごと消すことがある。
    pub fn sparse_ignored(&self, workdir: &Path, chosen: &[String]) -> Result<Vec<PathBuf>> {
        let out = self.run_ok(
            workdir,
            &[
                "ls-files",
                "--others",
                "--ignored",
                "--exclude-standard",
                "--directory",
                "-z",
            ],
        )?;
        Ok(out
            .stdout
            .split(|b| *b == 0)
            .filter(|r| !r.is_empty())
            .filter(|r| !in_cone(&String::from_utf8_lossy(r), chosen))
            .map(|r| join(workdir, r.strip_suffix(b"/").unwrap_or(r)))
            .collect())
    }

    /// 取り出すフォルダを決める (空なら一番上のファイルだけ)。
    pub fn sparse_set(&self, workdir: &Path, chosen: &[String]) -> Result<String> {
        let mut args = vec!["sparse-checkout", "set"];
        if self.at_least((2, 35)) {
            args.push("--cone");
        } else {
            // 古い git の `set` は、cone にするかを先に `init` で決める
            self.run_op(workdir, &["sparse-checkout", "init", "--cone"])?;
        }
        args.push("--stdin");
        let mut input = String::new();
        for c in chosen {
            if c.contains('\n') {
                return Err(Error::Other(format!("cannot use this folder name: {c:?}")));
            }
            // 引用符で始まる名前は、git が引用の形とみなさないように囲む
            if c.starts_with('"') {
                input.push_str(&format!("{:?}", c));
            } else {
                input.push_str(c);
            }
            input.push('\n');
        }
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let out = self.run_raw(
            Some(workdir),
            &args,
            Some(input.as_bytes()),
            NO_EDITOR,
            None,
        )?;
        if !out.ok() {
            return Err(classify(&out));
        }
        Ok(tail(&all_text(&out), 20))
    }

    /// 全部のファイルを取り出す形に戻す。
    pub fn sparse_disable(&self, workdir: &Path) -> Result<String> {
        self.run_op(workdir, &["sparse-checkout", "disable"])
    }
}

/// `git worktree list --porcelain` の出力を読む。
fn parse_worktrees(s: &str) -> Vec<Worktree> {
    let mut v: Vec<Worktree> = Vec::new();
    for l in s.lines() {
        if let Some(p) = l.strip_prefix("worktree ") {
            v.push(Worktree {
                path: os_path(p),
                branch: None,
                hash: String::new(),
                main: v.is_empty(),
                current: false,
                locked: false,
                missing: false,
            });
            continue;
        }
        let Some(w) = v.last_mut() else {
            continue;
        };
        if let Some(h) = l.strip_prefix("HEAD ") {
            w.hash = h.chars().take(7).collect();
        } else if let Some(b) = l.strip_prefix("branch ") {
            w.branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_string());
        } else if l == "locked" || l.starts_with("locked ") {
            w.locked = true;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cone() {
        let c = vec!["a/x".to_string(), "b".to_string()];
        assert!(in_cone("root.txt", &c));
        assert!(in_cone("target/", &c));
        assert!(in_cone("a/file", &c));
        assert!(in_cone("a/x/y/file", &c));
        assert!(in_cone("b/.env", &c));
        assert!(!in_cone("a/y/file", &c));
        assert!(!in_cone("a/xx/file", &c));
        assert!(!in_cone("bb/node_modules/", &c));
        assert!(!in_cone("c/file", &[]));
    }

    #[test]
    fn quoted_names() {
        assert_eq!(unquote("日本語"), "日本語");
        assert_eq!(unquote(r#""a\"b\\c""#), "a\"b\\c");
        assert_eq!(unquote(r#""\346\227\245""#), "日");
    }

    #[test]
    fn patch_shapes() {
        let h = "a".repeat(40);
        let mail = format!(
            "From {h} Mon Sep 17 00:00:00 2001\nFrom: T <t@e>\nSubject: [PATCH] x\n\n---\n+a\r\n"
        );
        assert_eq!(patch_shape(mail.as_bytes()), (true, 1, true));
        // 全部の行が CRLF になったメール
        let crlf = mail.replace("\r\n", "\n").replace('\n', "\r\n");
        assert_eq!(patch_shape(crlf.as_bytes()), (true, 1, false));
        let two = format!("{mail}{mail}");
        assert_eq!(patch_shape(two.as_bytes()).1, 2);
        let diff = b"diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(patch_shape(diff), (false, 0, true));
        // 見出しの後の本文にある From: は見出しでない
        assert!(!patch_shape(b"hello\n\nFrom: a\nSubject: b\n").0);
    }

    #[test]
    fn worktree_list() {
        let v = parse_worktrees(
            "worktree /r/a\nHEAD 1234567890\nbranch refs/heads/main\n\nworktree /r/b c\nHEAD abcdef0123\ndetached\nlocked why\n\n",
        );
        assert_eq!(v.len(), 2);
        assert!(v[0].main && !v[1].main);
        assert_eq!(v[0].branch.as_deref(), Some("main"));
        assert_eq!(v[1].hash, "abcdef0");
        assert_eq!(v[1].branch, None);
        assert!(v[1].locked);
    }
}

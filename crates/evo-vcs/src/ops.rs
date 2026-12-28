//! v0.6 で足す Git の操作 (04 §10.7、ADR-0074〜ADR-0076)。
//!
//! どれも `GIT_EDITOR=:` を渡し、git にエディタを開かせない (ADR-0075)。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::{Error, Git, Output, Result, join, rela};

/// git にエディタを開かせない環境 (ADR-0075)。
pub(super) const NO_EDITOR: &[(&str, &str)] = &[("GIT_EDITOR", ":"), ("GIT_MERGE_AUTOEDIT", "no")];

/// 止まっている操作 (04 §10.7.1)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// マージ
    Merge,
    /// rebase (今の番号、全体の数。分からなければ 0)
    Rebase(u32, u32),
    /// cherry-pick
    CherryPick,
    /// revert
    Revert,
    /// パッチの適用 (`git am`。今の番号、全体の数。v0.6.7)
    Am(u32, u32),
    /// 二分探索 (v0.6.7)
    Bisect,
}

/// ブランチ (04 §10.7.2)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// 名前 (remote のブランチは `origin/main` の形)
    pub name: String,
    /// remote のブランチなら remote の名前
    pub remote: Option<String>,
    /// 今のブランチか
    pub current: bool,
    /// upstream (`origin/main`)
    pub upstream: Option<String>,
    /// upstream より進んでいる数と遅れている数
    pub ahead_behind: Option<(u32, u32)>,
    /// 最後のコミットの時刻 (`2026-12-20 16:00`)
    pub date: String,
    /// 最後のコミットの件名
    pub subject: String,
}

/// stash の1つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    /// 名前 (`stash@{0}`)
    pub name: String,
    /// 時刻
    pub date: String,
    /// メッセージ
    pub message: String,
}

/// コミットの中身 (04 §10.7.2)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    /// ハッシュ
    pub hash: String,
    /// 作者 (`名前 <メール>`)
    pub author: String,
    /// 時刻
    pub date: String,
    /// 親のハッシュ
    pub parents: Vec<String>,
    /// メッセージ
    pub message: String,
    /// 変更したファイル (種類の1文字、絶対パス)
    pub files: Vec<(char, PathBuf)>,
}

/// pull のやり方 (04 §10.7.2)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullMode {
    /// git の設定のまま。設定がなければ fast-forward だけを試す
    Default,
    /// マージする
    Merge,
    /// rebase する
    Rebase,
}

/// マージのやり方 (ADR-0074 の追記)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeMode {
    /// git の設定のまま
    Default,
    /// いつもマージのコミットを作る
    NoFf,
    /// 1つの変更にまとめてステージする (コミットはしない)
    Squash,
}

/// 履歴の1行 (04 §10.7.4)。グラフだけの行は `commit` が `None`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// グラフの文字 (`*`、`|`、`/`、`\`、空白)
    pub graph: String,
    /// コミット
    pub commit: Option<LogCommit>,
}

/// 履歴の1つのコミット。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogCommit {
    /// ハッシュ
    pub hash: String,
    /// 作者の名前
    pub author: String,
    /// 時刻 (`2026-12-20 16:00`)
    pub date: String,
    /// ref の名前 (`HEAD -> main, origin/main, tag: v1`)
    pub refs: String,
    /// 件名
    pub subject: String,
}

/// 履歴の絞り込み (ADR-0074 の追記)。空の欄は使わない。
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct LogFilter {
    /// メッセージに含む語
    pub message: String,
    /// 作者に含む語
    pub author: String,
    /// パス (リポジトリの中の相対か絶対)
    pub path: String,
}

/// blame の1行 (04 §10.7.4)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLine {
    /// ハッシュ (まだコミットしていない行は `None`)
    pub hash: Option<String>,
    /// 作者の名前
    pub author: String,
    /// 日付 (`2026-12-20`)
    pub date: String,
    /// 件名
    pub summary: String,
}

/// 結果を読む区切り (git の出力に出ない文字)。
pub(super) const SEP: char = '\u{1f}';

pub(super) fn text(out: &Output) -> String {
    (out.decode)(&out.stdout)
}

/// 標準エラー出力と標準出力をまとめた文 (git はどちらにも書くことがある)。
pub(super) fn all_text(out: &Output) -> String {
    let mut s = (out.decode)(&out.stderr);
    s.push('\n');
    s.push_str(&(out.decode)(&out.stdout));
    s
}

/// 失敗の文から、よくある理由を見分ける。
pub(super) fn classify(out: &Output) -> Error {
    let s = all_text(out);
    if s.contains("index.lock") {
        return Error::Locked;
    }
    if s.contains("would be overwritten by") || s.contains("Please commit your changes or stash") {
        return Error::LocalChanges;
    }
    if s.contains("CONFLICT") || s.contains("could not apply") || s.contains("fix conflicts") {
        return Error::Conflicts;
    }
    if s.contains("Not possible to fast-forward")
        || s.contains("divergent branches")
        || s.contains("Diverging branches")
    {
        return Error::Diverged;
    }
    if s.contains("is not fully merged") {
        return Error::NotMerged;
    }
    out.fail()
}

impl Git {
    fn run_env(&self, workdir: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<Output> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        self.run_raw(Some(workdir), &args, None, env, None)
    }

    /// 動かして、失敗なら理由を見分ける。
    pub(super) fn run_op(&self, workdir: &Path, args: &[&str]) -> Result<String> {
        let out = self.run_env(workdir, args, NO_EDITOR)?;
        if !out.ok() {
            return Err(classify(&out));
        }
        Ok(super::tail(&all_text(&out), 20))
    }

    /// 止まっている操作 (`.git` の中のファイルで見分ける)。
    pub fn operation(git_dir: &Path) -> Option<Operation> {
        let read_num = |p: PathBuf| {
            std::fs::read_to_string(p)
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0)
        };
        for d in ["rebase-merge", "rebase-apply"] {
            let dir = git_dir.join(d);
            if dir.is_dir() {
                let (n, t) = if d == "rebase-merge" {
                    (dir.join("msgnum"), dir.join("end"))
                } else {
                    (dir.join("next"), dir.join("last"))
                };
                let (n, t) = (read_num(n), read_num(t));
                // `git am` も同じフォルダを使う。`applying` があれば am
                if dir.join("applying").exists() {
                    return Some(Operation::Am(n, t));
                }
                return Some(Operation::Rebase(n, t));
            }
        }
        if git_dir.join("MERGE_HEAD").exists() {
            return Some(Operation::Merge);
        }
        if git_dir.join("CHERRY_PICK_HEAD").exists() {
            return Some(Operation::CherryPick);
        }
        if git_dir.join("REVERT_HEAD").exists() {
            return Some(Operation::Revert);
        }
        // 二分探索の途中でマージなどをしていれば、そちらを先に出す
        if git_dir.join("BISECT_LOG").exists() {
            return Some(Operation::Bisect);
        }
        None
    }

    /// ブランチの一覧 (手元、remote の順)。
    pub fn branches(&self, workdir: &Path) -> Result<Vec<Branch>> {
        let fmt = format!(
            "--format=%(refname){SEP}%(HEAD){SEP}%(upstream:short){SEP}%(upstream:track,nobracket){SEP}%(committerdate:format:%Y-%m-%d %H:%M){SEP}%(contents:subject)"
        );
        let out = self.run_ok(
            workdir,
            &["for-each-ref", &fmt, "refs/heads", "refs/remotes"],
        )?;
        let mut v = Vec::new();
        for line in text(&out).lines() {
            let f: Vec<&str> = line.split(SEP).collect();
            if f.len() < 6 {
                continue;
            }
            let (name, remote) = if let Some(n) = f[0].strip_prefix("refs/heads/") {
                (n.to_string(), None)
            } else if let Some(n) = f[0].strip_prefix("refs/remotes/") {
                if n.ends_with("/HEAD") {
                    continue;
                }
                let r = n.split('/').next().unwrap_or("").to_string();
                (n.to_string(), Some(r))
            } else {
                continue;
            };
            let ab = parse_track(f[3]);
            v.push(Branch {
                name,
                remote,
                current: f[1] == "*",
                upstream: (!f[2].is_empty()).then(|| f[2].to_string()),
                ahead_behind: (!f[2].is_empty()).then_some(ab),
                date: f[4].to_string(),
                subject: f[5].to_string(),
            });
        }
        Ok(v)
    }

    /// ブランチを作る。`switch` なら作って切り替える。
    pub fn branch_create(
        &self,
        workdir: &Path,
        name: &str,
        start: Option<&str>,
        switch: bool,
    ) -> Result<String> {
        let mut args = if switch {
            vec!["switch", "-c", name]
        } else {
            vec!["branch", "--", name]
        };
        if let Some(s) = start {
            args.push(s);
        }
        self.run_op(workdir, &args)
    }

    /// 切り替える。`remote` のブランチ (`origin/x`) なら、同じ名前の手元のブランチで追跡する。
    pub fn switch(&self, workdir: &Path, name: &str, remote: bool) -> Result<String> {
        if !remote {
            return self.run_op(workdir, &["switch", "--end-of-options", name]);
        }
        // remote の名前にも `/` を使えるので、remote の一覧で分ける
        let local = self
            .remotes(workdir)?
            .iter()
            .filter_map(|r| name.strip_prefix(r.name.as_str())?.strip_prefix('/'))
            .min_by_key(|b| b.len())
            .or_else(|| name.split_once('/').map(|(_, b)| b))
            .unwrap_or(name);
        let exists = self
            .run(
                workdir,
                &[
                    "rev-parse",
                    "-q",
                    "--verify",
                    &format!("refs/heads/{local}"),
                ],
            )?
            .ok();
        if exists {
            self.run_op(workdir, &["switch", "--end-of-options", local])
        } else {
            self.run_op(workdir, &["switch", "-c", local, "--track", name])
        }
    }

    /// 名前を変える。
    pub fn branch_rename(&self, workdir: &Path, old: &str, new: &str) -> Result<String> {
        self.run_op(workdir, &["branch", "-m", "--", old, new])
    }

    /// 今のブランチの upstream を設定する (`origin/main` の形)。
    pub fn set_upstream(&self, workdir: &Path, upstream: &str) -> Result<String> {
        let arg = format!("--set-upstream-to={upstream}");
        self.run_op(workdir, &["branch", &arg])
    }

    /// 消す。`force` でマージしていなくても消す。
    pub fn branch_delete(&self, workdir: &Path, name: &str, force: bool) -> Result<String> {
        self.run_op(
            workdir,
            &["branch", if force { "-D" } else { "-d" }, "--", name],
        )
    }

    /// remote のブランチを消す。
    pub fn remote_branch_delete(
        &self,
        workdir: &Path,
        remote: &str,
        branch: &str,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        self.run_remote(
            workdir,
            &["push", "--progress", "--delete", "--", remote, branch],
            progress,
            cancel,
        )
    }

    /// git の設定の値 (なければ `None`)。
    pub fn config_get(&self, workdir: &Path, key: &str) -> Option<String> {
        let out = self.run(workdir, &["config", "--get", key]).ok()?;
        out.ok().then(|| text(&out).trim().to_string())
    }

    /// pull (04 §10.7.2)。git の設定がなく、分かれていれば `Diverged`。
    pub fn pull(
        &self,
        workdir: &Path,
        mode: PullMode,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let st = self.status(workdir)?;
        let branch = match &st.head {
            super::Head::Branch(b) => b.clone(),
            _ => return Err(Error::NoBranch),
        };
        if st.ahead_behind.is_none() {
            return Err(Error::NoUpstream(branch));
        }
        let mut args = vec!["pull", "--progress"];
        match mode {
            PullMode::Merge => args.push("--no-rebase"),
            PullMode::Rebase => args.push("--rebase"),
            PullMode::Default => {
                if self.config_get(workdir, "pull.rebase").is_none()
                    && self.config_get(workdir, "pull.ff").is_none()
                {
                    args.push("--ff-only");
                }
            }
        }
        self.run_remote_env(workdir, &args, progress, cancel)
    }

    /// 遠くと通信し、エディタを開かせず、失敗の理由を見分ける。
    pub(super) fn run_remote_env(
        &self,
        workdir: &Path,
        args: &[&str],
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let out = self.run_remote_with(workdir, args, NO_EDITOR, progress, cancel)?;
        if !out.ok() {
            return Err(classify(&out));
        }
        Ok(super::tail(&all_text(&out), 20))
    }

    /// 強制の push (`--force-with-lease`)。
    pub fn push_force(
        &self,
        workdir: &Path,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        self.run_remote(
            workdir,
            &["push", "--progress", "--force-with-lease"],
            progress,
            cancel,
        )
    }

    /// マージする。
    pub fn merge(&self, workdir: &Path, branch: &str, mode: MergeMode) -> Result<String> {
        let mut args = vec!["merge", "--no-edit"];
        match mode {
            MergeMode::Default => {}
            MergeMode::NoFf => args.push("--no-ff"),
            MergeMode::Squash => args = vec!["merge", "--squash"],
        }
        args.extend(["--end-of-options", branch]);
        self.run_op(workdir, &args)
    }

    /// 止まっている操作を続ける (マージは呼ぶ側がコミットの文書でコミットする)。
    pub fn op_continue(&self, workdir: &Path, op: Operation) -> Result<String> {
        match op {
            Operation::Merge => self.run_op(workdir, &["commit", "--no-edit"]),
            Operation::Rebase(..) => self.run_op(workdir, &["rebase", "--continue"]),
            Operation::CherryPick => self.run_op(workdir, &["cherry-pick", "--continue"]),
            Operation::Revert => self.run_op(workdir, &["revert", "--continue"]),
            Operation::Am(..) => self.run_op(workdir, &["am", "--continue"]),
            Operation::Bisect => Err(Error::Other("bisect has no continue".into())),
        }
    }

    /// 止まっている操作をやめる。
    pub fn op_abort(&self, workdir: &Path, op: Operation) -> Result<String> {
        let cmd = match op {
            Operation::Merge => "merge",
            Operation::Rebase(..) => "rebase",
            Operation::CherryPick => "cherry-pick",
            Operation::Revert => "revert",
            Operation::Am(..) => "am",
            Operation::Bisect => return self.bisect_reset(workdir),
        };
        self.run_op(workdir, &[cmd, "--abort"])
    }

    /// 今のコミットを飛ばす (rebase、cherry-pick、am だけ。二分探索は `bisect_mark`)。
    pub fn op_skip(&self, workdir: &Path, op: Operation) -> Result<String> {
        match op {
            Operation::Rebase(..) => self.run_op(workdir, &["rebase", "--skip"]),
            Operation::CherryPick => self.run_op(workdir, &["cherry-pick", "--skip"]),
            Operation::Am(..) => self.run_op(workdir, &["am", "--skip"]),
            _ => Err(Error::Other("skip is not available".into())),
        }
    }

    /// `.git` の中のメッセージのファイル (`MERGE_MSG`、`SQUASH_MSG`)。`#` の行を除く。
    pub fn git_file_message(git_dir: &Path, name: &str) -> Option<String> {
        let s = std::fs::read_to_string(git_dir.join(name)).ok()?;
        let lines: Vec<&str> = s.lines().filter(|l| !l.starts_with('#')).collect();
        Some(lines.join("\n").trim().to_string())
    }

    /// stash に入れる。
    pub fn stash_push(&self, workdir: &Path, message: &str, untracked: bool) -> Result<String> {
        let mut args = vec!["stash", "push"];
        if untracked {
            args.push("-u");
        }
        if !message.is_empty() {
            args.push("-m");
            args.push(message);
        }
        self.run_op(workdir, &args)
    }

    /// stash の一覧 (新しい順)。
    pub fn stashes(&self, workdir: &Path) -> Result<Vec<Stash>> {
        let fmt = format!("--format=%gd{SEP}%ci{SEP}%gs");
        let out = self.run_ok(workdir, &["stash", "list", &fmt])?;
        Ok(text(&out)
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split(SEP).collect();
                (f.len() >= 3).then(|| Stash {
                    name: f[0].to_string(),
                    date: f[1].chars().take(16).collect(),
                    message: f[2].to_string(),
                })
            })
            .collect())
    }

    /// stash を当てる。`pop` なら当てて消す。
    pub fn stash_apply(&self, workdir: &Path, name: &str, pop: bool) -> Result<String> {
        self.run_op(workdir, &["stash", if pop { "pop" } else { "apply" }, name])
    }

    /// stash を消す。
    pub fn stash_drop(&self, workdir: &Path, name: &str) -> Result<String> {
        self.run_op(workdir, &["stash", "drop", name])
    }

    /// 作業ツリーの変更を捨てる。`staged` ならステージした変更も捨てる。
    pub fn discard(&self, workdir: &Path, paths: &[PathBuf], staged: bool) -> Result<String> {
        if paths.is_empty() {
            return Ok(String::new());
        }
        let mut args: Vec<String> = vec!["restore".into()];
        if staged {
            args.push("--staged".into());
            args.push("--worktree".into());
            if self.has_head(workdir)? {
                args.push("--source=HEAD".into());
            }
        }
        args.push("--".into());
        for p in paths {
            args.push(rela(workdir, p)?);
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run_op(workdir, &refs)
    }

    /// 未追跡のファイルとフォルダ (無視されたものは除く。中に別のリポジトリがあるフォルダも除く)。
    pub fn untracked(&self, workdir: &Path) -> Result<Vec<PathBuf>> {
        let out = self.run_ok(
            workdir,
            &[
                "ls-files",
                "--others",
                "--exclude-standard",
                "--directory",
                "--no-empty-directory",
                "-z",
            ],
        )?;
        Ok(out
            .stdout
            .split(|b| *b == 0)
            .filter(|r| !r.is_empty())
            .map(|r| {
                let r = r.strip_suffix(b"/").unwrap_or(r);
                join(workdir, r)
            })
            .filter(|p| !p.join(".git").exists())
            .collect())
    }

    /// 全部ステージする。
    pub fn stage_all(&self, workdir: &Path) -> Result<String> {
        self.run_op(workdir, &["add", "-A"])
    }

    /// ステージした変更を全部外す。
    pub fn unstage_all(&self, workdir: &Path) -> Result<String> {
        if self.has_head(workdir)? {
            self.run_op(workdir, &["reset", "-q"])
        } else {
            self.run_op(workdir, &["rm", "--cached", "-r", "-q", "--", "."])
        }
    }

    /// 決まったファイルとフォルダをステージする (消したファイルは削除をステージする)。
    pub fn stage_paths(&self, workdir: &Path, paths: &[PathBuf]) -> Result<String> {
        let mut args: Vec<String> = vec!["add".into(), "-A".into(), "--".into()];
        push_paths(&mut args, workdir, paths)?;
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run_op(workdir, &refs)
    }

    /// 決まったファイルとフォルダのステージを外す。
    pub fn unstage_paths(&self, workdir: &Path, paths: &[PathBuf]) -> Result<String> {
        let mut args: Vec<String> = if self.has_head(workdir)? {
            vec!["reset".into(), "-q".into(), "--".into()]
        } else {
            ["rm", "--cached", "-r", "-q", "--ignore-unmatch", "--"]
                .into_iter()
                .map(String::from)
                .collect()
        };
        push_paths(&mut args, workdir, paths)?;
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run_op(workdir, &refs)
    }

    /// HEAD のメッセージ (amend の文書に入れる)。
    pub fn head_message(&self, workdir: &Path) -> Result<String> {
        let out = self.run_ok(workdir, &["log", "-1", "--format=%B"])?;
        Ok(text(&out).trim_end().to_string())
    }

    /// HEAD が upstream に入っているか (push 済みのコミットを書き換えるかの確かめ)。
    pub fn head_pushed(&self, workdir: &Path) -> bool {
        self.run(
            workdir,
            &["merge-base", "--is-ancestor", "HEAD", "@{upstream}"],
        )
        .is_ok_and(|o| o.ok())
    }

    /// 履歴 (04 §10.7.4)。`file` があればそのファイルの履歴 (`--follow`、グラフなし)。
    /// 新しい順に `limit` 件まで。
    pub fn log(
        &self,
        workdir: &Path,
        file: Option<&Path>,
        filter: &LogFilter,
        limit: usize,
    ) -> Result<Vec<LogLine>> {
        let fmt = format!("--format={SEP}%H{SEP}%an{SEP}%ad{SEP}%D{SEP}%s");
        let n = format!("-n{limit}");
        let mut args: Vec<String> =
            vec!["log".into(), fmt, "--date=format:%Y-%m-%d %H:%M".into(), n];
        if file.is_some() {
            args.push("--follow".into());
        } else {
            args.push("--graph".into());
            args.push("--date-order".into());
        }
        if !filter.message.is_empty() || !filter.author.is_empty() {
            args.push("--regexp-ignore-case".into());
            args.push("--fixed-strings".into());
        }
        if !filter.message.is_empty() {
            args.push(format!("--grep={}", filter.message));
        }
        if !filter.author.is_empty() {
            args.push(format!("--author={}", filter.author));
        }
        args.push("--".into());
        if let Some(f) = file {
            args.push(rela(workdir, f)?);
        } else if !filter.path.is_empty() {
            args.push(filter.path.clone());
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = self.run(workdir, &refs)?;
        if !out.ok() {
            // まだコミットのないブランチ
            if all_text(&out).contains("does not have any commits") {
                return Ok(Vec::new());
            }
            return Err(out.fail());
        }
        Ok(parse_log(&text(&out)))
    }

    /// 2つの版の分かれた所のコミット。
    pub fn merge_base(&self, workdir: &Path, a: &str, b: &str) -> Result<String> {
        let out = self.run_ok(workdir, &["merge-base", "--end-of-options", a, b])?;
        Ok(text(&out).trim().to_string())
    }

    /// 過去のコミットへ切り替える (切り離した HEAD。04 §10.7.4)。
    pub fn switch_detach(&self, workdir: &Path, rev: &str) -> Result<String> {
        self.run_op(workdir, &["switch", "--detach", "--end-of-options", rev])
    }

    /// 本文 `content` の各行を、どのコミットで入ったか (04 §10.7.4)。まだコミットしていない
    /// 行は `hash` が `None`。
    pub fn blame(&self, workdir: &Path, path: &Path, content: &[u8]) -> Result<Vec<BlameLine>> {
        let rel = rela(workdir, path)?;
        let args: Vec<OsString> = ["blame", "--porcelain", "--contents", "-", "--", &rel]
            .iter()
            .map(OsString::from)
            .collect();
        let out = self.run_raw(Some(workdir), &args, Some(content), &[], None)?;
        if !out.ok() {
            return Err(out.fail());
        }
        Ok(parse_blame(&text(&out)))
    }

    /// コミットの中身。`rev` は `HEAD`、ハッシュ、`stash@{0}` など。
    pub fn show_commit(&self, workdir: &Path, rev: &str) -> Result<CommitInfo> {
        let fmt = format!("--format=%H{SEP}%an <%ae>{SEP}%ad{SEP}%P{SEP}%B");
        let out = self.run_ok(
            workdir,
            &[
                "show",
                "-s",
                &fmt,
                "--date=format:%Y-%m-%d %H:%M",
                rev,
                "--",
            ],
        )?;
        let s = text(&out);
        let f: Vec<&str> = s.splitn(5, SEP).collect();
        if f.len() < 5 {
            return Err(Error::Other(format!("cannot read {rev}")));
        }
        let parents: Vec<String> = f[3].split_whitespace().map(str::to_string).collect();
        let files = match parents.first() {
            Some(p) => self.name_status(workdir, &[p.as_str(), f[0]])?,
            None => {
                let out = self.run_ok(
                    workdir,
                    &[
                        "diff-tree",
                        "-r",
                        "-z",
                        "--no-commit-id",
                        "--name-status",
                        "--root",
                        f[0],
                    ],
                )?;
                parse_name_status(workdir, &out.stdout)
            }
        };
        Ok(CommitInfo {
            hash: f[0].to_string(),
            author: f[1].to_string(),
            date: f[2].to_string(),
            parents,
            message: f[4].trim_end().to_string(),
            files,
        })
    }

    /// 2つの版の間で変わったファイル。
    pub fn name_status(&self, workdir: &Path, revs: &[&str]) -> Result<Vec<(char, PathBuf)>> {
        let mut args = vec!["diff", "--name-status", "-z", "-M"];
        args.extend_from_slice(revs);
        args.push("--");
        let out = self.run_ok(workdir, &args)?;
        Ok(parse_name_status(workdir, &out.stdout))
    }

    /// 版の中のファイルの内容 (作業ツリーの形)。`spec` は `<rev>:<path>` か `:2:<path>`。
    /// なければ `None`。
    pub fn blob_at(&self, workdir: &Path, rev: &str, path: &Path) -> Result<Option<Vec<u8>>> {
        let rel = rela(workdir, path)?;
        let spec = format!("{rev}:{rel}");
        let exists = self
            .run(workdir, &["cat-file", "-e", &spec])
            .is_ok_and(|o| o.ok());
        if !exists {
            return Ok(None);
        }
        let p = format!("--path={rel}");
        let out = self.run_ok(workdir, &["cat-file", "--filters", &p, &spec])?;
        Ok(Some(out.stdout))
    }

    /// 競合のファイルを片側にする (`--ours` か `--theirs`)。
    pub fn checkout_side(&self, workdir: &Path, path: &Path, ours: bool) -> Result<String> {
        let rel = rela(workdir, path)?;
        let side = if ours { "--ours" } else { "--theirs" };
        self.run_op(workdir, &["checkout", side, "--", &rel])
    }

    /// 競合を解決済みにする。`keep` が偽ならファイルを消して解決する (`git rm`)。
    pub fn resolve(&self, workdir: &Path, path: &Path, keep: bool) -> Result<String> {
        let rel = rela(workdir, path)?;
        if keep {
            self.run_op(workdir, &["add", "--", &rel])
        } else {
            self.run_op(workdir, &["rm", "-q", "--", &rel])
        }
    }

    /// 追跡をやめる (ファイルは残す)。
    pub fn untrack(&self, workdir: &Path, path: &Path) -> Result<String> {
        let rel = rela(workdir, path)?;
        self.run_op(workdir, &["rm", "--cached", "-r", "-q", "--", &rel])
    }

    /// 追跡しているファイルか。
    pub fn is_tracked(&self, workdir: &Path, path: &Path) -> bool {
        let Ok(rel) = rela(workdir, path) else {
            return false;
        };
        self.run(workdir, &["ls-files", "--error-unmatch", "--", &rel])
            .is_ok_and(|o| o.ok())
    }

    /// コミットする (`amend` なら直前のコミットを直す)。
    pub fn commit_with(
        &self,
        workdir: &Path,
        message: &str,
        verify: bool,
        amend: bool,
    ) -> Result<String> {
        if !amend {
            return self.commit(workdir, message, verify);
        }
        self.check_lock(workdir)?;
        let mut msg = message.to_string();
        if !msg.ends_with('\n') {
            msg.push('\n');
        }
        let mut args: Vec<OsString> = [
            "commit",
            "-q",
            "--amend",
            "--allow-empty",
            "--cleanup=whitespace",
            "-F",
            "-",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        if !verify {
            args.push("--no-verify".into());
        }
        let out = self.run_raw(Some(workdir), &args, Some(msg.as_bytes()), NO_EDITOR, None)?;
        if !out.ok() {
            return Err(Self::lock_or(&out));
        }
        let out = self.run_ok(workdir, &["rev-parse", "--short=7", "HEAD"])?;
        Ok(text(&out).trim().to_string())
    }
}

/// `ahead 2, behind 1` などを読む。
fn parse_track(s: &str) -> (u32, u32) {
    let mut a = 0;
    let mut b = 0;
    for part in s.split(',') {
        let part = part.trim();
        if let Some(n) = part.strip_prefix("ahead ") {
            a = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            b = n.parse().unwrap_or(0);
        }
    }
    (a, b)
}

/// `--name-status -z` の出力を読む。名前の変更は新しいパスにする。
fn parse_name_status(workdir: &Path, out: &[u8]) -> Vec<(char, PathBuf)> {
    let mut v = Vec::new();
    let mut it = out.split(|b| *b == 0).filter(|r| !r.is_empty());
    while let Some(st) = it.next() {
        let k = st.first().copied().unwrap_or(b'M') as char;
        let path = if k == 'R' || k == 'C' {
            let _ = it.next();
            it.next()
        } else {
            it.next()
        };
        if let Some(p) = path {
            v.push((k, join(workdir, p)));
        }
    }
    v
}

/// `git log` の出力を読む。
fn parse_log(s: &str) -> Vec<LogLine> {
    let mut v = Vec::new();
    for line in s.lines() {
        match line.split_once(SEP) {
            None => v.push(LogLine {
                graph: line.trim_end().to_string(),
                commit: None,
            }),
            Some((graph, rest)) => {
                let f: Vec<&str> = rest.splitn(5, SEP).collect();
                if f.len() < 5 {
                    continue;
                }
                v.push(LogLine {
                    graph: graph.trim_end().to_string(),
                    commit: Some(LogCommit {
                        hash: f[0].to_string(),
                        author: f[1].to_string(),
                        date: f[2].to_string(),
                        refs: f[3].to_string(),
                        subject: f[4].to_string(),
                    }),
                });
            }
        }
    }
    v
}

/// `git blame --porcelain` の出力を読む。
fn parse_blame(s: &str) -> Vec<BlameLine> {
    use std::collections::HashMap;
    let mut info: HashMap<String, (String, String, String)> = HashMap::new();
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut author = String::new();
    let mut time = 0i64;
    let mut tz = 0i64;
    let mut summary = String::new();
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix('\t') {
            let _ = rest;
            let Some(h) = cur.take() else { continue };
            if !info.contains_key(&h) {
                info.insert(
                    h.clone(),
                    (author.clone(), date_of(time, tz), summary.clone()),
                );
            }
            let (a, d, sm) = info[&h].clone();
            let uncommitted = h.bytes().all(|b| b == b'0');
            out.push(BlameLine {
                hash: (!uncommitted).then_some(h),
                author: a,
                date: d,
                summary: sm,
            });
            continue;
        }
        let mut parts = line.split(' ');
        let first = parts.next().unwrap_or("");
        if first.len() == 40
            && first.bytes().all(|b| b.is_ascii_hexdigit())
            && parts.next().is_some()
        {
            cur = Some(first.to_string());
            author.clear();
            summary.clear();
            continue;
        }
        if let Some(v) = line.strip_prefix("author ") {
            author = v.to_string();
        } else if let Some(v) = line.strip_prefix("author-time ") {
            time = v.parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("author-tz ") {
            // +0900 の形
            let sign = if v.starts_with('-') { -1 } else { 1 };
            let d: i64 = v.trim_start_matches(['+', '-']).parse().unwrap_or(0);
            tz = sign * ((d / 100) * 3600 + (d % 100) * 60);
        } else if let Some(v) = line.strip_prefix("summary ") {
            summary = v.to_string();
        }
    }
    out
}

/// UNIX 時刻と時差 (秒) から日付 (`2026-12-20`)。
fn date_of(time: i64, tz: i64) -> String {
    let days = (time + tz).div_euclid(86_400);
    // 1970-01-01 からの日数を年月日に (Howard Hinnant の方法)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// 作業ツリーからの相対のパスを足す (一番上そのものは `.`)。
fn push_paths(args: &mut Vec<String>, workdir: &Path, paths: &[PathBuf]) -> Result<()> {
    for p in paths {
        let r = rela(workdir, p)?;
        args.push(if r.is_empty() { ".".into() } else { r });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_and_name_status() {
        assert_eq!(parse_track("ahead 2, behind 1"), (2, 1));
        assert_eq!(parse_track("behind 3"), (0, 3));
        assert_eq!(parse_track(""), (0, 0));
        let w = Path::new("/w");
        let v = parse_name_status(w, b"M\0a.txt\0R100\0old\0new\0D\0x\0");
        assert_eq!(
            v,
            vec![
                ('M', w.join("a.txt")),
                ('R', w.join("new")),
                ('D', w.join("x"))
            ]
        );
    }

    #[test]
    fn log_and_blame_parsing() {
        let s = format!(
            "* {SEP}abc{SEP}A{SEP}2026-12-20 10:00{SEP}HEAD -> main{SEP}first\n|\\\n| * {SEP}def{SEP}B{SEP}2026-12-19 09:00{SEP}{SEP}x{SEP}y\n"
        );
        let v = parse_log(&s);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].graph, "*");
        assert_eq!(v[0].commit.as_ref().unwrap().refs, "HEAD -> main");
        assert!(v[1].commit.is_none());
        assert_eq!(v[2].commit.as_ref().unwrap().subject, "x\u{1f}y");
        assert_eq!(date_of(0, 0), "1970-01-01");
        assert_eq!(date_of(1_798_243_200, 9 * 3600), "2026-12-26");
        let h = "a".repeat(40);
        let z = "0".repeat(40);
        let b = format!(
            "{h} 1 1 2\nauthor Ann\nauthor-time 0\nauthor-tz +0900\nsummary s1\nfilename f\n\tline1\n{h} 2 2\n\tline2\n{z} 3 3 1\nauthor Not Committed Yet\nauthor-time 0\nauthor-tz +0000\nsummary new\n\tline3\n"
        );
        let v = parse_blame(&b);
        assert_eq!(v.len(), 3);
        assert_eq!(v[1].hash.as_deref(), Some(h.as_str()));
        assert_eq!(v[1].author, "Ann");
        assert_eq!(v[0].date, "1970-01-01");
        assert!(v[2].hash.is_none());
    }
}

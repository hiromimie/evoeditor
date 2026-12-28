//! evo-vcs: Git の操作 (04 §10、§10.6、ADR-0069)。
//!
//! v0.5 から、PC に入っている git のコマンドを子プロセスで呼ぶ (gix はやめた)。
//! - git は [`Git::locate`] で絶対パスに解決し、版を確かめる (2.30 以上)。
//! - 端末から何も尋ねさせない (`GIT_TERMINAL_PROMPT=0`)。パスは字句どおりに扱う
//!   (`GIT_LITERAL_PATHSPECS=1`)。
//! - 信頼していないワークスペースで呼ばない判断は、呼ぶ側 (Core) が行う (NFR-302)。
//!
//! evo-app がジョブのスレッドで呼ぶ。パスは絶対パスで受け渡す。

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use evo_platform::{ProcessCommand, ProcessSpawner, find_program};

mod extra;
mod lfs;
mod manage;
mod ops;
mod rewrite;
pub use extra::{
    BISECT_MAX, Bisect, BisectCommit, BisectMark, CloneMode, PatchInfo, PatchSource, Sparse,
    Worktree, in_cone,
};
pub use lfs::{Lfs, LfsFile, LfsLock};
pub use manage::{Remote, Tag, url_for_display, url_has_secret};
pub use ops::{
    BlameLine, Branch, CommitInfo, LogCommit, LogFilter, LogLine, MergeMode, Operation, PullMode,
    Stash,
};
pub use rewrite::{
    RebaseStop, ResetMode, TODO_WORDS, TodoCommit, sequence_editor_command, todo_word,
};

/// 使える git の一番古い版 (04 §10.6)。
pub const MIN_VERSION: (u32, u32) = (2, 30);

/// 使うリポジトリを変えてしまう環境変数 (git を動かすときに外す)。
const REPO_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_PREFIX",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
];

/// Git の操作の失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// リポジトリでない
    NotRepository,
    /// index がほかのプログラムにロックされている (`index.lock` がある)
    Locked,
    /// `user.name` か `user.email` がない
    NoIdentity,
    /// ステージした変更がない
    NothingStaged,
    /// 今のブランチに upstream がない (ブランチの名前)
    NoUpstream(String),
    /// 切り離した HEAD など、ブランチがない
    NoBranch,
    /// 止めた
    Cancelled,
    /// 手元の変更が切り替え先などとぶつかる (v0.6)
    LocalChanges,
    /// 競合で止まった (v0.6)
    Conflicts,
    /// 手元と remote が分かれていて fast-forward できない (v0.6)
    Diverged,
    /// マージしていないブランチ (v0.6)
    NotMerged,
    /// 作業ツリーにコミットしていない変更がある (v0.6.7)
    WorktreeDirty,
    /// 版が見つからない (版の名前。v0.6.7)
    NoRevision(String),
    /// 二分探索の良い版が、悪い版より新しい (v0.6.7)
    BisectOrder,
    /// パッチが当たらない (何も変えていない。わけ。v0.6.7)
    PatchFailed(String),
    /// パッチの途中で止まった (続けるか、やめるかが要る。わけ。v0.6.7)
    PatchStopped(String),
    /// ステージした変更があるのでできない (v0.6.7)
    HasStaged,
    /// 同じ名前のファイルがある (パス。v0.6.7)
    Exists(String),
    /// git-lfs が入っていない (v0.6.7)
    NoLfs,
    /// git が失敗した (標準エラー出力の最後の行たち)
    Failed(String),
    /// その他
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotRepository => f.write_str("not a repository"),
            Error::Locked => f.write_str("index is locked"),
            Error::NoIdentity => f.write_str("user.name or user.email is not set"),
            Error::NothingStaged => f.write_str("nothing staged"),
            Error::NoUpstream(b) => write!(f, "no upstream for {b}"),
            Error::NoBranch => f.write_str("not on a branch"),
            Error::Cancelled => f.write_str("cancelled"),
            Error::LocalChanges => f.write_str("local changes would be overwritten"),
            Error::Conflicts => f.write_str("stopped with conflicts"),
            Error::Diverged => f.write_str("local and remote have diverged"),
            Error::NotMerged => f.write_str("the branch is not fully merged"),
            Error::WorktreeDirty => f.write_str("the worktree has uncommitted changes"),
            Error::NoRevision(r) => write!(f, "no such revision: {r}"),
            Error::BisectOrder => f.write_str("the good revision is newer than the bad one"),
            Error::HasStaged => f.write_str("there are staged changes"),
            Error::Exists(p) => write!(f, "already exists: {p}"),
            Error::NoLfs => f.write_str("git-lfs is not installed"),
            Error::Failed(s) | Error::Other(s) | Error::PatchFailed(s) | Error::PatchStopped(s) => {
                f.write_str(s)
            }
        }
    }
}

impl std::error::Error for Error {}

/// 読み書きのスレッドを起こせなければ、動かした git を止めて失敗にする。
fn or_kill<T>(
    started: std::io::Result<T>,
    child: &mut dyn evo_platform::ChildProcess,
) -> Result<T> {
    started.map_err(|e| {
        let _ = child.kill();
        let _ = child.wait();
        other(e)
    })
}

fn other(e: impl std::fmt::Display) -> Error {
    Error::Other(e.to_string())
}

/// 結果。
pub type Result<T> = std::result::Result<T, Error>;

/// git が使えない理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// 見つからない
    NotFound,
    /// 古い (見つけた版)
    TooOld(String),
    /// 起動できない、版が読めない (理由)
    Broken(String),
}

/// リポジトリの場所。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoRoot {
    /// 作業ツリーの一番上
    pub workdir: PathBuf,
    /// `.git` のフォルダ
    pub git_dir: PathBuf,
    /// 作業ツリーのみんなで使う `.git` のフォルダ (`git worktree` で足した作業ツリーでは、
    /// `git_dir` と違う。ブランチと設定はこちらにある。v0.6.7)
    pub common_dir: PathBuf,
}

/// `git_dir` に対する共通の `.git` のフォルダ (`commondir` のファイルに書いてある)。
pub fn common_dir(git_dir: &Path) -> PathBuf {
    let Ok(s) = std::fs::read_to_string(git_dir.join("commondir")) else {
        return git_dir.to_path_buf();
    };
    let mut out = git_dir.to_path_buf();
    for c in os_path(s.trim()).components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// HEAD の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// ブランチ (名前)
    Branch(String),
    /// 切り離した HEAD (短いハッシュ)
    Detached(String),
    /// まだコミットのないブランチ (名前)
    Unborn(String),
}

/// 変更の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// 足した
    Added,
    /// 変えた
    Modified,
    /// 消した
    Deleted,
    /// 追跡していない
    Untracked,
    /// 競合している
    Conflicted,
}

/// 1つの変更。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// 絶対パス
    pub path: PathBuf,
    /// 種類
    pub kind: ChangeKind,
}

/// 変更の一覧 (パスの順)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// HEAD
    pub head: Head,
    /// upstream より進んでいる数と遅れている数 (upstream がなければ `None`)
    pub ahead_behind: Option<(u32, u32)>,
    /// ステージした変更 (HEAD と index)
    pub staged: Vec<Change>,
    /// ステージしていない変更 (index と作業ツリー、未追跡を含む)
    pub unstaged: Vec<Change>,
    /// 競合のうち、片側か両側がファイルを消したもの (v0.6。04 §10.7.3)
    pub conflict_deleted: Vec<PathBuf>,
}

/// git を動かした結果。
#[derive(Debug, Clone)]
struct Output {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    decode: TextDecoder,
}

/// git の出力の文を読む関数。
///
/// ふつうは UTF-8 だが、文字コードの印のない古いコミットのメッセージや、フックの出力は違うことが
/// ある。evo-vcs は文字コードの判定を持たないので、使う側が渡す ([`Git::with_text_decoder`])。
pub type TextDecoder = fn(&[u8]) -> String;

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl Output {
    fn ok(&self) -> bool {
        self.code == Some(0)
    }

    /// 標準エラー出力の最後の数行 (失敗を知らせるとき)。
    fn tail(&self) -> String {
        tail(&(self.decode)(&self.stderr), 20)
    }

    fn fail(&self) -> Error {
        let t = self.tail();
        Error::Failed(if t.is_empty() {
            format!("git exited with {:?}", self.code)
        } else {
            t
        })
    }
}

/// 文の最後の `n` 行 (空の行を除く。`\r` で上書きした進み具合は最後のものだけ)。
pub fn tail(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s
        .split('\n')
        .map(|l| l.rsplit('\r').find(|x| !x.trim().is_empty()).unwrap_or(""))
        .filter(|l| !l.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

/// PC の git。
#[derive(Clone)]
pub struct Git {
    program: PathBuf,
    version: String,
    spawner: Arc<dyn ProcessSpawner>,
    /// 遠くと通信するとき (fetch と push) だけ足すもの (GitHub のサインイン。06 §6.10)
    remote_auth: RemoteAuth,
    /// `remote_auth` をどの操作にも足すか (部分的な clone では、git がどの操作でも足りない中身を
    /// remote から取ることがある。v0.6.7)
    lazy_fetch: bool,
    /// 出力の文を読む関数
    decode: TextDecoder,
}

/// 遠くと通信するときだけ git に足すもの (06 §6.10)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteAuth {
    /// 引数の前に足す `-c` の設定 (`credential.helper=…`)
    pub config: Vec<String>,
    /// 足す環境変数
    pub env: Vec<(String, String)>,
}

impl std::fmt::Debug for Git {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Git")
            .field("program", &self.program)
            .field("version", &self.version)
            .finish()
    }
}

/// `git version 2.45.1.windows.1` などから (major, minor) を読む。
pub fn parse_version(s: &str) -> Option<(u32, u32)> {
    let v = s.trim().strip_prefix("git version ")?;
    let mut it = v.split('.');
    let major = it.next()?.trim().parse().ok()?;
    let minor = it
        .next()?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .ok()?;
    Some((major, minor))
}

/// Windows の git が `/` で返すパスを、OS の区切りにする。
fn os_path(s: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(s.replace('/', "\\"))
    } else {
        PathBuf::from(s)
    }
}

/// git の出力のパス (バイト列) を、作業ツリーの下の絶対パスにする。
fn join(workdir: &Path, rel: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        workdir.join(OsStr::from_bytes(rel))
    }
    #[cfg(not(unix))]
    {
        let s = String::from_utf8_lossy(rel).replace('/', "\\");
        workdir.join(s)
    }
}

/// 作業ツリーからの相対のパス (区切りは `/`)。git に渡すパスは、どれもここで作る。
///
/// evo-vcs は Core に頼らないので、`evo_core::paths` と同じ決まり (Windows と macOS では大文字と小文字を
/// 区別しない。04 §1.5) をここに持つ。
fn rela(workdir: &Path, path: &Path) -> Result<String> {
    let rel = relative(workdir, path, cfg!(any(windows, target_os = "macos")))
        .ok_or_else(|| Error::Other(format!("outside of the repository: {}", path.display())))?;
    #[cfg(any(windows, target_os = "macos"))]
    let rel = on_disk_case(path, &rel).unwrap_or(rel);
    let rel = rel.to_string_lossy();
    // macOS の git は、濁点などを合わせて書いた名前で記録する (core.precomposeUnicode の既定)
    #[cfg(target_os = "macos")]
    let rel = compose(&rel);
    Ok(rel.replace('\\', "/"))
}

/// 分けて書いた濁点などを合わせる (NFC)。
#[cfg(target_os = "macos")]
fn compose(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfc().collect()
}

/// 名前を比べるための形。
fn low(p: &Path) -> String {
    let s = p.to_string_lossy();
    #[cfg(target_os = "macos")]
    let s = compose(&s);
    s.to_lowercase()
}

/// `workdir` から見た `path`。下になければ `None`。`fold` なら大文字と小文字を区別しない。
fn relative(workdir: &Path, path: &Path, fold: bool) -> Option<PathBuf> {
    let mut parts = path.components();
    for w in workdir.components() {
        let p = parts.next()?;
        let same = p == w || (fold && low(p.as_ref()) == low(w.as_ref()));
        if !same {
            return None;
        }
    }
    Some(parts.collect())
}

/// ディスクにある名前の大文字と小文字にそろえる。git は index と履歴の名前を区別して探すので、
/// 違う書き方で開いたファイルでは見つからない (04 §10.6.1)。リンクなどで別の場所を指す
/// ときと、ファイルがないときは `None`。
#[cfg(any(windows, target_os = "macos"))]
fn on_disk_case(path: &Path, rel: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    let n = rel.components().count();
    let all: Vec<_> = real.components().collect();
    let tail: PathBuf = all[all.len().checked_sub(n)?..].iter().collect();
    (low(&tail) == low(rel)).then_some(tail)
}

impl Git {
    /// git を探して版を確かめる。`setting` は設定の `git.path` (空なら PATH から探す)。
    pub fn locate(
        setting: Option<&Path>,
        path_var: Option<&OsStr>,
        spawner: Arc<dyn ProcessSpawner>,
    ) -> std::result::Result<Git, Missing> {
        let program = match setting.filter(|p| !p.as_os_str().is_empty()) {
            Some(p) => find_program(p.as_os_str(), path_var).ok_or(Missing::NotFound)?,
            None => find_program(OsStr::new("git"), path_var).ok_or(Missing::NotFound)?,
        };
        Self::with_program(program, spawner)
    }

    /// 決めた実行ファイルで作る (版を確かめる)。
    pub fn with_program(
        program: PathBuf,
        spawner: Arc<dyn ProcessSpawner>,
    ) -> std::result::Result<Git, Missing> {
        let mut g = Git {
            program,
            version: String::new(),
            spawner,
            remote_auth: RemoteAuth::default(),
            lazy_fetch: false,
            decode: lossy,
        };
        let out = g
            .run_raw(None, &[OsString::from("--version")], None, &[], None)
            .map_err(|e| Missing::Broken(e.to_string()))?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let Some(v) = parse_version(&text) else {
            return Err(Missing::Broken(text));
        };
        if v < MIN_VERSION {
            return Err(Missing::TooOld(text));
        }
        g.version = text;
        Ok(g)
    }

    /// 出力の文を読む関数を決める。
    pub fn with_text_decoder(mut self, decode: TextDecoder) -> Self {
        self.decode = decode;
        self
    }

    /// 実行ファイルの場所。
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// `git --version` の文。
    pub fn version(&self) -> &str {
        &self.version
    }

    /// fetch と push のときだけ足す設定と環境変数を決める (06 §6.10)。
    pub fn with_remote_auth(mut self, auth: RemoteAuth) -> Self {
        // 部分的な clone では、もうどの操作にも足している
        if !self.lazy_fetch {
            self.remote_auth = auth;
        }
        self
    }

    /// 部分的な clone のリポジトリで使う: 通信する操作だけでなく、どの操作にも `auth` を足す
    /// (v0.6.7。04 §10.7.9)。
    pub fn with_lazy_fetch(mut self, workdir: &Path, mut auth: RemoteAuth) -> Self {
        let ssh = self.remote_env(workdir);
        auth.env
            .extend(ssh.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        self.remote_auth = auth;
        self.lazy_fetch = true;
        self
    }

    /// git を動かす。`cancel` が立ったら止める。
    fn run_raw(
        &self,
        cwd: Option<&Path>,
        args: &[OsString],
        input: Option<&[u8]>,
        env: &[(&str, &str)],
        cancel: Option<&AtomicBool>,
    ) -> Result<Output> {
        self.run_progress(cwd, args, input, env, cancel, None)
    }

    /// git を動かす。`progress` があれば、標準エラー出力の最後の行が変わるたびに渡す。
    fn run_progress(
        &self,
        cwd: Option<&Path>,
        args: &[OsString],
        input: Option<&[u8]>,
        env: &[(&str, &str)],
        cancel: Option<&AtomicBool>,
        mut progress: Option<&mut dyn FnMut(String)>,
    ) -> Result<Output> {
        let mut cmd = ProcessCommand::new(&self.program);
        // 利用者が別の文字コードに決めていても、出力とコミットのメッセージは UTF-8 でやり取りする
        // (04 §10.7)。読む側の設定なので、リポジトリの中身は変わらない
        for c in ["i18n.logOutputEncoding=UTF-8", "i18n.commitEncoding=UTF-8"] {
            cmd = cmd.arg("-c").arg(c);
        }
        if self.lazy_fetch {
            for c in &self.remote_auth.config {
                cmd = cmd.arg("-c").arg(c);
            }
            for (k, v) in &self.remote_auth.env {
                cmd.env.push((k.into(), v.into()));
            }
        }
        for a in args {
            cmd = cmd.arg(a);
        }
        if let Some(d) = cwd {
            cmd = cmd.cwd(d);
        }
        // git から起こされたとき (コミットの文を書くエディタなど) に、そのリポジトリを指す変数が
        // 残っている。開いているフォルダのリポジトリを使うために外す (04 §10.1)
        cmd.env_remove
            .extend(REPO_ENV.iter().map(|k| OsString::from(*k)));
        // 失敗の理由を文で見分けるので、git の文は訳さない (文字の扱いは変えない)
        cmd.env.push(("LANGUAGE".into(), "en".into()));
        cmd.env.push(("GIT_TERMINAL_PROMPT".into(), "0".into()));
        cmd.env.push(("GIT_LITERAL_PATHSPECS".into(), "1".into()));
        cmd.env.push(("GIT_PAGER".into(), "cat".into()));
        for (k, v) in env {
            cmd.env.push(((*k).into(), (*v).into()));
        }
        let mut child = self.spawner.spawn(&cmd).map_err(other)?;
        let stdin = child.take_stdin();
        let stdout = child.take_stdout();
        let stderr = child.take_stderr();
        let input = input.map(<[u8]>::to_vec);
        // 名前の始まりはジョブのスレッドに合わせる (落ちても画面を続ける。ADR-0090)
        let worker = |what: &str| std::thread::Builder::new().name(format!("evo-job-git-{what}"));
        let started = worker("in").spawn(move || {
            if let (Some(mut w), Some(data)) = (stdin, input) {
                let _ = w.write_all(&data);
            }
        });
        let writer = or_kill(started, child.as_mut())?;
        let started = worker("out").spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = stdout {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        });
        let out_reader = or_kill(started, child.as_mut())?;
        let (etx, erx) = std::sync::mpsc::channel::<Vec<u8>>();
        let started = worker("err").spawn(move || {
            if let Some(mut r) = stderr {
                let mut chunk = [0u8; 4096];
                while let Ok(n) = r.read(&mut chunk) {
                    if n == 0 || etx.send(chunk[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        });
        let err_reader = or_kill(started, child.as_mut())?;
        let mut err = Vec::new();
        let mut last = String::new();
        let drain = |err: &mut Vec<u8>,
                     last: &mut String,
                     progress: &mut Option<&mut dyn FnMut(String)>| {
            let mut got = false;
            while let Ok(c) = erx.try_recv() {
                err.extend_from_slice(&c);
                got = true;
            }
            if got && let Some(p) = progress.as_mut() {
                let line = tail(&(self.decode)(err), 1);
                if line != *last {
                    *last = line.clone();
                    p(line);
                }
            }
        };
        let code = loop {
            drain(&mut err, &mut last, &mut progress);
            if let Some(code) = child.try_wait().map_err(other)? {
                break code;
            }
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = writer.join();
                return Err(Error::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let _ = writer.join();
        let stdout = out_reader.join().unwrap_or_default();
        let _ = err_reader.join();
        drain(&mut err, &mut last, &mut progress);
        Ok(Output {
            code,
            stdout,
            stderr: err,
            decode: self.decode,
        })
    }

    /// 作業ツリーで git を動かす。
    fn run(&self, workdir: &Path, args: &[&str]) -> Result<Output> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        self.run_raw(Some(workdir), &args, None, &[], None)
    }

    /// 動かして、成功しなければ失敗にする。
    fn run_ok(&self, workdir: &Path, args: &[&str]) -> Result<Output> {
        let out = self.run(workdir, args)?;
        if !out.ok() {
            return Err(out.fail());
        }
        Ok(out)
    }

    /// `dir` から上へたどってリポジトリを探す。
    pub fn discover(&self, dir: &Path) -> Option<RepoRoot> {
        // 一番上は `--show-cdup` (上へ戻る数) で、渡したパスの形のまま求める。
        // `--show-toplevel` は長い形のパスを返すので、Windows の短い名前 (RUNNER~1 など) や
        // ドライブの文字の大小で渡したときに、文書のパスと比べられなくなる
        let out = self
            .run(dir, &["rev-parse", "--show-cdup", "--absolute-git-dir"])
            .ok()?;
        if !out.ok() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout);
        let mut lines = s.lines().map(|l| l.trim_end_matches('\r'));
        let cdup = lines.next()?;
        let git_dir = os_path(lines.next()?);
        let up = |dir: &Path| -> Option<PathBuf> {
            let mut p = dir.to_path_buf();
            for c in cdup.split('/').filter(|c| !c.is_empty()) {
                if c != ".." || !p.pop() {
                    return None;
                }
            }
            Some(p)
        };
        let mut workdir = up(dir)?;
        // `dir` がリポジトリの中を指すリンクなら、リンクのある場所から上へ戻っても根に着かない
        if let Some(real) = std::fs::canonicalize(dir).ok().and_then(|d| up(&d))
            && std::fs::canonicalize(&workdir).ok().as_ref() != Some(&real)
        {
            let top = self.run(dir, &["rev-parse", "--show-toplevel"]).ok()?;
            let top = String::from_utf8_lossy(&top.stdout);
            workdir = os_path(top.lines().next()?.trim_end_matches('\r'));
        }
        let common_dir = common_dir(&git_dir);
        Some(RepoRoot {
            workdir,
            git_dir,
            common_dir,
        })
    }

    /// HEAD があるか (まだコミットのないリポジトリでは偽)。
    pub fn has_head(&self, workdir: &Path) -> Result<bool> {
        Ok(self
            .run(workdir, &["rev-parse", "-q", "--verify", "HEAD"])?
            .ok())
    }

    /// 状態 (ブランチ、upstream との差、変更の一覧)。
    pub fn status(&self, workdir: &Path) -> Result<Status> {
        let args: Vec<OsString> = [
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let out = self.run_raw(
            Some(workdir),
            &args,
            None,
            &[("GIT_OPTIONAL_LOCKS", "0")],
            None,
        )?;
        if !out.ok() {
            if out.code == Some(128) {
                return Err(Error::NotRepository);
            }
            return Err(out.fail());
        }
        parse_status(workdir, &out.stdout)
    }

    /// HEAD の状態。
    pub fn head(&self, workdir: &Path) -> Result<Head> {
        self.status(workdir).map(|s| s.head)
    }

    /// index のその項目 (mode と hash)。なければ `None`。
    fn index_entry(&self, workdir: &Path, rel: &str) -> Result<Option<(String, String)>> {
        let out = self.run_ok(workdir, &["ls-files", "--stage", "-z", "--", rel])?;
        // `<mode> <hash> <stage>\t<path>\0`。競合していれば stage 0 はない
        for rec in out.stdout.split(|b| *b == 0) {
            let s = String::from_utf8_lossy(rec);
            let Some((meta, _)) = s.split_once('\t') else {
                continue;
            };
            let mut it = meta.split(' ');
            let (Some(mode), Some(hash), Some(stage)) = (it.next(), it.next(), it.next()) else {
                continue;
            };
            if stage == "0" {
                return Ok(Some((mode.to_string(), hash.to_string())));
            }
        }
        Ok(None)
    }

    /// 内容を作業ツリーの形 (改行の変換とフィルタを当てたもの) で読む。
    fn worktree_blob(&self, workdir: &Path, rel: &str, hash: &str) -> Result<Vec<u8>> {
        let path = format!("--path={rel}");
        let out = self.run_ok(workdir, &["cat-file", "--filters", &path, hash])?;
        Ok(out.stdout)
    }

    /// index にある、そのファイルの内容 (作業ツリーの形)。index になければ `None`。
    pub fn index_blob(&self, workdir: &Path, path: &Path) -> Result<Option<Vec<u8>>> {
        let rel = rela(workdir, path)?;
        let Some((_, hash)) = self.index_entry(workdir, &rel)? else {
            return Ok(None);
        };
        self.worktree_blob(workdir, &rel, &hash).map(Some)
    }

    /// HEAD のコミットにある、そのファイルの内容 (作業ツリーの形)。なければ `None`。
    pub fn head_blob(&self, workdir: &Path, path: &Path) -> Result<Option<Vec<u8>>> {
        let rel = rela(workdir, path)?;
        if !self.has_head(workdir)? {
            return Ok(None);
        }
        let out = self.run_ok(workdir, &["ls-tree", "-z", "HEAD", "--", &rel])?;
        // `<mode> <type> <hash>\t<path>\0`
        let s = String::from_utf8_lossy(&out.stdout);
        let Some((meta, _)) = s.split_once('\t') else {
            return Ok(None);
        };
        let mut it = meta.split(' ');
        let (Some(_), Some(kind), Some(hash)) = (it.next(), it.next(), it.next()) else {
            return Ok(None);
        };
        if kind != "blob" {
            return Ok(None);
        }
        self.worktree_blob(workdir, &rel, hash).map(Some)
    }

    fn check_lock(&self, workdir: &Path) -> Result<()> {
        let dir = self
            .discover(workdir)
            .map(|r| r.git_dir)
            .unwrap_or_else(|| workdir.join(".git"));
        if dir.join("index.lock").exists() {
            return Err(Error::Locked);
        }
        Ok(())
    }

    /// 失敗が index のロックによるものなら `Locked` にする。
    fn lock_or(out: &Output) -> Error {
        let s = String::from_utf8_lossy(&out.stderr);
        if s.contains("index.lock") {
            Error::Locked
        } else {
            out.fail()
        }
    }

    /// 作業ツリーのファイルをステージする。ファイルがなければ index から消す (削除のステージ)。
    pub fn stage_path(&self, workdir: &Path, path: &Path) -> Result<()> {
        self.check_lock(workdir)?;
        let rel = rela(workdir, path)?;
        let out = self.run(workdir, &["add", "-A", "--", &rel])?;
        if !out.ok() {
            return Err(Self::lock_or(&out));
        }
        Ok(())
    }

    /// 渡した内容をステージする (ハンク単位のステージ。改行などは作業ツリーの形で渡す)。
    pub fn stage_content(&self, workdir: &Path, path: &Path, content: &[u8]) -> Result<()> {
        self.check_lock(workdir)?;
        let rel = rela(workdir, path)?;
        let p = format!("--path={rel}");
        let args: Vec<OsString> = ["hash-object", "-w", "--stdin", &p]
            .iter()
            .map(OsString::from)
            .collect();
        let out = self.run_raw(Some(workdir), &args, Some(content), &[], None)?;
        if !out.ok() {
            return Err(out.fail());
        }
        let hash = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let mode = self
            .index_entry(workdir, &rel)?
            .map_or_else(|| "100644".to_string(), |(m, _)| m);
        let info = format!("{mode},{hash},{rel}");
        let out = self.run(workdir, &["update-index", "--add", "--cacheinfo", &info])?;
        if !out.ok() {
            return Err(Self::lock_or(&out));
        }
        Ok(())
    }

    /// ステージを取り消す (index の項目を HEAD の内容に戻す。HEAD になければ index から消す)。
    pub fn unstage_path(&self, workdir: &Path, path: &Path) -> Result<()> {
        self.check_lock(workdir)?;
        let rel = rela(workdir, path)?;
        let out = if self.has_head(workdir)? {
            self.run(workdir, &["reset", "-q", "HEAD", "--", &rel])?
        } else {
            self.run(
                workdir,
                &["rm", "--cached", "-q", "--ignore-unmatch", "--", &rel],
            )?
        };
        if !out.ok() {
            return Err(Self::lock_or(&out));
        }
        Ok(())
    }

    /// index の内容でコミットする。`verify` が偽ならフックを飛ばす (`--no-verify`)。
    /// 返すのは新しいコミットの短いハッシュ。
    pub fn commit(&self, workdir: &Path, message: &str, verify: bool) -> Result<String> {
        self.check_lock(workdir)?;
        if !self.run(workdir, &["var", "GIT_COMMITTER_IDENT"])?.ok()
            || !self.run(workdir, &["var", "GIT_AUTHOR_IDENT"])?.ok()
        {
            return Err(Error::NoIdentity);
        }
        // マージの途中は、ステージした変更がなくてもマージのコミットを作れる (ADR-0075)
        if self.status(workdir)?.staged.is_empty()
            && !self
                .run(workdir, &["rev-parse", "-q", "--verify", "MERGE_HEAD"])?
                .ok()
        {
            return Err(Error::NothingStaged);
        }
        let mut msg = message.to_string();
        if !msg.ends_with('\n') {
            msg.push('\n');
        }
        let mut args: Vec<OsString> = ["commit", "-q", "--cleanup=whitespace", "-F", "-"]
            .iter()
            .map(OsString::from)
            .collect();
        if !verify {
            args.push("--no-verify".into());
        }
        let out = self.run_raw(Some(workdir), &args, Some(msg.as_bytes()), &[], None)?;
        if !out.ok() {
            return Err(Self::lock_or(&out));
        }
        let out = self.run_ok(workdir, &["rev-parse", "--short=7", "HEAD"])?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// 遠くと通信する操作の環境 (ssh に尋ねさせない。ADR-0069)。
    fn remote_env(&self, workdir: &Path) -> Vec<(&str, &str)> {
        let user_ssh = std::env::var_os("GIT_SSH_COMMAND").is_some()
            || std::env::var_os("GIT_SSH").is_some()
            || self
                .run(workdir, &["config", "--get", "core.sshCommand"])
                .is_ok_and(|o| o.ok());
        if user_ssh {
            Vec::new()
        } else {
            vec![("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")]
        }
    }

    /// 遠くと通信する操作を、進み具合を渡しながら動かす (成功したかは見ない)。
    fn run_remote_with(
        &self,
        workdir: &Path,
        args: &[&str],
        extra_env: &[(&str, &str)],
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<Output> {
        let mut all: Vec<OsString> = Vec::new();
        let mut env = self.remote_env(workdir);
        env.extend_from_slice(extra_env);
        // 部分的な clone では `run_progress` がどの操作にも足す
        if !self.lazy_fetch {
            for c in &self.remote_auth.config {
                all.push("-c".into());
                all.push(c.into());
            }
            env.extend(
                self.remote_auth
                    .env
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str())),
            );
        }
        all.extend(args.iter().map(OsString::from));
        self.run_progress(
            Some(workdir),
            &all,
            None,
            &env,
            Some(cancel),
            Some(progress),
        )
    }

    /// 遠くと通信する操作を動かし、成功しなければ失敗にする。
    fn run_remote(
        &self,
        workdir: &Path,
        args: &[&str],
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let out = self.run_remote_with(workdir, args, &[], progress, cancel)?;
        if !out.ok() {
            return Err(out.fail());
        }
        Ok(out.tail())
    }

    /// 今のブランチの remote から取ってくる (`git fetch`)。返すのは git の出力の最後の行たち。
    pub fn fetch(
        &self,
        workdir: &Path,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        self.fetch_with(workdir, false, progress, cancel)
    }

    /// fetch する。`prune` なら remote で消えたブランチを手元からも片付ける (v0.6.2)。
    pub fn fetch_with(
        &self,
        workdir: &Path,
        prune: bool,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let mut args = vec!["fetch", "--progress"];
        if prune {
            args.push("--prune");
        }
        self.run_remote(workdir, &args, progress, cancel)
    }

    /// push する。`set_upstream` が真なら `origin` に同じ名前で push して追跡を設定する。
    pub fn push(
        &self,
        workdir: &Path,
        set_upstream: bool,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let st = self.status(workdir)?;
        let branch = match &st.head {
            Head::Branch(b) => b.clone(),
            Head::Unborn(_) | Head::Detached(_) => return Err(Error::NoBranch),
        };
        if set_upstream {
            return self.run_remote(
                workdir,
                &["push", "--progress", "-u", "origin", &branch],
                progress,
                cancel,
            );
        }
        if st.ahead_behind.is_none() {
            return Err(Error::NoUpstream(branch));
        }
        self.run_remote(workdir, &["push", "--progress"], progress, cancel)
    }
}

/// `git status --porcelain=v2 -z --branch` の出力を読む。
fn parse_status(workdir: &Path, out: &[u8]) -> Result<Status> {
    let mut oid = String::new();
    let mut branch = String::new();
    let mut ahead_behind = None;
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut conflict_deleted = Vec::new();
    let mut recs = out.split(|b| *b == 0).peekable();
    let kind_of = |c: u8| match c {
        b'A' => Some(ChangeKind::Added),
        b'M' | b'T' => Some(ChangeKind::Modified),
        b'D' => Some(ChangeKind::Deleted),
        b'R' | b'C' => Some(ChangeKind::Added),
        _ => None,
    };
    while let Some(rec) = recs.next() {
        if rec.is_empty() {
            continue;
        }
        match rec[0] {
            b'#' => {
                let s = String::from_utf8_lossy(rec);
                if let Some(v) = s.strip_prefix("# branch.oid ") {
                    oid = v.to_string();
                } else if let Some(v) = s.strip_prefix("# branch.head ") {
                    branch = v.to_string();
                } else if let Some(v) = s.strip_prefix("# branch.ab ") {
                    let mut it = v.split(' ');
                    let a = it
                        .next()
                        .and_then(|x| x.trim_start_matches('+').parse().ok());
                    let b = it
                        .next()
                        .and_then(|x| x.trim_start_matches('-').parse().ok());
                    if let (Some(a), Some(b)) = (a, b) {
                        ahead_behind = Some((a, b));
                    }
                }
            }
            b'1' | b'2' => {
                // `1 XY sub mH mI mW hH hI path`、`2 XY sub mH mI mW hH hI Xscore path\0orig`
                let fields = if rec[0] == b'1' { 8 } else { 9 };
                let mut parts = rec.splitn(fields + 1, |b| *b == b' ');
                let _ = parts.next();
                let xy = parts.next().unwrap_or(b"..");
                let path = parts.nth(fields - 2).unwrap_or(b"");
                if rec[0] == b'2' {
                    let _ = recs.next(); // 元のパス
                }
                let p = join(workdir, path);
                if let Some(k) = xy.first().copied().and_then(kind_of) {
                    staged.push(Change {
                        path: p.clone(),
                        kind: k,
                    });
                }
                let y = xy.get(1).copied().unwrap_or(b'.');
                let k = match y {
                    b'D' => Some(ChangeKind::Deleted),
                    b'M' | b'T' | b'A' => Some(ChangeKind::Modified),
                    _ => None,
                };
                if let Some(k) = k {
                    unstaged.push(Change { path: p, kind: k });
                }
            }
            b'u' => {
                // `u XY sub m1 m2 m3 mW h1 h2 h3 path`
                let path = rec.splitn(11, |b| *b == b' ').nth(10).unwrap_or(b"");
                if rec.get(2..4).is_some_and(|xy| xy.contains(&b'D')) {
                    conflict_deleted.push(join(workdir, path));
                }
                unstaged.push(Change {
                    path: join(workdir, path),
                    kind: ChangeKind::Conflicted,
                });
            }
            b'?' => {
                unstaged.push(Change {
                    path: join(workdir, rec.get(2..).unwrap_or(b"")),
                    kind: ChangeKind::Untracked,
                });
            }
            _ => {}
        }
    }
    let head = if branch == "(detached)" {
        Head::Detached(oid.chars().take(7).collect())
    } else if oid == "(initial)" {
        Head::Unborn(branch)
    } else {
        Head::Branch(branch)
    };
    staged.sort_by(|a, b| a.path.cmp(&b.path));
    unstaged.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Status {
        head,
        ahead_behind,
        staged,
        unstaged,
        conflict_deleted,
    })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_extra;

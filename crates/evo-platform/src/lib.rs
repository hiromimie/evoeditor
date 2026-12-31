//! evoeditor の OS に依存する処理 (06)。
//!
//! ほかのクレートは trait だけを使う。windows-sys と crossterm はこのクレートの中だけで使い、
//! `unsafe` もここだけに置く (ADR-0035)。

pub mod filer;
pub mod fs;
pub mod http;
#[cfg(target_os = "macos")]
mod mac;
pub mod open;
pub mod process;
pub mod secret;
pub mod terminal;
pub mod volume;
pub mod vt;
pub mod watch;

#[cfg(not(windows))]
mod unix;
#[cfg(all(unix, feature = "pty"))]
mod unix_pty;
#[cfg(not(windows))]
mod unix_sys;
#[cfg(windows)]
mod win;

/// 疑似コンソールで子プロセスを動かす (試験だけで使う。機能 `pty`)。
#[cfg(all(unix, feature = "pty"))]
pub use unix_pty::Pty;
#[cfg(all(windows, feature = "pty"))]
pub use win::pty::Pty;

use std::path::{Path, PathBuf};

pub use fs::{
    DirEntry, FileSystem, FsError, FsErrorKind, FsResult, Meta, OsFs, ReadHandle, WriteHandle,
    now_file_time, read_file,
};
pub use http::{HttpClient, HttpResponse, UreqClient};
pub use open::open_url;
pub(crate) use process::reap;
pub use process::{
    ChildProcess, OsProcessSpawner, ProcessCommand, ProcessSpawner, find_program, run_setup,
};
pub use secret::{MemorySecretStore, SecretStore, os_secret_store};
pub use terminal::{
    Key, KeyMods, LEAVE_SEQ, MouseButton, MouseKind, TermEvent, TermInput, Terminal, open_terminal,
};
pub use volume::{Volume, VolumeKind};
pub use watch::{WatchEvent, WatchKind, Watcher, os_watcher, watchable};

/// クリップボード (06 §5)。
pub trait Clipboard: Send {
    /// 読む。読めなければ `None`。
    fn get(&mut self) -> Option<String>;
    /// 書く。書けたら真。
    fn set(&mut self, text: &str) -> bool;
}

/// OS のクリップボード。
#[derive(Debug, Default)]
pub struct OsClipboard {
    #[cfg(not(windows))]
    inner: unix_sys::Clip,
}

impl OsClipboard {
    /// 作る。
    pub fn new() -> Self {
        Self::default()
    }
}

impl Clipboard for OsClipboard {
    fn get(&mut self) -> Option<String> {
        #[cfg(windows)]
        {
            win::clipboard::get()
        }
        #[cfg(not(windows))]
        {
            self.inner.get()
        }
    }

    fn set(&mut self, text: &str) -> bool {
        // クリップボードの改行は、Windows は CRLF、ほかは LF が慣例 (06 §5、§9.2)
        #[cfg(windows)]
        {
            win::clipboard::set(&to_crlf(text))
        }
        #[cfg(not(windows))]
        {
            self.inner.set(&to_lf(text))
        }
    }
}

/// 改行を CRLF にそろえる。
pub fn to_crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 32);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\r\n");
            }
            '\n' => out.push_str("\r\n"),
            c => out.push(c),
        }
    }
    out
}

/// 改行を LF にそろえる。
pub fn to_lf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// 置き場所 (06 §6.1、ADR-0038、ADR-0041)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    /// 設定の場所 (実行ファイルの隣の `evoeditor-config\`、インストーラーで入れたら `%APPDATA%\evoeditor\`)
    pub config: PathBuf,
    /// PC ごとの場所 (`%LOCALAPPDATA%\evoeditor\`)
    pub local: PathBuf,
}

impl Dirs {
    /// 製品の名前から決める (`evoeditor` か `evoeditor-pro`)。
    ///
    /// Windows は実行ファイルの隣の `<product>-config\` と `%LOCALAPPDATA%\<product>\` (ADR-0041)。
    /// インストーラーで入れたときは、設定を `%APPDATA%\<product>\` に置く (ADR-0110)。
    /// Linux と macOS は、実行ファイルの隣に `<product>-config/` があればそこ (ポータブル)、なければ
    /// `$XDG_CONFIG_HOME/<product>/`。PC ごとの場所は `$XDG_STATE_HOME/<product>/` (06 §9.1)。
    pub fn detect(product: &str) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?.to_path_buf();
        let portable = dir.join(format!("{product}-config"));
        let var = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let home = || var("HOME");
        if cfg!(windows) {
            let base = var("LOCALAPPDATA")?;
            let config = if installed_by_setup(&dir) {
                var("APPDATA")?.join(product)
            } else {
                portable
            };
            return Some(Self {
                config,
                local: base.join(product),
            });
        }
        let config = if portable.is_dir() {
            portable
        } else {
            var("XDG_CONFIG_HOME")
                .filter(|p| p.is_absolute())
                .or_else(|| home().map(|h| h.join(".config")))?
                .join(product)
        };
        let state = var("XDG_STATE_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| home().map(|h| h.join(".local/state")))?;
        Some(Self {
            config,
            local: state.join(product),
        })
    }

    /// 決まった場所で作る (試験と `--config-dir` 用)。
    pub fn at(config: impl Into<PathBuf>, local: impl Into<PathBuf>) -> Self {
        Self {
            config: config.into(),
            local: local.into(),
        }
    }

    /// スワップの場所。
    pub fn swap(&self) -> PathBuf {
        self.local.join("swap")
    }

    /// 保存中の印の場所。
    pub fn markers(&self) -> PathBuf {
        self.local.join("markers")
    }

    /// ログの場所。
    pub fn logs(&self) -> PathBuf {
        self.local.join("logs")
    }
}

/// Windows のインストーラーで入れたフォルダか (06 §6.1、ADR-0110)。
///
/// インストーラーだけが、実行ファイルの隣に印のファイル `package-type` (中身は `setup`) を置く。
/// zip を展開した場所にはないので、今までどおりポータブルとして動く。
pub fn installed_by_setup(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("package-type")).is_ok_and(|s| s.trim() == "setup")
}

/// フォルダに書き込めるかを、小さなファイルを作って消して確かめる。
pub fn is_writable_dir(fs: &dyn FileSystem, dir: &Path) -> bool {
    if fs.create_dir_all(dir, false).is_err() {
        return false;
    }
    let probe = dir.join(format!(".evoeditor-probe-{}.tmp", std::process::id()));
    match fs.create_new(&probe) {
        Ok(h) => {
            drop(h);
            let _ = fs.remove(&probe);
            true
        }
        Err(_) => false,
    }
}

/// OS の表示言語 (BCP 47 の形。06 §2 の Locale)。
pub fn system_language() -> Option<String> {
    sys_locale::get_locale()
}

/// OS の名前と版 (`Windows 11 (10.0.26100)`、`Ubuntu 24.04 LTS (Linux 6.8.0)` の形。05 §2.11)。
pub fn os_version() -> Option<String> {
    #[cfg(windows)]
    {
        win::process::os_version()
    }
    #[cfg(not(windows))]
    {
        unix_sys::os_version()
    }
}

/// 端末のアプリの名前。端末が環境変数で名乗るものを使う (05 §2.11)。
pub fn terminal_name() -> Option<String> {
    terminal_name_from(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

fn terminal_name_from(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    if let Some(name) = var("TERM_PROGRAM") {
        return Some(match var("TERM_PROGRAM_VERSION") {
            Some(v) => format!("{name} {v}"),
            None => name,
        });
    }
    if var("WT_SESSION").is_some() {
        return Some("Windows Terminal".into());
    }
    var("TERM")
}

/// プロセスの識別 (番号と作成時刻。04 §6)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessIdentity {
    /// プロセス番号
    pub pid: u32,
    /// 作成時刻 (OS の値)
    pub created: u64,
}

impl ProcessIdentity {
    /// このプロセス。
    pub fn current() -> Self {
        #[cfg(windows)]
        {
            let (pid, created) = win::process::current();
            Self { pid, created }
        }
        #[cfg(not(windows))]
        {
            let (pid, created) = unix_sys::current();
            Self { pid, created }
        }
    }

    /// まだ動いているか (番号が再利用されていても、作成時刻が違えば偽)。
    pub fn is_alive(&self) -> bool {
        #[cfg(windows)]
        {
            win::process::is_alive(self.pid, self.created)
        }
        #[cfg(not(windows))]
        {
            unix_sys::is_alive(self.pid, self.created)
        }
    }
}

/// メモリの使用量 (ワーキングセットの最大値、コミットの大きさ。バイト)。測れなければ `None` (09 §5)。
pub fn memory_usage() -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        win::process::memory()
    }
    #[cfg(not(windows))]
    {
        unix_sys::memory()
    }
}

/// 空いたメモリを、少し後に別のスレッドで OS へ返す (NFR-206、ADR-0114)。大きな文書を閉じた後に呼ぶ。
///
/// glibc は、小さな確保の多い本文や構文の木を解放しても、OS へ返さずに持ち続けることがある。
/// ほかの OS の割り当て器は自分で返すので、何もしない。
pub fn trim_memory_soon() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static WAITING: AtomicBool = AtomicBool::new(false);
        // 続けて閉じたときは、1回にまとめる
        if WAITING.swap(true, Ordering::AcqRel) {
            return;
        }
        let r = std::thread::Builder::new()
            .name("evo-trim".into())
            .spawn(|| {
                // ほかのスレッドが、閉じた文書の写しを手放すのを待つ
                std::thread::sleep(std::time::Duration::from_millis(300));
                WAITING.store(false, Ordering::Release);
                unix_sys::trim_memory();
            });
        if r.is_err() {
            WAITING.store(false, Ordering::Release);
        }
    }
}

/// コンソールを閉じる、ログオフ、シャットダウンの通知を受ける (06 §6.2)。Linux と macOS では SIGHUP と
/// SIGTERM で、関数が戻ったら端末を戻して終わる (06 §9.2)。
/// 渡した関数は別のスレッドで呼ばれ、数秒のうちに戻らなければならない。
pub fn set_close_handler(f: Box<dyn Fn() + Send + Sync>) -> bool {
    #[cfg(windows)]
    {
        win::process::set_close_handler(f)
    }
    #[cfg(not(windows))]
    {
        unix_sys::set_close_handler(f)
    }
}

/// 内容のハッシュ (xxh3、64 ビット)。ストリームで計算する。
#[derive(Clone)]
pub struct ContentHasher(xxhash_rust::xxh3::Xxh3);

impl std::fmt::Debug for ContentHasher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ContentHasher")
    }
}

impl Default for ContentHasher {
    fn default() -> Self {
        Self(xxhash_rust::xxh3::Xxh3::new())
    }
}

impl ContentHasher {
    /// 作る。
    pub fn new() -> Self {
        Self::default()
    }

    /// 足す。
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    /// 結果。
    pub fn finish(&self) -> u64 {
        self.0.digest()
    }

    /// 1回で計算する。
    pub fn hash(bytes: &[u8]) -> u64 {
        xxhash_rust::xxh3::xxh3_64(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf() {
        assert_eq!(to_crlf("a\nb\r\nc\rd"), "a\r\nb\r\nc\r\nd");
    }

    #[test]
    fn lf() {
        assert_eq!(to_lf("a\nb\r\nc\rd"), "a\nb\nc\nd");
    }

    #[test]
    fn setup_mark_is_read() {
        let dir = std::env::var_os("EVO_TMP")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(format!("evo-setup-mark-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!installed_by_setup(&dir));
        std::fs::write(dir.join("package-type"), "deb\n").unwrap();
        assert!(!installed_by_setup(&dir));
        std::fs::write(dir.join("package-type"), "setup\r\n").unwrap();
        assert!(installed_by_setup(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hasher_streams() {
        let mut h = ContentHasher::new();
        h.update(b"ab");
        h.update(b"c");
        assert_eq!(h.finish(), ContentHasher::hash(b"abc"));
    }

    #[test]
    fn os_version_is_known() {
        let v = os_version().expect("OS の版");
        if cfg!(windows) {
            assert!(v.starts_with("Windows ") && v.contains("(10.0."), "{v}");
        } else if cfg!(target_os = "linux") {
            assert!(v.contains("(Linux "), "{v}");
        } else if cfg!(target_os = "macos") {
            assert!(v.starts_with("macOS "), "{v}");
        }
    }

    #[test]
    fn terminal_names() {
        let name = |vars: &[(&str, &str)]| {
            terminal_name_from(|k| {
                vars.iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| (*v).to_owned())
            })
        };
        let wt = ("WT_SESSION", "x");
        let term = ("TERM", "xterm-256color");
        assert_eq!(
            name(&[
                ("TERM_PROGRAM", "tmux"),
                ("TERM_PROGRAM_VERSION", "3.4"),
                wt
            ])
            .as_deref(),
            Some("tmux 3.4")
        );
        assert_eq!(name(&[wt, term]).as_deref(), Some("Windows Terminal"));
        assert_eq!(name(&[term]).as_deref(), Some("xterm-256color"));
        assert_eq!(name(&[]), None);
    }

    #[test]
    fn identity() {
        let me = ProcessIdentity::current();
        assert!(me.is_alive());
        let other = ProcessIdentity {
            pid: me.pid,
            created: me.created.wrapping_add(1),
        };
        assert!(!other.is_alive());
    }
}

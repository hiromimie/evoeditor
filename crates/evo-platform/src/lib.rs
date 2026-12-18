//! evoeditor の OS に依存する処理 (06)。
//!
//! ほかのクレートは trait だけを使う。windows-sys と crossterm はこのクレートの中だけで使い、
//! `unsafe` もここだけに置く (ADR-0035)。

pub mod fs;
pub mod terminal;
pub mod vt;
pub mod watch;

#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod win;

/// 疑似コンソールで子プロセスを動かす (試験だけで使う。機能 `pty`)。
#[cfg(all(windows, feature = "pty"))]
pub use win::pty::Pty;

use std::path::{Path, PathBuf};

pub use fs::{
    DirEntry, FileSystem, FsError, FsErrorKind, FsResult, Meta, OsFs, ReadHandle, WriteHandle,
    now_file_time,
};
pub use terminal::{
    Key, KeyMods, LEAVE_SEQ, MouseButton, MouseKind, TermEvent, TermInput, Terminal, open_terminal,
};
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
    mem: String,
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
            Some(self.mem.clone())
        }
    }

    fn set(&mut self, text: &str) -> bool {
        // クリップボードの改行は CRLF が慣例 (06 §5)
        let crlf = to_crlf(text);
        #[cfg(windows)]
        {
            win::clipboard::set(&crlf)
        }
        #[cfg(not(windows))]
        {
            self.mem = crlf;
            true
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

/// 置き場所 (06 §6.1、ADR-0038、ADR-0041)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    /// 設定の場所 (実行ファイルの隣の `evoeditor-config\`)
    pub config: PathBuf,
    /// PC ごとの場所 (`%LOCALAPPDATA%\evoeditor\`)
    pub local: PathBuf,
}

impl Dirs {
    /// 製品の名前から決める (`evoeditor` か `evoeditor-pro`)。
    pub fn detect(product: &str) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?.to_path_buf();
        let config = dir.join(format!("{product}-config"));
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("XDG_STATE_HOME").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
        Some(Self {
            config,
            local: base.join(product),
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
            Self {
                pid: std::process::id(),
                created: 0,
            }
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
            self.pid == std::process::id()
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
        None
    }
}

/// コンソールを閉じる、ログオフ、シャットダウンの通知を受ける (06 §6.2)。
/// 渡した関数は別のスレッドで呼ばれ、数秒のうちに戻らなければならない。
pub fn set_close_handler(f: Box<dyn Fn() + Send + Sync>) -> bool {
    #[cfg(windows)]
    {
        win::process::set_close_handler(f)
    }
    #[cfg(not(windows))]
    {
        let _ = f;
        false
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
    fn hasher_streams() {
        let mut h = ContentHasher::new();
        h.update(b"ab");
        h.update(b"c");
        assert_eq!(h.finish(), ContentHasher::hash(b"abc"));
    }

    #[test]
    fn identity() {
        let me = ProcessIdentity::current();
        assert!(me.is_alive());
        let other = ProcessIdentity {
            pid: me.pid,
            created: me.created.wrapping_add(1),
        };
        if cfg!(windows) {
            assert!(!other.is_alive());
        }
    }
}

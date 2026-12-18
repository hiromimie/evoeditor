//! ファイルの監視 (06 §2 の `Watcher`。04 §5.6)。
//!
//! 開いている文書のファイルの親のフォルダを再帰なしで監視し、パスと種類だけを返す。
//! どの文書のファイルかの絞り込みと、変わったかの確かめは Core が行う。

use std::path::{Path, PathBuf};

use notify::event::{AccessKind, AccessMode, EventKind, ModifyKind};

/// 監視の通知の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchKind {
    /// 変わった (作られた、書かれた)
    Changed,
    /// 消えた
    Removed,
    /// 名前が変わった
    Renamed,
    /// 監視があふれた (どれが変わったか分からない)
    Overflow,
}

/// 監視の通知。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchEvent {
    /// パス。`None` は監視があふれた
    pub path: Option<PathBuf>,
    /// 種類
    pub kind: WatchKind,
}

/// ファイルの監視。
pub trait Watcher: Send {
    /// 監視するフォルダを置き換える (再帰なし)。監視できない場所 (`watchable`) は外す。
    fn set_dirs(&mut self, dirs: &[PathBuf]);
    /// いま監視しているフォルダ。
    fn dirs(&self) -> &[PathBuf];
}

/// OS の監視を作る。通知は監視のスレッドから `callback` に届く。作れなければ `None`。
pub fn os_watcher(callback: Box<dyn Fn(WatchEvent) + Send>) -> Option<Box<dyn Watcher>> {
    let handler = move |res: notify::Result<notify::Event>| match res {
        Ok(ev) => {
            if ev.need_rescan() {
                callback(WatchEvent {
                    path: None,
                    kind: WatchKind::Overflow,
                });
                return;
            }
            let Some(kind) = kind_of(&ev.kind) else {
                return;
            };
            for path in ev.paths {
                callback(WatchEvent {
                    path: Some(path),
                    kind,
                });
            }
        }
        // 監視の失敗はどれが変わったか分からないので、あふれたのと同じに扱う
        Err(_) => callback(WatchEvent {
            path: None,
            kind: WatchKind::Overflow,
        }),
    };
    let inner = notify::recommended_watcher(handler).ok()?;
    Some(Box::new(OsWatcher {
        inner,
        dirs: Vec::new(),
    }))
}

fn kind_of(k: &EventKind) -> Option<WatchKind> {
    match k {
        EventKind::Create(_) => Some(WatchKind::Changed),
        EventKind::Modify(ModifyKind::Name(_)) => Some(WatchKind::Renamed),
        EventKind::Modify(_) => Some(WatchKind::Changed),
        EventKind::Remove(_) => Some(WatchKind::Removed),
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => Some(WatchKind::Changed),
        EventKind::Any | EventKind::Other => Some(WatchKind::Changed),
        EventKind::Access(_) => None,
    }
}

struct OsWatcher {
    inner: notify::RecommendedWatcher,
    dirs: Vec<PathBuf>,
}

impl Watcher for OsWatcher {
    fn set_dirs(&mut self, dirs: &[PathBuf]) {
        use notify::Watcher as _;
        let want: Vec<&PathBuf> = dirs.iter().filter(|d| watchable(d)).collect();
        for d in &self.dirs {
            if !want.contains(&d) {
                let _ = self.inner.unwatch(d);
            }
        }
        let mut now = Vec::with_capacity(want.len());
        for d in want {
            if self.dirs.contains(d)
                || self
                    .inner
                    .watch(d, notify::RecursiveMode::NonRecursive)
                    .is_ok()
            {
                now.push(d.clone());
            }
        }
        self.dirs = now;
    }

    fn dirs(&self) -> &[PathBuf] {
        &self.dirs
    }
}

/// 監視できる場所か。ネットワークドライブ、WSL の DrvFs (UNC で見える)、取り外せるドライブは
/// 監視しない (04 §5.6)。Linux では NFS、SMB、FUSE (sshfs など)、9P などを監視しない (06 §9.2)。そこは画面に戻ったときと保存の直前だけ確かめる。
pub fn watchable(path: &Path) -> bool {
    #[cfg(windows)]
    {
        crate::win::fs::local_fixed_drive(path)
    }
    #[cfg(not(windows))]
    {
        !crate::unix_sys::is_network_fs(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        use notify::event::{CreateKind, RemoveKind, RenameMode};
        assert_eq!(
            kind_of(&EventKind::Create(CreateKind::File)),
            Some(WatchKind::Changed)
        );
        assert_eq!(
            kind_of(&EventKind::Modify(ModifyKind::Name(RenameMode::Both))),
            Some(WatchKind::Renamed)
        );
        assert_eq!(
            kind_of(&EventKind::Remove(RemoveKind::File)),
            Some(WatchKind::Removed)
        );
        assert_eq!(kind_of(&EventKind::Access(AccessKind::Read)), None);
    }

    #[test]
    fn os_watcher_reports_writes_in_watched_dir() {
        let base = std::env::var_os("EVO_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let mut w = os_watcher(Box::new(move |e| {
            let _ = tx.lock().unwrap().send(e);
        }))
        .expect("監視を作れる");
        w.set_dirs(std::slice::from_ref(&dir));
        assert_eq!(w.dirs(), std::slice::from_ref(&dir));
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut seen = false;
        while let Ok(e) =
            rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
        {
            if e.path
                .as_deref()
                .is_some_and(|p| p.file_name() == file.file_name())
            {
                seen = true;
                break;
            }
        }
        w.set_dirs(&[]);
        assert!(w.dirs().is_empty());
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(seen, "書き込みの通知が来る");
    }

    #[cfg(windows)]
    #[test]
    fn unc_is_not_watchable() {
        assert!(!watchable(Path::new(r"\\server\share\a.txt")));
        assert!(!watchable(Path::new(r"\\wsl.localhost\Ubuntu\home")));
        assert!(!watchable(Path::new(r"\\?\UNC\server\share")));
    }
}

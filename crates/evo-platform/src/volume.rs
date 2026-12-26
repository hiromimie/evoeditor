//! ごみ箱、ドライブの一覧、ボリュームの判定 (06 §6.7、ADR-0056)。

use std::path::{Path, PathBuf};

use crate::fs::{FsError, FsErrorKind, FsResult};

/// ドライブ (Linux はマウント) の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VolumeKind {
    /// 固定のディスク
    Fixed,
    /// 取り外せるドライブ (USB メモリなど)
    Removable,
    /// ネットワーク
    Network,
    /// CD や DVD
    Optical,
    /// RAM ディスク
    Ram,
    /// 分からない
    Unknown,
}

/// ドライブの一覧の1件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// 一番上のフォルダ (`C:\`、`/`、`/media/usb` など)
    pub root: PathBuf,
    /// 種類
    pub kind: VolumeKind,
}

/// ドライブとマウントの一覧。ラベルは読まない (応答しないドライブで固まらないため)。
pub fn list() -> Vec<Volume> {
    #[cfg(windows)]
    {
        crate::win::volume::list()
    }
    #[cfg(not(windows))]
    {
        unix::list()
    }
}

/// ラベルを読む。中身がない (CD が入っていないなど) か読めなければ `None`。ラベルがなければ空。
pub fn label(root: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        crate::win::volume::label(root)
    }
    #[cfg(not(windows))]
    {
        std::fs::read_dir(root).ok()?;
        Some(String::new())
    }
}

/// ごみ箱へ送れる場所か。Windows は固定のディスク、Linux はホームのごみ箱と同じファイルシステム、
/// macOS はネットワークでも読み取り専用でもないボリューム。
pub fn can_trash(path: &Path) -> bool {
    #[cfg(windows)]
    {
        crate::win::volume::can_trash(path)
    }
    #[cfg(not(windows))]
    {
        unix::can_trash(path)
    }
}

/// ごみ箱へ送る。
pub fn trash(path: &Path) -> FsResult<()> {
    #[cfg(windows)]
    {
        crate::win::volume::trash(path)
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        let r = crate::mac::trash(path);
        #[cfg(not(target_os = "macos"))]
        let r = trash::delete(path);
        r.map_err(|e| FsError {
            kind: FsErrorKind::Other,
            code: None,
            message: e.to_string(),
        })
    }
}

/// ボリュームの識別 (同じボリュームかを比べる)。分からなければ `None`。
pub fn volume_id(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        crate::win::volume::volume_id(path)
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::MetadataExt;
        existing(path).and_then(|p| std::fs::metadata(p).ok().map(|m| m.dev()))
    }
}

/// 中身ごと完全に消す (ファイルならそのファイル)。
pub fn remove_all(path: &Path) -> FsResult<()> {
    let m = std::fs::symlink_metadata(path)?;
    if m.is_dir() {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// 中身の合計 (フォルダなら下も含む) が `limit` バイトを超えるか。超えたら数えるのをやめる。
/// リンクの先は数えない。
#[cfg(any(windows, test))]
pub(crate) fn larger_than(path: &Path, limit: u64) -> bool {
    let mut left = limit;
    let mut todo = vec![path.to_path_buf()];
    while let Some(p) = todo.pop() {
        let Ok(m) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if m.is_dir() {
            let entries = std::fs::read_dir(&p).into_iter().flatten().flatten();
            todo.extend(entries.map(|e| e.path()));
        } else {
            match left.checked_sub(m.len()) {
                Some(n) => left = n,
                None => return true,
            }
        }
    }
    false
}

/// あるパスか、その一番近い親。
#[cfg(not(windows))]
fn existing(path: &Path) -> Option<&Path> {
    path.ancestors().find(|a| a.exists())
}

#[allow(dead_code)]
fn unsupported() -> FsError {
    FsError::new(FsErrorKind::Other)
}

#[cfg(not(windows))]
mod unix {
    use super::{Volume, VolumeKind, existing};
    #[cfg(not(target_os = "macos"))]
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};

    pub(super) fn list() -> Vec<Volume> {
        let mut out = vec![Volume {
            root: PathBuf::from("/"),
            kind: VolumeKind::Fixed,
        }];
        if let Some(h) = std::env::var_os("HOME").map(PathBuf::from)
            && h.is_absolute()
            && h != Path::new("/")
        {
            out.push(Volume {
                root: h,
                kind: VolumeKind::Fixed,
            });
        }
        out.extend(mounted());
        let mut seen = std::collections::HashSet::new();
        out.retain(|v| seen.insert(v.root.clone()));
        out
    }

    #[cfg(target_os = "macos")]
    fn mounted() -> Vec<Volume> {
        crate::mac::volumes()
    }

    #[cfg(not(target_os = "macos"))]
    fn mounted() -> Vec<Volume> {
        let mut out = Vec::new();
        let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
        for line in mounts.lines() {
            let mut it = line.split_whitespace();
            let (Some(_dev), Some(dir), Some(fstype)) = (it.next(), it.next(), it.next()) else {
                continue;
            };
            // /proc/self/mounts は空白などを \040 の形で書く
            let dir = unescape(dir);
            let under = |p: &str| dir.starts_with(p) && dir.len() > p.len();
            if !(under("/mnt/") || under("/media/") || under("/run/media/")) {
                continue;
            }
            let kind = if matches!(
                fstype,
                "nfs" | "nfs4" | "cifs" | "smb3" | "smbfs" | "fuse.sshfs" | "9p"
            ) {
                VolumeKind::Network
            } else if fstype == "iso9660" || fstype == "udf" {
                VolumeKind::Optical
            } else if dir.starts_with("/media/") || dir.starts_with("/run/media/") {
                VolumeKind::Removable
            } else {
                VolumeKind::Fixed
            };
            let root = PathBuf::from(dir);
            out.push(Volume { root, kind });
        }
        out
    }

    #[cfg(any(not(target_os = "macos"), test))]
    fn unescape(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\'
                && i + 3 < b.len()
                && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
            {
                let n = (b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0');
                out.push(n);
                i += 4;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn can_trash(path: &Path) -> bool {
        existing(path).is_some_and(crate::mac::can_trash)
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn can_trash(path: &Path) -> bool {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
        let Some(data) = data else {
            return false;
        };
        let dev = |p: &Path| existing(p).and_then(|e| std::fs::metadata(e).ok().map(|m| m.dev()));
        match (dev(path), dev(&data)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn unescapes_mount_points() {
            assert_eq!(super::unescape(r"/media/a\040b"), "/media/a b");
            assert_eq!(super::unescape(r"/mnt/x\\y"), r"/mnt/x\\y");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_limit_counts_the_whole_folder() {
        let dir = std::env::var_os("EVO_TMP")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(format!("evo-larger-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a"), [0; 600]).unwrap();
        std::fs::write(dir.join("sub").join("b"), [0; 400]).unwrap();
        assert!(!larger_than(&dir, 1000));
        assert!(larger_than(&dir, 999));
        assert!(!larger_than(&dir.join("a"), 600));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

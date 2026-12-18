//! パスの比べ方 (04 §1.5、ADR-0057)。
//!
//! Core の中でパスを比べるときは、ここの関数だけを使う。Windows は大文字と小文字を区別せずに
//! 比べ、ほかの OS はそのまま比べる。どちらも部品 (フォルダの名前) の単位で比べる。
//! 同じファイルかどうかの厳密な判定 (ファイル ID。06 §3.1) は evo-app と evo-platform が行う。

use std::path::{Path, PathBuf};

/// 比べるための形。
pub fn key(p: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(p.to_string_lossy().to_lowercase())
    } else {
        p.to_path_buf()
    }
}

/// 同じパスか。
pub fn same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        key(a) == key(b)
    } else {
        a == b
    }
}

/// `path` が `base` と同じか、その下にあるか。
pub fn within(path: &Path, base: &Path) -> bool {
    if cfg!(windows) {
        key(path).starts_with(key(base))
    } else {
        path.starts_with(base)
    }
}

/// `base` から見た `path` の相対の形。`base` の下になければ `None`。
pub fn relative(path: &Path, base: &Path) -> Option<PathBuf> {
    if !within(path, base) {
        return None;
    }
    Some(path.components().skip(base.components().count()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_by_components() {
        let base = Path::new("/a/b");
        assert!(same(Path::new("/a/b"), base));
        assert!(within(Path::new("/a/b"), base));
        assert!(within(Path::new("/a/b/c.txt"), base));
        assert!(!within(Path::new("/a/bc"), base));
        assert_eq!(
            relative(Path::new("/a/b/c/d.txt"), base),
            Some(PathBuf::from("c/d.txt"))
        );
        assert_eq!(relative(Path::new("/a/b"), base), Some(PathBuf::new()));
        assert_eq!(relative(Path::new("/x"), base), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_ignores_case() {
        let base = Path::new(r"C:\Work\Repo");
        assert!(same(Path::new(r"c:\work\repo"), base));
        assert!(within(Path::new(r"c:\WORK\repo\src\a.rs"), base));
        assert_eq!(
            relative(Path::new(r"c:\work\REPO\src\a.rs"), base),
            Some(PathBuf::from(r"src\a.rs"))
        );
    }
}

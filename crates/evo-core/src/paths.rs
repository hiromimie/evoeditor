//! パスの比べ方 (04 §1.5、ADR-0057)。
//!
//! Core の中でパスを比べるときは、ここの関数だけを使う。Windows と macOS は大文字と小文字を区別せずに
//! 比べ、ほかの OS はそのまま比べる。macOS では、濁点などを分けて書いた名前 (Finder で付けた名前) と
//! 合わせて書いた名前も同じとみなす (06 §9.3)。どちらも部品 (フォルダの名前) の単位で比べる。
//! 同じファイルかどうかの厳密な判定 (ファイル ID。06 §3.1) は evo-app と evo-platform が行う。

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// 名前の書き方の違いをならして比べる OS か。
const FOLDS: bool = cfg!(any(windows, target_os = "macos"));

/// 比べるための形。
pub fn key(p: &Path) -> PathBuf {
    if FOLDS {
        PathBuf::from(compose(&p.to_string_lossy()).to_lowercase())
    } else {
        p.to_path_buf()
    }
}

/// macOS では、分けて書いた濁点などを合わせる (NFC)。ほかの OS ではそのまま。
pub fn compose(s: &str) -> std::borrow::Cow<'_, str> {
    #[cfg(target_os = "macos")]
    if !s.is_ascii() {
        use unicode_normalization::UnicodeNormalization;
        return s.nfc().collect::<String>().into();
    }
    s.into()
}

/// 同じパスか。
pub fn same(a: &Path, b: &Path) -> bool {
    if FOLDS {
        a == b || key(a) == key(b)
    } else {
        a == b
    }
}

/// `path` が `base` と同じか、その下にあるか。
#[expect(clippy::disallowed_methods, reason = "ここが比べ方の1か所")]
pub fn within(path: &Path, base: &Path) -> bool {
    if FOLDS {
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

impl crate::core::Core {
    /// 入力欄やコマンドの引数のパス。相対なら、ツリーの根か今の文書のフォルダから。
    pub(crate) fn input_path(&self, text: &str) -> PathBuf {
        let base = self.tree_root().map(Path::to_path_buf).or_else(|| {
            (!self.docs.is_empty() && !self.views.is_empty())
                .then(|| self.main().path.as_deref()?.parent().map(Path::to_path_buf))
                .flatten()
        });
        from_input(text, base.as_deref())
    }
}

/// 入力されたパスを、使える形にする (入力欄、コマンドの引数、保存したセッション)。
///
/// - Windows の `E:` だけは `E:\`、`E:foo` (ドライブの今のフォルダからの相対) は `E:\foo` とみなす。
///   エディタはプロセスの作業フォルダに頼らないため。
/// - 相対のパスは `base` (今のフォルダ) からのパスにする。`base` がなければそのまま。
/// - `.` と `..` を字面で畳む。
pub fn from_input(text: &str, base: Option<&Path>) -> PathBuf {
    from_input_as(text, base, cfg!(windows))
}

fn from_input_as(text: &str, base: Option<&Path>, windows: bool) -> PathBuf {
    let text = text.trim();
    let fixed;
    let text = if windows {
        let b = text.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            let rest = &text[2..];
            if rest.starts_with(['\\', '/']) {
                text
            } else {
                fixed = format!("{}:\\{rest}", text[..1].to_ascii_uppercase());
                &fixed
            }
        } else {
            text
        }
    } else {
        text
    };
    let p = Path::new(text);
    let rooted = if windows {
        let b = text.as_bytes();
        (b.len() >= 3 && b[1] == b':') || text.starts_with("\\\\") || text.starts_with("//")
    } else {
        p.has_root()
    };
    let joined = match base {
        Some(b) if !rooted && !text.is_empty() => b.join(p),
        _ => p.to_path_buf(),
    };
    normalize(&joined)
}

/// `.` と `..` を字面で畳む (根より上には出ない)。
fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// 名前の順: 大文字と小文字を区別せず、数字の並びは数の大きさで比べる。
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut x = a.chars().peekable();
    let mut y = b.chars().peekable();
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let n = take_digits(&mut x);
                let m = take_digits(&mut y);
                let (nt, mt) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = nt
                    .len()
                    .cmp(&mt.len())
                    .then_with(|| nt.cmp(mt))
                    .then_with(|| n.len().cmp(&m.len()));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

fn take_digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_paths() {
        // Windows のドライブだけ、ドライブからの相対
        assert_eq!(from_input_as("e:", None, true), PathBuf::from("E:\\"));
        assert_eq!(
            from_input_as("e:sources\\evoeditor", None, true),
            PathBuf::from("E:\\sources\\evoeditor")
        );
        assert_eq!(
            from_input_as(" C:\\x ", Some(Path::new("D:\\y")), true),
            PathBuf::from("C:\\x")
        );
        // 相対は今のフォルダから
        assert_eq!(
            from_input_as("a/../b.txt", Some(Path::new("/w")), false),
            PathBuf::from("/w/b.txt")
        );
        assert_eq!(
            from_input_as("/x/./y", Some(Path::new("/w")), false),
            PathBuf::from("/x/y")
        );
        assert_eq!(from_input_as("x", None, false), PathBuf::from("x"));
    }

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

    /// 大文字と小文字、濁点の書き方が違っても同じとみなす。
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_ignores_case_and_decomposition() {
        let base = Path::new("/Users/me/プログラム");
        let nfd = Path::new("/users/me/フ\u{309A}ロク\u{3099}ラム/カ\u{3099}.txt");
        assert!(within(nfd, base));
        assert!(same(nfd, &base.join("ガ.TXT")));
        assert_eq!(relative(nfd, base), Some(PathBuf::from("カ\u{3099}.txt")));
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

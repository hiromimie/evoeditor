//! evo-workspace: ファイルツリーのフォルダの読み込み、並べ方、ファイルの操作 (05 §2.7)。
//!
//! evo-platform の `FileSystem` の trait だけを使う (02 §4.1)。evo-app がジョブのスレッドで呼ぶ。

use std::cmp::Ordering;
use std::path::Path;

use evo_core::jobs::{DirListing, FileOp, FileOpError, TreeEntry};
use evo_platform::{FileSystem, FsErrorKind};

/// 1つのフォルダで出す項目の上限 (残りは「ほか N 件」にまとめる)。
pub const MAX_ENTRIES: usize = 10_000;

/// フォルダの中身を読み、隠す名前を除いて並べる。
pub fn list_dir(
    fs: &dyn FileSystem,
    dir: &Path,
    root: &Path,
    exclude: &[String],
) -> Result<DirListing, String> {
    let raw = fs.list_dir(dir).map_err(|e| e.message)?;
    let root_real = fs.final_path(root).unwrap_or_else(|_| root.to_path_buf());
    let mut entries: Vec<TreeEntry> = raw
        .into_iter()
        .filter(|e| !exclude.iter().any(|x| x == &e.name))
        .map(|e| {
            let link = e.is_link.then(|| {
                // 先が根の外なら印を付ける (先が読めなければ外とみなす)
                fs.final_path(&dir.join(&e.name))
                    .map_or(true, |p| !p.starts_with(&root_real))
            });
            TreeEntry {
                name: e.name,
                is_dir: e.is_dir,
                link,
                offline: e.offline,
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
    let more = entries.len().saturating_sub(MAX_ENTRIES);
    entries.truncate(MAX_ENTRIES);
    Ok(DirListing { entries, more })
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

/// ファイルの操作を行う。
pub fn file_op(fs: &dyn FileSystem, op: &FileOp) -> Result<(), FileOpError> {
    let conv = |e: evo_platform::FsError| match e.kind {
        FsErrorKind::Exists => FileOpError::Exists,
        _ => FileOpError::Other(e.message),
    };
    match op {
        FileOp::CreateFile(p) => {
            if fs.exists(p) {
                return Err(FileOpError::Exists);
            }
            fs.create_new(p).map(drop).map_err(conv)
        }
        FileOp::CreateDir(p) => {
            if fs.exists(p) {
                return Err(FileOpError::Exists);
            }
            fs.create_dir_all(p, false).map_err(conv)
        }
        FileOp::Rename { from, to } => {
            // 大文字と小文字だけを変える名前の変更は、同じものを指していても許す
            let same = fs
                .final_path(from)
                .ok()
                .zip(fs.final_path(to).ok())
                .is_some_and(|(a, b)| a == b);
            if fs.exists(to) && !same {
                return Err(FileOpError::Exists);
            }
            fs.rename(from, to, false).map_err(conv)
        }
        _ => Err(FileOpError::Other(String::new())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_testkit::FakeFs;
    use std::path::PathBuf;

    #[test]
    fn natural_order() {
        let mut v = vec!["b10", "B2", "a", "b1", "_x", "file02", "file2", "file1"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            ["_x", "a", "b1", "B2", "b10", "file1", "file2", "file02"]
        );
    }

    fn root() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\w")
        } else {
            PathBuf::from("/w")
        }
    }

    #[test]
    fn lists_folders_first_and_hides_excluded() {
        let fs = FakeFs::new();
        let r = root();
        fs.mkdir(r.join("src"));
        fs.mkdir(r.join(".git"));
        fs.put(r.join("b.txt"), b"");
        fs.put(r.join("A.txt"), b"");
        fs.put(r.join("src").join("x.rs"), b"");
        let l = list_dir(&fs, &r, &r, &[".git".to_owned()]).unwrap();
        let names: Vec<_> = l
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.is_dir))
            .collect();
        assert_eq!(names, [("src", true), ("A.txt", false), ("b.txt", false)]);
        assert_eq!(l.more, 0);
        assert!(list_dir(&fs, &r.join("nope"), &r, &[]).is_err());
    }

    #[test]
    fn file_ops() {
        let fs = FakeFs::new();
        let r = root();
        fs.mkdir(&r);
        let f = r.join("n.txt");
        assert_eq!(file_op(&fs, &FileOp::CreateFile(f.clone())), Ok(()));
        assert_eq!(
            file_op(&fs, &FileOp::CreateFile(f.clone())),
            Err(FileOpError::Exists)
        );
        let d = r.join("d");
        assert_eq!(file_op(&fs, &FileOp::CreateDir(d.clone())), Ok(()));
        assert_eq!(
            file_op(&fs, &FileOp::CreateDir(d.clone())),
            Err(FileOpError::Exists)
        );
        fs.put(d.join("in.txt"), b"x");
        let d2 = r.join("e");
        assert_eq!(
            file_op(
                &fs,
                &FileOp::Rename {
                    from: d,
                    to: d2.clone()
                }
            ),
            Ok(())
        );
        assert_eq!(fs.get_string(d2.join("in.txt")).as_deref(), Some("x"));
        assert_eq!(
            file_op(&fs, &FileOp::Rename { from: f, to: d2 }),
            Err(FileOpError::Exists)
        );
    }
}

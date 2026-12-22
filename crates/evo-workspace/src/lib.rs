//! evo-workspace: ファイルツリーのフォルダの読み込み、並べ方、ファイルの操作 (05 §2.7)。
//!
//! evo-platform の `FileSystem` の trait だけを使う (02 §4.1)。evo-app がジョブのスレッドで呼ぶ。

use std::path::{Path, PathBuf};

use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

use evo_core::jobs::{DirListing, TreeEntry};
use evo_platform::FileSystem;

mod ops;

/// 1つのフォルダで出す項目の上限 (残りは「ほか N 件」にまとめる)。
pub const MAX_ENTRIES: usize = 10_000;

/// .gitignore などの除外の規則 (05 §2.7、ADR-0056)。ファイルは `FileSystem` で読む。
#[derive(Debug, Default)]
pub struct IgnoreRules {
    /// フォルダごとの規則 (`.gitignore` と `.ignore`)。深いものが先
    levels: Vec<Gitignore>,
    /// `.git/info/exclude`
    exclude: Option<Gitignore>,
    /// Git のグローバルの除外 (`core.excludesFile`)
    global: Option<Gitignore>,
}

impl IgnoreRules {
    /// `dir` とその上のフォルダの規則を読む。上へはリポジトリの一番上 (`.git` がある
    /// フォルダ) まで、リポジトリでなければドライブの一番上までたどる。
    /// `global` なら Git のグローバルの除外も読む (試験では外す)。
    pub fn for_dir(fs: &dyn FileSystem, dir: &Path, global: bool) -> Self {
        let mut rules = Self::default();
        let mut top: Option<PathBuf> = None;
        for a in dir.ancestors() {
            let mut b = GitignoreBuilder::new(a);
            // Windows の Git は大文字と小文字を区別しない (core.ignorecase の既定)
            let _ = b.case_insensitive(cfg!(windows));
            let mut any = false;
            // 後に足した行が勝つ。.ignore を .gitignore より強くする
            for name in [".gitignore", ".ignore"] {
                if let Some(src) = read(fs, &a.join(name)) {
                    for line in src.lines() {
                        let _ = b.add_line(Some(a.join(name)), line);
                    }
                    any = true;
                }
            }
            if any && let Ok(g) = b.build() {
                rules.levels.push(g);
            }
            if fs.exists(&a.join(".git")) {
                top = Some(a.to_path_buf());
                break;
            }
        }
        let base = top
            .clone()
            .or_else(|| dir.ancestors().last().map(Path::to_path_buf))
            .unwrap_or_else(|| dir.to_path_buf());
        let from_file = |path: &Path| -> Option<Gitignore> {
            let src = read(fs, path)?;
            let mut b = GitignoreBuilder::new(&base);
            let _ = b.case_insensitive(cfg!(windows));
            for line in src.lines() {
                let _ = b.add_line(Some(path.to_path_buf()), line);
            }
            b.build().ok()
        };
        if let Some(t) = &top {
            rules.exclude = from_file(&t.join(".git").join("info").join("exclude"));
        }
        if global && let Some(p) = ignore::gitignore::gitconfig_excludes_path() {
            rules.global = from_file(&p);
        }
        rules
    }

    /// 下のフォルダへ降りるときの規則 (そのフォルダの `.gitignore` と `.ignore` を足す)。
    pub fn descend(&self, fs: &dyn FileSystem, dir: &Path) -> Self {
        let mut b = GitignoreBuilder::new(dir);
        let _ = b.case_insensitive(cfg!(windows));
        let mut any = false;
        for name in [".gitignore", ".ignore"] {
            if let Some(src) = read(fs, &dir.join(name)) {
                for line in src.lines() {
                    let _ = b.add_line(Some(dir.join(name)), line);
                }
                any = true;
            }
        }
        let mut out = Self {
            levels: self.levels.clone(),
            exclude: self.exclude.clone(),
            global: self.global.clone(),
        };
        if any && let Ok(g) = b.build() {
            out.levels.insert(0, g);
        }
        out
    }

    /// 除外するか。`path` は規則を読んだフォルダの下のパス。
    #[expect(
        clippy::disallowed_methods,
        reason = "次の照合は字のとおりに下にないと panic になるので、同じ比べ方で確かめる"
    )]
    pub fn is_ignored(&self, path: &Path, is_dir: bool) -> bool {
        for g in self
            .levels
            .iter()
            .chain(self.exclude.as_ref())
            .chain(self.global.as_ref())
        {
            if !path.starts_with(g.path()) {
                continue;
            }
            match g.matched_path_or_any_parents(path, is_dir) {
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
                Match::None => {}
            }
        }
        false
    }
}

/// ファイル名の絞り込み (プロジェクト全体の検索。04 §7.2)。glob を `,` で区切り、先頭の `!` で除く。
#[derive(Debug, Default)]
pub struct FileFilter(Option<ignore::overrides::Override>);

impl FileFilter {
    /// 組み立てる。空なら絞り込まない。誤りは glob の文。
    pub fn new(root: &Path, spec: &str) -> Result<Self, String> {
        let globs: Vec<&str> = spec
            .split(',')
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .collect();
        if globs.is_empty() {
            return Ok(Self(None));
        }
        let mut b = ignore::overrides::OverrideBuilder::new(root);
        let _ = b.case_insensitive(cfg!(windows));
        for g in globs {
            b.add(g).map_err(|e| e.to_string())?;
        }
        b.build().map(|o| Self(Some(o))).map_err(|e| e.to_string())
    }

    /// そのファイルを探すか。
    pub fn accepts(&self, path: &Path) -> bool {
        self.0
            .as_ref()
            .is_none_or(|o| !o.matched(path, false).is_ignore())
    }
}

/// 根の下のファイルを順にたどる (フォルダは名前の順、ファイルが先)。`exclude` の名前と、
/// `rules` があればそれに当たるものは外す。リンクのフォルダには入らない (輪を防ぐ)。
/// `visit` が偽を返したらやめる。
pub fn walk_files(
    fs: &dyn FileSystem,
    root: &Path,
    exclude: &[String],
    rules: Option<IgnoreRules>,
    visit: &mut dyn FnMut(&Path) -> bool,
) -> bool {
    let Ok(mut entries) = fs.list_dir(root) else {
        return true;
    };
    entries.retain(|e| !exclude.iter().any(|x| x == &e.name));
    entries.sort_by(|a, b| {
        a.is_dir
            .cmp(&b.is_dir)
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
    for e in entries {
        let p = root.join(&e.name);
        if rules.as_ref().is_some_and(|r| r.is_ignored(&p, e.is_dir)) {
            continue;
        }
        if e.is_dir {
            if e.is_link {
                continue;
            }
            let sub = rules.as_ref().map(|r| r.descend(fs, &p));
            if !walk_files(fs, &p, exclude, sub, visit) {
                return false;
            }
        } else if !visit(&p) {
            return false;
        }
    }
    true
}

/// フォルダ同士を比べる (v0.6.5。05 §2.7.1)。ファイルだけを比べ、空のフォルダは出さない。
/// 大きさが違えば「違う」、大きさと変えた日時が同じなら「同じ」、大きさが同じで日時が違えば
/// 中身のハッシュ (xxh3) で確かめる。`stop` が真を返したらやめる (`Err`)。
/// 両方の件数の和が `limit` を超えたら、そこまでで止める。
pub fn compare_folders(
    fs: &dyn FileSystem,
    left: &Path,
    right: &Path,
    exclude: &[String],
    rules: Option<(IgnoreRules, IgnoreRules)>,
    limit: usize,
    stop: &dyn Fn() -> bool,
) -> Result<evo_core::jobs::FolderComparison, String> {
    use evo_core::jobs::{FolderComparison, FolderDiff};
    use std::collections::BTreeMap;
    let (rl, rr) = match rules {
        Some((a, b)) => (Some(a), Some(b)),
        None => (None, None),
    };
    let mut stopped = false;
    let mut collect = |root: &Path, rules: Option<IgnoreRules>, out: &mut Vec<PathBuf>| {
        walk_files(fs, root, exclude, rules, &mut |p| {
            if stop() {
                return false;
            }
            if out.len() >= limit {
                stopped = true;
                return false;
            }
            if let Ok(rel) = p.strip_prefix(root) {
                out.push(rel.to_path_buf());
            }
            true
        });
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    collect(left, rl, &mut a);
    collect(right, rr, &mut b);
    if stop() {
        return Err("cancelled".into());
    }
    // 比べるときは大文字と小文字を OS に合わせる (paths の比べ方)
    let mut map: BTreeMap<PathBuf, (Option<PathBuf>, Option<PathBuf>)> = BTreeMap::new();
    for r in a {
        let k = evo_core::paths::key(&r);
        map.entry(k).or_default().0 = Some(r);
    }
    for r in b {
        let k = evo_core::paths::key(&r);
        map.entry(k).or_default().1 = Some(r);
    }
    let mut items = Vec::with_capacity(map.len());
    for (_, pair) in map {
        if stop() {
            return Err("cancelled".into());
        }
        let item = match pair {
            (Some(l), None) => (l, FolderDiff::LeftOnly),
            (None, Some(r)) => (r, FolderDiff::RightOnly),
            (Some(l), Some(r)) => {
                let (pl, pr) = (left.join(&l), right.join(&r));
                let same = match (fs.metadata(&pl), fs.metadata(&pr)) {
                    (Ok(x), Ok(y)) if x.size != y.size => false,
                    (Ok(x), Ok(y)) if x.modified.is_some() && x.modified == y.modified => true,
                    _ => {
                        matches!((digest(fs, &pl, stop), digest(fs, &pr, stop)), (Ok(x), Ok(y)) if x == y)
                    }
                };
                (
                    l,
                    if same {
                        FolderDiff::Same
                    } else {
                        FolderDiff::Differ
                    },
                )
            }
            (None, None) => continue,
        };
        items.push(item);
    }
    // 最後のファイルを読む途中でやめたときも、途中の結果を出さない
    if stop() {
        return Err("cancelled".into());
    }
    items.sort_by(|x, y| natural_path_cmp(&x.0, &y.0));
    Ok(FolderComparison { items, stopped })
}

/// パスの順 (部品ごとに名前の順で比べる)。
fn natural_path_cmp(a: &Path, b: &Path) -> std::cmp::Ordering {
    let mut x = a.components();
    let mut y = b.components();
    loop {
        match (x.next(), y.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(p), Some(q)) => {
                let o = natural_cmp(
                    &p.as_os_str().to_string_lossy(),
                    &q.as_os_str().to_string_lossy(),
                );
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
        }
    }
}

/// 小さなテキストのファイルを読む (規則のファイル)。なければ `None`。
fn read(fs: &dyn FileSystem, path: &Path) -> Option<String> {
    let mut h = fs.open_read(path).ok()?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = h.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() > 4 * 1024 * 1024 {
            return None;
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// フォルダの中身を読み、隠す名前を除いて並べる。`ignore` があれば .gitignore などに当たる
/// ものに印を付ける (`show_ignored` が偽なら除く)。`show_hidden` が偽なら隠しファイル (名前が `.` で
/// 始まるものと OS の隠し属性のもの) を除く (v0.6.5。ADR-0084)。
pub fn list_dir(
    fs: &dyn FileSystem,
    dir: &Path,
    root: &Path,
    exclude: &[String],
    ignore: Option<&IgnoreRules>,
    show_ignored: bool,
    show_hidden: bool,
) -> Result<DirListing, String> {
    let raw = fs.list_dir(dir).map_err(|e| e.message)?;
    let root_real = fs.final_path(root).unwrap_or_else(|_| root.to_path_buf());
    let mut entries: Vec<TreeEntry> = raw
        .into_iter()
        .filter(|e| !exclude.iter().any(|x| x == &e.name))
        .map(|e| {
            let ignored = ignore.is_some_and(|r| r.is_ignored(&dir.join(&e.name), e.is_dir));
            let link = e.is_link.then(|| {
                // 先が根の外なら印を付ける (先が読めなければ外とみなす)
                fs.final_path(&dir.join(&e.name))
                    .map_or(true, |p| !evo_core::paths::within(&p, &root_real))
            });
            TreeEntry {
                hidden: e.hidden || e.name.starts_with('.'),
                name: e.name,
                is_dir: e.is_dir,
                link,
                offline: e.offline,
                ignored,
                size: None,
                modified: None,
            }
        })
        .filter(|e| (show_ignored || !e.ignored) && (show_hidden || !e.hidden))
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

pub use evo_core::paths::natural_cmp;
use ops::digest;
pub use ops::{OpWatch, file_op};

#[cfg(test)]
mod tests {
    use super::*;
    use evo_core::jobs::{FileOp, FileOpError};
    use evo_testkit::FakeFs;
    use std::path::PathBuf;

    /// 決まった回数だけ場所を聞いたら、やめるように頼む。
    #[derive(Default)]
    struct Watch {
        stop_after: Option<usize>,
        seen: Vec<PathBuf>,
        files: usize,
    }

    impl OpWatch for Watch {
        fn stopped(&self) -> bool {
            self.stop_after.is_some_and(|n| self.seen.len() >= n)
        }
        fn at(&mut self, path: &Path, _percent: Option<u8>) {
            self.seen.push(path.to_path_buf());
        }
        fn file_done(&mut self) {
            self.files += 1;
        }
    }

    fn op(fs: &dyn FileSystem, o: &FileOp) -> Result<(), FileOpError> {
        file_op(fs, o, &mut Watch::default())
    }

    fn op_until(fs: &dyn FileSystem, o: &FileOp, n: usize) -> Result<(), FileOpError> {
        let mut w = Watch {
            stop_after: Some(n),
            ..Default::default()
        };
        file_op(fs, o, &mut w)
    }

    /// やめたら、書きかけを残さず、元と先にあるものを残す (ADR-0090)。
    #[test]
    fn stopping_leaves_no_partial_copy() {
        use evo_platform::VolumeKind;
        let fs = FakeFs::new();
        let r = root();
        let usb = if cfg!(windows) {
            PathBuf::from(r"D:\")
        } else {
            PathBuf::from("/media/usb")
        };
        fs.add_volume(&r, VolumeKind::Fixed, Some(""));
        fs.add_volume(&usb, VolumeKind::Removable, Some("USB"));
        fs.mkdir(&usb);
        for n in ["x", "y", "z"] {
            fs.put(r.join("a").join(n), n.as_bytes());
        }
        let (from, to) = (r.join("a"), r.join("b"));
        let copy = FileOp::Copy {
            from: from.clone(),
            to: to.clone(),
        };
        assert_eq!(op_until(&fs, &copy, 2), Err(FileOpError::Cancelled));
        assert!(!fs.exists(&to));
        assert_eq!(op_until(&fs, &copy, 0), Err(FileOpError::Cancelled));
        let away = FileOp::Move {
            from: from.clone(),
            to: usb.join("a"),
        };
        assert_eq!(op_until(&fs, &away, 3), Err(FileOpError::Cancelled));
        assert!(!fs.exists(&usb.join("a")));
        assert_eq!(fs.get_string(from.join("z")).as_deref(), Some("z"));
        // 上書きは、写し終えるまで先にあるものを残す
        fs.put(to.join("old"), b"old");
        let over = FileOp::Overwrite(Box::new(copy));
        assert_eq!(op_until(&fs, &over, 3), Err(FileOpError::Cancelled));
        assert_eq!(fs.get_string(to.join("old")).as_deref(), Some("old"));
        assert_eq!(fs.list_dir(&r).unwrap().len(), 2, "一時のものを残さない");
        let mut w = Watch::default();
        assert_eq!(file_op(&fs, &over, &mut w), Ok(()));
        assert_eq!(w.files, 3);
        assert_eq!(fs.trashed(), vec![to.clone()]);
        assert!(!fs.exists(&to.join("old")));
        assert_eq!(fs.get_string(to.join("x")).as_deref(), Some("x"));
        assert_eq!(fs.list_dir(&r).unwrap().len(), 2);
    }

    /// まとめて名前の変更: 入れ替え、ぶつかり、途中の失敗 (ADR-0090)。
    #[test]
    fn rename_many_swaps_and_rolls_back() {
        use evo_testkit::{Fault, Op};
        let fs = FakeFs::new();
        let r = root();
        for n in ["a", "b", "c", "keep"] {
            fs.put(r.join(n), n.as_bytes());
        }
        let many = |l: &[(&str, &str)]| {
            FileOp::RenameMany(l.iter().map(|(a, b)| (r.join(a), r.join(b))).collect())
        };
        let body = |n: &str| fs.get_string(r.join(n)).unwrap_or_default();
        // 3つを回す
        assert_eq!(
            op(&fs, &many(&[("a", "b"), ("b", "c"), ("c", "a")])),
            Ok(())
        );
        assert_eq!(
            (body("a"), body("b"), body("c")),
            ("c".into(), "a".into(), "b".into())
        );
        assert_eq!(
            op(&fs, &many(&[("b", "a"), ("c", "b"), ("a", "c")])),
            Ok(())
        );
        assert_eq!(
            (body("a"), body("b"), body("c")),
            ("a".into(), "b".into(), "c".into())
        );
        // 変えない項目の名前とぶつかったら、何も変えない
        assert_eq!(
            op(&fs, &many(&[("a", "x"), ("b", "keep")])),
            Err(FileOpError::At(
                r.join("keep"),
                Box::new(FileOpError::Exists)
            ))
        );
        assert_eq!(body("a"), "a");
        // 途中で失敗したら、全部を元に戻す
        fs.inject(Fault::once(Op::Rename, evo_platform::FsErrorKind::AccessDenied).on("zzz"));
        let e = op(&fs, &many(&[("a", "b"), ("b", "a"), ("c", "zzz")])).unwrap_err();
        assert!(matches!(e, FileOpError::At(p, _) if p == r.join("zzz")));
        assert_eq!(
            (body("a"), body("b"), body("c")),
            ("a".into(), "b".into(), "c".into())
        );
        // やめたときも戻す
        assert_eq!(
            op_until(&fs, &many(&[("a", "b"), ("b", "a")]), 2),
            Err(FileOpError::Cancelled)
        );
        assert_eq!((body("a"), body("b")), ("a".into(), "b".into()));
        assert_eq!(fs.list_dir(&r).unwrap().len(), 4);
    }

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
        let l = list_dir(&fs, &r, &r, &[".git".to_owned()], None, true, true).unwrap();
        let names: Vec<_> = l
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.is_dir))
            .collect();
        assert_eq!(names, [("src", true), ("A.txt", false), ("b.txt", false)]);
        assert_eq!(l.more, 0);
        assert!(list_dir(&fs, &r.join("nope"), &r, &[], None, true, true).is_err());
    }

    #[test]
    fn folders_are_compared() {
        use evo_core::jobs::FolderDiff;
        let fs = FakeFs::new();
        let r = root();
        let (a, b) = (r.join("a"), r.join("b"));
        fs.put(a.join("same.txt"), b"x");
        fs.put(b.join("same.txt"), b"x");
        fs.put(a.join("diff.txt"), b"one");
        fs.put(b.join("diff.txt"), b"two");
        fs.put(a.join("sub").join("left.txt"), b"");
        fs.put(b.join("right.txt"), b"");
        fs.put(a.join(".git").join("HEAD"), b"");
        let c = compare_folders(&fs, &a, &b, &[".git".to_owned()], None, 100, &|| false).unwrap();
        let got: Vec<_> = c
            .items
            .iter()
            .map(|(p, d)| (p.to_string_lossy().replace('\\', "/"), *d))
            .collect();
        assert_eq!(
            got,
            [
                ("diff.txt".to_string(), FolderDiff::Differ),
                ("right.txt".to_string(), FolderDiff::RightOnly),
                ("same.txt".to_string(), FolderDiff::Same),
                ("sub/left.txt".to_string(), FolderDiff::LeftOnly),
            ]
        );
        assert!(!c.stopped);
        let c = compare_folders(&fs, &a, &b, &[], None, 1, &|| false).unwrap();
        assert!(c.stopped);
        assert!(compare_folders(&fs, &a, &b, &[], None, 100, &|| true).is_err());
    }

    #[test]
    fn gitignore_marks_and_hides() {
        let fs = FakeFs::new();
        let r = root();
        fs.mkdir(r.join(".git").join("info"));
        fs.put(r.join(".gitignore"), b"target/\n*.log\n!keep.log\n");
        fs.put(r.join(".git").join("info").join("exclude"), b"secret.txt\n");
        fs.put(r.join("target").join("x.o"), b"");
        fs.put(r.join("src").join(".gitignore"), b"gen.rs\n");
        fs.put(r.join("src").join("gen.rs"), b"");
        fs.put(r.join("src").join("a.log"), b"");
        fs.put(r.join("src").join("keep.log"), b"");
        fs.put(r.join("src").join("main.rs"), b"");
        fs.put(r.join("secret.txt"), b"");
        let rules = IgnoreRules::for_dir(&fs, &r.join("src"), false);
        assert!(rules.is_ignored(&r.join("src").join("gen.rs"), false));
        assert!(rules.is_ignored(&r.join("src").join("a.log"), false));
        assert!(!rules.is_ignored(&r.join("src").join("keep.log"), false));
        assert!(!rules.is_ignored(&r.join("src").join("main.rs"), false));
        let top = IgnoreRules::for_dir(&fs, &r, false);
        assert!(top.is_ignored(&r.join("target"), true));
        assert!(top.is_ignored(&r.join("target").join("x.o"), false));
        assert!(top.is_ignored(&r.join("secret.txt"), false));
        let l = list_dir(&fs, &r, &r, &[".git".to_owned()], Some(&top), true, true).unwrap();
        let marks: Vec<_> = l
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.ignored))
            .collect();
        assert_eq!(
            marks,
            [
                ("src", false),
                ("target", true),
                (".gitignore", false),
                ("secret.txt", true)
            ]
        );
        let l = list_dir(&fs, &r, &r, &[".git".to_owned()], Some(&top), false, true).unwrap();
        assert_eq!(l.entries.len(), 2);
    }

    #[test]
    fn file_ops() {
        let fs = FakeFs::new();
        let r = root();
        fs.mkdir(&r);
        let f = r.join("n.txt");
        assert_eq!(op(&fs, &FileOp::CreateFile(f.clone())), Ok(()));
        assert_eq!(
            op(&fs, &FileOp::CreateFile(f.clone())),
            Err(FileOpError::Exists)
        );
        let d = r.join("d");
        assert_eq!(op(&fs, &FileOp::CreateDir(d.clone())), Ok(()));
        assert_eq!(
            op(&fs, &FileOp::CreateDir(d.clone())),
            Err(FileOpError::Exists)
        );
        fs.put(d.join("in.txt"), b"x");
        let d2 = r.join("e");
        assert_eq!(
            op(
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
            op(&fs, &FileOp::Rename { from: f, to: d2 }),
            Err(FileOpError::Exists)
        );
    }

    #[test]
    fn trash_copy_and_move() {
        use evo_platform::VolumeKind;
        use evo_testkit::{Fault, Op};
        let fs = FakeFs::new();
        let r = root();
        let other = if cfg!(windows) {
            PathBuf::from(r"D:\")
        } else {
            PathBuf::from("/media/usb")
        };
        fs.add_volume(&r, VolumeKind::Fixed, Some(""));
        fs.add_volume(&other, VolumeKind::Removable, Some("USB"));
        fs.set_no_trash(&other);
        fs.put(r.join("a/x.txt"), b"x");
        fs.put(r.join("a/b/y.txt"), b"yy");
        fs.mkdir(&other);

        // コピー: 中身ごと。同じ名前があれば失敗。自分の中へは断る
        let copy = |from: PathBuf, to: PathBuf| op(&fs, &FileOp::Copy { from, to });
        assert_eq!(copy(r.join("a"), r.join("c")), Ok(()));
        assert_eq!(fs.get_string(r.join("c/b/y.txt")).as_deref(), Some("yy"));
        assert_eq!(copy(r.join("a"), r.join("c")), Err(FileOpError::Exists));
        assert_eq!(
            copy(r.join("a"), r.join("a/b/z")),
            Err(FileOpError::IntoItself)
        );

        // 同じボリュームの中の移動は名前の変更
        let mv = |from: PathBuf, to: PathBuf| op(&fs, &FileOp::Move { from, to });
        assert_eq!(mv(r.join("c"), r.join("a/c")), Ok(()));
        assert!(fs.get(r.join("a/c/x.txt")).is_some());
        assert!(fs.trashed().is_empty());

        // 別のボリュームへ: コピーして確かめ、元をごみ箱へ
        assert_eq!(mv(r.join("a/c"), other.join("c")), Ok(()));
        assert_eq!(
            fs.get_string(other.join("c/b/y.txt")).as_deref(),
            Some("yy")
        );
        assert_eq!(fs.trashed(), vec![r.join("a/c")]);
        assert!(fs.get(r.join("a/c/x.txt")).is_none());

        // 途中で失敗したら、コピーした側を消して元を残す
        fs.inject(Fault::once(Op::Copy, evo_platform::FsErrorKind::DiskFull).on("y.txt"));
        assert!(mv(r.join("a"), other.join("a")).is_err());
        assert!(fs.get(r.join("a/x.txt")).is_some());
        assert!(!fs.is_dir(other.join("a")));

        // ごみ箱: 送れない場所なら何もしない。完全に消すのは Remove
        assert_eq!(
            op(&fs, &FileOp::Trash(other.join("c"))),
            Err(FileOpError::NoTrash)
        );
        assert!(fs.is_dir(other.join("c")));
        assert_eq!(op(&fs, &FileOp::Remove(other.join("c"))), Ok(()));
        assert!(!fs.is_dir(other.join("c")));
        assert_eq!(op(&fs, &FileOp::Trash(r.join("a"))), Ok(()));
        assert!(fs.get(r.join("a/b/y.txt")).is_none());
    }

    #[test]
    fn walks_files_with_rules_and_filter() {
        let fs = FakeFs::new();
        let r = root();
        fs.mkdir(r.join(".git"));
        fs.put(r.join(".gitignore"), b"target/\n*.log\n");
        fs.put(r.join("a.rs"), b"");
        fs.put(r.join("b.log"), b"");
        fs.put(r.join("src/.gitignore"), b"gen.rs\n");
        fs.put(r.join("src/gen.rs"), b"");
        fs.put(r.join("src/main.rs"), b"");
        fs.put(r.join("src/note.txt"), b"");
        fs.put(r.join("target/x.rs"), b"");
        let names = |rules: Option<IgnoreRules>, filter: &FileFilter| {
            let mut out = Vec::new();
            walk_files(&fs, &r, &[".git".into()], rules, &mut |p| {
                if filter.accepts(p) {
                    out.push(
                        p.strip_prefix(&r)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
                true
            });
            out
        };
        let all = FileFilter::default();
        assert_eq!(
            names(Some(IgnoreRules::for_dir(&fs, &r, false)), &all),
            [
                ".gitignore",
                "a.rs",
                "src/.gitignore",
                "src/main.rs",
                "src/note.txt"
            ]
        );
        assert_eq!(names(None, &all).len(), 8);
        let rs = FileFilter::new(&r, "*.rs, !gen.rs").unwrap();
        assert_eq!(names(None, &rs), ["a.rs", "src/main.rs", "target/x.rs"]);
        assert!(FileFilter::new(&r, "a[").is_err());
    }
}

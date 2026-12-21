//! evo-workspace: ファイルツリーのフォルダの読み込み、並べ方、ファイルの操作 (05 §2.7)。
//!
//! evo-platform の `FileSystem` の trait だけを使う (02 §4.1)。evo-app がジョブのスレッドで呼ぶ。

use std::path::{Path, PathBuf};

use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

use evo_core::jobs::{DirListing, FileOp, FileOpError, TreeEntry};
use evo_platform::{FileSystem, FsErrorKind};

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

/// フォルダ同士を比べる (v0.6.8。05 §2.7.1)。ファイルだけを比べ、空のフォルダは出さない。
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
                    _ => matches!((digest(fs, &pl), digest(fs, &pr)), (Ok(x), Ok(y)) if x == y),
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
                    .map_or(true, |p| !p.starts_with(&root_real))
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

/// ファイルの操作を行う。
pub fn file_op(fs: &dyn FileSystem, op: &FileOp) -> Result<(), FileOpError> {
    match op {
        FileOp::CreateFile(p) => {
            if fs.exists(p) {
                return Err(FileOpError::Exists);
            }
            // 名前に `a/b/c.txt` と書いたときは、途中のフォルダも作る (v0.6.5。ADR-0084)
            if let Some(parent) = p.parent()
                && !fs.exists(parent)
            {
                fs.create_dir_all(parent, false).map_err(conv)?;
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
        FileOp::Trash(p) => {
            if !fs.can_trash(p) {
                return Err(FileOpError::NoTrash);
            }
            fs.trash(p).map_err(conv)
        }
        FileOp::Remove(p) => fs.remove_all(p).map_err(conv),
        FileOp::Copy { from, to } => {
            check_target(fs, from, to)?;
            copy_tree(fs, from, to).inspect_err(|_| {
                let _ = fs.remove_all(to);
            })
        }
        FileOp::Move { from, to } => {
            check_target(fs, from, to)?;
            let same = to
                .parent()
                .and_then(|d| fs.volume_id(d))
                .zip(fs.volume_id(from))
                .is_some_and(|(a, b)| a == b);
            if same {
                return fs.rename(from, to, false).map_err(conv);
            }
            // 別のボリューム: コピーして確かめてから、元をごみ箱へ (送れなければ消す)
            let copied = copy_tree(fs, from, to).and_then(|()| verify_tree(fs, from, to));
            if let Err(e) = copied {
                let _ = fs.remove_all(to);
                return Err(e);
            }
            if fs.can_trash(from) {
                fs.trash(from).map_err(conv)
            } else {
                fs.remove_all(from).map_err(conv)
            }
        }
        FileOp::Overwrite(inner) => {
            // 先にあるものをごみ箱へ送ってから行う (v0.6.6)。ごみ箱へ送れなければ何もしない
            let (FileOp::Copy { from, to } | FileOp::Move { from, to }) = inner.as_ref() else {
                return Err(FileOpError::Other(String::new()));
            };
            if to == from || to.starts_with(from) {
                return Err(FileOpError::IntoItself);
            }
            if fs.exists(to) || is_dir(fs, to) {
                if !fs.can_trash(to) {
                    return Err(FileOpError::NoTrash);
                }
                fs.trash(to).map_err(conv)?;
            }
            file_op(fs, inner)
        }
        FileOp::TrashIfEmpty(p) => {
            let empty = if is_dir(fs, p) {
                fs.list_dir(p).map_err(conv)?.is_empty()
            } else {
                fs.metadata(p).map_err(conv)?.size == 0
            };
            if !empty {
                return Err(FileOpError::NotEmpty);
            }
            if fs.can_trash(p) {
                fs.trash(p).map_err(conv)
            } else {
                fs.remove_all(p).map_err(conv)
            }
        }
        _ => Err(FileOpError::Other(String::new())),
    }
}

fn conv(e: evo_platform::FsError) -> FileOpError {
    match e.kind {
        FsErrorKind::Exists => FileOpError::Exists,
        _ => FileOpError::Other(e.message),
    }
}

/// コピーと移動の先を確かめる。
fn check_target(fs: &dyn FileSystem, from: &Path, to: &Path) -> Result<(), FileOpError> {
    if to != from && to.starts_with(from) {
        return Err(FileOpError::IntoItself);
    }
    if to == from || fs.exists(to) || fs.list_dir(to).is_ok() {
        return Err(FileOpError::Exists);
    }
    Ok(())
}

/// フォルダか (リンクのフォルダを含む)。
fn is_dir(fs: &dyn FileSystem, p: &Path) -> bool {
    fs.list_dir(p).is_ok()
}

/// 中身ごとコピーする。リンクのフォルダはたどらずに断る (輪になるのを防ぐ)。
fn copy_tree(fs: &dyn FileSystem, from: &Path, to: &Path) -> Result<(), FileOpError> {
    if !is_dir(fs, from) {
        return fs.copy(from, to).map_err(conv);
    }
    fs.create_dir_all(to, false).map_err(conv)?;
    for e in fs.list_dir(from).map_err(conv)? {
        let (a, b) = (from.join(&e.name), to.join(&e.name));
        if e.is_dir {
            if e.is_link {
                return Err(FileOpError::LinkedFolder(a));
            }
            copy_tree(fs, &a, &b)?;
        } else {
            fs.copy(&a, &b).map_err(conv)?;
        }
    }
    Ok(())
}

/// コピーした中身が元と合うか (大きさと xxh3)。
fn verify_tree(fs: &dyn FileSystem, from: &Path, to: &Path) -> Result<(), FileOpError> {
    if !is_dir(fs, from) {
        return if digest(fs, from)? == digest(fs, to)? {
            Ok(())
        } else {
            Err(FileOpError::Mismatch(to.to_path_buf()))
        };
    }
    for e in fs.list_dir(from).map_err(conv)? {
        verify_tree(fs, &from.join(&e.name), &to.join(&e.name))?;
    }
    Ok(())
}

/// ファイルの大きさとハッシュ。
fn digest(fs: &dyn FileSystem, p: &Path) -> Result<(u64, u64), FileOpError> {
    let mut h = fs.open_read(p).map_err(conv)?;
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = h.read(&mut buf).map_err(conv)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok((size, hasher.digest()))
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
        let copy = |from: PathBuf, to: PathBuf| file_op(&fs, &FileOp::Copy { from, to });
        assert_eq!(copy(r.join("a"), r.join("c")), Ok(()));
        assert_eq!(fs.get_string(r.join("c/b/y.txt")).as_deref(), Some("yy"));
        assert_eq!(copy(r.join("a"), r.join("c")), Err(FileOpError::Exists));
        assert_eq!(
            copy(r.join("a"), r.join("a/b/z")),
            Err(FileOpError::IntoItself)
        );

        // 同じボリュームの中の移動は名前の変更
        let mv = |from: PathBuf, to: PathBuf| file_op(&fs, &FileOp::Move { from, to });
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
            file_op(&fs, &FileOp::Trash(other.join("c"))),
            Err(FileOpError::NoTrash)
        );
        assert!(fs.is_dir(other.join("c")));
        assert_eq!(file_op(&fs, &FileOp::Remove(other.join("c"))), Ok(()));
        assert!(!fs.is_dir(other.join("c")));
        assert_eq!(file_op(&fs, &FileOp::Trash(r.join("a"))), Ok(()));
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

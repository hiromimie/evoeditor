//! ファイルツリーからのファイルの操作 (05 §2.7.1、ADR-0090)。
//!
//! 途中でやめられるように、切れ目ごとに `OpWatch` を見る。やめたときと失敗したときは、
//! 書きかけを残さない。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use evo_core::jobs::{FileOp, FileOpError};
use evo_core::paths::{key, same, within};
use evo_platform::{FileSystem, FsErrorKind};

/// この大きさからは、1つのファイルの中でも進み具合を知らせる。
const LARGE_FILE: u64 = 16 * 1024 * 1024;

/// 操作の進み具合の知らせ先と、取り消しの旗。
pub trait OpWatch {
    /// やめるように頼まれたか。
    fn stopped(&self) -> bool;
    /// 今の場所。`percent` は大きなファイルのときだけ。
    fn at(&mut self, path: &Path, percent: Option<u8>);
    /// ファイルを1つ写し終えた。
    fn file_done(&mut self);
}

type OpResult = Result<(), FileOpError>;

/// ファイルの操作を行う。
pub fn file_op(fs: &dyn FileSystem, op: &FileOp, watch: &mut dyn OpWatch) -> OpResult {
    go_on(watch)?;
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
            if fs.exists(to) && !same_entry(fs, from, to) {
                return Err(FileOpError::Exists);
            }
            fs.rename(from, to, false).map_err(conv)
        }
        FileOp::RenameMany(list) => rename_many(fs, list, watch),
        FileOp::Trash(p) => {
            watch.at(p, None);
            if !fs.can_trash(p) {
                return Err(FileOpError::NoTrash);
            }
            fs.trash(p).map_err(conv)
        }
        FileOp::Remove(p) => {
            watch.at(p, None);
            fs.remove_all(p).map_err(conv)
        }
        FileOp::Copy { from, to } => {
            check_target(fs, from, to)?;
            copy_new(fs, from, to, watch)
        }
        FileOp::Move { from, to } => {
            check_target(fs, from, to)?;
            watch.at(from, None);
            if same_volume(fs, from, to) {
                return fs.rename(from, to, false).map_err(conv);
            }
            // 別のボリューム: コピーして確かめてから、元を片付ける
            copy_checked(fs, from, to, watch)?;
            put_away(fs, from)
        }
        FileOp::Overwrite(inner) => overwrite(fs, inner, watch),
        FileOp::TrashIfEmpty(p) => {
            let empty = if is_dir(fs, p) {
                fs.list_dir(p).map_err(conv)?.is_empty()
            } else {
                fs.metadata(p).map_err(conv)?.size == 0
            };
            if !empty {
                return Err(FileOpError::NotEmpty);
            }
            put_away(fs, p)
        }
        _ => Err(FileOpError::Other(String::new())),
    }
}

/// 先にあるものをごみ箱へ送って置き換える (v0.6.5)。ごみ箱へ送れなければ何もしない。
/// 写すのに時間がかかるときも、途中でやめたら先にあるものが残るよう、写し終えてから送る。
fn overwrite(fs: &dyn FileSystem, inner: &FileOp, watch: &mut dyn OpWatch) -> OpResult {
    let (from, to, cut) = match inner {
        FileOp::Copy { from, to } => (from, to, false),
        FileOp::Move { from, to } => (from, to, true),
        _ => return Err(FileOpError::Other(String::new())),
    };
    if within(to, from) || within(from, to) {
        return Err(FileOpError::IntoItself);
    }
    if !fs.exists(to) {
        return file_op(fs, inner, watch);
    }
    if !fs.can_trash(to) {
        return Err(FileOpError::NoTrash);
    }
    watch.at(from, None);
    if cut && same_volume(fs, from, to) {
        fs.trash(to).map_err(conv)?;
        return fs.rename(from, to, false).map_err(conv);
    }
    let staged = unused_name(fs, to);
    if cut {
        copy_checked(fs, from, &staged, watch)?;
    } else {
        copy_new(fs, from, &staged, watch)?;
    }
    fs.trash(to)
        .and_then(|()| fs.rename(&staged, to, false))
        .map_err(conv)
        .inspect_err(|_| {
            let _ = fs.remove_all(&staged);
        })?;
    if cut { put_away(fs, from) } else { Ok(()) }
}

/// まとめて名前を変える。ほかの項目の先になっている名前は、いったん別の名前にして空ける。
fn rename_many(
    fs: &dyn FileSystem,
    list: &[(PathBuf, PathBuf)],
    watch: &mut dyn OpWatch,
) -> OpResult {
    let at_path = |p: &Path, e| FileOpError::At(p.to_path_buf(), Box::new(e));
    // 何かを変える前に、変えない項目とぶつからないかを確かめる
    let froms: HashSet<PathBuf> = list.iter().map(|(f, _)| key(f)).collect();
    for (from, to) in list {
        let taken = fs.exists(to) && !froms.contains(&key(to)) && !same_entry(fs, from, to);
        if taken {
            return Err(at_path(to, FileOpError::Exists));
        }
    }
    let home: Vec<PathBuf> = list.iter().map(|(f, _)| f.clone()).collect();
    let goal: Vec<PathBuf> = list.iter().map(|(_, t)| t.clone()).collect();
    let mut now = home.clone();
    let Err((i, first)) = shuffle(fs, &mut now, &goal, Some(watch)) else {
        return Ok(());
    };
    // 途中で失敗したかやめた: 戻せるものは全部戻す
    let _ = shuffle(fs, &mut now, &home, None);
    let left: Vec<(PathBuf, PathBuf)> = now.into_iter().zip(home).filter(|(n, h)| n != h).collect();
    if left.is_empty() {
        return Err(if first == FileOpError::Cancelled {
            first
        } else {
            at_path(&goal[i], first)
        });
    }
    let reason = match first {
        FileOpError::Other(s) => s,
        _ => String::new(),
    };
    Err(FileOpError::Stuck { left, reason })
}

/// `now` にあるものを `goal` の名前にする。`watch` がなければ、失敗しても残りを続ける。
fn shuffle(
    fs: &dyn FileSystem,
    now: &mut [PathBuf],
    goal: &[PathBuf],
    watch: Option<&mut dyn OpWatch>,
) -> Result<(), (usize, FileOpError)> {
    let keep_going = watch.is_none();
    let mut watch = watch;
    let mut first = None;
    let wanted: HashMap<PathBuf, usize> =
        goal.iter().enumerate().map(|(j, g)| (key(g), j)).collect();
    // まだその名前になっていない、ほかの項目の先をふさいでいるか
    let blocks = |now: &[PathBuf], i: usize| {
        wanted
            .get(&key(&now[i]))
            .is_some_and(|j| *j != i && now[*j] != goal[*j])
    };
    // 1回目: 先をふさいでいるものを別の名前にする。2回目: 目当ての名前にする
    for last in [false, true] {
        for i in 0..now.len() {
            if now[i] == goal[i] || (!last && !blocks(now, i)) {
                continue;
            }
            let to = if last {
                goal[i].clone()
            } else {
                unused_name(fs, &now[i])
            };
            let r = match watch.as_deref_mut() {
                Some(w) => go_on(w).inspect(|()| w.at(&goal[i], None)),
                None => Ok(()),
            }
            .and_then(|()| fs.rename(&now[i], &to, false).map_err(conv));
            match r {
                Ok(()) => now[i] = to,
                Err(e) if keep_going => {
                    first.get_or_insert((i, e));
                }
                Err(e) => return Err((i, e)),
            }
        }
    }
    first.map_or(Ok(()), Err)
}

/// 同じフォルダの、使っていない一時の名前。
fn unused_name(fs: &dyn FileSystem, p: &Path) -> PathBuf {
    let dir = p.parent().unwrap_or(Path::new(""));
    let tag = std::process::id();
    (0u32..)
        .map(|n| dir.join(format!(".evo-{tag}-{n}.tmp")))
        .find(|c| !fs.exists(c))
        .expect("使っていない名前がある")
}

/// やめるように頼まれていたら、ここで止める。
fn go_on(watch: &dyn OpWatch) -> OpResult {
    if watch.stopped() {
        Err(FileOpError::Cancelled)
    } else {
        Ok(())
    }
}

fn conv(e: evo_platform::FsError) -> FileOpError {
    match e.kind {
        FsErrorKind::Exists => FileOpError::Exists,
        FsErrorKind::Cancelled => FileOpError::Cancelled,
        _ => FileOpError::Other(e.message),
    }
}

/// 2つのパスが同じものを指すか (大文字と小文字を区別しない場所で、名前の字だけを変えるとき)。
fn same_entry(fs: &dyn FileSystem, a: &Path, b: &Path) -> bool {
    fs.final_path(a)
        .ok()
        .zip(fs.final_path(b).ok())
        .is_some_and(|(a, b)| a == b)
}

fn same_volume(fs: &dyn FileSystem, from: &Path, to: &Path) -> bool {
    to.parent()
        .and_then(|d| fs.volume_id(d))
        .zip(fs.volume_id(from))
        .is_some_and(|(a, b)| a == b)
}

/// コピーと移動の先を確かめる。
fn check_target(fs: &dyn FileSystem, from: &Path, to: &Path) -> OpResult {
    if to != from && !same(to, from) && within(to, from) {
        return Err(FileOpError::IntoItself);
    }
    if fs.exists(to) {
        return Err(FileOpError::Exists);
    }
    Ok(())
}

/// フォルダか (リンクのフォルダを含む)。
fn is_dir(fs: &dyn FileSystem, p: &Path) -> bool {
    fs.metadata(p).is_ok_and(|m| m.is_dir)
}

/// ごみ箱へ送る。送れない場所なら消す (写し終えた元と、空のもの)。
fn put_away(fs: &dyn FileSystem, p: &Path) -> OpResult {
    if fs.can_trash(p) {
        fs.trash(p).map_err(conv)
    } else {
        fs.remove_all(p).map_err(conv)
    }
}

/// ない場所へ中身ごとコピーする。途中で終わったら書きかけを消す。
fn copy_new(fs: &dyn FileSystem, from: &Path, to: &Path, watch: &mut dyn OpWatch) -> OpResult {
    copy_tree(fs, from, to, watch).inspect_err(|e| {
        // 「すでにある」は、ほかのプログラムが作ったものなので消さない
        if *e != FileOpError::Exists {
            let _ = fs.remove_all(to);
        }
    })
}

/// 中身ごとコピーして、元と合うかを確かめる。
fn copy_checked(fs: &dyn FileSystem, from: &Path, to: &Path, watch: &mut dyn OpWatch) -> OpResult {
    copy_new(fs, from, to, watch)?;
    verify_tree(fs, from, to, watch).inspect_err(|_| {
        let _ = fs.remove_all(to);
    })
}

/// 中身ごとコピーする。リンクのフォルダはたどらずに断る (輪になるのを防ぐ)。
fn copy_tree(fs: &dyn FileSystem, from: &Path, to: &Path, watch: &mut dyn OpWatch) -> OpResult {
    let meta = fs.metadata(from).map_err(conv)?;
    if !meta.is_dir {
        return copy_file(fs, from, to, meta.size, watch);
    }
    fs.create_dir_all(to, false).map_err(conv)?;
    for e in fs.list_dir(from).map_err(conv)? {
        let (a, b) = (from.join(&e.name), to.join(&e.name));
        if e.is_dir && e.is_link {
            return Err(FileOpError::LinkedFolder(a));
        }
        copy_tree(fs, &a, &b, watch)?;
    }
    Ok(())
}

fn copy_file(
    fs: &dyn FileSystem,
    from: &Path,
    to: &Path,
    size: u64,
    watch: &mut dyn OpWatch,
) -> OpResult {
    go_on(watch)?;
    watch.at(from, None);
    if size < LARGE_FILE {
        fs.copy(from, to).map_err(conv)?;
    } else {
        fs.copy_with(from, to, &mut |done| {
            watch.at(from, Some((done.min(size) * 100 / size) as u8));
            !watch.stopped()
        })
        .map_err(conv)?;
    }
    watch.file_done();
    Ok(())
}

/// コピーした中身が元と合うか (大きさと xxh3)。
fn verify_tree(fs: &dyn FileSystem, from: &Path, to: &Path, watch: &mut dyn OpWatch) -> OpResult {
    if !is_dir(fs, from) {
        let stop = || watch.stopped();
        return if digest(fs, from, &stop)? == digest(fs, to, &stop)? {
            Ok(())
        } else {
            Err(FileOpError::Mismatch(to.to_path_buf()))
        };
    }
    for e in fs.list_dir(from).map_err(conv)? {
        verify_tree(fs, &from.join(&e.name), &to.join(&e.name), watch)?;
    }
    Ok(())
}

/// ファイルの大きさとハッシュ。`stop` が真を返したらやめる。
pub(crate) fn digest(
    fs: &dyn FileSystem,
    p: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<(u64, u64), FileOpError> {
    let mut h = fs.open_read(p).map_err(conv)?;
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        if stop() {
            return Err(FileOpError::Cancelled);
        }
        let n = h.read(&mut buf).map_err(conv)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok((size, hasher.digest()))
}

//! 試験の道具 (09 §2)。
//!
//! - `FakeFs`: メモリ上のファイルシステム。操作ごとにエラーコード単位の失敗を注入できる (09 §2.3)。
//! - `ManualClock`: 手で進める時計。
//! - `FakeSpawner`: 子プロセスの偽物。起動したコマンドと、子への入力を記録する (06 §6.3)。
//! - `FakeLanguageServer`: 決めた応答を返す偽の言語サーバー (04 §11.4)。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use evo_platform::{FileSystem, FsError, FsErrorKind, FsResult, Meta, ReadHandle, WriteHandle};

/// 操作の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// 読むために開く
    OpenRead,
    /// 書くために開く
    OpenWrite,
    /// 新しく作る
    CreateNew,
    /// 書く
    Write,
    /// flush
    Flush,
    /// 長さを合わせる
    Truncate,
    /// メタデータ
    Metadata,
    /// 置き換え
    Replace,
    /// 名前を変える
    Rename,
    /// コピー
    Copy,
    /// 消す
    Remove,
    /// フォルダを作る
    CreateDir,
    /// 読み取り専用の属性
    SetReadonly,
    /// 暗号化
    Encrypt,
    /// ごみ箱へ送る
    Trash,
    /// 中身ごと消す
    RemoveAll,
}

/// 注入する失敗。
#[derive(Debug, Clone)]
pub struct Fault {
    /// 操作
    pub op: Op,
    /// パスにこの文字列を含むときだけ (小文字で比べる)
    pub path_contains: Option<String>,
    /// 失敗の種類
    pub kind: FsErrorKind,
    /// 最初の何回を見送るか
    pub skip: usize,
    /// 何回失敗させるか
    pub times: usize,
}

impl Fault {
    /// その操作を1回失敗させる。
    pub fn once(op: Op, kind: FsErrorKind) -> Self {
        Self {
            op,
            path_contains: None,
            kind,
            skip: 0,
            times: 1,
        }
    }

    /// パスで絞る。
    pub fn on(mut self, part: &str) -> Self {
        self.path_contains = Some(part.to_lowercase());
        self
    }

    /// 回数を変える。
    pub fn times(mut self, n: usize) -> Self {
        self.times = n;
        self
    }

    /// 最初の n 回を見送る。
    pub fn skip(mut self, n: usize) -> Self {
        self.skip = n;
        self
    }
}

type Hook = Box<dyn FnOnce(&FakeFs) + Send>;

#[derive(Debug, Clone)]
struct Node {
    name: PathBuf,
    data: Vec<u8>,
    id: u128,
    modified: u64,
    readonly: bool,
    links: u32,
    encrypted: bool,
}

#[derive(Debug, Default)]
struct State {
    files: BTreeMap<String, Node>,
    dirs: BTreeSet<String>,
    next_id: u128,
    clock: u64,
    faults: Vec<Fault>,
    log: Vec<(Op, PathBuf)>,
    coarse: bool,
    /// ごみ箱へ送れないパスの先頭 (小文字で比べる)
    no_trash: Vec<String>,
    /// ごみ箱へ送ったもの (元のパス)
    trashed: Vec<PathBuf>,
    /// ボリュームの一番上 (登録順が識別)
    volumes: Vec<(PathBuf, evo_platform::VolumeKind, Option<String>)>,
}

/// メモリ上のファイルシステム。パスは大文字と小文字を区別しない (Windows と同じ)。
#[derive(Clone, Default)]
pub struct FakeFs {
    state: Arc<Mutex<State>>,
    hooks: Arc<Mutex<Vec<(Op, String, Hook)>>>,
}

impl std::fmt::Debug for FakeFs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeFs").finish()
    }
}

/// `key` の形にしたパスで、同じかその下か。
#[expect(
    clippy::disallowed_methods,
    reason = "大文字と小文字は key でそろえてある"
)]
fn under_key(path: &str, base: &str) -> bool {
    Path::new(path).starts_with(Path::new(base))
}

/// 表の鍵。Windows では大文字と小文字を区別せず `\\` にそろえる (NTFS と同じ)。
/// ほかの OS ではそのまま使う (区別する)。
fn key(p: &Path) -> String {
    if cfg!(windows) {
        p.to_string_lossy().replace('/', "\\").to_lowercase()
    } else {
        p.to_string_lossy().into_owned()
    }
}

fn err(kind: FsErrorKind) -> FsError {
    FsError {
        kind,
        code: None,
        message: format!("injected {kind:?}"),
    }
}

impl FakeFs {
    /// 空のファイルシステム。
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// フォルダを作る (親もすべて)。
    pub fn mkdir(&self, p: impl AsRef<Path>) {
        let mut s = self.lock();
        let mut cur = Some(p.as_ref());
        while let Some(c) = cur {
            if !c.as_os_str().is_empty() {
                s.dirs.insert(key(c));
            }
            cur = c.parent();
        }
    }

    /// ファイルを置く (フォルダも作る)。
    pub fn put(&self, p: impl AsRef<Path>, data: &[u8]) {
        let p = p.as_ref();
        if let Some(parent) = p.parent() {
            self.mkdir(parent);
        }
        let mut s = self.lock();
        s.clock += 1;
        s.next_id += 1;
        let (id, clock) = (s.next_id, s.clock);
        let k = key(p);
        match s.files.get_mut(&k) {
            Some(n) => {
                n.data = data.to_vec();
                n.modified = clock;
            }
            None => {
                s.files.insert(
                    k,
                    Node {
                        name: p.to_path_buf(),
                        data: data.to_vec(),
                        id,
                        modified: clock,
                        readonly: false,
                        links: 1,
                        encrypted: false,
                    },
                );
            }
        }
    }

    /// 中身。
    pub fn get(&self, p: impl AsRef<Path>) -> Option<Vec<u8>> {
        self.lock()
            .files
            .get(&key(p.as_ref()))
            .map(|n| n.data.clone())
    }

    /// 中身を UTF-8 として。
    pub fn get_string(&self, p: impl AsRef<Path>) -> Option<String> {
        self.get(p)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// フォルダの中のファイルの名前 (小文字)。
    pub fn names_in(&self, dir: impl AsRef<Path>) -> Vec<String> {
        let d = key(dir.as_ref());
        self.lock()
            .files
            .iter()
            .filter(|(k, _)| Path::new(k.as_str()).parent().map(key) == Some(d.clone()))
            .map(|(k, _)| {
                Path::new(k.as_str())
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect()
    }

    /// 失敗を注入する。
    pub fn inject(&self, f: Fault) {
        self.lock().faults.push(f);
    }

    /// その操作の直前に一度だけ関数を呼ぶ (外部の変更を差し込む)。
    pub fn before(&self, op: Op, path_contains: &str, f: impl FnOnce(&FakeFs) + Send + 'static) {
        self.hooks.lock().unwrap_or_else(|e| e.into_inner()).push((
            op,
            path_contains.to_lowercase(),
            Box::new(f),
        ));
    }

    /// 読み取り専用の属性を付ける。
    pub fn set_ro(&self, p: impl AsRef<Path>, ro: bool) {
        if let Some(n) = self.lock().files.get_mut(&key(p.as_ref())) {
            n.readonly = ro;
        }
    }

    /// ハードリンクの数を変える。
    pub fn set_links(&self, p: impl AsRef<Path>, links: u32) {
        if let Some(n) = self.lock().files.get_mut(&key(p.as_ref())) {
            n.links = links;
        }
    }

    /// 時刻の粗いファイルシステムにする。
    pub fn set_coarse(&self, coarse: bool) {
        self.lock().coarse = coarse;
    }

    /// 中身を変えずに更新時刻だけを戻す (時刻の粗いファイルシステムの再現)。
    pub fn set_modified(&self, p: impl AsRef<Path>, t: u64) {
        if let Some(n) = self.lock().files.get_mut(&key(p.as_ref())) {
            n.modified = t;
        }
    }

    /// そのパスの下をごみ箱へ送れない場所にする。
    pub fn set_no_trash(&self, prefix: impl AsRef<Path>) {
        self.lock().no_trash.push(key(prefix.as_ref()));
    }

    /// ごみ箱へ送ったもの。
    pub fn trashed(&self) -> Vec<PathBuf> {
        self.lock().trashed.clone()
    }

    /// ボリュームを足す (`volume_id` はこの一番上で分ける。ラベルが `None` なら中身がない)。
    pub fn add_volume(
        &self,
        root: impl AsRef<Path>,
        kind: evo_platform::VolumeKind,
        label: Option<&str>,
    ) {
        self.lock()
            .volumes
            .push((root.as_ref().to_path_buf(), kind, label.map(str::to_string)));
    }

    /// フォルダか。
    pub fn is_dir(&self, p: impl AsRef<Path>) -> bool {
        self.lock().dirs.contains(&key(p.as_ref()))
    }

    /// その下 (それ自身を含む) をすべて消す。
    fn drop_tree(s: &mut State, p: &Path) -> bool {
        let k = key(p);
        let under = |x: &str| under_key(x, &k);
        let before = s.files.len() + s.dirs.len();
        s.files.retain(|x, _| !under(x));
        s.dirs.retain(|x| !under(x));
        before != s.files.len() + s.dirs.len()
    }

    /// 操作の記録。
    pub fn log(&self) -> Vec<(Op, PathBuf)> {
        self.lock().log.clone()
    }

    fn check(&self, op: Op, p: &Path) -> FsResult<()> {
        let k = key(p);
        let hook = {
            let mut hooks = self.hooks.lock().unwrap_or_else(|e| e.into_inner());
            hooks
                .iter()
                .position(|(o, part, _)| *o == op && k.contains(part.as_str()))
                .map(|i| hooks.remove(i).2)
        };
        if let Some(h) = hook {
            h(self);
        }
        let mut s = self.lock();
        s.log.push((op, p.to_path_buf()));
        for f in s.faults.iter_mut() {
            if f.op != op || f.times == 0 {
                continue;
            }
            if let Some(part) = &f.path_contains
                && !k.contains(part.as_str())
            {
                continue;
            }
            if f.skip > 0 {
                f.skip -= 1;
                continue;
            }
            f.times -= 1;
            return Err(err(f.kind));
        }
        Ok(())
    }

    fn parent_exists(s: &State, p: &Path) -> bool {
        match p.parent() {
            Some(d) if !d.as_os_str().is_empty() => s.dirs.contains(&key(d)),
            _ => true,
        }
    }

    fn meta_of(s: &State, n: &Node) -> Meta {
        Meta {
            size: n.data.len() as u64,
            modified: Some(n.modified),
            file_id: Some((1, n.id)),
            links: n.links,
            readonly: n.readonly,
            is_dir: false,
            encrypted: n.encrypted,
            coarse_time: s.coarse,
        }
    }
}

struct FakeHandle {
    fs: FakeFs,
    key: String,
    pos: usize,
}

impl ReadHandle for FakeHandle {
    fn read(&mut self, buf: &mut [u8]) -> FsResult<usize> {
        let s = self.fs.lock();
        let n = s
            .files
            .get(&self.key)
            .ok_or_else(|| err(FsErrorKind::NotFound))?;
        let rest = n.data.get(self.pos..).unwrap_or(&[]);
        let len = rest.len().min(buf.len());
        buf[..len].copy_from_slice(&rest[..len]);
        self.pos += len;
        Ok(len)
    }

    fn seek(&mut self, pos: u64) -> FsResult<()> {
        self.pos = usize::try_from(pos).unwrap_or(usize::MAX);
        Ok(())
    }

    fn meta(&self) -> FsResult<Meta> {
        let s = self.fs.lock();
        let n = s
            .files
            .get(&self.key)
            .ok_or_else(|| err(FsErrorKind::NotFound))?;
        Ok(FakeFs::meta_of(&s, n))
    }
}

impl WriteHandle for FakeHandle {
    fn write_all(&mut self, buf: &[u8]) -> FsResult<()> {
        let name = PathBuf::from(&self.key);
        self.fs.check(Op::Write, &name)?;
        let mut s = self.fs.lock();
        s.clock += 1;
        let clock = s.clock;
        let n = s
            .files
            .get_mut(&self.key)
            .ok_or_else(|| err(FsErrorKind::NotFound))?;
        let end = self.pos + buf.len();
        if n.data.len() < end {
            n.data.resize(end, 0);
        }
        n.data[self.pos..end].copy_from_slice(buf);
        n.modified = clock;
        self.pos = end;
        Ok(())
    }

    fn flush(&mut self) -> FsResult<()> {
        self.fs.check(Op::Flush, &PathBuf::from(&self.key))
    }

    fn truncate_here(&mut self) -> FsResult<()> {
        self.fs.check(Op::Truncate, &PathBuf::from(&self.key))?;
        let mut s = self.fs.lock();
        if let Some(n) = s.files.get_mut(&self.key) {
            n.data.truncate(self.pos);
        }
        Ok(())
    }

    fn meta(&self) -> FsResult<Meta> {
        ReadHandle::meta(self)
    }
}

impl FileSystem for FakeFs {
    fn open_read(&self, path: &Path) -> FsResult<Box<dyn ReadHandle>> {
        self.check(Op::OpenRead, path)?;
        let k = key(path);
        let s = self.lock();
        if s.dirs.contains(&k) {
            return Err(err(FsErrorKind::IsDirectory));
        }
        if !s.files.contains_key(&k) {
            return Err(err(FsErrorKind::NotFound));
        }
        Ok(Box::new(FakeHandle {
            fs: self.clone(),
            key: k,
            pos: 0,
        }))
    }

    fn open_write(&self, path: &Path) -> FsResult<Box<dyn WriteHandle>> {
        self.check(Op::OpenWrite, path)?;
        let k = key(path);
        let s = self.lock();
        let n = s.files.get(&k).ok_or_else(|| err(FsErrorKind::NotFound))?;
        if n.readonly {
            return Err(err(FsErrorKind::AccessDenied));
        }
        Ok(Box::new(FakeHandle {
            fs: self.clone(),
            key: k,
            pos: 0,
        }))
    }

    fn create_new(&self, path: &Path) -> FsResult<Box<dyn WriteHandle>> {
        self.check(Op::CreateNew, path)?;
        let k = key(path);
        let mut s = self.lock();
        if s.files.contains_key(&k) || s.dirs.contains(&k) {
            return Err(err(FsErrorKind::Exists));
        }
        if !Self::parent_exists(&s, path) {
            return Err(err(FsErrorKind::NotFound));
        }
        s.clock += 1;
        s.next_id += 1;
        let node = Node {
            name: path.to_path_buf(),
            data: Vec::new(),
            id: s.next_id,
            modified: s.clock,
            readonly: false,
            links: 1,
            encrypted: false,
        };
        s.files.insert(k.clone(), node);
        drop(s);
        Ok(Box::new(FakeHandle {
            fs: self.clone(),
            key: k,
            pos: 0,
        }))
    }

    fn metadata(&self, path: &Path) -> FsResult<Meta> {
        self.check(Op::Metadata, path)?;
        let k = key(path);
        let s = self.lock();
        if s.dirs.contains(&k) {
            return Ok(Meta {
                is_dir: true,
                ..Meta::default()
            });
        }
        let n = s.files.get(&k).ok_or_else(|| err(FsErrorKind::NotFound))?;
        Ok(Self::meta_of(&s, n))
    }

    fn replace(&self, target: &Path, replacement: &Path, backup: &Path) -> FsResult<()> {
        let fault = self.check(Op::Replace, target);
        let (t, r, b) = (key(target), key(replacement), key(backup));
        let mut s = self.lock();
        if let Err(e) = fault {
            if e.kind == FsErrorKind::ReplaceUnableToMove2 {
                // 元のファイルはバックアップの名前へ移り、一時ファイルは残る
                if let Some(mut n) = s.files.remove(&t) {
                    n.name = backup.to_path_buf();
                    s.files.insert(b, n);
                }
            }
            return Err(e);
        }
        if !s.files.contains_key(&t) {
            return Err(err(FsErrorKind::NotFound));
        }
        let Some(mut new) = s.files.remove(&r) else {
            return Err(err(FsErrorKind::NotFound));
        };
        let mut old = s.files.remove(&t).expect("確かめた");
        // 属性は元のものを保つ。ID は一時ファイルのものになる
        new.readonly = old.readonly;
        new.encrypted = old.encrypted;
        new.name = old.name.clone();
        old.name = backup.to_path_buf();
        s.files.insert(t, new);
        s.files.insert(b, old);
        Ok(())
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "`key` で大文字と小文字をそろえた形どうしで比べる"
    )]
    fn rename(&self, from: &Path, to: &Path, overwrite: bool) -> FsResult<()> {
        self.check(Op::Rename, to)?;
        let (f, t) = (key(from), key(to));
        let mut s = self.lock();
        if !overwrite && (s.files.contains_key(&t) || s.dirs.contains(&t)) {
            return Err(err(FsErrorKind::Exists));
        }
        if !Self::parent_exists(&s, to) {
            return Err(err(FsErrorKind::NotFound));
        }
        if s.dirs.contains(&f) {
            // フォルダは、下のフォルダとファイルもまとめて移す
            let under = |k: &str| under_key(k, &f);
            let moved = |k: &str| {
                let rest = Path::new(k)
                    .strip_prefix(Path::new(&f))
                    .unwrap_or(Path::new(""));
                if rest.as_os_str().is_empty() {
                    key(to)
                } else {
                    key(&to.join(rest))
                }
            };
            let dirs: Vec<String> = s.dirs.iter().filter(|k| under(k)).cloned().collect();
            for k in dirs {
                s.dirs.remove(&k);
                s.dirs.insert(moved(&k));
            }
            let files: Vec<String> = s.files.keys().filter(|k| under(k)).cloned().collect();
            for k in files {
                if let Some(mut n) = s.files.remove(&k) {
                    let rest = n
                        .name
                        .strip_prefix(from)
                        .map(Path::to_path_buf)
                        .unwrap_or_default();
                    n.name = to.join(rest);
                    s.files.insert(moved(&k), n);
                }
            }
            return Ok(());
        }
        let mut n = s
            .files
            .remove(&f)
            .ok_or_else(|| err(FsErrorKind::NotFound))?;
        n.name = to.to_path_buf();
        s.files.insert(t, n);
        Ok(())
    }

    fn copy(&self, from: &Path, to: &Path) -> FsResult<()> {
        self.check(Op::Copy, to)?;
        let mut s = self.lock();
        let src = s
            .files
            .get(&key(from))
            .cloned()
            .ok_or_else(|| err(FsErrorKind::NotFound))?;
        s.next_id += 1;
        s.clock += 1;
        let node = Node {
            name: to.to_path_buf(),
            id: s.next_id,
            modified: src.modified,
            links: 1,
            ..src
        };
        s.files.insert(key(to), node);
        Ok(())
    }

    fn remove(&self, path: &Path) -> FsResult<()> {
        self.check(Op::Remove, path)?;
        self.lock()
            .files
            .remove(&key(path))
            .map(|_| ())
            .ok_or_else(|| err(FsErrorKind::NotFound))
    }

    fn create_dir_all(&self, path: &Path, _private: bool) -> FsResult<()> {
        self.check(Op::CreateDir, path)?;
        self.mkdir(path);
        Ok(())
    }

    fn list_files(&self, dir: &Path) -> FsResult<Vec<PathBuf>> {
        let d = key(dir);
        let s = self.lock();
        if !s.dirs.contains(&d) {
            return Err(err(FsErrorKind::NotFound));
        }
        Ok(s.files
            .iter()
            .filter(|(k, _)| Path::new(k.as_str()).parent().map(key).as_deref() == Some(&d))
            .map(|(_, n)| n.name.clone())
            .collect())
    }

    fn list_dir(&self, dir: &Path) -> FsResult<Vec<evo_platform::DirEntry>> {
        let d = key(dir);
        let s = self.lock();
        if !s.dirs.contains(&d) {
            return Err(err(FsErrorKind::NotFound));
        }
        let parent_is = |k: &str| Path::new(k).parent().map(key).as_deref() == Some(d.as_str());
        let name_of = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let mut out: Vec<evo_platform::DirEntry> = s
            .dirs
            .iter()
            .filter(|k| parent_is(k))
            .map(|k| evo_platform::DirEntry {
                name: name_of(Path::new(k)),
                is_dir: true,
                is_link: false,
                offline: false,
                hidden: false,
            })
            .collect();
        out.extend(s.files.iter().filter(|(k, _)| parent_is(k)).map(|(_, n)| {
            evo_platform::DirEntry {
                name: name_of(&n.name),
                is_dir: false,
                is_link: false,
                offline: false,
                hidden: false,
            }
        }));
        Ok(out)
    }

    fn set_readonly(&self, path: &Path, readonly: bool) -> FsResult<()> {
        self.check(Op::SetReadonly, path)?;
        let mut s = self.lock();
        let n = s
            .files
            .get_mut(&key(path))
            .ok_or_else(|| err(FsErrorKind::NotFound))?;
        n.readonly = readonly;
        Ok(())
    }

    fn final_path(&self, path: &Path) -> FsResult<PathBuf> {
        let s = self.lock();
        s.files
            .get(&key(path))
            .map(|n| n.name.clone())
            .ok_or_else(|| err(FsErrorKind::NotFound))
    }

    fn encrypt(&self, path: &Path) -> FsResult<()> {
        self.check(Op::Encrypt, path)?;
        if let Some(n) = self.lock().files.get_mut(&key(path)) {
            n.encrypted = true;
        }
        Ok(())
    }

    fn remove_all(&self, path: &Path) -> FsResult<()> {
        self.check(Op::RemoveAll, path)?;
        if Self::drop_tree(&mut self.lock(), path) {
            Ok(())
        } else {
            Err(err(FsErrorKind::NotFound))
        }
    }

    fn can_trash(&self, path: &Path) -> bool {
        let k = key(path);
        !self.lock().no_trash.iter().any(|p| under_key(&k, p))
    }

    fn trash(&self, path: &Path) -> FsResult<()> {
        self.check(Op::Trash, path)?;
        if !self.can_trash(path) {
            return Err(err(FsErrorKind::Other));
        }
        let mut s = self.lock();
        if Self::drop_tree(&mut s, path) {
            s.trashed.push(path.to_path_buf());
            Ok(())
        } else {
            Err(err(FsErrorKind::NotFound))
        }
    }

    fn volume_id(&self, path: &Path) -> Option<u64> {
        let k = key(path);
        let s = self.lock();
        let best = s
            .volumes
            .iter()
            .enumerate()
            .filter(|(_, (r, _, _))| under_key(&k, &key(r)))
            .max_by_key(|(_, (r, _, _))| r.as_os_str().len())
            .map(|(i, _)| i as u64 + 1);
        Some(best.unwrap_or(0))
    }

    fn volumes(&self) -> Vec<evo_platform::Volume> {
        self.lock()
            .volumes
            .iter()
            .map(|(root, kind, _)| evo_platform::Volume {
                root: root.clone(),
                kind: *kind,
            })
            .collect()
    }

    fn volume_label(&self, root: &Path) -> Option<String> {
        let k = key(root);
        self.lock()
            .volumes
            .iter()
            .find(|(r, _, _)| key(r) == k)
            .and_then(|(_, _, l)| l.clone())
    }
}

/// 手で進める時計。
#[derive(Debug, Clone)]
pub struct ManualClock(Arc<Mutex<Instant>>);

impl Default for ManualClock {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Instant::now())))
    }
}

impl ManualClock {
    /// 作る。
    pub fn new() -> Self {
        Self::default()
    }

    /// 今。
    pub fn now(&self) -> Instant {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 進める。
    pub fn advance(&self, d: Duration) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) += d;
    }

    /// `evo_app::Clock` として渡す関数。
    pub fn as_fn(&self) -> impl Fn() -> Instant + Send + 'static {
        let c = self.clone();
        move || c.now()
    }
}

/// 偽の子プロセスの起動 (06 §6.3、ADR-0057)。起動したコマンドを記録し、決めた出力を返す。
#[derive(Debug, Clone, Default)]
pub struct FakeSpawner {
    inner: Arc<Mutex<SpawnerState>>,
}

#[derive(Debug, Default)]
struct SpawnerState {
    /// 起動したコマンド
    spawned: Vec<evo_platform::ProcessCommand>,
    /// 子への入力 (起動した順)
    inputs: Vec<Arc<Mutex<Vec<u8>>>>,
    /// 次に起動する子の出力
    stdout: Vec<u8>,
    /// 起動を失敗させる
    fail: Option<std::io::ErrorKind>,
}

impl FakeSpawner {
    /// 作る。
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, SpawnerState> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 次に起動する子の標準出力を決める。
    pub fn set_stdout(&self, bytes: &[u8]) {
        self.state().stdout = bytes.to_vec();
    }

    /// 起動を失敗させる (`None` で戻す)。
    pub fn set_fail(&self, kind: Option<std::io::ErrorKind>) {
        self.state().fail = kind;
    }

    /// 起動したコマンド。
    pub fn spawned(&self) -> Vec<evo_platform::ProcessCommand> {
        self.state().spawned.clone()
    }

    /// `i` 番目に起動した子へ書かれた入力。
    pub fn input(&self, i: usize) -> Vec<u8> {
        self.state()
            .inputs
            .get(i)
            .map(|b| b.lock().unwrap_or_else(|e| e.into_inner()).clone())
            .unwrap_or_default()
    }
}

impl evo_platform::ProcessSpawner for FakeSpawner {
    fn spawn(
        &self,
        cmd: &evo_platform::ProcessCommand,
    ) -> std::io::Result<Box<dyn evo_platform::ChildProcess>> {
        let mut st = self.state();
        if let Some(k) = st.fail {
            return Err(std::io::Error::from(k));
        }
        if !cmd.program.is_absolute() {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
        }
        st.spawned.push(cmd.clone());
        let input = Arc::new(Mutex::new(Vec::new()));
        st.inputs.push(input.clone());
        let id = u32::try_from(st.spawned.len()).unwrap_or(u32::MAX);
        Ok(Box::new(FakeChild {
            id,
            stdin: Some(input),
            stdout: Some(std::mem::take(&mut st.stdout)),
            exit: None,
        }))
    }
}

#[derive(Debug)]
struct FakeChild {
    id: u32,
    stdin: Option<Arc<Mutex<Vec<u8>>>>,
    stdout: Option<Vec<u8>>,
    exit: Option<Option<i32>>,
}

#[derive(Debug)]
struct SharedWriter(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for SharedWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl evo_platform::ChildProcess for FakeChild {
    fn take_stdin(&mut self) -> Option<Box<dyn std::io::Write + Send>> {
        self.stdin
            .take()
            .map(|b| Box::new(SharedWriter(b)) as Box<dyn std::io::Write + Send>)
    }

    fn take_stdout(&mut self) -> Option<Box<dyn std::io::Read + Send>> {
        self.stdout
            .take()
            .map(|b| Box::new(std::io::Cursor::new(b)) as Box<dyn std::io::Read + Send>)
    }

    fn take_stderr(&mut self) -> Option<Box<dyn std::io::Read + Send>> {
        Some(Box::new(std::io::empty()))
    }

    fn id(&self) -> u32 {
        self.id
    }

    fn try_wait(&mut self) -> std::io::Result<Option<Option<i32>>> {
        Ok(self.exit)
    }

    fn wait(&mut self) -> std::io::Result<Option<i32>> {
        Ok(*self.exit.get_or_insert(Some(0)))
    }

    fn kill(&mut self) -> std::io::Result<()> {
        self.exit.get_or_insert(None);
        Ok(())
    }
}

#[cfg(test)]
mod spawner_tests {
    use super::*;
    use evo_platform::{ProcessCommand, ProcessSpawner};
    use std::io::{Read, Write};

    #[test]
    fn records_commands_and_input() {
        let sp = FakeSpawner::new();
        sp.set_stdout(b"out");
        let prog = std::env::temp_dir().join("server");
        let mut c = sp
            .spawn(&ProcessCommand::new(&prog).arg("--stdio"))
            .expect("起動できる");
        c.take_stdin()
            .expect("入力")
            .write_all(b"in")
            .expect("書ける");
        let mut s = String::new();
        c.take_stdout()
            .expect("出力")
            .read_to_string(&mut s)
            .expect("読める");
        assert_eq!(s, "out");
        assert_eq!(sp.input(0), b"in");
        assert_eq!(
            sp.spawned()[0].args,
            vec![std::ffi::OsString::from("--stdio")]
        );
        assert!(sp.spawn(&ProcessCommand::new("server")).is_err());
        c.kill().expect("止められる");
        assert_eq!(c.try_wait().expect("問い合わせ"), Some(None));
    }
}

mod lsp;
pub use lsp::{FakeLanguageServer, LspHandler};

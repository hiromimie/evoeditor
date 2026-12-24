//! 保存の手順 (04 §5.1〜§5.3)。
//!
//! `FileSystem` の基本の操作だけを組み合わせる。失敗したときは、元のファイルがどうなったかを
//! 正確に伝える (04 §5.3 の表)。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use evo_core::jobs::{FileRecord, SaveFailKind, SaveFailure, SaveRequest, Saved};
use evo_platform::{ContentHasher, FileSystem, FsError, FsErrorKind, WriteHandle};
use evo_ui::{Message, Notice};

use crate::util::{copy_contents, hash_file, same_stamp, side_file, stamp, write_atomic};

/// 書き込みの塊の大きさ。
const WRITE_CHUNK: usize = 1 << 20;
/// 共有違反のやり直しの合計 (06 §3.3)。
const RETRY_TOTAL: Duration = Duration::from_millis(1000);

/// 保存の結果。
pub type SaveResult = Result<Saved, SaveFailure>;

fn fail(kind: SaveFailKind, message: Message) -> SaveFailure {
    SaveFailure { kind, message }
}

fn plain(id: &str, suggest_save_as: bool) -> SaveFailure {
    fail(SaveFailKind::Plain { suggest_save_as }, Message::new(id))
}

fn reason(e: &FsError) -> String {
    evo_core::sanitize::sanitize(&e.to_string())
}

fn path_arg(p: &Path) -> String {
    evo_core::sanitize::sanitize(&p.to_string_lossy())
}

/// 一時ファイルや直接の書き込みの失敗を、元のファイルが無傷であることと合わせて伝える。
fn untouched(e: &FsError) -> SaveFailure {
    let (id, save_as) = match e.kind {
        FsErrorKind::DiskFull => ("save-failed-disk-full", false),
        FsErrorKind::AccessDenied => ("save-failed-denied", true),
        FsErrorKind::Sharing => ("save-failed-sharing", false),
        FsErrorKind::BadPath => ("save-failed-bad-path", true),
        FsErrorKind::ReservedName => ("save-failed-reserved", true),
        FsErrorKind::NotFound => ("save-failed-no-folder", true),
        _ => ("save-failed-untouched", true),
    };
    fail(
        SaveFailKind::Plain {
            suggest_save_as: save_as,
        },
        Message::new(id).arg("reason", reason(e)),
    )
}

/// 本文を符号化して `sink` に渡す。表せない文字の位置 (本文のバイト位置) を返す。
fn encode_text(
    req: &SaveRequest,
    mut sink: impl FnMut(&[u8]) -> Result<(), FsError>,
) -> Result<Result<u64, usize>, FsError> {
    let mut hasher = ContentHasher::new();
    let r = evo_core::encoding::encode_text(&req.text, req.encoding, req.bom, WRITE_CHUNK, |b| {
        hasher.update(b);
        sink(b)
    })?;
    Ok(r.map(|()| hasher.finish()))
}

/// 外部の変更を確かめる (04 §5.1 の手順 4)。変わっていなければ `Ok(true)`、消えていれば `Ok(false)`。
fn unchanged(fs: &dyn FileSystem, path: &Path, record: &FileRecord) -> Result<bool, ()> {
    let m = match fs.metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind == FsErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(()),
    };
    if !same_stamp(&stamp(&m), &record.stamp) {
        return Err(());
    }
    // ほかの値がすべて同じときだけハッシュを取る (保存の直前はファイルシステムを問わない)
    match hash_file(fs, path) {
        Ok(h) if h == record.hash => Ok(true),
        _ => Err(()),
    }
}

/// 保存する。`markers` は「保存中」の印の置き場所 (04 §5.2)。
pub fn save(fs: &dyn FileSystem, req: &SaveRequest, markers: &Path) -> SaveResult {
    if cfg!(windows) && evo_platform::fs::is_reserved_name(&req.path) {
        return Err(plain("save-failed-reserved", true));
    }
    // フォルダの設定の置き場所は、なければ作る (`tasks.toml` を初めて保存するとき。04 §12.1)
    if req.record.is_none()
        && let Some(dir) = req.path.parent()
        && dir
            .file_name()
            .is_some_and(|n| n == evo_core::WORKSPACE_DIR)
        && dir.parent().is_some_and(|p| fs.exists(p))
        && !fs.exists(dir)
        && let Err(e) = fs.create_dir_all(dir, false)
    {
        return Err(untouched(&e));
    }
    // 実体のパスに書く (シンボリックリンク、ジャンクション)
    let target: PathBuf = match fs.metadata(&req.path) {
        Ok(_) => fs
            .final_path(&req.path)
            .unwrap_or_else(|_| req.path.clone()),
        Err(_) => req.path.clone(),
    };
    let existing = match fs.metadata(&target) {
        Ok(m) => Some(m),
        Err(e) if e.kind == FsErrorKind::NotFound => None,
        Err(e) => return Err(untouched(&e)),
    };
    if let Some(m) = &existing {
        if m.is_dir {
            return Err(plain("save-failed-is-folder", true));
        }
        if req.record.is_none() && !req.replace_existing {
            return Err(fail(
                SaveFailKind::Exists,
                Message::new("save-failed-exists").arg("path", path_arg(&target)),
            ));
        }
        if m.readonly && !req.clear_readonly {
            return Err(fail(
                SaveFailKind::ReadOnlyFile,
                Message::new("save-failed-readonly-file"),
            ));
        }
    } else if req.record.is_some() && !req.recreate_missing {
        return Err(fail(
            SaveFailKind::OriginalMissing,
            Message::new("save-failed-original-missing"),
        ));
    }
    // 外部の変更 (手順 4)。一時ファイルを作る前に一度確かめ、置き換えの直前にもう一度確かめる
    if let (Some(rec), Some(_)) = (&req.record, &existing)
        && !req.overwrite_external
        && unchanged(fs, &target, rec) != Ok(true)
    {
        return Err(fail(
            SaveFailKind::ExternalChanged,
            Message::new("save-failed-external-changed"),
        ));
    }
    let direct = existing.as_ref().is_some_and(|m| m.links >= 2);
    if direct {
        return save_direct(fs, req, &target, markers);
    }
    match save_replace(fs, req, &target, existing.is_some()) {
        Err(Fallback::Direct) => save_direct(fs, req, &target, markers),
        Err(Fallback::Fail(f)) => Err(f),
        Ok(s) => Ok(s),
    }
}

enum Fallback {
    Direct,
    Fail(SaveFailure),
}

impl From<SaveFailure> for Fallback {
    fn from(f: SaveFailure) -> Self {
        Fallback::Fail(f)
    }
}

/// 置き換えの手順 (04 §5.1)。
fn save_replace(
    fs: &dyn FileSystem,
    req: &SaveRequest,
    target: &Path,
    exists: bool,
) -> Result<Saved, Fallback> {
    // 手順 2: 符号化しながら一時ファイルへ書く
    let tmp = side_file(target, "tmp");
    // 今あるファイルの権限は置き換えるときに写る。それまでは、ほかの利用者に中身を見せない
    let created = if exists {
        fs.create_private(&tmp)
    } else {
        fs.create_new(&tmp)
    };
    let mut h = match created {
        Ok(h) => h,
        // フォルダには書けないが、ファイルには書けるかもしれない (04 §5.2)
        Err(e) if exists && e.kind == FsErrorKind::AccessDenied => return Err(Fallback::Direct),
        Err(e) => return Err(untouched(&e).into()),
    };
    let written = encode_text(req, |b| h.write_all(b));
    let hash = match written {
        Ok(Ok(hash)) => hash,
        Ok(Err(at)) => {
            drop(h);
            let _ = fs.remove(&tmp);
            return Err(fail(
                SaveFailKind::Unencodable(at),
                Message::new("save-failed-unencodable").arg("encoding", req.encoding.name()),
            )
            .into());
        }
        Err(e) => {
            drop(h);
            let _ = fs.remove(&tmp);
            return Err(untouched(&e).into());
        }
    };
    // 手順 3: flush
    if let Err(e) = h.flush() {
        drop(h);
        let _ = fs.remove(&tmp);
        return Err(untouched(&e).into());
    }
    drop(h);

    if !exists {
        // 新しいファイル: 置き換えずに名前を移す
        if let Err(e) = fs.rename(&tmp, target, req.replace_existing) {
            let _ = fs.remove(&tmp);
            if e.kind == FsErrorKind::Exists {
                return Err(fail(
                    SaveFailKind::Exists,
                    Message::new("save-failed-exists").arg("path", path_arg(target)),
                )
                .into());
            }
            return Err(untouched(&e).into());
        }
        return finish(fs, target, hash, Vec::new());
    }

    // 手順 4 (2回目): 置き換えの直前に確かめる
    if let Some(rec) = &req.record
        && !req.overwrite_external
    {
        match unchanged(fs, target, rec) {
            Ok(true) => {}
            Ok(false) => {
                let _ = fs.remove(&tmp);
                return Err(fail(
                    SaveFailKind::OriginalMissing,
                    Message::new("save-failed-original-missing"),
                )
                .into());
            }
            Err(()) => {
                let _ = fs.remove(&tmp);
                return Err(fail(
                    SaveFailKind::ExternalChanged,
                    Message::new("save-failed-external-changed"),
                )
                .into());
            }
        }
    }
    if req.clear_readonly {
        let _ = fs.set_readonly(target, false);
    }

    // 手順 5: 置き換え (バックアップ名を必ず渡す)
    let bak = side_file(target, "bak");
    let start = Instant::now();
    let replaced = loop {
        match fs.replace(target, &tmp, &bak) {
            Ok(()) => break Ok(()),
            Err(e)
                if matches!(
                    e.kind,
                    FsErrorKind::Sharing
                        | FsErrorKind::ReplaceUnableToRemove
                        | FsErrorKind::ReplaceUnableToMove
                ) && start.elapsed() < RETRY_TOTAL =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => break Err(e),
        }
    };
    if let Err(e) = replaced {
        return Err(replace_failed(fs, target, &tmp, &bak, &e));
    }

    // 手順 6: 退避した旧版を記録と比べる
    let mut notes = Vec::new();
    let mut keep_backup = false;
    if let Some(rec) = &req.record
        && !req.overwrite_external
    {
        let same = fs
            .metadata(&bak)
            .ok()
            .is_some_and(|m| m.size == rec.stamp.size)
            && hash_file(fs, &bak).ok() == Some(rec.hash);
        if !same {
            keep_backup = true;
            notes.push(Notice::warning(
                Message::new("save-note-overwrote-external").arg("backup", path_arg(&bak)),
            ));
        }
    }
    // 手順 7: 置き換えた後のファイルを開き直して flush する
    let flushed = fs.open_write(target).and_then(|mut w| w.flush());
    if flushed.is_err() {
        keep_backup = true;
        notes.push(Notice::warning(
            Message::new("save-note-flush-unverified").arg("backup", path_arg(&bak)),
        ));
    }
    // 手順 8: 後片付け
    if !keep_backup && fs.remove(&bak).is_err() {
        notes.push(Notice::warning(
            Message::new("save-note-backup-left").arg("backup", path_arg(&bak)),
        ));
    }
    finish(fs, target, hash, notes)
}

/// 置き換えの失敗を、04 §5.3 の表に従って伝える。
fn replace_failed(
    fs: &dyn FileSystem,
    target: &Path,
    tmp: &Path,
    bak: &Path,
    e: &FsError,
) -> Fallback {
    match e.kind {
        FsErrorKind::ReplaceUnableToMove2 => {
            // 元のファイルはバックアップの名前に、新しい内容は一時ファイルの名前にある
            if fs.rename(bak, target, false).is_ok() {
                let _ = fs.remove(tmp);
                Fallback::Fail(plain("save-failed-restored", true))
            } else {
                Fallback::Fail(fail(
                    SaveFailKind::Plain {
                        suggest_save_as: true,
                    },
                    Message::new("save-failed-move2")
                        .arg("backup", path_arg(bak))
                        .arg("temp", path_arg(tmp)),
                ))
            }
        }
        FsErrorKind::NotFound => {
            let _ = fs.remove(tmp);
            Fallback::Fail(fail(
                SaveFailKind::OriginalMissing,
                Message::new("save-failed-original-missing"),
            ))
        }
        FsErrorKind::ReplaceUnableToRemove | FsErrorKind::ReplaceUnableToMove => {
            let _ = fs.remove(tmp);
            Fallback::Fail(plain("save-failed-replace", true))
        }
        FsErrorKind::Sharing | FsErrorKind::AccessDenied | FsErrorKind::DiskFull => {
            let _ = fs.remove(tmp);
            Fallback::Fail(untouched(e))
        }
        _ => {
            // ネットワークドライブなどで置き換えができない。元のファイルが元の場所にあることを
            // 確かめてから直接書く手順へ移る (06 §3.3)
            let _ = fs.remove(tmp);
            if fs.exists(target) && !fs.exists(bak) {
                Fallback::Direct
            } else {
                Fallback::Fail(fail(
                    SaveFailKind::Plain {
                        suggest_save_as: true,
                    },
                    Message::new("save-failed-unknown")
                        .arg("reason", reason(e))
                        .arg("backup", path_arg(bak)),
                ))
            }
        }
    }
}

/// 直接書く手順 (04 §5.2)。
fn save_direct(
    fs: &dyn FileSystem,
    req: &SaveRequest,
    target: &Path,
    markers: &Path,
) -> SaveResult {
    // 1. 符号化だけして、表せない文字がないことと、書く内容のハッシュを確かめる
    let new_hash = match encode_text(req, |_| Ok(())) {
        Ok(Ok(h)) => h,
        Ok(Err(at)) => {
            return Err(fail(
                SaveFailKind::Unencodable(at),
                Message::new("save-failed-unencodable").arg("encoding", req.encoding.name()),
            ));
        }
        Err(e) => return Err(untouched(&e)),
    };
    // 2. 外部の変更は呼び出し側で確かめた。直前にもう一度確かめる
    if let Some(rec) = &req.record
        && !req.overwrite_external
        && unchanged(fs, target, rec) != Ok(true)
    {
        return Err(fail(
            SaveFailKind::ExternalChanged,
            Message::new("save-failed-external-changed"),
        ));
    }
    // 書けるかを、控えを作る前に確かめる。まだ何も変えていないので、駄目なら元のまま
    if req.clear_readonly {
        let _ = fs.set_readonly(target, false);
    }
    let undo_readonly = || {
        if req.clear_readonly {
            let _ = fs.set_readonly(target, true);
        }
    };
    if let Err(e) = fs.open_write(target) {
        undo_readonly();
        return Err(untouched(&e));
    }
    // 3. バックアップを作り、ハッシュを確かめる
    let (bak, old_hash) = backup(fs, target, markers).inspect_err(|_| undo_readonly())?;
    // 4. 「保存中」の印を原子的に書く
    let marker = markers.join(format!("{}.marker", crate::util::random_hex()));
    let body = marker_body(target, &bak, old_hash, new_hash);
    if fs.create_dir_all(markers, true).is_err()
        || write_atomic(fs, &marker, body.as_bytes(), false, true).is_err()
    {
        let _ = fs.remove(&bak);
        undo_readonly();
        return Err(plain("save-failed-marker", true));
    }
    // 5. 先に切り詰めずに先頭から書き、長さを合わせて flush する
    let r = (|| -> Result<u64, FsError> {
        let mut w: Box<dyn WriteHandle> = fs.open_write(target)?;
        let h = match encode_text(req, |b| w.write_all(b))? {
            Ok(h) => h,
            Err(_) => return Err(FsError::new(FsErrorKind::Other)),
        };
        w.truncate_here()?;
        w.flush()?;
        Ok(h)
    })();
    let hash = match r {
        Ok(h) => h,
        Err(e) => {
            // 元のファイルが壊れている可能性がある。印とバックアップを残す
            return Err(fail(
                SaveFailKind::Plain {
                    suggest_save_as: true,
                },
                Message::new("save-failed-direct")
                    .arg("backup", path_arg(&bak))
                    .arg("reason", reason(&e)),
            ));
        }
    };
    // 7. バックアップを消し、最後に印を消す
    let mut notes = Vec::new();
    if fs.remove(&bak).is_err() {
        notes.push(Notice::warning(
            Message::new("save-note-backup-left").arg("backup", path_arg(&bak)),
        ));
    }
    if fs.remove(&marker).is_err() {
        notes.push(Notice::warning(
            Message::new("save-note-marker-left").arg("marker", path_arg(&marker)),
        ));
    }
    finish(fs, target, hash, notes).map_err(SaveFailure::from)
}

/// 直接書く前のバックアップを作り、場所と中身のハッシュを返す。同じフォルダに作れなければ、
/// 「保存中」の印と同じ、本人だけが読めるフォルダに作る (04 §5.2 の手順 3)。
fn backup(
    fs: &dyn FileSystem,
    target: &Path,
    markers: &Path,
) -> Result<(PathBuf, u64), SaveFailure> {
    let old_hash = hash_file(fs, target).map_err(|e| untouched(&e))?;
    let beside = side_file(target, "bak");
    let made = match fs.copy(target, &beside) {
        Err(e) if e.kind == FsErrorKind::AccessDenied => {
            let away = markers.join(beside.file_name().unwrap_or_default());
            let r = fs.create_dir_all(markers, true).and_then(|()| {
                let mut w = fs.create_private(&away)?;
                copy_contents(fs, target, w.as_mut())
            });
            (away, r)
        }
        r => (beside, r),
    };
    let (bak, r) = made;
    let hash = r
        .and_then(|()| fs.open_write(&bak).and_then(|mut w| w.flush()))
        .and_then(|()| hash_file(fs, &bak));
    let why = match hash {
        Ok(h) if h == old_hash => return Ok((bak, old_hash)),
        Ok(_) => String::new(),
        Err(e) => reason(&e),
    };
    let _ = fs.remove(&bak);
    Err(fail(
        SaveFailKind::Plain {
            suggest_save_as: true,
        },
        Message::new("save-failed-backup").arg("reason", why),
    ))
}

/// 手順 9: 比べる値を取り直す。
fn finish(
    fs: &dyn FileSystem,
    target: &Path,
    hash: u64,
    notes: Vec<Notice>,
) -> Result<Saved, Fallback> {
    let m = fs
        .metadata(target)
        .map_err(|e| Fallback::Fail(untouched(&e)))?;
    Ok(Saved {
        record: FileRecord {
            stamp: stamp(&m),
            hash,
        },
        notes,
    })
}

impl From<Fallback> for SaveFailure {
    fn from(f: Fallback) -> Self {
        match f {
            Fallback::Fail(f) => f,
            Fallback::Direct => plain("save-failed-unknown", true),
        }
    }
}

/// 「保存中」の印の中身 (UTF-8 の `キー=値` の行)。
pub fn marker_body(target: &Path, backup: &Path, old_hash: u64, new_hash: u64) -> String {
    format!(
        "evoeditor-marker 1\ntarget={}\nbackup={}\nold_hash={old_hash:016x}\nnew_hash={new_hash:016x}\n",
        target.to_string_lossy(),
        backup.to_string_lossy()
    )
}

/// 印を読む。
pub fn parse_marker(body: &str) -> Option<(PathBuf, PathBuf, u64, u64)> {
    let mut lines = body.lines();
    if lines.next()? != "evoeditor-marker 1" {
        return None;
    }
    let mut target = None;
    let mut backup = None;
    let mut old = None;
    let mut new = None;
    for l in lines {
        let (k, v) = l.split_once('=')?;
        match k {
            "target" => target = Some(PathBuf::from(v)),
            "backup" => backup = Some(PathBuf::from(v)),
            "old_hash" => old = u64::from_str_radix(v, 16).ok(),
            "new_hash" => new = u64::from_str_radix(v, 16).ok(),
            _ => {}
        }
    }
    Some((target?, backup?, old?, new?))
}

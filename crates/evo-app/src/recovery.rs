//! 起動時の復旧の候補の探索と、復旧の操作 (04 §5.2、§5.5、§6、§8.2)。

use std::path::Path;

use evo_core::jobs::{FileRecord, MarkerState, RecoveryAction, RecoveryItem};
use evo_platform::{FileSystem, FsResult, ProcessIdentity, now_file_time, read_file};
use evo_ui::{Message, Notice};

use crate::load::load_simple;
use crate::save::parse_marker;
use crate::swap::{decode_swap, parse_swap_name};
use crate::util::{copy_contents, hash_file, parse_side_file, side_file, side_stem};

/// 1日 (`Meta::modified` の単位)。
const DAY: u64 = 24 * 60 * 60 * 10_000_000;

fn show(p: &Path) -> String {
    evo_core::sanitize::sanitize(&p.to_string_lossy())
}

/// 「保存中」の印を探す。
pub fn scan_markers(fs: &dyn FileSystem, dir: &Path) -> Vec<RecoveryItem> {
    let mut out = Vec::new();
    // 元のファイルのフォルダに書けないときのバックアップは、印と同じフォルダにある (04 §5.2)
    let mut backups = Vec::new();
    for f in fs.list_files(dir).unwrap_or_default() {
        if f.extension().and_then(|e| e.to_str()) != Some("marker") {
            if parse_side_file(&f).is_some_and(|(_, backup)| backup) {
                backups.push(f);
            }
            continue;
        }
        let Ok(Some(body)) = read_file(fs, &f, 1 << 20) else {
            continue;
        };
        let Some((target, backup, _old, new)) = parse_marker(&String::from_utf8_lossy(&body))
        else {
            continue;
        };
        let state = if hash_file(fs, &target).ok() == Some(new) {
            MarkerState::Completed
        } else if !fs.exists(&backup) {
            MarkerState::BackupMissing
        } else {
            MarkerState::Incomplete
        };
        out.push(RecoveryItem::Marker {
            marker: f,
            target,
            backup,
            state,
        });
    }
    // 印を書く前に落ちて残ったものは、だれも指していない。書いている途中のものを消さないよう、
    // 1日たったものだけを片付ける
    let now = now_file_time();
    for b in backups {
        let named = out
            .iter()
            .any(|i| matches!(i, RecoveryItem::Marker { backup, .. } if *backup == b));
        let old = fs
            .metadata(&b)
            .ok()
            .and_then(|m| m.modified)
            .is_some_and(|t| now.saturating_sub(t) > DAY);
        if !named && old {
            let _ = fs.remove(&b);
        }
    }
    out
}

/// 残ったスワップを探す。期限切れは消して知らせる。生きているプロセスのものは外す。
pub fn scan_swaps(
    fs: &dyn FileSystem,
    dir: &Path,
    expire_days: u64,
) -> (Vec<RecoveryItem>, Vec<Notice>) {
    let mut items = Vec::new();
    let mut notices = Vec::new();
    let now = now_file_time();
    let me = ProcessIdentity::current();
    for f in fs.list_files(dir).unwrap_or_default() {
        let Some((_, owner)) = parse_swap_name(&f) else {
            continue;
        };
        if owner == me || owner.is_alive() {
            continue;
        }
        let expired = fs
            .metadata(&f)
            .ok()
            .and_then(|m| m.modified)
            .is_some_and(|t| now.saturating_sub(t) > expire_days.saturating_mul(DAY));
        if expired {
            if fs.remove(&f).is_ok() {
                notices.push(Notice::info(Message::new("notice-swap-expired")));
            }
            continue;
        }
        let Some(swap) = read_file(fs, &f, usize::MAX)
            .ok()
            .flatten()
            .and_then(|b| decode_swap(&b))
        else {
            continue;
        };
        let (original_text, original_record): (_, Option<FileRecord>) = match &swap.meta.path {
            Some(p) => match load_simple(fs, p, Some(swap.meta.encoding)) {
                Ok(l) => (Some(l.text), Some(l.record)),
                Err(_) => (None, None),
            },
            None => (None, None),
        };
        items.push(RecoveryItem::Swap {
            swap: f,
            original: swap.meta.path.clone(),
            text: swap.text,
            meta: swap.meta,
            original_text,
            original_record,
        });
    }
    (items, notices)
}

/// フォルダの中の、残った一時ファイルとバックアップを探す (04 §5.5)。`only` を渡すと、
/// そのファイルのものだけにする。
pub fn scan_leftovers(fs: &dyn FileSystem, dir: &Path, only: Option<&Path>) -> Vec<RecoveryItem> {
    // 大文字と小文字を区別しない OS だけ、そろえて比べる
    let fold = |s: String| {
        if cfg!(any(windows, target_os = "macos")) {
            s.to_lowercase()
        } else {
            s
        }
    };
    let name_of = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let stem = |p: &Path| name_of(p).map(|n| fold(side_stem(&n)));
    // 縮めた名前なら、元のファイルの名前と違う
    let shortened = |p: &Path| name_of(p).is_some_and(|n| side_stem(&n) != n);
    let only_name = only.and_then(stem);
    let mut out = Vec::new();
    let files = fs.list_files(dir).unwrap_or_default();
    for f in &files {
        let Some((original, backup)) = parse_side_file(f) else {
            continue;
        };
        let name = name_of(&original).map(fold);
        if only_name.is_some() && name != only_name {
            continue;
        }
        // 縮めた名前なら、同じフォルダの元のファイルを探す。なければ縮めた名前のまま見せる
        let original = match only {
            Some(p) if shortened(p) => p.to_path_buf(),
            Some(_) => original,
            None => files
                .iter()
                .find(|p| parse_side_file(p).is_none() && shortened(p) && stem(p) == name)
                .cloned()
                .unwrap_or(original),
        };
        out.push(RecoveryItem::Leftover {
            path: f.clone(),
            original,
            backup,
        });
    }
    out
}

/// 復旧の操作を行う。知らせることがあれば返す。
pub fn execute(fs: &dyn FileSystem, action: &RecoveryAction) -> Option<Notice> {
    let failed = |p: &Path| {
        Some(Notice::error(
            Message::new("notice-recovery-failed").arg("path", show(p)),
        ))
    };
    match action {
        RecoveryAction::Delete(p) => fs.remove(p).err().and_then(|_| failed(p)),
        RecoveryAction::RestoreBackup { backup, target } => restore(fs, backup, target)
            .err()
            .and_then(|()| failed(target)),
        RecoveryAction::CleanupMarker { marker, backup } => {
            let _ = fs.remove(backup);
            fs.remove(marker).err().and_then(|_| failed(marker))
        }
        RecoveryAction::DropMarker(marker) => fs.remove(marker).err().and_then(|_| failed(marker)),
        RecoveryAction::RestoreMarker {
            marker,
            backup,
            target,
        } => match restore(fs, backup, target) {
            Ok(()) => {
                let _ = fs.remove(marker);
                Some(Notice::info(
                    Message::new("notice-backup-restored").arg("path", show(target)),
                ))
            }
            Err(()) => failed(target),
        },
        _ => None,
    }
}

/// バックアップを対象へ戻す。対象があれば置き換え、なければ名前を移す。どちらもできなければ
/// (フォルダに書けない、バックアップが別のボリュームにある)、中身を直接書く。
fn restore(fs: &dyn FileSystem, backup: &Path, target: &Path) -> Result<(), ()> {
    let moved = if fs.exists(target) {
        let old = side_file(target, "bak");
        let r = fs.replace(target, backup, &old);
        // 失敗の途中で元のファイルが動いていたら、ここから先は触らない
        if r.is_err() && (!fs.exists(target) || fs.exists(&old)) {
            return Err(());
        }
        let _ = fs.remove(&old);
        r
    } else {
        fs.rename(backup, target, false)
    };
    if moved.is_ok() {
        return Ok(());
    }
    write_back(fs, backup, target).map_err(|_| ())?;
    let _ = fs.remove(backup);
    Ok(())
}

/// バックアップの中身を対象に書く。書き終えるまでバックアップは残す。
fn write_back(fs: &dyn FileSystem, backup: &Path, target: &Path) -> FsResult<()> {
    let mut to = if fs.exists(target) {
        fs.open_write(target)?
    } else {
        fs.create_new(target)?
    };
    copy_contents(fs, backup, to.as_mut())?;
    to.truncate_here()?;
    to.flush()
}

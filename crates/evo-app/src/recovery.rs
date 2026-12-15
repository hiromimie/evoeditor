//! 起動時の復旧の候補の探索と、復旧の操作 (04 §5.2、§5.5、§6、§8.2)。

use std::path::Path;

use evo_core::jobs::{FileRecord, MarkerState, RecoveryAction, RecoveryItem};
use evo_platform::{FileSystem, ProcessIdentity, now_file_time};
use evo_ui::{Message, Notice};

use crate::load::load_simple;
use crate::save::parse_marker;
use crate::swap::{decode_swap, parse_swap_name};
use crate::util::{hash_file, parse_side_file, side_file};

/// 1日 (`Meta::modified` の単位)。
const DAY: u64 = 24 * 60 * 60 * 10_000_000;

fn read_all(fs: &dyn FileSystem, path: &Path) -> Option<Vec<u8>> {
    let mut h = fs.open_read(path).ok()?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = h.read(&mut buf).ok()?;
        if n == 0 {
            return Some(out);
        }
        out.extend_from_slice(&buf[..n]);
    }
}

fn show(p: &Path) -> String {
    evo_core::sanitize::sanitize(&p.to_string_lossy())
}

/// 「保存中」の印を探す。
pub fn scan_markers(fs: &dyn FileSystem, dir: &Path) -> Vec<RecoveryItem> {
    let mut out = Vec::new();
    for f in fs.list_files(dir).unwrap_or_default() {
        if f.extension().and_then(|e| e.to_str()) != Some("marker") {
            continue;
        }
        let Some(body) = read_all(fs, &f) else {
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
        let Some(swap) = read_all(fs, &f).and_then(|b| decode_swap(&b)) else {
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
    let only_name = only
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_lowercase());
    let mut out = Vec::new();
    for f in fs.list_files(dir).unwrap_or_default() {
        let Some((original, backup)) = parse_side_file(&f) else {
            continue;
        };
        if let Some(n) = &only_name
            && original
                .file_name()
                .map(|x| x.to_string_lossy().to_lowercase())
                .as_ref()
                != Some(n)
        {
            continue;
        }
        out.push(RecoveryItem::Leftover {
            path: f,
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

/// バックアップを対象へ戻す。対象があれば置き換え、なければ名前を移す。
fn restore(fs: &dyn FileSystem, backup: &Path, target: &Path) -> Result<(), ()> {
    if fs.exists(target) {
        let old = side_file(target, "bak");
        fs.replace(target, backup, &old).map_err(|_| ())?;
        let _ = fs.remove(&old);
        Ok(())
    } else {
        fs.rename(backup, target, false).map_err(|_| ())
    }
}

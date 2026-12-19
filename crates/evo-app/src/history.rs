//! ローカルの履歴 (v0.4.8。ADR-0065)。
//!
//! 保存でファイルを置き換える前に、置き換えられるファイルを PC ごとの場所の `history\` に
//! 写す。フォルダの名前は元のパスのハッシュで、パスを平文で出さない (スワップと同じ)。
//! 版のファイル名は写した時刻 (UNIX 時刻のミリ秒) で、名前の順が古い順になる。

use std::path::{Path, PathBuf};

use evo_core::jobs::{HistoryLimits, HistoryVersion};
use evo_platform::{FileSystem, FsResult};

use crate::swap::path_key;
use crate::util::hash_file;

/// これより大きいファイルは残さない。
pub const MAX_FILE: u64 = 10 * 1024 * 1024;

/// 版のファイルの拡張子。
const EXT: &str = "bin";

/// ファイルの履歴のフォルダ。
pub fn dir_for(root: &Path, path: &Path) -> PathBuf {
    root.join(path_key(path))
}

/// 版のファイルの一覧 (古い順)。
fn versions(fs: &dyn FileSystem, dir: &Path) -> Vec<(u64, PathBuf)> {
    let mut v: Vec<(u64, PathBuf)> = fs
        .list_files(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == EXT))
        .filter_map(|p| {
            let stem = p.file_stem()?.to_string_lossy().into_owned();
            let ms = stem.split('-').next()?.parse::<u64>().ok()?;
            Some((ms, p))
        })
        .collect();
    v.sort();
    v
}

/// 置き換える前のファイルを写す。`now_ms` は今の時刻 (UNIX 時刻のミリ秒)。
/// ファイルがない、大きすぎる、いちばん新しい版と同じなら写さない。
pub fn keep(
    fs: &dyn FileSystem,
    root: &Path,
    path: &Path,
    limits: HistoryLimits,
    now_ms: u64,
) -> FsResult<()> {
    let target = fs.final_path(path).unwrap_or_else(|_| path.to_path_buf());
    let m = match fs.metadata(&target) {
        Ok(m) => m,
        Err(_) => return Ok(()),
    };
    if m.is_dir || m.size > MAX_FILE {
        return Ok(());
    }
    let dir = dir_for(root, path);
    fs.create_dir_all(root, true)?;
    fs.create_dir_all(&dir, true)?;
    let old = versions(fs, &dir);
    if let Some((_, last)) = old.last()
        && fs.metadata(last).is_ok_and(|x| x.size == m.size)
        && hash_file(fs, last).ok() == hash_file(fs, &target).ok()
    {
        // 保存に失敗して保存し直したときなど、同じ中身は2つ持たない
        return Ok(());
    }
    let mut name = dir.join(format!("{now_ms:013}.{EXT}"));
    let mut n = 1;
    while fs.exists(&name) {
        name = dir.join(format!("{now_ms:013}-{n}.{EXT}"));
        n += 1;
    }
    fs.copy(&target, &name)?;
    prune(fs, root, &dir, limits);
    Ok(())
}

/// 上限を超えた古い版を消す。
fn prune(fs: &dyn FileSystem, root: &Path, dir: &Path, limits: HistoryLimits) {
    let v = versions(fs, dir);
    let over = v.len().saturating_sub(limits.max_versions.max(1) as usize);
    for (_, p) in v.iter().take(over) {
        let _ = fs.remove(p);
    }
    // 全体の大きさ: すべてのファイルの版を古い順に消す
    let mut all: Vec<(u64, PathBuf, u64)> = Vec::new();
    for e in fs.list_dir(root).unwrap_or_default() {
        if !e.is_dir {
            continue;
        }
        for (ms, p) in versions(fs, &root.join(&e.name)) {
            let size = fs.metadata(&p).map_or(0, |m| m.size);
            all.push((ms, p, size));
        }
    }
    let mut total: u64 = all.iter().map(|x| x.2).sum();
    all.sort_by_key(|x| x.0);
    for (_, p, size) in all {
        if total <= limits.max_total {
            break;
        }
        if fs.remove(&p).is_ok() {
            total -= size;
        }
    }
}

/// ファイルの版の一覧 (新しい順)。
pub fn list(fs: &dyn FileSystem, root: &Path, path: &Path) -> Vec<HistoryVersion> {
    let dir = dir_for(root, path);
    let mut v: Vec<HistoryVersion> = versions(fs, &dir)
        .into_iter()
        .map(|(ms, file)| HistoryVersion {
            size: fs.metadata(&file).map_or(0, |m| m.size),
            when: local_time(ms),
            file,
        })
        .collect();
    v.reverse();
    v
}

/// UNIX 時刻のミリ秒を、PC の時間帯の `2026-12-19 14:03:05` の形にする。
pub fn local_time(ms: u64) -> String {
    let Ok(ts) = jiff::Timestamp::from_millisecond(ms as i64) else {
        return ms.to_string();
    };
    let zoned = ts.to_zoned_datetime(jiff::tz::TimeZone::system());
    zoned.strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// 今の時刻 (UNIX 時刻のミリ秒)。
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_testkit::FakeFs;

    #[test]
    fn keeps_versions_and_prunes() {
        let fs = FakeFs::new();
        let root = Path::new("C:\\local\\history");
        let path = Path::new("C:\\work\\a.txt");
        fs.put(path, b"one");
        let limits = HistoryLimits {
            max_versions: 2,
            max_total: 1000,
        };
        keep(&fs, root, path, limits, 1000).unwrap();
        // 同じ中身は2つ持たない
        keep(&fs, root, path, limits, 2000).unwrap();
        assert_eq!(list(&fs, root, path).len(), 1);
        fs.put(path, b"two");
        keep(&fs, root, path, limits, 3000).unwrap();
        fs.put(path, b"three");
        keep(&fs, root, path, limits, 4000).unwrap();
        let v = list(&fs, root, path);
        assert_eq!(v.len(), 2);
        // 新しい順。古い "one" は消えた
        assert_eq!(fs.get(&v[0].file).unwrap(), b"three");
        assert_eq!(fs.get(&v[1].file).unwrap(), b"two");
        // 全体の上限
        let small = HistoryLimits {
            max_versions: 20,
            max_total: 6,
        };
        fs.put(path, b"four!");
        keep(&fs, root, path, small, 5000).unwrap();
        let v = list(&fs, root, path);
        assert_eq!(v.len(), 1);
        assert_eq!(fs.get(&v[0].file).unwrap(), b"four!");
    }
}

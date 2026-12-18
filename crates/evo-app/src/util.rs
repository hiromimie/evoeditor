//! 小さな道具: 乱数の名前、原子的な書き込み (尋ねない版。04 §5.5)、比べる値。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use evo_core::jobs::FileStamp;
use evo_platform::{ContentHasher, FileSystem, FsResult, Meta};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// 推測されにくい 16 桁の16進の文字列。
pub fn random_hex() -> String {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut b = Vec::with_capacity(32);
    b.extend_from_slice(&t.to_le_bytes());
    b.extend_from_slice(&n.to_le_bytes());
    b.extend_from_slice(&std::process::id().to_le_bytes());
    let local = 0u8;
    b.extend_from_slice(&(&raw const local as usize).to_le_bytes());
    format!("{:016x}", ContentHasher::hash(&b))
}

/// 一時ファイルかバックアップの名前 (`.<名前>.evoeditor-<乱数>.tmp`。04 §5.1)。
pub fn side_file(target: &Path, ext: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = target.parent().unwrap_or(Path::new("."));
    dir.join(format!(".{name}.evoeditor-{}.{ext}", random_hex()))
}

/// 名前が `side_file` の形なら、元の名前と、バックアップかを返す。
pub fn parse_side_file(path: &Path) -> Option<(PathBuf, bool)> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix('.')?;
    let (stem, backup) = if let Some(s) = rest.strip_suffix(".bak") {
        (s, true)
    } else {
        (rest.strip_suffix(".tmp")?, false)
    };
    let i = stem.rfind(".evoeditor-")?;
    let hex = &stem[i + ".evoeditor-".len()..];
    if hex.len() != 16 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) || i == 0 {
        return None;
    }
    Some((path.with_file_name(&stem[..i]), backup))
}

/// 尋ねない版の書き込み。置き換えに失敗したら元を残す (04 §5.5)。
/// `private` は本人だけが読めるファイルにする (Linux のスワップと印。06 §9.2)。
pub fn write_atomic(
    fs: &dyn FileSystem,
    path: &Path,
    bytes: &[u8],
    encrypt: bool,
    private: bool,
) -> FsResult<()> {
    let tmp = side_file(path, "tmp");
    let r = (|| {
        let mut h = fs.create_new(&tmp)?;
        if private {
            fs.make_private(&tmp)?;
        }
        h.write_all(bytes)?;
        h.flush()?;
        drop(h);
        if encrypt {
            fs.encrypt(&tmp)?;
        }
        if fs.exists(path) {
            let bak = side_file(path, "bak");
            fs.replace(path, &tmp, &bak)?;
            let _ = fs.remove(&bak);
            Ok(())
        } else {
            fs.rename(&tmp, path, false)
        }
    })();
    if r.is_err() {
        let _ = fs.remove(&tmp);
    }
    r
}

/// メタデータから比べる値を作る。
pub fn stamp(m: &Meta) -> FileStamp {
    FileStamp {
        modified: m.modified,
        size: m.size,
        file_id: m.file_id,
        coarse_time: m.coarse_time,
    }
}

/// ファイルの内容のハッシュ。
pub fn hash_file(fs: &dyn FileSystem, path: &Path) -> FsResult<u64> {
    let mut h = fs.open_read(path)?;
    let mut hasher = ContentHasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = h.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finish())
}

/// 比べる値が記録と同じか (ファイル ID は両方にあるときだけ比べる。ADR-0044)。
pub fn same_stamp(a: &FileStamp, b: &FileStamp) -> bool {
    a.size == b.size
        && a.modified == b.modified
        && match (a.file_id, b.file_id) {
            (Some(x), Some(y)) => x == y,
            _ => true,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_names() {
        let p = Path::new(r"C:\d\a.b.txt");
        let t = side_file(p, "tmp");
        assert_eq!(parse_side_file(&t), Some((p.to_path_buf(), false)));
        let b = side_file(p, "bak");
        assert_eq!(parse_side_file(&b), Some((p.to_path_buf(), true)));
        assert_eq!(
            parse_side_file(Path::new(r"C:\d\.x.evoeditor-zz.tmp")),
            None
        );
        assert_ne!(random_hex(), random_hex());
    }
}

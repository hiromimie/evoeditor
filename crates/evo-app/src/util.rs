//! 小さな道具: 乱数の名前、原子的な書き込み (尋ねない版。04 §5.5)、比べる値。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use evo_core::jobs::FileStamp;
use evo_platform::{ContentHasher, FileSystem, FsResult, Meta, WriteHandle};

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

/// 長く動くスレッドの1回分の処理を行う。途中で panic しても、記録を残して `None` を返す。
/// 1つの依頼の不具合で、残りの依頼をできなくしないため (06 §6.2、ADR-0092)。
pub fn guarded<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let r = catch_unwind(AssertUnwindSafe(f));
    if r.is_err() {
        // わけは panic のフックが記録する
        log::error!("{what}の処理が途中で落ちた。次へ進む");
    }
    r.ok()
}

/// ファイル名の長さの上限 (Windows は UTF-16 の単位、ほかはバイト)。
const NAME_MAX: usize = 255;
/// 元の名前のほかに付ける分 (`.`、`.evoeditor-`、乱数、`.tmp`)。
const SIDE_EXTRA: usize = 1 + 11 + 16 + 4;

fn name_len(s: &str) -> usize {
    if cfg!(windows) {
        s.encode_utf16().count()
    } else {
        s.len()
    }
}

/// 一時ファイルとバックアップの名前に入れる、元の名前。付ける分で長さの上限を超えるときは、
/// 頭だけを残して、名前全体のハッシュを付ける (04 §5.5)。
pub fn side_stem(name: &str) -> String {
    if name_len(name) + SIDE_EXTRA <= NAME_MAX {
        return name.to_owned();
    }
    let keep = NAME_MAX - SIDE_EXTRA - 17;
    let mut head = String::new();
    let mut n = 0;
    for c in name.chars() {
        n += if cfg!(windows) {
            c.len_utf16()
        } else {
            c.len_utf8()
        };
        if n > keep {
            break;
        }
        head.push(c);
    }
    format!("{head}~{:016x}", ContentHasher::hash(name.as_bytes()))
}

/// 一時ファイルかバックアップの名前 (`.<名前>.evoeditor-<乱数>.tmp`。04 §5.1)。
pub fn side_file(target: &Path, ext: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| side_stem(&n.to_string_lossy()))
        .unwrap_or_default();
    let dir = target.parent().unwrap_or(Path::new("."));
    dir.join(format!(".{name}.evoeditor-{}.{ext}", random_hex()))
}

/// 名前が `side_file` の形なら、元の名前と、バックアップかを返す。長い名前を縮めたものは、
/// 縮めた名前 (`side_stem`) のまま返す。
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
    write_atomic_with(fs, path, encrypt, private, |h| h.write_all(bytes))
}

/// `write_atomic` の、中身を少しずつ書く形。
pub fn write_atomic_with(
    fs: &dyn FileSystem,
    path: &Path,
    encrypt: bool,
    private: bool,
    body: impl FnOnce(&mut dyn WriteHandle) -> FsResult<()>,
) -> FsResult<()> {
    // リンクなら、リンクではなく先のファイルを置き換える (設定をリンクで置く人のため)
    let real = fs.final_path(path).unwrap_or_else(|_| path.to_path_buf());
    let path = real.as_path();
    let tmp = side_file(path, "tmp");
    let r = (|| {
        // 今あるファイルの権限は、置き換えるときに写る
        let mut h = if private || fs.exists(path) {
            fs.create_private(&tmp)?
        } else {
            fs.create_new(&tmp)?
        };
        body(h.as_mut())?;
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

/// `from` の中身をすべて `to` に書く。
pub fn copy_contents(fs: &dyn FileSystem, from: &Path, to: &mut dyn WriteHandle) -> FsResult<()> {
    let mut h = fs.open_read(from)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = h.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        to.write_all(&buf[..n])?;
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

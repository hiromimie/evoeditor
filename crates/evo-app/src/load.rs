//! 読み込みの手順 (04 §4.1)。

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use evo_core::encoding::{DETECT_HEAD_BYTES, StreamDecoder, TextEncoding, detect};
use evo_core::jobs::{FileRecord, LoadError, LoadRequest, Loaded};
use evo_platform::{ContentHasher, FileSystem, FsErrorKind, ReadHandle};
use evo_text::{EolCounts, Origin, Text, TextBuilder};

use crate::util::stamp;

/// 塊の大きさ (04 §4.1 の 1〜4MB)。
pub const CHUNK_BYTES: usize = 2 << 20;

/// 途中経過の受け手。
pub trait LoadProgress {
    /// 済んだ量、全体の量、最初の塊の本文 (最初の1回だけ)。
    fn progress(&mut self, done: u64, total: u64, preview: Option<Text>);
}

impl LoadProgress for () {
    fn progress(&mut self, _: u64, _: u64, _: Option<Text>) {}
}

/// 読み込みの結果。取り消しは `Err(None)`。
pub type LoadResult = Result<Loaded, Option<LoadError>>;

fn map_open_error(e: &evo_platform::FsError) -> LoadError {
    match e.kind {
        FsErrorKind::NotFound => LoadError::NotFound,
        FsErrorKind::IsDirectory => LoadError::IsDirectory,
        FsErrorKind::AccessDenied => LoadError::Denied(e.message.clone()),
        FsErrorKind::Sharing => LoadError::Locked,
        FsErrorKind::ReservedName => LoadError::ReservedName,
        FsErrorKind::NotRegular => LoadError::NotRegular,
        _ => LoadError::Other(e.message.clone()),
    }
}

fn read_full(h: &mut dyn ReadHandle, buf: &mut [u8]) -> Result<usize, LoadError> {
    let mut n = 0;
    while n < buf.len() {
        let r = h
            .read(&mut buf[n..])
            .map_err(|e| LoadError::Other(e.message))?;
        if r == 0 {
            break;
        }
        n += r;
    }
    Ok(n)
}

/// ファイルを読む。`other_process` は呼び出し側が決める。
pub fn load(
    fs: &dyn FileSystem,
    req: &LoadRequest,
    cancel: &AtomicBool,
    progress: &mut dyn LoadProgress,
) -> LoadResult {
    let path: &Path = &req.path;
    let mut h = fs.open_read(path).map_err(|e| Some(map_open_error(&e)))?;
    let meta0 = h.meta().map_err(|e| Some(map_open_error(&e)))?;
    if meta0.is_dir {
        return Err(Some(LoadError::IsDirectory));
    }
    let total = meta0.size;

    // 先頭を読んで判定する (04 §4.2)
    let mut buf = vec![0u8; CHUNK_BYTES.max(DETECT_HEAD_BYTES)];
    let first = read_full(h.as_mut(), &mut buf).map_err(Some)?;
    let whole = (first as u64) >= total || first < buf.len();
    let head = &buf[..first.min(DETECT_HEAD_BYTES)];
    let (encoding, bom, low_confidence) = match req.encoding {
        Some(enc) => {
            let bom = enc.supports_bom() && head.starts_with(enc.bom_bytes());
            (enc, bom, false)
        }
        None => {
            let d = detect(head, whole && first <= DETECT_HEAD_BYTES);
            if d.binary && !req.allow_binary {
                return Err(Some(LoadError::Binary));
            }
            if d.needs_confirm && !req.allow_other_encoding {
                return Err(Some(LoadError::ConfirmEncoding(d.encoding)));
            }
            (d.encoding, d.bom, d.low_confidence)
        }
    };

    let mut hasher = ContentHasher::new();
    let mut decoder = StreamDecoder::new(encoding);
    let mut builder = TextBuilder::new();
    let mut eols = EolCounts::default();
    let mut pending_cr = false;
    let mut max_line = 0usize;
    let mut cur_line = 0usize;
    let mut done = 0u64;
    let mut decoded = String::new();
    let mut chunk_len = first;
    let mut skip = if bom { encoding.bom_bytes().len() } else { 0 };
    let mut sent_preview = false;
    loop {
        let chunk = &buf[..chunk_len];
        hasher.update(chunk);
        done += chunk_len as u64;
        decoded.clear();
        decoder.feed(
            &chunk[skip.min(chunk.len())..],
            chunk_len == 0,
            &mut decoded,
        );
        skip = skip.saturating_sub(chunk.len());
        eols.scan(decoded.as_bytes(), &mut pending_cr);
        for b in decoded.bytes() {
            if b == b'\n' || b == b'\r' {
                max_line = max_line.max(cur_line);
                cur_line = 0;
            } else {
                cur_line += 1;
            }
        }
        builder.append(&decoded);
        if chunk_len == 0 {
            break;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(None);
        }
        // 塊ごとに、読み込み中の外部の変更を確かめる (04 §4.4)
        let m = h.meta().map_err(|e| Some(LoadError::Other(e.message)))?;
        if m.size != meta0.size || m.modified != meta0.modified {
            return Err(Some(LoadError::ChangedDuringLoad));
        }
        let preview = if !sent_preview && done < total {
            sent_preview = true;
            Some(Text::from_str(&decoded))
        } else {
            None
        };
        progress.progress(done, total, preview);
        chunk_len = read_full(h.as_mut(), &mut buf).map_err(Some)?;
    }
    // 読み終えた時点でも確かめる (最後の塊の後の変更、読めた量の食い違い)
    let m = h.meta().map_err(|e| Some(LoadError::Other(e.message)))?;
    if m.size != meta0.size || m.modified != meta0.modified || done != total {
        return Err(Some(LoadError::ChangedDuringLoad));
    }
    if pending_cr {
        eols.cr += 1;
    }
    max_line = max_line.max(cur_line);
    let text = builder.finish();
    let reload_changes = req.reload_from.as_ref().map(|before| {
        let hunks = evo_core::diff::diff_lines(before, &text);
        evo_core::diff::changeset_from_hunks(before, &text, &hunks, Origin::External)
    });
    Ok(Loaded {
        text,
        encoding,
        bom,
        eols,
        record: FileRecord {
            stamp: stamp(&meta0),
            hash: hasher.finish(),
        },
        low_confidence,
        roundtrip_error: decoder.first_error(),
        other_process: false,
        max_line_len: max_line,
        reload_changes,
    })
}

/// 試験や差分のための、まとめて読む版。
pub fn load_simple(fs: &dyn FileSystem, path: &Path, encoding: Option<TextEncoding>) -> LoadResult {
    let req = LoadRequest {
        path: path.to_path_buf(),
        encoding,
        allow_binary: false,
        allow_other_encoding: true,
        reload_from: None,
    };
    load(fs, &req, &AtomicBool::new(false), &mut ())
}

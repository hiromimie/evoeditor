//! 読み込みの手順 (04 §4.1)。

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use evo_core::encoding::{DETECT_HEAD_BYTES, StreamDecoder, TextEncoding, detect};
use evo_core::jobs::{FileRecord, FileStamp, LoadError, LoadRequest, Loaded};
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

/// 届いた塊を順に本文へ直す (04 §4.1)。ファイルと標準入力 (04 §8.9) で同じものを使う。
#[derive(Debug)]
pub(crate) struct Decoding {
    encoding: TextEncoding,
    bom: bool,
    hasher: ContentHasher,
    decoder: StreamDecoder,
    builder: TextBuilder,
    eols: EolCounts,
    pending_cr: bool,
    max_line: usize,
    cur_line: usize,
    /// まだ読み飛ばしていない BOM のバイト数
    skip: usize,
    /// 直前の塊の本文
    decoded: String,
}

impl Decoding {
    /// 作る。`bom` なら、先頭の BOM を本文に入れない。
    pub(crate) fn new(encoding: TextEncoding, bom: bool) -> Self {
        Self {
            encoding,
            bom,
            hasher: ContentHasher::new(),
            decoder: StreamDecoder::new(encoding),
            builder: TextBuilder::new(),
            eols: EolCounts::default(),
            pending_cr: false,
            max_line: 0,
            cur_line: 0,
            skip: if bom { encoding.bom_bytes().len() } else { 0 },
            decoded: String::new(),
        }
    }

    /// 塊を足し、その塊の本文を返す。`last` は最後の塊か。
    pub(crate) fn feed(&mut self, chunk: &[u8], last: bool) -> &str {
        self.hasher.update(chunk);
        self.decoded.clear();
        self.decoder.feed(
            &chunk[self.skip.min(chunk.len())..],
            last,
            &mut self.decoded,
        );
        self.skip = self.skip.saturating_sub(chunk.len());
        self.eols
            .scan(self.decoded.as_bytes(), &mut self.pending_cr);
        for b in self.decoded.bytes() {
            if b == b'\n' || b == b'\r' {
                self.max_line = self.max_line.max(self.cur_line);
                self.cur_line = 0;
            } else {
                self.cur_line += 1;
            }
        }
        self.builder.append(&self.decoded);
        &self.decoded
    }

    /// 読み終えた本文にする。`stamp` はファイルの記録 (標準入力では空)。
    pub(crate) fn finish(mut self, stamp: FileStamp, low_confidence: bool) -> Loaded {
        if self.pending_cr {
            self.eols.cr += 1;
        }
        Loaded {
            text: self.builder.finish(),
            encoding: self.encoding,
            bom: self.bom,
            eols: self.eols,
            record: FileRecord {
                stamp,
                hash: self.hasher.finish(),
            },
            low_confidence,
            roundtrip_error: self.decoder.first_error(),
            other_process: false,
            max_line_len: self.max_line.max(self.cur_line),
            reload_changes: None,
        }
    }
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

    let mut decoding = Decoding::new(encoding, bom);
    let mut done = 0u64;
    let mut chunk_len = first;
    let mut sent_preview = false;
    loop {
        done += chunk_len as u64;
        let decoded = decoding.feed(&buf[..chunk_len], chunk_len == 0);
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
            Some(Text::from_str(decoded))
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
    let mut loaded = decoding.finish(stamp(&meta0), low_confidence);
    loaded.reload_changes = req.reload_from.as_ref().map(|before| {
        let hunks = evo_core::diff::diff_lines(before, &loaded.text);
        evo_core::diff::changeset_from_hunks(before, &loaded.text, &hunks, Origin::External)
    });
    Ok(loaded)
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

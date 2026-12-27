//! 読み込みの手順 (04 §4.1)。

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use evo_core::encoding::{
    DETECT_HEAD_BYTES, StreamDecoder, TextEncoding, detect, detect_with_hint, first_hint, previews,
};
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

pub(crate) fn read_full(h: &mut dyn ReadHandle, buf: &mut [u8]) -> Result<usize, LoadError> {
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
    /// ここまで ASCII だけなので、文字コードがまだ決まっていない (04 §4.2)
    undecided: bool,
    /// 前から知っている文字コードか、ファイルの中の宣言
    hint: Option<TextEncoding>,
    /// 決めるのに足りないので、次の塊まで取っておくバイト
    held: Vec<u8>,
    /// 途中で決めた文字コードの確信が低い
    late_low: bool,
    /// 途中で決めようとしてはっきりしなかったときの、確かめる候補
    unclear: Option<Vec<(TextEncoding, String)>>,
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
            undecided: false,
            hint: None,
            held: Vec::new(),
            late_low: false,
            unclear: None,
        }
    }

    /// ここまで ASCII だけだったので、ほかの文字が出てきた所で決め直す。
    pub(crate) fn undecided(mut self, hint: Option<TextEncoding>) -> Self {
        self.undecided = !self.bom;
        self.hint = hint.filter(|h| !matches!(h, TextEncoding::Utf8));
        self
    }

    /// 途中で決めようとして、はっきりしなかったか。確かめる候補を返す。
    fn take_unclear(&mut self) -> Option<Vec<(TextEncoding, String)>> {
        self.unclear.take()
    }

    /// 残り (ASCII でないバイトで始まる) を見て、文字コードを決める。
    fn settle(&mut self, rest: &[u8], last: bool) {
        self.undecided = false;
        let encoding = match self.hint {
            Some(h) => detect_with_hint(rest, last, h).0,
            None => {
                let d = detect(rest, last);
                if d.binary {
                    return;
                }
                self.late_low = d.low_confidence;
                if d.needs_confirm {
                    self.unclear = Some(previews(rest, last));
                }
                d.quiet()
            }
        };
        // それまでが ASCII なので、UTF-16 にはならない
        let wide = matches!(encoding, TextEncoding::Utf16Le | TextEncoding::Utf16Be);
        if encoding != self.encoding && !wide {
            self.encoding = encoding;
            self.decoder.switch(encoding);
        }
    }

    /// 塊を足し、その塊の本文を返す。`last` は最後の塊か。
    pub(crate) fn feed(&mut self, chunk: &[u8], last: bool) -> &str {
        self.hasher.update(chunk);
        self.decoded.clear();
        if self.undecided {
            self.feed_undecided(chunk, last);
        } else {
            self.decoder.feed(
                &chunk[self.skip.min(chunk.len())..],
                last,
                &mut self.decoded,
            );
        }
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

    fn feed_undecided(&mut self, chunk: &[u8], last: bool) {
        let mut held = std::mem::take(&mut self.held);
        let all = if held.is_empty() {
            chunk
        } else {
            held.extend_from_slice(chunk);
            &held
        };
        let at = first_hint(all).unwrap_or(all.len());
        let (ascii, rest) = all.split_at(at);
        self.decoder
            .feed(ascii, last && rest.is_empty(), &mut self.decoded);
        if rest.is_empty() {
            return;
        }
        if rest.len() < DETECT_HEAD_BYTES && !last {
            self.held = rest.to_vec();
            return;
        }
        self.settle(rest, last);
        self.decoder.feed(rest, last, &mut self.decoded);
    }

    /// 読み終えた本文にする。`stamp` はファイルの記録 (標準入力では空)。
    pub(crate) fn finish(mut self, stamp: FileStamp, low_confidence: bool) -> Loaded {
        if self.pending_cr {
            self.eols.cr += 1;
        }
        Loaded {
            text: self.builder.finish(),
            encoding: self.decoder.encoding(),
            bom: self.bom,
            eols: self.eols,
            record: FileRecord {
                stamp,
                hash: self.hasher.finish(),
            },
            low_confidence: low_confidence || self.late_low,
            roundtrip_error: self.decoder.first_error(),
            mixed_codes: self.decoder.first_mixed(),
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
    let h = fs
        .open_read(&req.path)
        .map_err(|e| Some(map_open_error(&e)))?;
    load_from(h, req, cancel, progress)
}

/// 開いてあるファイルを、今の位置から読む。
fn load_from(
    mut h: Box<dyn ReadHandle>,
    req: &LoadRequest,
    cancel: &AtomicBool,
    progress: &mut dyn LoadProgress,
) -> LoadResult {
    let meta0 = h.meta().map_err(|e| Some(map_open_error(&e)))?;
    if meta0.is_dir {
        return Err(Some(LoadError::IsDirectory));
    }
    let total = meta0.size;

    // 先頭を読んで判定する (04 §4.2)
    let mut buf = vec![0u8; CHUNK_BYTES.max(DETECT_HEAD_BYTES)];
    let first = read_full(h.as_mut(), &mut buf).map_err(Some)?;
    let whole = (first as u64) >= total || first < buf.len();
    // ASCII でない文字が塊の終わりの近くで始まるときは、足りない分だけで決めずに次の塊を待つ
    let head = match first_hint(&buf[..first]) {
        Some(at) if !whole && first - at < DETECT_HEAD_BYTES => &buf[..at],
        _ => &buf[..first],
    };
    let (mut decoding, low_confidence) = match (req.encoding, req.hint) {
        (Some(enc), _) => {
            let bom = enc.supports_bom() && head.starts_with(enc.bom_bytes());
            (Decoding::new(enc, bom), false)
        }
        (None, Some(hint)) => {
            let (enc, bom) = detect_with_hint(head, whole, hint);
            let d = Decoding::new(enc, bom);
            let ascii = first_hint(head).is_none();
            (if ascii { d.undecided(Some(hint)) } else { d }, false)
        }
        (None, None) => {
            let d = detect(head, whole);
            if d.binary && !req.allow_binary {
                return Err(Some(LoadError::Binary));
            }
            if d.needs_confirm && !req.allow_other_encoding {
                return Err(Some(LoadError::ConfirmEncoding(previews(head, whole))));
            }
            let enc = d.quiet();
            let decoding = Decoding::new(enc, d.bom);
            let decoding = if d.ascii {
                decoding.undecided(Some(enc))
            } else {
                decoding
            };
            (decoding, d.low_confidence)
        }
    };

    let mut done = 0u64;
    let mut chunk_len = first;
    let mut sent_preview = false;
    loop {
        done += chunk_len as u64;
        let decoded = decoding.feed(&buf[..chunk_len], chunk_len == 0);
        let preview = (!sent_preview && done < total).then(|| Text::from_str(decoded));
        if let Some(list) = decoding.take_unclear()
            && !req.allow_other_encoding
        {
            return Err(Some(LoadError::ConfirmEncoding(list)));
        }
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
        sent_preview |= preview.is_some();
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

/// 検索や差分のための、まとめて読む版。文字コードがはっきりしなくても尋ねない。`hint` は、
/// 同じファイルの文字コードを前から知っているとき。
pub fn load_simple(fs: &dyn FileSystem, path: &Path, hint: Option<TextEncoding>) -> LoadResult {
    let h = fs.open_read(path).map_err(|e| Some(map_open_error(&e)))?;
    load_simple_from(h, path, hint)
}

/// [`load_simple`] を、頭の位置で開いてあるファイルに行う。
pub(crate) fn load_simple_from(
    h: Box<dyn ReadHandle>,
    path: &Path,
    hint: Option<TextEncoding>,
) -> LoadResult {
    let req = LoadRequest {
        path: path.to_path_buf(),
        encoding: None,
        hint,
        allow_binary: false,
        allow_other_encoding: true,
        reload_from: None,
    };
    load_from(h, &req, &AtomicBool::new(false), &mut ())
}

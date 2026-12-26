//! 標準入力を読む (v0.6.16。04 §8.9、ADR-0096)。

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use evo_core::encoding::{DETECT_HEAD_BYTES, TextEncoding, decode_all, detect};
use evo_core::jobs::{FileStamp, StdinRead};
use evo_text::Text;

use crate::load::{Decoding, LoadProgress};

/// 読む元。1回だけ取り出せる (標準入力はもう一度は読めない)。
pub type StdinSlot = Arc<Mutex<Option<Box<dyn Read + Send>>>>;

/// 読む量の上限。
const MAX_BYTES: u64 = 1 << 30;
/// 1回に読む量。
const CHUNK: usize = 256 << 10;
/// 止めるように言われたかを見る間隔。
const TICK: Duration = Duration::from_millis(50);
/// 先頭の分がそろわなくても、届いた分を見せるまでの時間。
const PREVIEW_AFTER: Duration = Duration::from_millis(500);
/// 読んだ量を知らせる間隔。
const TELL_EVERY: Duration = Duration::from_millis(200);

/// 終わりまで読む。`cancel` が立ったら、そこまでの分を返す。
///
/// 標準入力の読み込みは、相手が書くまで返らないので、別のスレッドで読む。止めたときは、その
/// スレッドを待たない (次に届いたときか、evoeditor が終わるときに終わる)。
pub(crate) fn read(
    slot: &StdinSlot,
    encoding: Option<TextEncoding>,
    cancel: &AtomicBool,
    progress: &mut dyn LoadProgress,
) -> StdinRead {
    let Some(mut input) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return StdinRead::failed("stdin".into());
    };
    let (tx, rx) = sync_channel::<std::io::Result<Vec<u8>>>(4);
    let r = std::thread::Builder::new()
        .name(crate::jobs::helper_name("stdin", 0))
        .spawn(move || {
            loop {
                let mut buf = vec![0u8; CHUNK];
                let r = loop {
                    match input.read(&mut buf) {
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        r => break r,
                    }
                };
                let sent = match r {
                    Ok(0) => return,
                    Ok(n) => {
                        buf.truncate(n);
                        tx.send(Ok(buf))
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                if sent.is_err() {
                    return;
                }
            }
        });
    match r {
        Ok(_) => collect(&rx, encoding, cancel, progress, MAX_BYTES),
        Err(e) => StdinRead::failed(e.to_string()),
    }
}

/// 届いた分を本文にする。
fn collect(
    rx: &Receiver<std::io::Result<Vec<u8>>>,
    encoding: Option<TextEncoding>,
    cancel: &AtomicBool,
    progress: &mut dyn LoadProgress,
    max: u64,
) -> StdinRead {
    let mut head: Vec<u8> = Vec::new();
    let mut decoding: Option<Decoding> = None;
    let mut found = (false, false);
    let mut previewed = false;
    let mut done = 0u64;
    let (mut stopped, mut too_large, mut error) = (false, false, None);
    let mut told = Instant::now();
    let mut since: Option<Instant> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            stopped = true;
            break;
        }
        let mut chunk = match rx.recv_timeout(TICK) {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => {
                error = Some(e.to_string());
                break;
            }
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if done + chunk.len() as u64 > max {
            chunk.truncate(usize::try_from(max - done).unwrap_or(0));
            too_large = true;
        }
        done += chunk.len() as u64;
        match &mut decoding {
            Some(d) => {
                if !chunk.is_empty() {
                    d.feed(&chunk, false);
                }
            }
            None => {
                head.extend_from_slice(&chunk);
                if head.len() >= DETECT_HEAD_BYTES {
                    let (d, f) = begin(&head, encoding, false);
                    found = f;
                    let d = decoding.insert(d);
                    let text = Text::from_str(d.feed(&head, false));
                    head = Vec::new();
                    // 先に見せた分より長いので、差し替える
                    progress.progress(done, 0, Some(text));
                    previewed = true;
                }
            }
        }
        if !chunk.is_empty() {
            since.get_or_insert_with(Instant::now);
        }
        if !previewed && since.is_some_and(|t| t.elapsed() >= PREVIEW_AFTER) {
            // ゆっくり届くときは、そろう前に見せる
            previewed = true;
            let enc = encoding.unwrap_or_else(|| detect(&head, false).quiet());
            let bom = if enc.supports_bom() && head.starts_with(enc.bom_bytes()) {
                enc.bom_bytes().len()
            } else {
                0
            };
            let (text, _) = decode_all(enc, &head[bom..]);
            progress.progress(done, 0, Some(Text::from_str(&text)));
        } else if !chunk.is_empty() && told.elapsed() >= TELL_EVERY {
            told = Instant::now();
            progress.progress(done, 0, None);
        }
        if too_large {
            break;
        }
    }
    let mut d = match decoding {
        Some(d) => d,
        None => {
            let (mut d, f) = begin(&head, encoding, true);
            found = f;
            d.feed(&head, false);
            d
        }
    };
    d.feed(&[], true);
    let (low_confidence, binary) = found;
    StdinRead {
        loaded: d.finish(FileStamp::default(), low_confidence),
        binary,
        stopped,
        too_large,
        error,
    }
}

/// 先頭から文字コードを決める。後ろは (推定が不確か、テキストでない)。
fn begin(head: &[u8], encoding: Option<TextEncoding>, whole: bool) -> (Decoding, (bool, bool)) {
    match encoding {
        Some(e) => {
            let bom = e.supports_bom() && head.starts_with(e.bom_bytes());
            (Decoding::new(e, bom), (false, false))
        }
        None => {
            let d = detect(head, whole);
            let enc = d.quiet();
            let decoding = Decoding::new(enc, d.bom);
            let decoding = if d.ascii {
                decoding.undecided(Some(enc))
            } else {
                decoding
            };
            (decoding, (d.low_confidence || d.needs_confirm, d.binary))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_of(t: &Text) -> String {
        t.slice_to_string(0..t.len_bytes())
    }

    fn slot(bytes: &[u8]) -> StdinSlot {
        let r: Box<dyn Read + Send> = Box::new(std::io::Cursor::new(bytes.to_vec()));
        Arc::new(Mutex::new(Some(r)))
    }

    #[test]
    fn everything_is_read_and_the_encoding_is_detected() {
        let body: String = (0..20_000).map(|i| format!("表示の確認 {i}\r\n")).collect();
        let e = TextEncoding::from_label("shift_jis").expect("知っている");
        let bytes =
            evo_core::encoding::encode_all(&Text::from_str(&body), e, false).expect("表せる");
        let r = read(&slot(&bytes), None, &AtomicBool::new(false), &mut ());
        assert_eq!(r.loaded.encoding, e);
        assert_eq!(body_of(&r.loaded.text), body);
        assert_eq!(r.loaded.eols.crlf, 20_000);
        assert_eq!((r.stopped, r.binary, r.error), (false, false, None));
    }

    #[test]
    fn stopping_keeps_what_has_arrived() {
        let (tx, rx) = sync_channel(4);
        tx.send(Ok("届いた分\n".as_bytes().to_vec()))
            .expect("送れる");
        struct Stop<'a>(&'a AtomicBool, Option<String>);
        impl LoadProgress for Stop<'_> {
            fn progress(&mut self, _: u64, _: u64, preview: Option<Text>) {
                if let Some(p) = preview {
                    self.1 = Some(body_of(&p));
                    self.0.store(true, Ordering::Relaxed);
                }
            }
        }
        let cancel = AtomicBool::new(false);
        let mut p = Stop(&cancel, None);
        // 送る側を開いたままなので、終わりは届かない
        let r = collect(&rx, None, &cancel, &mut p, MAX_BYTES);
        assert!(r.stopped);
        assert_eq!(body_of(&r.loaded.text), "届いた分\n");
        assert_eq!(p.1.as_deref(), Some("届いた分\n"));
        drop(tx);
    }

    #[test]
    fn the_rest_is_dropped_over_the_limit() {
        let (tx, rx) = sync_channel(4);
        tx.send(Ok(b"0123456789".to_vec())).expect("送れる");
        let r = collect(&rx, None, &AtomicBool::new(false), &mut (), 4);
        assert!(r.too_large);
        assert_eq!(body_of(&r.loaded.text), "0123");
    }

    /// 2回目は読むものがない。
    #[test]
    fn it_can_be_read_only_once() {
        let s = slot(b"a");
        let first = read(&s, None, &AtomicBool::new(false), &mut ());
        assert_eq!(body_of(&first.loaded.text), "a");
        assert!(
            read(&s, None, &AtomicBool::new(false), &mut ())
                .error
                .is_some()
        );
    }
}

//! 末尾を追うファイルの、書き足された分を読む (v0.6.16。04 §5.7、ADR-0096)。

use std::path::Path;

use evo_core::encoding::{DETECT_HEAD_BYTES, StreamDecoder, TextEncoding, detect};
use evo_core::follow::{FollowReader, FollowStep, FollowText};
use evo_platform::{FileSystem, FsErrorKind, FsResult, ReadHandle};

use crate::util::stamp;

/// 1回に読む量の上限。
const STEP_BYTES: usize = 4 << 20;
/// 文字コードを決めるのを、行の終わりが届くまで待つ量の上限。
const HOLD_BYTES: usize = 4096;

fn read_up_to(h: &mut dyn ReadHandle, max: usize) -> FsResult<Vec<u8>> {
    let mut buf = vec![0u8; max];
    let mut n = 0;
    while n < max {
        match h.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    buf.truncate(n);
    Ok(buf)
}

/// 書き足しを確かめて、あれば読む。
pub(crate) fn poll(fs: &dyn FileSystem, path: &Path, r: &mut FollowReader, cap: u64) -> FollowStep {
    poll_with(fs, path, r, cap, STEP_BYTES)
}

fn poll_with(
    fs: &dyn FileSystem,
    path: &Path,
    r: &mut FollowReader,
    cap: u64,
    step: usize,
) -> FollowStep {
    let began = r.decoder.is_some();
    match try_poll(fs, path, r, cap, step) {
        Ok(s) => s,
        Err(e) if e.kind == FsErrorKind::NotFound => {
            r.missing = true;
            FollowStep::Missing
        }
        // ログの切り替えの途中などで、少しの間だけ開けないことがある。次の回でまた確かめる
        Err(_) if began => FollowStep::Nothing,
        Err(e) => FollowStep::Failed(e.message),
    }
}

fn try_poll(
    fs: &dyn FileSystem,
    path: &Path,
    r: &mut FollowReader,
    cap: u64,
    step: usize,
) -> FsResult<FollowStep> {
    let m = fs.metadata(path)?;
    let began = r.decoder.is_some();
    let id = stamp(&m).file_id;
    if began && !r.missing && m.size == r.offset && id == r.file_id {
        return Ok(FollowStep::Nothing);
    }
    let mut h = fs.open_read(path)?;
    let m = h.meta()?;
    let id = stamp(&m).file_id;
    let restarted = began && (r.missing || m.size < r.offset || id != r.file_id);
    if restarted {
        r.restart();
    }
    r.missing = false;
    r.file_id = id;
    let mut partial = false;
    if r.decoder.is_none() {
        partial = begin(h.as_mut(), r, m.size, cap)?;
    }
    h.seek(r.offset)?;
    let mut bytes = read_up_to(h.as_mut(), step)?;
    let more = bytes.len() == step;
    settle_encoding(r, &mut bytes, m.size);
    r.offset += bytes.len() as u64;
    let encoding = r.encoding.unwrap_or(TextEncoding::Utf8);
    let decoder = r
        .decoder
        .get_or_insert_with(|| StreamDecoder::new(encoding));
    let mut text = String::new();
    decoder.feed(&bytes, false, &mut text);
    if text.is_empty() && began && !restarted {
        return Ok(FollowStep::Nothing);
    }
    Ok(FollowStep::Appended(FollowText {
        text,
        restarted,
        partial,
        more,
        encoding,
        bom: r.bom,
    }))
}

/// 読み始める所と文字コードを決める。前の部分を省いたら `true`。
fn begin(h: &mut dyn ReadHandle, r: &mut FollowReader, size: u64, cap: u64) -> FsResult<bool> {
    let head = read_up_to(h, DETECT_HEAD_BYTES)?;
    let (encoding, ascii) = match r.encoding {
        Some(e) => (e, e == TextEncoding::Utf8),
        None => {
            let d = detect(&head, (head.len() as u64) >= size);
            (d.quiet(), d.ascii)
        }
    };
    r.encoding = Some(encoding);
    r.bom = encoding.supports_bom() && head.starts_with(encoding.bom_bytes());
    r.ascii_only = !r.fixed && ascii && !r.bom;
    r.decoder = Some(StreamDecoder::new(encoding));
    r.offset = if r.bom {
        encoding.bom_bytes().len() as u64
    } else {
        0
    };
    if size.saturating_sub(r.offset) <= cap {
        return Ok(false);
    }
    // 大きなファイルは、終わりの方だけを、次の行の頭から読む
    let wide = matches!(encoding, TextEncoding::Utf16Le | TextEncoding::Utf16Be);
    let from = size - cap;
    let from = if wide { from & !1 } else { from };
    h.seek(from)?;
    let near = read_up_to(h, DETECT_HEAD_BYTES)?;
    let skip = line_start(&near, encoding);
    r.offset = from + skip as u64;
    if r.ascii_only && head.is_ascii() {
        // 先頭が ASCII だけなら、読む所で決める
        let d = detect(&near[skip..], false);
        r.encoding = Some(d.quiet());
        r.ascii_only = d.ascii;
        r.decoder = None;
    }
    Ok(true)
}

/// 次の行の頭 (改行がなければ、文字の頭)。
fn line_start(bytes: &[u8], encoding: TextEncoding) -> usize {
    let unit = |u: &[u8; 2]| match encoding {
        TextEncoding::Utf16Le => *u == [b'\n', 0],
        _ => *u == [0, b'\n'],
    };
    match encoding {
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .position(unit)
            .map_or(0, |i| (i + 1) * 2),
        _ => match bytes.iter().position(|b| *b == b'\n') {
            Some(i) => i + 1,
            // UTF-8 の文字の途中なら、次の文字まで飛ばす
            None if encoding == TextEncoding::Utf8 => {
                bytes.iter().take_while(|b| **b & 0xc0 == 0x80).count()
            }
            None => 0,
        },
    }
}

/// ASCII だけを読んできて UTF-8 とみなしていたとき、ほかの文字が届いたら文字コードを決め直す。
/// 行の途中までしか届いていなければ、その行は次の回に回す。
fn settle_encoding(r: &mut FollowReader, bytes: &mut Vec<u8>, size: u64) {
    if !r.ascii_only {
        return;
    }
    let Some(first) = bytes.iter().position(|b| !b.is_ascii()) else {
        return;
    };
    let line_done = bytes[first..].contains(&b'\n');
    let same_as_before = r.waited == Some(size);
    if !line_done && bytes.len() - first < HOLD_BYTES && !same_as_before {
        r.waited = Some(size);
        let line = bytes[..first]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |i| i + 1);
        bytes.truncate(line);
        return;
    }
    r.ascii_only = false;
    r.waited = None;
    let found = detect(bytes, false);
    let encoding = found.quiet();
    if !found.binary && Some(encoding) != r.encoding {
        r.encoding = Some(encoding);
        // それまでは ASCII だけなので、変換の途中の状態は残っていない
        r.decoder = Some(StreamDecoder::new(encoding));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_testkit::FakeFs;

    const P: &str = "/log/a.log";

    fn encoded(label: &str, s: &str) -> Vec<u8> {
        let e = TextEncoding::from_label(label).expect("知っている");
        evo_core::encoding::encode_all(&evo_text::Text::from_str(s), e, false).expect("表せる")
    }

    fn sjis(s: &str) -> Vec<u8> {
        encoded("shift_jis", s)
    }

    fn text(s: FollowStep) -> FollowText {
        match s {
            FollowStep::Appended(t) => t,
            other => panic!("{other:?}"),
        }
    }

    fn next(fs: &FakeFs, r: &mut FollowReader) -> FollowStep {
        poll(fs, Path::new(P), r, 1 << 20)
    }

    fn append(fs: &FakeFs, bytes: &[u8]) {
        let mut all = fs.get(P).unwrap_or_default();
        all.extend_from_slice(bytes);
        fs.put(P, &all);
    }

    /// 文字の途中で切れていても、残りが届いてから1文字にする。
    #[test]
    fn a_character_cut_in_the_middle_waits_for_the_rest() {
        let fs = FakeFs::new();
        let line = sjis("起動しました。表示の確認。\n");
        fs.put(P, &line);
        let mut r = FollowReader::default();
        let t = text(next(&fs, &mut r));
        assert_eq!(t.text, "起動しました。表示の確認。\n");
        assert_eq!(t.encoding.name(), "Shift_JIS");
        assert_eq!(next(&fs, &mut r), FollowStep::Nothing);
        let more = sjis("表");
        append(&fs, &more[..1]);
        assert_eq!(next(&fs, &mut r), FollowStep::Nothing);
        append(&fs, &more[1..]);
        assert_eq!(text(next(&fs, &mut r)).text, "表");
    }

    /// 始めが ASCII だけのログに Shift_JIS の行が届いたら、そこで文字コードを決める。
    #[test]
    fn the_encoding_is_settled_when_the_first_japanese_line_arrives() {
        let fs = FakeFs::new();
        fs.put(P, b"started\n");
        let mut r = FollowReader {
            // 普通に開いた文書は UTF-8 になっている
            encoding: Some(TextEncoding::Utf8),
            ..Default::default()
        };
        assert_eq!(text(next(&fs, &mut r)).text, "started\n");
        let line = sjis("エラーが起きました。\n");
        // 行の途中までは待つ
        append(&fs, &line[..3]);
        assert_eq!(next(&fs, &mut r), FollowStep::Nothing);
        append(&fs, &line[3..]);
        let t = text(next(&fs, &mut r));
        assert_eq!(t.text, "エラーが起きました。\n");
        assert_eq!(t.encoding.name(), "Shift_JIS");
        // 改行のない行も、次の回には出す
        fs.put(P, b"ok\n");
        assert!(text(next(&fs, &mut r)).restarted);
        append(&fs, "日本語".as_bytes());
        assert_eq!(next(&fs, &mut r), FollowStep::Nothing);
        let t = text(next(&fs, &mut r));
        assert_eq!(
            (t.text.as_str(), t.encoding),
            ("日本語", TextEncoding::Utf8)
        );
    }

    /// 小さくなった、消えて戻ったときは、先頭から読み直す。
    #[test]
    fn a_rotated_log_is_read_from_the_start() {
        let fs = FakeFs::new();
        fs.put(P, b"one\ntwo\n");
        let mut r = FollowReader::default();
        assert!(!text(next(&fs, &mut r)).restarted);
        fs.put(P, b"new\n");
        let t = text(next(&fs, &mut r));
        assert!(t.restarted);
        assert_eq!(t.text, "new\n");
        fs.remove(Path::new(P)).expect("消せる");
        assert_eq!(next(&fs, &mut r), FollowStep::Missing);
        // 前より大きくても、別のものとして読む
        fs.put(P, b"again and again\n");
        let t = text(next(&fs, &mut r));
        assert!(t.restarted);
        assert_eq!(t.text, "again and again\n");
    }

    /// 大きなファイルは、終わりの方だけを行の頭から読む。UTF-16 でも位置がずれない。
    #[test]
    fn only_the_tail_of_a_large_file_is_read() {
        let fs = FakeFs::new();
        let body: String = (0..1000).map(|i| format!("行 {i:04}\n")).collect();
        for (label, bytes) in [
            ("utf-8", body.clone().into_bytes()),
            ("shift_jis", sjis(&body)),
            ("utf-16le", encoded("utf-16le", &body)),
            ("utf-16be", encoded("utf-16be", &body)),
        ] {
            fs.put(P, &bytes);
            let mut r = FollowReader {
                encoding: TextEncoding::from_label(label),
                ..Default::default()
            };
            let t = text(poll(&fs, Path::new(P), &mut r, 201));
            assert!(t.partial, "{label}");
            assert!(t.text.starts_with("行 09"), "{label}: {:?}", t.text);
            assert!(t.text.ends_with("行 0999\n"), "{label}");
        }
    }

    /// 1回で読み切れなければ、続きがあると返す。
    #[test]
    fn a_long_append_is_read_in_steps() {
        let fs = FakeFs::new();
        fs.put(P, "あいうえおかきくけこ\n".as_bytes());
        let mut r = FollowReader::default();
        let mut all = String::new();
        for _ in 0..40 {
            match poll_with(&fs, Path::new(P), &mut r, 1 << 20, 4) {
                FollowStep::Appended(t) => all.push_str(&t.text),
                FollowStep::Nothing => {}
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(all, "あいうえおかきくけこ\n");
    }
}

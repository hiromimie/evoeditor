//! 文字コードの判定 (04 §4.2、§4.3、ADR-0099)。

use std::sync::OnceLock;

use encoding_rs::{EUC_JP, Encoding, ISO_2022_JP, SHIFT_JIS, UTF_16BE, UTF_16LE};

use super::{TextEncoding, decode_all};

/// 判定に使うバイト数 (04 §4.2)。
pub const DETECT_HEAD_BYTES: usize = 64 * 1024;

/// 判定の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Detection {
    /// 文字コード
    pub encoding: TextEncoding,
    /// BOM があったか
    pub bom: bool,
    /// 確信が低いか (04 §4.2)
    pub low_confidence: bool,
    /// 日本語以外の文字コードと判定したので、利用者に確かめる必要があるか
    pub needs_confirm: bool,
    /// テキストでないと判断したか (04 §4.3)
    pub binary: bool,
    /// ASCII だけだったので UTF-8 とみなしたか。後ろにほかの文字があれば、そこで決め直す
    pub ascii: bool,
    /// 確かめる必要があるときの、日本語として読める文字コード。尋ねられない場面で使う
    pub japanese: Option<TextEncoding>,
}

impl Detection {
    fn sure(encoding: TextEncoding) -> Self {
        Self {
            encoding,
            bom: false,
            low_confidence: false,
            needs_confirm: false,
            binary: false,
            ascii: false,
            japanese: None,
        }
    }

    /// 尋ねられない場面 (検索、Git、コマンドの出力など) で使う文字コード。はっきりしなければ、
    /// 日本語として読めるものを選ぶ。
    pub fn quiet(&self) -> TextEncoding {
        self.japanese.unwrap_or(self.encoding)
    }
}

/// UTF-16 の推定の境目 (案。M1 で見直す)。
const UTF16_NUL_HIGH: f64 = 0.20;
const UTF16_NUL_LOW: f64 = 0.01;
/// テキストでないと判断する NUL の割合 (案。M1 で見直す)。
const BINARY_NUL_RATIO: f64 = 0.01;
/// chardetng の判定の確信が低いとみなす、非 ASCII のバイトの数 (案。M1 で見直す)。
const LOW_CONFIDENCE_NON_ASCII: usize = 32;
/// 確かめずに日本語とみなす、日本語らしさ ([`quality`]) の下限。
const JAPANESE_SURE: f64 = 0.7;
/// 2つの文字コードの日本語らしさが、はっきり違うとみなす差。
const CLEARLY_BETTER: f64 = 0.3;

/// バイト列から文字コードを判定する (04 §4.2、§4.3)。`whole` は、これで全部か。
///
/// 先頭の [`DETECT_HEAD_BYTES`] で決まらなければ (ASCII だけか、確信が低い)、残りから
/// ASCII でない行を集めて決める。だから、持っている分は全部渡すとよい。
pub fn detect(bytes: &[u8], whole: bool) -> Detection {
    let head = &bytes[..bytes.len().min(DETECT_HEAD_BYTES)];
    let rest = &bytes[head.len()..];
    let label = declared(head);
    let first = detect_part(head, whole && rest.is_empty(), label);
    let unsure = first.ascii || first.low_confidence || first.needs_confirm;
    let wide = matches!(
        first.encoding,
        TextEncoding::Utf16Le | TextEncoding::Utf16Be
    );
    if rest.is_empty() || !unsure || wide || first.binary {
        return first;
    }
    let mut sample = Vec::new();
    if !first.ascii {
        gather(head, &mut sample);
    }
    let before = sample.len();
    gather(rest, &mut sample);
    if sample.len() == before {
        return first;
    }
    let found = detect_part(&sample, false, label);
    if found.binary { first } else { found }
}

/// ASCII でない文字か ISO-2022-JP の切り替えのある行を、合わせて [`DETECT_HEAD_BYTES`] まで集める。
fn gather(bytes: &[u8], out: &mut Vec<u8>) {
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        if out.len() >= DETECT_HEAD_BYTES {
            break;
        }
        if first_hint(line).is_some() {
            let room = DETECT_HEAD_BYTES - out.len();
            out.extend_from_slice(&line[..line.len().min(room)]);
        }
    }
}

/// 文字コードを決める手がかり (ASCII でないバイトか、ISO-2022-JP の切り替え) の最初の位置。
/// 終わりで切れた切り替えかもしれないものも含む。
pub fn first_hint(bytes: &[u8]) -> Option<usize> {
    bytes.iter().enumerate().position(|(i, b)| {
        !b.is_ascii() || (*b == 0x1B && (i + 3 > bytes.len() || is_escape(&bytes[i..])))
    })
}

/// 前から知っている文字コードを手がかりにして決める。読み直し、Git の過去の内容、履歴で使う。
///
/// 同じファイルの前の内容なので、ふつうは `hint` で読める。違う文字コードに変えた前後だけ、
/// 判定したもので読む (04 §4.2)。返すのは文字コードと BOM の有無。
pub fn detect_with_hint(bytes: &[u8], whole: bool, hint: TextEncoding) -> (TextEncoding, bool) {
    let d = detect(bytes, whole);
    let wide = |e| matches!(e, TextEncoding::Utf16Le | TextEncoding::Utf16Be);
    if d.bom || d.encoding == hint {
        return (d.encoding, d.bom);
    }
    if d.ascii || bytes.is_empty() {
        // どちらで読んでも同じ。UTF-16 の文書の、前の内容が ASCII のときは除く
        return (if wide(hint) { d.encoding } else { hint }, false);
    }
    if d.encoding == TextEncoding::Utf8 && !d.binary && !d.low_confidence {
        return (d.encoding, false);
    }
    if wide(hint) || hint == TextEncoding::Utf8 {
        let keep = if hint == TextEncoding::Utf8 {
            false
        } else {
            d.binary || d.needs_confirm
        };
        return (if keep { hint } else { d.quiet() }, false);
    }
    let sample = {
        let mut s = Vec::new();
        gather(bytes, &mut s);
        s
    };
    let (now, before) = (read(d.quiet(), &sample), read(hint, &sample));
    let better = d.quiet().is_japanese_legacy()
        && if hint.is_japanese_legacy() {
            now.quality > before.quality + CLEARLY_BETTER
        } else {
            now.quality >= 0.9
        };
    let broken = before.bad > now.bad;
    (if broken || better { d.quiet() } else { hint }, false)
}

/// 小さなテキストを、判定した文字コードで読む (設定、タスク、メッセージ、コマンドの出力など)。
/// BOM は外す。
pub fn decode_guess(bytes: &[u8]) -> String {
    let d = detect(bytes, true);
    let enc = d.quiet();
    let body = if d.bom {
        &bytes[enc.bom_bytes().len()..]
    } else {
        bytes
    };
    if enc != TextEncoding::Utf8 {
        let (text, bad) = decode_all(enc, body);
        let wide = matches!(enc, TextEncoding::Utf16Le | TextEncoding::Utf16Be);
        let clean = bad.is_none() || !text.contains('\u{FFFD}');
        let mixed = || body.split(|b| *b == b'\n').any(is_long_utf8);
        if wide || (clean && !mixed()) {
            return text;
        }
    }
    decode_lines(body)
}

/// UTF-8 の3バイト以上の文字がある、正しい UTF-8 か。日本語の文字はどれもこの形で、ほかの文字コードの
/// 文がたまたまこう読めることはまずない。
fn is_long_utf8(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok_and(|s| s.chars().any(|c| c.len_utf8() >= 3))
}

/// 行ごとに文字コードが違うかもしれない文を読む (いくつもの道具の出力、古いコミットのメッセージ)。
///
/// UTF-8 として正しい行はそのまま読み、ほかの行は、合わせて判定した文字コードで読む。
pub fn decode_lines(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    let lines = || bytes.split_inclusive(|b| *b == b'\n');
    let mut sample = Vec::new();
    for l in lines().filter(|l| std::str::from_utf8(l).is_err()) {
        if sample.len() >= DETECT_HEAD_BYTES {
            break;
        }
        sample.extend_from_slice(&l[..l.len().min(DETECT_HEAD_BYTES)]);
    }
    let most = detect(&sample, true).quiet();
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 2);
    for l in lines() {
        match std::str::from_utf8(l) {
            // 2バイトの文字だけなら、Shift_JIS の半角カナかもしれない
            Ok(s) if s.is_ascii() || !most.is_japanese_legacy() || is_long_utf8(l) => {
                out.push_str(s);
            }
            _ => {
                let (text, _) = decode_all(most, l);
                if text.contains('\u{FFFD}') {
                    out.push_str(&decode_all(detect(l, true).quiet(), l).0);
                } else {
                    out.push_str(&text);
                }
            }
        }
    }
    out
}

/// 確かめる画面に出す候補。文字コードと、ASCII でない文字のある最初の行をそれで読んだもの。
/// 日本語として読めるものを先にする。
pub fn previews(bytes: &[u8], whole: bool) -> Vec<(TextEncoding, String)> {
    const CHARS: usize = 24;
    let d = detect(bytes, whole);
    let mut sample = Vec::new();
    gather(&bytes[..bytes.len().min(1 << 20)], &mut sample);
    let mut list: Vec<(TextEncoding, Read)> = [SHIFT_JIS, EUC_JP]
        .into_iter()
        .map(TextEncoding::Legacy)
        .map(|e| (e, read(e, &sample)))
        .filter(|(_, r)| r.bad == 0 && r.quality > 0.0)
        .collect();
    list.sort_by(|a, b| b.1.quality.total_cmp(&a.1.quality));
    let at = list
        .iter()
        .position(|(_, r)| !r.likely())
        .unwrap_or(list.len());
    if !list.iter().any(|(e, _)| *e == d.encoding) {
        list.insert(at, (d.encoding, Read::default()));
    }
    let line = sample
        .split(|b| *b == b'\n')
        .find(|l| first_hint(l).is_some())
        .unwrap_or_default();
    list.into_iter()
        .map(|(e, _)| {
            let text = decode_all(e, line).0;
            let text = text.trim();
            // ASCII だけが長く続く行では、読める所の少し前から見せる
            let from = text.chars().position(|c| !c.is_ascii()).unwrap_or(0);
            let skip = from.saturating_sub(CHARS / 3);
            (e, text.chars().skip(skip).take(CHARS).collect())
        })
        .collect()
}

/// 1つの塊から決める。`label` はファイルの中の宣言。
fn detect_part(head: &[u8], whole: bool, label: Option<&'static Encoding>) -> Detection {
    // 段 1: BOM
    for enc in [
        TextEncoding::Utf8,
        TextEncoding::Utf16Le,
        TextEncoding::Utf16Be,
    ] {
        if head.starts_with(enc.bom_bytes()) {
            return Detection {
                bom: true,
                ..Detection::sure(enc)
            };
        }
    }
    let utf8 = Detection::sure(TextEncoding::Utf8);
    if head.is_empty() {
        return Detection {
            ascii: true,
            ..utf8
        };
    }
    // 段 2: BOM のない UTF-16
    if let Some(enc) = utf16(head, whole) {
        return Detection {
            low_confidence: true,
            ..Detection::sure(enc)
        };
    }
    // テキストでない判断 (04 §4.3)
    let nul = head.iter().filter(|&&b| b == 0).count() as f64;
    if nul >= BINARY_NUL_RATIO * head.len() as f64 {
        return Detection {
            binary: true,
            ..utf8
        };
    }
    let japanese_label = label
        .map(TextEncoding::from_encoding)
        .filter(|e| e.is_japanese_legacy());
    // 段 3: UTF-8 として正しいか (先頭の最後で切れた文字は不正とみなさない)
    let valid_utf8 = match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(e) => !whole && e.error_len().is_none() && e.valid_up_to() + 4 > head.len(),
    };
    if valid_utf8 {
        if !head.is_ascii() {
            return utf8;
        }
        if (0..head.len()).any(|i| is_escape(&head[i..])) {
            return Detection::sure(TextEncoding::Legacy(ISO_2022_JP));
        }
        // 中身は ASCII だけでも、宣言があれば、後で書き足す日本語をその文字コードで保存する
        return Detection {
            ascii: true,
            encoding: japanese_label.unwrap_or(TextEncoding::Utf8),
            ..utf8
        };
    }
    if mostly_utf8(head) {
        return Detection {
            low_confidence: true,
            ..utf8
        };
    }
    let non_ascii = head.iter().filter(|b| !b.is_ascii()).count();
    let japanese = |encoding| Detection {
        low_confidence: non_ascii < LOW_CONFIDENCE_NON_ASCII,
        ..Detection::sure(encoding)
    };
    // 段 4: ファイルの中の宣言
    if let Some(l) = label {
        let enc = TextEncoding::from_encoding(l);
        let r = read(enc, head);
        if r.bad == 0 && enc.is_japanese_legacy() {
            return Detection::sure(enc);
        }
        if r.bad == 0 && !l.is_single_byte() && enc != TextEncoding::Utf8 {
            return Detection {
                low_confidence: true,
                needs_confirm: true,
                ..Detection::sure(enc)
            };
        }
    }
    // 段 5: chardetng と、日本語らしさ
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    detector.feed(head, whole);
    let guess = TextEncoding::from_encoding(detector.guess(None, chardetng::Utf8Detection::Deny));
    let sjis = (TextEncoding::Legacy(SHIFT_JIS), read_sjis(head));
    let euc = (TextEncoding::Legacy(EUC_JP), read_euc(head));
    if guess.is_japanese_legacy() {
        let (mine, other) = if guess == euc.0 {
            (&euc, &sjis)
        } else {
            (&sjis, &euc)
        };
        let clearly =
            other.1.quality >= JAPANESE_SURE && other.1.quality > mine.1.quality + CLEARLY_BETTER;
        let swap = guess != TextEncoding::Legacy(ISO_2022_JP) && clearly;
        return japanese(if swap { other.0 } else { guess });
    }
    let best = if euc.1.quality > sjis.1.quality {
        &euc
    } else {
        &sjis
    };
    if best.1.sure() {
        return japanese(best.0);
    }
    Detection {
        low_confidence: true,
        needs_confirm: true,
        japanese: best.1.likely().then_some(best.0),
        ..Detection::sure(guess)
    }
}

fn is_escape(b: &[u8]) -> bool {
    const SEQS: [&[u8]; 6] = [
        b"\x1b$B", b"\x1b$@", b"\x1b(J", b"\x1b(I", b"\x1b$(D", b"\x1b$(O",
    ];
    b.first() == Some(&0x1B) && SEQS.iter().any(|s| b.starts_with(s))
}

/// BOM のない UTF-16 か (04 §4.2 の段 2)。
///
/// ASCII が多ければ NUL の並び方で分かる。日本語だけの文章は NUL が改行と空白にしか出ないので、
/// 読んでみて、ほとんどが日本語の文章に出る文字になるかで決める。
fn utf16(head: &[u8], whole: bool) -> Option<TextEncoding> {
    let pairs = head.len() / 2;
    if pairs == 0 {
        return None;
    }
    let nuls = |skip: usize| {
        head[..pairs * 2]
            .iter()
            .skip(skip)
            .step_by(2)
            .filter(|&&b| b == 0)
            .count()
    };
    let (even, odd) = (nuls(0), nuls(1));
    let n = pairs as f64;
    let (e, o) = (even as f64, odd as f64);
    if o >= UTF16_NUL_HIGH * n && e < UTF16_NUL_LOW * n {
        return Some(TextEncoding::Utf16Le);
    }
    if e >= UTF16_NUL_HIGH * n && o < UTF16_NUL_LOW * n {
        return Some(TextEncoding::Utf16Be);
    }
    if even == 0 && odd == 0 && head.is_ascii() {
        // NUL のない ASCII だけの並びは、下で読んでみても UTF-16 と決まらない (改行、空白、英数字の
        // どれにもならず、かなの証拠も ASCII だけの並びでは使わない)。ふつうのソースコードはここで終わる
        return None;
    }
    if whole && head.len() % 2 == 1 {
        return None;
    }
    // 「一」(U+4E00) や全角の空白 (U+3000) があるので、NUL の側だけでは決められない
    let known = |enc: &'static Encoding| {
        let (mut all, mut ascii, mut odd, mut wide, mut known, mut kana) =
            (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        let (text, _) = enc.decode_without_bom_handling(&head[..pairs * 2]);
        for c in text.chars() {
            all += 1;
            match kind(c) {
                Kind::Ascii => ascii += 1,
                k @ (Kind::Kana | Kind::Common | Kind::Mark) => {
                    wide += 1;
                    known += 1;
                    kana += usize::from(k == Kind::Kana);
                }
                Kind::Rare | Kind::Half => wide += 1,
                Kind::Other | Kind::Bad => odd += 1,
            }
        }
        // 改行や空白があるか、かなが並んでいる
        let evidence = ascii > 0 || (kana >= 3 && kana * 5 >= all && !head.is_ascii());
        let japanese = odd * 20 <= all && known * 2 > wide && evidence;
        if japanese { known } else { 0 }
    };
    let (le, be) = (known(UTF_16LE), known(UTF_16BE));
    match le.max(be) {
        0 => None,
        n if n == le => Some(TextEncoding::Utf16Le),
        _ => Some(TextEncoding::Utf16Be),
    }
}

/// 一部だけが壊れた UTF-8 か。正しい文字が、不正な並びの4倍以上あればそうみなす。
fn mostly_utf8(bytes: &[u8]) -> bool {
    let (mut good, mut bad) = (0usize, 0usize);
    for part in bytes.utf8_chunks() {
        good += part.valid().chars().filter(|c| !c.is_ascii()).count();
        bad += usize::from(!part.invalid().is_empty());
    }
    good >= 4 && good >= bad * 4
}

/// ファイルの中の、文字コードの宣言 (HTML、XML、CSS、`coding:`、`fileencoding=`)。
fn declared(head: &[u8]) -> Option<&'static Encoding> {
    const LOOK: usize = 1024;
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let head: String = head[..head.len().min(LOOK)]
        .iter()
        .map(|b| if b.is_ascii() { *b as char } else { ' ' })
        .collect::<String>()
        .to_ascii_lowercase();
    let name = |s: &str| {
        let s = s.trim_start_matches([' ', '\t', '"', '\'']);
        let end = s
            .find(|c: char| !(c.is_ascii_alphanumeric() || "-_.:".contains(c)))
            .unwrap_or(s.len());
        let label = s[..end].trim_end_matches("-unix").trim_end_matches("-dos");
        TextEncoding::from_label(label).map(TextEncoding::encoding_rs)
    };
    let after = |s: &str, key: &str| {
        let at = s.find(key)? + key.len();
        name(s[at..].trim_start().strip_prefix(['=', ':'])?)
    };
    let body = head.trim_start();
    if body.starts_with("<?xml") {
        let decl = &body[..body.find("?>").unwrap_or(body.len())];
        return after(decl, "encoding");
    }
    if let Some(s) = body.strip_prefix("@charset") {
        return name(s);
    }
    // `# -*- coding: euc-jp -*-` と `vim: set fileencoding=cp932 :` は初めの2行だけ
    let lines = head.lines().take(2);
    if let Some(e) = lines
        .filter(|l| {
            l.trim_start()
                .starts_with(['#', '/', '*', ';', '"', '-', '%', '<'])
        })
        .find_map(|l| after(l, "coding"))
    {
        return Some(e);
    }
    head.match_indices("<meta").find_map(|(i, _)| {
        let tag = &head[i..];
        after(&tag[..tag.find('>').unwrap_or(tag.len())], "charset")
    })
}

/// 日本語の文章での、文字の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ascii,
    /// ひらがなとカタカナ
    Kana,
    /// よく使う漢字
    Common,
    /// 句読点、全角の英数字、よく使う記号
    Mark,
    /// 半角カナ
    Half,
    /// そのほかの漢字
    Rare,
    /// 日本語の文章にまず出ない文字
    Other,
    /// 読めないバイト
    Bad,
}

fn kind(c: char) -> Kind {
    match c {
        '\t' | '\n' | '\r' | '\u{c}' | '\u{1b}' | ' '..='~' => Kind::Ascii,
        '\u{3041}'..='\u{3096}' | '\u{309B}'..='\u{309E}' | '\u{30A1}'..='\u{30FE}' => Kind::Kana,
        '\u{4E00}'..='\u{9FFF}' if common().contains(c) => Kind::Common,
        '\u{4E00}'..='\u{9FFF}' | '\u{F929}'..='\u{FA2D}' => Kind::Rare,
        '\u{3000}'..='\u{3015}'
        | '\u{FF01}'..='\u{FF5E}'
        | '\u{FFE5}'
        | '\u{2460}'..='\u{2473}'
        | '\u{2160}'..='\u{2169}'
        | '\u{2190}'..='\u{2193}'
        | '\u{2500}'..='\u{254B}'
        | '\u{2010}'..='\u{2026}'
        | '■'
        | '□'
        | '▲'
        | '△'
        | '▼'
        | '▽'
        | '◆'
        | '◇'
        | '○'
        | '◎'
        | '●'
        | '★'
        | '☆'
        | '※'
        | '×'
        | '÷'
        | '±'
        | '㈱'
        | '㈲'
        | '№'
        | '℡'
        | '㎜'
        | '㎝'
        | '㎞'
        | '㎎'
        | '㎏'
        | '㎡'
        | '㍻'
        | '㍼'
        | '㍽'
        | '㍾'
        | '㍉'
        | '㌔'
        | '㌢'
        | '㍍'
        | '㌘'
        | '㌧'
        | '㍑'
        | '㌫' => Kind::Mark,
        '\u{FF61}'..='\u{FF9F}' => Kind::Half,
        '\u{FFFD}' | '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' => Kind::Bad,
        _ => Kind::Other,
    }
}

/// 文字コードで読んでみた結果。
#[derive(Debug, Clone, Copy, Default)]
struct Read {
    /// ASCII でない文字の数
    chars: usize,
    /// 読めなかった数
    bad: usize,
    kana: usize,
    hiragana: usize,
    half: usize,
    /// 続いている半角カナのいちばん長いもの
    half_run: usize,
    /// 2バイトの文字の数と、そのうち2バイト目が ASCII でないものの数 (Shift_JIS だけ数える)
    pairs: usize,
    high: usize,
    /// 日本語らしさ。ASCII でない文字の重みの平均で、1 がいちばん日本語らしい
    quality: f64,
}

/// `enc` で読んで、日本語らしさを測る (04 §4.2)。
fn read(enc: TextEncoding, bytes: &[u8]) -> Read {
    if enc == TextEncoding::Legacy(SHIFT_JIS) {
        return read_sjis(bytes);
    }
    if enc == TextEncoding::Legacy(EUC_JP) {
        return read_euc(bytes);
    }
    let (text, _) = enc.encoding_rs().decode_without_bom_handling(bytes);
    measure(&text)
}

fn measure(text: &str) -> Read {
    // 終わりで切れた文字は数えない
    let text = text.strip_suffix('\u{FFFD}').unwrap_or(text);
    let mut r = Read::default();
    let mut sum = 0.0;
    // ー と ア〜ソ。キリル文字の文書を Shift_JIS で読むと、半角カナは タ〜゜ だけになる
    let mut first_half = 0usize;
    // 続いている半角カナの、数と、長さが奇数のものの数
    let (mut runs, mut odd_runs) = (0usize, 0usize);
    // 濁点の付かない文字の後の濁点
    let mut stray = 0usize;
    let mut run = 0usize;
    let mut before = ' ';
    for c in text.chars().chain([' ']) {
        let k = kind(c);
        if k == Kind::Half {
            run += 1;
            stray += usize::from(matches!(c, 'ﾞ' | 'ﾟ') && !takes_mark(before, c));
        } else if run > 0 {
            r.half_run = r.half_run.max(run);
            runs += 1;
            odd_runs += run % 2;
            run = 0;
        }
        before = c;
        if k == Kind::Ascii {
            continue;
        }
        r.chars += 1;
        sum += match k {
            Kind::Kana => {
                r.kana += 1;
                r.hiragana += usize::from(c < '\u{30A0}');
                1.0
            }
            Kind::Common => 1.0,
            Kind::Mark => 0.8,
            Kind::Half => {
                r.half += 1;
                first_half += usize::from(('\u{FF70}'..='\u{FF7F}').contains(&c));
                0.0
            }
            Kind::Rare => 0.3,
            Kind::Other | Kind::Ascii => 0.0,
            Kind::Bad => {
                r.bad += 1;
                -3.0
            }
        };
    }
    // 韓国語の文字も、2バイトずつ半角カナに見える。そのときは、どの続きも長さが偶数になる
    let hangul = runs >= 3 && odd_runs == 0;
    let half = first_half * 5 >= r.half && r.half_run >= 2 && stray * 10 <= r.half && !hangul;
    sum += r.half as f64
        * match half {
            // 口座振替のデータのように、半角カナだけのファイルもある
            true if r.half == r.chars => 0.9,
            true => 0.75,
            false => 0.15,
        };
    if r.chars > 0 {
        r.quality = sum / r.chars as f64;
    }
    r
}

/// 半角の濁点と半濁点が付く文字か。
fn takes_mark(base: char, mark: char) -> bool {
    match mark {
        'ﾟ' => matches!(base, 'ﾊ'..='ﾎ'),
        _ => matches!(base, 'ｳ' | 'ｶ'..='ﾄ' | 'ﾊ'..='ﾎ'),
    }
}

fn read_sjis(bytes: &[u8]) -> Read {
    let (text, _) = SHIFT_JIS.decode_without_bom_handling(bytes);
    let mut r = measure(&text);
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let two = matches!(b, 0x81..=0x9F | 0xE0..=0xFC);
        if let (true, Some(t)) = (two, bytes.get(i + 1)) {
            r.pairs += 1;
            r.high += usize::from(!t.is_ascii());
        }
        i += 1 + usize::from(two);
    }
    r
}

fn read_euc(bytes: &[u8]) -> Read {
    let (text, _) = EUC_JP.decode_without_bom_handling(bytes);
    let mut r = measure(&text);
    // 半角カナが続くと、Shift_JIS では 0x8E で始まる漢字だけに見える
    if r.half >= 2 && r.half == r.chars {
        r.quality = JAPANESE_SURE + CLEARLY_BETTER;
    }
    r
}

impl Read {
    /// 確かめずに日本語とみなすか。
    ///
    /// 少ない文字では、ほかの言語の文書がたまたま日本語に読めることがある。欧文の「’」や「–」と
    /// 後ろの英字は Shift_JIS の漢字1文字に、中国語と韓国語は EUC-JP の漢字に見える。
    fn sure(&self) -> bool {
        // 半角カナの範囲は、タイ語や韓国語などの普通の文字と重なる
        if self.quality < JAPANESE_SURE || self.half > (self.chars - self.half) * 2 {
            return false;
        }
        if self.pairs > 0 {
            // Shift_JIS
            let mixed = self.high * 5 >= self.pairs || (self.high > 0 && self.quality >= 0.8);
            return self.hiragana > 0 || self.kana >= 2 || (self.chars >= 2 && mixed);
        }
        (self.kana >= 2 && self.chars >= 3) || (self.chars >= 6 && self.quality >= 0.97)
    }

    /// 尋ねられない場面で日本語とみなすか。文字が多いほど、はっきり日本語でなければならない。
    fn likely(&self) -> bool {
        let floor = match self.chars {
            0 => return false,
            1..=6 => 0.6,
            7..=15 => 0.8,
            _ => 0.85,
        };
        // 英字の続きが1文字に見えただけのもの (「’s」など) を除く
        self.quality >= floor && (self.pairs == 0 || self.high > 0 || self.kana >= 2)
    }
}

/// よく使う漢字の集まり。
struct Common([u64; COMMON_WORDS]);

const COMMON_FIRST: u32 = 0x4E00;
const COMMON_WORDS: usize = (0xA000 - 0x4E00) / 64;

impl Common {
    fn contains(&self, c: char) -> bool {
        let i = u32::from(c).wrapping_sub(COMMON_FIRST) as usize;
        self.0.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1)
    }
}

fn common() -> &'static Common {
    static SET: OnceLock<Common> = OnceLock::new();
    SET.get_or_init(|| {
        let mut set = Common([0; COMMON_WORDS]);
        for c in COMMON_KANJI.chars() {
            let i = (u32::from(c) - COMMON_FIRST) as usize;
            if let Some(w) = set.0.get_mut(i / 64) {
                *w |= 1 << (i % 64);
            }
        }
        set
    })
}

/// 小学校で習う漢字 (1,026字) と、地名、人名、事務やソフトウェアの文書でよく使う漢字。
const COMMON_KANJI: &str = "\
    一右雨円王音下火花貝学気九休玉金空月犬見五口校左三山子四糸字耳七車手十出女小上森\
    人水正生青夕石赤千川先早草足村大男竹中虫町天田土二日入年白八百文木本名目立力林六\
    引羽雲園遠何科夏家歌画回会海絵外角楽活間丸岩顔汽記帰弓牛魚京強教近兄形計元言原戸\
    古午後語工公広交光考行高黄合谷国黒今才細作算止市矢姉思紙寺自時室社弱首秋週春書少\
    場色食心新親図数西声星晴切雪船線前組走多太体台地池知茶昼長鳥朝直通弟店点電刀冬当\
    東答頭同道読内南肉馬売買麦半番父風分聞米歩母方北毎妹万明鳴毛門夜野友用曜来里理話\
    悪安暗医委意育員院飲運泳駅央横屋温化荷界開階寒感漢館岸起期客究急級宮球去橋業曲局\
    銀区苦具君係軽血決研県庫湖向幸港号根祭皿仕死使始指歯詩次事持式実写者主守取酒受州\
    拾終習集住重宿所暑助昭消商章勝乗植申身神真深進世整昔全相送想息速族他打対待代第題\
    炭短談着注柱丁帳調追定庭笛鉄転都度投豆島湯登等動童農波配倍箱畑発反坂板皮悲美鼻筆\
    氷表秒病品負部服福物平返勉放味命面問役薬由油有遊予羊洋葉陽様落流旅両緑礼列練路和\
    愛案以衣位茨印英栄媛塩岡億加果貨課芽賀改械害街各覚潟完官管関観願岐希季旗器機議求\
    泣給挙漁共協鏡競極熊訓軍郡群径景芸欠結建健験固功好香候康佐差菜最埼材崎昨札刷察参\
    産散残氏司試児治滋辞鹿失借種周祝順初松笑唱焼照城縄臣信井成省清静席積折節説浅戦選\
    然争倉巣束側続卒孫帯隊達単置仲沖兆低底的典伝徒努灯働特徳栃奈梨熱念敗梅博阪飯飛必\
    票標不夫付府阜富副兵別辺変便包法望牧末満未民無約勇要養浴利陸良料量輪類令冷例連老\
    労録圧囲移因永営衛易益液演応往桜可仮価河過快解格確額刊幹慣眼紀基寄規喜技義逆久旧\
    救居許境均禁句型経潔件険検限現減故個護効厚耕航鉱構興講告混査再災妻採際在財罪殺雑\
    酸賛士支史志枝師資飼示似識質舎謝授修述術準序招証象賞条状常情織職制性政勢精製税責\
    績接設絶祖素総造像増則測属率損貸態団断築貯張停提程適統堂銅導得毒独任燃能破犯判版\
    比肥非費備評貧布婦武復複仏粉編弁保墓報豊防貿暴脈務夢迷綿輸余容略留領歴胃異遺域宇\
    映延沿恩我灰拡革閣割株干巻看簡危机揮貴疑吸供胸郷勤筋系敬警劇激穴券絹権憲源厳己呼\
    誤后孝皇紅降鋼刻穀骨困砂座済裁策冊蚕至私姿視詞誌磁射捨尺若樹収宗就衆従縦縮熟純処\
    署諸除承将傷障蒸針仁垂推寸盛聖誠舌宣専泉洗染銭善奏窓創装層操蔵臓存尊退宅担探誕段\
    暖値宙忠著庁頂腸潮賃痛敵展討党糖届難乳認納脳派拝背肺俳班晩否批秘俵腹奮並陛閉片補\
    暮宝訪亡忘棒枚幕密盟模訳郵優預幼欲翌乱卵覧裏律臨朗論丈丙丞丼之乙也亀了互亥亮介伊\
    伺但佑併依促俺偏傘傾僕償充免凍凛刺削剛剰匠匿卯即却又及吉含哉哲啓噌堀堺塚填壁壊壬\
    契如妙妥娘嬉寂寅寝尼崖嶋巳帽幅幡床庚廃廊弘弧彦彩彰影彼征御微徴忙怒怖恐恵慢慮戊戌\
    扉払扱抑抜押抽拒挟挿捕掃掛控掲描換握携摩撮擦斉斎斗斜既旨旭昇昌是晃普智更替杉杯枠\
    柳柴柿栗桁桃桑梶棄棚椅椎概榎橘欄欧歳殊沈沙沢沼津洲浜浦浩浮涼淀淡淵添渇渉渡溶滞澤\
    濃瀬炊煎煩煮狙狭玄瑠璃環瓶甲畳癸監盤眠督瞬礎祐租稜稲稼稿穂突窪竜端箇箸範粋粗紛継\
    維綾緊締繁缶翔致舗芝茂荒菊菓葛蓮薄藤融衝袋襖触託詳誰請諒諾豪販貫貼超越距跡踏軸載\
    輔輝轄辛辰込途遅違遷還邉邊那酉酢醤鈴鍋鍵鎖闇阿陰隆隠雄離露靴鞄韓響頃項頻頼颯飴餅\
    騒驚髙鮮鶴麺齊齢龍";

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::IBM866;

    #[test]
    fn detect_order() {
        assert_eq!(
            detect(b"\xEF\xBB\xBFabc", true).encoding,
            TextEncoding::Utf8
        );
        assert!(detect(b"\xEF\xBB\xBFabc", true).bom);
        assert_eq!(detect(b"\xFF\xFEa\0", true).encoding, TextEncoding::Utf16Le);
        let le: Vec<u8> = "hello world"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let d = detect(&le, true);
        assert_eq!(d.encoding, TextEncoding::Utf16Le);
        assert!(d.low_confidence);
        let be: Vec<u8> = "hello world"
            .encode_utf16()
            .flat_map(|u| u.to_be_bytes())
            .collect();
        assert_eq!(detect(&be, true).encoding, TextEncoding::Utf16Be);
        assert_eq!(
            detect("日本語".as_bytes(), true).encoding,
            TextEncoding::Utf8
        );
        assert_eq!(
            detect(b"abc \x1b$B$\"\x1b(B", true).encoding,
            TextEncoding::Legacy(ISO_2022_JP)
        );
        let (sjis, _, _) =
            SHIFT_JIS.encode("日本語のテキストです。これは Shift_JIS で書いた文章です。");
        assert_eq!(
            detect(&sjis, true).encoding,
            TextEncoding::Legacy(SHIFT_JIS)
        );
        let (euc, _, _) = EUC_JP.encode("日本語のテキストです。これは EUC-JP で書いた文章です。");
        assert_eq!(detect(&euc, true).encoding, TextEncoding::Legacy(EUC_JP));
        let mut bin = vec![1u8; 100];
        bin[10] = 0;
        bin[50] = 0;
        assert!(detect(&bin, true).binary);
        // 先頭の最後で切れた UTF-8 は不正とみなさない
        let s = "あいう".as_bytes();
        assert_eq!(detect(&s[..7], false).encoding, TextEncoding::Utf8);
    }

    /// 日本語の文字が少ない Shift_JIS を、欧文などと間違えない (04 §4.2、v0.6.16)。
    #[test]
    fn detect_short_shift_jis() {
        for s in [
            "みかん\r\nbanana\r\nりんご\r\napple\r\n",
            "りんご",
            "の",
            "a あ b い c う",
            "# メモ\n",
            "テスト",
            "東京都\r\n大阪府\r\n",
            "名前,住所\r\n山田,東京都\r\n",
            "error: 失敗",
        ] {
            let (b, _, lost) = SHIFT_JIS.encode(s);
            assert!(!lost, "{s:?}");
            let d = detect(&b, true);
            assert_eq!(d.encoding, TextEncoding::Legacy(SHIFT_JIS), "{s:?}");
            assert!(d.low_confidence && !d.needs_confirm, "{s:?}");
        }
        // 先頭だけを見たとき、最後の文字が途中で切れていてもよい
        let (b, _, _) = SHIFT_JIS.encode("みかん\r\nりんご");
        assert_eq!(
            detect(&b[..b.len() - 1], false).encoding,
            TextEncoding::Legacy(SHIFT_JIS)
        );
    }

    /// 日本語でない短い文書を、Shift_JIS と間違えない。開く前に確認する。
    #[test]
    fn detect_short_others() {
        use encoding_rs::{BIG5, EUC_KR, GBK, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252};
        for (enc, s) in [
            (WINDOWS_1252, "café élève"),
            (WINDOWS_1252, "“Hello” – it’s ‘fine’…"),
            (WINDOWS_1252, "Žižek"),
            (WINDOWS_1250, "źdźbło žížala šťáva"),
            (WINDOWS_1251, "Привет, Њива"),
            (IBM866, "ОШИБКА: ВВОД"),
            (IBM866, "Привет мир"),
            (GBK, "苹果\n香蕉\n"),
            (GBK, "標題 開始 結束"),
            (BIG5, "開始 結束"),
            (EUC_KR, "사과\n바나나\n"),
        ] {
            let (b, _, lost) = enc.encode(s);
            assert!(!lost, "{s:?}");
            let d = detect(&b, true);
            assert!(!d.encoding.is_japanese_legacy(), "{s:?} {:?}", d.encoding);
            assert!(d.needs_confirm, "{s:?}");
        }
    }

    const SJIS: TextEncoding = TextEncoding::Legacy(SHIFT_JIS);
    const EUC: TextEncoding = TextEncoding::Legacy(EUC_JP);
    const WIDE: [TextEncoding; 2] = [TextEncoding::Utf16Le, TextEncoding::Utf16Be];

    fn bytes(enc: TextEncoding, s: &str) -> Vec<u8> {
        super::super::encode_all(&evo_text::Text::from_str(s), enc, false).expect("表せる")
    }

    /// 前の版で化けていた、短い日本語 (04 §4.2、v0.6.19)。
    #[test]
    fn short_japanese_in_every_encoding() {
        for s in [
            "コード,名称,数量\r\n001,ねじ,10\r\n",
            "エラー: ファイルが見つかりません\r\n",
            "ﾃﾞｰﾀの処理です\r\n",
            "第１章　総則\n第２章　雑則\n一、目的\n",
            "これは一部の文章です。\n東京都千代田区丸の内一丁目\n",
        ] {
            for enc in [SJIS, EUC, TextEncoding::Legacy(ISO_2022_JP)]
                .into_iter()
                .chain(WIDE)
            {
                if enc == TextEncoding::Legacy(ISO_2022_JP) && s.contains('ﾃ') {
                    continue;
                }
                let d = detect(&bytes(enc, s), true);
                assert_eq!(d.encoding, enc, "{s:?}");
                assert!(!d.needs_confirm && !d.binary, "{s:?} {enc:?}");
            }
        }
        assert_eq!(detect(&bytes(SJIS, "㈱山田 ①②③ Ⅳ ㎡"), true).encoding, SJIS);
        assert_eq!(detect(&bytes(EUC, "ﾃｽﾄ"), true).encoding, EUC);
    }

    /// はっきりしないときは尋ねる。日本語で読めるものを先に出し、尋ねられない場面ではそれで読む。
    #[test]
    fn ambiguous_text_lists_japanese_first() {
        for (enc, s) in [
            (EUC, "氏名"),
            (EUC, "請求書\n"),
            (EUC, "注:"),
            (SJIS, "10時"),
            (SJIS, "ﾔﾏﾀﾞ ﾀﾛｳ\r\nｽｽﾞｷ ﾊﾅｺ\r\n"),
        ] {
            let b = bytes(enc, s);
            let d = detect(&b, true);
            assert!(d.needs_confirm, "{s:?}");
            assert_eq!(d.quiet(), enc, "{s:?}");
            let list = previews(&b, true);
            assert_eq!(list[0].0, enc, "{s:?} {list:?}");
            assert_eq!(list[0].1, s.lines().next().unwrap_or_default());
            assert!(list.iter().any(|(e, _)| *e == d.encoding), "{s:?}");
        }
        // 長い行は、ASCII でない所の少し前から見せる
        let long = format!("{}10時から", "x".repeat(200));
        let (_, shown) = previews(&bytes(SJIS, &long), true).remove(0);
        assert_eq!(shown, "xxxxxx10時から");
    }

    /// 欧文の引用符やダッシュが1つだけある英語の文書を、日本語と間違えない。
    #[test]
    fn western_punctuation_is_not_japanese() {
        use encoding_rs::{EUC_KR, KOI8_R, WINDOWS_874, WINDOWS_1252};
        for (enc, s) in [
            (WINDOWS_1252, "l’Amazonie"),
            (WINDOWS_1252, "It’s the user’s file. Don’t remove it."),
            (WINDOWS_1252, "{0}–{1}"),
            (WINDOWS_1252, "h:mm–h:mm"),
            (KOI8_R, "итальянский\nисландский\n"),
            (WINDOWS_874, "เวลาออมแสงทางตะวันตก\nมานากัว\n"),
            (
                EUC_KR,
                "중국 표준시\n파마구스타\n림부 문자\n그레나다\n에티오피아 아메테 알렘\n",
            ),
        ] {
            let (b, _, lost) = enc.encode(s);
            assert!(!lost, "{s:?}");
            let d = detect(&b, true);
            assert!(d.needs_confirm, "{s:?} {:?}", d.encoding);
            assert!(!d.quiet().is_japanese_legacy(), "{s:?}");
        }
    }

    /// 一部が壊れていても、残りを正しく読む。
    #[test]
    fn damaged_text_keeps_its_encoding() {
        let s = "日本語のテキストです。一部が壊れています。\n".repeat(5);
        for enc in [TextEncoding::Utf8, SJIS, EUC] {
            let mut b = bytes(enc, &s);
            b.insert(60, 0xFF);
            let d = detect(&b, true);
            assert_eq!(d.encoding, enc);
            assert!(!d.needs_confirm, "{enc:?}");
            // 固定の長さで切られて、最後の文字が欠けたもの
            let b = bytes(enc, &s);
            let cut = &b[..b.len() - 2];
            assert_eq!(detect(cut, true).encoding, enc);
        }
        // UTF-8 のログに、Shift_JIS の行が混ざったもの
        let mut b = "UTF-8 の行です。\n".repeat(10).into_bytes();
        b.extend(bytes(SJIS, "シフトJISの行です。\n"));
        assert_eq!(detect(&b, true).encoding, TextEncoding::Utf8);
    }

    /// 日本語が先頭の 64KB より後ろにしかないファイル。
    #[test]
    fn japanese_after_a_long_ascii_head() {
        let head = "int x; /* ascii only */\n".repeat(4000);
        assert!(head.len() > DETECT_HEAD_BYTES);
        for enc in [
            TextEncoding::Utf8,
            SJIS,
            EUC,
            TextEncoding::Legacy(ISO_2022_JP),
        ] {
            let mut b = head.clone().into_bytes();
            assert!(detect(&b, false).ascii);
            b.extend(bytes(enc, "/* 日本語のコメントです */\n"));
            let d = detect(&b, true);
            assert_eq!(d.encoding, enc);
            assert!(!d.ascii);
        }
        // 先頭に1文字だけでは決まらなくても、後ろも見れば決まる
        let mut b = bytes(EUC, "# 注:\n");
        b.extend(head.as_bytes());
        b.extend(bytes(EUC, "# 日本語のコメントが続きます\n"));
        let d = detect(&b, true);
        assert_eq!((d.encoding, d.needs_confirm), (EUC, false));
    }

    #[test]
    fn declarations_decide_short_files() {
        for (enc, s) in [
            (
                EUC,
                "<?xml version=\"1.0\" encoding=\"EUC-JP\"?>\n<a>氏名</a>",
            ),
            (
                EUC,
                "<html><head><meta charset='euc-jp'><title>氏名</title>",
            ),
            (
                SJIS,
                "<META http-equiv=\"Content-Type\" content=\"text/html; charset=Shift_JIS\">10時",
            ),
            (
                EUC,
                "#!/usr/bin/perl\n# -*- coding: euc-jp-unix -*-\n# 注\n",
            ),
            (SJIS, "\" vim: set fileencoding=cp932 :\n\" 10時\n"),
            (SJIS, "@charset \"Shift_JIS\";\n/* 10時 */"),
        ] {
            let d = detect(&bytes(enc, s), true);
            assert_eq!(d.encoding, enc, "{s:?}");
            assert!(!d.needs_confirm && !d.low_confidence, "{s:?}");
        }
        // まだ ASCII だけでも、宣言に合わせる
        let d = detect(b"<meta charset=\"Shift_JIS\">", true);
        assert_eq!((d.encoding, d.ascii), (SJIS, true));
        // 宣言が中身と違えば、中身を取る
        let s = "<meta charset=\"Shift_JIS\">日本語";
        assert_eq!(detect(s.as_bytes(), true).encoding, TextEncoding::Utf8);
        let s = "<meta charset=\"iso-8859-1\">日本語のページ";
        assert_eq!(detect(&bytes(SJIS, s), true).encoding, SJIS);
        // 説明の文章の中の言葉は、宣言とみなさない
        let s = b"Use charset=Shift_JIS or encoding=euc-jp.\nabc coding: euc-jp\n";
        assert_eq!(detect(s, true).encoding, TextEncoding::Utf8);
    }

    /// 文字コードを変えた前後の内容を、それぞれの文字コードで読む。
    #[test]
    fn hints_follow_a_changed_encoding() {
        let s = "日本語のテキストです。\n変換の前と後で同じ文章です。\n";
        let all = [TextEncoding::Utf8, SJIS, EUC, WIDE[0], WIDE[1]];
        for real in all {
            for hint in all {
                assert_eq!(
                    detect_with_hint(&bytes(real, s), true, hint).0,
                    real,
                    "{real:?} を {hint:?} と思って読む"
                );
            }
        }
        // 判定では決まらない短いものは、前から知っているもので読む
        assert_eq!(detect_with_hint(&bytes(EUC, "氏名"), true, EUC).0, EUC);
        let latin = TextEncoding::Legacy(encoding_rs::WINDOWS_1252);
        assert_eq!(detect_with_hint(b"caf\xE9 l\x92ete", true, latin).0, latin);
        // ASCII だけなら、文書の文字コードのまま
        assert_eq!(detect_with_hint(b"abc\n", true, SJIS), (SJIS, false));
        assert_eq!(
            detect_with_hint(b"abc\n", true, WIDE[0]),
            (TextEncoding::Utf8, false)
        );
        let mut b = b"\xEF\xBB\xBF".to_vec();
        b.extend(s.as_bytes());
        assert_eq!(detect_with_hint(&b, true, SJIS), (TextEncoding::Utf8, true));
    }

    #[test]
    fn small_files_are_decoded() {
        for enc in [TextEncoding::Utf8, SJIS, EUC, WIDE[0]] {
            assert_eq!(
                decode_guess(&bytes(enc, "label = \"ビルドする\"\n")),
                "label = \"ビルドする\"\n"
            );
        }
        assert_eq!(decode_guess(b"\xEF\xBB\xBFabc"), "abc");
        assert_eq!(decode_guess(b""), "");
        // UTF-8 と Shift_JIS の行が混ざった出力
        let mut b = "ビルドします\n".as_bytes().to_vec();
        b.extend(bytes(SJIS, "エラー: ファイルが見つかりません\n"));
        b.extend("終わりました\n".as_bytes());
        let want = "ビルドします\nエラー: ファイルが見つかりません\n終わりました\n";
        assert_eq!(decode_guess(&b), want);
        assert_eq!(decode_lines(&b), want);
    }

    #[test]
    fn hint_positions() {
        assert_eq!(first_hint(b"abc\x1b[31mred"), None);
        assert_eq!(first_hint(b"abc\x1b$B$\"\x1b(B"), Some(3));
        assert_eq!(first_hint(b"abc\x1b$"), Some(3));
        assert_eq!(first_hint("abあ".as_bytes()), Some(2));
    }

    #[test]
    fn kanji_table_is_loaded() {
        assert_eq!(
            COMMON_KANJI
                .chars()
                .take(1026)
                .filter(|c| common().contains(*c))
                .count(),
            1026
        );
        assert!(common().contains('髙') && !common().contains('謇'));
        assert!(!common().contains('あ') && !common().contains('\u{10FFFF}'));
    }
}

//! 文字コードの判定と変換 (04 §4、ADR-0032)。evo-encoding を切り出すまでの置き場所 (02 §1.2)。
//!
//! I/O は持たない。塊ごとのバイト列を受け取って変換し、往復の確認を行う。
//! encoding_rs の符号化器は UTF-16 を出力しないので、UTF-16 の符号化はここに自前で持つ (04 §4.1)。

use encoding_rs::{
    CoderResult, EUC_JP, Encoder, EncoderResult, Encoding, IBM866, ISO_2022_JP, SHIFT_JIS, UTF_8,
    UTF_16BE, UTF_16LE,
};

/// 文字コード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextEncoding {
    /// UTF-8
    Utf8,
    /// UTF-16 (リトルエンディアン)
    Utf16Le,
    /// UTF-16 (ビッグエンディアン)
    Utf16Be,
    /// そのほか (Shift_JIS、EUC-JP、ISO-2022-JP など、encoding_rs の文字コード)
    Legacy(&'static Encoding),
}

impl TextEncoding {
    /// 表示の名前 (`UTF-8`、`Shift_JIS` など)。
    pub fn name(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "UTF-8",
            TextEncoding::Utf16Le => "UTF-16LE",
            TextEncoding::Utf16Be => "UTF-16BE",
            TextEncoding::Legacy(e) => e.name(),
        }
    }

    /// 引数での名前 (`utf-8`、`shift_jis` など)。
    pub fn label(self) -> String {
        self.name().to_ascii_lowercase()
    }

    /// encoding_rs のラベル (`shift_jis`、`euc-jp`、`utf-16le` など) から。
    pub fn from_label(label: &str) -> Option<TextEncoding> {
        let e = Encoding::for_label(label.trim().as_bytes())?;
        Some(Self::from_encoding(e))
    }

    /// encoding_rs の文字コードから。
    pub fn from_encoding(e: &'static Encoding) -> TextEncoding {
        if e == UTF_8 {
            TextEncoding::Utf8
        } else if e == UTF_16LE {
            TextEncoding::Utf16Le
        } else if e == UTF_16BE {
            TextEncoding::Utf16Be
        } else {
            TextEncoding::Legacy(e)
        }
    }

    /// 名前と BOM の指定を読む (`utf-8-bom`、`utf-16le` など)。BOM の指定がなければ `None`。
    pub fn parse_with_bom(s: &str) -> Option<(TextEncoding, Option<bool>)> {
        let lower = s.trim().to_ascii_lowercase();
        let (base, bom) = if let Some(b) = lower.strip_suffix("-bom") {
            (b, Some(true))
        } else if let Some(b) = lower.strip_suffix(" (bom)") {
            (b, Some(true))
        } else {
            (lower.as_str(), None)
        };
        let enc = Self::from_label(base)?;
        if bom == Some(true) && !enc.supports_bom() {
            return None;
        }
        Some((enc, bom))
    }

    /// BOM を付けられるか (UTF-8 と UTF-16)。
    pub fn supports_bom(self) -> bool {
        matches!(
            self,
            TextEncoding::Utf8 | TextEncoding::Utf16Le | TextEncoding::Utf16Be
        )
    }

    /// BOM のバイト列。
    pub fn bom_bytes(self) -> &'static [u8] {
        match self {
            TextEncoding::Utf8 => b"\xEF\xBB\xBF",
            TextEncoding::Utf16Le => b"\xFF\xFE",
            TextEncoding::Utf16Be => b"\xFE\xFF",
            TextEncoding::Legacy(_) => b"",
        }
    }

    /// 日本語の文字コード (Shift_JIS、EUC-JP、ISO-2022-JP) か。
    pub fn is_japanese_legacy(self) -> bool {
        matches!(self, TextEncoding::Legacy(e) if e == SHIFT_JIS || e == EUC_JP || e == ISO_2022_JP)
    }

    fn encoding_rs(self) -> &'static Encoding {
        match self {
            TextEncoding::Utf8 => UTF_8,
            TextEncoding::Utf16Le => UTF_16LE,
            TextEncoding::Utf16Be => UTF_16BE,
            TextEncoding::Legacy(e) => e,
        }
    }
}

/// 入力欄の候補に出す文字コードの名前 (BOM の有無を含む)。
pub const ENCODING_CANDIDATES: &[&str] = &[
    "utf-8",
    "utf-8-bom",
    "shift_jis",
    "euc-jp",
    "iso-2022-jp",
    "utf-16le-bom",
    "utf-16be-bom",
    "utf-16le",
    "utf-16be",
    "windows-1252",
    "gbk",
    "big5",
    "euc-kr",
];

/// 判定に使う先頭のバイト数 (04 §4.2)。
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
}

/// UTF-16 の推定の境目 (案。M1 で見直す)。
const UTF16_NUL_HIGH: f64 = 0.20;
const UTF16_NUL_LOW: f64 = 0.01;
/// テキストでないと判断する NUL の割合 (案。M1 で見直す)。
const BINARY_NUL_RATIO: f64 = 0.01;
/// chardetng の判定の確信が低いとみなす、非 ASCII のバイトの数 (案。M1 で見直す)。
const LOW_CONFIDENCE_NON_ASCII: usize = 32;

/// 先頭のバイト列から文字コードを判定する (04 §4.2、§4.3)。`whole` はファイル全体か。
pub fn detect(head: &[u8], whole: bool) -> Detection {
    let det = |encoding, bom, low, confirm, binary| Detection {
        encoding,
        bom,
        low_confidence: low,
        needs_confirm: confirm,
        binary,
    };
    // 段 1: BOM
    if head.starts_with(b"\xEF\xBB\xBF") {
        return det(TextEncoding::Utf8, true, false, false, false);
    }
    if head.starts_with(b"\xFF\xFE") {
        return det(TextEncoding::Utf16Le, true, false, false, false);
    }
    if head.starts_with(b"\xFE\xFF") {
        return det(TextEncoding::Utf16Be, true, false, false, false);
    }
    if head.is_empty() {
        return det(TextEncoding::Utf8, false, false, false, false);
    }
    // 段 2: BOM のない UTF-16 (NUL の並び方)
    let pairs = head.len() / 2;
    if pairs > 0 {
        let even = head
            .iter()
            .step_by(2)
            .take(pairs)
            .filter(|&&b| b == 0)
            .count() as f64;
        let odd = head
            .iter()
            .skip(1)
            .step_by(2)
            .take(pairs)
            .filter(|&&b| b == 0)
            .count() as f64;
        let n = pairs as f64;
        if odd >= UTF16_NUL_HIGH * n && even < UTF16_NUL_LOW * n {
            return det(TextEncoding::Utf16Le, false, true, false, false);
        }
        if even >= UTF16_NUL_HIGH * n && odd < UTF16_NUL_LOW * n {
            return det(TextEncoding::Utf16Be, false, true, false, false);
        }
    }
    // テキストでない判断 (04 §4.3)
    let nul = head.iter().filter(|&&b| b == 0).count() as f64;
    if nul >= BINARY_NUL_RATIO * head.len() as f64 {
        return det(TextEncoding::Utf8, false, false, false, true);
    }
    // 段 3: UTF-8 として正しいか (先頭の最後で切れた文字は不正とみなさない)
    let valid_utf8 = match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(e) => !whole && e.error_len().is_none() && e.valid_up_to() + 4 > head.len(),
    };
    if valid_utf8 {
        let ascii = head.iter().all(|b| b.is_ascii());
        if ascii && has_iso2022jp_escape(head) {
            return det(
                TextEncoding::Legacy(ISO_2022_JP),
                false,
                false,
                false,
                false,
            );
        }
        return det(TextEncoding::Utf8, false, false, false, false);
    }
    // 段 4: chardetng
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    detector.feed(head, whole);
    let guess = detector.guess(None, chardetng::Utf8Detection::Deny);
    let mut enc = TextEncoding::from_encoding(guess);
    if !enc.is_japanese_legacy() && looks_like_shift_jis(head, whole, guess == IBM866) {
        enc = TextEncoding::Legacy(SHIFT_JIS);
    }
    if enc.is_japanese_legacy() {
        let non_ascii = head.iter().filter(|b| !b.is_ascii()).count();
        det(
            enc,
            false,
            non_ascii < LOW_CONFIDENCE_NON_ASCII,
            false,
            false,
        )
    } else {
        det(enc, false, true, true, false)
    }
}

/// chardetng が日本語以外を返したバイト列が、短い Shift_JIS に見えるか (04 §4.2。v0.6.16)。
///
/// 「りんご」のような短い日本語は、欧文の文字コードと見分けられないことが多い。全体が Shift_JIS
/// として正しく、欧文ではまず並ばない形 (かなや、よく使う漢字の並び) が半分以上を占めるとき
/// だけ、Shift_JIS とみなす。`dos_cyrillic` は、この範囲を大文字に使う IBM866 と
/// 推定されたか。このときは、かなが並ぶときだけにする。
fn looks_like_shift_jis(head: &[u8], whole: bool, dos_cyrillic: bool) -> bool {
    // ほかの文字コードなら、たいてい先頭の方で不正な並びに当たる
    let mut decoder = SHIFT_JIS.new_decoder_without_bom_handling();
    let Some(cap) = decoder.max_utf8_buffer_length(head.len()) else {
        return false;
    };
    let mut text = String::with_capacity(cap);
    let (_, _, replaced) = decoder.decode_to_string(head, &mut text, whole);
    if replaced {
        return false;
    }
    let (mut all, mut wide, mut kana, mut hiragana) = (0usize, 0usize, 0usize, 0usize);
    // 全角の文字が2つ以上続き、その中に2バイト目が ASCII でないものがあるか
    // (「Žižek」のように、欧文の記号つきの文字と英字が交互に並ぶものを除く)
    let (mut run, mut run_high, mut has_run) = (0usize, false, false);
    let mut i = 0;
    while let Some(&b) = head.get(i) {
        match b {
            0x00..=0x7F => {
                run = 0;
                i += 1;
                continue;
            }
            // 半角カナ (欧文の文字コードの、普通の文字と重なる)
            0xA1..=0xDF => {
                run = 0;
                i += 1;
            }
            // 記号、かな、JIS 第1水準の漢字。0x99 からの第2水準は、š や ž と重なり、
            // 日本語でもまれなので数えない
            0x81..=0x98 => {
                wide += 1;
                if run == 0 {
                    run_high = false;
                }
                run += 1;
                run_high |= head.get(i + 1).is_some_and(|t| !t.is_ascii());
                has_run |= run >= 2 && run_high;
                match (b, head.get(i + 1)) {
                    (0x82, Some(0x9F..=0xF1)) => {
                        kana += 1;
                        hiragana += 1;
                    }
                    (0x83, Some(0x40..=0x96)) | (0x81, Some(0x5B)) => kana += 1,
                    _ => {}
                }
                i += 2;
            }
            _ => {
                run = 0;
                i += 2;
            }
        }
        all += 1;
    }
    if dos_cyrillic {
        return kana >= 2 && kana * 2 >= all && wide == all;
    }
    let by_kana = (hiragana >= 1 || kana >= 2) && kana * 2 >= all;
    by_kana || (has_run && wide * 2 >= all)
}

fn has_iso2022jp_escape(b: &[u8]) -> bool {
    const SEQS: [&[u8]; 4] = [b"\x1b$B", b"\x1b$@", b"\x1b(J", b"\x1b(I"];
    b.windows(3).any(|w| SEQS.contains(&w)) || b.windows(4).any(|w| w == b"\x1b$(D")
}

/// 塊ごとに変換し、往復を確かめる (ADR-0032)。
pub struct StreamDecoder {
    decoder: encoding_rs::Decoder,
    checker: RoundTrip,
    /// これまでに出力した本文のバイト数
    out_len: usize,
    /// 往復が一致しなかった最初の本文の位置
    first_error: Option<usize>,
}

impl std::fmt::Debug for StreamDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamDecoder")
            .field("out_len", &self.out_len)
            .field("first_error", &self.first_error)
            .finish()
    }
}

impl StreamDecoder {
    /// 作る。BOM のバイト列は呼ぶ側で取り除いてから渡す。
    pub fn new(enc: TextEncoding) -> Self {
        Self {
            decoder: enc.encoding_rs().new_decoder_without_bom_handling(),
            checker: RoundTrip::new(enc),
            out_len: 0,
            first_error: None,
        }
    }

    /// 塊を変換して `out` に足す。`last` は最後の塊か。
    pub fn feed(&mut self, bytes: &[u8], last: bool, out: &mut String) {
        let start = out.len();
        let mut src = bytes;
        loop {
            let need = self
                .decoder
                .max_utf8_buffer_length(src.len())
                .unwrap_or(src.len() * 3 + 16);
            out.reserve(need);
            let (result, read, _replaced) = self.decoder.decode_to_string(src, out, last);
            src = &src[read..];
            if result == CoderResult::InputEmpty {
                break;
            }
        }
        let produced = &out[start..];
        if !self.checker.check(bytes, produced, last) && self.first_error.is_none() {
            // 置き換え文字があればその位置、なければ塊の始まり
            let rel = produced.find('\u{FFFD}').unwrap_or(0);
            self.first_error = Some(self.out_len + rel);
        }
        self.out_len += produced.len();
    }

    /// 往復が一致しなかった最初の本文の位置。
    pub fn first_error(&self) -> Option<usize> {
        self.first_error
    }
}

/// 往復の確認。変換した文字列を元の文字コードに戻し、元のバイト列と比べる。
/// 変換器が持ち越したバイトのぶんだけずれるので、元のバイト列の未照合の分を持つ。
struct RoundTrip {
    encoder: StreamEncoder,
    pending_src: Vec<u8>,
    failed: bool,
}

impl RoundTrip {
    fn new(enc: TextEncoding) -> Self {
        Self {
            encoder: StreamEncoder::new(enc),
            pending_src: Vec::new(),
            failed: false,
        }
    }

    /// 一致していれば true。
    fn check(&mut self, src: &[u8], produced: &str, last: bool) -> bool {
        if self.failed {
            return true; // 最初の不一致だけを知らせる
        }
        self.pending_src.extend_from_slice(src);
        let mut encoded = Vec::with_capacity(produced.len() + 8);
        if self.encoder.encode(produced, last, &mut encoded).is_err() {
            self.failed = true;
            return false;
        }
        if encoded.len() > self.pending_src.len()
            || self.pending_src[..encoded.len()] != encoded[..]
        {
            self.failed = true;
            return false;
        }
        self.pending_src.drain(..encoded.len());
        if last && !self.pending_src.is_empty() {
            self.failed = true;
            return false;
        }
        true
    }
}

/// 本文を文字コードに直す (保存と往復の確認)。
pub struct StreamEncoder {
    kind: EncoderKind,
}

enum EncoderKind {
    Utf8,
    Utf16 { big_endian: bool },
    Legacy(Encoder),
}

impl std::fmt::Debug for StreamEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StreamEncoder")
    }
}

impl StreamEncoder {
    /// 作る (BOM は出さない。呼ぶ側で先に書く)。
    pub fn new(enc: TextEncoding) -> Self {
        let kind = match enc {
            TextEncoding::Utf8 => EncoderKind::Utf8,
            TextEncoding::Utf16Le => EncoderKind::Utf16 { big_endian: false },
            TextEncoding::Utf16Be => EncoderKind::Utf16 { big_endian: true },
            TextEncoding::Legacy(e) => EncoderKind::Legacy(e.new_encoder()),
        };
        Self { kind }
    }

    /// 文字列を符号化して `out` に足す。表せない文字があれば、その文字の `s` の中のバイト位置を返す。
    pub fn encode(&mut self, s: &str, last: bool, out: &mut Vec<u8>) -> Result<(), usize> {
        match &mut self.kind {
            EncoderKind::Utf8 => {
                out.extend_from_slice(s.as_bytes());
                Ok(())
            }
            EncoderKind::Utf16 { big_endian } => {
                out.reserve(s.len() * 2);
                for unit in s.encode_utf16() {
                    let b = if *big_endian {
                        unit.to_be_bytes()
                    } else {
                        unit.to_le_bytes()
                    };
                    out.extend_from_slice(&b);
                }
                Ok(())
            }
            EncoderKind::Legacy(encoder) => {
                let mut src = s;
                let mut consumed = 0;
                loop {
                    let need = encoder
                        .max_buffer_length_from_utf8_without_replacement(src.len())
                        .unwrap_or(src.len() * 4 + 16);
                    out.reserve(need);
                    let (result, read) =
                        encoder.encode_from_utf8_to_vec_without_replacement(src, out, last);
                    consumed += read;
                    src = &src[read..];
                    match result {
                        EncoderResult::InputEmpty => return Ok(()),
                        EncoderResult::OutputFull => {}
                        EncoderResult::Unmappable(c) => return Err(consumed - c.len_utf8()),
                    }
                }
            }
        }
    }
}

/// 本文をファイルのバイト列にして、`chunk` バイトほどごとに `sink` へ渡す (04 §10.6.1)。
///
/// 本文をバイト列にするときは、保存、Git、一時ファイルのどれでも、ここを使う。`bom` は、
/// BOM のある文字コードのときだけ効く。内側の `Err` は、表せない文字の本文のバイト位置。
pub fn encode_text<E>(
    text: &evo_text::Text,
    enc: TextEncoding,
    bom: bool,
    chunk: usize,
    mut sink: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<Result<(), usize>, E> {
    let mut encoder = StreamEncoder::new(enc);
    let mut out: Vec<u8> = Vec::with_capacity(chunk.min(text.len_bytes()) + 4096);
    if bom && enc.supports_bom() {
        out.extend_from_slice(enc.bom_bytes());
    }
    let mut offset = 0usize;
    for part in text.chunks(0..text.len_bytes()) {
        if let Err(at) = encoder.encode(part, false, &mut out) {
            return Ok(Err(offset + at));
        }
        offset += part.len();
        if out.len() >= chunk {
            sink(&out)?;
            out.clear();
        }
    }
    if let Err(at) = encoder.encode("", true, &mut out) {
        return Ok(Err(offset + at));
    }
    if !out.is_empty() {
        sink(&out)?;
    }
    Ok(Ok(()))
}

/// 本文の全体をファイルのバイト列にする。表せない文字があれば、本文のバイト位置を返す。
pub fn encode_all(text: &evo_text::Text, enc: TextEncoding, bom: bool) -> Result<Vec<u8>, usize> {
    let mut all = Vec::with_capacity(text.len_bytes() + 4);
    let r = encode_text(text, enc, bom, 64 * 1024, |b| {
        all.extend_from_slice(b);
        Ok::<(), std::convert::Infallible>(())
    });
    match r {
        Ok(r) => r.map(|()| all),
        Err(e) => match e {},
    }
}

/// 文字列が文字コードで表せるかを確かめ、表せない最初の文字の位置を返す。
pub fn find_unencodable(enc: TextEncoding, s: &str) -> Option<usize> {
    let mut e = StreamEncoder::new(enc);
    let mut sink = Vec::new();
    e.encode(s, true, &mut sink).err()
}

/// 改行の見立て (`tree.info`。v0.6.5): `CRLF`、`LF`、`CR`、混ざっていれば `+` でつなぐ。
/// 改行がなければ空。
pub fn newline_kind(s: &str) -> String {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => {
                crlf += 1;
                i += 1;
            }
            b'\r' => cr += 1,
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    let mut out: Vec<&str> = Vec::new();
    if crlf > 0 {
        out.push("CRLF");
    }
    if lf > 0 {
        out.push("LF");
    }
    if cr > 0 {
        out.push("CR");
    }
    out.join("+")
}

/// 試験と小さな文字列のための、一度にまとめた変換。
pub fn decode_all(enc: TextEncoding, bytes: &[u8]) -> (String, Option<usize>) {
    let mut d = StreamDecoder::new(enc);
    let mut out = String::new();
    d.feed(bytes, true, &mut out);
    (out, d.first_error())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newline_kinds() {
        assert_eq!(newline_kind("a\r\nb\r\n"), "CRLF");
        assert_eq!(newline_kind("a\nb"), "LF");
        assert_eq!(newline_kind("a\r\nb\n"), "CRLF+LF");
        assert_eq!(newline_kind("ab"), "");
    }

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

    #[test]
    fn roundtrip_ok_and_ng() {
        let (s, err) = decode_all(TextEncoding::Utf8, "abc日本".as_bytes());
        assert_eq!(s, "abc日本");
        assert_eq!(err, None);
        let (_, err) = decode_all(TextEncoding::Utf8, b"ab\xFFcd");
        assert_eq!(err, Some(2));
        let (sjis, _, _) = SHIFT_JIS.encode("表示");
        let (s, err) = decode_all(TextEncoding::Legacy(SHIFT_JIS), &sjis);
        assert_eq!(s, "表示");
        assert_eq!(err, None);
    }

    #[test]
    fn chunked_equals_whole() {
        let text = "日本語\r\nテキスト😀\n";
        for enc in [
            TextEncoding::Utf8,
            TextEncoding::Utf16Le,
            TextEncoding::Utf16Be,
            TextEncoding::Legacy(EUC_JP),
            TextEncoding::Legacy(ISO_2022_JP),
        ] {
            let mut bytes = Vec::new();
            let mut e = StreamEncoder::new(enc);
            let src = if enc == TextEncoding::Legacy(EUC_JP)
                || enc == TextEncoding::Legacy(ISO_2022_JP)
            {
                "日本語\r\nテキスト\n"
            } else {
                text
            };
            e.encode(src, true, &mut bytes).unwrap();
            for size in 1..6 {
                let mut d = StreamDecoder::new(enc);
                let mut out = String::new();
                let chunks: Vec<&[u8]> = bytes.chunks(size).collect();
                for (i, c) in chunks.iter().enumerate() {
                    d.feed(c, i + 1 == chunks.len(), &mut out);
                }
                assert_eq!(out, src, "{enc:?} {size}");
                assert_eq!(d.first_error(), None, "{enc:?} {size}");
            }
        }
    }

    #[test]
    fn unencodable() {
        assert_eq!(
            find_unencodable(TextEncoding::Legacy(SHIFT_JIS), "ab😀c"),
            Some(2)
        );
        assert_eq!(find_unencodable(TextEncoding::Utf8, "ab😀c"), None);
    }

    #[test]
    fn labels() {
        assert_eq!(
            TextEncoding::parse_with_bom("utf-8-bom"),
            Some((TextEncoding::Utf8, Some(true)))
        );
        assert_eq!(
            TextEncoding::parse_with_bom("Shift_JIS"),
            Some((TextEncoding::Legacy(SHIFT_JIS), None))
        );
        assert_eq!(TextEncoding::parse_with_bom("shift_jis-bom"), None);
        assert_eq!(TextEncoding::from_label("nope"), None);
    }
}

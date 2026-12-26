//! 文字コードの判定と変換 (04 §4、ADR-0032)。evo-encoding を切り出すまでの置き場所 (02 §1.2)。
//!
//! I/O は持たない。塊ごとのバイト列を受け取って変換し、往復の確認を行う。
//! encoding_rs の符号化器は UTF-16 を出力しないので、UTF-16 の符号化はここに自前で持つ (04 §4.1)。

use encoding_rs::{
    CoderResult, EUC_JP, Encoder, EncoderResult, Encoding, ISO_2022_JP, SHIFT_JIS, UTF_8, UTF_16BE,
    UTF_16LE,
};

mod detect;
mod extra;

pub use detect::{
    DETECT_HEAD_BYTES, Detection, decode_guess, decode_lines, detect, detect_with_hint, first_hint,
    previews,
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

    /// encoding_rs のラベル (`shift_jis`、`euc-jp`、`utf-16le` など) から。日本でよく使う別名
    /// (`cp932`、`eucjp-win` など) も受ける。
    pub fn from_label(label: &str) -> Option<TextEncoding> {
        let label = label.trim();
        let e = Encoding::for_label(label.as_bytes()).or_else(|| extra::alias(label))?;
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

    /// ASCII だけを変換してきた後で、文字コードを決め直す (04 §4.2)。
    pub fn switch(&mut self, enc: TextEncoding) {
        self.decoder = enc.encoding_rs().new_decoder_without_bom_handling();
        self.checker = RoundTrip::new(enc);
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
                        EncoderResult::Unmappable(c) => {
                            match extra::encode(encoder.encoding(), c) {
                                Some(b) => out.extend_from_slice(b.as_ref()),
                                None => return Err(consumed - c.len_utf8()),
                            }
                        }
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

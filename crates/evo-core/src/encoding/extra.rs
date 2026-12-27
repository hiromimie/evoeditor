//! encoding_rs の表にない別名と、読めるが書けない文字の符号化 (04 §4.1、ADR-0099)。

use std::collections::HashMap;
use std::sync::OnceLock;

use encoding_rs::{EUC_JP, Encoding, ISO_2022_JP, SHIFT_JIS};

/// 日本でよく使う、WHATWG のラベルにない別名。
pub(super) fn alias(label: &str) -> Option<&'static Encoding> {
    let l = label.to_ascii_lowercase().replace('_', "-");
    Some(match l.as_str() {
        "cp932" | "ms932" | "cp943" | "cp943c" | "ibm-943" | "sjis-win" | "sjis-ms"
        | "shiftjis" | "s-jis" | "x-ms-cp932" => SHIFT_JIS,
        "eucjp" | "euc-jp" | "eucjp-win" | "eucjp-ms" | "euc-jp-ms" | "eucjp-open" | "cp51932"
        | "ujis" | "cp20932" => EUC_JP,
        "jis" | "iso2022jp" | "iso-2022-jp-1" | "iso-2022-jp-ms" | "cp50220" | "cp50221"
        | "cp50222" | "junet" => ISO_2022_JP,
        _ => return None,
    })
}

/// 1文字のバイト列。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Bytes {
    buf: [u8; 3],
    len: usize,
}

impl Bytes {
    /// 3バイトまでのバイト列。
    pub(super) fn new(bytes: &[u8]) -> Self {
        let mut buf = [0; 3];
        buf[..bytes.len()].copy_from_slice(bytes);
        Self {
            buf,
            len: bytes.len(),
        }
    }
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

/// encoding_rs は読めるが書かない文字を、元のバイト列に直す。
///
/// - Shift_JIS の外字 (利用者定義文字。0xF040〜0xF9FC と U+E000〜U+E757)
/// - EUC-JP の補助漢字 (JIS X 0212。0x8F で始まる3バイト)
pub(super) fn encode(enc: &'static Encoding, c: char) -> Option<Bytes> {
    if enc == SHIFT_JIS {
        let i = u32::from(c).checked_sub(0xE000).filter(|i| *i < 188 * 10)?;
        let (row, cell) = (i / 188, i % 188);
        let trail = cell + if cell < 0x3F { 0x40 } else { 0x41 };
        return Some(Bytes::new(&[0xF0 + row as u8, trail as u8]));
    }
    if enc == EUC_JP {
        return jis0212().get(&c).map(|b| Bytes::new(&[0x8F, b[0], b[1]]));
    }
    None
}

/// 補助漢字の逆引きの表。最初に要ったときに、読む側の表から作る。
fn jis0212() -> &'static HashMap<char, [u8; 2]> {
    static MAP: OnceLock<HashMap<char, [u8; 2]>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = HashMap::with_capacity(6067);
        for a in 0xA1..=0xFEu8 {
            for b in 0xA1..=0xFEu8 {
                let bytes = [0x8F, a, b];
                let (s, bad) = EUC_JP.decode_without_bom_handling(&bytes);
                let mut it = s.chars();
                if let (false, Some(c), None) = (bad, it.next(), it.next()) {
                    map.entry(c).or_insert([a, b]);
                }
            }
        }
        map
    })
}

#[cfg(test)]
mod tests {
    use super::super::{TextEncoding, decode_full, encode_all, find_unencodable};
    use super::*;

    fn roundtrip(enc: &'static Encoding, bytes: &[u8]) -> Option<String> {
        let d = decode_full(TextEncoding::from_encoding(enc), bytes);
        if d.error.is_some() || d.text.contains('\u{FFFD}') {
            return None;
        }
        let back = encode_all(&evo_text::Text::from_str(&d.text), d.encoding, false);
        assert_eq!(back.expect("表せる"), bytes);
        Some(d.text)
    }

    /// 外字のある Shift_JIS を、読み取り専用にせずに開ける。
    #[test]
    fn user_defined_characters_roundtrip() {
        let mut n = 0;
        for a in 0xF0..=0xF9u8 {
            for b in (0x40..=0xFCu8).filter(|b| *b != 0x7F) {
                assert!(
                    roundtrip(SHIFT_JIS, &[b'a', a, b, b'z']).is_some(),
                    "{a:X}{b:X}"
                );
                n += 1;
            }
        }
        assert_eq!(n, 1880);
        let sjis = TextEncoding::Legacy(SHIFT_JIS);
        assert_eq!(find_unencodable(sjis, "\u{E757}"), None);
        assert_eq!(find_unencodable(sjis, "a\u{E758}"), Some(1));
    }

    /// 補助漢字のある EUC-JP も同じ。
    #[test]
    fn supplementary_kanji_roundtrip() {
        let mut n = 0;
        for a in 0xA1..=0xFEu8 {
            for b in 0xA1..=0xFEu8 {
                n += usize::from(roundtrip(EUC_JP, &[0x8F, a, b, b'\n']).is_some());
            }
        }
        assert!(n > 5700, "{n}");
        assert_eq!(
            find_unencodable(TextEncoding::Legacy(EUC_JP), "a😀"),
            Some(1)
        );
    }

    #[test]
    fn japanese_aliases() {
        for (name, enc) in [
            ("cp932", SHIFT_JIS),
            ("CP932", SHIFT_JIS),
            ("SJIS-win", SHIFT_JIS),
            ("eucJP-win", EUC_JP),
            ("euc_jp", EUC_JP),
            ("cp50221", ISO_2022_JP),
            ("JIS", ISO_2022_JP),
        ] {
            assert_eq!(
                TextEncoding::from_label(name),
                Some(TextEncoding::Legacy(enc)),
                "{name}"
            );
        }
        assert_eq!(TextEncoding::from_label("cp9999"), None);
    }
}

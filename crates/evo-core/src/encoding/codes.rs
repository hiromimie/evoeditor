//! 同じ文字に番号が2つ以上ある文字の、ファイルで使われていた番号 (04 §4.1、ADR-0103)。
//!
//! Shift_JIS と EUC-JP には、NEC 選定 IBM 拡張文字のように、同じ文字に番号が2つ以上あるものが
//! ある。符号化器はそのうちの1つだけを書くので、ほかの番号で書いてあったファイルは元に戻らない。
//! 文字ごとに、そのファイルで使われていた番号を覚えて、保存のときに同じ番号で書く。

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use encoding_rs::{EUC_JP, EncoderResult, Encoding, SHIFT_JIS};
use evo_text::Text;

use super::extra::{self, Bytes};

/// [`Set`] の語の数 (64 × 16 = 1024 個まで)。
const WORDS: usize = 16;

/// 既定でない番号の集まり (`Doubles::others` の番号を1ビットずつ)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Set([u64; WORDS]);

impl Set {
    fn contains(&self, i: usize) -> bool {
        self.0[i / 64] & (1 << (i % 64)) != 0
    }

    fn insert(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }

    fn remove(&mut self, i: usize) {
        self.0[i / 64] &= !(1 << (i % 64));
    }
}

/// ファイルで使われていた、既定でない番号の集まり。空なら、どの文字も既定の番号で書く。
///
/// 文字コードはどこへも写して渡すので、中身は1か所に置いて指す。同じ集まりは1つにまとめる。
/// 消さないが、1つは 128 バイトで、開いたファイルの番号の選び方の種類の分しか増えない。
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Codes(Option<&'static Set>);

impl std::fmt::Debug for Codes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n: u32 = self.set().0.iter().map(|w| w.count_ones()).sum();
        write!(f, "Codes({n})")
    }
}

impl Codes {
    fn new(set: Set) -> Self {
        static KNOWN: Mutex<Option<HashSet<&'static Set>>> = Mutex::new(None);
        if set == Set::default() {
            return Self(None);
        }
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let known = known.get_or_insert_default();
        if let Some(s) = known.get(&set) {
            return Self(Some(s));
        }
        let s: &'static Set = Box::leak(Box::new(set));
        known.insert(s);
        Self(Some(s))
    }

    /// 空か。
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    fn set(&self) -> Set {
        self.0.copied().unwrap_or_default()
    }

    fn contains(&self, i: usize) -> bool {
        self.0.is_some_and(|s| s.contains(i))
    }
}

/// 番号が2つ以上ある文字の表。
pub(super) struct Doubles {
    /// 表にある文字か (U+0000〜U+FFFF。どれもこの中にある)
    bits: Box<[u64; 1024]>,
    /// 文字ごとの、既定の番号と、ほかの番号の `others` の中の範囲
    chars: HashMap<char, (Bytes, std::ops::Range<usize>)>,
    /// 既定でない番号 (文字コードの表の順)
    others: Vec<(char, Bytes)>,
}

impl Doubles {
    /// 文字コードの表。番号が2つある文字を扱わない文字コードでは `None`。
    pub(super) fn of(enc: &'static Encoding) -> Option<&'static Self> {
        static SJIS: OnceLock<Doubles> = OnceLock::new();
        static EUC: OnceLock<Doubles> = OnceLock::new();
        if enc == SHIFT_JIS {
            Some(SJIS.get_or_init(|| Self::build(enc)))
        } else if enc == EUC_JP {
            Some(EUC.get_or_init(|| Self::build(enc)))
        } else {
            None
        }
    }

    /// 読む側の表をすべてなぞって、書く側の番号と違うものを集める。
    fn build(enc: &'static Encoding) -> Self {
        let mut found: Vec<(char, Bytes)> = Vec::new();
        let mut defaults: HashMap<char, Bytes> = HashMap::new();
        for bytes in all_codes(enc) {
            let (s, bad) = enc.decode_without_bom_handling(bytes.as_ref());
            let mut it = s.chars();
            let (false, Some(c), None) = (bad, it.next(), it.next()) else {
                continue;
            };
            match default_code(enc, c) {
                Some(d) if d != bytes => {
                    defaults.insert(c, d);
                    found.push((c, bytes));
                }
                _ => {}
            }
        }
        // 同じ文字のものを続けて並べる
        found.sort_by_key(|(c, b)| (*c, *b));
        debug_assert!(found.len() <= WORDS * 64);
        let mut bits = Box::new([0u64; 1024]);
        let mut chars: HashMap<char, (Bytes, std::ops::Range<usize>)> = HashMap::new();
        for (i, (c, _)) in found.iter().enumerate() {
            let u = *c as usize;
            debug_assert!(u < 1 << 16);
            bits[u / 64] |= 1 << (u % 64);
            chars.entry(*c).or_insert((defaults[c], i..i)).1.end = i + 1;
        }
        Self {
            bits,
            chars,
            others: found,
        }
    }

    /// 番号が2つ以上ある文字か。
    pub(super) fn has(&self, c: char) -> bool {
        let u = c as usize;
        (0x80..1 << 16).contains(&u) && self.bits[u / 64] & (1 << (u % 64)) != 0
    }

    /// `codes` に従って、この文字を書く番号。表にない文字は `None`。
    pub(super) fn code(&self, codes: &Codes, c: char) -> Option<Bytes> {
        let (default, others) = self.chars.get(&c)?;
        let other = others.clone().find(|i| codes.contains(*i));
        Some(other.map_or(*default, |i| self.others[i].1))
    }

    /// バイト列の頭にある、この文字の番号。既定なら内側が `None`、ほかの番号ならその場所。
    pub(super) fn read(&self, c: char, bytes: &[u8]) -> Option<(usize, Option<usize>)> {
        let (default, others) = self.chars.get(&c)?;
        if bytes.starts_with(default.as_ref()) {
            return Some((default.as_ref().len(), None));
        }
        others.clone().find_map(|i| {
            let b = self.others[i].1;
            bytes
                .starts_with(b.as_ref())
                .then(|| (b.as_ref().len(), Some(i)))
        })
    }
}

/// 2バイト以上の番号のすべて。
fn all_codes(enc: &'static Encoding) -> Vec<Bytes> {
    let mut out = Vec::new();
    if enc == SHIFT_JIS {
        for a in (0x81..=0x9F).chain(0xE0..=0xFCu8) {
            for b in (0x40..=0x7E).chain(0x80..=0xFCu8) {
                out.push(Bytes::new(&[a, b]));
            }
        }
    } else {
        for a in 0xA1..=0xFEu8 {
            for b in 0xA1..=0xFEu8 {
                out.push(Bytes::new(&[a, b]));
                out.push(Bytes::new(&[0x8F, a, b]));
            }
        }
    }
    out
}

/// 符号化器が書く番号。
fn default_code(enc: &'static Encoding, c: char) -> Option<Bytes> {
    let mut e = enc.new_encoder();
    let mut buf = [0u8; 8];
    let mut utf8 = [0u8; 4];
    let s = c.encode_utf8(&mut utf8);
    match e.encode_from_utf8_without_replacement(s, &mut buf, true) {
        (EncoderResult::InputEmpty, _, n) => Some(Bytes::new(&buf[..n])),
        (EncoderResult::Unmappable(_), ..) => extra::encode(enc, c),
        _ => None,
    }
}

/// スワップに書く形 (`9ad9=eee0` を `,` でつなぐ)。番号の並びが変わっても読めるように、
/// 文字と番号で書く。
pub(super) fn to_text(enc: &'static Encoding, codes: &Codes) -> String {
    let Some(d) = Doubles::of(enc).filter(|_| !codes.is_empty()) else {
        return String::new();
    };
    let mut out = String::new();
    for (_, (c, b)) in d
        .others
        .iter()
        .enumerate()
        .filter(|(i, _)| codes.contains(*i))
    {
        if !out.is_empty() {
            out.push(',');
        }
        out.push_str(&format!("{:x}=", u32::from(*c)));
        for x in b.as_ref() {
            out.push_str(&format!("{x:02x}"));
        }
    }
    out
}

/// [`to_text`] で書いたものを読む。知らないものは飛ばす。
pub(super) fn from_text(enc: &'static Encoding, s: &str) -> Codes {
    let mut codes = Set::default();
    let Some(d) = Doubles::of(enc).filter(|_| !s.is_empty()) else {
        return Codes::default();
    };
    for part in s.split(',') {
        let Some((c, b)) = part.split_once('=') else {
            continue;
        };
        let c = u32::from_str_radix(c, 16).ok().and_then(char::from_u32);
        let b: Option<Vec<u8>> = (0..b.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(b.get(i..i + 2)?, 16).ok())
            .collect();
        if let (Some(c), Some(b)) = (c, b)
            && let Some((n, Some(i))) = d.read(c, &b)
            && n == b.len()
        {
            codes.insert(i);
        }
    }
    Codes::new(codes)
}

/// `own` に、`text` に出てこない文字の `more` の番号を足す。
pub(super) fn filled(enc: &'static Encoding, own: Codes, more: Codes, text: &Text) -> Codes {
    let Some(d) = Doubles::of(enc) else {
        return own;
    };
    let used: HashSet<char> = text
        .chunks(0..text.len_bytes())
        .flat_map(str::chars)
        .filter(|c| d.has(*c))
        .collect();
    let mut codes = own.set();
    for (i, (c, _)) in d.others.iter().enumerate() {
        if more.contains(i) && !used.contains(c) {
            // 前の選び方が残っていれば、置き換える
            for j in d.chars[c].1.clone() {
                codes.remove(j);
            }
            codes.insert(i);
        }
    }
    Codes::new(codes)
}

/// 読みながら決める番号。
#[derive(Default)]
pub(super) struct Seen {
    codes: Set,
    /// 最初に出てきたときの番号 (`None` は既定)
    first: HashMap<char, Option<usize>>,
}

impl Seen {
    /// 番号の決まった集まり。
    pub(super) fn codes(&self) -> Codes {
        Codes::new(self.codes)
    }

    /// 文字の番号を見た。前と同じ (か初めて) なら真。違えば、最初の番号のままにする。
    pub(super) fn note(&mut self, c: char, code: Option<usize>) -> bool {
        match self.first.entry(c) {
            std::collections::hash_map::Entry::Occupied(e) => *e.get() == code,
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(code);
                if let Some(i) = code {
                    self.codes.insert(i);
                }
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{TextEncoding, decode_all, decode_full, encode_all};
    use super::*;

    const SJIS: TextEncoding = TextEncoding::Legacy(SHIFT_JIS);
    const EUC: TextEncoding = TextEncoding::Legacy(EUC_JP);

    fn save(s: &str, enc: TextEncoding) -> Vec<u8> {
        encode_all(&evo_text::Text::from_str(s), enc, false).expect("表せる")
    }

    /// Shift_JIS と EUC-JP の、読める番号はどれも、元のバイト列に戻る。
    #[test]
    fn every_code_roundtrips() {
        for (enc, least) in [(SJIS, 380), (EUC, 80)] {
            let TextEncoding::Legacy(e) = enc else {
                unreachable!()
            };
            let mut others = 0;
            for b in all_codes(e) {
                let mut bytes = b"a".to_vec();
                bytes.extend_from_slice(b.as_ref());
                bytes.extend_from_slice(b"z\r\n");
                let d = decode_full(enc, &bytes);
                if d.text.contains('\u{FFFD}') {
                    continue;
                }
                assert_eq!((d.error, d.mixed), (None, None), "{bytes:x?}");
                assert_eq!(save(&d.text, d.encoding), bytes, "{bytes:x?}");
                others += usize::from(save(&d.text, enc) != bytes);
            }
            assert!(others >= least, "{others}");
            let n = Doubles::of(e).unwrap().others.len();
            assert!(n == others && n <= WORDS * 64, "{n} {others}");
        }
    }

    #[test]
    fn typed_characters_follow_the_file() {
        // 髙 (EEE0)、﨑 (既定の FAB1)
        let d = decode_full(SJIS, b"\xEE\xE0,\xFA\xB1");
        assert_eq!(d.text, "髙,﨑");
        assert_eq!(save("髙髙﨑", d.encoding), b"\xEE\xE0\xEE\xE0\xFA\xB1");
        assert_eq!(save("髙", SJIS), b"\xFB\xFC");
        // 文字コードとしては同じ
        assert_eq!(d.encoding, SJIS);
        assert_eq!(d.encoding.name(), "Shift_JIS");
    }

    #[test]
    fn mixed_codes_are_reported_and_the_rest_is_kept() {
        // 髙が2つの番号で出る。後ろの纊 (ED40) は1つだけ
        let bytes = b"\xEE\xE0\n\xFB\xFC\n\xED\x40";
        let d = decode_full(SJIS, bytes);
        assert_eq!((d.error, d.mixed), (None, Some("髙\n".len())));
        assert_eq!(save(&d.text, d.encoding), b"\xEE\xE0\n\xEE\xE0\n\xED\x40");
        assert_eq!(decode_all(SJIS, bytes).1, Some("髙\n".len()));
        // 記号も同じ (∵ は 81E6 と 879A と FA5B)
        let d = decode_full(SJIS, b"\x87\x9A\x87\x9A");
        assert_eq!(d.mixed, None);
        assert_eq!(save(&d.text, d.encoding), b"\x87\x9A\x87\x9A");
        assert!(decode_full(SJIS, b"\x81\xE6\xFA\x5B").mixed.is_some());
    }

    #[test]
    fn codes_are_written_as_text() {
        let d = decode_full(SJIS, b"\xEE\xE0\x87\x9A");
        let s = d.encoding.codes_text();
        assert_eq!(s, "2235=879a,9ad9=eee0");
        let back = SJIS.with_codes_text(&s);
        assert_eq!(save("髙∵", back), b"\xEE\xE0\x87\x9A");
        assert_eq!(SJIS.codes_text(), "");
        for bad in [
            "",
            "x",
            "9ad9=",
            "9ad9=eee",
            "9ad9=fbfc",
            "9ad9=eee0ff",
            "あ=い",
        ] {
            assert_eq!(save("髙", SJIS.with_codes_text(bad)), b"\xFB\xFC", "{bad}");
        }
        assert_eq!(TextEncoding::Utf8.with_codes_text(&s).codes_text(), "");
    }

    /// Git の index には両側の行が混ざる。片側にしかない文字は、その側の番号で書く。
    #[test]
    fn codes_are_filled_from_the_other_side() {
        let a = decode_full(SJIS, b"\xED\x40\xFB\xFC"); // 纊、髙 (既定)
        let b = decode_full(SJIS, b"\x87\x9A\xEE\xE0"); // ∵、髙
        let text = evo_text::Text::from_str(&a.text);
        let enc = a.encoding.filled_from(&text, b.encoding);
        assert_eq!(save("纊髙∵", enc), b"\xED\x40\xFB\xFC\x87\x9A");
        let enc = SJIS.filled_from(&evo_text::Text::from_str("∵"), b.encoding);
        assert_eq!(save("髙∵", enc), b"\xEE\xE0\x81\xE6");
        assert_eq!(EUC.filled_from(&text, b.encoding).codes_text(), "");
    }
}

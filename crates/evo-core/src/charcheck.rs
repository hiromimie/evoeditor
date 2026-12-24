//! 文字の点検で、直したほうがよさそうな文字を探す処理 (04 §7.4、ADR-0095)。I/O はない。
//!
//! 一覧の画面と、直す操作は `charlist.rs` に置く。

use std::ops::Range;

use evo_text::Text;

use crate::encoding::{StreamEncoder, TextEncoding, decode_all};
use crate::fold::Convert;

/// 一覧に出す件数の上限。
pub const CHECK_CAP: usize = 10_000;
/// 前後の文として見せる長さ (書記素)。
const CONTEXT_CHARS: usize = 12;

/// 見つけた文字の種類。並びは一覧の順で、2つ以上に当たるときは前のものにする。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CharKind {
    /// 今の文字コードで保存できない (保存すると別の文字になるものを含む)
    Unencodable,
    /// 濁点と半濁点が分かれている
    Decomposed,
    /// 半角カナ
    HalfKana,
    /// 機種依存文字
    Vendor,
    /// 見分けにくい文字
    Lookalike,
}

impl CharKind {
    /// 一覧の順。
    pub const ALL: [CharKind; 5] = [
        CharKind::Unencodable,
        CharKind::Decomposed,
        CharKind::HalfKana,
        CharKind::Vendor,
        CharKind::Lookalike,
    ];

    /// 初めから印を付けるか (読みも見た目も変わらないものだけ)。
    pub(crate) fn starts_on(self) -> bool {
        matches!(
            self,
            CharKind::Unencodable | CharKind::Decomposed | CharKind::HalfKana
        )
    }

    /// 見出しの文言 ID と、文言がないときの英語。
    pub(crate) fn label(self) -> (&'static str, &'static str) {
        match self {
            CharKind::Unencodable => ("char-check-unencodable", "Cannot be saved"),
            CharKind::Decomposed => ("char-check-decomposed", "Separate voicing marks"),
            CharKind::HalfKana => ("char-check-half-kana", "Half-width kana"),
            CharKind::Vendor => ("char-check-vendor", "Vendor-dependent"),
            CharKind::Lookalike => ("char-check-lookalike", "Easy to confuse"),
        }
    }
}

/// 見つけた1件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharIssue {
    /// 種類
    pub kind: CharKind,
    /// 本文の範囲
    pub range: Range<usize>,
    /// 行 (0から)
    pub line: usize,
    /// 桁 (書記素。0から)
    pub column: usize,
    /// 今の文字
    pub from: String,
    /// 直した形。空なら消す。決まった直し方がなければ `None`
    pub to: Option<String>,
    /// 前後の文
    pub before: String,
    /// 後ろの文
    pub after: String,
}

/// 調べるもの。
#[derive(Debug, Clone)]
pub struct CharCheckSpec {
    /// 本文の写し
    pub text: Text,
    /// 調べる範囲 (空なら文書の全体)
    pub ranges: Vec<Range<usize>>,
    /// 保存の文字コード
    pub encoding: TextEncoding,
}

/// 調べた結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CharFindings {
    /// 見つけたもの (位置の順)
    pub issues: Vec<CharIssue>,
    /// 上限で打ち切ったか
    pub capped: bool,
}

/// 同じ形の記号の組 (左、右)。混ざっていれば、多いほうにそろえる。同じ数なら右。
const TWINS: [(char, char); 4] = [
    ('\u{301c}', '\u{ff5e}'),
    ('\u{2014}', '\u{2015}'),
    ('\u{2212}', '\u{ff0d}'),
    ('\u{2016}', '\u{2225}'),
];

/// 保存できない文字の、見た目が同じ代わりの文字。
const SAME_LOOK: &[(char, &str)] = &[
    ('\u{301c}', "\u{ff5e}"),
    ('\u{ff5e}', "\u{301c}"),
    ('\u{2014}', "\u{2015}"),
    ('\u{2015}', "\u{2014}"),
    ('\u{2212}', "\u{ff0d}"),
    ('\u{ff0d}', "\u{2212}"),
    ('\u{2016}', "\u{2225}"),
    ('\u{2225}', "\u{2016}"),
    ('\u{a2}', "\u{ffe0}"),
    ('\u{a3}', "\u{ffe1}"),
    ('\u{a5}', "\u{ffe5}"),
    ('\u{ac}', "\u{ffe2}"),
    ('\u{203e}', "\u{ffe3}"),
    ('\u{2010}', "-"),
    ('\u{2011}', "-"),
    ('\u{2013}', "-"),
    ('\u{2022}', "・"),
    ('\u{22c5}', "・"),
    ('\u{b7}', "・"),
];

/// 途中でやめたら `None`。
pub fn check_characters(
    spec: &CharCheckSpec,
    cancelled: &dyn Fn() -> bool,
) -> Option<CharFindings> {
    let text = &spec.text;
    let whole = std::iter::once(0..text.len_bytes());
    let ranges = if spec.ranges.is_empty() {
        whole.collect()
    } else {
        spec.ranges.clone()
    };
    let twins = count_twins(text, cancelled)?;
    let mut out = CharFindings::default();
    for r in ranges {
        let last = text.line_of(r.end);
        for line in text.line_of(r.start)..=last {
            if cancelled() {
                return None;
            }
            let start = text.line_start(line);
            let s = text.slice_to_string(start..text.line_end(line));
            if s.is_ascii() {
                continue;
            }
            let scan = LineScan {
                s: &s,
                start,
                line,
                twins: &twins,
                encoding: spec.encoding,
            };
            for i in scan.issues() {
                if i.range.start < r.start || i.range.end > r.end {
                    continue;
                }
                if out.issues.len() >= CHECK_CAP {
                    out.capped = true;
                    return Some(out);
                }
                out.issues.push(i);
            }
        }
    }
    Some(out)
}

/// 同じ形の記号のうち、少ないほうと、そろえる先。
fn count_twins(text: &Text, cancelled: &dyn Fn() -> bool) -> Option<Vec<(char, char)>> {
    let mut n = [(0usize, 0usize); TWINS.len()];
    for chunk in text.chunks(0..text.len_bytes()) {
        if cancelled() {
            return None;
        }
        for c in chunk.chars().filter(|c| !c.is_ascii()) {
            for (i, (a, b)) in TWINS.iter().enumerate() {
                n[i].0 += usize::from(c == *a);
                n[i].1 += usize::from(c == *b);
            }
        }
    }
    Some(
        TWINS
            .iter()
            .zip(n)
            .filter(|(_, (a, b))| *a > 0 && *b > 0)
            .map(|((x, y), (a, b))| if a > b { (*y, *x) } else { (*x, *y) })
            .collect(),
    )
}

/// 1行を調べる。
struct LineScan<'a> {
    s: &'a str,
    start: usize,
    line: usize,
    twins: &'a [(char, char)],
    encoding: TextEncoding,
}

impl LineScan<'_> {
    fn issues(&self) -> Vec<CharIssue> {
        let gs = evo_text::grapheme_indices(self.s);
        let lossy = is_lossy(self.encoding, self.s);
        let mut out = Vec::new();
        let mut i = 0;
        while i < gs.len() {
            let (at, g) = gs[i];
            let mut n = 1;
            let found = if g.is_ascii() {
                self.lookalike(at, g)
            } else if lossy && is_lossy(self.encoding, g) {
                Some((CharKind::Unencodable, replacement(self.encoding, g)))
            } else if let Some(to) = compose(g) {
                Some((CharKind::Decomposed, Some(to)))
            } else if is_half_kana(g) {
                while gs
                    .get(i + n)
                    .is_some_and(|(_, g)| is_half_kana(g) && !(lossy && is_lossy(self.encoding, g)))
                {
                    n += 1;
                }
                let end = gs.get(i + n).map_or(self.s.len(), |x| x.0);
                let to = crate::fold::convert(&self.s[at..end], Convert::FullwidthKatakana);
                Some((CharKind::HalfKana, Some(to)))
            } else if let Some(to) = vendor(g) {
                Some((CharKind::Vendor, to))
            } else {
                self.lookalike(at, g)
            };
            let next = i + n;
            if let Some((kind, to)) = found {
                let end = gs.get(next).map_or(self.s.len(), |x| x.0);
                let around =
                    |a: usize, b: usize| -> String { gs[a..b].iter().map(|(_, g)| *g).collect() };
                out.push(CharIssue {
                    kind,
                    range: self.start + at..self.start + end,
                    line: self.line,
                    column: i,
                    from: self.s[at..end].to_owned(),
                    to,
                    before: around(i.saturating_sub(CONTEXT_CHARS), i),
                    after: around(next, (next + CONTEXT_CHARS).min(gs.len())),
                });
            }
            i = next;
        }
        out
    }

    /// 見分けにくい文字 (04 §7.4 の表)。
    fn lookalike(&self, at: usize, g: &str) -> Option<(CharKind, Option<String>)> {
        let mut cs = g.chars();
        let c = cs.next()?;
        if cs.next().is_some() {
            return None;
        }
        let prev = self.s[..at].chars().next_back();
        let next = self.s[at + g.len()..].chars().next();
        let to = self.look(at, c, prev, next)?;
        Some((CharKind::Lookalike, Some(to)))
    }

    fn look(&self, at: usize, c: char, prev: Option<char>, next: Option<char>) -> Option<String> {
        let one = |c: char| Some(c.to_string());
        // カタカナの後ろの横棒
        if matches!(
            c,
            '―' | '\u{2014}' | '\u{2013}' | '\u{2212}' | '\u{2010}' | '-' | '─' | '\u{ff0d}'
        ) && prev.is_some_and(is_katakana)
            && next.is_none_or(|n| !n.is_ascii_alphanumeric() && !n.is_whitespace() && n != c)
        {
            return one('ー');
        }
        if c.is_ascii() {
            return None;
        }
        // 数字の間の横棒
        if matches!(c, 'ー' | '―' | '\u{2014}' | '─')
            && prev.is_some_and(is_digit)
            && next.is_some_and(is_digit)
        {
            return one('-');
        }
        let kana_side = |x: Option<char>| x.is_some_and(|x| is_katakana(x) || x == 'ー');
        if let Some(k) = kanji_to_kana(c).filter(|_| kana_side(prev) && kana_side(next)) {
            return one(k);
        }
        // 前の漢字が、カタカナの語に紛れたものなら、紛れているのは前のほう
        let stray = || {
            let before = self.s[..at].chars().rev().nth(1);
            prev.and_then(kanji_to_kana).is_some() && kana_side(before)
        };
        if let Some(k) = kana_to_kanji(c)
            && prev.is_some_and(is_kanji)
            && !stray()
            && !kana_side(next)
            && !(c == 'カ' && is_counter(prev, next))
        {
            return one(k);
        }
        if matches!(c, 'ヘ' | 'ベ' | 'ペ') && !kana_side(prev) && !kana_side(next) {
            return char::from_u32(c as u32 - 0x60).and_then(one);
        }
        if let Some(l) = latin_twin(c)
            && self.in_latin_word(at)
        {
            return one(l);
        }
        match c {
            '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' => {
                return one(' ');
            }
            '\u{200b}' | '\u{2060}' | '\u{ad}' => return Some(String::new()),
            '\u{feff}' if self.start + at > 0 => return Some(String::new()),
            _ => {}
        }
        let twin = self.twins.iter().find(|(from, _)| *from == c)?;
        one(twin.1)
    }

    /// ラテン文字を含む語の中か。
    fn in_latin_word(&self, at: usize) -> bool {
        let letter = |c: &char| c.is_ascii_alphabetic() || is_greek_or_cyrillic(*c);
        self.s[..at]
            .chars()
            .rev()
            .take_while(letter)
            .chain(self.s[at..].chars().take_while(letter))
            .any(|c| c.is_ascii_alphabetic())
    }
}

/// 保存して開き直すと、同じ文字に戻らないか。
fn is_lossy(enc: TextEncoding, s: &str) -> bool {
    if !crate::chars::may_be_unencodable(enc) || s.is_ascii() {
        return false;
    }
    let mut bytes = Vec::new();
    if StreamEncoder::new(enc).encode(s, true, &mut bytes).is_err() {
        return true;
    }
    decode_all(enc, &bytes).0 != s
}

/// 保存できない文字の、見た目が同じで保存できる形。
fn replacement(enc: TextEncoding, g: &str) -> Option<String> {
    let composed = compose(g);
    let kana = is_half_kana(g).then(|| crate::fold::convert(g, Convert::FullwidthKatakana));
    let c = g.chars().next()?;
    let single = g.chars().count() == 1;
    let same = SAME_LOOK
        .iter()
        .filter(|(from, _)| single && *from == c)
        .map(|(_, to)| (*to).to_owned());
    let blank = match c {
        '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' if single => {
            Some(" ".to_owned())
        }
        '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' | '\u{ad}' if single => {
            Some(String::new())
        }
        _ => None,
    };
    composed
        .into_iter()
        .chain(kana)
        .chain(same)
        .chain(blank)
        .find(|s| !is_lossy(enc, s))
}

fn is_half_kana(g: &str) -> bool {
    g.chars().all(|c| ('\u{ff61}'..='\u{ff9f}').contains(&c))
}

/// かなと結合文字の濁点・半濁点を、1文字の形にする。その形がなければ `None`。
fn compose(g: &str) -> Option<String> {
    let mut cs = g.chars();
    let (base, mark) = (cs.next()?, cs.next()?);
    if cs.next().is_some() {
        return None;
    }
    let b = base as u32;
    // カタカナとひらがなは同じ並び
    let hira = if (0x30a1..=0x30fe).contains(&b) {
        b - 0x60
    } else {
        b
    };
    let voiced = |to: u32| char::from_u32(to).map(String::from);
    match (mark, hira) {
        // か〜ち、つ〜と は1つおきに濁った字が続く
        ('\u{3099}', 0x304b..=0x3061) if (hira - 0x304b).is_multiple_of(2) => voiced(b + 1),
        ('\u{3099}', 0x3064 | 0x3066 | 0x3068) => voiced(b + 1),
        ('\u{3099}', 0x306f | 0x3072 | 0x3075 | 0x3078 | 0x307b) => voiced(b + 1),
        ('\u{309a}', 0x306f | 0x3072 | 0x3075 | 0x3078 | 0x307b) => voiced(b + 2),
        ('\u{3099}', 0x3046) => voiced(b + 0x4e),
        ('\u{3099}', 0x309d) => voiced(b + 1),
        ('\u{3099}', _) if (0x30ef..=0x30f2).contains(&b) => voiced(b + 8),
        _ => None,
    }
}

fn is_katakana(c: char) -> bool {
    ('ァ'..='ヺ').contains(&c)
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '々' | '\u{20000}'..='\u{3ffff}')
}

fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}

fn is_greek_or_cyrillic(c: char) -> bool {
    ('\u{370}'..='\u{52f}').contains(&c)
}

fn kanji_to_kana(c: char) -> Option<char> {
    Some(match c {
        '力' => 'カ',
        '夕' => 'タ',
        '工' => 'エ',
        '二' => 'ニ',
        '口' => 'ロ',
        '八' => 'ハ',
        '卜' => 'ト',
        '一' => 'ー',
        '才' => 'オ',
        '千' => 'チ',
        '三' => 'ミ',
        _ => return None,
    })
}

fn kana_to_kanji(c: char) -> Option<char> {
    Some(match c {
        'カ' => '力',
        'タ' => '夕',
        'エ' => '工',
        'ニ' => '二',
        'ロ' => '口',
        _ => return None,
    })
}

/// 「三カ月」「一カ所」「数カ国」のような、数える言葉の `カ` か。
fn is_counter(prev: Option<char>, next: Option<char>) -> bool {
    let number = |c| "一二三四五六七八九十百千万億数何〇".contains(c);
    prev.is_some_and(number) || next.is_some_and(|c| "月所国年条村箇".contains(c))
}

/// ラテン文字と同じ形の、キリル文字とギリシャ文字。
fn latin_twin(c: char) -> Option<char> {
    const FROM: &str = "АВЕКМНОРСТУХаеорсухѕіјΑΒΕΖΗΙΚΜΝΟΡΤΥΧο";
    const TO: &str = "ABEKMHOPCTYXaeopcyxsijABEZHIKMNOPTYXo";
    FROM.chars()
        .zip(TO.chars())
        .find(|(f, _)| *f == c)
        .map(|(_, t)| t)
}

/// 機種依存文字なら、決まった書き方 (なければ `Some(None)`)。
fn vendor(g: &str) -> Option<Option<String>> {
    let mut cs = g.chars();
    let c = cs.next()?;
    if cs.next().is_some() {
        return None;
    }
    let u = c as u32;
    let block = matches!(u, 0x2160..=0x217f | 0x2460..=0x24ff | 0x3200..=0x33ff);
    if !block && !is_extended_sjis(c) {
        return None;
    }
    Some(spelled_out(c))
}

/// Shift_JIS で、NEC と IBM の拡張文字の所にある文字か。
fn is_extended_sjis(c: char) -> bool {
    let mut buf = [0u8; 4];
    let (bytes, _, bad) = encoding_rs::SHIFT_JIS.encode(c.encode_utf8(&mut buf));
    !bad && bytes.len() == 2 && matches!(bytes[0], 0x87 | 0xed | 0xee | 0xfa..=0xfc)
}

/// 囲み文字と組文字の、ふつうの書き方。
fn spelled_out(c: char) -> Option<String> {
    const ROMAN: [&str; 12] = [
        "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII",
    ];
    /// U+3220 から (一)、(二) …の順
    const IN_PARENS: &str =
        "一二三四五六七八九十月火水木金土日株有社名特財祝労代呼学監企資協祭休自至";
    /// U+3280 から ㊀、㊁ …の順
    const IN_CIRCLE: &str = "一二三四五六七八九十月火水木金土日株有社名特財祝労秘男女適優印注項休写正上中下左右医宗学監企資協夜";
    const UNITS: &[(char, &str)] = &[
        ('№', "No."),
        ('℡', "TEL"),
        ('㏍', "K.K."),
        ('㍉', "ミリ"),
        ('㌔', "キロ"),
        ('㌢', "センチ"),
        ('㍍', "メートル"),
        ('㌘', "グラム"),
        ('㌧', "トン"),
        ('㌃', "アール"),
        ('㌶', "ヘクタール"),
        ('㍑', "リットル"),
        ('㍗', "ワット"),
        ('㌍', "カロリー"),
        ('㌦', "ドル"),
        ('㌣', "セント"),
        ('㌫', "パーセント"),
        ('㍊', "ミリバール"),
        ('㌻', "ページ"),
        ('㌀', "アパート"),
        ('㌖', "キロメートル"),
        ('㌕', "キログラム"),
        ('㍿', "株式会社"),
        ('㍻', "平成"),
        ('㍼', "昭和"),
        ('㍽', "大正"),
        ('㍾', "明治"),
        ('㋿', "令和"),
        ('㎜', "mm"),
        ('㎝', "cm"),
        ('㎞', "km"),
        ('㎎', "mg"),
        ('㎏', "kg"),
        ('㏄', "cc"),
        ('㎡', "m2"),
        ('㎥', "m3"),
        ('㎠', "cm2"),
        ('㎤', "cm3"),
        ('㎢', "km2"),
        ('㎖', "ml"),
        ('㎗', "dl"),
        ('㎘', "kl"),
        ('㎐', "Hz"),
        ('㎑', "kHz"),
        ('㎒', "MHz"),
        ('㎓', "GHz"),
        ('㎾', "kW"),
        ('㎳', "ms"),
        ('㎶', "uV"),
        ('㎷', "mV"),
        ('㏈', "dB"),
    ];
    let u = c as u32;
    let nth = |list: &str, base: u32| {
        let k = list.chars().nth((u - base) as usize)?;
        Some(format!("({k})"))
    };
    match u {
        0x2460..=0x2473 => Some(format!("({})", u - 0x2460 + 1)),
        0x2474..=0x2487 => Some(format!("({})", u - 0x2474 + 1)),
        0x2488..=0x249b => Some(format!("{}.", u - 0x2488 + 1)),
        0x249c..=0x24b5 => char::from_u32(u - 0x249c + 0x61).map(|c| format!("({c})")),
        0x24b6..=0x24cf => char::from_u32(u - 0x24b6 + 0x41).map(|c| format!("({c})")),
        0x24d0..=0x24e9 => char::from_u32(u - 0x24d0 + 0x61).map(|c| format!("({c})")),
        0x24ea => Some("(0)".to_owned()),
        0x3251..=0x325f => Some(format!("({})", u - 0x3251 + 21)),
        0x32b1..=0x32bf => Some(format!("({})", u - 0x32b1 + 36)),
        0x2160..=0x216b => Some(ROMAN[(u - 0x2160) as usize].to_owned()),
        0x2170..=0x217b => Some(ROMAN[(u - 0x2170) as usize].to_ascii_lowercase()),
        0x3220..=0x3243 => nth(IN_PARENS, 0x3220),
        0x3280..=0x32b0 => nth(IN_CIRCLE, 0x3280),
        0x32c0..=0x32cb => Some(format!("{}月", u - 0x32c0 + 1)),
        0x3358..=0x3370 => Some(format!("{}点", u - 0x3358)),
        0x33e0..=0x33fe => Some(format!("{}日", u - 0x33e0 + 1)),
        _ => UNITS
            .iter()
            .find(|(x, _)| *x == c)
            .map(|(_, s)| (*s).to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SJIS: TextEncoding = TextEncoding::Legacy(encoding_rs::SHIFT_JIS);

    fn check(s: &str, enc: TextEncoding) -> Vec<(CharKind, String, Option<String>)> {
        let spec = CharCheckSpec {
            text: Text::from_str(s),
            ranges: Vec::new(),
            encoding: enc,
        };
        check_characters(&spec, &|| false)
            .unwrap()
            .issues
            .into_iter()
            .map(|i| (i.kind, i.from, i.to))
            .collect()
    }

    /// 1件だけ見つかり、種類と直した形が合うか。
    fn one(s: &str, kind: CharKind, from: &str, to: Option<&str>) {
        let got = check(s, TextEncoding::Utf8);
        assert_eq!(got, [(kind, from.to_owned(), to.map(str::to_owned))], "{s}");
    }

    fn none(s: &str) {
        assert_eq!(check(s, TextEncoding::Utf8), [], "{s}");
    }

    #[test]
    fn kana_forms() {
        use CharKind::*;
        one("か\u{3099}く", Decomposed, "か\u{3099}", Some("が"));
        one("ハ\u{309a}ン", Decomposed, "ハ\u{309a}", Some("パ"));
        one("う\u{3099}", Decomposed, "う\u{3099}", Some("ゔ"));
        one("ウ\u{3099}", Decomposed, "ウ\u{3099}", Some("ヴ"));
        one("つ\u{3099}", Decomposed, "つ\u{3099}", Some("づ"));
        one("チ\u{3099}", Decomposed, "チ\u{3099}", Some("ヂ"));
        one("ワ\u{3099}", Decomposed, "ワ\u{3099}", Some("ヷ"));
        one("ゝ\u{3099}", Decomposed, "ゝ\u{3099}", Some("ゞ"));
        // 1文字の形がないものは出さない
        none("か\u{309a}");
        one("値はﾊﾝｶｸｶﾞﾅです", HalfKana, "ﾊﾝｶｸｶﾞﾅ", Some("ハンカクガナ"));
        one("｢ｱ｣", HalfKana, "｢ｱ｣", Some("「ア」"));
        none("ふつうのカタカナと、漢字と、ABC 123。「」ー〜々");
    }

    #[test]
    fn vendor_characters() {
        use CharKind::Vendor;
        one("①", Vendor, "①", Some("(1)"));
        one("⑳", Vendor, "⑳", Some("(20)"));
        one("㈱山田", Vendor, "㈱", Some("(株)"));
        one("㊤", Vendor, "㊤", Some("(上)"));
        one("㊙", Vendor, "㊙", Some("(秘)"));
        one("10㍉", Vendor, "㍉", Some("ミリ"));
        one("№", Vendor, "№", Some("No."));
        one("Ⅳ", Vendor, "Ⅳ", Some("IV"));
        one("ⅳ", Vendor, "ⅳ", Some("iv"));
        one("㍻", Vendor, "㍻", Some("平成"));
        one("㋿", Vendor, "㋿", Some("令和"));
        // 漢字には、直した形を出さない
        one("髙橋", Vendor, "髙", None);
        one("宮﨑", Vendor, "﨑", None);
        none("≒≡∫√∵∩∪℃Å");
    }

    #[test]
    fn unencodable_characters() {
        use CharKind::*;
        let got = check("あ〜い 😀 が\n1−2 \\¥", SJIS);
        assert_eq!(
            got,
            [
                (Unencodable, "〜".into(), Some("～".into())),
                (Unencodable, "😀".into(), None),
                (Unencodable, "−".into(), Some("－".into())),
                // 保存すると `\` になる
                (Unencodable, "¥".into(), Some("￥".into())),
            ]
        );
        assert_eq!(
            check("か\u{3099}\u{a0}x\u{200b}", SJIS),
            [
                (Unencodable, "か\u{3099}".into(), Some("が".into())),
                (Unencodable, "\u{a0}".into(), Some(" ".into())),
                (Unencodable, "\u{200b}".into(), Some(String::new())),
            ]
        );
        // 半角カナは Shift_JIS で保存できる
        assert_eq!(check("ｱ①", SJIS)[0].0, HalfKana);
        assert_eq!(check("ｱ①", SJIS)[1].0, Vendor);
        // ISO-2022-JP では、半角カナが全角になる
        let jis = TextEncoding::Legacy(encoding_rs::ISO_2022_JP);
        assert_eq!(
            check("ｶﾞ", jis),
            [(Unencodable, "ｶﾞ".into(), Some("ガ".into()))]
        );
    }

    #[test]
    fn lookalikes() {
        use CharKind::Lookalike as L;
        one("サ―バ", L, "―", Some("ー"));
        one("サ-バ", L, "-", Some("ー"));
        one("コンピュータ－", L, "－", Some("ー"));
        none("モデル-A");
        none("カメラ - 本体");
        none("ダッシュ――だ");
        one("03ー1234", L, "ー", Some("-"));
        none("スーパー");
        one("ア力ウント", L, "力", Some("カ"));
        one("ス一パー", L, "一", Some("ー"));
        one("コンピュ一タ", L, "一", Some("ー"));
        none("努力");
        one("入ロ", L, "ロ", Some("口"));
        one("第ニ回", L, "ニ", Some("二"));
        none("三カ月と数カ国と拠点カ所");
        none("黒カビ");
        one("東京ヘ行く", L, "ヘ", Some("へ"));
        none("ヘルプ");
        none("ページ");
        one("p\u{0430}ypal", L, "\u{0430}", Some("a"));
        none("Привет");
        none("Ωと α");
        one("a\u{a0}b", L, "\u{a0}", Some(" "));
        one("a\u{200b}b", L, "\u{200b}", Some(""));
        none("\u{feff}頭の BOM");
        one("あ\u{feff}い", L, "\u{feff}", Some(""));
        // 混ざった記号は、多いほうにそろえる
        one("〜〜～", L, "～", Some("〜"));
        one("〜～", L, "〜", Some("～"));
        none("〜〜");
    }

    #[test]
    fn positions_context_and_range() {
        let text = Text::from_str("a\r\nあいう①えお\r\n①");
        let mut spec = CharCheckSpec {
            text,
            ranges: Vec::new(),
            encoding: TextEncoding::Utf8,
        };
        let r = check_characters(&spec, &|| false).unwrap();
        assert_eq!(r.issues.len(), 2);
        let i = &r.issues[0];
        assert_eq!((i.line, i.column, i.range.clone()), (1, 3, 12..15));
        assert_eq!((i.before.as_str(), i.after.as_str()), ("あいう", "えお"));
        spec.ranges = std::iter::once(0..12).collect();
        assert!(
            check_characters(&spec, &|| false)
                .unwrap()
                .issues
                .is_empty()
        );
        spec.ranges = std::iter::once(3..15).collect();
        assert_eq!(check_characters(&spec, &|| false).unwrap().issues.len(), 1);
        assert!(check_characters(&spec, &|| true).is_none());
        spec.text = Text::from_str(&"①".repeat(CHECK_CAP + 1));
        spec.ranges.clear();
        let r = check_characters(&spec, &|| false).unwrap();
        assert_eq!((r.issues.len(), r.capped), (CHECK_CAP, true));
    }
}

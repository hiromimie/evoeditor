//! 全角と半角、ひらがなとカタカナ、英字の大小を区別しない比べ方のための正規化
//! (FR-203。05 §3.2.2 のパレットの絞り込みと、検索で使う)。

/// 半角カタカナ (U+FF61〜U+FF9F) から全角へ。
const HALF_KANA: &[char] = &[
    '。', '「', '」', '、', '・', 'ヲ', 'ァ', 'ィ', 'ゥ', 'ェ', 'ォ', 'ャ', 'ュ', 'ョ', 'ッ', 'ー',
    'ア', 'イ', 'ウ', 'エ', 'オ', 'カ', 'キ', 'ク', 'ケ', 'コ', 'サ', 'シ', 'ス', 'セ', 'ソ', 'タ',
    'チ', 'ツ', 'テ', 'ト', 'ナ', 'ニ', 'ヌ', 'ネ', 'ノ', 'ハ', 'ヒ', 'フ', 'ヘ', 'ホ', 'マ', 'ミ',
    'ム', 'メ', 'モ', 'ヤ', 'ユ', 'ヨ', 'ラ', 'リ', 'ル', 'レ', 'ロ', 'ワ', 'ン', '゛', '゜',
];

/// 濁点を付けられるカタカナなら、濁った字。
fn voiced(c: char) -> Option<char> {
    match c {
        'ウ' => Some('ヴ'),
        'カ' | 'キ' | 'ク' | 'ケ' | 'コ' | 'サ' | 'シ' | 'ス' | 'セ' | 'ソ' | 'タ' | 'チ'
        | 'ツ' | 'テ' | 'ト' | 'ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ' => {
            char::from_u32(c as u32 + 1)
        }
        _ => None,
    }
}

/// 半濁点を付けられるカタカナなら、その字。
fn semi_voiced(c: char) -> Option<char> {
    match c {
        'ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ' => char::from_u32(c as u32 + 2),
        _ => None,
    }
}

/// かなと、結合する濁点 (U+3099) か半濁点 (U+309A) を合わせた字。
fn join_mark(c: char, mark: char) -> Option<char> {
    let join = match mark {
        '\u{3099}' => voiced,
        '\u{309A}' => semi_voiced,
        _ => return None,
    };
    // ひらがなはカタカナで引く
    let base = match c {
        'ぁ'..='ゖ' => char::from_u32(c as u32 + 0x60)?,
        c => c,
    };
    join(base)
}

/// 1文字を正規化する (半角カタカナの濁点の結合は [`fold_with_map`] が行う)。
fn fold_one(c: char) -> char {
    let c = match c as u32 {
        // 全角の ASCII
        0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        0x3000 => ' ',
        0xFF61..=0xFF9F => HALF_KANA[(c as u32 - 0xFF61) as usize],
        _ => c,
    };
    let c = match c as u32 {
        // カタカナからひらがなへ
        0x30A1..=0x30F6 => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    };
    c.to_ascii_lowercase()
}

/// 正規化した文字の列と、それぞれの元の文字の番号 (文字単位)。
pub fn fold_with_map(s: &str) -> (Vec<char>, Vec<usize>) {
    let src: Vec<char> = s.chars().collect();
    let mut out = Vec::with_capacity(src.len());
    let mut map = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        // 半角カタカナ＋半角の濁点、半濁点は1文字にする
        if (0xFF61..=0xFF9D).contains(&(c as u32))
            && let Some(&n) = src.get(i + 1)
        {
            let base = HALF_KANA[(c as u32 - 0xFF61) as usize];
            let joined = match n {
                'ﾞ' => voiced(base),
                'ﾟ' => semi_voiced(base),
                _ => None,
            };
            if let Some(j) = joined {
                out.push(fold_one(j));
                map.push(i);
                i += 2;
                continue;
            }
        }
        // 分けて書いた濁点と半濁点 (macOS のファイル名など) も1文字にする
        if let Some(j) = src.get(i + 1).and_then(|&n| join_mark(c, n)) {
            out.push(fold_one(j));
            map.push(i);
            i += 2;
            continue;
        }
        out.push(fold_one(c));
        map.push(i);
        i += 1;
    }
    (out, map)
}

/// 文字の変換の種類 (ADR-0064)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Convert {
    /// 全角の英数字と記号、全角の空白を半角に
    Halfwidth,
    /// 半角の英数字と記号、空白を全角に
    Fullwidth,
    /// 半角カタカナを全角に
    FullwidthKatakana,
    /// ひらがなをカタカナに
    Katakana,
    /// カタカナをひらがなに
    Hiragana,
    /// 大文字に (v0.6.8)
    Uppercase,
    /// 小文字に (v0.6.8)
    Lowercase,
}

/// 文字列を変換する。変わらない文字はそのまま残す。
pub fn convert(s: &str, kind: Convert) -> String {
    // 大文字と小文字は、文字ごとの Unicode の対応で変える (長さが変わることがある)
    match kind {
        Convert::Uppercase => return s.chars().flat_map(char::to_uppercase).collect(),
        Convert::Lowercase => return s.chars().flat_map(char::to_lowercase).collect(),
        _ => {}
    }
    let mut out = String::with_capacity(s.len());
    let src: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        let u = c as u32;
        let to = match kind {
            Convert::Halfwidth => match u {
                0xFF01..=0xFF5E => char::from_u32(u - 0xFEE0),
                0x3000 => Some(' '),
                _ => None,
            },
            Convert::Fullwidth => match u {
                0x21..=0x7E => char::from_u32(u + 0xFEE0),
                0x20 => Some('\u{3000}'),
                _ => None,
            },
            Convert::FullwidthKatakana => {
                if (0xFF61..=0xFF9F).contains(&u) {
                    let base = HALF_KANA[(u - 0xFF61) as usize];
                    let joined = match src.get(i + 1) {
                        Some('ﾞ') => voiced(base),
                        Some('ﾟ') => semi_voiced(base),
                        _ => None,
                    };
                    if let Some(j) = joined {
                        out.push(j);
                        i += 2;
                        continue;
                    }
                    Some(base)
                } else {
                    None
                }
            }
            Convert::Katakana => match u {
                0x3041..=0x3096 | 0x309D | 0x309E => char::from_u32(u + 0x60),
                _ => None,
            },
            Convert::Hiragana => match u {
                0x30A1..=0x30F6 | 0x30FD | 0x30FE => char::from_u32(u - 0x60),
                _ => None,
            },
            Convert::Uppercase | Convert::Lowercase => None,
        };
        out.push(to.unwrap_or(c));
        i += 1;
    }
    out
}

/// 同じとみなす文字の組 (正規化した文字から、本文に現れうる書き方の列)。
fn variants_table() -> &'static std::collections::HashMap<char, Vec<String>> {
    static TABLE: std::sync::OnceLock<std::collections::HashMap<char, Vec<String>>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t: std::collections::HashMap<char, Vec<String>> = Default::default();
        let mut add = |s: String| {
            let (f, _) = fold_with_map(&s);
            if f.len() == 1 {
                let v = t.entry(f[0]).or_default();
                if !v.contains(&s) {
                    v.push(s);
                }
            }
        };
        let singles = (0x20..=0x7E)
            .chain([0x3000])
            .chain(0x3001..=0x30FF)
            .chain(0xFF01..=0xFF9F);
        for u in singles {
            if let Some(c) = char::from_u32(u) {
                add(c.to_string());
            }
        }
        // 半角カタカナと半角の濁点、半濁点の組
        for u in 0xFF66..=0xFF9D {
            let c = char::from_u32(u).unwrap_or(' ');
            add(format!("{c}ﾞ"));
            add(format!("{c}ﾟ"));
        }
        // かなと、結合する濁点、半濁点の組
        for u in 0x3041..=0x30FA {
            let c = char::from_u32(u).unwrap_or(' ');
            add(format!("{c}\u{3099}"));
            add(format!("{c}\u{309A}"));
        }
        // 1つの書き方しかないものは持たない
        t.retain(|_, v| v.len() > 1);
        t
    })
}

/// `c` (正規化した文字) と同じとみなす書き方。ほかの書き方がなければ `None`。
pub fn variants(c: char) -> Option<&'static [String]> {
    variants_table().get(&c).map(Vec::as_slice)
}

/// 正規化した文字列。
pub fn fold(s: &str) -> String {
    fold_with_map(s).0.into_iter().collect()
}

/// あいまい一致 (05 §3.2.2)。`query` の文字が `target` に順に含まれれば、
/// 一致のよさ (小さいほどよい) と、一致した文字の番号 (`target` の文字単位) を返す。
pub fn fuzzy_match(query: &[char], target: &str) -> Option<(u32, Vec<usize>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let (t, map) = fold_with_map(target);
    // 前から貪欲に合わせ、続いた文字と語の頭を良しとする
    let mut pos = Vec::with_capacity(query.len());
    let mut from = 0;
    for &q in query {
        let i = (from..t.len()).find(|&i| t[i] == q)?;
        pos.push(i);
        from = i + 1;
    }
    let first = pos[0] as u32;
    let gaps: u32 = pos.windows(2).map(|w| (w[1] - w[0] - 1) as u32).sum();
    let word_start = pos[0] == 0 || matches!(t[pos[0] - 1], ' ' | '.' | ':' | '_' | '-');
    let score = gaps * 4 + first + if word_start { 0 } else { 8 };
    Some((score, pos.into_iter().map(|i| map[i]).collect()))
}

/// 名前の列を `query` で絞り込み、よい順に、番号と一致した文字の番号を返す。
/// `query` が空なら、もとの順のまますべて。
pub fn rank<'a>(query: &str, names: impl Iterator<Item = &'a str>) -> Vec<(usize, Vec<usize>)> {
    let q: Vec<char> = fold(query.trim()).chars().filter(|c| *c != ' ').collect();
    let mut found: Vec<(u32, usize, Vec<usize>)> = names
        .enumerate()
        .filter_map(|(i, n)| fuzzy_match(&q, n).map(|(score, m)| (score, i, m)))
        .collect();
    found.sort_by_key(|(score, i, _)| (*score, *i));
    found.into_iter().map(|(_, i, m)| (i, m)).collect()
}

#[cfg(test)]
mod tests {

    #[test]
    fn conversions() {
        assert_eq!(
            convert("ＡＢＣ１２３！　x", Convert::Halfwidth),
            "ABC123! x"
        );
        assert_eq!(convert("Ab1 あ", Convert::Fullwidth), "Ａｂ１\u{3000}あ");
        assert_eq!(convert("ｶﾞｷﾞﾊﾟｱ｡", Convert::FullwidthKatakana), "ガギパア。");
        assert_eq!(convert("ｳﾞﾞ", Convert::FullwidthKatakana), "ヴ゛");
        assert_eq!(
            convert("ひらがなゔゝ漢字", Convert::Katakana),
            "ヒラガナヴヽ漢字"
        );
        assert_eq!(
            convert("カタカナヴヷー", Convert::Hiragana),
            "かたかなゔヷー"
        );
    }

    use super::*;

    /// 分けて書いた濁点は、合わせて書いたものと同じ。
    #[test]
    fn combining_voiced_marks_are_joined() {
        assert_eq!(fold("フ\u{309A}ロク\u{3099}ラム"), fold("プログラム"));
        assert_eq!(fold("か\u{3099}"), fold("ガ"));
        let (_, map) = fold_with_map("か\u{3099}b");
        assert_eq!(map, [0, 2]);
        assert!(variants('が').is_some_and(|v| v.iter().any(|s| s == "か\u{3099}")));
        // かなでないものには合わせない
        assert_eq!(fold("a\u{3099}"), "a\u{3099}");
    }

    #[test]
    fn folds_width_kana_and_case() {
        assert_eq!(fold("ＡＢＣabc"), "abcabc");
        assert_eq!(fold("カタカナ"), "かたかな");
        assert_eq!(fold("ｶﾞｷﾞﾊﾟ"), "がぎぱ");
        assert_eq!(fold("ｳﾞ"), "ゔ");
        assert_eq!(fold("　"), " ");
        let (_, map) = fold_with_map("aｶﾞb");
        assert_eq!(map, vec![0, 1, 3]);
    }

    #[test]
    fn variant_sets() {
        let v = variants('が').unwrap();
        assert!(v.contains(&"が".to_string()) && v.contains(&"ガ".to_string()));
        assert!(v.contains(&"ｶﾞ".to_string()));
        let a = variants('a').unwrap();
        assert!(a.contains(&"ａ".to_string()) && a.contains(&"A".to_string()));
        assert!(variants('漢').is_none());
    }

    #[test]
    fn fuzzy() {
        let q: Vec<char> = fold("sv").chars().collect();
        let (s1, p1) = fuzzy_match(&q, "Save").unwrap();
        assert_eq!(p1, vec![0, 2]);
        let (s2, _) = fuzzy_match(&q, "Close Save").unwrap();
        assert!(s1 < s2);
        assert!(fuzzy_match(&q, "Open").is_none());
        let q: Vec<char> = fold("ホゾン").chars().collect();
        assert!(fuzzy_match(&q, "上書き保存 (ほぞん)").is_some());
    }
}

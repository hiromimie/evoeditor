//! 変更セットと位置の変換の性質テスト (09 §2.1)。

use evo_text::{
    Assoc, ChangeSet, Edit, Origin, Text, next_grapheme_boundary, prev_grapheme_boundary,
};
use proptest::prelude::*;

/// 日本語、結合文字、絵文字、改行の混在を含む文字列。
fn text_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just("a".to_owned()),
            Just("あ".to_owned()),
            Just("\r\n".to_owned()),
            Just("\n".to_owned()),
            Just("\r".to_owned()),
            Just("e\u{301}".to_owned()),
            Just("👨\u{200D}👩".to_owned()),
            Just("\t".to_owned()),
            Just("\u{1b}".to_owned()),
            "[a-zA-Z ]{0,3}",
        ],
        0..20,
    )
    .prop_map(|v| v.concat())
}

/// 本文の文字の境界に合わせた、重ならない置き換えの列。
fn edits_for(text: &str, raw: &[(usize, usize, String)]) -> Vec<Edit> {
    let bounds: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let mut points: Vec<(usize, usize, String)> = raw
        .iter()
        .map(|(a, b, s)| {
            let a = bounds[a % bounds.len()];
            let b = bounds[b % bounds.len()];
            (a.min(b), a.max(b), s.clone())
        })
        .collect();
    points.sort_by_key(|p| (p.0, p.1));
    let mut out = Vec::new();
    let mut last = 0;
    for (a, b, s) in points {
        if a < last {
            continue;
        }
        out.push(Edit::new(a..b, s));
        last = b.max(a + 1).min(text.len()).max(b);
        if a == b {
            last = a + 1;
        }
    }
    out
}

fn raw_edits() -> impl Strategy<Value = Vec<(usize, usize, String)>> {
    prop::collection::vec((0usize..64, 0usize..64, "[xyあ\n]{0,3}"), 0..5)
}

/// 細かく散らばった多くの直しを、組み立て直して当てても、文字列に直接当てたときと同じ。
#[test]
fn many_small_edits_rebuild_the_text() {
    for n in [999usize, 1_000, 5_000] {
        let s: String = (0..n).map(|i| format!("行{i} abc\r\n")).collect();
        let text = Text::from_str(&s);
        let (mut edits, mut want, mut last) = (Vec::new(), String::new(), 0);
        for (i, (at, _)) in s.match_indices("abc").enumerate() {
            let new = ["", "あいう", "x\ny", "abcd"][i % 4];
            edits.push(Edit::new(at..at + 3, new.to_owned()));
            want.push_str(&s[last..at]);
            want.push_str(new);
            last = at + 3;
        }
        want.push_str(&s[last..]);
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let mut t = text.clone();
        cs.apply(&mut t);
        assert_eq!(t.to_string_lossless(), want);
        assert_eq!(t.len_lines(), Text::from_str(&want).len_lines());
        cs.invert().apply(&mut t);
        assert_eq!(t.to_string_lossless(), s);
    }
}

proptest! {
    #[test]
    fn apply_then_invert_restores(s in text_strategy(), raw in raw_edits()) {
        let text = Text::from_str(&s);
        let cs = ChangeSet::from_edits(&text, Origin::User, edits_for(&s, &raw));
        let mut t = text.clone();
        cs.apply(&mut t);
        prop_assert_eq!(t.len_bytes(), cs.len_after());
        cs.invert().apply(&mut t);
        prop_assert_eq!(t.to_string_lossless(), s);
    }

    #[test]
    fn compose_equals_sequential(s in text_strategy(), r1 in raw_edits(), r2 in raw_edits()) {
        let text = Text::from_str(&s);
        let a = ChangeSet::from_edits(&text, Origin::User, edits_for(&s, &r1));
        let mut mid = text.clone();
        a.apply(&mut mid);
        let mid_s = mid.to_string_lossless();
        let b = ChangeSet::from_edits(&mid, Origin::User, edits_for(&mid_s, &r2));
        let mut seq = mid.clone();
        b.apply(&mut seq);
        let mut once = text.clone();
        a.compose(&b).apply(&mut once);
        prop_assert_eq!(once.to_string_lossless(), seq.to_string_lossless());
    }

    #[test]
    fn mapped_positions_stay_in_bounds(s in text_strategy(), raw in raw_edits(), p in 0usize..200) {
        let text = Text::from_str(&s);
        let cs = ChangeSet::from_edits(&text, Origin::User, edits_for(&s, &raw));
        let p = p.min(s.len());
        for assoc in [Assoc::Before, Assoc::After] {
            prop_assert!(cs.map_pos(p, assoc) <= cs.len_after());
        }
    }

    /// まとめて写しても、1つずつ写したときと同じ (ADR-0072)。並んだ位置と、並んでいない位置、
    /// 向き (Assoc) の混ざった列で確かめる。
    #[test]
    fn mapper_equals_map_pos(
        s in text_strategy(),
        raw in raw_edits(),
        ps in prop::collection::vec((0usize..80, any::<bool>()), 0..24),
    ) {
        let text = Text::from_str(&s);
        let cs = ChangeSet::from_edits(&text, Origin::User, edits_for(&s, &raw));
        let assoc = |b: bool| if b { Assoc::After } else { Assoc::Before };
        let ps: Vec<(usize, Assoc)> = ps.iter().map(|&(p, b)| (p.min(s.len()), assoc(b))).collect();
        let mut sorted = ps.clone();
        sorted.sort_by_key(|x| x.0);
        for list in [&ps, &sorted] {
            let mut m = cs.mapper();
            for &(p, a) in list.iter() {
                prop_assert_eq!(m.map(p, a), cs.map_pos(p, a));
            }
        }
        for a in [Assoc::Before, Assoc::After] {
            let mut all: Vec<usize> = ps.iter().map(|x| x.0).collect();
            let want: Vec<usize> = all.iter().map(|&p| cs.map_pos(p, a)).collect();
            cs.map_all(&mut all, a);
            prop_assert_eq!(all, want);
        }
    }

    #[test]
    fn grapheme_walk_roundtrip(s in text_strategy()) {
        let t = Text::from_str(&s);
        let mut fwd = vec![0];
        let mut p = 0;
        while p < t.len_bytes() {
            let n = next_grapheme_boundary(&t, p);
            prop_assert!(n > p);
            p = n;
            fwd.push(p);
        }
        let mut back = vec![t.len_bytes()];
        let mut p = t.len_bytes();
        while p > 0 {
            p = prev_grapheme_boundary(&t, p);
            back.push(p);
        }
        back.reverse();
        prop_assert_eq!(fwd, back);
    }

    #[test]
    fn position_conversions_roundtrip(s in text_strategy()) {
        let t = Text::from_str(&s);
        for (i, _) in s.char_indices() {
            prop_assert_eq!(t.char_to_byte(t.byte_to_char(i)), i);
            prop_assert_eq!(t.utf16_to_byte(t.byte_to_utf16(i)), i);
        }
    }
}

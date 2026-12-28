//! 外から来た置き換えの列を確かめて変更セットにする (言語サーバーの編集。v0.5)。

use std::ops::Range;

use evo_text::{ChangeSet, Edit, Eol, Origin, Text};

/// 新しい文字列の改行をそろえる。
pub fn with_eol(s: &str, eol: Eol) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                it.next_if_eq(&'\n');
                out.push_str(eol.as_str());
            }
            '\n' => out.push_str(eol.as_str()),
            c => out.push(c),
        }
    }
    out
}

/// 置き換えの列から変更セットを作る。範囲が本文の外、文字の境界にない、重なるときは `None`。
pub fn checked_edits(
    text: &Text,
    origin: Origin,
    edits: impl IntoIterator<Item = (Range<usize>, String)>,
) -> Option<ChangeSet> {
    let mut list: Vec<Edit> = edits.into_iter().map(|(r, s)| Edit::new(r, s)).collect();
    list.sort_by_key(|e| (e.range.start, e.range.end));
    let len = text.len_bytes();
    let mut at = 0;
    for e in &list {
        if e.range.start < at
            || e.range.start > e.range.end
            || e.range.end > len
            || !text.is_char_boundary(e.range.start)
            || !text.is_char_boundary(e.range.end)
        {
            return None;
        }
        at = e.range.end;
    }
    Some(ChangeSet::from_edits(text, origin, list))
}

/// 元の中身を確かめてから変更セットを作る (範囲、元の中身、新しい文字列)。
/// 元の中身が違えば (ファイルが変わっていれば) `None`。
pub fn checked_change<'a>(
    text: &Text,
    origin: Origin,
    edits: impl IntoIterator<Item = (Range<usize>, &'a str, &'a str)>,
) -> Option<ChangeSet> {
    let mut out = Vec::new();
    for (r, old, new) in edits {
        if r.end > text.len_bytes()
            || r.start > r.end
            || !text.is_char_boundary(r.start)
            || !text.is_char_boundary(r.end)
            || text.slice_to_string(r.clone()) != old
        {
            return None;
        }
        out.push((r, new.to_string()));
    }
    checked_edits(text, origin, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_edits() {
        let t = Text::from_str("aあb");
        assert!(checked_edits(&t, Origin::Lsp, [(0..1, "x".into())]).is_some());
        // 文字の途中
        assert!(checked_edits(&t, Origin::Lsp, [(2..3, "x".into())]).is_none());
        // 外
        assert!(checked_edits(&t, Origin::Lsp, [(5..9, "x".into())]).is_none());
        // 重なり
        assert!(checked_edits(&t, Origin::Lsp, [(0..4, "x".into()), (1..5, "y".into())]).is_none());
        // 元の中身が違う
        assert!(checked_change(&t, Origin::Lsp, [(0..1, "z", "x")]).is_none());
        let cs = checked_change(&t, Origin::Lsp, [(4..5, "b", "cd"), (0..1, "a", "")]).unwrap();
        let mut t2 = t.clone();
        cs.apply(&mut t2);
        assert_eq!(t2.slice_to_string(0..t2.len_bytes()), "あcd");
    }

    #[test]
    fn line_ends_follow_the_document() {
        assert_eq!(with_eol("a\nb\r\nc\rd", Eol::CrLf), "a\r\nb\r\nc\r\nd");
        assert_eq!(with_eol("a\r\n", Eol::Lf), "a\n");
    }
}

//! 対応する括弧 (04 §2.1.2。ADR-0088)。

use std::ops::Range as Span;

use evo_text::{Range, Selection, Text};

use crate::core::{Core, Env};
use crate::document::{Document, View};

/// 括弧の組。`<>` は比較の記号と見分けられないので入れない。
const PAIRS: &[(char, char)] = &[
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('（', '）'),
    ('［', '］'),
    ('｛', '｝'),
    ('「', '」'),
    ('『', '』'),
    ('【', '】'),
    ('〈', '〉'),
    ('《', '》'),
];

/// 描くために探す範囲 (片側)。
const DRAW_LIMIT: usize = 64 * 1024;

/// 後ろ向きに読むときの塊の大きさ。
const BLOCK: usize = 4 * 1024;

/// 位置 `at` から始まる括弧 `c` の相手の位置。片側 `limit` バイトまで探す。
fn partner(text: &Text, at: usize, c: char, limit: usize) -> Option<usize> {
    if let Some((open, close)) = PAIRS.iter().find(|p| p.0 == c) {
        let mut depth = 0usize;
        let start = at + c.len_utf8();
        let mut end = start.saturating_add(limit).min(text.len_bytes());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let mut base = start;
        for s in text.chunks(start..end) {
            for (i, x) in s.char_indices() {
                if x == *open {
                    depth += 1;
                } else if x == *close {
                    if depth == 0 {
                        return Some(base + i);
                    }
                    depth -= 1;
                }
            }
            base += s.len();
        }
        return None;
    }
    let (open, close) = PAIRS.iter().find(|p| p.1 == c)?;
    let mut depth = 0usize;
    let low = at.saturating_sub(limit);
    let mut end = at;
    while end > low {
        let mut from = end.saturating_sub(BLOCK).max(low);
        while !text.is_char_boundary(from) {
            from += 1;
        }
        if from >= end {
            return None;
        }
        let s = text.slice_to_string(from..end);
        for (i, x) in s.char_indices().rev() {
            if x == *close {
                depth += 1;
            } else if x == *open {
                if depth == 0 {
                    return Some(from + i);
                }
                depth -= 1;
            }
        }
        end = from;
    }
    None
}

fn is_bracket(c: char) -> bool {
    PAIRS.iter().any(|p| p.0 == c || p.1 == c)
}

/// カーソルの右 (なければ左) の括弧と、その相手。
fn pair_at(text: &Text, pos: usize, limit: usize) -> Option<(Span<usize>, Span<usize>)> {
    let right = text.char_at(pos).map(|c| (pos, c));
    let left = text.char_before(pos).map(|c| (pos - c.len_utf8(), c));
    [right, left]
        .into_iter()
        .flatten()
        .filter(|(_, c)| is_bracket(*c))
        .find_map(|(at, c)| {
            let to = partner(text, at, c, limit)?;
            // 組の開きと閉じは、同じバイト数
            Some((at..at + c.len_utf8(), to..to + c.len_utf8()))
        })
}

impl Core {
    /// 描くビューで示す括弧の組 (前に出ているビューで、カーソルが1つで選択がないとき)。
    pub(crate) fn shown_brackets(&self, view: &View, doc: &Document) -> Option<[Span<usize>; 2]> {
        let r = view.selection.primary();
        if !self.settings.match_brackets
            || view.id != self.active_view()
            || view.selection.ranges().len() > 1
            || !r.is_empty()
        {
            return None;
        }
        pair_at(&doc.text, r.head.min(doc.text.len_bytes()), DRAW_LIMIT).map(|(a, b)| [a, b])
    }

    /// `cursor.matching_bracket`: 対応する括弧の前へ移る。
    pub(crate) fn goto_matching_bracket(&mut self, env: &Env<'_>) {
        let text = self.cur_doc().text.clone();
        let sel = self.cur_view().selection.clone();
        let mut found = false;
        let ranges = sel
            .ranges()
            .iter()
            .map(|r| match pair_at(&text, r.head, usize::MAX) {
                Some((_, to)) => {
                    found = true;
                    Range::point(to.start)
                }
                None => *r,
            })
            .collect();
        if !found {
            self.info("notice-no-matching-bracket");
            return;
        }
        self.nav_push();
        let v = self.cur_view_mut();
        v.selection = Selection::new(ranges, sel.primary_index());
        v.sticky_col = None;
        self.main_mut().history.seal();
        self.ensure_visible(env);
        self.redraw = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str, pos: usize) -> Option<(usize, usize)> {
        pair_at(&Text::from_str(s), pos, usize::MAX).map(|(a, b)| (a.start, b.start))
    }

    #[test]
    fn pairs() {
        assert_eq!(at("f(a[1], (b))", 1), Some((1, 11)));
        assert_eq!(at("f(a[1], (b))", 12), Some((11, 1)));
        assert_eq!(at("f(a[1], (b))", 3), Some((3, 5)));
        // 右を先に見る
        assert_eq!(at("()[]", 2), Some((2, 3)));
        // 右の相手がなければ左を見る
        assert_eq!(at("())", 2), Some((1, 0)));
        assert_eq!(at("「あ『い』」", 0), Some((0, 15)));
        assert_eq!(at("(]", 0), None);
        assert_eq!(at("a < b > c", 2), None);
    }

    #[test]
    fn long_and_limited() {
        let s = format!("({})", "あ[x]あ".repeat(20_000));
        let end = s.len() - 1;
        assert_eq!(at(&s, 0), Some((0, end)));
        assert_eq!(at(&s, end), Some((end, 0)));
        let t = Text::from_str(&s);
        assert_eq!(pair_at(&t, 0, DRAW_LIMIT), None);
        assert_eq!(pair_at(&t, end, DRAW_LIMIT), None);
    }
}

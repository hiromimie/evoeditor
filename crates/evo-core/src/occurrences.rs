//! カーソルのある名前と同じ名前の強調 (04 §2.9、ADR-0103)。
//!
//! 言語サーバーは使わず、見えている行の中だけを、描くたびに探す。

use std::ops::Range;

use evo_text::Text;

use crate::core::{Core, snap};
use crate::document::{Document, View};
use crate::jobs::SyntaxSpan;
use crate::words::{is_part, start_of};

/// 名前とみなす長さの上限 (バイト)。
const NAME_MAX: usize = 400;
/// 1つの表示行で探す長さ。画面の外まで続く長い行を、すべてはなぞらない。
const ROW_MAX: usize = 64 * 1024;

/// `pos` の後ろの、名前の終わり。
fn end_of(text: &Text, pos: usize) -> usize {
    let mut p = pos;
    while let Some(c) = text.char_at(p).filter(|c| is_part(*c)) {
        p += c.len_utf8();
        if p - pos > NAME_MAX {
            break;
        }
    }
    p
}

/// 名前ではないもの (予約語、文字列、コメント) の色が付いている位置か。
fn is_excluded(spans: &[SyntaxSpan], pos: usize) -> bool {
    let i = spans.partition_point(|s| s.range.end <= pos);
    spans
        .get(i)
        .filter(|s| s.range.start <= pos)
        .is_some_and(|s| {
            let kind = s.name.split('.').next().unwrap_or_default();
            matches!(kind, "keyword" | "string" | "comment")
        })
}

/// カーソルの所 (右か左) の名前。
fn name_at(text: &Text, spans: &[SyntaxSpan], pos: usize) -> Option<String> {
    name_range(text, spans, pos, false).map(|r| text.slice_to_string(r))
}

/// `pos` の所 (右か左) の名前の範囲。予約語、文字列、コメントの色が付いた所と、数は除く。
/// `dashes` なら `-` でつながる部分も含める (`Get-Item` など)。`$a-$b` のような式があるので、
/// `$` の付いた名前には `-` を含めない。
pub fn name_range(
    text: &Text,
    spans: &[SyntaxSpan],
    pos: usize,
    dashes: bool,
) -> Option<Range<usize>> {
    let (mut start, mut end) = (start_of(text, pos), end_of(text, pos));
    if start == end || is_excluded(spans, start) {
        return None;
    }
    if dashes {
        let (mut s, mut e) = (start, end);
        while e - s <= NAME_MAX && text.char_before(s) == Some('-') {
            let p = start_of(text, s - 1);
            if p == s - 1 {
                break;
            }
            s = p;
        }
        while e - s <= NAME_MAX && text.char_at(e) == Some('-') {
            let p = end_of(text, e + 1);
            if p == e + 1 {
                break;
            }
            e = p;
        }
        if text.char_before(s) != Some('$') {
            (start, end) = (s, e);
        }
    }
    if end - start > NAME_MAX {
        return None;
    }
    // 数は名前ではない
    (!text.char_at(start)?.is_numeric()).then_some(start..end)
}

/// 表示行の範囲 `row` に重なる、同じ名前の範囲 (前から順)。折り返しの境目にかかるものも見つける。
pub(crate) fn in_row(
    text: &Text,
    spans: &[SyntaxSpan],
    name: &str,
    row: Range<usize>,
) -> Vec<Range<usize>> {
    let from = start_of(text, row.start);
    let to = snap(text, row.end.min(row.start.saturating_add(ROW_MAX))).max(row.start);
    let to = end_of(text, to);
    let s = text.slice_to_string(from..to);
    s.match_indices(name)
        .filter(|(i, _)| {
            let before = s[..*i].chars().next_back();
            let after = s[i + name.len()..].chars().next();
            !before.is_some_and(is_part) && !after.is_some_and(is_part)
        })
        .map(|(i, _)| from + i..from + i + name.len())
        .filter(|r| r.end > row.start && r.start < row.end && !is_excluded(spans, r.start))
        .collect()
}

impl Core {
    /// 描くビューで示す名前。前に出ているビューで、カーソルが1つで選択がなく、検索の一致を
    /// 示していないとき。
    pub(crate) fn shown_name(&self, view: &View, doc: &Document) -> Option<String> {
        let r = view.selection.primary();
        if !self.settings.highlight_word
            || view.id != self.active_view()
            || view.selection.ranges().len() > 1
            || !r.is_empty()
            || view.preedit.is_some()
            || view.search_highlight && doc.matches.as_ref().is_some_and(|m| !m.1.ranges.is_empty())
            || doc.is_list()
            || doc.is_diff()
        {
            return None;
        }
        let pos = r.head.min(doc.text.len_bytes());
        name_at(&doc.text, &doc.syntax.spans, pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(s: &str, pos: usize, row: Range<usize>) -> Vec<Range<usize>> {
        let t = Text::from_str(s);
        name_at(&t, &[], pos).map_or(Vec::new(), |n| in_row(&t, &[], &n, row))
    }

    #[test]
    fn names_with_dashes() {
        let t = Text::from_str("Get-Item -Path $a-$b x-y- $foo-bar --long");
        let at = |pos, dashes| name_range(&t, &[], pos, dashes).map(|r| t.slice_to_string(r));
        assert_eq!(at(0, false).as_deref(), Some("Get"));
        assert_eq!(at(0, true).as_deref(), Some("Get-Item"));
        assert_eq!(at(5, true).as_deref(), Some("Get-Item"));
        assert_eq!(at(11, true).as_deref(), Some("Path"));
        assert_eq!(at(16, true).as_deref(), Some("a"));
        assert_eq!(at(19, true).as_deref(), Some("b"));
        assert_eq!(at(21, true).as_deref(), Some("x-y"));
        assert_eq!(at(28, true).as_deref(), Some("foo"));
        assert_eq!(at(37, true).as_deref(), Some("long"));
    }

    #[test]
    fn whole_names_only() {
        let s = "id = id2 + id; Id(id)";
        let all = 0..s.len();
        assert_eq!(found(s, 0, all.clone()), [0..2, 11..13, 18..20]);
        // 名前の後ろのカーソルも同じ
        assert_eq!(found(s, 13, all.clone()).len(), 3);
        assert!(found(s, 4, all).is_empty(), "空白と記号の間");
        assert!(found("10 + 10", 0, 0..7).is_empty(), "数");
        assert!(found("日本語と日本語", 3, 0..21).is_empty(), "日本語の文");
        // 日本語にはさまれた名前
        assert_eq!(found("値xは値x", 3, 0..11), [3..4, 10..11]);
    }

    #[test]
    fn rows_may_cut_a_name() {
        let s = "count count count";
        assert_eq!(found(s, 0, 8..12), vec![6..11]);
        assert_eq!(found(s, 0, 0..8), [0..5, 6..11]);
        assert_eq!(found(s, 0, 11..12), [] as [Range<usize>; 0]);
        // 長い行は、見えている分だけ
        let long = "ab ".repeat(100_000);
        let n = found(&long, 0, 0..long.len()).len();
        assert!(n * 3 <= ROW_MAX + 3 && n > 0, "{n}");
    }

    #[test]
    fn keywords_strings_and_comments_are_left_out() {
        let t = Text::from_str("a \"a\" a // a");
        let span = |range: Range<usize>, name: &str| SyntaxSpan {
            range,
            name: name.into(),
        };
        let spans = [span(2..5, "string"), span(8..12, "comment.doc")];
        assert_eq!(in_row(&t, &spans, "a", 0..12), [0..1, 6..7]);
        assert_eq!(name_at(&t, &spans, 11), None);
        assert_eq!(name_at(&t, &[span(0..1, "keyword.control")], 0), None);
        assert_eq!(
            name_at(&t, &[span(0..1, "function")], 0).as_deref(),
            Some("a")
        );
    }
}

//! 行単位の差分 (04 §3 の再読み込み、§7.1)。evo-diff を切り出すまでの置き場所 (02 §1.2)。

use std::ops::Range;

use evo_text::{ChangeSet, ChangeSetBuilder, LineToken, Origin, Text};
use imara_diff::{Algorithm, Diff, InternedInput, TokenSource};

/// 行の範囲の組。`before` は前の本文の行、`after` は後の本文の行 (どちらも 0 から、終わりを含まない)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineHunk {
    /// 前の本文の行
    pub before: Range<usize>,
    /// 後の本文の行
    pub after: Range<usize>,
}

struct Lines<'a>(&'a Text);

impl<'a> TokenSource for Lines<'a> {
    type Token = LineToken<'a>;
    type Tokenizer = Box<dyn Iterator<Item = LineToken<'a>> + 'a>;

    fn tokenize(&self) -> Self::Tokenizer {
        Box::new(self.0.line_tokens())
    }

    fn estimate_tokens(&self) -> u32 {
        u32::try_from(self.0.len_lines()).unwrap_or(u32::MAX)
    }
}

/// 2つの本文の行単位の差分 (改行の違いも差分として数える)。
pub fn diff_lines(before: &Text, after: &Text) -> Vec<LineHunk> {
    let input = InternedInput::new(Lines(before), Lines(after));
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    diff.hunks()
        .map(|h| LineHunk {
            before: h.before.start as usize..h.before.end as usize,
            after: h.after.start as usize..h.after.end as usize,
        })
        .collect()
}

/// 差分から、`before` を `after` に変える変更セットを作る (触っていない行は残す。ADR-0040)。
pub fn changeset_from_hunks(
    before: &Text,
    after: &Text,
    hunks: &[LineHunk],
    origin: Origin,
) -> ChangeSet {
    let mut b = ChangeSetBuilder::new(origin);
    let mut pos = 0;
    for h in hunks {
        let start = before.line_start(h.before.start);
        let end = before.line_start(h.before.end);
        b.retain(start - pos);
        if end > start {
            b.delete(before.slice_to_string(start..end));
        }
        let a_start = after.line_start(h.after.start);
        let a_end = after.line_start(h.after.end);
        if a_end > a_start {
            b.insert(after.slice_to_string(a_start..a_end));
        }
        pos = end;
    }
    b.retain(before.len_bytes() - pos);
    b.finish()
}

/// 行の種類 (差分の表示に使う)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// 同じ
    Same,
    /// 前にだけある
    Removed,
    /// 後にだけある
    Added,
}

/// 差分の表示: 2つの本文を行ごとに並べた本文と、各行の種類。
#[derive(Debug, Clone)]
pub struct DiffView {
    /// 並べた本文 (削除した行と追加した行を、その位置に並べる)
    pub text: Text,
    /// 各行の種類
    pub kinds: Vec<LineKind>,
    /// 前の本文での行番号 (1 から。削除と同じ行)、後の本文での行番号 (追加と同じ行)
    pub numbers: Vec<(Option<usize>, Option<usize>)>,
    /// 追加した行の数
    pub added: usize,
    /// 削除した行の数
    pub removed: usize,
}

/// 差分の表示を作る。
pub fn build_view(before: &Text, after: &Text) -> DiffView {
    let hunks = diff_lines(before, after);
    let mut out = String::new();
    let mut kinds = Vec::new();
    let mut numbers = Vec::new();
    let (mut added, mut removed) = (0, 0);
    let mut push = |text: &Text,
                    line: usize,
                    kind: LineKind,
                    num: (Option<usize>, Option<usize>),
                    out: &mut String| {
        let s = text.slice_to_string(text.line_start(line)..text.line_end_with_eol(line));
        out.push_str(&s);
        if !(s.ends_with('\n') || s.ends_with('\r')) {
            out.push('\n');
        }
        kinds.push(kind);
        numbers.push(num);
    };
    let (mut ia, mut ib) = (0usize, 0usize);
    let total_after = after.line_tokens().count();
    for h in &hunks {
        while ib < h.after.start {
            push(
                after,
                ib,
                LineKind::Same,
                (Some(ia + 1), Some(ib + 1)),
                &mut out,
            );
            ia += 1;
            ib += 1;
        }
        for l in h.before.clone() {
            push(before, l, LineKind::Removed, (Some(l + 1), None), &mut out);
            removed += 1;
        }
        for l in h.after.clone() {
            push(after, l, LineKind::Added, (None, Some(l + 1)), &mut out);
            added += 1;
        }
        ia = h.before.end;
        ib = h.after.end;
    }
    while ib < total_after {
        push(
            after,
            ib,
            LineKind::Same,
            (Some(ia + 1), Some(ib + 1)),
            &mut out,
        );
        ia += 1;
        ib += 1;
    }
    // 最後に付けた改行の後ろの空の行は、行として数えない
    DiffView {
        text: Text::from_str(&out),
        kinds,
        numbers,
        added,
        removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_changeset() {
        let a = Text::from_str("a\r\nb\r\nc\r\nd\r\n");
        let b = Text::from_str("a\r\nB\r\nc\r\nd\r\ne");
        let hunks = diff_lines(&a, &b);
        assert_eq!(hunks.len(), 2);
        let cs = changeset_from_hunks(&a, &b, &hunks, Origin::External);
        let mut t = a.clone();
        cs.apply(&mut t);
        assert_eq!(t.to_string_lossless(), b.to_string_lossless());
        // 触っていない行は残る
        assert_eq!(cs.map_pos(0, evo_text::Assoc::After), 0);
        assert_eq!(cs.map_pos(6, evo_text::Assoc::After), 6);
    }

    #[test]
    fn eol_change_is_a_diff() {
        let a = Text::from_str("a\nb\n");
        let b = Text::from_str("a\r\nb\n");
        let hunks = diff_lines(&a, &b);
        assert_eq!(
            hunks,
            vec![LineHunk {
                before: 0..1,
                after: 0..1
            }]
        );
    }

    #[test]
    fn view() {
        let a = Text::from_str("x\ny\nz\n");
        let b = Text::from_str("x\nY\nz\nw");
        let v = build_view(&a, &b);
        assert_eq!(v.text.to_string_lossless(), "x\ny\nY\nz\nw\n");
        assert_eq!(
            v.kinds,
            vec![
                LineKind::Same,
                LineKind::Removed,
                LineKind::Added,
                LineKind::Same,
                LineKind::Added
            ]
        );
        assert_eq!((v.added, v.removed), (2, 1));
        assert_eq!(v.numbers[3], (Some(3), Some(3)));
    }
}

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

/// 行の空白の違い (行末の空白と改行、空白の数、タブと空白) をそろえた形 (v0.6.1。04 §10.7.8)。
pub fn normalize_whitespace(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut space = false;
    for c in line.trim_end_matches(['\r', '\n']).trim_end().chars() {
        if c == ' ' || c == '\t' {
            space = true;
            continue;
        }
        if space {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// 行の空白の違いを無視した行単位の差分 (v0.6.1)。行の数と番号は元の本文と同じ。
pub fn diff_lines_ignoring_whitespace(before: &Text, after: &Text) -> Vec<LineHunk> {
    struct Norm<'a>(&'a [String]);
    impl<'a> TokenSource for Norm<'a> {
        type Token = &'a str;
        type Tokenizer = Box<dyn Iterator<Item = &'a str> + 'a>;
        fn tokenize(&self) -> Self::Tokenizer {
            Box::new(self.0.iter().map(String::as_str))
        }
        fn estimate_tokens(&self) -> u32 {
            u32::try_from(self.0.len()).unwrap_or(u32::MAX)
        }
    }
    let norm = |t: &Text| -> Vec<String> {
        t.line_tokens()
            .map(|l| normalize_whitespace(&l.to_string_lossless()))
            .collect()
    };
    let (a, b) = (norm(before), norm(after));
    let input = InternedInput::new(Norm(&a), Norm(&b));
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
/// 行内の差分を計算する行の長さの上限 (バイト。NFR-205 のとても長い行では出さない)。
pub const INLINE_MAX: usize = 10_000;

/// 2つの文字列を書記素単位で比べ、それぞれの変わった範囲 (バイト) を返す (FR-503)。
pub fn inline_diff(before: &str, after: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    struct Graphemes<'a>(Vec<&'a str>);
    impl<'a> TokenSource for Graphemes<'a> {
        type Token = &'a str;
        type Tokenizer = std::vec::IntoIter<&'a str>;
        fn tokenize(&self) -> Self::Tokenizer {
            self.0.clone().into_iter()
        }
        fn estimate_tokens(&self) -> u32 {
            u32::try_from(self.0.len()).unwrap_or(u32::MAX)
        }
    }
    if before.len() > INLINE_MAX || after.len() > INLINE_MAX {
        return (Vec::new(), Vec::new());
    }
    let gb = evo_text::grapheme_indices(before);
    let ga = evo_text::grapheme_indices(after);
    let input = InternedInput::new(
        Graphemes(gb.iter().map(|g| g.1).collect()),
        Graphemes(ga.iter().map(|g| g.1).collect()),
    );
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    let bytes = |g: &[(usize, &str)], total: usize, r: Range<u32>| {
        let at = |i: u32| g.get(i as usize).map_or(total, |x| x.0);
        at(r.start)..at(r.end)
    };
    let mut rb = Vec::new();
    let mut ra = Vec::new();
    for h in diff.hunks() {
        if !h.before.is_empty() {
            rb.push(bytes(&gb, before.len(), h.before));
        }
        if !h.after.is_empty() {
            ra.push(bytes(&ga, after.len(), h.after));
        }
    }
    (rb, ra)
}

/// 左右並びの行 (左に出す行、右に出す行。行は差分の一時ビューの行の番号)。
/// 同じ行は両方に、削除は左、追加は右に置き、ハンクの中では削除と追加を順に組にする。
pub fn align(kinds: &[LineKind]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut rows = Vec::new();
    let mut i = 0;
    while i < kinds.len() {
        if kinds[i] == LineKind::Same {
            rows.push((Some(i), Some(i)));
            i += 1;
            continue;
        }
        let start = i;
        while i < kinds.len() && kinds[i] != LineKind::Same {
            i += 1;
        }
        let removed: Vec<usize> = (start..i)
            .filter(|&l| kinds[l] == LineKind::Removed)
            .collect();
        let added: Vec<usize> = (start..i)
            .filter(|&l| kinds[l] == LineKind::Added)
            .collect();
        for k in 0..removed.len().max(added.len()) {
            rows.push((removed.get(k).copied(), added.get(k).copied()));
        }
    }
    rows
}

/// `line` を含むハンク (同じでない行が続く範囲)。
pub fn hunk_at(kinds: &[LineKind], line: usize) -> Option<Range<usize>> {
    if kinds.get(line).is_none_or(|k| *k == LineKind::Same) {
        return None;
    }
    let mut s = line;
    while s > 0 && kinds[s - 1] != LineKind::Same {
        s -= 1;
    }
    let mut e = line;
    while e < kinds.len() && kinds[e] != LineKind::Same {
        e += 1;
    }
    Some(s..e)
}

/// ハンクの始まりの行の列。
pub fn hunk_starts(kinds: &[LineKind]) -> Vec<usize> {
    (0..kinds.len())
        .filter(|&i| kinds[i] != LineKind::Same && (i == 0 || kinds[i - 1] == LineKind::Same))
        .collect()
}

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
    /// 行ごとの行内の差分 (行の始まりからのバイト範囲。FR-503)
    pub inline: Vec<Vec<Range<usize>>>,
}

/// 差分の表示を作る。
pub fn build_view(before: &Text, after: &Text) -> DiffView {
    build_view_from(before, after, &diff_lines(before, after))
}

/// 空白の違いを無視した差分の表示を作る (v0.6.1)。同じとみなした行は後の本文の形で出す。
pub fn build_view_ignoring_whitespace(before: &Text, after: &Text) -> DiffView {
    build_view_from(
        before,
        after,
        &diff_lines_ignoring_whitespace(before, after),
    )
}

fn build_view_from(before: &Text, after: &Text, hunks: &[LineHunk]) -> DiffView {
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
    for h in hunks {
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
    let text = Text::from_str(&out);
    // 行内の差分: ハンクの中の削除と追加を順に組にして比べる
    let mut inline = vec![Vec::new(); kinds.len()];
    let content = |l: usize| text.slice_to_string(text.line_start(l)..text.line_end(l));
    for (left, right) in align(&kinds) {
        if let (Some(l), Some(r)) = (left, right)
            && l != r
        {
            let (rb, ra) = inline_diff(&content(l), &content(r));
            inline[l] = rb;
            inline[r] = ra;
        }
    }
    DiffView {
        text,
        kinds,
        numbers,
        added,
        removed,
        inline,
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
    fn ignoring_whitespace() {
        assert_eq!(normalize_whitespace("  a\t\tb  \r\n"), " a b");
        assert_eq!(normalize_whitespace("a b"), "a b");
        assert_eq!(normalize_whitespace("   \n"), "");
        let a = Text::from_str("fn a() {\r\n    x;\r\n}\r\n");
        let b = Text::from_str("fn a() {\n\tx;  \n}\ny\n");
        let v = build_view_ignoring_whitespace(&a, &b);
        assert_eq!(v.added, 1);
        assert_eq!(v.removed, 0);
        // 同じとみなした行は後の本文の形
        assert_eq!(
            v.text
                .slice_to_string(v.text.line_start(1)..v.text.line_end(1)),
            "\tx;  "
        );
        assert_eq!(build_view(&a, &b).removed, 3);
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
        assert_eq!(v.inline[1], vec![0..1]);
        assert_eq!(v.inline[2], vec![0..1]);
        assert_eq!(
            align(&v.kinds),
            vec![
                (Some(0), Some(0)),
                (Some(1), Some(2)),
                (Some(3), Some(3)),
                (None, Some(4))
            ]
        );
        assert_eq!(hunk_at(&v.kinds, 2), Some(1..3));
        assert_eq!(hunk_starts(&v.kinds), vec![1, 4]);
    }

    #[test]
    fn inline_is_per_grapheme() {
        let (b, a) = inline_diff("日本語の文", "日本人の文");
        assert_eq!(b, vec![6..9]);
        assert_eq!(a, vec![6..9]);
    }
}

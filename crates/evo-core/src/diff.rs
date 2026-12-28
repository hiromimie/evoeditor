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

/// 本文の行の範囲。
struct Lines<'a>(&'a Text, Range<usize>);

impl<'a> TokenSource for Lines<'a> {
    type Token = LineToken<'a>;
    type Tokenizer = Box<dyn Iterator<Item = LineToken<'a>> + 'a>;

    fn tokenize(&self) -> Self::Tokenizer {
        Box::new(self.0.line_tokens_in(self.1.clone()))
    }

    fn estimate_tokens(&self) -> u32 {
        u32::try_from(self.1.len()).unwrap_or(u32::MAX)
    }
}

/// 比べる行が両方ともこれより多いと、変わった所の数だけ全体を読み直す Histogram は使わない。
const HISTOGRAM_MAX: usize = 20_000;

/// 行の番号の列を比べる。
fn diff_tokens<T: std::hash::Hash + Eq>(input: &InternedInput<T>) -> Vec<LineHunk> {
    let algorithm = if input.before.len().min(input.after.len()) > HISTOGRAM_MAX {
        Algorithm::Myers
    } else {
        Algorithm::Histogram
    };
    let mut diff = Diff::compute(algorithm, input);
    diff.postprocess_no_heuristic(input);
    diff.hunks()
        .map(|h| LineHunk {
            before: h.before.start as usize..h.before.end as usize,
            after: h.after.start as usize..h.after.end as usize,
        })
        .collect()
}

/// 2つの本文の行単位の差分 (改行の違いも差分として数える)。
///
/// 前と後ろの同じ部分は、行の表を作らずにバイトのまま比べて外す。大きいファイルの一部だけが
/// 違うとき (読み直し、差分のビュー) に、速さもメモリも変わった所の分だけで済む。
pub fn diff_lines(before: &Text, after: &Text) -> Vec<LineHunk> {
    let (head, tail) = before.common_lines(after);
    let (n, m) = (before.count_line_tokens(), after.count_line_tokens());
    let (b, a) = (head..n - tail.min(n), head..m - tail.min(m));
    let mut hunks = diff_tokens(&InternedInput::new(Lines(before, b), Lines(after, a)));
    for h in &mut hunks {
        h.before = h.before.start + head..h.before.end + head;
        h.after = h.after.start + head..h.after.end + head;
    }
    // 最後の変更は、外した後ろの部分へも下げられるだけ下げる (後処理と同じ向き)
    if let Some(h) = hunks.last_mut() {
        let (text, end, moving) = match (h.before.is_empty(), h.after.is_empty()) {
            (true, false) => (after, m, &h.after),
            (false, true) => (before, n, &h.before),
            _ => return hunks,
        };
        let r = moving.clone();
        let k = (0..end - r.end)
            .take_while(|k| text.same_line(r.start + k, r.end + k))
            .count();
        h.before = h.before.start + k..h.before.end + k;
        h.after = h.after.start + k..h.after.end + k;
    }
    hunks
}

/// 行の空白の違い (行末の空白と改行、行の頭の字下げ、空白の数、タブと空白) をそろえた形 (v0.6.1。04 §10.7.8)。
/// 字下げは、あるかないかも区別しない (ADR-0105)。
pub fn normalize_whitespace(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut space = false;
    for c in line.trim_end_matches(['\r', '\n']).trim_end().chars() {
        if c == ' ' || c == '\t' {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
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
    diff_tokens(&InternedInput::new(Norm(&a), Norm(&b)))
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

/// 行内の差分で比べる単位の始まりと中身。書記素ごとに分け、英数字と `_` の続きは1つにまとめる。
///
/// 英数字を1文字ずつ比べると、別の名前の中でたまたま同じ文字が残り、示す所が細切れになるため (ADR-0104)。
fn inline_units(s: &str) -> Vec<(usize, &str)> {
    let mut out: Vec<(usize, &str)> = Vec::new();
    let mut in_word = false;
    for (at, g) in evo_text::grapheme_indices(s) {
        let word = g
            .chars()
            .next()
            .is_some_and(|c| evo_text::word_class(c) == evo_text::WordClass::Word);
        match out.last_mut() {
            Some((start, unit)) if in_word && word => *unit = &s[*start..at + g.len()],
            _ => out.push((at, g)),
        }
        in_word = word;
    }
    out
}

/// 2つの文字列を書記素単位 (英数字は単語単位) で比べ、それぞれの変わった範囲 (バイト) を返す (FR-503)。
pub fn inline_diff(before: &str, after: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    struct Units<'a>(Vec<&'a str>);
    impl<'a> TokenSource for Units<'a> {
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
    let gb = inline_units(before);
    let ga = inline_units(after);
    let input = InternedInput::new(
        Units(gb.iter().map(|g| g.1).collect()),
        Units(ga.iter().map(|g| g.1).collect()),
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

/// 差分のビューの1行: 種類と、元の本文での行番号 (1 から。ない側は 0)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffLine {
    /// 種類
    pub kind: LineKind,
    before: u32,
    after: u32,
}

impl DiffLine {
    /// 作る (行番号は 1 から)。
    fn new(kind: LineKind, before: Option<usize>, after: Option<usize>) -> Self {
        let n = |x: Option<usize>| x.map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX));
        Self {
            kind,
            before: n(before),
            after: n(after),
        }
    }

    /// 前の本文での行番号 (1 から。削除と同じ行)、後の本文での行番号 (追加と同じ行)。
    pub fn numbers(&self) -> (Option<usize>, Option<usize>) {
        let n = |x: u32| (x > 0).then_some(x as usize);
        (n(self.before), n(self.after))
    }
}

/// 左右並びの1行 (左に出す行、右に出す行。行は差分の一時ビューの行の番号)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair(u32, u32);

impl Pair {
    const NONE: u32 = u32::MAX;

    /// 左と右。
    pub fn get(self) -> (Option<usize>, Option<usize>) {
        let f = |x: u32| (x != Self::NONE).then_some(x as usize);
        (f(self.0), f(self.1))
    }
}

/// 左右並びの行と、差分の一時ビューの行から左右並びの行への対応。
/// 同じ行は両方に、削除は左、追加は右に置き、ハンクの中では削除と追加を順に組にする。
pub fn align(lines: &[DiffLine]) -> (Vec<Pair>, Vec<u32>) {
    let mut rows = Vec::with_capacity(lines.len());
    let mut row_of = vec![0u32; lines.len()];
    let mut i = 0;
    while i < lines.len() {
        if lines[i].kind == LineKind::Same {
            row_of[i] = rows.len() as u32;
            rows.push(Pair(i as u32, i as u32));
            i += 1;
            continue;
        }
        let start = i;
        while i < lines.len() && lines[i].kind != LineKind::Same {
            i += 1;
        }
        let first = rows.len();
        let (mut l, mut r) = (first, first);
        for (k, line) in lines.iter().enumerate().take(i).skip(start) {
            let removed = line.kind == LineKind::Removed;
            let at = if removed { &mut l } else { &mut r };
            if *at == rows.len() {
                rows.push(Pair(Pair::NONE, Pair::NONE));
            }
            if removed {
                rows[*at].0 = k as u32;
            } else {
                rows[*at].1 = k as u32;
            }
            row_of[k] = *at as u32;
            *at += 1;
        }
    }
    (rows, row_of)
}

/// `line` を含むハンク (同じでない行が続く範囲)。
pub fn hunk_at(kinds: &[DiffLine], line: usize) -> Option<Range<usize>> {
    if kinds.get(line).is_none_or(|k| k.kind == LineKind::Same) {
        return None;
    }
    let mut s = line;
    while s > 0 && kinds[s - 1].kind != LineKind::Same {
        s -= 1;
    }
    let mut e = line;
    while e < kinds.len() && kinds[e].kind != LineKind::Same {
        e += 1;
    }
    Some(s..e)
}

/// ハンクの始まりの行の列。
pub fn hunk_starts(kinds: &[DiffLine]) -> Vec<usize> {
    (0..kinds.len())
        .filter(|&i| {
            kinds[i].kind != LineKind::Same && (i == 0 || kinds[i - 1].kind == LineKind::Same)
        })
        .collect()
}

/// 行内の差分。ある行だけを持つ。
pub type Inline = std::collections::BTreeMap<usize, Vec<Range<usize>>>;

#[derive(Debug, Clone)]
pub struct DiffView {
    /// 並べた本文 (削除した行と追加した行を、その位置に並べる)
    pub text: Text,
    /// 各行の種類と行番号
    pub lines: Vec<DiffLine>,
    /// 追加した行の数
    pub added: usize,
    /// 削除した行の数
    pub removed: usize,
    /// 行内の差分のある行と、その範囲 (行の始まりからのバイト。FR-503)
    pub inline: Inline,
}

/// 差分の表示を作る。
pub fn build_view(before: &Text, after: &Text) -> DiffView {
    build_view_from(before, after, &diff_lines(before, after))
}

/// 差分の表示と、`after` と同じ部分を `after` と共有する `before` を作る。別に読んだ本文と比べる
/// ときに使う (同じ部分を2つ持たない)。
pub fn build_view_sharing(before: Text, after: &Text) -> (DiffView, Text) {
    let hunks = diff_lines(&before, after);
    let view = build_view_from(&before, after, &hunks);
    let mut left = after.clone();
    for h in hunks.iter().rev() {
        let at = after.line_start(h.after.start);
        left.remove(at..after.line_start(h.after.end));
        let old = before.line_start(h.before.start)..before.line_start(h.before.end);
        left.insert(at, &before.slice_to_string(old));
    }
    (view, left)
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
    // 後の本文に、削除した行を挟む。変わっていない部分は後の本文と共有する
    let mut text = after.clone();
    let ends_with_eol = |t: &Text| t.is_empty() || t.ends_with_eol();
    if !ends_with_eol(after) {
        text.insert(text.len_bytes(), "\n");
    }
    let total_after = after.count_line_tokens();
    let end = text.len_bytes();
    for h in hunks.iter().rev().filter(|h| !h.before.is_empty()) {
        let r = before.line_start(h.before.start)..before.line_start(h.before.end);
        let mut s = before.slice_to_string(r);
        if !(s.ends_with('\n') || s.ends_with('\r')) {
            s.push('\n');
        }
        let at = if h.after.start >= total_after {
            end
        } else {
            after.line_start(h.after.start)
        };
        text.insert(at, &s);
    }
    let removed: usize = hunks.iter().map(|h| h.before.len()).sum();
    let added: usize = hunks.iter().map(|h| h.after.len()).sum();
    let mut lines = Vec::with_capacity(total_after + removed);
    let mut inline = Inline::new();
    let content = |t: &Text, l: usize| t.slice_to_string(t.line_start(l)..t.line_end(l));
    let same = |lines: &mut Vec<DiffLine>, ia: usize, r: Range<usize>| {
        let first = r.start;
        lines.extend(
            r.map(|ib| DiffLine::new(LineKind::Same, Some(ia + ib - first + 1), Some(ib + 1))),
        );
    };
    let (mut ia, mut ib) = (0usize, 0usize);
    for h in hunks {
        same(&mut lines, ia, ib..h.after.start);
        let at = lines.len();
        for l in h.before.clone() {
            lines.push(DiffLine::new(LineKind::Removed, Some(l + 1), None));
        }
        for l in h.after.clone() {
            lines.push(DiffLine::new(LineKind::Added, None, Some(l + 1)));
        }
        // 行内の差分: 削除と追加を順に組にして比べる
        for (k, (l, r)) in h.before.clone().zip(h.after.clone()).enumerate() {
            let (rb, ra) = inline_diff(&content(before, l), &content(after, r));
            for (line, ranges) in [(at + k, rb), (at + h.before.len() + k, ra)] {
                if !ranges.is_empty() {
                    inline.insert(line, ranges);
                }
            }
        }
        (ia, ib) = (h.before.end, h.after.end);
    }
    same(&mut lines, ia, ib..total_after);
    DiffView {
        text,
        lines,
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
        assert_eq!(normalize_whitespace("  a\t\tb  \r\n"), "a b");
        assert_eq!(normalize_whitespace("\ta b"), normalize_whitespace("a b"));
        assert_ne!(normalize_whitespace("ab"), normalize_whitespace("a b"));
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
            v.lines.iter().map(|l| l.kind).collect::<Vec<_>>(),
            vec![
                LineKind::Same,
                LineKind::Removed,
                LineKind::Added,
                LineKind::Same,
                LineKind::Added
            ]
        );
        assert_eq!((v.added, v.removed), (2, 1));
        assert_eq!(v.lines[3].numbers(), (Some(3), Some(3)));
        assert_eq!(v.inline[&1], vec![0..1]);
        assert_eq!(v.inline[&2], vec![0..1]);
        assert_eq!(
            align(&v.lines)
                .0
                .iter()
                .map(|p| p.get())
                .collect::<Vec<_>>(),
            vec![
                (Some(0), Some(0)),
                (Some(1), Some(2)),
                (Some(3), Some(3)),
                (None, Some(4))
            ]
        );
        assert_eq!(align(&v.lines).1, vec![0, 1, 1, 2, 3]);
        assert_eq!(hunk_at(&v.lines, 2), Some(1..3));
        assert_eq!(hunk_starts(&v.lines), vec![1, 4]);
    }

    /// 前と後ろの同じ部分を先に外しても、全体を比べたときと同じ大きさの差分になる。
    #[test]
    fn trimming_does_not_change_the_result() {
        fn whole(before: &Text, after: &Text) -> Vec<LineHunk> {
            let lines = |t| Lines(t, 0..t.count_line_tokens());
            let input = InternedInput::new(lines(before), lines(after));
            let mut diff = Diff::compute(Algorithm::Histogram, &input);
            diff.postprocess_no_heuristic(&input);
            diff.hunks()
                .map(|h| LineHunk {
                    before: h.before.start as usize..h.before.end as usize,
                    after: h.after.start as usize..h.after.end as usize,
                })
                .collect()
        }
        let mut seed = 1u64;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..5_000 {
            let mut make = || -> String {
                let n = next(9);
                (0..n)
                    .map(|_| ["a", "b", "\n", "\r\n", "\r", "a\n", "b\n", "\n\n"][next(8) as usize])
                    .collect()
            };
            let (a, b) = (Text::from_str(&make()), Text::from_str(&make()));
            let (got, want) = (diff_lines(&a, &b), whole(&a, &b));
            // 同じ行が並ぶ所では、変わった所の置き場所が違うことがある。変わった行の数は同じ
            let count = |h: &[LineHunk]| {
                h.iter()
                    .fold((0, 0), |n, h| (n.0 + h.before.len(), n.1 + h.after.len()))
            };
            assert_eq!(count(&got), count(&want), "{a:?} {b:?}");
            let mut t = a.clone();
            changeset_from_hunks(&a, &b, &got, Origin::External).apply(&mut t);
            assert_eq!(t.to_string_lossless(), b.to_string_lossless());
            let (v, left) = build_view_sharing(a.clone(), &b);
            assert_eq!(left.to_string_lossless(), a.to_string_lossless());
            // CR だけの行の後ろに LF だけの行が並ぶと、つながって1行になる (前からの決まり)
            let cr = |t: &Text| t.to_string_lossless().replace("\r\n", "").contains('\r');
            if !cr(&a) && !cr(&b) {
                assert_eq!(v.lines.len(), v.text.count_line_tokens());
            }
        }
    }

    /// 大きな本文でも、変わった所だけが差分になり、当てると右になる。
    #[test]
    fn large_texts_show_only_what_changed() {
        let n = 3 * HISTOGRAM_MAX;
        let line = |i: usize| match i % 5 {
            0 => "}\n".to_owned(),
            1 => "\n".to_owned(),
            _ => format!("line {i}\n"),
        };
        let a: String = (0..n).map(line).collect();
        let b: String = (0..n)
            .map(|i| match i % 1_000 {
                7 => format!("changed {i}\n"),
                502 => String::new(),
                804 => format!("{}new {i}\n", line(i)),
                _ => line(i),
            })
            .collect();
        let (a, b) = (Text::from_str(&a), Text::from_str(&b));
        let hunks = diff_lines(&a, &b);
        assert_eq!(hunks.len(), 3 * n / 1_000);
        let mut t = a.clone();
        changeset_from_hunks(&a, &b, &hunks, Origin::External).apply(&mut t);
        assert_eq!(t.to_string_lossless(), b.to_string_lossless());
    }

    #[test]
    fn inline_is_per_grapheme() {
        let (b, a) = inline_diff("日本語の文", "日本人の文");
        assert_eq!(b, vec![6..9]);
        assert_eq!(a, vec![6..9]);
    }

    #[test]
    fn inline_keeps_ascii_words_together() {
        for (before, after, b, a) in [
            // たまたま同じ文字があっても、名前の全体を示す
            ("let total = price;", "let count = price;", "total", "count"),
            // 日本語に続く英数字も、英数字の部分だけをまとめる
            ("合計abc円", "合計abd円", "abc", "abd"),
            // 記号は1つずつ
            ("f(a, b);", "f(a);", ", b", ""),
        ] {
            let (rb, ra) = inline_diff(before, after);
            let marked = |s: &str, r: Vec<Range<usize>>| -> String {
                r.into_iter().map(|r| s[r].to_owned()).collect()
            };
            assert_eq!(marked(before, rb), b);
            assert_eq!(marked(after, ra), a);
        }
    }
}

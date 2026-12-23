//! 折りたたみ (v0.6.14。04 §2.4、FR-117、ADR-0094)。
//!
//! 隠す範囲は、ビューごとに本文のバイトで持つ (見出しの行の終わりから、最後の行の終わりまで)。
//! 範囲は字下げと Markdown の見出しから決める。描画と移動は、範囲から求めた
//! 「隠れている行のまとまり」([`Hidden`]) を見る。

use std::ops::Range as StdRange;

use evo_text::layout::{DisplayOptions, Measure};
use evo_text::wrap::{Row, WrapOptions, row_of, row_starting, step};
use evo_text::{Assoc, ChangeSet, Range, Selection, Text};
use evo_ui::{FoldMark, Value, ViewId};

use crate::core::{Core, Env};
use crate::document::{Document, View};

/// ビューの閉じている範囲 (始まりの順。入れ子になってよい)。
#[derive(Debug, Clone, Default)]
pub(crate) struct Folds {
    /// 本文を丸ごと入れ替えたら、古い範囲を使わないための番号
    epoch: u64,
    list: Vec<StdRange<usize>>,
}

impl Folds {
    fn of(&self, doc: &Document) -> &[StdRange<usize>] {
        if self.epoch == doc.text_epoch {
            &self.list
        } else {
            &[]
        }
    }

    /// 範囲を足す。
    fn add(&mut self, doc: &Document, more: impl IntoIterator<Item = StdRange<usize>>) {
        if self.epoch != doc.text_epoch {
            self.list.clear();
            self.epoch = doc.text_epoch;
        }
        self.list.extend(more);
        self.list.sort_unstable_by_key(|r| (r.start, r.end));
        self.list.dedup();
    }

    /// 変更で写す。中が変わったものと、見出しの行が分かれたものは開く (`text` は変更の後)。
    pub(crate) fn map(&mut self, cs: &ChangeSet, text: &Text) {
        if self.list.is_empty() {
            return;
        }
        let edits = cs.edits();
        self.list.retain(|f| {
            // 範囲の終わりより前から始まる編集だけを見る (編集は前から並び、重ならない)
            let n = edits.partition_point(|e| e.range.start <= f.end);
            let from = edits[..n].partition_point(|e| e.range.end < f.start);
            edits[from..n].iter().all(|e| {
                if e.range.is_empty() {
                    e.range.start <= f.start
                } else {
                    e.range.end <= f.start
                }
            })
        });
        for f in &mut self.list {
            f.start = cs.map_pos(f.start, Assoc::After);
            f.end = cs.map_pos(f.end, Assoc::Before);
        }
        // 見出しの行の途中に改行が入った (行の頭に行を足しただけなら、閉じたままでよい)
        for e in edits.iter().filter(|e| e.text.contains(['\n', '\r'])) {
            let start = cs.map_pos(e.range.start, Assoc::Before);
            let end = start + e.text.len();
            if start == text.line_start(text.line_of(start)) {
                continue;
            }
            let eol = text.line_end(text.line_of(end));
            self.list.retain(|f| f.start != eol);
        }
        self.list.retain(|f| f.start < f.end);
    }
}

/// 隠れている行のまとまり (最初の行、最後の行)。前から並び、重ならない。最初の行の前の行が見出し。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Hidden(Vec<(usize, usize)>);

impl Hidden {
    fn new(text: &Text, folds: &[StdRange<usize>]) -> Self {
        let mut out: Vec<(usize, usize)> = Vec::new();
        let mut end = 0;
        for f in folds {
            if f.start < end && f.end <= end {
                continue; // 入れ子
            }
            let last = text.line_of(f.end);
            if f.start < end
                && let Some(prev) = out.last_mut()
            {
                prev.1 = last;
            } else {
                out.push((text.line_of(f.start) + 1, last));
            }
            end = f.end;
        }
        Self(out)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 行が隠れていれば、そのまとまり。
    fn block(&self, line: usize) -> Option<(usize, usize)> {
        let i = self.0.partition_point(|b| b.1 < line);
        self.0.get(i).copied().filter(|b| b.0 <= line)
    }

    /// 見えている行。隠れていれば見出しの行。
    pub(crate) fn shown(&self, line: usize) -> usize {
        self.block(line).map_or(line, |b| b.0 - 1)
    }

    /// 閉じている見出しの行なら、隠している行の数。
    pub(crate) fn closed_at(&self, line: usize) -> Option<usize> {
        self.block(line + 1)
            .filter(|b| b.0 == line + 1)
            .map(|b| b.1 - b.0 + 1)
    }

    /// 見えている行を前から数えた番号 (0 から)。
    pub(crate) fn index_of(&self, line: usize) -> usize {
        let line = self.shown(line);
        let before: usize = self
            .0
            .iter()
            .take_while(|b| b.1 < line)
            .map(|b| b.1 - b.0 + 1)
            .sum();
        line - before
    }

    /// 番号の行。
    pub(crate) fn line_at(&self, index: usize) -> usize {
        let mut line = index;
        for b in &self.0 {
            if b.0 > line {
                break;
            }
            line += b.1 - b.0 + 1;
        }
        line
    }

    /// 見えている行で `delta` 行動く。文書 (`total` 行) の端で止まる。(着いた行、動いた行数)。
    pub(crate) fn step(&self, line: usize, delta: isize, total: usize) -> (usize, usize) {
        let at = self.index_of(line);
        let last = self.index_of(total.saturating_sub(1));
        let to = at.saturating_add_signed(delta).min(last);
        (self.line_at(to), to.abs_diff(at))
    }

    /// 見えている行の数。
    pub(crate) fn total(&self, total: usize) -> usize {
        self.index_of(total.saturating_sub(1)) + 1
    }

    /// 次の見えている行。
    pub(crate) fn next(&self, line: usize) -> usize {
        self.block(line + 1).map_or(line + 1, |b| b.1 + 1)
    }

    /// 前の見えている行。
    fn prev(&self, line: usize) -> Option<usize> {
        line.checked_sub(1).map(|l| self.shown(l))
    }

    /// 最後の見えている位置。
    pub(crate) fn end(&self, text: &Text) -> usize {
        text.line_end(self.shown(text.len_lines().saturating_sub(1)))
    }

    /// 位置が隠れていれば、範囲の前と後ろの見えている位置 (後ろは、文書の終わりまで隠れて
    /// いれば `None`)。
    pub(crate) fn sides(&self, text: &Text, pos: usize) -> Option<(usize, Option<usize>)> {
        let b = self.block(text.line_of(pos))?;
        let after = (b.1 + 1 < text.len_lines()).then(|| text.line_start(b.1 + 1));
        Some((text.line_end(b.0 - 1), after))
    }

    /// [`step`] と同じ。隠れた行を飛ばす。
    pub(crate) fn step_rows(
        &self,
        text: &Text,
        row: &Row,
        delta: i64,
        opts: &DisplayOptions,
        m: &dyn Measure,
        wo: &WrapOptions,
    ) -> (Row, u64) {
        if self.is_empty() {
            return step(text, row, delta, opts, m, wo);
        }
        let mut r = *row;
        for moved in 0..delta.unsigned_abs() {
            let next = if delta > 0 {
                self.next_row(text, &r, opts, m, wo)
            } else if r.start > text.line_start(r.line) {
                Some(step(text, &r, -1, opts, m, wo).0)
            } else {
                self.prev(r.line)
                    .map(|l| row_of(text, text.line_end(l), opts, m, wo))
            };
            match next {
                Some(n) => r = n,
                None => return (r, moved),
            }
        }
        (r, delta.unsigned_abs())
    }

    /// 次の見えている表示行。
    pub(crate) fn next_row(
        &self,
        text: &Text,
        r: &Row,
        opts: &DisplayOptions,
        m: &dyn Measure,
        wo: &WrapOptions,
    ) -> Option<Row> {
        if !r.last {
            return Some(row_starting(text, r.line, r.end, opts, m, wo));
        }
        let line = self.next(r.line);
        (line < text.len_lines())
            .then(|| row_starting(text, line, text.line_start(line), opts, m, wo))
    }
}

/// 行の字下げの深さ。空の行 (空白だけの行) なら `None`。
fn indent_of(text: &Text, line: usize, tab: usize) -> Option<usize> {
    let mut at = text.line_start(line);
    let end = text.line_end(line);
    let mut col = 0;
    while at < end {
        match text.byte(at) {
            b' ' => col += 1,
            b'\t' => col += tab - col % tab,
            _ => return Some(col),
        }
        at += 1;
    }
    None
}

/// 本文から、折りたためる範囲を求めるもの。
struct Outline<'a> {
    text: &'a Text,
    tab: usize,
    /// Markdown の見出し (行、段)。前から
    headings: Vec<(usize, usize)>,
}

impl<'a> Outline<'a> {
    fn new(doc: &'a Document, tab: u32) -> Self {
        let headings = if doc.language.is_some_and(|l| l.id == "markdown") {
            crate::symbols::headings(&doc.text)
                .into_iter()
                .map(|(line, level, _)| (line, level))
                .collect()
        } else {
            Vec::new()
        };
        Self {
            text: &doc.text,
            tab: tab.max(1) as usize,
            headings,
        }
    }

    fn indent(&self, line: usize) -> Option<usize> {
        indent_of(self.text, line, self.tab)
    }

    /// `line` から前の、空でない行。
    fn filled_before(&self, mut line: usize, min: usize) -> usize {
        while line > min && self.indent(line).is_none() {
            line -= 1;
        }
        line
    }

    /// 行を見出しとして隠せる最後の行。
    fn last_of(&self, line: usize) -> Option<usize> {
        let total = self.text.len_lines();
        if let Ok(i) = self.headings.binary_search_by_key(&line, |h| h.0) {
            let level = self.headings[i].1;
            let next = self.headings[i + 1..]
                .iter()
                .find(|h| h.1 <= level)
                .map_or(total, |h| h.0);
            let last = self.filled_before(next - 1, line);
            return (last > line).then_some(last);
        }
        let base = self.indent(line)?;
        let mut last = None;
        for l in line + 1..total {
            match self.indent(l) {
                None => {}
                Some(i) if i > base => last = Some(l),
                Some(_) => break,
            }
        }
        last
    }

    /// 行を含む一番内側の見出しの行と、隠せる最後の行。
    fn around(&self, line: usize) -> Option<(usize, usize)> {
        let mut best = self.indent(line).unwrap_or(usize::MAX);
        let mut found = None;
        for l in (0..line).rev() {
            if best == 0 {
                break;
            }
            let Some(i) = self.indent(l).filter(|i| *i < best) else {
                continue;
            };
            best = i;
            if let Some(last) = self.last_of(l).filter(|last| *last >= line) {
                found = Some((l, last));
                break;
            }
        }
        // 見出しの節は字下げと関係なく続く。内側 (後ろから始まる) のほうを取る
        let n = self.headings.partition_point(|h| h.0 < line);
        let section = self.headings[..n].iter().rev().find_map(|h| {
            let last = self.last_of(h.0).filter(|last| *last >= line)?;
            Some((h.0, last))
        });
        found.max(section)
    }

    /// すべての範囲 (見出しの行、最後の行)。
    fn all(&self) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = self
            .headings
            .iter()
            .filter_map(|h| Some((h.0, self.last_of(h.0)?)))
            .collect();
        let is_heading = |l: usize| self.headings.binary_search_by_key(&l, |h| h.0).is_ok();
        // 開いている見出し (字下げ、行) と、直前の空でない行
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut prev: Option<(usize, usize)> = None;
        for line in 0..self.text.len_lines() {
            let Some(i) = self.indent(line) else {
                continue;
            };
            if let Some((pi, pl)) = prev {
                while let Some(&(oi, ol)) = open.last().filter(|o| o.0 >= i) {
                    debug_assert!(oi >= i);
                    out.push((ol, pl));
                    open.pop();
                }
                if pi < i && !is_heading(pl) {
                    open.push((pi, pl));
                }
            }
            prev = Some((i, line));
        }
        if let Some((_, last)) = prev {
            out.extend(open.into_iter().map(|(_, l)| (l, last)));
        }
        out
    }

    fn bytes(&self, (head, last): (usize, usize)) -> StdRange<usize> {
        self.text.line_end(head)..self.text.line_end(last)
    }
}

impl Core {
    /// ビューの隠れている行。
    pub(crate) fn hidden(&self, view: &View) -> Hidden {
        match self.docs.get(&view.doc) {
            Some(d) => Hidden::new(&d.text, view.folds.of(d)),
            None => Hidden::default(),
        }
    }

    /// 折りたたみを使える文書か。
    fn can_fold(doc: &Document) -> bool {
        doc.is_normal() && !doc.is_loading() && doc.text.len_bytes() <= crate::LARGE_FILE_BYTES
    }

    fn outline<'a>(&self, doc: &'a Document) -> Outline<'a> {
        Outline::new(doc, self.doc_settings(doc).tab_width)
    }

    /// 行番号の欄の印。閉じた行と、カーソルのある折りたためる行だけに出す。
    pub(crate) fn fold_mark(
        &self,
        doc: &Document,
        hidden: &Hidden,
        line: usize,
        current: bool,
    ) -> Option<FoldMark> {
        if hidden.closed_at(line).is_some() {
            return Some(FoldMark::Closed);
        }
        if !current || !Self::can_fold(doc) {
            return None;
        }
        // 毎回の描画で文書の全部をなぞらないよう、次の空でない行だけを見る。
        // Markdown の見出しらしい行だけ、囲みの中かどうかまで調べる
        let text = &doc.text;
        let tab = self.doc_settings(doc).tab_width.max(1) as usize;
        let base = indent_of(text, line, tab)?;
        let below = (line + 1..text.len_lines()).find_map(|l| indent_of(text, l, tab))?;
        let first = text.char_at(text.line_start(line) + base.min(3));
        let deeper = below > base;
        let markdown = doc.language.is_some_and(|l| l.id == "markdown");
        let open = if markdown && base <= 3 && first == Some('#') {
            self.outline(doc).last_of(line).is_some()
        } else {
            deeper
        };
        open.then_some(FoldMark::Open)
    }

    fn fold_ready(&mut self) -> bool {
        if Self::can_fold(self.cur_doc()) {
            return true;
        }
        self.info("notice-fold-unavailable");
        false
    }

    /// `view.toggle_fold`。`line` (0 から) と `view` を渡すと、そのビューのその行 (印を押したとき)。
    pub(crate) fn cmd_toggle_fold(&mut self, args: &Value, env: &Env<'_>) {
        if let Some(v) = args.get("view").and_then(Value::as_i64)
            && !self.focus_view(ViewId(v as u64))
        {
            return;
        }
        if !self.fold_ready() {
            return;
        }
        let doc = self.cur_doc();
        let text = &doc.text;
        let line = match args.get("line").and_then(Value::as_i64) {
            Some(l) => (l.max(0) as usize).min(text.len_lines().saturating_sub(1)),
            None => text.line_of(self.cur_view().selection.primary().head),
        };
        let end = text.line_end(line);
        if self.cur_view().folds.of(doc).iter().any(|f| f.start == end) {
            self.cur_view_mut().folds.list.retain(|f| f.start != end);
            self.ensure_visible(env);
            self.redraw = true;
            return;
        }
        let o = self.outline(doc);
        let found = o
            .last_of(line)
            .map(|last| (line, last))
            .or_else(|| o.around(line));
        let Some(r) = found.map(|r| o.bytes(r)) else {
            self.info("notice-fold-nothing");
            return;
        };
        self.close_folds(vec![r], env);
    }

    /// `view.fold_all`。
    pub(crate) fn cmd_fold_all(&mut self, env: &Env<'_>) {
        if !self.fold_ready() {
            return;
        }
        let o = self.outline(self.cur_doc());
        let list: Vec<StdRange<usize>> = o.all().into_iter().map(|r| o.bytes(r)).collect();
        if list.is_empty() {
            self.info("notice-fold-nothing");
            return;
        }
        self.close_folds(list, env);
    }

    /// `view.unfold_all`。
    pub(crate) fn cmd_unfold_all(&mut self, env: &Env<'_>) {
        self.cur_view_mut().folds.list.clear();
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 範囲を閉じる。中にあるカーソルは、見出しの行の終わりへ移す。
    fn close_folds(&mut self, list: Vec<StdRange<usize>>, env: &Env<'_>) {
        let id = self.cur_view().doc;
        let vid = self.active_view();
        let (Some(doc), Some(v)) = (self.docs.get(&id), self.views.get_mut(&vid)) else {
            return;
        };
        v.folds.add(doc, list);
        let text = doc.text.clone();
        let hidden = self.hidden(self.cur_view());
        let out = |pos: usize| hidden.sides(&text, pos).map_or(pos, |s| s.0);
        let sel = &self.cur_view().selection;
        let moved = Selection::new(
            sel.ranges()
                .iter()
                .map(|r| Range::new(out(r.anchor), out(r.head)))
                .collect(),
            sel.primary_index(),
        );
        if moved != *sel {
            let v = self.cur_view_mut();
            v.selection = moved;
            v.sticky_col = None;
        }
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// カーソルか選択の端が隠れた行の中にあれば、その範囲を開く (検索や移動で中に入ったとき)。
    pub(crate) fn reveal_cursors(&mut self, view: ViewId) {
        let Some(v) = self.views.get(&view) else {
            return;
        };
        if v.folds.list.is_empty() {
            return;
        }
        let mut ends: Vec<usize> = v
            .selection
            .ranges()
            .iter()
            .flat_map(|r| [r.anchor, r.head])
            .collect();
        ends.sort_unstable();
        self.open_folds(view, |f| {
            let i = ends.partition_point(|p| *p <= f.start);
            ends.get(i).is_some_and(|p| *p <= f.end)
        });
    }

    /// すべてのビューで、中にカーソルのある範囲を開く。
    pub(crate) fn fold_tidy(&mut self) {
        let ids: Vec<ViewId> = self
            .views
            .values()
            .filter(|v| !v.folds.list.is_empty())
            .map(|v| v.id)
            .collect();
        for id in ids {
            self.reveal_cursors(id);
        }
    }

    /// 選択がかかる行にかかる範囲を開く (行の操作の前)。
    pub(crate) fn open_selected_folds(&mut self, env: &Env<'_>) {
        if self.cur_view().folds.list.is_empty() {
            return;
        }
        let text = self.cur_doc().text.clone();
        let blocks: Vec<(usize, usize)> =
            crate::multicursor::line_blocks(&text, &self.cur_view().selection)
                .into_iter()
                .map(|(a, b)| (text.line_start(a), text.line_end(b)))
                .collect();
        let view = self.active_view();
        self.open_folds(view, |f| {
            let i = blocks.partition_point(|b| b.1 < f.start);
            blocks.get(i).is_some_and(|b| b.0 <= f.end)
        });
        // 開いた分だけ行が下がるので、編集で何も変わらなくてもカーソルを見せる
        self.ensure_visible(env);
    }

    fn open_folds(&mut self, view: ViewId, open: impl Fn(&StdRange<usize>) -> bool) {
        if let Some(v) = self.views.get_mut(&view) {
            v.folds.list.retain(|f| !open(f));
            self.redraw = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_text::{Edit, Origin};

    fn outline(text: &Text) -> Outline<'_> {
        Outline {
            text,
            tab: 4,
            headings: Vec::new(),
        }
    }

    #[test]
    fn indentation_makes_nested_ranges() {
        let t = Text::from_str("a {\n  b\n\n  c {\n\td\n  }\n\n}\ne\n  f");
        let o = outline(&t);
        assert_eq!(o.last_of(0), Some(5));
        assert_eq!(o.last_of(3), Some(4));
        assert_eq!(o.last_of(1), None);
        let mut all = o.all();
        all.sort_unstable();
        assert_eq!(all, [(0, 5), (3, 4), (8, 9)]);
        // 1行ずつ求めたものと同じ
        let each: Vec<_> = (0..t.len_lines())
            .filter_map(|l| Some((l, o.last_of(l)?)))
            .collect();
        assert_eq!(all, each);
        assert_eq!(o.around(4), Some((3, 4)));
        assert_eq!(o.around(2), Some((0, 5)));
        assert_eq!(o.around(7), None);
    }

    #[test]
    fn hidden_lines_are_skipped_and_counted() {
        let t = Text::from_str("0\n1\n2\n3\n4\n5\n6\n7");
        let r = |a: usize, b: usize| t.line_end(a)..t.line_end(b);
        // 1 の下に 2〜4 (3 も閉じている)、6 の下に 7
        let h = Hidden::new(&t, &[r(1, 4), r(2, 3), r(6, 7)]);
        assert_eq!(h, Hidden(vec![(2, 4), (7, 7)]));
        assert_eq!(h.closed_at(1), Some(3));
        assert_eq!(h.closed_at(2), None);
        assert_eq!((h.shown(3), h.shown(5)), (1, 5));
        assert_eq!(h.total(8), 4);
        let shown: Vec<usize> = (0..4).map(|i| h.line_at(i)).collect();
        assert_eq!(shown, [0, 1, 5, 6]);
        assert_eq!(
            shown.iter().map(|l| h.index_of(*l)).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        assert_eq!(h.step(1, 1, 8), (5, 1));
        assert_eq!(h.step(5, -9, 8), (0, 2));
        assert_eq!(h.step(5, 9, 8), (6, 1));
        assert_eq!(h.end(&t), t.line_end(6));
        assert_eq!(
            h.sides(&t, t.line_start(3)),
            Some((t.line_end(1), Some(t.line_start(5))))
        );
        assert_eq!(h.sides(&t, t.len_bytes()), Some((t.line_end(6), None)));
    }

    #[test]
    fn edits_move_or_open_ranges() {
        // a の下に b、d の下に e
        let src = "a\n b\nc\nd\n e\n";
        let kept = |range: StdRange<usize>, s: &str| {
            let mut t = Text::from_str(src);
            let mut f = Folds {
                epoch: 0,
                list: vec![1..4, 8..11],
            };
            let cs = ChangeSet::from_edits(&t, Origin::User, [Edit::new(range, s)]);
            cs.apply(&mut t);
            f.map(&cs, &t);
            f.list
                .iter()
                .map(|r| t.slice_to_string(r.clone()))
                .collect::<Vec<_>>()
        };
        let both = ["\n b", "\n e"];
        assert_eq!(kept(5..6, "xyz"), both); // 外
        assert_eq!(kept(1..1, "x"), both); // 見出しの行の終わりに足す
        assert_eq!(kept(0..1, ""), both); // 見出しの行の中を消す
        assert_eq!(kept(0..0, "x\n"), both); // 前に行を足す
        assert_eq!(kept(1..1, "\n"), both[1..]); // 見出しの行を分ける
        assert_eq!(kept(3..3, "x"), both[1..]); // 中
        assert_eq!(kept(4..4, "x"), both[1..]); // 最後の行の終わり
        assert_eq!(kept(4..5, ""), both[1..]); // 次の行とつなぐ
        assert_eq!(kept(1..2, ""), both[1..]); // 見出しの行とつなぐ
        assert!(kept(3..9, "").is_empty());
    }
}

//! 複数カーソルと複数選択 (v0.5。04 §2.2、FR-103、ADR-0068)。
//!
//! 選択はもともと範囲の列と主選択で持っている。ここでは利用者が範囲を足す操作と、
//! 行の操作で使う「選択がかかる行のまとまり」を置く。

use evo_text::{Range, Reader, Selection, Text, WordClass, word_class};
use evo_ui::{Message, Notice};

use crate::core::{Core, Env, snap};
use crate::search::SearchQuery;

/// カーソルの数の上限 (04 §2.2)。
pub const MAX_CURSORS: usize = 10_000;

/// 一致を探す正規表現のキャッシュの上限。
const CACHE_BYTES: usize = 1 << 20;

/// 選択がかかる行のまとまり (最初の行、最後の行)。重なるか隣り合うものはまとめる。
pub(crate) fn line_blocks(text: &Text, sel: &Selection) -> Vec<(usize, usize)> {
    let text = Reader::new(text);
    let mut blocks: Vec<(usize, usize)> = sel
        .ranges()
        .iter()
        .map(|r| {
            let first = text.line_of(r.start());
            let mut last = text.line_of(r.end());
            // 次の行の頭で終わる選択は、その行を含めない (04 §2.1)
            if last > first && r.end() == text.line_start(last) {
                last -= 1;
            }
            (first, last)
        })
        .collect();
    blocks.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(blocks.len());
    for (f, l) in blocks {
        match out.last_mut() {
            Some(prev) if f <= prev.1 + 1 => prev.1 = prev.1.max(l),
            _ => out.push((f, l)),
        }
    }
    out
}

/// カーソルの位置の単語の範囲 (同じ種類の文字の続き。空白、改行、記号なら `None`)。
fn word_at(text: &Text, pos: usize) -> Option<std::ops::Range<usize>> {
    let wordy = |c: char| {
        !matches!(
            word_class(c),
            WordClass::Space | WordClass::Eol | WordClass::Punct
        )
    };
    // カーソルの後ろの文字を優先し、なければ前の文字の種類にする
    let class = text
        .char_at(pos)
        .filter(|c| wordy(*c))
        .or_else(|| text.char_before(pos).filter(|c| wordy(*c)))
        .map(word_class)?;
    let mut start = pos;
    while let Some(c) = text.char_before(start)
        && word_class(c) == class
    {
        start -= c.len_utf8();
    }
    let mut end = pos;
    while let Some(c) = text.char_at(end)
        && word_class(c) == class
    {
        end += c.len_utf8();
    }
    (start < end).then_some(start..end)
}

impl Core {
    pub(crate) fn set_selection(&mut self, sel: Selection, env: &Env<'_>) {
        let v = self.cur_view_mut();
        v.selection = sel;
        v.sticky_col = None;
        self.main_mut().history.seal();
        self.ensure_visible(env);
        self.redraw = true;
    }

    fn too_many_cursors(&mut self) {
        self.notify(Notice::info(
            Message::new("notice-too-many-cursors").arg("max", MAX_CURSORS),
        ));
    }

    /// 主選択の文字列で、大文字と小文字を区別して探す検索。
    fn primary_searcher(&self) -> Option<(crate::search::Searcher, Range)> {
        let p = self.cur_view().selection.primary();
        if p.is_empty() {
            return None;
        }
        let pattern = self.cur_doc().text.slice_to_string(p.as_std());
        let q = SearchQuery {
            pattern,
            case_sensitive: true,
            ..Default::default()
        };
        q.compile(CACHE_BYTES).ok().map(|s| (s, p))
    }

    /// `selection.add_next_match` (Ctrl+D)。
    pub(crate) fn add_next_match(&mut self, env: &Env<'_>) {
        let sel = self.cur_view().selection.clone();
        let text = self.cur_doc().text.clone();
        let p = sel.primary();
        if p.is_empty() {
            // 空なら、カーソルの単語を選ぶ
            let Some(w) = word_at(&text, p.head) else {
                return;
            };
            let mut ranges = sel.ranges().to_vec();
            ranges[sel.primary_index()] = Range::new(w.start, w.end);
            let primary = sel.primary_index();
            self.set_selection(Selection::new(ranges, primary), env);
            return;
        }
        if sel.ranges().len() >= MAX_CURSORS {
            self.too_many_cursors();
            return;
        }
        let Some((searcher, p)) = self.primary_searcher() else {
            return;
        };
        // 主選択の後ろから探し、すでに選んでいる範囲は飛ばす。一回りしたらやめる
        let taken = |r: &std::ops::Range<usize>| {
            sel.ranges()
                .iter()
                .any(|s| s.start() < r.end && r.start < s.end().max(s.start() + 1))
        };
        let mut pos = p.end();
        let mut second = false;
        let found = loop {
            match searcher.find_from(&text, pos) {
                Some(r) if !second || r.start < p.start() => {
                    if !taken(&r) {
                        break Some(r);
                    }
                    pos = r.end;
                }
                _ if second => break None,
                _ => {
                    // 末尾まで探したら先頭から続ける
                    second = true;
                    pos = 0;
                }
            }
        };
        let Some(r) = found else {
            self.notice_info(Message::new("notice-no-more-matches"));
            return;
        };
        let mut ranges = sel.ranges().to_vec();
        ranges.push(Range::new(r.start, r.end));
        let n = ranges.len() - 1;
        self.set_selection(Selection::new(ranges, n), env);
    }

    /// `selection.select_all_matches` (Ctrl+Shift+L)。
    pub(crate) fn select_all_matches(&mut self, env: &Env<'_>) {
        let sel = self.cur_view().selection.clone();
        let text = self.cur_doc().text.clone();
        if sel.primary().is_empty() {
            // 空なら、カーソルの単語で探す
            let Some(w) = word_at(&text, sel.primary().head) else {
                return;
            };
            self.cur_view_mut().selection = Selection::single(Range::new(w.start, w.end));
        }
        let Some((searcher, p)) = self.primary_searcher() else {
            return;
        };
        let m = searcher.find_all(&text, MAX_CURSORS);
        if m.capped {
            self.too_many_cursors();
        }
        if m.ranges.is_empty() {
            return;
        }
        let primary = m
            .ranges
            .iter()
            .position(|r| r.start == p.start())
            .unwrap_or(0);
        let ranges = m
            .ranges
            .iter()
            .map(|r| Range::new(r.start, r.end))
            .collect();
        self.set_selection(Selection::new(ranges, primary), env);
    }

    /// `cursor.add_above`、`cursor.add_below` (Ctrl+Alt+↑↓)。主のカーソルの上か下の行の、
    /// 同じ表示の桁に足す。
    pub(crate) fn add_cursor_vertical(&mut self, below: bool, env: &Env<'_>) {
        let sel = self.cur_view().selection.clone();
        if sel.ranges().len() >= MAX_CURSORS {
            self.too_many_cursors();
            return;
        }
        let text = self.cur_doc().text.clone();
        let opts = self.display_options();
        let m = env.layout.measure();
        let head = sel.primary().head.min(text.len_bytes());
        let line = text.line_of(head);
        let delta = if below { 1 } else { -1 };
        let hidden = self.hidden(self.cur_view());
        let (target, moved) = hidden.step(line, delta, text.len_lines());
        if moved == 0 {
            return;
        }
        let pos = {
            let doc = self.cur_doc();
            let mut cols = doc.cols(&opts);
            let reader = Reader::new(&text);
            let col = cols.column_at(&reader, head, &opts, m).col;
            cols.pos_at_column(&reader, target, col, &opts, m)
        };
        let pos = snap(&text, pos);
        let mut ranges = sel.ranges().to_vec();
        ranges.push(Range::point(pos));
        let n = ranges.len() - 1;
        self.set_selection(Selection::new(ranges, n), env);
    }

    /// Alt+クリック: その位置にカーソルを足す。カーソルのある所なら外す。
    pub(crate) fn toggle_cursor_at(&mut self, pos: usize, env: &Env<'_>) {
        let sel = self.cur_view().selection.clone();
        let ranges = sel.ranges();
        if let Some(i) = ranges
            .iter()
            .position(|r| r.start() <= pos && pos <= r.end())
        {
            if ranges.len() == 1 {
                return; // 最後の1つは外さない
            }
            let mut rest = ranges.to_vec();
            rest.remove(i);
            let primary = if sel.primary_index() == i {
                rest.len() - 1
            } else if sel.primary_index() > i {
                sel.primary_index() - 1
            } else {
                sel.primary_index()
            };
            self.set_selection(Selection::new(rest, primary), env);
            return;
        }
        if ranges.len() >= MAX_CURSORS {
            self.too_many_cursors();
            return;
        }
        let mut rest = ranges.to_vec();
        rest.push(Range::point(pos));
        let n = rest.len() - 1;
        self.set_selection(Selection::new(rest, n), env);
    }

    /// Esc: カーソルが2つ以上なら、主のカーソルだけを残す。残したら真。
    pub(crate) fn keep_primary_only(&mut self) -> bool {
        let v = self.cur_view_mut();
        if v.selection.ranges().len() < 2 {
            return false;
        }
        v.selection = Selection::single(v.selection.primary());
        v.sticky_col = None;
        self.redraw = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_merge_overlapping_and_adjacent_lines() {
        let t = Text::from_str("a\nb\nc\nd\ne\n");
        let sel = Selection::new(
            vec![
                Range::point(0),
                Range::new(2, 4), // b の行の頭から c の行の頭まで: b だけ
                Range::point(8),
            ],
            0,
        );
        assert_eq!(line_blocks(&t, &sel), vec![(0, 1), (4, 4)]);
    }

    #[test]
    fn word_is_found_around_the_cursor() {
        let t = Text::from_str("foo bar_1 ");
        assert_eq!(word_at(&t, 5), Some(4..9));
        assert_eq!(word_at(&t, 9), Some(4..9));
        assert_eq!(word_at(&t, 3), Some(0..3));
        assert_eq!(word_at(&Text::from_str("  "), 1), None);
        assert_eq!(word_at(&Text::from_str("漢字かな"), 0), Some(0..6));
    }
}

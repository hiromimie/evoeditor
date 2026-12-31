//! 矩形選択 (v0.6.14。04 §2.3、FR-116、ADR-0094)。
//!
//! 四角の角を「行と表示の桁」で2つ持ち、間の行ごとに1つの選択を作る。選択は今までの
//! 複数カーソルなので、編集はそのまま使える。

use evo_text::layout::layout_range;
use evo_text::{ChangeSet, Edit, Origin, Range, Reader, Selection, Text};
use evo_ui::{Message, Notice};

use crate::commands::Context;
use crate::core::{Core, Env};
use crate::history::GroupKind;
use crate::multicursor::MAX_CURSORS;

/// 四角の角 (行、表示の桁)。
pub(crate) type Corner = (usize, u32);

/// 矩形選択のモード。
#[derive(Debug, Clone)]
pub(crate) struct ColumnState {
    /// 動かない角
    pub(crate) anchor: Corner,
    /// 動く角
    pub(crate) head: Corner,
    /// 作った選択と、そのときの文書の版。ほかの操作で変わったら、モードを終える
    made: (u64, Selection),
}

/// 矩形でコピーした中身。
#[derive(Debug, Clone)]
pub(crate) struct ColumnClip {
    rows: Vec<String>,
    /// 四角の幅 (表示の桁)
    width: u32,
}

impl Core {
    /// 矩形選択の最中なら、その状態。
    pub(crate) fn column_state(&self) -> Option<&ColumnState> {
        let v = self.cur_view();
        let c = v.column.as_ref()?;
        (c.made.0 == self.cur_doc().version && c.made.1 == v.selection).then_some(c)
    }

    /// 入力を1つ処理した後。ほかの操作で選択か本文が変わっていたら、モードを終える。
    pub(crate) fn column_tidy(&mut self) {
        if self.cur_view().column.is_some() && self.column_state().is_none() {
            self.cur_view_mut().column = None;
        }
    }

    /// 位置の角。
    pub(crate) fn corner_at(&self, pos: usize, env: &Env<'_>) -> Corner {
        let doc = self.cur_doc();
        let opts = self.display_options();
        let col = doc
            .cols(&opts)
            .column_at(&Reader::new(&doc.text), pos, &opts, env.layout.measure())
            .col;
        (doc.text.line_of(pos.min(doc.text.len_bytes())), col)
    }

    /// 矩形選択を使える文書か (差分のビューと一覧のタブでは使えない)。
    pub(crate) fn column_ready(&self) -> bool {
        self.cur_doc().is_normal() && self.context() == Context::Editor
    }

    /// `selection.toggle_column`。
    pub(crate) fn cmd_toggle_column(&mut self, env: &Env<'_>) {
        if self.column_state().is_some() {
            // 選択は残す
            self.cur_view_mut().column = None;
            self.info("notice-column-ended");
            self.redraw = true;
            return;
        }
        if !self.column_ready() {
            self.info("notice-column-unavailable");
            return;
        }
        let p = self.cur_view().selection.primary();
        let (a, h) = (self.corner_at(p.anchor, env), self.corner_at(p.head, env));
        self.column_select(a, h, env);
        self.info("notice-column-started");
    }

    /// 角から選択を作り、モードにする。
    pub(crate) fn column_select(&mut self, anchor: Corner, head: Corner, env: &Env<'_>) {
        let opts = self.display_options();
        let m = env.layout.measure();
        let hidden = self.hidden(self.cur_view());
        let doc = self.cur_doc();
        let text = &doc.text;
        let last = text.len_lines().saturating_sub(1);
        let mut head = (hidden.shown(head.0.min(last)), head.1);
        // 上限を超える行は選ばない
        let capped = hidden.index_of(anchor.0).abs_diff(hidden.index_of(head.0)) >= MAX_CURSORS;
        if capped {
            let n = MAX_CURSORS as isize - 1;
            let n = if head.0 < anchor.0 { -n } else { n };
            head.0 = hidden.step(anchor.0, n, last + 1).0;
        }
        let (left, right) = (anchor.1.min(head.1), anchor.1.max(head.1));
        let reader = &Reader::new(text);
        let mut cols = doc.cols(&opts);
        let mut ranges = Vec::new();
        let mut primary = 0;
        let end = anchor.0.max(head.0);
        let mut line = anchor.0.min(head.0);
        while line <= end {
            let eol = reader.line_end(line);
            // 左の境目に届かない行は飛ばす。境目が文字の途中なら、その文字の頭に寄せる
            if cols.column_at(reader, eol, &opts, m).col >= left {
                let a = cols.pos_at_column(reader, line, left, &opts, m);
                let b = cols.pos_at_column(reader, line, right, &opts, m);
                if line <= head.0 {
                    primary = ranges.len();
                }
                ranges.push(if head.1 < anchor.1 {
                    Range::new(b, a)
                } else {
                    Range::new(a, b)
                });
            }
            line = hidden.next(line);
        }
        drop(cols);
        if ranges.is_empty() {
            ranges.push(Range::point(text.line_end(head.0)));
        }
        let version = doc.version;
        let sel = Selection::new(ranges, primary);
        let v = self.cur_view_mut();
        v.selection = sel.clone();
        v.sticky_col = None;
        v.column = Some(ColumnState {
            anchor,
            head,
            made: (version, sel),
        });
        self.main_mut().history.seal();
        self.ensure_visible(env);
        self.redraw = true;
        if capped {
            self.notify(Notice::info(
                Message::new("notice-too-many-cursors").arg("max", MAX_CURSORS),
            ));
        }
    }

    /// 矩形選択の間のカーソルの移動 (`cursor.*`、`select.*` の後ろの名前)。扱ったら `true`。
    pub(crate) fn column_move(&mut self, what: &str, env: &Env<'_>) -> bool {
        let Some(c) = self.column_state() else {
            return false;
        };
        let (anchor, mut head) = (c.anchor, c.head);
        let opts = self.display_options();
        let m = env.layout.measure();
        let hidden = self.hidden(self.cur_view());
        let page = self.pane().rows.max(2) as isize - 1;
        let doc = self.cur_doc();
        let text = &doc.text;
        let total = text.len_lines();
        let reader = &Reader::new(text);
        let mut cols = doc.cols(&opts);
        let width = cols
            .column_at(reader, reader.line_end(head.0), &opts, m)
            .col;
        let at = cols.pos_at_column(reader, head.0, head.1, &opts, m);
        // 間の行で一番長い行の幅。右はここまで
        let mut widest = |a: usize, b: usize| {
            let mut max = 0;
            let mut line = a.min(b);
            for _ in 0..MAX_CURSORS {
                if line > a.max(b) {
                    break;
                }
                max = max.max(cols.column_at(reader, reader.line_end(line), &opts, m).col);
                line = hidden.next(line);
            }
            max
        };
        match what {
            "up" => head.0 = hidden.step(head.0, -1, total).0,
            "down" => head.0 = hidden.step(head.0, 1, total).0,
            "page_up" => head.0 = hidden.step(head.0, -page, total).0,
            "page_down" => head.0 = hidden.step(head.0, page, total).0,
            "doc_start" => head.0 = 0,
            "doc_end" => head.0 = hidden.shown(total.saturating_sub(1)),
            "line_start" => head.1 = 0,
            "line_end" => head.1 = widest(anchor.0, head.0),
            // 行の文字の上では1文字ずつ、行の外では1桁ずつ動く
            "right" if head.1 >= width => {
                head.1 = (head.1 + m.space()).min(widest(anchor.0, head.0).max(head.1));
            }
            "left" if head.1 > width => {
                head.1 = head.1.saturating_sub(m.space()).max(width);
            }
            "left" | "right" | "word_left" | "word_right" => {
                let start = text.line_start(head.0);
                let end = text.line_end(head.0);
                let to = match what {
                    "left" => evo_text::prev_grapheme_boundary(text, at),
                    "right" => evo_text::next_grapheme_boundary(text, at),
                    "word_left" => evo_text::prev_word_boundary(text, at),
                    _ => evo_text::next_word_boundary(text, at),
                };
                head.1 = cols.column_at(reader, to.clamp(start, end), &opts, m).col;
            }
            _ => return false,
        }
        drop(cols);
        self.column_select(anchor, head, env);
        true
    }

    /// Esc: 矩形選択を終え、カーソルを1つに戻す。終えたら `true`。
    pub(crate) fn column_cancel(&mut self) -> bool {
        if self.column_state().is_none() {
            return false;
        }
        let v = self.cur_view_mut();
        v.column = None;
        v.selection = Selection::point(v.selection.primary().head);
        self.redraw = true;
        true
    }

    /// 矩形選択の間のコピーの中身。短くて飛ばした行は空の行にし、四角の形を保つ。
    pub(crate) fn column_copy(&mut self) -> Option<String> {
        let c = self.column_state()?;
        let hidden = self.hidden(self.cur_view());
        let doc = self.cur_doc();
        let text = &doc.text;
        let (top, bottom) = (c.anchor.0.min(c.head.0), c.anchor.0.max(c.head.0));
        let width = c.anchor.1.abs_diff(c.head.1);
        let mut ranges = self.cur_view().selection.ranges().iter().peekable();
        let mut rows = Vec::new();
        let mut line = top;
        while line <= bottom {
            let row = ranges.next_if(|r| text.line_of(r.start()) == line);
            rows.push(row.map_or_else(String::new, |r| text.slice_to_string(r.as_std())));
            line = hidden.next(line);
        }
        if rows.iter().all(String::is_empty) {
            return None;
        }
        let out = rows.join(doc.eol.as_str());
        self.column_clip = Some(ColumnClip { rows, width });
        Some(out)
    }

    /// 矩形でコピーした中身を、カーソルが1つのときに貼る。扱ったら `true`。
    pub(crate) fn column_paste(&mut self, pasted: &str, env: &Env<'_>) -> bool {
        let Some(clip) = &self.column_clip else {
            return false;
        };
        let sel = self.cur_view().selection.clone();
        let p = sel.primary();
        // 終わりの空白と空の行は、端末が貼り付けるときに削ることがある (Windows Terminal の既定)
        let copied = clip.rows.join(self.main().eol.as_str());
        if sel.ranges().len() != 1
            || self.cur_doc().text.line_of(p.start()) != self.cur_doc().text.line_of(p.end())
            || pasted.trim_end() != copied.trim_end()
        {
            return false;
        }
        let (rows, width) = (clip.rows.clone(), clip.width);
        let (line, col) = self.corner_at(p.start(), env);
        let opts = self.display_options();
        // 貼り付ける行は別の本文なので、表のそろえ方は使わない。表の間は、桁がそろっているので
        // 空白を足さない (04 §2.5)
        let plain = evo_text::layout::DisplayOptions {
            table: None,
            ..opts.clone()
        };
        let table = opts.table.is_some();
        let m = env.layout.measure();
        let doc = self.main();
        let text = &doc.text;
        let eol = doc.eol.as_str();
        let total = text.len_lines();
        let mut edits: Vec<Edit> = Vec::new();
        let mut below = String::new();
        let reader = &Reader::new(text);
        let mut cols = doc.cols(&opts);
        let mut after = p.start();
        let mut delta = 0isize;
        let spaces = |n: u32| " ".repeat(if table { 0 } else { m.blanks(n) });
        let row_width = |row: &str| {
            let mut to = col;
            layout_range(&Text::from_str(row), 0..row.len(), col, &plain, m, |g| {
                to = g.col + g.width;
                true
            });
            to - col
        };
        for (i, row) in rows.iter().enumerate() {
            let at = line + i;
            if at >= total {
                // 行が足りなければ足す
                below.push_str(eol);
                if !row.is_empty() {
                    below.push_str(&spaces(col));
                    below.push_str(row);
                }
                continue;
            }
            let end = text.line_end(at);
            let reach = cols.column_at(reader, end, &opts, m).col;
            let (range, tail) = if i == 0 {
                (p.start()..p.end(), p.end() < end)
            } else {
                let pos = cols.pos_at_column(reader, at, col, &opts, m);
                (pos..pos, pos < end)
            };
            let mut s = String::new();
            if !row.is_empty() || tail {
                // 届かない行には空白を足す
                s.push_str(&spaces(col.saturating_sub(reach)));
                s.push_str(row);
            }
            if tail {
                // 後ろの文字の桁がそろうよう、四角の幅まで空白で埋める
                s.push_str(&spaces(width.saturating_sub(row_width(row))));
            }
            if s.is_empty() && range.is_empty() {
                continue;
            }
            after = (range.start as isize + delta) as usize + s.len();
            delta += s.len() as isize - range.len() as isize;
            edits.push(Edit::new(range, s));
        }
        drop(cols);
        if !below.is_empty() {
            let len = text.len_bytes();
            after = (len as isize + delta) as usize + below.len();
            match edits.last_mut().filter(|e| e.range.end == len) {
                Some(e) => e.text.push_str(&below),
                None => edits.push(Edit::new(len..len, below)),
            }
        }
        let cs = ChangeSet::from_edits(text, Origin::User, edits);
        self.main_mut().history.seal();
        self.apply_change(cs, Selection::point(after), GroupKind::Other, env);
        self.main_mut().history.seal();
        true
    }
}

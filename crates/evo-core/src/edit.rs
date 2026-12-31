//! 編集とカーソルのコマンド (05 §3.3)。

use evo_text::{ChangeSet, Edit, LineSpan, Origin, Range, Reader, Selection};
use evo_ui::{ClipboardRequest, CommandRequest, Effect, Message, Notice, Value};

use crate::core::{Core, Env, edit_origin, snap};
use crate::history::GroupKind;

impl Core {
    pub(crate) fn undo(&mut self, env: &Env<'_>) {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        let doc = self.main_mut();
        let from = doc.history.state_id();
        let Some((cs, sel)) = doc.history.undo() else {
            self.info("notice-nothing-to-undo");
            return;
        };
        doc.apply(&cs);
        doc.last_edit = Some(env.now);
        if let Some((eol, mixed)) = doc.history.eol_after_move(from) {
            (doc.eol, doc.eol_mixed) = (eol, mixed);
        }
        self.after_change(&cs, sel, env);
        self.after_history_move();
    }

    pub(crate) fn redo(&mut self, env: &Env<'_>) {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        let doc = self.main_mut();
        let from = doc.history.state_id();
        let Some((cs, sel)) = doc.history.redo() else {
            self.info("notice-nothing-to-redo");
            return;
        };
        doc.apply(&cs);
        doc.last_edit = Some(env.now);
        if let Some((eol, mixed)) = doc.history.eol_after_move(from) {
            (doc.eol, doc.eol_mixed) = (eol, mixed);
        }
        self.after_change(&cs, sel, env);
        self.after_history_move();
    }

    /// undo / redo で保存した時点に戻ったら、スワップを消す。
    fn after_history_move(&mut self) {
        let doc = self.main();
        if !doc.is_modified() {
            let (id, v) = (doc.id, doc.version);
            self.delete_swap(id, v);
        }
    }

    pub(crate) fn copy(&mut self, cut: bool, env: &Env<'_>) {
        match self.context() {
            crate::commands::Context::Input => {
                self.input_copy(cut, env);
                return;
            }
            crate::commands::Context::Palette => {
                self.palette_copy(cut);
                return;
            }
            _ => {}
        }
        let copied = if self.column_state().is_some() {
            self.column_copy()
        } else {
            let sel = self.cur_view().selection.clone();
            let text = &self.cur_doc().text;
            let mut parts: Vec<String> = sel
                .ranges()
                .iter()
                .filter(|r| !r.is_empty())
                .map(|r| {
                    self.table_copied(&r.as_std())
                        .unwrap_or_else(|| text.slice_to_string(r.as_std()))
                })
                .collect();
            self.column_clip = None;
            match parts.len() {
                0 => None,
                1 => parts.pop(),
                _ => Some(parts.join(self.main().eol.as_str())),
            }
        };
        let Some(copied) = copied else {
            // 選択がないときは何もしない (05 §3.3)
            return;
        };
        self.emit_ui(Effect::Clipboard(ClipboardRequest::Write(copied)));
        if cut {
            if self.cur_doc().is_editable() {
                self.replace_selection("", GroupKind::Other, Origin::User, env);
            } else {
                self.read_only_notice();
            }
        }
    }

    pub(crate) fn newline(&mut self, env: &Env<'_>) {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        let eol = self.main().eol.as_str().to_string();
        self.main_mut().history.seal();
        // 表の間は、セルの中の改行にする (04 §2.5)
        if self.in_table() || !self.doc_settings(self.main()).auto_indent {
            self.replace_selection(&eol, GroupKind::Other, Origin::User, env);
            return;
        }
        // 行の頭からカーソルまでの空白とタブを、次の行に引き継ぐ (04 §2.1.1)
        let sel = self.cur_view().selection.clone();
        let text = self.main().text.clone();
        let unit = self.doc_settings(self.main()).indent_unit();
        let mut edits: Vec<Edit> = Vec::new();
        let mut after = Vec::new();
        let mut delta = 0isize;
        for r in sel.ranges() {
            let start = r.start();
            let line = text.line_of(start);
            let head = text.line_start(line);
            let mut end = head;
            while end < start && matches!(text.byte(end), b' ' | b'\t') {
                end += 1;
            }
            let mut new = format!("{eol}{}", text.slice_to_string(head..end));
            // 括弧の組の間なら、間の行を1段深くし、閉じる側をその次の行へ送る (04 §2.1.3)
            let mut tail = 0;
            if r.is_empty() && self.between_brackets(self.main(), start) {
                tail = new.len();
                new = format!("{new}{unit}{new}");
            }
            // 空白だけの行の終わりなら、空白を次の行へ移す (前のカーソルの編集とは重ねない)
            let blank = r.is_empty() && end == start && start == text.line_end(line);
            let from = if blank && edits.last().is_none_or(|e| e.range.end <= head) {
                head
            } else {
                start
            };
            delta += new.len() as isize - (r.end() - from) as isize;
            after.push(Range::point((r.end() as isize + delta) as usize - tail));
            edits.push(Edit::new(from..r.end(), new));
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let after = Selection::new(after, sel.primary_index());
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    pub(crate) fn delete(&mut self, forward: bool, word: bool, env: &Env<'_>) {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        let sel = self.cur_view().selection.clone();
        let text = self.main().text.clone();
        let target = |h: usize| match (forward, word) {
            (true, false) => evo_text::next_grapheme_boundary(&text, h),
            (false, false) => evo_text::prev_grapheme_boundary(&text, h),
            (true, true) => evo_text::next_word_boundary(&text, h),
            (false, true) => evo_text::prev_word_boundary(&text, h),
        };
        if self.table_delete(&target, env) {
            return;
        }
        let mut edits = Vec::new();
        for r in sel.ranges() {
            if !r.is_empty() {
                edits.push(Edit::new(r.as_std(), ""));
                continue;
            }
            let h = r.head;
            if !forward && !word && self.between_auto_pair(h) {
                // 自動で入れた組の間では、両方を消す (04 §2.1.3)
                edits.push(Edit::new(h - 1..h + 1, ""));
                continue;
            }
            let other = target(h);
            if other != h {
                edits.push(Edit::new(h.min(other)..h.max(other), ""));
            }
        }
        if edits.is_empty() {
            return;
        }
        // 複数カーソルで消す範囲が重なったら、まとめる (04 §2.2)
        edits.sort_by_key(|e| e.range.start);
        let mut merged: Vec<Edit> = Vec::with_capacity(edits.len());
        for e in edits {
            match merged.last_mut() {
                Some(last) if e.range.start <= last.range.end => {
                    last.range.end = last.range.end.max(e.range.end);
                }
                _ => merged.push(e),
            }
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, merged);
        // 選択は前から並ぶので、変更を1回なぞるだけで写せる
        let mut mapper = cs.mapper();
        let after = Selection::new(
            sel.ranges()
                .iter()
                .map(|r| Range::point(mapper.map(r.start(), evo_text::Assoc::Before)))
                .collect(),
            sel.primary_index(),
        );
        // 削除は続けて押したときにまとめる (入力と同じ扱い)
        self.apply_change(cs, after, GroupKind::Typing, env);
    }

    pub(crate) fn indent(&mut self, outdent: bool, env: &Env<'_>) {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        let sel = self.cur_view().selection.clone();
        let text = self.main().text.clone();
        let ds = self.doc_settings(self.main());
        let tab = ds.indent_width.max(1) as usize;
        let unit = ds.indent_unit();
        let multi_line = sel
            .ranges()
            .iter()
            .any(|r| !r.is_empty() && text.line_of(r.start()) != text.line_of(r.end()));
        if outdent || multi_line {
            self.open_selected_folds(env);
        } else {
            // 選択が1行の中ならタブ (または次のタブ位置までの空白) を入れる。カーソルごとに桁を見る
            let texts: Vec<String> = if ds.insert_spaces {
                let opts = self.display_options();
                let doc = self.main();
                let mut cols = doc.cols(&opts);
                let reader = Reader::new(&text);
                let m = env.layout.measure();
                let step = m.tab_unit(tab as u32);
                sel.ranges()
                    .iter()
                    .map(|r| {
                        let col = cols.column_at(&reader, r.start(), &opts, m).col;
                        " ".repeat(m.blanks(step - col % step))
                    })
                    .collect()
            } else {
                vec!["\t".to_string(); sel.ranges().len()]
            };
            let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
            self.main_mut().history.seal();
            self.replace_each(&refs, GroupKind::Other, Origin::User, env);
            return;
        }
        // 選択がかかる行の頭に入れる、または頭から1段消す
        let mut edits = Vec::new();
        let reader = Reader::new(&text);
        for (first, last) in crate::multicursor::line_blocks(&text, &sel) {
            for line in first..=last {
                let LineSpan { start, end, .. } = reader.line(line);
                if outdent {
                    let mut i = start;
                    while i < end && i - start < tab {
                        match reader.byte(i) {
                            b'\t' => {
                                i += 1;
                                break;
                            }
                            b' ' => i += 1,
                            _ => break,
                        }
                    }
                    if i > start {
                        edits.push(Edit::new(start..i, ""));
                    }
                } else if end > start {
                    edits.push(Edit::new(start..start, unit.clone()));
                }
            }
        }
        if edits.is_empty() {
            return;
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let after = crate::lineops::map_selection(&sel, &cs);
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    /// `edit.apply` (ADR-0045): 変更セットと元にした版番号を受け取り、版が古ければ断る。
    pub(crate) fn cmd_apply(&mut self, req: &CommandRequest, env: &Env<'_>) {
        let args = &req.args;
        let version = args.get("version").and_then(Value::as_i64);
        let doc = self.main();
        if version != Some(doc.version as i64) {
            self.warn(Message::new("notice-apply-stale"));
            return;
        }
        if !doc.is_editable() {
            self.read_only_notice();
            return;
        }
        let len = doc.text.len_bytes();
        let mut edits = Vec::new();
        if let Some(Value::Array(items)) = args.get("edits") {
            for it in items {
                let s = it.get("start").and_then(Value::as_i64);
                let e = it.get("end").and_then(Value::as_i64);
                let t = it.get("text").and_then(Value::as_str);
                match (s, e, t) {
                    (Some(s), Some(e), Some(t))
                        if 0 <= s
                            && s <= e
                            && (e as usize) <= len
                            && doc.text.is_char_boundary(s as usize)
                            && doc.text.is_char_boundary(e as usize) =>
                    {
                        edits.push(Edit::new(s as usize..e as usize, t));
                    }
                    _ => {
                        self.warn(Message::new("notice-apply-invalid"));
                        return;
                    }
                }
            }
        }
        edits.sort_by_key(|e| e.range.start);
        if edits.windows(2).any(|w| w[0].range.end > w[1].range.start) {
            self.warn(Message::new("notice-apply-invalid"));
            return;
        }
        let cs = ChangeSet::from_edits(&doc.text, edit_origin(req.origin), edits);
        let sel = self.cur_view().selection.map(&cs);
        self.main_mut().history.seal();
        self.apply_change(cs, sel, GroupKind::Other, env);
        self.main_mut().history.seal();
    }

    /// カーソルの移動と選択 (`cursor.*`、`select.*`)。
    pub(crate) fn cursor_command(&mut self, id: &str, env: &Env<'_>) {
        let (extend, what) = match id.split_once('.') {
            Some(("select", w)) => (true, w),
            Some((_, w)) => (false, w),
            None => return,
        };
        if self.column_move(what, env) {
            return;
        }
        let text = self.cur_doc().text.clone();
        let opts = self.display_options();
        let m = env.layout.measure();
        let hidden = self.hidden(self.cur_view());
        let rows = self.pane().rows.max(2) as usize - 1;
        let sel = self.cur_view().selection.clone();
        // 縦の移動で覚える桁は、カーソルが1つのときだけ使う (複数ならそれぞれの桁で動く)
        let single = sel.ranges().len() == 1;
        let sticky = self.cur_view().sticky_col.filter(|_| single);
        let unknown = std::cell::Cell::new(false);
        let mut new_sticky = None;
        let wrap = self.wrap_options(self.cur_view());
        let doc = self.cur_doc();
        let mut cols = doc.cols(&opts);
        let len = text.len_bytes();
        // カーソルは前から並ぶので、続けて読む窓口を使う (ADR-0114)
        let reader = Reader::new(&text);
        let lines = text.len_lines();
        let ranges: Vec<Range> = sel
            .ranges()
            .iter()
            .map(|r| {
                let h = r.head.min(len);
                // 選択があるときの左右は、選択の端へ縮める
                if !extend && !r.is_empty() {
                    match what {
                        "left" => return Range::point(r.start()),
                        "right" => return Range::point(r.end()),
                        _ => {}
                    }
                }
                let moved = |to: usize| {
                    if extend {
                        Range::new(r.anchor, to)
                    } else {
                        Range::point(to)
                    }
                };
                let mut vertical =
                    |delta: isize, sticky: Option<u32>, new_sticky: &mut Option<u32>| {
                        if let Some(wo) = &wrap {
                            // 折り返すときは表示行で動く
                            let (pos, col) = self.vertical_rows(wo, h, delta, sticky, env);
                            *new_sticky = Some(col);
                            return pos;
                        }
                        let line = reader.line_of(h);
                        let col =
                            sticky.unwrap_or_else(|| cols.column_at(&reader, h, &opts, m).col);
                        *new_sticky = Some(col);
                        let (target, moved) = hidden.step(line, delta, lines);
                        if moved < delta.unsigned_abs() {
                            return if delta < 0 { 0 } else { hidden.end(&text) };
                        }
                        cols.pos_at_column(&reader, target, col, &opts, m)
                    };
                let head = match what {
                    "left" => evo_text::prev_grapheme_boundary(&text, h),
                    "right" => evo_text::next_grapheme_boundary(&text, h),
                    "up" => vertical(-1, sticky, &mut new_sticky),
                    "down" => vertical(1, sticky, &mut new_sticky),
                    "page_up" => vertical(-(rows as isize), sticky, &mut new_sticky),
                    "page_down" => vertical(rows as isize, sticky, &mut new_sticky),
                    "line_start" => {
                        // 行頭の空白の後ろと、行の先頭を行き来する
                        let LineSpan { start, end, .. } = reader.line(reader.line_of(h));
                        // 折り返した続きの表示行では、先に表示行の頭へ (04 §2.1.2)
                        if let Some(wo) = &wrap {
                            let row = evo_text::wrap::row_of(&text, h, &opts, m, wo).start;
                            if row > start && h > row {
                                return moved(row);
                            }
                        }
                        let mut first = start;
                        while first < end && matches!(reader.byte(first), b' ' | b'\t') {
                            first += 1;
                        }
                        if h == first { start } else { first }
                    }
                    "line_end" => {
                        // 続きのある表示行では、先に表示行の最後の文字の前へ (境目の位置は次の
                        // 表示行に描くため。04 §2.1.2)
                        if let Some(wo) = &wrap {
                            let row = evo_text::wrap::row_of(&text, h, &opts, m, wo);
                            let last = evo_text::prev_grapheme_boundary(&text, row.end);
                            if !row.last && h < last {
                                return moved(last);
                            }
                        }
                        reader.line_end(reader.line_of(h))
                    }
                    "word_left" => evo_text::prev_word_boundary(&text, h),
                    "word_right" => evo_text::next_word_boundary(&text, h),
                    "doc_start" => 0,
                    "doc_end" => len,
                    _ => {
                        unknown.set(true);
                        h
                    }
                };
                // 左右と単語ごとの移動は、閉じた折りたたみの向こう側へ移る (04 §2.4)
                let head = match what {
                    "left" | "right" | "word_left" | "word_right" => {
                        match hidden.sides(&text, head) {
                            Some((before, _)) if head < h => before,
                            Some((_, after)) => after.unwrap_or(h),
                            None => head,
                        }
                    }
                    _ => head,
                };
                moved(snap(&text, head))
            })
            .collect();
        drop(cols);
        if unknown.get() {
            self.no_handler(id);
            return;
        }
        let primary = sel.primary_index();
        {
            let v = self.cur_view_mut();
            v.selection = Selection::new(ranges, primary);
            v.sticky_col = new_sticky.filter(|_| single);
        }
        if matches!(what, "page_up" | "page_down") && wrap.is_some() {
            let view = self.active_view();
            let n = if what == "page_up" {
                -(rows as i64)
            } else {
                rows as i64
            };
            self.scroll_rows(view, n, env);
        } else if matches!(what, "page_up" | "page_down") {
            let v = self.cur_view_mut();
            let n = if what == "page_up" {
                -(rows as isize)
            } else {
                rows as isize
            };
            v.scroll_line = hidden.step(v.scroll_line, n, text.len_lines()).0;
        }
        self.main_mut().history.seal();
        self.ensure_visible(env);
        self.redraw = true;
    }

    pub(crate) fn notice_info(&mut self, m: Message) {
        self.notify(Notice::info(m));
    }
}

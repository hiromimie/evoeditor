//! 差分のビューの操作 (05 §2.6。v0.2 の 6)。左右並びとインラインの切り替え、
//! ハンクの移動、ハンクを左に合わせる操作。

use evo_text::{ChangeSet, Edit, Origin, Selection};
use evo_ui::Message;

use crate::core::{Core, Env};
use crate::diff::{LineKind, hunk_at, hunk_starts};
use crate::history::GroupKind;

impl Core {
    /// 前に出ているビューが左右並びの差分のビューか。
    pub(crate) fn side_by_side(&self) -> bool {
        let v = self.cur_view();
        !v.diff_inline && self.cur_doc().diff_extra.is_some()
    }

    /// `diff.toggle_layout`: 左右並びとインラインを切り替える。見ている行は保つ。
    pub(crate) fn diff_toggle_layout(&mut self, env: &Env<'_>) {
        let Some(extra) = self.cur_doc().diff_extra.clone() else {
            return;
        };
        let v = self.cur_view_mut();
        if v.diff_inline {
            v.scroll_line = extra.row_of.get(v.scroll_line).copied().unwrap_or(0);
        } else {
            v.scroll_line = extra
                .rows
                .get(v.scroll_line)
                .and_then(|(a, b)| a.or(*b))
                .unwrap_or(0);
        }
        v.diff_inline = !v.diff_inline;
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 左右並びの差分のビューで、主カーソルが見えるように縦の基準 (左右並びの行) を動かす。
    pub(crate) fn ensure_visible_rows(&mut self, rows: usize) {
        let Some(extra) = self.cur_doc().diff_extra.as_ref() else {
            return;
        };
        let text = &self.cur_doc().text;
        let head = self
            .cur_view()
            .selection
            .primary()
            .head
            .min(text.len_bytes());
        let row = extra.row_of.get(text.line_of(head)).copied().unwrap_or(0);
        let v = self.cur_view_mut();
        if row < v.scroll_line {
            v.scroll_line = row;
        } else if row >= v.scroll_line + rows {
            v.scroll_line = row + 1 - rows;
        }
    }

    /// `diff.next_hunk`、`diff.previous_hunk`。
    pub(crate) fn diff_step_hunk(&mut self, forward: bool, env: &Env<'_>) {
        let Some(kinds) = self.cur_doc().diff_lines.as_ref() else {
            return;
        };
        let kinds: Vec<LineKind> = kinds.iter().map(|k| k.0).collect();
        let text = self.cur_doc().text.clone();
        let line = text.line_of(self.cur_view().selection.primary().head);
        let starts = hunk_starts(&kinds);
        let target = if forward {
            starts.iter().copied().find(|&s| s > line)
        } else {
            let cur = hunk_at(&kinds, line).map_or(line, |r| r.start);
            starts.iter().copied().rev().find(|&s| s < cur)
        };
        let Some(t) = target else {
            self.notice_info(Message::new(if forward {
                "notice-diff-last-hunk"
            } else {
                "notice-diff-first-hunk"
            }));
            return;
        };
        self.cur_view_mut().selection = Selection::point(text.line_start(t));
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// `diff.revert_hunk` (`diff.apply_hunk` も同じ): カーソルのあるハンクの右 (編集できる側) を、
    /// 左 (比べた相手) に合わせる。1回の編集で、元の文書の undo で戻せる。
    pub(crate) fn diff_revert_hunk(&mut self, env: &Env<'_>) {
        let view = self.cur_view().clone();
        let (Some(source), Some(lines), Some(extra)) = (
            view.source,
            self.cur_doc().diff_lines.clone(),
            self.cur_doc().diff_extra.clone(),
        ) else {
            return;
        };
        let dtext = self.cur_doc().text.clone();
        let line = dtext.line_of(view.selection.primary().head);
        let kinds: Vec<LineKind> = lines.iter().map(|k| k.0).collect();
        let Some(h) = hunk_at(&kinds, line) else {
            self.notice_info(Message::new("notice-diff-no-hunk"));
            return;
        };
        let Some(src) = self.docs.get(&source) else {
            return;
        };
        if !src.is_editable() {
            self.read_only_notice();
            return;
        }
        let stext = src.text.clone();
        // 左の行 (削除) の本文
        let mut left = String::new();
        for l in h.clone() {
            if kinds[l] == LineKind::Removed {
                left.push_str(
                    &dtext.slice_to_string(dtext.line_start(l)..dtext.line_end_with_eol(l)),
                );
            }
        }
        // 右の行 (追加) の、元の文書での範囲 (行番号は 1 から)
        let added: Vec<usize> = h
            .clone()
            .filter(|&l| kinds[l] == LineKind::Added)
            .filter_map(|l| lines[l].1.1)
            .collect();
        let (start, end) = match (added.first(), added.last()) {
            (Some(&a), Some(&b)) => (
                stext.line_start(a - 1),
                if b < stext.len_lines() {
                    stext.line_start(b)
                } else {
                    stext.len_bytes()
                },
            ),
            _ => {
                // 削除だけのハンク: 後ろの同じ行の前に入れる
                let at = lines
                    .get(h.end)
                    .and_then(|x| x.1.1)
                    .map_or(stext.len_bytes(), |n| stext.line_start(n - 1));
                (at, at)
            }
        };
        let ends_with_eol = |s: &str| s.ends_with('\n') || s.ends_with('\r');
        if end == stext.len_bytes() && !ends_with_eol(&stext.slice_to_string(0..end)) {
            // 最後の行に改行がない文書: 差分の一時ビューが足した改行を付けない
            if ends_with_eol(&left) {
                let cut = if left.ends_with("\r\n") { 2 } else { 1 };
                left.truncate(left.len() - cut);
            }
            if start == end && start > 0 && !left.is_empty() {
                left.insert_str(0, src.eol.as_str());
            }
        }
        let cs = ChangeSet::from_edits(&stext, Origin::User, vec![Edit::new(start..end, &left)]);
        if cs.is_identity() {
            return;
        }
        let sel = Selection::point(start + left.len());
        let doc = self.docs.get_mut(&source).expect("文書がある");
        let protected = doc.saved_state;
        doc.history.seal();
        doc.history.record(
            cs.clone(),
            Selection::point(start),
            sel.clone(),
            GroupKind::Other,
            env.now,
            protected,
        );
        doc.history.seal();
        doc.apply(&cs);
        doc.last_edit = Some(env.now);
        self.with_doc(source, |c| c.after_change(&cs, sel, env));
        // 比べ直して、差分のビューを同じあたりで開き直す
        self.rediff(source, extra.other.clone(), h.start);
    }
}

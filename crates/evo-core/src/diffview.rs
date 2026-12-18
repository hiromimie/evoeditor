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

    /// `diff.revert_hunk`、`diff.apply_hunk`、`diff.take_left` (`into_left` が偽): カーソルのある
    /// ハンクの右を左に合わせる。`diff.take_right` (`into_left` が真): 左を右に合わせる (左も
    /// 編集できる比べ方だけ)。1回の編集で、編集した文書の undo で戻せる。
    pub(crate) fn diff_take_hunk(&mut self, into_left: bool, env: &Env<'_>) {
        let vid = self.active_view();
        let view = self.cur_view().clone();
        let (Some(right), Some(lines), Some(extra)) = (
            view.source,
            self.cur_doc().diff_lines.clone(),
            self.cur_doc().diff_extra.clone(),
        ) else {
            return;
        };
        let target = if into_left {
            match extra.other {
                crate::jobs::DiffSource::Document(l) => l,
                _ => {
                    self.notice_info(Message::new("notice-diff-left-readonly"));
                    return;
                }
            }
        } else {
            right
        };
        let dtext = self.cur_doc().text.clone();
        let line = dtext.line_of(view.selection.primary().head);
        let kinds: Vec<LineKind> = lines.iter().map(|k| k.0).collect();
        let Some(h) = hunk_at(&kinds, line) else {
            self.notice_info(Message::new("notice-diff-no-hunk"));
            return;
        };
        let Some(src) = self.docs.get(&target) else {
            return;
        };
        if !src.is_editable() {
            self.read_only_notice();
            return;
        }
        let stext = src.text.clone();
        let (start, end, from) = hunk_edit(&dtext, &lines, h, &stext, into_left, src.eol);
        let cs = ChangeSet::from_edits(&stext, Origin::User, vec![Edit::new(start..end, &from)]);
        if cs.is_identity() {
            return;
        }
        let sel = Selection::point(start + from.len());
        let doc = self.docs.get_mut(&target).expect("文書がある");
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
        self.with_doc(target, |c| c.after_change(&cs, sel, env));
        // 比べ直して、差分のビューを同じあたりに保つ
        self.diff_refresh_job(vid);
    }
}

/// 差分のビューのハンクを、片側の本文に当てる編集 (置き換える範囲と、入れる文字列)。
/// `into_left` が真なら左の本文 (`stext`) に右の行を入れ、偽なら右の本文に左の行を入れる。
pub(crate) fn hunk_edit(
    dtext: &evo_text::Text,
    lines: &[crate::document::DiffLineInfo],
    h: std::ops::Range<usize>,
    stext: &evo_text::Text,
    into_left: bool,
    eol: evo_text::Eol,
) -> (usize, usize, String) {
    let kinds: Vec<LineKind> = lines.iter().map(|k| k.0).collect();
    // 取り込む側の行の種類と、置き換える側の行の種類
    let (from_kind, to_kind) = if into_left {
        (LineKind::Added, LineKind::Removed)
    } else {
        (LineKind::Removed, LineKind::Added)
    };
    let num = |l: usize| {
        if into_left {
            lines[l].1.0
        } else {
            lines[l].1.1
        }
    };
    let mut from = String::new();
    for l in h.clone() {
        if kinds[l] == from_kind {
            from.push_str(&dtext.slice_to_string(dtext.line_start(l)..dtext.line_end_with_eol(l)));
        }
    }
    // 置き換える行の、文書での範囲 (行番号は 1 から)
    let replaced: Vec<usize> = h
        .clone()
        .filter(|&l| kinds[l] == to_kind)
        .filter_map(num)
        .collect();
    let (start, end) = match (replaced.first(), replaced.last()) {
        (Some(&a), Some(&b)) => (
            stext.line_start(a - 1),
            if b < stext.len_lines() {
                stext.line_start(b)
            } else {
                stext.len_bytes()
            },
        ),
        _ => {
            // 置き換える行がないハンク: 後ろの同じ行の前に入れる
            let at = (h.end < lines.len())
                .then(|| num(h.end))
                .flatten()
                .map_or(stext.len_bytes(), |n| stext.line_start(n - 1));
            (at, at)
        }
    };
    let ends_with_eol = |s: &str| s.ends_with('\n') || s.ends_with('\r');
    if end == stext.len_bytes() && !ends_with_eol(&stext.slice_to_string(0..end)) {
        // 最後の行に改行がない文書: 差分の一時ビューが足した改行を付けない
        if ends_with_eol(&from) {
            let cut = if from.ends_with("\r\n") { 2 } else { 1 };
            from.truncate(from.len() - cut);
        }
        if start == end && start > 0 && !from.is_empty() {
            from.insert_str(0, eol.as_str());
        }
    }
    (start, end, from)
}

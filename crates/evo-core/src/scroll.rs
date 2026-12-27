//! 折り返しとスクロールの基準 (05 §4.3、§4.5。ADR-0033、ADR-0052)。
//!
//! 折り返すビューは、先頭に見えている表示行を「論理行＋行の中のバイト位置」で持つ。
//! 幅が変わったり本文が変わったりして、その位置が表示行の始まりでなくなったら、
//! その位置を含む表示行の始まりに直してから使う。

use evo_text::wrap::{Row, WrapOptions, col_in_row, pos_in_row, row_of};
use evo_ui::ViewId;

use crate::core::{Core, Env};
use crate::document::View;

impl Core {
    /// ビューの折り返しの設定。折り返さないなら `None`。
    pub(crate) fn wrap_options(&self, view: &View) -> Option<WrapOptions> {
        // 差分のビューと表の表示では折り返さない (05 §2.6、04 §2.5)
        let flat = |d: &crate::document::Document| d.is_diff() || d.table.is_some();
        if !view.wrap || self.docs.get(&view.doc).is_some_and(flat) {
            return None;
        }
        let width = self.pane_of(view.id).map_or(80, |p| p.width).max(1);
        let s = self.docs.get(&view.doc).map_or_else(
            || self.settings.for_language(None),
            |d| self.doc_settings(d),
        );
        Some(WrapOptions {
            width,
            kinsoku: s.kinsoku,
            indent: s.wrap_indent,
        })
    }

    /// 新しいビュー。折り返しなどの既定は設定から取る。
    pub(crate) fn new_view(&self, id: ViewId, doc: crate::jobs::DocId) -> View {
        let mut v = View::new(id, doc);
        let ds = self.docs.get(&doc).map_or_else(
            || self.settings.for_language(None),
            |d| self.doc_settings(d),
        );
        v.wrap = ds.wrap;
        v.show_whitespace = ds.show_whitespace;
        v
    }

    /// 先頭に見えている表示行 (折り返すビューだけ)。
    pub(crate) fn anchor_row(&self, view: &View, env: &Env<'_>) -> Row {
        let Some(doc) = self.docs.get(&view.doc) else {
            return Row {
                line: 0,
                start: 0,
                end: 0,
                last: true,
                indent: 0,
            };
        };
        let text = &doc.text;
        let line = view.scroll_line.min(text.len_lines().saturating_sub(1));
        // 折りたたみで隠れた行なら、見出しの行から
        let shown = self.hidden(view).shown(line);
        let off = if shown == line { view.scroll_off } else { 0 };
        let pos = (text.line_start(shown) + off).min(text.line_end(shown));
        let wo = self.wrap_options(view).unwrap_or(WrapOptions {
            width: u32::MAX,
            kinsoku: false,
            indent: false,
        });
        row_of(
            text,
            pos,
            &self.display_options_of(doc),
            env.layout.measure(),
            &wo,
        )
    }

    /// 折り返すビューで、主カーソルが見えるように基準を動かす。
    pub(crate) fn ensure_visible_wrapped(&mut self, wo: &WrapOptions, rows: usize, env: &Env<'_>) {
        let opts = self.display_options();
        let m = env.layout.measure();
        let view = self.cur_view().clone();
        let text = self.cur_doc().text.clone();
        let head = view.selection.primary().head.min(text.len_bytes());
        let cur = row_of(&text, head, &opts, m, wo);
        let anchor = self.anchor_row(&view, env);
        let hidden = self.hidden(&view);
        let set = |core: &mut Core, r: &Row| {
            let start = text.line_start(r.line);
            let v = core.cur_view_mut();
            v.scroll_line = r.line;
            v.scroll_off = r.start - start;
            v.scroll_col = 0;
        };
        if (cur.line, cur.start) < (anchor.line, anchor.start) {
            set(self, &cur);
            return;
        }
        // 基準からカーソルの表示行まで、画面の行数の分だけ数える
        let mut r = anchor;
        for _ in 0..rows {
            if (r.line, r.start) == (cur.line, cur.start) {
                set(self, &anchor);
                return;
            }
            match hidden.next_row(&text, &r, &opts, m, wo) {
                Some(n) => r = n,
                None => break,
            }
        }
        // 見えていない: カーソルの表示行が一番下に来るように、上へ数える
        let (top, _) = hidden.step_rows(&text, &cur, -(rows as i64 - 1).max(0), &opts, m, wo);
        set(self, &top);
    }

    /// 折り返すビューの基準を、表示行で `n` 行動かす。
    pub(crate) fn scroll_rows(&mut self, view: ViewId, n: i64, env: &Env<'_>) {
        let Some(v) = self.views.get(&view).cloned() else {
            return;
        };
        let Some(wo) = self.wrap_options(&v) else {
            return;
        };
        let Some(doc) = self.docs.get(&v.doc) else {
            return;
        };
        let text = doc.text.clone();
        let opts = self.display_options_of(doc);
        let m = env.layout.measure();
        let (r, _) = self
            .hidden(&v)
            .step_rows(&text, &self.anchor_row(&v, env), n, &opts, m, &wo);
        if let Some(v) = self.views.get_mut(&view) {
            v.scroll_line = r.line;
            v.scroll_off = r.start - text.line_start(r.line);
        }
    }

    /// 折り返すビューで、`head` から表示行で `delta` 行動いた位置。`col` は保つ表示桁。
    /// 戻り値は (位置, 保つ表示桁)。
    pub(crate) fn vertical_rows(
        &self,
        wo: &WrapOptions,
        head: usize,
        delta: isize,
        sticky: Option<u32>,
        env: &Env<'_>,
    ) -> (usize, u32) {
        let opts = self.display_options();
        let m = env.layout.measure();
        let text = &self.cur_doc().text;
        let r = row_of(text, head, &opts, m, wo);
        let col = sticky.unwrap_or_else(|| col_in_row(text, &r, head, &opts, m));
        let hidden = self.hidden(self.cur_view());
        let (to, moved) = hidden.step_rows(text, &r, delta as i64, &opts, m, wo);
        if moved < delta.unsigned_abs() as u64 {
            // 文書の端を越えたら、先頭か末尾へ
            return (if delta > 0 { hidden.end(text) } else { 0 }, col);
        }
        (pos_in_row(text, &to, col, &opts, m), col)
    }

    /// `view.toggle_whitespace`: 前に出ているビューの空白の可視化を切り替える。
    pub(crate) fn toggle_whitespace(&mut self) {
        let v = self.cur_view_mut();
        v.show_whitespace = !v.show_whitespace;
        self.redraw = true;
    }

    /// `view.toggle_wrap`: 前に出ているビューの折り返しを切り替える。
    pub(crate) fn toggle_wrap(&mut self, env: &Env<'_>) {
        if self.in_table() {
            self.info("notice-table-no-wrap");
            return;
        }
        let v = self.cur_view_mut();
        v.wrap = !v.wrap;
        v.scroll_off = 0;
        v.scroll_col = 0;
        self.ensure_visible(env);
        self.redraw = true;
    }
}

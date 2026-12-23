//! タブと分割の操作 (05 §2.5.3、§2.5.4。ADR-0053)。

use evo_ui::{PaneId, SplitDir, Value, ViewId};

use crate::core::{Core, Env};
use crate::jobs::DocId;
use crate::ui::Pending;
use crate::workspace::Pane;

impl Core {
    /// ビューのタブを前に出し、その区画にフォーカスを移す。
    pub(crate) fn show_view(&mut self, vid: ViewId) {
        let found = self
            .panes
            .iter()
            .find_map(|(id, p)| p.tabs.iter().position(|t| *t == vid).map(|i| (*id, i)));
        if let Some((pane, i)) = found {
            self.focus = pane;
            self.pane_mut().active = i;
            self.redraw = true;
        }
    }

    /// 文書を表示しているタブを前に出す (前に出ている区画のものを優先する)。
    pub(crate) fn show_document(&mut self, doc: DocId) {
        if self.cur_view().doc == doc || self.cur_view().source == Some(doc) {
            return;
        }
        let mut order = vec![self.focus];
        order.extend(crate::workspace::panes(&self.layout));
        for pane in order {
            let Some(p) = self.panes.get(&pane) else {
                continue;
            };
            if let Some(v) = p
                .tabs
                .iter()
                .copied()
                .find(|v| self.views.get(v).is_some_and(|v| v.doc == doc))
            {
                self.show_view(v);
                return;
            }
        }
    }

    /// 新規 (`file.new`)。名前のない文書を新しいタブで開く。
    pub(crate) fn cmd_new(&mut self, env: &Env<'_>) {
        let doc = self.new_document();
        let vid = ViewId(self.alloc());
        self.views.insert(vid, self.new_view(vid, doc));
        self.open_tab(vid);
        self.ensure_visible(env);
    }

    /// タブを閉じる (`tab.close`)。ほかに同じ文書を表示するビューがなく、未保存の変更があれば尋ねる。
    pub(crate) fn close_tab(&mut self, view: Option<ViewId>, env: &Env<'_>) {
        self.target = None;
        let vid = view.unwrap_or_else(|| self.active_view());
        let Some(v) = self.views.get(&vid) else {
            return;
        };
        let doc = v.doc;
        if self.needs_ask_before_close(vid) {
            self.show_view(vid);
            self.with_doc(doc, |c| c.ask_save_before(Pending::CloseView(vid), env));
            return;
        }
        self.discarded.remove(&doc);
        self.close_view(vid);
        self.ensure_visible(env);
    }

    /// ビューを閉じる前に尋ねる必要があるか。
    fn needs_ask_before_close(&self, vid: ViewId) -> bool {
        let Some(v) = self.views.get(&vid) else {
            return false;
        };
        if v.source.is_some() {
            return false; // 差分のビュー
        }
        let others = self
            .views
            .values()
            .any(|o| o.id != vid && (o.doc == v.doc || o.source == Some(v.doc)));
        let d = &self.docs[&v.doc];
        !others && d.is_modified() && !d.is_loading() && !self.discarded.contains(&v.doc)
    }

    /// 次のタブ、前のタブ。
    pub(crate) fn tab_step(&mut self, forward: bool) {
        let p = self.pane_mut();
        let n = p.tabs.len();
        if n > 1 {
            p.active = if forward {
                (p.active + 1) % n
            } else {
                (p.active + n - 1) % n
            };
        }
        self.redraw = true;
    }

    /// 分割する (`view.split_right`、`view.split_down`)。前に出ているビューの文書を新しい区画で開く。
    pub(crate) fn split_view(&mut self, dir: SplitDir, env: &Env<'_>) {
        self.target = None;
        let cur = self.cur_view().clone();
        let vid = ViewId(self.alloc());
        let mut view = self.new_view(vid, cur.doc);
        view.source = cur.source;
        view.selection = cur.selection.clone();
        view.scroll_line = cur.scroll_line;
        view.folds = cur.folds.clone();
        view.scroll_col = cur.scroll_col;
        view.scroll_off = cur.scroll_off;
        view.wrap = cur.wrap;
        view.show_whitespace = cur.show_whitespace;
        self.views.insert(vid, view);
        let pane = PaneId(self.alloc());
        let (rows, width) = (self.pane().rows, self.pane().width);
        self.panes.insert(pane, Pane::new(vid, rows, width));
        crate::workspace::split(&mut self.layout, self.focus, pane, dir);
        self.focus = pane;
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 次の区画、前の区画 (`view.focus_next`、`view.focus_previous`)。
    /// 出ているツリーも、区画の前に入れる (ツリー → 編集の区画の順。05 §2.7)。
    pub(crate) fn focus_step(&mut self, forward: bool) {
        let order = crate::workspace::panes(&self.layout);
        // 移る先の列。`None` はツリー
        let mut stops: Vec<Option<PaneId>> = Vec::new();
        if self.tree_shown() {
            stops.push(None);
        }
        stops.extend(order.iter().copied().map(Some));
        let cur = if self.tree_focused() {
            None
        } else {
            Some(self.focus)
        };
        let m = stops.len();
        if let Some(i) = stops.iter().position(|s| *s == cur) {
            let next = if forward {
                stops[(i + 1) % m]
            } else {
                stops[(i + m - 1) % m]
            };
            match next {
                None => self.tree_focus(),
                Some(p) => {
                    self.tree_unfocus();
                    self.focus = p;
                }
            }
        }
        self.redraw = true;
    }

    /// 区画を閉じる (`view.close_pane`)。中のタブを順に閉じ、尋ねるものがあればそこで止まる。
    pub(crate) fn close_pane(&mut self, pane: Option<PaneId>, env: &Env<'_>) {
        self.target = None;
        let pane = pane.unwrap_or(self.focus);
        loop {
            let Some(p) = self.panes.get(&pane) else {
                return;
            };
            let Some(&vid) = p.tabs.first() else {
                return;
            };
            if self.needs_ask_before_close(vid) {
                let doc = self.views[&vid].doc;
                self.show_view(vid);
                self.with_doc(doc, |c| c.ask_save_before(Pending::ClosePane(pane), env));
                return;
            }
            let last = p.tabs.len() == 1;
            let doc = self.views[&vid].doc;
            self.discarded.remove(&doc);
            self.close_view(vid);
            if last {
                break;
            }
        }
        self.ensure_visible(env);
    }

    /// ほかのタブを閉じる (`tab.close_others`)。`keep` のある区画の、ほかのタブを順に閉じ、
    /// 尋ねるものがあればそこで止まる (v0.6.9。04 §8.8)。
    pub(crate) fn close_other_tabs(&mut self, keep: Option<ViewId>, env: &Env<'_>) {
        self.target = None;
        let keep = keep.unwrap_or_else(|| self.active_view());
        loop {
            let other = self
                .panes
                .values()
                .find(|p| p.tabs.contains(&keep))
                .and_then(|p| p.tabs.iter().copied().find(|v| *v != keep));
            let Some(vid) = other else {
                break;
            };
            let doc = self.views[&vid].doc;
            if self.needs_ask_before_close(vid) {
                self.show_view(vid);
                self.with_doc(doc, |c| c.ask_save_before(Pending::CloseOthers(keep), env));
                return;
            }
            self.discarded.remove(&doc);
            self.close_view(vid);
        }
        self.show_view(keep);
        self.ensure_visible(env);
    }

    /// タブを前に出す (`tab.activate`。マウスで押したとき)。
    pub(crate) fn activate_tab(&mut self, args: &Value, env: &Env<'_>) {
        let Some(vid) = args
            .get("view")
            .and_then(Value::as_i64)
            .and_then(|v| u64::try_from(v).ok())
            .map(ViewId)
        else {
            return;
        };
        self.target = None;
        self.tree_unfocus();
        self.show_view(vid);
        self.ensure_visible(env);
    }

    // ---- 分割の大きさ (05 §2.13) ----

    /// 前に出ている区画を、1回分 (5%) 大きくか小さくする。
    pub(crate) fn resize_pane(&mut self, dir: SplitDir, grow: bool, env: &Env<'_>) {
        let delta = if grow { 50 } else { -50 };
        if crate::workspace::resize(&mut self.layout, self.focus, dir, delta) {
            self.ensure_visible(env);
        } else {
            self.info("notice-no-split-in-direction");
        }
        self.redraw = true;
    }

    /// すべての区画を等分にする。
    pub(crate) fn equalize_panes(&mut self, env: &Env<'_>) {
        crate::workspace::equalize(&mut self.layout);
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 境目を動かす (`view.set_split`。マウスのドラッグ)。
    pub(crate) fn set_split(&mut self, args: &Value) {
        let num = |v: Option<&Value>| {
            v.and_then(Value::as_i64)
                .and_then(|i| usize::try_from(i).ok())
        };
        let path: Option<Vec<usize>> = match args.get("path") {
            Some(Value::Array(a)) => a.iter().map(|v| num(Some(v))).collect(),
            _ => None,
        };
        let (Some(path), Some(index), Some(at)) =
            (path, num(args.get("index")), num(args.get("permille")))
        else {
            return;
        };
        let at = at.min(crate::workspace::WHOLE as usize) as u32;
        if crate::workspace::set_boundary(&mut self.layout, &path, index, at) {
            self.redraw = true;
        }
    }

    /// ビューを区画からつかむ (マウスで別の区画を押したとき)。
    pub(crate) fn focus_view(&mut self, vid: ViewId) -> bool {
        if self.active_view() == vid {
            return true;
        }
        let found = self
            .panes
            .iter()
            .find_map(|(id, p)| (p.active_view() == vid).then_some(*id));
        if let Some(pane) = found {
            self.focus = pane;
            self.redraw = true;
            return true;
        }
        false
    }
}

//! 戻る・進む (05 §2.12、ADR-0087)。離れた場所へ移る操作の前の位置を覚える。

use std::path::PathBuf;

use evo_text::{Range, Selection};

use crate::core::{Core, Env};
use crate::jobs::DocId;

/// 覚える位置の数。
const NAV_MAX: usize = 50;

/// 覚えた位置。
#[derive(Debug, Clone)]
pub(crate) struct Place {
    doc: DocId,
    /// 文書を閉じた後に開き直すためのパス。なければ、文書を閉じると戻れない
    path: Option<PathBuf>,
    line: usize,
    /// 行の中のバイト
    column: usize,
}

/// 戻る先と進む先。
#[derive(Debug, Default)]
pub(crate) struct NavState {
    back: Vec<Place>,
    forward: Vec<Place>,
    /// 最後に検索で移った先。ここからの検索は続きとみなし、位置を足さない
    found: Option<(DocId, Range)>,
}

fn push(list: &mut Vec<Place>, p: Place) {
    // 同じ行を続けて覚えない
    if list
        .last()
        .is_some_and(|q| q.doc == p.doc && q.line == p.line)
    {
        list.pop();
    }
    list.push(p);
    if list.len() > NAV_MAX {
        list.remove(0);
    }
}

impl Core {
    /// 文書の位置。始まりの空の文書は覚えない。
    fn place_at(&self, doc: DocId, pos: usize) -> Option<Place> {
        let d = self.docs.get(&doc)?;
        if d.is_pristine() {
            return None;
        }
        let pos = pos.min(d.text.len_bytes());
        let line = d.text.line_of(pos);
        Some(Place {
            doc,
            path: d.path.clone(),
            line,
            column: pos - d.text.line_start(line),
        })
    }

    fn place_here(&self) -> Option<Place> {
        let v = self.cur_view();
        self.place_at(v.doc, v.selection.primary().head)
    }

    /// 移る前の位置を覚える。進む先は捨てる。
    pub(crate) fn nav_push_at(&mut self, doc: DocId, pos: usize) {
        if let Some(p) = self.place_at(doc, pos) {
            push(&mut self.nav.back, p);
            self.nav.forward.clear();
        }
        self.nav.found = None;
    }

    /// 今の位置を覚える (移る操作の前に呼ぶ)。
    pub(crate) fn nav_push(&mut self) {
        let v = self.cur_view();
        let (doc, pos) = (v.doc, v.selection.primary().head);
        self.nav_push_at(doc, pos);
    }

    /// 検索で `from` から移る前に呼ぶ。続けて検索しているなら、始めの位置だけを残す。
    pub(crate) fn nav_search_from(&mut self, from: usize) {
        let v = self.cur_view();
        let here = (v.doc, v.selection.primary());
        if self.nav.found != Some(here) {
            self.nav_push_at(here.0, from);
        }
    }

    /// 検索で移った後に呼ぶ。
    pub(crate) fn nav_search_landed(&mut self) {
        let v = self.cur_view();
        self.nav.found = Some((v.doc, v.selection.primary()));
    }

    /// `cursor.back`。
    pub(crate) fn cursor_back(&mut self, env: &Env<'_>) {
        self.nav_step(false, env);
    }

    /// `cursor.forward`。
    pub(crate) fn cursor_forward(&mut self, env: &Env<'_>) {
        self.nav_step(true, env);
    }

    fn nav_step(&mut self, forward: bool, env: &Env<'_>) {
        let here = self.place_here();
        loop {
            let from = if forward {
                &mut self.nav.forward
            } else {
                &mut self.nav.back
            };
            let Some(mut to) = from.pop() else {
                self.info(if forward {
                    "notice-cursor-no-forward"
                } else {
                    "notice-cursor-no-back"
                });
                return;
            };
            // 名前が変わったり、名前が付いたりしていれば、今のパスを使う
            let open = self.docs.get(&to.doc);
            if let Some(d) = open {
                to.path = d.path.clone();
            } else if to.path.is_none() {
                continue; // 名前のない文書は、閉じると戻れない
            }
            if here
                .as_ref()
                .is_some_and(|h| h.doc == to.doc && h.line == to.line)
            {
                continue; // もうその行にいる
            }
            if let Some(h) = here {
                push(
                    if forward {
                        &mut self.nav.back
                    } else {
                        &mut self.nav.forward
                    },
                    h,
                );
            }
            self.nav.found = None;
            self.nav_go(to, env);
            return;
        }
    }

    fn nav_go(&mut self, to: Place, env: &Env<'_>) {
        if let Some(path) = to.path {
            self.jump_to(path, to.line, to.column, env);
            return;
        }
        if self.cur_view().doc != to.doc {
            let Some(v) = self.views.iter().find(|(_, v)| v.doc == to.doc) else {
                return;
            };
            let id = *v.0;
            self.show_view(id);
        }
        let text = &self.cur_doc().text;
        let line = to.line.min(text.len_lines().saturating_sub(1));
        let pos = (text.line_start(line) + to.column).min(text.line_end(line));
        let pos = crate::core::snap(text, pos);
        let v = self.cur_view_mut();
        v.selection = Selection::point(pos);
        v.sticky_col = None;
        self.ensure_visible(env);
        self.redraw = true;
    }
}

//! セッションの復元 (04 §8.7。ADR-0063)。
//!
//! 正常に終了したときの画面の状態 (ツリーの根、分割、タブ、位置) を取り出し、次の起動で戻す。
//! 読み書きは evo-app が行う。区画ごとに前に出ているタブだけをすぐ読み、ほかのタブは前に
//! 出したときに読む。

use std::path::PathBuf;

use evo_ui::{Message, Notice, PaneId, SplitDir, SplitModel as Split, ViewId};

use crate::core::{Core, Env};
use crate::document::DocState;
use crate::encoding::TextEncoding;
use crate::jobs::{DocId, JobId, LoadRequest};
use crate::workspace::Pane;

/// まだ読んでいない文書の印 (読み込み中と同じく、保存もスワップもしない)。
pub(crate) const DEFERRED_JOB: JobId = JobId(u64::MAX);

/// 戻す状態。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Session {
    /// ツリーの根と、出していたか
    pub tree: Option<(PathBuf, bool)>,
    /// 分割の形。`None` は区画が1つ
    pub layout: Option<SessionLayout>,
    /// 区画 (分割の形の葉の番号の順)
    pub panes: Vec<SessionPane>,
    /// 前に出ていた区画の番号
    pub focus: usize,
    /// キーで変えたツリーの幅 (v0.6.5。ADR-0084)
    pub tree_width: Option<u32>,
    /// キーで変えたツリーの並べ方 (`size-desc` など。v0.6.5)
    pub tree_sort: Option<String>,
}

/// 分割の形。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionLayout {
    /// 区画 (`Session::panes` の番号)
    Pane(usize),
    /// 分割
    Split {
        /// 向き
        dir: SplitDir,
        /// 子
        children: Vec<SessionLayout>,
        /// 子の大きさの割合 (千分率。空か数が合わなければ等分。v0.6.9)
        sizes: Vec<u32>,
    },
}

/// 1つの区画。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionPane {
    /// タブ
    pub tabs: Vec<SessionTab>,
    /// 前に出ていたタブの番号
    pub active: usize,
}

/// 1つのタブ。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionTab {
    /// ファイル
    pub path: PathBuf,
    /// 利用者が指定した文字コード (ラベル)
    pub encoding: Option<String>,
    /// カーソルの行 (0から)
    pub line: usize,
    /// カーソルの桁 (行の中のバイト)
    pub column: usize,
    /// 表示の一番上の行
    pub top: usize,
    /// 折り返し
    pub wrap: bool,
    /// 空白の表示
    pub whitespace: bool,
}

/// まだ読んでいない文書を、前に出したときに読むための情報。
#[derive(Debug, Clone)]
pub(crate) struct DeferredOpen {
    pub tab: SessionTab,
}

impl Core {
    /// 今の状態を取り出す (正常な終了のとき)。名前のない文書と特別なタブは除く。
    pub fn session_snapshot(&self) -> Session {
        let mut s = Session {
            tree: self.tree.as_ref().and_then(|_| {
                self.tree_root()
                    .map(|r| (r.to_path_buf(), self.tree_shown()))
            }),
            tree_width: self.tree_width,
            tree_sort: self.tree_sort_session(),
            ..Session::default()
        };
        let mut focus = None;
        s.layout = self.snapshot_layout(&self.layout.clone(), &mut s.panes, &mut focus);
        s.focus = focus.unwrap_or(0);
        if s.panes.len() <= 1 {
            s.layout = None;
        }
        s
    }

    fn snapshot_layout(
        &self,
        t: &Split,
        out: &mut Vec<SessionPane>,
        focus: &mut Option<usize>,
    ) -> Option<SessionLayout> {
        match t {
            Split::Leaf(id) => {
                let p = self.snapshot_pane(*id)?;
                if *id == self.focus {
                    *focus = Some(out.len());
                }
                out.push(p);
                Some(SessionLayout::Pane(out.len() - 1))
            }
            Split::Node {
                dir,
                children,
                weights,
            } => {
                let (mut kids, sizes): (Vec<SessionLayout>, Vec<u32>) = children
                    .iter()
                    .zip(weights)
                    .filter_map(|(c, w)| Some((self.snapshot_layout(c, out, focus)?, *w)))
                    .unzip();
                match kids.len() {
                    0 => None,
                    1 => kids.pop(),
                    _ => Some(SessionLayout::Split {
                        dir: *dir,
                        children: kids,
                        sizes: crate::workspace::normalize(&sizes),
                    }),
                }
            }
        }
    }

    fn snapshot_pane(&self, id: PaneId) -> Option<SessionPane> {
        let pane = self.panes.get(&id)?;
        let mut tabs = Vec::new();
        let mut active = 0;
        for (i, vid) in pane.tabs.iter().enumerate() {
            let Some(tab) = self.snapshot_tab(*vid) else {
                continue;
            };
            if i < pane.active {
                active += 1;
            }
            tabs.push(tab);
        }
        if tabs.is_empty() {
            return None;
        }
        Some(SessionPane {
            active: active.min(tabs.len() - 1),
            tabs,
        })
    }

    pub(crate) fn snapshot_tab(&self, vid: ViewId) -> Option<SessionTab> {
        let v = self.views.get(&vid)?;
        if v.source.is_some() {
            return None;
        }
        let d = self.docs.get(&v.doc)?;
        if !d.is_normal() {
            return None;
        }
        if let Some(def) = &d.deferred {
            return Some(def.tab.clone());
        }
        let path = d.path.clone()?;
        let head = v.selection.primary().head.min(d.text.len_bytes());
        let line = d.text.line_of(head);
        Some(SessionTab {
            path,
            encoding: d
                .last_load
                .as_ref()
                .and_then(|r| r.encoding.or(r.hint))
                // 選んだ後で保存の文字コードを変えたかもしれないので、今のものを残す
                .map(|_| d.encoding.label()),
            line,
            column: head - d.text.line_start(line),
            top: v.scroll_line,
            wrap: v.wrap,
            whitespace: v.show_whitespace,
        })
    }

    /// 戻す。起動の直後 (タブが名前のない空の文書だけ) でなければ何もしない。
    /// `missing` は見つからなかったファイルの数 (evo-app が数えて除いたもの)。
    pub(crate) fn restore_session(&mut self, s: Session, missing: usize, env: &Env<'_>) {
        let fresh = self.panes.len() == 1
            && self.pane().tabs.len() == 1
            && self.cur_view().source.is_none()
            && self.main().is_pristine();
        if !fresh {
            return;
        }
        if s.tree_width.is_some() {
            self.tree_width = s.tree_width;
        }
        self.restore_tree_sort(s.tree_sort.as_deref());
        if let Some((root, shown)) = &s.tree {
            self.open_folder(root.clone());
            if let Some(t) = self.tree.as_mut() {
                t.shown = *shown;
                t.focused = false;
            }
        }
        if missing > 0 {
            self.notify(Notice::info(
                Message::new("notice-session-missing").arg("count", missing as u64),
            ));
        }
        if s.panes.iter().all(|p| p.tabs.is_empty()) {
            self.redraw = true;
            return;
        }
        let first = self.focus;
        let layout = s.layout.clone().unwrap_or(SessionLayout::Pane(0));
        let mut ids: Vec<Option<PaneId>> = vec![None; s.panes.len()];
        let mut used_first = false;
        let tree = self.build_layout(&layout, &s.panes, &mut ids, first, &mut used_first);
        let Some(tree) = tree else {
            return;
        };
        if !used_first {
            // 最初の区画を使わなかった (形が壊れていた): 何もしない
            return;
        }
        self.layout = tree;
        if let Some(Some(p)) = ids.get(s.focus) {
            self.focus = *p;
        }
        self.load_deferred();
        let _ = env;
        self.redraw = true;
    }

    fn build_layout(
        &mut self,
        l: &SessionLayout,
        panes: &[SessionPane],
        ids: &mut [Option<PaneId>],
        first: PaneId,
        used_first: &mut bool,
    ) -> Option<Split> {
        match l {
            SessionLayout::Pane(i) => {
                let sp = panes.get(*i)?;
                if ids.get(*i)?.is_some() {
                    return None; // 同じ区画を二度使っている
                }
                let id = if *used_first {
                    let (rows, width) = (self.pane().rows, self.pane().width);
                    let id = PaneId(self.alloc());
                    let vid = ViewId(self.alloc());
                    let doc = self.new_document();
                    self.views.insert(vid, self.new_view(vid, doc));
                    self.panes.insert(id, Pane::new(vid, rows, width));
                    id
                } else {
                    *used_first = true;
                    first
                };
                ids[*i] = Some(id);
                self.fill_pane(id, sp);
                Some(Split::Leaf(id))
            }
            SessionLayout::Split {
                dir,
                children,
                sizes,
            } => {
                let sizes = if sizes.len() == children.len() {
                    sizes.clone()
                } else {
                    crate::workspace::equal(children.len())
                };
                let (kids, weights): (Vec<Split>, Vec<u32>) = children
                    .iter()
                    .zip(sizes)
                    .filter_map(|(c, w)| {
                        Some((self.build_layout(c, panes, ids, first, used_first)?, w))
                    })
                    .unzip();
                match kids.len() {
                    0 => None,
                    1 => kids.into_iter().next(),
                    _ => Some(Split::Node {
                        dir: *dir,
                        children: kids,
                        weights: crate::workspace::normalize(&weights),
                    }),
                }
            }
        }
    }

    /// 区画のタブを、まだ読まない文書で置き換える。タブがなければ空の文書のまま。
    fn fill_pane(&mut self, id: PaneId, sp: &SessionPane) {
        if sp.tabs.is_empty() {
            return;
        }
        let old: Vec<ViewId> = self.panes[&id].tabs.clone();
        let mut tabs = Vec::new();
        for t in &sp.tabs {
            let doc = self.new_document();
            if let Some(d) = self.docs.get_mut(&doc) {
                d.path = Some(t.path.clone());
                d.state = DocState::Loading {
                    job: DEFERRED_JOB,
                    done: 0,
                    total: 0,
                };
                d.deferred = Some(Box::new(DeferredOpen { tab: t.clone() }));
            }
            let vid = ViewId(self.alloc());
            let mut v = self.new_view(vid, doc);
            v.wrap = t.wrap;
            v.show_whitespace = t.whitespace;
            self.views.insert(vid, v);
            tabs.push(vid);
        }
        if let Some(p) = self.panes.get_mut(&id) {
            p.active = sp.active.min(tabs.len() - 1);
            p.tabs = tabs;
        }
        for v in old {
            if let Some(view) = self.views.remove(&v) {
                self.release_document(view.doc);
            }
        }
    }

    /// 区画ごとに前に出ているタブの文書がまだ読んでいなければ読む (04 §8.7)。
    pub(crate) fn load_deferred(&mut self) {
        let fronts: Vec<DocId> = self
            .panes
            .values()
            .filter_map(|p| self.views.get(&p.active_view()).map(|v| v.doc))
            .filter(|d| self.docs.get(d).is_some_and(|d| d.deferred.is_some()))
            .collect();
        for doc in fronts {
            let Some(def) = self.docs.get_mut(&doc).and_then(|d| d.deferred.take()) else {
                continue;
            };
            let t = def.tab;
            let req = LoadRequest {
                path: t.path.clone(),
                encoding: None,
                hint: t.encoding.as_deref().and_then(TextEncoding::from_label),
                allow_binary: false,
                allow_other_encoding: false,
                reload_from: None,
            };
            self.with_doc(doc, |c| {
                let d = c.main_mut();
                d.pending_goto = Some((t.line, t.column));
                d.pending_top = Some(t.top);
                c.load_with(req);
            });
            self.redraw = true;
        }
    }
}

//! 区画の大きさをホストに知らせ、描くものを受け取る (05 §2.5.2)。

use std::collections::BTreeMap;

use evo_ui::{Event, Host, PaneId, ShellModel, ViewId, ViewModel, ViewRequest};

/// 桁が落ち着くまで置き直す回数の上限。
const TRIES: usize = 4;

/// 区画1つの、本文を描ける大きさ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneSize {
    /// 区画
    pub pane: PaneId,
    /// 前に出ているビュー
    pub view: ViewId,
    /// 本文の行数
    pub rows: u32,
    /// 本文の幅 (行番号の欄を除く。計測の単位)
    pub width: u32,
}

/// 画面の置き方のうち、ホストに知らせる大きさ。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sizes {
    /// 区画 (描く順)
    pub panes: Vec<PaneSize>,
    /// ファイルツリーの行数。出していなければ `None`
    pub tree_rows: Option<u32>,
}

/// 描くもの一式。
#[derive(Debug)]
pub struct Frame<L> {
    /// 画面全体の構成
    pub shell: ShellModel,
    /// 置き方
    pub layout: L,
    /// 区画ごとの表示モデル ([`Sizes::panes`] の順)
    pub views: Vec<ViewModel>,
}

/// ホストに知らせた大きさを覚えて、変わったときだけ知らせる。
#[derive(Debug, Default)]
pub struct Fit {
    sent: BTreeMap<PaneId, (u32, u32)>,
    tree_rows: Option<u32>,
    /// 区画ごとの行番号の桁数
    digits: BTreeMap<PaneId, u32>,
}

impl Fit {
    /// 作る。
    pub fn new() -> Self {
        Self::default()
    }

    /// 画面の置き方を決め、大きさを知らせて、描くものを受け取る。
    ///
    /// `arrange` は構成と、区画ごとの行番号の桁数から置き方を決める。`sizes` は置き方から
    /// 大きさを取り出す。行番号の桁が変わると本文の幅も変わるので、桁が落ち着くまで繰り返す。
    pub fn frame<L>(
        &mut self,
        host: &mut dyn Host,
        arrange: impl Fn(&ShellModel, &dyn Fn(PaneId) -> u32) -> L,
        sizes: impl Fn(&L) -> Sizes,
    ) -> Frame<L> {
        let mut shell = host.shell();
        let mut tries = 0;
        loop {
            let layout = arrange(&shell, &|id| self.digits_of(id));
            let now = sizes(&layout);
            let changed = self.changed(&now, !shell.panes.is_empty());
            if !changed.is_empty() {
                let _ = host.handle(changed);
                shell = host.shell();
            }
            let views: Vec<ViewModel> = now
                .panes
                .iter()
                .map(|p| {
                    host.view(&ViewRequest {
                        view: p.view,
                        rows: p.rows,
                    })
                })
                .collect();
            tries += 1;
            let mut settled = true;
            for (p, v) in now.panes.iter().zip(&views) {
                settled &= self.digits_of(p.pane) == v.gutter_digits;
                self.digits.insert(p.pane, v.gutter_digits);
            }
            if settled || tries >= TRIES {
                self.digits
                    .retain(|id, _| now.panes.iter().any(|p| p.pane == *id));
                return Frame {
                    shell,
                    layout,
                    views,
                };
            }
        }
    }

    fn digits_of(&self, pane: PaneId) -> u32 {
        self.digits.get(&pane).copied().unwrap_or(1)
    }

    /// 前に知らせた後で変わった大きさ。`named` でなければ、区画を付けずに知らせる
    /// (区画を知らないホスト)。
    fn changed(&mut self, now: &Sizes, named: bool) -> Vec<Event> {
        let mut out = Vec::new();
        for p in &now.panes {
            let size = (p.rows, p.width);
            if self.sent.insert(p.pane, size) != Some(size) {
                out.push(Event::Resize {
                    pane: named.then_some(p.pane),
                    rows: p.rows,
                    width: p.width,
                });
            }
        }
        self.sent
            .retain(|id, _| now.panes.iter().any(|p| p.pane == *id));
        if let Some(rows) = now.tree_rows
            && self.tree_rows != Some(rows)
        {
            self.tree_rows = Some(rows);
            out.push(Event::TreeResize { rows });
        }
        out
    }
}

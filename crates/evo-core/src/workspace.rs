//! 区画、タブ、分割の木 (05 §2.5、ADR-0053)。

use evo_ui::ViewId;

/// 区画の ID。分割の木の葉。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PaneId(pub u64);

/// 区画。タブの並びと、前に出ているタブ、本文を描ける大きさを持つ。
#[derive(Debug, Clone)]
pub(crate) struct Pane {
    /// タブ (ビューの ID の列)
    pub tabs: Vec<ViewId>,
    /// 前に出ているタブの番号
    pub active: usize,
    /// 本文を描ける行数 (フロントエンドが測って送る)
    pub rows: u32,
    /// 本文を描ける幅 (計測の単位)
    pub width: u32,
}

impl Pane {
    pub fn new(view: ViewId, rows: u32, width: u32) -> Self {
        Self {
            tabs: vec![view],
            active: 0,
            rows,
            width,
        }
    }

    /// 前に出ているビュー。
    pub fn active_view(&self) -> ViewId {
        self.tabs[self.active.min(self.tabs.len() - 1)]
    }
}

/// 分割の向き。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDir {
    /// 左右に並べる
    Horizontal,
    /// 上下に並べる
    Vertical,
}

/// 分割の木。比率は持たず、v0.2 は等分だけ (05 §2.5.4)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Split {
    /// 区画
    Leaf(PaneId),
    /// 子を並べる節
    Node {
        /// 向き
        dir: SplitDir,
        /// 子
        children: Vec<Split>,
    },
}

impl Split {
    /// 葉を左から (上から) 順に。
    pub fn panes(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut Vec<PaneId>) {
        match self {
            Split::Leaf(p) => out.push(*p),
            Split::Node { children, .. } => children.iter().for_each(|c| c.collect(out)),
        }
    }

    /// `target` の葉を、`dir` の向きに `target` と `new` の2つに分ける。
    pub fn split(&mut self, target: PaneId, new: PaneId, dir: SplitDir) -> bool {
        match self {
            Split::Leaf(p) if *p == target => {
                *self = Split::Node {
                    dir,
                    children: vec![Split::Leaf(target), Split::Leaf(new)],
                };
                true
            }
            Split::Leaf(_) => false,
            Split::Node { dir: d, children } => {
                for i in 0..children.len() {
                    if children[i] == Split::Leaf(target) && *d == dir {
                        children.insert(i + 1, Split::Leaf(new));
                        return true;
                    }
                    if children[i].split(target, new, dir) {
                        return true;
                    }
                }
                false
            }
        }
    }

    /// 葉を外す。子が1つになった節はその子に置き換える。木が空になるなら false。
    pub fn remove(&mut self, target: PaneId) -> bool {
        match self {
            Split::Leaf(p) => *p != target,
            Split::Node { children, .. } => {
                children.retain_mut(|c| c.remove(target));
                if children.len() == 1 {
                    *self = children.pop().expect("子が1つ");
                }
                !matches!(self, Split::Node { children, .. } if children.is_empty())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_remove() {
        let a = PaneId(1);
        let b = PaneId(2);
        let c = PaneId(3);
        let mut t = Split::Leaf(a);
        assert!(t.split(a, b, SplitDir::Horizontal));
        assert!(t.split(a, c, SplitDir::Horizontal));
        assert_eq!(t.panes(), vec![a, c, b]);
        assert!(t.remove(c));
        assert_eq!(t.panes(), vec![a, b]);
        assert!(t.split(b, c, SplitDir::Vertical));
        assert_eq!(t.panes(), vec![a, b, c]);
        assert!(t.remove(a));
        assert_eq!(
            t,
            Split::Node {
                dir: SplitDir::Vertical,
                children: vec![Split::Leaf(b), Split::Leaf(c)]
            }
        );
        assert!(t.remove(b));
        assert_eq!(t, Split::Leaf(c));
        assert!(!t.remove(c));
    }
}

//! 区画、タブ、分割の木 (05 §2.5、ADR-0053)。

use evo_ui::{PaneId, SplitDir, SplitModel as Split, ViewId};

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

/// 分割の木の葉を左から (上から) 順に。
pub(crate) fn panes(t: &Split) -> Vec<PaneId> {
    let mut out = Vec::new();
    collect(t, &mut out);
    out
}

fn collect(t: &Split, out: &mut Vec<PaneId>) {
    match t {
        Split::Leaf(p) => out.push(*p),
        Split::Node { children, .. } => children.iter().for_each(|c| collect(c, out)),
    }
}

/// `target` の葉を、`dir` の向きに `target` と `new` の2つに分ける。
/// 同じ向きの節の子なら、その節に並べる。
pub(crate) fn split(t: &mut Split, target: PaneId, new: PaneId, dir: SplitDir) -> bool {
    match t {
        Split::Leaf(p) if *p == target => {
            *t = Split::Node {
                dir,
                children: vec![Split::Leaf(target), Split::Leaf(new)],
            };
            true
        }
        Split::Node { dir: d, children } => {
            for i in 0..children.len() {
                if children[i] == Split::Leaf(target) && *d == dir {
                    children.insert(i + 1, Split::Leaf(new));
                    return true;
                }
                if split(&mut children[i], target, new, dir) {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

/// 葉を外す。子が1つになった節はその子に置き換える。木が空になるなら false。
pub(crate) fn remove(t: &mut Split, target: PaneId) -> bool {
    match t {
        Split::Leaf(p) => *p != target,
        Split::Node { children, .. } => {
            children.retain_mut(|c| remove(c, target));
            if children.len() == 1 {
                *t = children.pop().expect("子が1つ");
            }
            !matches!(t, Split::Node { children, .. } if children.is_empty())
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
        assert!(split(&mut t, a, b, SplitDir::Horizontal));
        assert!(split(&mut t, a, c, SplitDir::Horizontal));
        assert_eq!(panes(&t), vec![a, c, b]);
        assert!(remove(&mut t, c));
        assert_eq!(panes(&t), vec![a, b]);
        assert!(split(&mut t, b, c, SplitDir::Vertical));
        assert_eq!(panes(&t), vec![a, b, c]);
        assert!(remove(&mut t, a));
        assert_eq!(
            t,
            Split::Node {
                dir: SplitDir::Vertical,
                children: vec![Split::Leaf(b), Split::Leaf(c)]
            }
        );
        assert!(remove(&mut t, b));
        assert_eq!(t, Split::Leaf(c));
        assert!(!remove(&mut t, c));
    }
}

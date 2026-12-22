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
                weights: equal(2),
            };
            true
        }
        Split::Node {
            dir: d,
            children,
            weights,
        } => {
            for i in 0..children.len() {
                if children[i] == Split::Leaf(target) && *d == dir {
                    children.insert(i + 1, Split::Leaf(new));
                    // 大きさを変えていなければ等分のまま、変えていれば分けた区画を半分にする
                    if is_equal(weights) {
                        *weights = equal(children.len());
                    } else {
                        let half = weights[i] / 2;
                        weights[i] -= half;
                        weights.insert(i + 1, half);
                        *weights = normalize(weights);
                    }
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
        Split::Node {
            children, weights, ..
        } => {
            let was_equal = is_equal(weights);
            let keep: Vec<bool> = children.iter_mut().map(|c| remove(c, target)).collect();
            if keep.contains(&false) {
                let mut k = keep.iter();
                children.retain(|_| *k.next().expect("同じ数"));
                let mut k = keep.iter();
                weights.retain(|_| *k.next().expect("同じ数"));
                *weights = if was_equal {
                    equal(children.len())
                } else {
                    normalize(weights)
                };
            }
            if children.len() == 1 {
                *t = children.pop().expect("子が1つ");
            }
            !matches!(t, Split::Node { children, .. } if children.is_empty())
        }
    }
}

/// 割合の合計 (千分率)。
pub(crate) const WHOLE: u32 = 1000;

/// 1つの子の、いちばん小さい割合 (10%。子が多いときは等分の半分)。
fn min_weight(n: usize) -> u32 {
    (WHOLE / 10).min(WHOLE / 2 / n.max(1) as u32).max(1)
}

/// 等分。
pub(crate) fn equal(n: usize) -> Vec<u32> {
    let n32 = n.max(1) as u32;
    (0..n as u32)
        .map(|i| WHOLE / n32 + u32::from(i < WHOLE % n32))
        .collect()
}

fn is_equal(w: &[u32]) -> bool {
    match (w.iter().min(), w.iter().max()) {
        (Some(a), Some(b)) => b - a <= 1,
        _ => true,
    }
}

/// 合計を `WHOLE` に、どの子も最小より大きくそろえる。
pub(crate) fn normalize(w: &[u32]) -> Vec<u32> {
    let sum: u64 = w.iter().map(|x| u64::from(*x)).sum();
    if sum == 0 {
        return equal(w.len());
    }
    let min = min_weight(w.len());
    let mut out: Vec<u32> = w
        .iter()
        .map(|x| ((u64::from(*x) * u64::from(WHOLE) / sum) as u32).max(min))
        .collect();
    // 余りと足りない分は、一番大きい子で合わせる
    loop {
        let total: u32 = out.iter().sum();
        let Some(big) = out.iter_mut().max() else {
            return out;
        };
        if total <= WHOLE {
            *big += WHOLE - total;
            return out;
        }
        let cut = (total - WHOLE).min(*big - min);
        if cut == 0 {
            return equal(w.len());
        }
        *big -= cut;
    }
}

/// `target` を含む、向きが `dir` のいちばん内側の節で、`target` の側を `delta` だけ大きくする
/// (負なら小さくする)。隣と分け合う。
pub(crate) fn resize(t: &mut Split, target: PaneId, dir: SplitDir, delta: i32) -> bool {
    let Split::Node {
        dir: d,
        children,
        weights,
    } = t
    else {
        return false;
    };
    let Some(i) = children.iter().position(|c| panes(c).contains(&target)) else {
        return false;
    };
    if resize(&mut children[i], target, dir, delta) {
        return true;
    }
    if *d != dir || children.len() < 2 {
        return false;
    }
    let min = min_weight(children.len());
    // 後ろの隣から順に分け合い、足りなければ前の隣へ
    let others: Vec<usize> = (i + 1..children.len()).chain((0..i).rev()).collect();
    if delta >= 0 {
        let mut want = delta as u32;
        for j in others {
            let take = want.min(weights[j].saturating_sub(min));
            weights[j] -= take;
            weights[i] += take;
            want -= take;
        }
    } else {
        let give = delta.unsigned_abs().min(weights[i].saturating_sub(min));
        weights[i] -= give;
        weights[others[0]] += give;
    }
    true
}

/// すべての節を等分に戻す。
pub(crate) fn equalize(t: &mut Split) {
    if let Split::Node {
        children, weights, ..
    } = t
    {
        *weights = equal(children.len());
        children.iter_mut().for_each(equalize);
    }
}

/// `path` (子の番号の列) の節で、`index` と次の子の境目を `at` (千分率) へ動かす。
pub(crate) fn set_boundary(t: &mut Split, path: &[usize], index: usize, at: u32) -> bool {
    let Split::Node {
        children, weights, ..
    } = t
    else {
        return false;
    };
    if let Some((i, rest)) = path.split_first() {
        return children
            .get_mut(*i)
            .is_some_and(|c| set_boundary(c, rest, index, at));
    }
    if index + 1 >= weights.len() {
        return false;
    }
    let min = min_weight(weights.len());
    let before: u32 = weights[..index].iter().sum();
    let both = weights[index] + weights[index + 1];
    if both < min * 2 {
        return false;
    }
    let a = at.saturating_sub(before).clamp(min, both - min);
    weights[index] = a;
    weights[index + 1] = both - a;
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn weights() {
        let (a, b, c) = (PaneId(1), PaneId(2), PaneId(3));
        let w = |t: &Split| match t {
            Split::Node { weights, .. } => weights.clone(),
            _ => vec![],
        };
        let mut t = Split::Leaf(a);
        split(&mut t, a, b, SplitDir::Horizontal);
        split(&mut t, b, c, SplitDir::Horizontal);
        assert_eq!(w(&t), [334, 333, 333]);
        assert!(resize(&mut t, a, SplitDir::Horizontal, 50));
        assert_eq!(w(&t), [384, 283, 333]);
        // 最後の子は前の隣と分け合う
        assert!(resize(&mut t, c, SplitDir::Horizontal, 50));
        assert_eq!(w(&t), [384, 233, 383]);
        assert!(!resize(&mut t, a, SplitDir::Vertical, 50));
        // 10% より小さくならない
        for _ in 0..30 {
            resize(&mut t, b, SplitDir::Horizontal, -50);
        }
        assert_eq!(w(&t)[1], 100);
        // 変えた後の分割は半分に
        let mut u = t.clone();
        let d = PaneId(4);
        split(&mut u, a, d, SplitDir::Horizontal);
        assert_eq!(w(&u).iter().sum::<u32>(), WHOLE);
        assert_eq!(w(&u)[0], w(&u)[1]);
        assert!(remove(&mut t, b));
        assert_eq!(w(&t).iter().sum::<u32>(), WHOLE);
        assert!(set_boundary(&mut t, &[], 0, 250));
        assert_eq!(w(&t), [250, 750]);
        assert!(set_boundary(&mut t, &[], 0, 5));
        assert_eq!(w(&t), [100, 900]);
        assert!(!set_boundary(&mut t, &[0], 0, 5));
        equalize(&mut t);
        assert_eq!(w(&t), [500, 500]);
        assert_eq!(normalize(&[1, 0, 1]).iter().sum::<u32>(), WHOLE);
        assert_eq!(normalize(&[0, 0]), [500, 500]);
        assert_eq!(normalize(&[u32::MAX, 1]), [900, 100]);
    }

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
                children: vec![Split::Leaf(b), Split::Leaf(c)],
                weights: vec![500, 500],
            }
        );
        assert!(remove(&mut t, b));
        assert_eq!(t, Split::Leaf(c));
        assert!(!remove(&mut t, c));
    }
}

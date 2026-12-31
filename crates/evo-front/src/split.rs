//! 分割の木に従って区画を置く (05 §2.5.1、§2.13)。

use evo_ui::{PaneId, SplitDir, SplitModel};

/// 画面の矩形 (計測の単位)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// 左の端
    pub x: u32,
    /// 上の端
    pub y: u32,
    /// 幅
    pub w: u32,
    /// 高さ
    pub h: u32,
}

impl Rect {
    /// 位置が中にあるか。
    pub fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x && x - self.x < self.w && y >= self.y && y - self.y < self.h
    }
}

/// 境目の取り方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gaps {
    /// 左右の分割の境目に空ける幅
    pub across: u32,
    /// 上下の分割の境目に空ける高さ
    pub down: u32,
    /// 境目をつかめる太さ。すき間より太ければ、右や下の区画にかかる
    pub grab: u32,
    /// 子の大きさの下限 (入るときだけ守る)
    pub min: u32,
}

/// ドラッグで動かせる分割の境目 (05 §2.13)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boundary {
    /// 分割の節 (根からの子の番号の列)
    pub path: Vec<usize>,
    /// 境目の前の子の番号
    pub index: usize,
    /// 向き
    pub dir: SplitDir,
    /// つかめる所
    pub rect: Rect,
    /// 境目が 0 のときの位置 (前の子の間のすき間を足したもの)
    start: u32,
    /// 子に使える大きさ
    len: u32,
}

impl Boundary {
    /// ポインタの位置に境目を置くときの割合 (千分率)。`view.set_split` に渡す。
    pub fn permille(&self, x: u32, y: u32) -> u32 {
        let at = match self.dir {
            SplitDir::Horizontal => x,
            _ => y,
        };
        let at = u64::from(at.saturating_sub(self.start).min(self.len));
        let len = u64::from(self.len);
        ((at * 1000 + len / 2) / len.max(1)) as u32
    }
}

/// 置いた結果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Splits {
    /// 区画 (分割の木の葉の順)
    pub panes: Vec<(PaneId, Rect)>,
    /// 左右と上下の境目のすき間 (空けたものだけ)
    pub separators: Vec<Rect>,
    /// ドラッグで動かせる境目 (木をたどった順)
    pub boundaries: Vec<Boundary>,
}

/// 分割の木を `area` の中に置く。
pub fn split(root: &SplitModel, area: Rect, gaps: &Gaps) -> Splits {
    let mut out = Splits::default();
    place(root, area, gaps, &mut Vec::new(), &mut out);
    out
}

fn place(node: &SplitModel, r: Rect, gaps: &Gaps, path: &mut Vec<usize>, out: &mut Splits) {
    let (dir, children, weights) = match node {
        SplitModel::Leaf(id) => {
            out.panes.push((*id, r));
            return;
        }
        SplitModel::Node {
            dir,
            children,
            weights,
        } => (*dir, children, weights),
    };
    let n = children.len().max(1);
    let across = dir == SplitDir::Horizontal;
    let gap = if across { gaps.across } else { gaps.down };
    let (from, whole) = if across { (r.x, r.w) } else { (r.y, r.h) };
    // `at` から `size` の分だけを取り出した矩形
    let part = |at: u32, size: u32| {
        if across {
            Rect {
                x: at,
                w: size,
                ..r
            }
        } else {
            Rect {
                y: at,
                h: size,
                ..r
            }
        }
    };
    let len = whole.saturating_sub(gap * (n as u32 - 1));
    let mut at = from;
    for (i, (c, size)) in children
        .iter()
        .zip(sizes(weights, n, len, gaps.min))
        .enumerate()
    {
        path.push(i);
        place(c, part(at, size.max(1)), gaps, path, out);
        path.pop();
        at += size;
        if i + 1 == n {
            break;
        }
        if gap > 0 {
            out.separators.push(part(at, gap));
        }
        out.boundaries.push(Boundary {
            path: path.clone(),
            index: i,
            dir,
            rect: part(at, gap.max(gaps.grab)),
            start: from + gap * i as u32,
            len,
        });
        at += gap;
    }
}

/// 割合 (千分率) に従って、大きさ `len` を分ける。どの子も、入るなら `min` 以上。
fn sizes(weights: &[u32], n: usize, len: u32, min: u32) -> Vec<u32> {
    // 割合を持たないホストでは等分にする
    let w: Vec<u64> = if weights.len() == n && weights.iter().any(|w| *w > 0) {
        weights.iter().map(|w| u64::from(*w)).collect()
    } else {
        vec![1; n]
    };
    // 全部の子が下限を守れないほど狭ければ、下限を下げる
    let min = min.min(len / n as u32).max(1);
    let total: u64 = w.iter().sum();
    let mut out = Vec::with_capacity(n);
    let (mut sum, mut used) = (0u64, 0u32);
    for (i, x) in w.iter().enumerate() {
        sum += x;
        let left = (n - 1 - i) as u32 * min;
        let end = ((sum * u64::from(len) + total / 2) / total) as u32;
        let end = end
            .min(len.saturating_sub(left))
            .max((used + min).min(len))
            .max(used);
        out.push(end - used);
        used = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELLS: Gaps = Gaps {
        across: 1,
        down: 0,
        grab: 1,
        min: 1,
    };

    #[test]
    fn split_sizes() {
        // 割合どおり。端数は累積で丸めるので、合計が必ず合う
        assert_eq!(sizes(&[500, 500], 2, 81, 1), vec![41, 40]);
        assert_eq!(sizes(&[333, 333, 334], 3, 100, 1).iter().sum::<u32>(), 100);
        // 狭くても、どの子も下限を守る
        assert_eq!(sizes(&[950, 50], 2, 3, 1), vec![2, 1]);
        assert_eq!(sizes(&[990, 10], 2, 1000, 120), vec![880, 120]);
        // 下限を守れない広さなら、分け合う
        assert_eq!(sizes(&[500, 500], 2, 100, 120), vec![50, 50]);
        // 割合がなければ等分
        assert_eq!(sizes(&[], 3, 9, 1), [3, 3, 3]);
        assert_eq!(sizes(&[100, 900], 2, 5, 1), [1, 4]);
        assert_eq!(sizes(&[900, 100], 2, 5, 1), [4, 1]);
        assert_eq!(sizes(&[900, 100], 2, 1, 1), [1, 0]);
    }

    fn two_by_one() -> SplitModel {
        SplitModel::Node {
            dir: SplitDir::Horizontal,
            children: vec![
                SplitModel::Leaf(PaneId(1)),
                SplitModel::Node {
                    dir: SplitDir::Vertical,
                    children: vec![SplitModel::Leaf(PaneId(2)), SplitModel::Leaf(PaneId(3))],
                    weights: vec![500, 500],
                },
            ],
            weights: vec![500, 500],
        }
    }

    #[test]
    fn panes_fill_the_area_without_overlap() {
        let area = Rect {
            x: 10,
            y: 0,
            w: 81,
            h: 20,
        };
        for gaps in [
            CELLS,
            Gaps {
                across: 6,
                down: 4,
                grab: 8,
                min: 5,
            },
        ] {
            let s = split(&two_by_one(), area, &gaps);
            for y in area.y..area.y + area.h {
                for x in area.x..area.x + area.w {
                    let n = s.panes.iter().filter(|(_, r)| r.contains(x, y)).count()
                        + s.separators.iter().filter(|r| r.contains(x, y)).count();
                    assert_eq!(n, 1, "{x},{y} {gaps:?}");
                }
            }
        }
    }

    /// 境目を置いた所に、そのまま出る。
    #[test]
    fn a_boundary_stays_where_it_is_put() {
        for len in [20u32, 79, 80, 213] {
            for at in 2..len - 2 {
                let b = Boundary {
                    path: vec![],
                    index: 0,
                    dir: SplitDir::Horizontal,
                    rect: Rect::default(),
                    start: 5,
                    len,
                };
                let p = b.permille(5 + at, 0);
                assert_eq!(sizes(&[p, 1000 - p], 2, len, 1)[0], at, "{len}");
            }
        }
    }

    /// 境目をつかんでその場に置くと、割合は変わらない。
    #[test]
    fn dragging_to_the_same_place_keeps_the_ratio() {
        let area = Rect {
            x: 0,
            y: 0,
            w: 1001,
            h: 600,
        };
        let s = split(&two_by_one(), area, &CELLS);
        assert_eq!(s.boundaries.len(), 2);
        for b in &s.boundaries {
            assert_eq!(b.permille(b.rect.x, b.rect.y), 500);
        }
        assert_eq!(s.boundaries[1].path, vec![1]);
    }
}

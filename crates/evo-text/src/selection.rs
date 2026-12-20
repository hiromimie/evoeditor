//! 選択とカーソル (04 §2)。

use crate::change::{Assoc, ChangeSet, PosMapper};

/// 選択の範囲。`head` がカーソルの位置。空の範囲はカーソルだけを表す。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Range {
    /// 選択を始めた位置
    pub anchor: usize,
    /// カーソルの位置
    pub head: usize,
}

impl Range {
    /// 作る。
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    /// カーソルだけ。
    pub fn point(pos: usize) -> Self {
        Self::new(pos, pos)
    }

    /// 小さい方の端。
    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    /// 大きい方の端。
    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    /// 空か (カーソルだけか)。
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// 標準の範囲として。
    pub fn as_std(&self) -> std::ops::Range<usize> {
        self.start()..self.end()
    }

    /// 変更セットで写す。
    pub fn map(&self, cs: &ChangeSet) -> Range {
        self.map_with(&mut cs.mapper())
    }

    /// 写しの窓口で写す。前から並んだ範囲を同じ窓口で写すと、変更を1回だけなぞる (ADR-0072)。
    pub fn map_with(&self, m: &mut PosMapper<'_>) -> Range {
        if self.is_empty() {
            let p = m.map(self.head, Assoc::After);
            return Range::point(p);
        }
        // 範囲の端は、外へ広がらないように写す。前の端から写す
        if self.anchor < self.head {
            let a = m.map(self.anchor, Assoc::After);
            Range::new(a, m.map(self.head, Assoc::Before))
        } else {
            let h = m.map(self.head, Assoc::After);
            Range::new(m.map(self.anchor, Assoc::Before), h)
        }
    }
}

/// 選択の全体。範囲の列と主選択の番号。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Selection {
    ranges: Vec<Range>,
    primary: usize,
}

impl Default for Selection {
    fn default() -> Self {
        Self::point(0)
    }
}

impl Selection {
    /// 範囲1つ。
    pub fn single(range: Range) -> Self {
        Self {
            ranges: vec![range],
            primary: 0,
        }
    }

    /// カーソル1つ。
    pub fn point(pos: usize) -> Self {
        Self::single(Range::point(pos))
    }

    /// 範囲の列から作る。重なった範囲はまとめる。
    ///
    /// # Panics
    /// 範囲が空の列のとき。
    pub fn new(ranges: Vec<Range>, primary: usize) -> Self {
        assert!(!ranges.is_empty(), "選択には範囲が1つ以上いる");
        let mut s = Self {
            primary: primary.min(ranges.len() - 1),
            ranges,
        };
        s.normalize();
        s
    }

    /// 主選択。
    pub fn primary(&self) -> Range {
        self.ranges[self.primary]
    }

    /// 主選択の番号。
    pub fn primary_index(&self) -> usize {
        self.primary
    }

    /// 範囲の列。
    pub fn ranges(&self) -> &[Range] {
        &self.ranges
    }

    /// 変更セットで写す。
    pub fn map(&self, cs: &ChangeSet) -> Selection {
        // 範囲は前から並んでいるので、1つの窓口で写す (ADR-0072)
        let mut m = cs.mapper();
        Selection::new(
            self.ranges.iter().map(|r| r.map_with(&mut m)).collect(),
            self.primary,
        )
    }

    /// 本文の長さに収める。
    pub fn clamp(&self, len: usize) -> Selection {
        Selection::new(
            self.ranges
                .iter()
                .map(|r| Range::new(r.anchor.min(len), r.head.min(len)))
                .collect(),
            self.primary,
        )
    }

    fn normalize(&mut self) {
        if self.ranges.len() < 2 {
            return;
        }
        let primary = self.ranges[self.primary];
        let mut indexed: Vec<Range> = std::mem::take(&mut self.ranges);
        indexed.sort_by_key(|r| (r.start(), r.end()));
        let mut out: Vec<Range> = Vec::with_capacity(indexed.len());
        for r in indexed {
            if let Some(last) = out.last_mut()
                && (r.start() < last.end() || (r.is_empty() && r.start() == last.end()))
            {
                let start = last.start().min(r.start());
                let end = last.end().max(r.end());
                *last = if last.anchor <= last.head {
                    Range::new(start, end)
                } else {
                    Range::new(end, start)
                };
                continue;
            }
            out.push(r);
        }
        self.primary = out
            .iter()
            .position(|r| r.start() <= primary.start() && primary.end() <= r.end())
            .unwrap_or(0);
        self.ranges = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edit, Origin, Text};

    #[test]
    fn merges_overlaps() {
        let s = Selection::new(vec![Range::new(0, 5), Range::new(3, 8)], 1);
        assert_eq!(s.ranges(), &[Range::new(0, 8)]);
    }

    #[test]
    fn maps_through_change() {
        let t = Text::from_str("abcdef");
        let cs = ChangeSet::from_edits(&t, Origin::User, [Edit::new(0..0, "xx")]);
        let s = Selection::single(Range::new(1, 3)).map(&cs);
        assert_eq!(s.primary(), Range::new(3, 5));
    }
}

//! とても長い行の表示桁の目印 (NFR-205、ADR-0033)。
//!
//! 行の始まりから数えると、長い行では1回のキー入力ごとに行全体をなぞることになる。
//! そこで、長い行には一定のバイトごとに (位置、表示桁、書記素の数) の目印を持ち、
//! 一番近い目印から数える。編集で変わった位置より後ろの目印だけを捨てる。

use crate::change::{ChangeSet, Op};
use crate::layout::{DisplayOptions, Measure, layout_range, layout_with};
use crate::reader::{LineSpan, Reader};
use crate::text::Text;

/// これより短い行は目印を持たず、行の始まりから数える。
pub const MIN_LINE_BYTES: usize = 32 * 1024;
/// 目印の間隔 (バイト)。
const STEP: usize = 8 * 1024;
/// 表の行を、セルを数えて途中から並べる長さの下限。
const TABLE_SEEK_BYTES: usize = 256;
/// 目印を持つ行の数の上限。
const MAX_LINES: usize = 8;
/// 編集の位置の手前のこれだけのバイトの目印も捨てる (結合文字で書記素の境目が変わるため)。
const GUARD: usize = 64;

/// 目印。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    byte: usize,
    col: u32,
    graphemes: u64,
}

#[derive(Debug, Clone)]
struct LineMarks {
    start: usize,
    marks: Vec<Mark>,
    /// 書記素の数だけの目印 (位置、書記素の数)。計測を持たない呼び出し (状態表示の列) が作る
    gmarks: Vec<(usize, u64)>,
}

/// 前もって作った、長い行の目印 (ジョブで作り、[`ColumnCache::insert`] で入れる)。
#[derive(Debug, Clone)]
pub struct PrebuiltMarks {
    line: LineMarks,
}

impl PrebuiltMarks {
    /// 行の始まりから `end` (行の終わり) までの目印を作る。`cancelled` が真を返したらやめて `None`。
    /// 最初の移動で行の始まりから数えずに済むよう、読み込みの後にジョブで作る (ADR-0033)。
    pub fn build(
        text: &Text,
        start: usize,
        end: usize,
        opts: &DisplayOptions,
        m: &dyn Measure,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<Self> {
        let mut marks = vec![Mark::zero(start)];
        let mut stop = false;
        extend(&mut marks, &Reader::new(text), end, opts, m, |_, _| {
            stop = stop || cancelled();
            stop
        });
        (!stop).then(|| Self {
            line: LineMarks {
                start,
                marks,
                gmarks: vec![(start, 0)],
            },
        })
    }

    /// 行の始まり。
    pub fn start(&self) -> usize {
        self.line.start
    }
}

/// 長い行の目印。表示の設定と計測が変わったら [`ColumnCache::clear`] で捨てる。
#[derive(Debug, Clone, Default)]
pub struct ColumnCache {
    lines: Vec<LineMarks>,
}

/// 行の中の位置の表示桁と、行の始まりからの書記素の数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnInfo {
    /// 表示桁
    pub col: u32,
    /// 書記素の数
    pub graphemes: u64,
}

impl ColumnCache {
    /// 空。
    pub fn new() -> Self {
        Self::default()
    }

    /// すべて捨てる。
    pub fn clear(&mut self) {
        self.lines.clear();
    }

    /// 前もって作った目印を入れる。作ったときと本文と表示の設定が同じであること。
    pub fn insert(&mut self, p: PrebuiltMarks) {
        self.lines.retain(|l| l.start != p.line.start);
        if self.lines.len() >= MAX_LINES {
            self.lines.remove(0);
        }
        self.lines.push(p.line);
    }

    fn entry(&mut self, start: usize) -> &mut LineMarks {
        if let Some(i) = self.lines.iter().position(|l| l.start == start) {
            // 最近使ったものを後ろへ
            let l = self.lines.remove(i);
            self.lines.push(l);
        } else {
            if self.lines.len() >= MAX_LINES {
                self.lines.remove(0);
            }
            self.lines.push(LineMarks {
                start,
                marks: vec![Mark {
                    byte: start,
                    col: 0,
                    graphemes: 0,
                }],
                gmarks: vec![(start, 0)],
            });
        }
        self.lines.last_mut().expect("今入れた")
    }

    /// `pos` の表示桁と書記素の数。
    pub fn column_at(
        &mut self,
        text: &Reader<'_>,
        pos: usize,
        opts: &DisplayOptions,
        m: &dyn Measure,
    ) -> ColumnInfo {
        let pos = pos.min(text.text().len_bytes());
        let LineSpan { start, end, .. } = text.line(text.line_of(pos));
        if end - start < MIN_LINE_BYTES {
            return scan(text, Mark::zero(start), pos, opts, m);
        }
        let e = self.entry(start);
        extend(&mut e.marks, text, end, opts, m, |b, _| b >= pos);
        let i = e.marks.partition_point(|k| k.byte <= pos).max(1) - 1;
        scan(text, e.marks[i], pos, opts, m)
    }

    /// `pos` までの、行の始まりからの書記素の数。目印は作らず、今ある目印だけを使う
    /// (書記素の数は計測によらないので、計測を持たない呼び出しでも使える)。
    pub fn graphemes_at(&self, text: &Text, pos: usize) -> u64 {
        let pos = pos.min(text.len_bytes());
        let start = text.line_start(text.line_of(pos));
        let (mut p, mut n) = self
            .lines
            .iter()
            .find(|l| l.start == start)
            .and_then(|l| {
                let i = l.marks.partition_point(|k| k.byte <= pos);
                (i > 0).then(|| (l.marks[i - 1].byte, l.marks[i - 1].graphemes))
            })
            .unwrap_or((start, 0));
        while p < pos {
            let next = crate::grapheme::next_grapheme_boundary(text, p);
            if next <= p {
                break;
            }
            p = next;
            n += 1;
        }
        n
    }

    /// `pos` までの、行の始まりからの書記素の数。長い行では書記素の数だけの目印を作るので、
    /// 2回目からは近くの目印から数える (計測によらない)。
    pub fn graphemes_mut(&mut self, text: &Text, pos: usize) -> u64 {
        let pos = pos.min(text.len_bytes());
        let line = text.line_of(pos);
        let start = text.line_start(line);
        let end = text.line_end(line);
        if end - start < MIN_LINE_BYTES {
            return self.graphemes_at(text, pos);
        }
        let e = self.entry(start);
        // 表示桁の目印の方が近ければ、そちらから数える
        let i = e.marks.partition_point(|k| k.byte <= pos).max(1) - 1;
        let from_marks = (e.marks[i].byte, e.marks[i].graphemes);
        let (mut b, mut n) = *e.gmarks.last().expect("最初の目印がある");
        if from_marks.0 > b {
            b = from_marks.0;
            n = from_marks.1;
            e.gmarks.push((b, n));
        }
        if b <= pos {
            let mut next = b + STEP;
            let o = DisplayOptions::default();
            let m = crate::layout::CellMeasure::default();
            layout_range(text, b..pos, 0, &o, &m, |g| {
                if g.start >= next {
                    e.gmarks.push((g.start, n));
                    next = g.start + STEP;
                }
                n += 1;
                true
            });
            return n;
        }
        let j = e.gmarks.partition_point(|k| k.0 <= pos).max(1) - 1;
        let (gb, gn) = e.gmarks[j];
        let (b, n) = if from_marks.0 > gb {
            from_marks
        } else {
            (gb, gn)
        };
        let mut n = n;
        let o = DisplayOptions::default();
        let m = crate::layout::CellMeasure::default();
        layout_range(text, b..pos, 0, &o, &m, |_| {
            n += 1;
            true
        });
        n
    }

    /// 行 `line` の中で、表示桁が `col` 以下の最後の目印 (位置と表示桁)。
    /// 描画を行の途中から始めるのに使う。短い行は行の始まりを返す。
    pub fn seek(
        &mut self,
        text: &Reader<'_>,
        line: usize,
        col: u32,
        opts: &DisplayOptions,
        m: &dyn Measure,
    ) -> (usize, u32) {
        let start = text.line_start(line);
        let end = text.line_end(line);
        let indent = opts.line_indent(start);
        if col <= indent {
            return (start, indent);
        }
        if end - start < MIN_LINE_BYTES {
            // 横に長い表は、見える列のセルから並べる
            let grid = opts
                .table
                .as_ref()
                .filter(|_| end - start >= TABLE_SEEK_BYTES);
            return grid
                .and_then(|g| g.seek(text.text(), start..end, col, opts, m))
                .unwrap_or((start, indent));
        }
        let e = self.entry(start);
        extend(&mut e.marks, text, end, opts, m, |_, c| c > col);
        let i = e.marks.partition_point(|k| k.col <= col).max(1) - 1;
        // 行の頭の目印の桁は 0 のまま持つ
        (
            e.marks[i].byte,
            e.marks[i].col.max(opts.line_indent(e.marks[i].byte)),
        )
    }

    /// 行 `line` の中で、表示桁 `col` に当たる書記素の境界 (上下移動に使う)。
    pub fn pos_at_column(
        &mut self,
        text: &Reader<'_>,
        line: usize,
        col: u32,
        opts: &DisplayOptions,
        m: &dyn Measure,
    ) -> usize {
        let end = text.line_end(line);
        let (from, from_col) = self.seek(text, line, col, opts, m);
        let mut result = end;
        layout_with(text, from..end, from_col, opts, m, |g, _| {
            if g.col + g.width > col {
                result = g.start;
                return false;
            }
            true
        });
        result
    }

    /// 本文に変更セットが当たった。変わった位置より後ろの目印を捨て、前の行は位置をずらす。
    pub fn apply(&mut self, cs: &ChangeSet) {
        let ops = cs.ops();
        let mut first = 0usize;
        for op in ops {
            match op {
                Op::Retain(n) => first += n,
                _ => break,
            }
        }
        if first >= cs.len_before() && cs.len_before() == cs.len_after() {
            return;
        }
        let mut tail = 0usize;
        for op in ops.iter().rev() {
            match op {
                Op::Retain(n) => tail += n,
                _ => break,
            }
        }
        let old_end = cs.len_before().saturating_sub(tail);
        let delta = cs.len_after() as isize - cs.len_before() as isize;
        self.lines.retain_mut(|l| {
            if old_end < l.start {
                // 前で変わった: ずらす (改行を消して行がつながることはない。old_end < start)
                let shift = |b: usize| (b as isize + delta) as usize;
                // 行の始まりの直前の改行が変わっていないかは、old_end < start で保たれる
                l.start = shift(l.start);
                for k in &mut l.marks {
                    k.byte = shift(k.byte);
                }
                for k in &mut l.gmarks {
                    k.0 = shift(k.0);
                }
                true
            } else if first < l.start {
                // 行の始まりにかかる変更: 捨てる
                false
            } else {
                let keep = first.saturating_sub(GUARD);
                l.marks.retain(|k| k.byte <= keep || k.byte == l.start);
                l.gmarks.retain(|k| k.0 <= keep || k.0 == l.start);
                true
            }
        });
    }
}

impl Mark {
    fn zero(start: usize) -> Self {
        Self {
            byte: start,
            col: 0,
            graphemes: 0,
        }
    }
}

/// 最後の目印から先へ、`stop` が真になるか行の終わりまで目印を延ばす。
fn extend(
    marks: &mut Vec<Mark>,
    text: &Reader<'_>,
    end: usize,
    opts: &DisplayOptions,
    m: &dyn Measure,
    mut stop: impl FnMut(usize, u32) -> bool,
) {
    let last = *marks.last().expect("最初の目印がある");
    if stop(last.byte, last.col) || last.byte >= end {
        return;
    }
    let mut gr = last.graphemes;
    let mut next = last.byte + STEP;
    layout_with(text, last.byte..end, last.col, opts, m, |g, _| {
        if stop(g.start, g.col) {
            return false;
        }
        if g.start >= next {
            marks.push(Mark {
                byte: g.start,
                col: g.col,
                graphemes: gr,
            });
            next = g.start + STEP;
        }
        gr += 1;
        true
    });
}

/// `from` から `pos` まで数える。
fn scan(
    text: &Reader<'_>,
    from: Mark,
    pos: usize,
    opts: &DisplayOptions,
    m: &dyn Measure,
) -> ColumnInfo {
    let mut col = from.col.max(opts.line_indent(from.byte));
    let mut graphemes = from.graphemes;
    if pos > from.byte {
        layout_with(text, from.byte..pos, from.col, opts, m, |g, _| {
            col = g.col + g.width;
            graphemes += 1;
            true
        });
    }
    ColumnInfo { col, graphemes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::{ChangeSetBuilder, Origin};
    use crate::layout::{CellMeasure, column_of, pos_at_column};

    #[test]
    fn prebuilt_marks_give_same_columns() {
        let t = long_text();
        let o = DisplayOptions::default();
        let m = CellMeasure::default();
        let end = t.line_end(0);
        let p = PrebuiltMarks::build(&t, 0, end, &o, &m, &|| false).unwrap();
        assert_eq!(p.start(), 0);
        let mut pre = ColumnCache::new();
        pre.insert(p);
        let mut plain = ColumnCache::new();
        for pos in [end / 3, end / 2, end - 3, end] {
            let pos = (pos..=end).find(|&b| t.is_char_boundary(b)).unwrap();
            assert_eq!(
                pre.column_at(&Reader::new(&t), pos, &o, &m),
                plain.column_at(&Reader::new(&t), pos, &o, &m)
            );
            assert_eq!(pre.graphemes_at(&t, pos), plain.graphemes_mut(&t, pos));
        }
        // 取り消されたら作らない
        assert!(PrebuiltMarks::build(&t, 0, end, &o, &m, &|| true).is_none());
    }

    fn long_text() -> Text {
        let mut s = String::new();
        for i in 0..6000 {
            s.push_str(if i % 7 == 0 {
                "日本\t語x"
            } else {
                "abcdefghij"
            });
        }
        s.push('\n');
        s.push_str("short\n");
        Text::from_str(&s)
    }

    #[test]
    fn matches_plain_scan_and_survives_edits() {
        let o = DisplayOptions::default();
        let m = CellMeasure::default();
        let mut t = long_text();
        let mut c = ColumnCache::new();
        for pos in [0, 5, 9_000, 40_000, 55_000, t.line_end(0)] {
            let pos = crate::grapheme::prev_grapheme_boundary(&t, pos.min(t.len_bytes()));
            assert_eq!(
                c.column_at(&Reader::new(&t), pos, &o, &m).col,
                column_of(&t, pos, &o, &m)
            );
        }
        for col in [0u32, 100, 30_000, 50_000] {
            assert_eq!(
                c.pos_at_column(&Reader::new(&t), 0, col, &o, &m),
                pos_at_column(&t, 0, col, &o, &m)
            );
        }
        // 中ほどで編集して、前後で同じ結果になる
        let at = crate::grapheme::prev_grapheme_boundary(&t, 30_001);
        let mut b = ChangeSetBuilder::new(Origin::User);
        b.retain(at);
        b.insert("\tあ".into());
        b.retain(t.len_bytes() - at);
        let cs = b.finish();
        cs.apply(&mut t);
        c.apply(&cs);
        for pos in [10, 29_000, at, at + 4, 50_000] {
            let pos = crate::grapheme::prev_grapheme_boundary(&t, pos);
            assert_eq!(
                c.column_at(&Reader::new(&t), pos, &o, &m).col,
                column_of(&t, pos, &o, &m)
            );
        }
        let p = crate::grapheme::prev_grapheme_boundary(&t, 50_000);
        let plain = {
            let mut n = 0;
            let mut q = 0;
            while q < p {
                q = crate::grapheme::next_grapheme_boundary(&t, q);
                n += 1;
            }
            n
        };
        assert_eq!(c.graphemes_at(&t, p), plain);
        let mut fresh = ColumnCache::new();
        assert_eq!(fresh.graphemes_mut(&t, p), plain);
        assert_eq!(
            fresh.graphemes_mut(&t, p - 3_000),
            c.graphemes_at(&t, p - 3_000)
        );
        assert_eq!(fresh.graphemes_mut(&t, p), plain);
        assert_eq!(c.column_at(&Reader::new(&t), p, &o, &m).graphemes, plain);
        let (b0, c0) = c.seek(&Reader::new(&t), 0, 45_000, &o, &m);
        assert_eq!(c0, column_of(&t, b0, &o, &m));
    }
}

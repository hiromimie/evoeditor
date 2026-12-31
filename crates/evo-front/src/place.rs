//! 画面の位置と、本文の位置の変換 (05 §3.1、§4.2)。
//!
//! 位置は表示行の本文の左端から数える (行番号の欄と、横へ送った分は入れない)。
//! `width` は書記素1つの幅を返す。ホストに渡した計測と同じものを使う。

use evo_ui::{DisplayLine, Preedit};
use unicode_segmentation::UnicodeSegmentation;

/// 本文の位置の、表示行の中での位置。行の外なら `None`。
pub fn column_of(line: &DisplayLine, pos: usize, width: &dyn Fn(&str) -> u32) -> Option<u32> {
    if pos < line.range.start || pos > line.range.end {
        return None;
    }
    let mut col: u32 = 0;
    for seg in &line.segments {
        match &seg.source {
            Some(s) if seg.is_virtual => {
                if s.contains(&pos) {
                    return Some(col);
                }
            }
            Some(s) if pos < s.start => return Some(col),
            Some(s) if pos < s.end => {
                // 書いてあるとおりの文字列でなければ (タブなど)、途中の位置はない
                let before = if seg.text.len() == s.len() {
                    seg.text[..pos - s.start].graphemes(true).map(width).sum()
                } else {
                    0
                };
                return Some(col + before);
            }
            // 未確定の文字列などは、その後ろにカーソルを置く
            _ => {}
        }
        col += seg.width;
    }
    Some(col)
}

/// 主カーソルを描く位置。未確定の文字列があれば、その中のカーソルの位置にする。
pub fn caret_column(
    line: &DisplayLine,
    pos: usize,
    preedit: Option<&Preedit>,
    width: &dyn Fn(&str) -> u32,
) -> Option<u32> {
    let after = column_of(line, pos, width)?;
    let rest: u32 = preedit
        .and_then(|p| p.text.get(p.cursor..))
        .map_or(0, |s| s.graphemes(true).map(width).sum());
    Some(after.saturating_sub(rest))
}

/// 表示行の中の位置 `x` に当たる、本文の位置 (マウス)。
pub fn pos_at(line: &DisplayLine, x: u32, width: &dyn Fn(&str) -> u32) -> usize {
    let mut col: u32 = 0;
    let mut last = line.range.start;
    for seg in &line.segments {
        let end = col + seg.width;
        if let Some(s) = &seg.source {
            last = s.end;
            if x < end {
                if seg.is_virtual || seg.text.len() != s.len() {
                    return s.start;
                }
                let mut c = col;
                let mut off = 0;
                for g in seg.text.graphemes(true) {
                    c += width(g);
                    if x < c {
                        return s.start + off;
                    }
                    off += g.len();
                }
                return s.end;
            }
        }
        col = end;
    }
    last.max(line.range.start)
        .min(line.range.end)
        .max(if line.segments.is_empty() {
            line.range.start
        } else {
            line.range.end
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_ui::Segment;

    /// 半角は 10、ほかは 20 の幅。
    fn w(g: &str) -> u32 {
        if g.is_ascii() { 10 } else { 20 }
    }

    fn seg(text: &str, source: Option<std::ops::Range<usize>>, is_virtual: bool) -> Segment {
        Segment {
            text: text.into(),
            source,
            width: text.graphemes(true).map(w).sum(),
            is_virtual,
            ..Segment::default()
        }
    }

    /// `aあ`、未確定の「かな」、タブ、制御文字の表記、`b`。
    fn line() -> DisplayLine {
        DisplayLine {
            range: 100..107,
            segments: vec![
                seg("aあ", Some(100..104), false),
                seg("かな", None, true),
                seg("  ", Some(104..105), false),
                seg("^[", Some(105..106), true),
                seg("b", Some(106..107), false),
            ],
            ..DisplayLine::default()
        }
    }

    #[test]
    fn columns_and_positions_agree() {
        let l = line();
        let cols: Vec<_> = [100, 101, 104, 105, 106, 107]
            .iter()
            .map(|p| column_of(&l, *p, &w).unwrap())
            .collect();
        // 未確定の文字列の後ろに、カーソルを置く
        assert_eq!(cols, [0, 10, 70, 90, 110, 120]);
        for (p, c) in [100usize, 101, 104, 105, 106, 107].iter().zip(cols) {
            assert_eq!(pos_at(&l, c, &w), *p);
        }
        // 文字の途中を押したら、その文字の頭
        assert_eq!(pos_at(&l, 29, &w), 101);
        assert_eq!(pos_at(&l, 999, &w), 107);
        assert_eq!(column_of(&l, 99, &w), None);
    }

    #[test]
    fn caret_goes_inside_the_preedit() {
        let p = Preedit {
            text: "かな".into(),
            cursor: 3,
            target: None,
        };
        assert_eq!(caret_column(&line(), 104, Some(&p), &w), Some(50));
        assert_eq!(caret_column(&line(), 104, None, &w), Some(70));
    }
}

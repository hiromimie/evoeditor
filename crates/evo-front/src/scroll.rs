//! スクロールバーのつまみと、行の途中のスクロール (05 §4.3、§4.7)。

use evo_ui::{Effect, Event, Host, ScrollAmount, ScrollInfo, ViewId, ViewRequest};

/// スクロールバーの溝。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Track {
    /// 溝の長さ (端末は行、GUI は画素)
    pub len: u32,
    /// 見えている行数
    pub rows: u32,
    /// つまみの長さの下限
    pub min_thumb: u32,
}

/// つまみ (溝の上の端から)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thumb {
    /// 上の端
    pub top: u32,
    /// 長さ
    pub len: u32,
}

impl Track {
    /// 端末の区画の溝。1行が1つ。
    pub fn cells(rows: u32) -> Self {
        Self {
            len: rows,
            rows,
            min_thumb: 1,
        }
    }

    /// つまみの長さ、つまみの動ける長さ、送れる行数。全体が入るなら `None`。
    fn room(&self, total: u64) -> Option<(u64, u64, u64)> {
        let (track, rows) = (u64::from(self.len.max(1)), u64::from(self.rows.max(1)));
        let range = total.checked_sub(rows).filter(|r| *r > 0)?;
        let min = u64::from(self.min_thumb).clamp(1, track);
        let len = (rows * track).div_ceil(total).clamp(min, track);
        Some((len, track - len, range))
    }

    /// つまみの位置と長さ。
    pub fn thumb(&self, s: &ScrollInfo) -> Thumb {
        let Some((len, room, range)) = self.room(s.total_lines) else {
            return Thumb {
                top: 0,
                len: self.len.max(1),
            };
        };
        Thumb {
            top: ((s.first_line.min(range) * room + range / 2) / range) as u32,
            len: len as u32,
        }
    }

    /// つまみの上の端を `top` に置くときの、表示の一番上の行。全体が入るなら `None`。
    pub fn line_at(&self, total: u64, top: u32) -> Option<u64> {
        let (_, room, range) = self.room(total)?;
        (room > 0).then(|| (u64::from(top).min(room) * range + room / 2) / room)
    }

    /// 溝の `at` を押したときの、つまみの上の端からつかんだ所までの長さ。つまみの上なら
    /// つかんだ所を保ち、外なら、つまみの真ん中をそこへ持ってくる。
    pub fn grab(&self, s: &ScrollInfo, at: u32) -> u32 {
        let t = self.thumb(s);
        match at.checked_sub(t.top) {
            Some(d) if d < t.len => d,
            _ => t.len / 2,
        }
    }

    /// つかんだつまみを、ポインタの位置 `at` まで動かすときの送り先。つまみが動かなければ `None`。
    pub fn drag(&self, s: &ScrollInfo, at: u32, grabbed: u32) -> Option<ScrollAmount> {
        let top = at.min(self.len).saturating_sub(grabbed);
        if top == self.thumb(s).top {
            return None;
        }
        let line = self.line_at(s.total_lines, top)?;
        Some(ScrollAmount::ToLine(
            u32::try_from(line).unwrap_or(u32::MAX),
        ))
    }
}

/// 行の途中のスクロール (05 §4.3)。ホストは先頭の行だけを持つので、端数をここで持つ。
/// ビューごとに1つ作る。描くときは、本文を [`SmoothScroll::offset`] 行の分だけ上へずらし、
/// 見えている行を1行多く頼む。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SmoothScroll {
    offset: f64,
}

impl SmoothScroll {
    /// 先頭の行が上に隠れている量 (行の高さを 1 とする。0以上1未満)。
    pub fn offset(&self) -> f64 {
        self.offset
    }

    /// 端数を捨てる (カーソルが動いて、ホストが見える所を決めたとき)。
    pub fn reset(&mut self) {
        self.offset = 0.0;
    }

    /// `lines` 行だけ動かす (正で下へ。端数でよい)。文書の端では止まる。返ってきた効果を返す。
    pub fn scroll(&mut self, host: &mut dyn Host, view: ViewId, lines: f64) -> Vec<Effect> {
        if !lines.is_finite() {
            return Vec::new();
        }
        let to = self.offset + lines;
        let whole = to.floor();
        let mut rest = to - whole;
        let whole = whole.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
        let send = |host: &mut dyn Host, n: i32| {
            if n == 0 {
                return Vec::new();
            }
            host.handle(vec![Event::Scroll {
                view,
                amount: ScrollAmount::Lines(n),
            }])
        };
        let ends = |host: &mut dyn Host| host.view(&ViewRequest { view, rows: 1 }).scroll;
        let mut out;
        if whole < 0 {
            // 端数は1行多く戻して作る。先頭に着いていたら、もう戻せないので端数もない
            out = send(host, whole + 1);
            if ends(host).at_start {
                rest = 0.0;
            } else {
                out.extend(send(host, -1));
            }
        } else {
            out = send(host, whole);
            if ends(host).at_end {
                rest = 0.0;
            }
        }
        self.offset = rest;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_ui::{ShellModel, ViewModel};

    fn at(total: u64, first: u64) -> ScrollInfo {
        ScrollInfo {
            total_lines: total,
            first_line: first,
            ..ScrollInfo::default()
        }
    }

    #[test]
    fn thumb_of_a_terminal() {
        let t = |total, first| {
            let t = Track::cells(10).thumb(&at(total, first));
            (t.top, t.len)
        };
        // 画面に入るなら全体
        assert_eq!(t(5, 0), (0, 10));
        // 100 行を 10 行で見る: 長さ 1、先頭と末尾
        assert_eq!(t(100, 0), (0, 1));
        assert_eq!(t(100, 90), (9, 1));
        // 末尾より先へスクロールしても下に留まる
        assert_eq!(t(100, 99), (9, 1));
        // 20 行を 10 行で見る: 長さ 5、半分で真ん中
        assert_eq!(t(20, 5), (3, 5));
    }

    /// つまみを置いた行へ送ると、つまみはそこに描かれる (05 §4.7)。
    #[test]
    fn thumb_and_line_are_inverse() {
        let pixels = Track {
            len: 400,
            rows: 10,
            min_thumb: 24,
        };
        for (track, totals) in [
            (Track::cells(10), &[12u64, 20, 57, 100, 12_345][..]),
            (pixels, &[1_000, 12_345, 5_000_000][..]),
        ] {
            for &total in totals {
                let len = track.thumb(&at(total, 0)).len;
                assert!(len >= track.min_thumb);
                for top in 0..=(track.len - len) {
                    let first = track.line_at(total, top).unwrap();
                    assert!(first <= total - 10);
                    // 短い文書では、つまみの刻みより行が少ない
                    let got = track.thumb(&at(total, first)).top;
                    assert!(got.abs_diff(top) <= u32::from(total < 20), "{total} {top}");
                }
                assert_eq!(track.line_at(total, 9999), Some(total - 10));
            }
        }
        assert_eq!(Track::cells(10).line_at(10, 0), None);
    }

    #[test]
    fn grabbing_keeps_the_point_on_the_thumb() {
        let t = Track::cells(10);
        let s = at(20, 5); // 3 行目から長さ 5
        assert_eq!(t.grab(&s, 4), 1);
        assert_eq!(t.drag(&s, 4, 1), None);
        assert_eq!(t.drag(&s, 6, 1), Some(ScrollAmount::ToLine(10)));
        // 外を押したら、つまみの真ん中を持ってくる
        assert_eq!(t.grab(&s, 0), 2);
        assert_eq!(t.drag(&s, 0, 2), Some(ScrollAmount::ToLine(0)));
    }

    /// 先頭の行だけを持つホスト。
    struct Lines {
        first: i32,
        last: i32,
    }

    impl Host for Lines {
        fn handle(&mut self, events: Vec<Event>) -> Vec<Effect> {
            for e in events {
                if let Event::Scroll {
                    amount: ScrollAmount::Lines(n),
                    ..
                } = e
                {
                    self.first = self.first.saturating_add(n).clamp(0, self.last);
                }
            }
            Vec::new()
        }
        fn view(&mut self, _: &ViewRequest) -> ViewModel {
            ViewModel {
                scroll: ScrollInfo {
                    at_start: self.first == 0,
                    at_end: self.first == self.last,
                    ..ScrollInfo::default()
                },
                ..ViewModel::default()
            }
        }
        fn shell(&mut self) -> ShellModel {
            ShellModel::default()
        }
    }

    #[test]
    fn smooth_scroll_moves_by_fractions_and_stops_at_the_ends() {
        let mut h = Lines { first: 0, last: 5 };
        let mut s = SmoothScroll::default();
        let mut go = |h: &mut Lines, n: f64| {
            let _ = s.scroll(h, ViewId(1), n);
            (h.first, s.offset())
        };
        assert_eq!(go(&mut h, -0.5), (0, 0.0));
        assert_eq!(go(&mut h, 0.25), (0, 0.25));
        assert_eq!(go(&mut h, 1.0), (1, 0.25));
        assert_eq!(go(&mut h, -0.5), (0, 0.75));
        assert_eq!(go(&mut h, 2.5), (3, 0.25));
        // 先頭の行まで戻るのと、先頭を越えるのを見分ける
        assert_eq!(go(&mut h, -2.5), (0, 0.75));
        assert_eq!(go(&mut h, 2.25), (3, 0.0));
        assert_eq!(go(&mut h, -3.5), (0, 0.0));
        // 最後の行が一番上に来たら止まる
        assert_eq!(go(&mut h, 99.5), (5, 0.0));
        assert_eq!(go(&mut h, 0.5), (5, 0.0));
        assert_eq!(go(&mut h, f64::NAN), (5, 0.0));
    }
}

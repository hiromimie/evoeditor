//! 本文を前から順に読む窓口 (ADR-0114)。

use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;

use crate::text::Text;

/// 本文の近くの場所を続けて読む窓口。答えは [`Text`] の同じ名前の関数と同じ。
///
/// `Text` は呼ぶたびに木を根からたどる。ここでは今いる塊と行を覚え、続きの行や同じ塊の中なら
/// たどらずに答える。たくさんの行やカーソルを前から順に扱う処理で使う。
#[derive(Debug)]
pub struct Reader<'a> {
    text: &'a Text,
    len: usize,
    lines: usize,
    /// 今いる塊と、その始まりのバイト位置
    chunk: Cell<(&'a str, usize)>,
    /// 今いる行
    line: Cell<LineSpan>,
}

/// 1つの論理行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSpan {
    /// 番号 (0 から)
    pub line: usize,
    /// 始まり
    pub start: usize,
    /// 終わり (改行を除く)
    pub end: usize,
    /// 改行を含めた終わり
    pub next: usize,
}

impl<'a> Reader<'a> {
    /// 作る。軽いので、1回だけの処理でも使ってよい。
    pub fn new(text: &'a Text) -> Self {
        // まだどこにもいない。どの位置もここより前になる
        let nowhere = LineSpan {
            line: usize::MAX - 1,
            start: usize::MAX,
            end: usize::MAX,
            next: usize::MAX,
        };
        Self {
            text,
            len: text.len_bytes(),
            lines: text.len_lines(),
            chunk: Cell::new(("", 0)),
            line: Cell::new(nowhere),
        }
    }

    /// 読んでいる本文。
    pub fn text(&self) -> &'a Text {
        self.text
    }

    /// 位置 `at` (末尾より前) を含む塊と、その始まり。
    fn chunk_at(&self, at: usize) -> (&'a str, usize) {
        let (s, start) = self.chunk.get();
        if start <= at && at < start + s.len() {
            return (s, start);
        }
        let (s, start, _, _) = self.text.as_rope().chunk_at_byte(at);
        self.chunk.set((s, start));
        (s, start)
    }

    /// `start` から始まる行 `line`。
    fn span_from(&self, line: usize, start: usize) -> LineSpan {
        let mut next = self.len;
        let mut at = start;
        // 改行を探して、塊を1つか2つ見る。長い行は木に任せる
        for _ in 0..2 {
            if at >= self.len {
                break;
            }
            let (s, from) = self.chunk_at(at);
            let rest = &s.as_bytes()[at - from..];
            if let Some(i) = rest.iter().position(|b| matches!(b, b'\n' | b'\r')) {
                // CRLF が塊の境目で分かれることはない
                let crlf = rest[i] == b'\r' && rest.get(i + 1) == Some(&b'\n');
                let end = at + i;
                return LineSpan {
                    line,
                    start,
                    end,
                    next: end + 1 + usize::from(crlf),
                };
            }
            at = from + s.len();
        }
        if at < self.len {
            next = self.text.line_start(line + 1);
        }
        let end = match next.checked_sub(1).filter(|p| *p >= start) {
            None => next,
            Some(p) => match self.byte(p) {
                b'\n' if p > start && self.byte(p - 1) == b'\r' => p - 1,
                b'\n' | b'\r' => p,
                _ => next,
            },
        };
        LineSpan {
            line,
            start,
            end,
            next,
        }
    }

    /// 行の範囲。`line` が行の数以上なら、末尾の空の範囲。
    pub fn line(&self, line: usize) -> LineSpan {
        let cur = self.line.get();
        if line == cur.line {
            return cur;
        }
        if line >= self.lines {
            return LineSpan {
                line,
                start: self.len,
                end: self.len,
                next: self.len,
            };
        }
        let start = if line == cur.line + 1 {
            cur.next
        } else {
            self.text.line_start(line)
        };
        let l = self.span_from(line, start);
        self.line.set(l);
        l
    }

    /// 行の先頭。
    pub fn line_start(&self, line: usize) -> usize {
        let cur = self.line.get();
        if line == cur.line + 1 {
            return cur.next;
        }
        self.line(line).start
    }

    /// 行の終わり (改行を除く)。
    pub fn line_end(&self, line: usize) -> usize {
        self.line(line).end
    }

    /// 行の改行を含めた終わり。
    pub fn line_end_with_eol(&self, line: usize) -> usize {
        self.line(line).next
    }

    /// 位置を含む行の番号。
    pub fn line_of(&self, at: usize) -> usize {
        let at = at.min(self.len);
        let inside = |l: LineSpan| l.start <= at && (at < l.next || l.line + 1 == self.lines);
        let cur = self.line.get();
        if inside(cur) {
            return cur.line;
        }
        if at >= cur.next && inside(self.line(cur.line + 1)) {
            return cur.line + 1;
        }
        self.text.line_of(at)
    }

    /// 1バイト。範囲の外なら 0。
    pub fn byte(&self, at: usize) -> u8 {
        if at >= self.len {
            return 0;
        }
        let (s, start) = self.chunk_at(at);
        s.as_bytes()[at - start]
    }

    /// その位置が文字の境界か。
    pub fn is_char_boundary(&self, at: usize) -> bool {
        at == self.len || (at < self.len && (self.byte(at) & 0xC0) != 0x80)
    }

    /// 位置の文字 (`at` は文字の境界)。末尾なら `None`。
    pub fn char_at(&self, at: usize) -> Option<char> {
        if at >= self.len {
            return None;
        }
        let (s, start) = self.chunk_at(at);
        s.get(at - start..)?.chars().next()
    }

    /// 位置の直前の文字 (`at` は文字の境界)。先頭なら `None`。
    pub fn char_before(&self, at: usize) -> Option<char> {
        if at == 0 || at > self.len {
            return None;
        }
        let (s, start) = self.chunk_at(at - 1);
        s.get(..at - start)?.chars().next_back()
    }

    /// 範囲の文字列。1つの塊に入っていれば写しを作らない。
    pub fn slice(&self, range: Range<usize>) -> Cow<'a, str> {
        match self.part(range.clone()) {
            Some(s) => Cow::Borrowed(s),
            None => Cow::Owned(self.text.slice_to_string(range)),
        }
    }

    /// 範囲の文字列が1つの塊に入っていれば、その文字列。
    pub(crate) fn part(&self, range: Range<usize>) -> Option<&'a str> {
        if range.start >= range.end || range.end > self.len {
            return None;
        }
        let (s, start) = self.chunk_at(range.start);
        s.get(range.start - start..range.end - start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// どんな順に尋ねても、`Text` と同じ答えになる。
        #[test]
        fn answers_match_text(
            s in prop::collection::vec(
                prop_oneof!["[a-zあ\t ]{0,9}", Just("\n".to_owned()), Just("\r\n".to_owned()),
                    Just("\r".to_owned()), "[a-z日本]{600,900}"],
                0..60,
            ),
            asks in prop::collection::vec((0usize..80, 0usize..9000), 1..60),
        ) {
            let s = s.concat();
            let t = Text::from_str(&s);
            let r = Reader::new(&t);
            for l in 0..t.len_lines() + 2 {
                prop_assert_eq!(r.line_start(l), t.line_start(l));
                prop_assert_eq!(r.line_end(l), t.line_end(l));
                prop_assert_eq!(r.line_end_with_eol(l), t.line_end_with_eol(l));
            }
            for (l, p) in asks {
                prop_assert_eq!(r.line_of(p), t.line_of(p));
                prop_assert_eq!(r.line_start(l), t.line_start(l));
                prop_assert_eq!(r.line_start(l + 1), t.line_start(l + 1));
                prop_assert_eq!(r.line_end(l), t.line_end(l));
                prop_assert_eq!(r.byte(p), t.byte(p));
                prop_assert_eq!(r.is_char_boundary(p), t.is_char_boundary(p));
                if t.is_char_boundary(p) {
                    prop_assert_eq!(r.char_at(p), t.char_at(p));
                    prop_assert_eq!(r.char_before(p), t.char_before(p));
                }
                let (a, b) = (t.line_start(l), t.line_end(l + 1));
                prop_assert_eq!(&*r.slice(a..b), t.slice_to_string(a..b));
            }
        }
    }
}

//! 本文の入れ物 (04 §1.1)。

use std::hash::{Hash, Hasher};
use std::ops::Range as StdRange;

use ropey::{Rope, RopeBuilder, RopeSlice};

use crate::eol::{Eol, EolCounts};

/// 本文。ropey のロープを包む。`clone` は O(1) で木を共有する (04 §1.4)。
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Text {
    rope: Rope,
}

impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 本文を出さない (ログに本文を書かないため。ADR-0036)
        f.debug_struct("Text")
            .field("len_bytes", &self.len_bytes())
            .finish()
    }
}

impl Text {
    /// 空の本文。
    pub fn new() -> Self {
        Self::default()
    }

    /// 文字列から作る。
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        Self {
            rope: Rope::from_str(s),
        }
    }

    /// UTF-8 のバイト数。
    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    /// 空か。
    pub fn is_empty(&self) -> bool {
        self.rope.len_bytes() == 0
    }

    /// 論理行の数。最後が改行で終わるときは、その後ろの空の行も数える。
    pub fn len_lines(&self) -> usize {
        self.rope.len_lines()
    }

    /// 行の先頭のバイト位置。`line` が行の数以上なら末尾。
    pub fn line_start(&self, line: usize) -> usize {
        if line >= self.len_lines() {
            self.len_bytes()
        } else {
            self.rope.line_to_byte(line)
        }
    }

    /// 行の終わり (改行を除く) のバイト位置。
    pub fn line_end(&self, line: usize) -> usize {
        let start = self.line_start(line);
        let full_end = self.line_start(line + 1);
        start + content_len(self.rope.byte_slice(start..full_end))
    }

    /// 行の改行を含めた終わりのバイト位置。
    pub fn line_end_with_eol(&self, line: usize) -> usize {
        self.line_start(line + 1)
    }

    /// バイト位置を含む行の番号。
    pub fn line_of(&self, byte: usize) -> usize {
        let byte = byte.min(self.len_bytes());
        let line = self.rope.byte_to_line(byte);
        // CRLF の CR と LF の間は、行の中として扱う
        line.min(self.len_lines().saturating_sub(1))
    }

    /// 行の改行の種類。改行がない (最後の行) なら `None`。
    pub fn line_eol(&self, line: usize) -> Option<Eol> {
        let end = self.line_end(line);
        let full = self.line_end_with_eol(line);
        match full - end {
            2 => Some(Eol::CrLf),
            1 => match self.byte(end) {
                b'\r' => Some(Eol::Cr),
                _ => Some(Eol::Lf),
            },
            _ => None,
        }
    }

    /// バイト位置の1バイト。範囲外なら 0。
    pub fn byte(&self, at: usize) -> u8 {
        if at >= self.len_bytes() {
            0
        } else {
            self.rope.byte(at)
        }
    }

    /// その位置が文字の境界か。
    pub fn is_char_boundary(&self, at: usize) -> bool {
        if at == 0 || at >= self.len_bytes() {
            return at <= self.len_bytes();
        }
        // UTF-8 の続きのバイト (10xxxxxx) でなければ境界
        (self.rope.byte(at) & 0xC0) != 0x80
    }

    /// 範囲の文字列を作る (写しを作る。大きな範囲には使わない)。
    pub fn slice_to_string(&self, range: StdRange<usize>) -> String {
        let range = self.clamp(range);
        self.rope.byte_slice(range).to_string()
    }

    /// 全体を文字列にする (試験と小さな文書のため)。
    pub fn to_string_lossless(&self) -> String {
        self.rope.to_string()
    }

    /// 範囲の文字列の塊を順に返す。
    pub fn chunks(&self, range: StdRange<usize>) -> Chunks<'_> {
        let range = self.clamp(range);
        Chunks {
            inner: self.rope.byte_slice(range).chunks(),
        }
    }

    /// 位置の文字 (`at` は文字の境界)。末尾なら `None`。
    pub fn char_at(&self, at: usize) -> Option<char> {
        if at >= self.len_bytes() {
            return None;
        }
        let idx = self.rope.byte_to_char(at);
        Some(self.rope.char(idx))
    }

    /// 位置の直前の文字。先頭なら `None`。
    pub fn char_before(&self, at: usize) -> Option<char> {
        if at == 0 || at > self.len_bytes() {
            return None;
        }
        let idx = self.rope.byte_to_char(at);
        if idx == 0 {
            return None;
        }
        Some(self.rope.char(idx - 1))
    }

    /// 文字の位置 (文字の数) からバイト位置へ。
    pub fn char_to_byte(&self, char_idx: usize) -> usize {
        self.rope.char_to_byte(char_idx.min(self.rope.len_chars()))
    }

    /// バイト位置から文字の位置へ。
    pub fn byte_to_char(&self, byte: usize) -> usize {
        self.rope.byte_to_char(byte.min(self.len_bytes()))
    }

    /// バイト位置から UTF-16 の位置へ (LSP との受け渡し。04 §1.2)。
    pub fn byte_to_utf16(&self, byte: usize) -> usize {
        let c = self.byte_to_char(byte);
        self.rope.char_to_utf16_cu(c)
    }

    /// UTF-16 の位置からバイト位置へ。
    pub fn utf16_to_byte(&self, utf16: usize) -> usize {
        let c = self
            .rope
            .utf16_cu_to_char(utf16.min(self.rope.len_utf16_cu()));
        self.char_to_byte(c)
    }

    /// 文字列を挿入する。
    pub fn insert(&mut self, at: usize, s: &str) {
        let c = self.rope.byte_to_char(at);
        self.rope.insert(c, s);
    }

    /// 範囲を消す。
    pub fn remove(&mut self, range: StdRange<usize>) {
        let range = self.clamp(range);
        if range.is_empty() {
            return;
        }
        let a = self.rope.byte_to_char(range.start);
        let b = self.rope.byte_to_char(range.end);
        self.rope.remove(a..b);
    }

    /// 改行の種類ごとの数を数える。
    pub fn count_eols(&self) -> EolCounts {
        let mut counts = EolCounts::default();
        let mut pending_cr = false;
        for chunk in self.rope.chunks() {
            counts.scan(chunk.as_bytes(), &mut pending_cr);
        }
        if pending_cr {
            counts.cr += 1;
        }
        counts
    }

    /// 最後が改行で終わっているか。
    pub fn ends_with_eol(&self) -> bool {
        matches!(
            self.rope.bytes_at(self.len_bytes()).prev(),
            Some(b'\n' | b'\r')
        )
    }

    /// 行ごとの差分のための、改行を含めた行の列 (evo-diff と再読み込みが使う)。
    pub fn line_tokens(&self) -> impl Iterator<Item = LineToken<'_>> + '_ {
        let n = self.len_lines();
        (0..n).filter_map(move |line| {
            let a = self.line_start(line);
            let b = self.line_end_with_eol(line);
            if a == b && line + 1 == n {
                None // 最後の改行の後ろの空の行は数えない
            } else {
                Some(LineToken {
                    slice: self.rope.byte_slice(a..b),
                })
            }
        })
    }

    /// 本文の全体の xxh3 などのハッシュを計算するために、バイトの塊を順に渡す。
    pub fn for_each_chunk(&self, mut f: impl FnMut(&str)) {
        for c in self.rope.chunks() {
            f(c);
        }
    }

    /// ropey の木を共有するための内部の参照 (regex-cursor など、同じワークスペースの検索だけで使う)。
    #[doc(hidden)]
    pub fn as_rope(&self) -> &Rope {
        &self.rope
    }

    fn clamp(&self, range: StdRange<usize>) -> StdRange<usize> {
        let len = self.len_bytes();
        range.start.min(len)..range.end.min(len).max(range.start.min(len))
    }
}

/// 改行を除いた長さ。
fn content_len(slice: RopeSlice<'_>) -> usize {
    let len = slice.len_bytes();
    if len == 0 {
        return 0;
    }
    let last = slice.byte(len - 1);
    if last == b'\n' {
        if len >= 2 && slice.byte(len - 2) == b'\r' {
            len - 2
        } else {
            len - 1
        }
    } else if last == b'\r' {
        len - 1
    } else {
        len
    }
}

/// 文字列の塊の列。
#[derive(Debug)]
pub struct Chunks<'a> {
    inner: ropey::iter::Chunks<'a>,
}

impl<'a> Iterator for Chunks<'a> {
    type Item = &'a str;
    fn next(&mut self) -> Option<&'a str> {
        self.inner.next()
    }
}

/// 行ごとの差分の単位 (改行を含む1行)。
#[derive(Debug, Clone, Copy)]
pub struct LineToken<'a> {
    slice: RopeSlice<'a>,
}

impl LineToken<'_> {
    /// 行の文字列 (改行を含む)。
    pub fn to_string_lossless(&self) -> String {
        self.slice.to_string()
    }
    /// バイト数。
    pub fn len_bytes(&self) -> usize {
        self.slice.len_bytes()
    }
    /// 改行を除いた中身。
    fn content(&self) -> RopeSlice<'_> {
        self.slice.byte_slice(..content_len(self.slice))
    }
    /// 改行を除いた中身が同じか (Git の変更行。改行の違いを比べない)。
    pub fn content_eq(&self, other: &Self) -> bool {
        self.content() == other.content()
    }
    /// 改行を除いた中身のハッシュ (`content_eq` と合う)。
    pub fn hash_content<H: Hasher>(&self, state: &mut H) {
        let c = self.content();
        state.write_usize(c.len_bytes());
        for chunk in c.chunks() {
            state.write(chunk.as_bytes());
        }
    }
}

impl PartialEq for LineToken<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.slice == other.slice
    }
}
impl Eq for LineToken<'_> {}

impl Hash for LineToken<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // 塊の切れ目によらない値にするため、バイトを順に流す
        state.write_usize(self.slice.len_bytes());
        for chunk in self.slice.chunks() {
            state.write(chunk.as_bytes());
        }
    }
}

/// 本文を少しずつ組み立てる (塊ごとの読み込み。ADR-0032)。
#[derive(Default)]
pub struct TextBuilder {
    inner: RopeBuilder,
    len: usize,
}

impl std::fmt::Debug for TextBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextBuilder")
            .field("len", &self.len)
            .finish()
    }
}

impl TextBuilder {
    /// 空の組み立て。
    pub fn new() -> Self {
        Self::default()
    }
    /// 後ろに足す。
    pub fn append(&mut self, s: &str) {
        self.len += s.len();
        self.inner.append(s);
    }
    /// これまでに足したバイト数。
    pub fn len_bytes(&self) -> usize {
        self.len
    }
    /// 組み立てを終える。
    pub fn finish(self) -> Text {
        Text {
            rope: self.inner.finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_with_mixed_eol() {
        let t = Text::from_str("a\r\nb\nc\rd");
        assert_eq!(t.len_lines(), 4);
        assert_eq!(t.line_start(1), 3);
        assert_eq!(t.line_end(0), 1);
        assert_eq!(t.line_eol(0), Some(Eol::CrLf));
        assert_eq!(t.line_eol(1), Some(Eol::Lf));
        assert_eq!(t.line_eol(2), Some(Eol::Cr));
        assert_eq!(t.line_eol(3), None);
        assert_eq!(t.line_of(2), 0); // CR と LF の間
        let c = t.count_eols();
        assert_eq!((c.crlf, c.lf, c.cr), (1, 1, 1));
    }

    #[test]
    fn other_line_breaks_are_not_lines() {
        // U+2028、U+0085、U+000B は改行にしない (04 §1.1)
        let t = Text::from_str("a\u{2028}b\u{85}c\u{b}d\u{c}e");
        assert_eq!(t.len_lines(), 1);
    }

    #[test]
    fn trailing_eol() {
        let t = Text::from_str("a\n");
        assert_eq!(t.len_lines(), 2);
        assert!(t.ends_with_eol());
        assert_eq!(t.line_tokens().count(), 1);
        assert!(!Text::from_str("a").ends_with_eol());
    }

    #[test]
    fn utf16_roundtrip() {
        let t = Text::from_str("a😀あ");
        assert_eq!(t.byte_to_utf16(5), 3);
        assert_eq!(t.utf16_to_byte(3), 5);
    }
}

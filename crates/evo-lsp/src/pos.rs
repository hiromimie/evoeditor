//! 本文のバイトの位置と LSP の位置 (行と文字) の変換 (04 §11.2)。
//!
//! LSP の「文字」は、決めた単位 (UTF-8 のバイトか UTF-16 の単位) で数えた行の頭からの位置。
//! 行の中身より後ろを指す位置は行の終わりに、文字の途中を指す位置はその文字の頭に寄せる。

use evo_text::Text;
use lsp_types::Position;

/// 位置の数え方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PosEncoding {
    /// UTF-8 のバイト
    Utf8,
    /// UTF-16 の単位 (LSP の既定)
    #[default]
    Utf16,
}

impl PosEncoding {
    /// LSP の名前。
    pub fn name(self) -> &'static str {
        match self {
            PosEncoding::Utf8 => "utf-8",
            PosEncoding::Utf16 => "utf-16",
        }
    }

    /// LSP の名前から。知らなければ `None`。
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "utf-8" => Some(PosEncoding::Utf8),
            "utf-16" => Some(PosEncoding::Utf16),
            _ => None,
        }
    }
}

/// 行の中のバイトの位置を、LSP の文字の位置にする。
pub fn col_to_lsp(line: &str, byte: usize, enc: PosEncoding) -> u32 {
    let byte = byte.min(line.len());
    let mut b = byte;
    while !line.is_char_boundary(b) {
        b -= 1;
    }
    match enc {
        PosEncoding::Utf8 => b as u32,
        PosEncoding::Utf16 => line[..b].encode_utf16().count() as u32,
    }
}

/// LSP の文字の位置を、行の中のバイトの位置にする (行の終わりと文字の頭に寄せる)。
pub fn col_from_lsp(line: &str, character: u32, enc: PosEncoding) -> usize {
    let c = character as usize;
    match enc {
        PosEncoding::Utf8 => {
            let mut b = c.min(line.len());
            while !line.is_char_boundary(b) {
                b -= 1;
            }
            b
        }
        PosEncoding::Utf16 => {
            let mut units = 0;
            for (i, ch) in line.char_indices() {
                let next = units + ch.len_utf16();
                if next > c {
                    return i;
                }
                units = next;
            }
            line.len()
        }
    }
}

/// 行の中身 (改行を除く)。
fn line_str(text: &Text, line: usize) -> String {
    text.slice_to_string(text.line_start(line)..text.line_end(line))
}

/// 本文のバイトの位置を LSP の位置にする。
pub fn to_lsp(text: &Text, byte: usize, enc: PosEncoding) -> Position {
    let byte = byte.min(text.len_bytes());
    let line = text.line_of(byte);
    let start = text.line_start(line);
    let s = line_str(text, line);
    Position::new(line as u32, col_to_lsp(&s, byte - start, enc))
}

/// LSP の位置を本文のバイトの位置にする。行が本文より後ろなら本文の終わり。
pub fn from_lsp(text: &Text, pos: Position, enc: PosEncoding) -> usize {
    let line = pos.line as usize;
    if line >= text.len_lines() {
        return text.len_bytes();
    }
    let s = line_str(text, line);
    text.line_start(line) + col_from_lsp(&s, pos.character, enc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_counts_surrogate_pairs() {
        // 😀 は UTF-16 で2単位、UTF-8 で4バイト。é は結合文字 (e + U+0301)
        let t = Text::from_str("a😀b\nxe\u{301}y\n");
        let b = "a😀".len();
        assert_eq!(to_lsp(&t, b, PosEncoding::Utf16), Position::new(0, 3));
        assert_eq!(to_lsp(&t, b, PosEncoding::Utf8), Position::new(0, 5));
        assert_eq!(from_lsp(&t, Position::new(0, 3), PosEncoding::Utf16), b);
        // サロゲートの途中は文字の頭に寄せる
        assert_eq!(from_lsp(&t, Position::new(0, 2), PosEncoding::Utf16), 1);
        // 結合文字は別の文字として数える
        let y = t.line_start(1) + "xe\u{301}".len();
        assert_eq!(to_lsp(&t, y, PosEncoding::Utf16), Position::new(1, 3));
        assert_eq!(from_lsp(&t, Position::new(1, 3), PosEncoding::Utf16), y);
        // 行より長い位置は行の終わり、本文より後ろの行は本文の終わり
        assert_eq!(
            from_lsp(&t, Position::new(0, 99), PosEncoding::Utf16),
            "a😀b".len()
        );
        assert_eq!(
            from_lsp(&t, Position::new(9, 0), PosEncoding::Utf8),
            t.len_bytes()
        );
        // UTF-8 で文字の途中は頭へ
        assert_eq!(from_lsp(&t, Position::new(0, 3), PosEncoding::Utf8), 1);
    }

    #[test]
    fn crlf_is_not_part_of_the_line() {
        let t = Text::from_str("ab\r\ncd");
        assert_eq!(from_lsp(&t, Position::new(0, 9), PosEncoding::Utf16), 2);
        assert_eq!(to_lsp(&t, 4, PosEncoding::Utf16), Position::new(1, 0));
    }
}

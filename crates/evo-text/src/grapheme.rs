//! 書記素と単語の境界 (04 §1.2)。カーソルは常に書記素の境界に置く。

use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

use crate::text::Text;

/// `at` の次の書記素の境界。末尾なら末尾。
pub fn next_grapheme_boundary(text: &Text, at: usize) -> usize {
    let rope = text.as_rope();
    let len = rope.len_bytes();
    if at >= len {
        return len;
    }
    let (mut chunk, mut chunk_start, _, _) = rope.chunk_at_byte(at);
    let mut gc = GraphemeCursor::new(at, len, true);
    loop {
        match gc.next_boundary(chunk, chunk_start) {
            Ok(None) => return len,
            Ok(Some(n)) => return n,
            Err(GraphemeIncomplete::NextChunk) => {
                chunk_start += chunk.len();
                chunk = rope.chunk_at_byte(chunk_start).0;
            }
            Err(GraphemeIncomplete::PreContext(n)) => {
                let (ctx, ctx_start, _, _) = rope.chunk_at_byte(n - 1);
                gc.provide_context(ctx, ctx_start);
            }
            Err(_) => {
                return (at + 1..=len)
                    .find(|&p| text.is_char_boundary(p))
                    .unwrap_or(len);
            }
        }
    }
}

/// `at` の前の書記素の境界。先頭なら 0。
pub fn prev_grapheme_boundary(text: &Text, at: usize) -> usize {
    let rope = text.as_rope();
    let len = rope.len_bytes();
    let at = at.min(len);
    if at == 0 {
        return 0;
    }
    let (mut chunk, mut chunk_start, _, _) = rope.chunk_at_byte(at);
    let mut gc = GraphemeCursor::new(at, len, true);
    loop {
        match gc.prev_boundary(chunk, chunk_start) {
            Ok(None) => return 0,
            Ok(Some(n)) => return n,
            Err(GraphemeIncomplete::PrevChunk) => {
                let (c, s, _, _) = rope.chunk_at_byte(chunk_start - 1);
                chunk = c;
                chunk_start = s;
            }
            Err(GraphemeIncomplete::PreContext(n)) => {
                let (ctx, ctx_start, _, _) = rope.chunk_at_byte(n - 1);
                gc.provide_context(ctx, ctx_start);
            }
            Err(_) => {
                return (0..at)
                    .rev()
                    .find(|&p| text.is_char_boundary(p))
                    .unwrap_or(0);
            }
        }
    }
}

/// 文字列の最初の書記素。空なら空。続く文字も ASCII なら、切れ目の表を引かない。
pub fn first_grapheme(s: &str) -> &str {
    use unicode_segmentation::UnicodeSegmentation;
    match s.as_bytes() {
        [0x20..=0x7e] | [0x20..=0x7e, 0..=0x7f, ..] => &s[..1],
        _ => s.graphemes(true).next().unwrap_or(s),
    }
}

/// 文字列を書記素に分ける。
pub fn graphemes(s: &str) -> impl Iterator<Item = &str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        let g = first_grapheme(rest);
        rest = &rest[g.len()..];
        (!g.is_empty()).then_some(g)
    })
}

/// 文字列の書記素と、その始まりのバイト位置。
pub fn grapheme_indices(s: &str) -> Vec<(usize, &str)> {
    use unicode_segmentation::UnicodeSegmentation;
    s.grapheme_indices(true).collect()
}

/// `at` が書記素の境界か。
pub fn is_grapheme_boundary(text: &Text, at: usize) -> bool {
    let rope = text.as_rope();
    let len = rope.len_bytes();
    if at == 0 || at >= len {
        return at <= len;
    }
    if !text.is_char_boundary(at) {
        return false;
    }
    let (chunk, chunk_start, _, _) = rope.chunk_at_byte(at);
    let mut gc = GraphemeCursor::new(at, len, true);
    loop {
        match gc.is_boundary(chunk, chunk_start) {
            Ok(b) => return b,
            Err(GraphemeIncomplete::PreContext(n)) => {
                let (ctx, ctx_start, _, _) = rope.chunk_at_byte(n - 1);
                gc.provide_context(ctx, ctx_start);
            }
            Err(_) => return true,
        }
    }
}

/// 単語の移動に使う文字の分類。日本語は文字の種類の切れ目を単語の切れ目とみなす。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordClass {
    /// 空白 (全角空白を含む)
    Space,
    /// 改行
    Eol,
    /// 英数字と `_`
    Word,
    /// ひらがな
    Hiragana,
    /// カタカナ (長音を含む)
    Katakana,
    /// 漢字
    Han,
    /// 全角の英数字
    Fullwidth,
    /// そのほかの記号
    Punct,
}

/// 文字の分類。
pub fn word_class(c: char) -> WordClass {
    match c {
        '\r' | '\n' => WordClass::Eol,
        c if c.is_whitespace() => WordClass::Space,
        '\u{3041}'..='\u{309F}' => WordClass::Hiragana,
        '\u{30A0}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF66}'..='\u{FF9F}' => {
            WordClass::Katakana
        }
        '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '々'
        | '〆' => WordClass::Han,
        '\u{20000}'..='\u{3FFFF}' => WordClass::Han,
        '\u{FF10}'..='\u{FF19}' | '\u{FF21}'..='\u{FF3A}' | '\u{FF41}'..='\u{FF5A}' => {
            WordClass::Fullwidth
        }
        c if c.is_alphanumeric() || c == '_' => WordClass::Word,
        _ => WordClass::Punct,
    }
}

/// 次の単語の境界 (Ctrl+→)。空白を飛ばし、次の分類の切れ目まで進む。
pub fn next_word_boundary(text: &Text, at: usize) -> usize {
    let len = text.len_bytes();
    let mut pos = at.min(len);
    let Some(first) = text.char_at(pos) else {
        return len;
    };
    let class = word_class(first);
    if class == WordClass::Eol {
        return next_grapheme_boundary(text, pos);
    }
    // 同じ分類の続きを進む
    while let Some(c) = text.char_at(pos) {
        if word_class(c) != class {
            break;
        }
        pos = next_grapheme_boundary(text, pos);
    }
    // 後ろの空白も進む
    if class != WordClass::Space {
        while let Some(c) = text.char_at(pos) {
            if word_class(c) != WordClass::Space {
                break;
            }
            pos = next_grapheme_boundary(text, pos);
        }
    }
    pos
}

/// 前の単語の境界 (Ctrl+←)。前の空白を飛ばし、その前の分類の始まりまで戻る。
pub fn prev_word_boundary(text: &Text, at: usize) -> usize {
    let mut pos = at.min(text.len_bytes());
    // 前の空白を戻る
    while let Some(c) = text.char_before(pos) {
        if word_class(c) != WordClass::Space {
            break;
        }
        pos = prev_grapheme_boundary(text, pos);
    }
    let Some(c) = text.char_before(pos) else {
        return 0;
    };
    let class = word_class(c);
    if class == WordClass::Eol {
        return prev_grapheme_boundary(text, pos);
    }
    while let Some(c) = text.char_before(pos) {
        if word_class(c) != class {
            break;
        }
        pos = prev_grapheme_boundary(text, pos);
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphemes() {
        // 結合文字、異体字セレクタ、ZWJ の絵文字、CRLF
        let s = "e\u{301}葛\u{E0100}👨\u{200D}👩\r\nx";
        let t = Text::from_str(s);
        let mut pos = 0;
        let mut bounds = vec![0];
        while pos < t.len_bytes() {
            pos = next_grapheme_boundary(&t, pos);
            bounds.push(pos);
        }
        assert_eq!(bounds.len(), 6);
        let mut back = vec![t.len_bytes()];
        let mut p = t.len_bytes();
        while p > 0 {
            p = prev_grapheme_boundary(&t, p);
            back.push(p);
        }
        back.reverse();
        assert_eq!(bounds, back);
        assert!(!is_grapheme_boundary(&t, 1));
        assert!(is_grapheme_boundary(&t, 3));
    }

    #[test]
    fn words_japanese() {
        let t = Text::from_str("日本語のテキスト abc");
        let p1 = next_word_boundary(&t, 0);
        assert_eq!(t.slice_to_string(0..p1), "日本語");
        let p2 = next_word_boundary(&t, p1);
        assert_eq!(t.slice_to_string(p1..p2), "の");
        let p3 = next_word_boundary(&t, p2);
        assert_eq!(t.slice_to_string(p2..p3), "テキスト ");
        assert_eq!(prev_word_boundary(&t, p3), p2);
    }
}

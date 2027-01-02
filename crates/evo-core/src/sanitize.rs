//! 表示モデルに入れる文字列から制御文字を除く (ADR-0031、05 §4.4、B6)。
//!
//! ファイル名、OS のエラー文、検索欄の文字列などに当てる。本文の表記の規則と同じく、
//! C0 と DEL は `^X`、C1・双方向の制御文字・ゼロ幅の文字は `<U+XXXX>` の形にする。

use evo_text::layout::is_bidi_control;

/// 1行の表示用の文字列にする (改行も表記にする)。
pub fn sanitize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        push_char(&mut out, c);
    }
    out
}

fn push_char(out: &mut String, c: char) {
    let u = c as u32;
    if u < 0x20 || u == 0x7F {
        out.push('^');
        out.push(if u == 0x7F {
            '?'
        } else {
            char::from_u32(u + 0x40).unwrap_or('?')
        });
    } else if (0x80..=0x9F).contains(&u)
        || is_bidi_control(c)
        || matches!(u, 0x200B..=0x200D | 0x2060 | 0xFEFF | 0x2028 | 0x2029)
        || (u & 0xFFFE) == 0xFFFE
    {
        out.push_str(&format!("<U+{u:04X}>"));
    } else {
        out.push(c);
    }
}

/// 入力欄の文字列を表示用にする。カーソルのバイト位置も写す。
pub fn sanitize_with_cursor(s: &str, cursor: usize) -> (String, usize) {
    let mut out = String::with_capacity(s.len());
    let mut mapped = None;
    for (i, c) in s.char_indices() {
        if i >= cursor && mapped.is_none() {
            mapped = Some(out.len());
        }
        push_char(&mut out, c);
    }
    let len = out.len();
    (out, mapped.unwrap_or(len))
}

/// 表示用の文字列の位置 (バイト) を、元の文字列の文字の始まりに直す ([`sanitize_with_cursor`] の逆)。
pub fn source_position(s: &str, shown: usize) -> usize {
    let mut out = String::with_capacity(s.len());
    for (i, c) in s.char_indices() {
        push_char(&mut out, c);
        if out.len() > shown {
            return i;
        }
    }
    s.len()
}

/// 文字列に制御文字 (C0、C1、DEL) が入っていないか (試験と確認用)。
pub fn has_control(s: &str) -> bool {
    s.chars().any(|c| {
        let u = c as u32;
        u < 0x20 || (0x7F..=0x9F).contains(&u)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls() {
        assert_eq!(sanitize("a\x1b[2Jb"), "a^[[2Jb");
        assert_eq!(sanitize("x\u{202E}y"), "x<U+202E>y");
        assert_eq!(sanitize("x\u{85}\r\n"), "x<U+0085>^M^J");
        assert!(!has_control(&sanitize("\u{7f}\u{9b}")));
        assert_eq!(sanitize_with_cursor("a\tb", 2), ("a^Ib".into(), 3));
        for (shown, at) in [(0, 0), (1, 1), (2, 1), (3, 2), (4, 3), (9, 3)] {
            assert_eq!(source_position("a\tb", shown), at);
        }
    }
}

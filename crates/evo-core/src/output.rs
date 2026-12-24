//! 子プロセスの出力を、本文に入れられる形にする (v0.6.16。04 §2.6、§12.3、ADR-0096)。

use std::borrow::Cow;

/// ESC で始まる列 (文字の色、端末の題名など) を消す。
///
/// 終わりのない列は、その行の終わりまでを列とみなす (後ろの行まで消さない)。
pub fn strip_escapes(s: &str) -> Cow<'_, str> {
    if !s.contains('\x1b') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('\x1b') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        rest = &rest[escape_len(rest)..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// ESC の後ろの、列の長さ (バイト)。
fn escape_len(s: &str) -> usize {
    let b = s.as_bytes();
    let is_final = |c: &u8| (0x40..=0x7e).contains(c);
    match b.first() {
        // CSI: ESC [ 引数 中間 終わりの1文字
        Some(b'[') => {
            let body = b[1..]
                .iter()
                .take_while(|c| (0x20..=0x3f).contains(*c))
                .count();
            1 + body + usize::from(b.get(1 + body).is_some_and(is_final))
        }
        // OSC など: BEL か ESC \ まで
        Some(b']' | b'P' | b'^' | b'_' | b'X') => {
            for (i, c) in b.iter().enumerate().skip(1) {
                match c {
                    0x07 => return i + 1,
                    0x1b if b.get(i + 1) == Some(&b'\\') => return i + 2,
                    0x1b | b'\n' | b'\r' => return i,
                    _ => {}
                }
            }
            b.len()
        }
        // 中間の文字の後に1文字
        Some(_) => {
            let mid = b.iter().take_while(|c| (0x20..=0x2f).contains(*c)).count();
            mid + usize::from(b.get(mid).is_some_and(|c| (0x30..=0x7e).contains(c)))
        }
        None => 0,
    }
}

/// 端末に出したときに残る文字。行の途中の CR は、そこまでを書き直す (進み具合の表示)。
pub fn last_overwrite(line: &str) -> &str {
    let line = line.trim_end_matches('\r');
    line.rfind('\r').map_or(line, |i| &line[i + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_are_removed() {
        let t = |s: &str| strip_escapes(s).into_owned();
        assert_eq!(t("素の文字"), "素の文字");
        assert_eq!(t("\x1b[1;31m赤\x1b[0m い"), "赤 い");
        assert_eq!(t("\x1b]0;題名\x07本文"), "本文");
        assert_eq!(
            t("\x1b]8;;https://example.com\x1b\\リンク\x1b]8;;\x1b\\。"),
            "リンク。"
        );
        assert_eq!(t("\x1b(B字\x1b=数"), "字数");
        assert_eq!(t("a\x1b[?25l\x1b[2Kb"), "ab");
        // 途中で終わっても、文字の境目を壊さない
        assert_eq!(t("a\x1b"), "a");
        assert_eq!(t("a\x1b[12"), "a");
        assert_eq!(t("a\x1b[1あ"), "aあ");
        assert_eq!(t("a\x1bあ"), "aあ");
        // 終わりのない列は、その行だけを消す
        assert_eq!(t("a\x1b]0;題名\n次の行"), "a\n次の行");
    }

    #[test]
    fn a_carriage_return_rewrites_the_line() {
        assert_eq!(last_overwrite("10%\r50%\r100%"), "100%");
        assert_eq!(last_overwrite("済み\r"), "済み");
        assert_eq!(last_overwrite("前\r後\r\r"), "後");
        assert_eq!(last_overwrite("ない"), "ない");
    }
}

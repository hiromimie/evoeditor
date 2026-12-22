//! 文書の中身から字下げの形 (タブか空白か、段の幅) を決める (04 §2.1.1、ADR-0087)。

use evo_text::Text;

/// 判定に使う行の数の上限。
const MAX_LINES: usize = 2000;
/// 判定に使うバイト数の上限。
const MAX_BYTES: usize = 256 * 1024;

/// 判定した字下げ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Indent {
    /// 空白で字下げしている
    pub spaces: bool,
    /// 段の幅 (空白のときだけ。決まらなければ `None`)
    pub width: Option<u32>,
}

/// 文書の頭のほうを見て、字下げの形を決める。字下げした行がなければ `None`。
pub(crate) fn detect(text: &Text) -> Option<Indent> {
    let mut end = text.len_bytes().min(MAX_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    detect_str(&text.slice_to_string(0..end))
}

fn detect_str(s: &str) -> Option<Indent> {
    let (mut tabs, mut spaces) = (0usize, 0usize);
    // 段の幅 (2〜8) ごとの数
    let mut steps = [0usize; 9];
    let mut prev = 0usize;
    for line in s.split(['\n', '\r']).take(MAX_LINES) {
        let depth = line.bytes().take_while(|b| *b == b' ').count();
        match line.as_bytes().get(depth) {
            // 空白だけの行と空の行は数えない
            None => continue,
            Some(b'\t') if depth == 0 => {
                if line.trim_start_matches(['\t', ' ']).is_empty() {
                    continue;
                }
                tabs += 1;
                prev = 0;
                continue;
            }
            Some(b'\t') if line.trim().is_empty() => continue,
            Some(_) => {}
        }
        if depth >= 2 {
            spaces += 1;
        }
        // 深くなった分だけを見る (浅くなるときは何段も戻ることがある)
        if let Some(n) = depth.checked_sub(prev).and_then(|d| steps.get_mut(d)) {
            *n += 1;
        }
        prev = depth;
    }
    if tabs == spaces {
        return None;
    }
    if tabs > spaces {
        return Some(Indent {
            spaces: false,
            width: None,
        });
    }
    let mut best: Option<(usize, u32)> = None;
    for (width, &n) in (0u32..).zip(&steps).skip(2) {
        if n > 0 && best.is_none_or(|(m, _)| n > m) {
            best = Some((n, width));
        }
    }
    Some(Indent {
        spaces: true,
        width: best.map(|(_, w)| w),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spaces(width: Option<u32>) -> Option<Indent> {
        Some(Indent {
            spaces: true,
            width,
        })
    }

    #[test]
    fn detects_common_shapes() {
        let tabs = Some(Indent {
            spaces: false,
            width: None,
        });
        for (src, want) in [
            ("", None),
            ("a\nb\n", None),
            ("a\n b\n", None), // 空白1つは字下げとみなさない
            (
                "fn a() {\n    b();\n    if c {\n        d();\n    }\n}\n",
                spaces(Some(4)),
            ),
            (
                "a:\r\n  b:\r\n    c: 1\r\n    d: 2\r\n  e:\r\n    f\r\n",
                spaces(Some(2)),
            ),
            ("a {\n\tb\n\t\tc\n}\n", tabs),
            ("a\n\tb\n  c\n", None), // 同じ数なら決めない
            // 空の行と空白だけの行は数えない
            ("a\n\t\n\t\n    \n   b\n", spaces(Some(3))),
            // 同じ数なら狭いほう
            ("a\n  b\nc\n    d\n", spaces(Some(2))),
            // どの行も同じ深さ (最初の行が 12 桁) なら幅は決めない
            ("            a\n            b\n", spaces(None)),
        ] {
            assert_eq!(detect_str(src), want, "{src:?}");
        }
    }

    #[test]
    fn looks_only_at_the_head() {
        let mut s = "x\n".repeat(MAX_LINES);
        s.push_str("\ta\n\tb\n");
        assert_eq!(detect_str(&s), None);
        let long = "あ".repeat(MAX_BYTES);
        assert_eq!(detect(&Text::from_str(&long)), None);
    }
}

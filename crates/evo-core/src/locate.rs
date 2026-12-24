//! コマンドの出力の行から、ファイルの場所を読み取る (v0.6.16。04 §12.4、ADR-0096)。
//!
//! ここは文字だけを見て、候補を並べる。ファイルがあるかは evo-app が確かめる。

use std::path::PathBuf;

/// 調べる長さ (行の頭からのバイト)。
const SCAN_BYTES: usize = 4000;
/// 1つの行から出す候補の数。
const PLACES_MAX: usize = 64;
/// 空白を含むパスのために、前へさかのぼる区切りの数。
const STARTS_MAX: usize = 12;

/// 場所の候補。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place<'a> {
    /// パスの文字列
    pub path: &'a str,
    /// 行 (1 から)
    pub line: usize,
    /// 桁 (1 から。文字の数)
    pub column: Option<usize>,
}

/// 移る先。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// 絶対のパス
    pub path: PathBuf,
    /// 行 (1 から)
    pub line: usize,
    /// 桁 (1 から。文字の数)
    pub column: Option<usize>,
}

/// 行の中の場所の候補を、左から順に返す。同じ所では、短いパスを先にする。
pub fn places(line: &str) -> Vec<Place<'_>> {
    let mut end = line.len().min(SCAN_BYTES);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    let line = &line[..end];
    let mut out = Vec::new();
    for (i, c) in line.char_indices() {
        let head = &line[..i];
        let tail = &line[i..];
        let found = match c {
            ':' => after_colon(&tail[1..]),
            '(' => in_brackets(&tail[1..], ')'),
            '"' => tail.strip_prefix("\", line ").and_then(only_line),
            ' ' => tail.strip_prefix(" on line ").and_then(only_line),
            _ => None,
        };
        let Some((row, column)) = found.filter(|(row, _)| *row > 0) else {
            continue;
        };
        for path in paths_ending(head, c == '"') {
            out.push(Place {
                path,
                line: row,
                column: column.filter(|c| *c > 0),
            });
            if out.len() >= PLACES_MAX {
                return out;
            }
        }
    }
    out
}

/// 先頭の数字と、その後ろ。
fn number(s: &str) -> Option<(usize, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    // 9桁を超える行はない (時刻の数字などを除く)
    if n == 0 || n > 9 {
        return None;
    }
    Some((s[..n].parse().ok()?, &s[n..]))
}

/// 数字の後ろが、語の続きではないか (`a:12ms` を除く)。
fn ends_here(rest: &str) -> bool {
    !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
}

/// `:行`、`:行:桁`、`:[行,桁]`。
fn after_colon(s: &str) -> Option<(usize, Option<usize>)> {
    if let Some(s) = s.strip_prefix('[') {
        return in_brackets(s, ']').filter(|(_, c)| c.is_some());
    }
    let (line, rest) = number(s)?;
    if let Some((column, rest)) = rest.strip_prefix(':').and_then(number)
        && ends_here(rest)
    {
        return Some((line, Some(column)));
    }
    ends_here(rest).then_some((line, None))
}

/// `(` の後ろの `行)`、`行,桁)`、`行,桁,行,桁)`。
fn in_brackets(s: &str, close: char) -> Option<(usize, Option<usize>)> {
    let (line, mut rest) = number(s)?;
    let mut column = None;
    for _ in 0..3 {
        let Some((n, r)) = rest
            .strip_prefix(',')
            .and_then(|r| number(r.trim_start_matches(' ')))
        else {
            break;
        };
        column.get_or_insert(n);
        rest = r;
    }
    rest.starts_with(close).then_some((line, column))
}

fn only_line(s: &str) -> Option<(usize, Option<usize>)> {
    let (line, rest) = number(s)?;
    ends_here(rest).then_some((line, None))
}

/// `head` の終わりで終わるパスの候補 (短い順)。`quoted` は、`"` で囲んだものか。
fn paths_ending(head: &str, quoted: bool) -> impl Iterator<Item = &str> {
    let head = head.trim_end_matches(['"', '\'', '`', ']', ')', '」', '』']);
    let cut = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '`' | '(' | '[' | '<' | '=' | ',' | '「' | '『' | '（' | '：' | '、'
            )
    };
    head.char_indices()
        .rev()
        .filter(move |(_, c)| if quoted { *c == '"' } else { cut(*c) })
        .map(|(i, c)| i + c.len_utf8())
        .take(STARTS_MAX)
        .chain((!quoted).then_some(0))
        .map(move |i| &head[i..])
        .filter(|p| {
            // 区切りの直後から始まるものだけ。名前のないもの (`:12`) と、数字だけのもの
            // (時刻の `12:34`) は除く
            p.starts_with(|c: char| !c.is_whitespace())
                && !p.bytes().all(|b| b.is_ascii_digit() || b == b':')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `path` が候補にあれば、最初の (行, 桁)。
    fn at(line: &str, path: &str) -> Option<(usize, Option<usize>)> {
        places(line)
            .into_iter()
            .find(|p| p.path == path)
            .map(|p| (p.line, p.column))
    }

    #[test]
    fn common_forms() {
        assert_eq!(
            at("  --> src/main.rs:3:5", "src/main.rs"),
            Some((3, Some(5)))
        );
        assert_eq!(
            at("src\\a.go:12: undefined: x", "src\\a.go"),
            Some((12, None))
        );
        assert_eq!(
            at("[ERROR] /w/Foo.java:[12,5] ';' expected", "/w/Foo.java"),
            Some((12, Some(5)))
        );
        assert_eq!(at("a.ts(3,5): error TS1005", "a.ts"), Some((3, Some(5))));
        assert_eq!(
            at("main.cpp(12): error C2065", "main.cpp"),
            Some((12, None))
        );
        assert_eq!(
            at("Program.cs(3,5,3,9): error CS0103", "Program.cs"),
            Some((3, Some(5)))
        );
        assert_eq!(
            at("  File \"my app/a.py\", line 3, in <module>", "my app/a.py"),
            Some((3, None))
        );
        assert_eq!(
            at(
                "PHP Fatal error: x in /var/www/a.php on line 8",
                "/var/www/a.php"
            ),
            Some((8, None))
        );
        assert_eq!(at("'a b.txt':4", "a b.txt"), Some((4, None)));
    }

    #[test]
    fn windows_drives_and_urls() {
        let line = "C:\\src\\a.go:12:7: x";
        assert_eq!(at(line, "C:\\src\\a.go"), Some((12, Some(7))));
        assert_eq!(
            at("at file:///w/a.mjs:3:9", "file:///w/a.mjs"),
            Some((3, Some(9)))
        );
        assert_eq!(
            at("(file:///w/a.mjs:3:9)", "file:///w/a.mjs"),
            Some((3, Some(9)))
        );
    }

    #[test]
    fn japanese_and_spaces() {
        assert_eq!(
            at("エラー：資料/設計.md:3", "資料/設計.md"),
            Some((3, None))
        );
        let line = "warning: C:\\My Docs\\メモ 1.txt:5:2: 注意";
        assert_eq!(at(line, "C:\\My Docs\\メモ 1.txt"), Some((5, Some(2))));
        // 短いものを先に試す
        let all: Vec<&str> = places(line).iter().map(|p| p.path).collect();
        assert_eq!(all[0], "1.txt");
    }

    #[test]
    fn not_a_place() {
        for s in [
            "",
            "12:34:56 開始",
            "a.rs:0",
            "wait:12ms",
            "a.rs:",
            ":12",
            "f(x, 1)",
            "12345678901:1",
        ] {
            assert_eq!(places(s), [], "{s}");
        }
        // 先頭だけを調べる
        let long = format!("{} a.rs:3", "あ".repeat(2000));
        assert_eq!(at(&long, "a.rs"), None);
    }
}

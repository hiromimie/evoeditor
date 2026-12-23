//! PHP の簡易の色付け (04 §9.5)。
//!
//! `<?php` か `<?=` から `?>` までを PHP として読む。外側 (HTML など) には色を付けない。
//! キーワードは大文字と小文字を区別しない。変数 (`$名前`) には色を付けない。

use std::sync::Arc;

use logos::Logos;

use super::{Out, State, Style, is_ident, peek, scan_quoted};

/// PHP の中 (0 は外側)
const CODE: u8 = 1;
/// ブロックコメントの中
const BLOCK: u8 = 2;
/// 説明のブロックコメントの中 (`/** */`)
const BLOCK_DOC: u8 = 3;
/// `'…'` の中
const SQ: u8 = 4;
/// `"…"` の中
const DQ: u8 = 5;
/// `` `…` `` の中
const SHELL: u8 = 6;
/// ヒアドキュメントの中 (`tag` は終わりの印、`n` が 1 なら Nowdoc)
const HEREDOC: u8 = 7;

const KEYWORDS: &[&str] = &[
    "abstract",
    "and",
    "as",
    "break",
    "case",
    "catch",
    "class",
    "clone",
    "const",
    "continue",
    "declare",
    "default",
    "die",
    "do",
    "echo",
    "else",
    "elseif",
    "empty",
    "enddeclare",
    "endfor",
    "endforeach",
    "endif",
    "endswitch",
    "endwhile",
    "enum",
    "eval",
    "exit",
    "extends",
    "final",
    "finally",
    "fn",
    "for",
    "foreach",
    "function",
    "global",
    "goto",
    "if",
    "implements",
    "include",
    "include_once",
    "instanceof",
    "insteadof",
    "interface",
    "isset",
    "list",
    "match",
    "namespace",
    "new",
    "or",
    "print",
    "private",
    "protected",
    "public",
    "readonly",
    "require",
    "require_once",
    "return",
    "static",
    "switch",
    "throw",
    "trait",
    "try",
    "unset",
    "use",
    "var",
    "while",
    "xor",
    "yield",
];
const TYPES: &[&str] = &[
    "array", "bool", "callable", "float", "int", "iterable", "mixed", "never", "object", "parent",
    "self", "string", "void",
];
const CONSTS: &[&str] = &["true", "false", "null"];
/// 次の識別子を型の名前にするキーワード
const DEF_TYPE: &[&str] = &[
    "class",
    "enum",
    "extends",
    "implements",
    "instanceof",
    "interface",
    "new",
    "trait",
];

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r\x0B]+")]
enum Tok {
    #[regex(r"[A-Za-z_\x{80}-\x{10FFFF}][A-Za-z0-9_\x{80}-\x{10FFFF}]*")]
    Ident,
    #[regex(r"\$[A-Za-z_\x{80}-\x{10FFFF}][A-Za-z0-9_\x{80}-\x{10FFFF}]*")]
    Variable,
    #[regex(r"[0-9][0-9A-Za-z_]*(\.[0-9][0-9A-Za-z_]*)?")]
    #[regex(r"\.[0-9][0-9A-Za-z_]*")]
    Number,
    #[token("//")]
    #[token("#")]
    LineComment,
    #[token("#[")]
    Attribute,
    #[token("/*")]
    BlockComment,
    #[token("'")]
    Sq,
    #[token("\"")]
    Dq,
    #[token("`")]
    Bt,
    #[token("<<<")]
    Heredoc,
    #[token("->")]
    #[token("?->")]
    Arrow,
    #[token("?>")]
    Close,
}

/// 直前の字句。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prev {
    Other,
    /// `->` の後ろ (キーワードと同じ名前でも、メンバーの名前)
    Arrow,
    /// 関数を定義するキーワードの後ろ
    DefFn,
    /// 型の名前が続くキーワードの後ろ
    DefType,
}

/// 1行の色を求める。
pub(super) fn line(s: &str, state: &State, out: &mut Out) -> State {
    let mut st = state.clone();
    let mut pos = 0;
    loop {
        let r = match st.mode {
            0 => outside(s, pos, out),
            CODE => code(s, pos, out),
            _ => resume(s, pos, &st, out),
        };
        match r {
            Ok((p, ns)) => {
                pos = p;
                st = ns;
            }
            Err(end) => return end,
        }
    }
}

/// 続きの位置と状態。行の終わりに着いたら、次の行の始まりの状態を `Err` で返す。
type Step = Result<(usize, State), State>;

fn in_code() -> State {
    State::new(CODE, 0)
}

/// PHP の外側。`<?php`、`<?=`、`<?` を探す (`<?xml` は除く)。
fn outside(s: &str, pos: usize, out: &mut Out) -> Step {
    let mut from = pos;
    while let Some(i) = s[from..].find("<?") {
        let (a, b) = (from + i, from + i + 2);
        let word: &str = &s[b..];
        let word = &word[..word.find(|c| !is_ident(c)).unwrap_or(word.len())];
        let end = if word.eq_ignore_ascii_case("php") {
            b + word.len()
        } else if peek(s, b) == Some('=') {
            b + 1
        } else if word.is_empty() {
            b
        } else {
            from = b;
            continue;
        };
        out.push(a..end, Style::Tag);
        return Ok((end, in_code()));
    }
    Err(State::default())
}

/// コメントや文字列の続きを読む。
fn resume(s: &str, pos: usize, st: &State, out: &mut Out) -> Step {
    match st.mode {
        BLOCK | BLOCK_DOC => {
            let style = if st.mode == BLOCK {
                Style::Comment
            } else {
                Style::CommentDoc
            };
            let end = s[pos..].find("*/").map(|i| pos + i + 2);
            out.push(pos..end.unwrap_or(s.len()), style);
            end.map(|e| (e, in_code())).ok_or_else(|| st.clone())
        }
        SQ | DQ | SHELL => quoted(s, pos, pos, st.mode, out)
            .map(|e| (e, in_code()))
            .ok_or_else(|| st.clone()),
        HEREDOC => {
            let tag = st.tag.as_deref().unwrap_or("");
            let start = pos + (s[pos..].len() - s[pos..].trim_start_matches([' ', '\t']).len());
            if let Some(rest) = s[start..].strip_prefix(tag)
                && !rest.starts_with(is_ident)
            {
                let end = start + tag.len();
                out.push(start..end, Style::Label);
                return Ok((end, in_code()));
            }
            out.push(pos..s.len(), Style::String);
            if st.n == 0 {
                // 閉じの印はないので、行の終わりまでのエスケープだけを足す
                let _ = scan_quoted(s, pos, "\n", Some('\\'), false, out);
            }
            Err(st.clone())
        }
        _ => Err(State::default()),
    }
}

/// 引用の中身を `from` から読み、`start` から色を付ける。閉じたら終わりの位置。
fn quoted(s: &str, start: usize, from: usize, mode: u8, out: &mut Out) -> Option<usize> {
    let close = match mode {
        SQ => "'",
        DQ => "\"",
        _ => "`",
    };
    let mut esc = Out::default();
    let end = scan_quoted(s, from, close, Some('\\'), false, &mut esc);
    out.push(start..end.unwrap_or(s.len()), Style::String);
    // `'…'` の中で特別なのは `\'` と `\\` だけ
    out.spans.extend(
        esc.spans
            .into_iter()
            .filter(|(r, _)| mode != SQ || matches!(&s[r.clone()], "\\'" | "\\\\")),
    );
    end
}

/// ヒアドキュメントの始まり (`<<<` の後ろの `b` から)。終わりの印と、印の後ろの位置。
fn heredoc(s: &str, b: usize) -> Option<(std::ops::Range<usize>, State)> {
    let i = b + (s[b..].len() - s[b..].trim_start_matches([' ', '\t']).len());
    let quote = peek(s, i).filter(|c| matches!(c, '\'' | '"'));
    let start = i + usize::from(quote.is_some());
    let len = s[start..]
        .find(|c| !is_ident(c))
        .unwrap_or(s[start..].len());
    let end = start + len;
    if len == 0 || (quote.is_some() && peek(s, end) != quote) {
        return None;
    }
    let mut st = State::new(HEREDOC, u32::from(quote == Some('\'')));
    st.tag = Some(Arc::from(&s[start..end]));
    Some((i..end + usize::from(quote.is_some()), st))
}

/// PHP の中を読む。
fn code(s: &str, pos: usize, out: &mut Out) -> Step {
    let mut lex = Tok::lexer(&s[pos..]);
    let mut prev = Prev::Other;
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        let last = std::mem::replace(&mut prev, Prev::Other);
        match t {
            Ok(Tok::Ident) => {
                let word = &s[a..b];
                let (style, next) = ident(word, last, peek(s, b) == Some('('));
                if let Some(style) = style {
                    out.push(a..b, style);
                }
                prev = next;
            }
            Ok(Tok::Number) => out.push(a..b, Style::Number),
            Ok(Tok::LineComment) => {
                // 行のコメントは `?>` の手前で終わる
                let end = s[b..].find("?>").map_or(s.len(), |i| b + i);
                out.push(a..end, Style::Comment);
                lex.bump(end - b);
            }
            Ok(Tok::Attribute) => {
                let end = s[b..].find(']').map_or(s.len(), |i| b + i + 1);
                out.push(a..end, Style::Attribute);
                lex.bump(end - b);
            }
            Ok(Tok::BlockComment) => {
                let doc = s[b..].starts_with('*') && !s[b..].starts_with("*/");
                let (mode, style) = if doc {
                    (BLOCK_DOC, Style::CommentDoc)
                } else {
                    (BLOCK, Style::Comment)
                };
                out.push(a..b, style);
                return Ok((b, State::new(mode, 0)));
            }
            Ok(t @ (Tok::Sq | Tok::Dq | Tok::Bt)) => {
                let mode = match t {
                    Tok::Sq => SQ,
                    Tok::Dq => DQ,
                    _ => SHELL,
                };
                match quoted(s, a, b, mode, out) {
                    Some(end) => lex.bump(end - b),
                    None => return Err(State::new(mode, 0)),
                }
            }
            Ok(Tok::Heredoc) => {
                if let Some((r, st)) = heredoc(s, b) {
                    out.push(r, Style::Label);
                    return Err(st);
                }
            }
            Ok(Tok::Arrow) => prev = Prev::Arrow,
            Ok(Tok::Close) => {
                out.push(a..b, Style::Tag);
                return Ok((b, State::default()));
            }
            Ok(Tok::Variable) | Err(()) => {}
        }
    }
    Err(in_code())
}

/// 識別子の色と、次の識別子の見方。`call` は、すぐ後ろが `(` か。
fn ident(word: &str, prev: Prev, call: bool) -> (Option<Style>, Prev) {
    if prev == Prev::Arrow || prev == Prev::DefFn {
        return (
            (call || prev == Prev::DefFn).then_some(Style::Function),
            Prev::Other,
        );
    }
    let lower = word.to_ascii_lowercase();
    let w = lower.as_str();
    if KEYWORDS.contains(&w) {
        let next = if w == "function" {
            Prev::DefFn
        } else if DEF_TYPE.contains(&w) {
            Prev::DefType
        } else {
            Prev::Other
        };
        return (Some(Style::Keyword), next);
    }
    if CONSTS.contains(&w) {
        return (Some(Style::ConstantBuiltin), Prev::Other);
    }
    if TYPES.contains(&w) {
        return (Some(Style::TypeBuiltin), Prev::Other);
    }
    if prev == Prev::DefType {
        return (Some(Style::Type), Prev::Other);
    }
    if call {
        return (Some(Style::Function), Prev::Other);
    }
    if !word.starts_with(char::is_uppercase) {
        return (None, Prev::Other);
    }
    let upper = word
        .chars()
        .all(|c| c.is_uppercase() || c.is_ascii_digit() || c == '_');
    let style = if upper && word.len() > 1 {
        Style::Constant
    } else {
        Style::Type
    };
    (Some(style), Prev::Other)
}

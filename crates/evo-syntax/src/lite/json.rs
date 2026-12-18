//! JSON の簡易の色付け (04 §9.5)。コメント (`//` と `/* */`) も受け付ける。

use logos::Logos;

use super::{Out, State, Style, peek_past_space, scan_quoted};

/// 行の始まりの状態。
const NORMAL: u8 = 0;
const BLOCK_COMMENT: u8 = 1;

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r]+")]
enum Tok {
    #[token("\"")]
    Quote,
    #[regex(r"-?[0-9][0-9]*(\.[0-9]+)?([eE][+-]?[0-9]+)?")]
    Number,
    #[token("true")]
    #[token("false")]
    #[token("null")]
    Constant,
    #[token("//")]
    LineComment,
    #[token("/*")]
    BlockComment,
    #[regex(r"[A-Za-z_][A-Za-z0-9_]*")]
    Word,
}

/// 1行の色を求める。
pub(super) fn line(s: &str, state: &State, out: &mut Out) -> State {
    let mut pos = 0;
    if state.mode == BLOCK_COMMENT {
        match s.find("*/") {
            Some(i) => {
                out.push(0..i + 2, Style::Comment);
                pos = i + 2;
            }
            None => {
                out.push(0..s.len(), Style::Comment);
                return state.clone();
            }
        }
    }
    let mut lex = Tok::lexer(&s[pos..]);
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        match t {
            Ok(Tok::Quote) => {
                let mut esc = Out::default();
                let end = scan_quoted(s, b, "\"", Some('\\'), false, &mut esc).unwrap_or(s.len());
                let style = if peek_past_space(s, end) == Some(':') {
                    Style::Property
                } else {
                    Style::String
                };
                out.push(a..end, style);
                out.spans.append(&mut esc.spans);
                lex.bump(end - b);
            }
            Ok(Tok::Number) => out.push(a..b, Style::Number),
            Ok(Tok::Constant) => out.push(a..b, Style::ConstantBuiltin),
            Ok(Tok::LineComment) => {
                out.push(a..s.len(), Style::Comment);
                return State::default();
            }
            Ok(Tok::BlockComment) => match s[b..].find("*/") {
                Some(i) => {
                    out.push(a..b + i + 2, Style::Comment);
                    lex.bump(i + 2);
                }
                None => {
                    out.push(a..s.len(), Style::Comment);
                    return State::new(BLOCK_COMMENT, 0);
                }
            },
            Ok(Tok::Word) | Err(()) => {}
        }
    }
    State::new(NORMAL, 0)
}

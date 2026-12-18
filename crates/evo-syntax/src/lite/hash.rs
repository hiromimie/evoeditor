//! `#` のコメントの仲間の簡易の色付け (04 §9.5): Python、YAML、TOML、Bash、PowerShell。

use std::sync::Arc;

use logos::Logos;

use super::{Out, State, Style, is_ident, peek, peek_past_space, scan_quoted};

/// 言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Python,
    Yaml,
    Toml,
    Bash,
    PowerShell,
}

/// 1行の色を求める。
pub(super) fn line(k: Kind, s: &str, state: &State, out: &mut Out) -> State {
    match k {
        Kind::Python => python(s, state, out),
        Kind::Yaml => yaml(s, state, out),
        Kind::Toml => toml(s, state, out),
        Kind::Bash => bash(s, state, out),
        Kind::PowerShell => powershell(s, state, out),
    }
}

/// 識別子の終わり。
fn ident_end(s: &str, mut e: usize) -> usize {
    while let Some(c) = peek(s, e).filter(|c| is_ident(*c)) {
        e += c.len_utf8();
    }
    e
}

// ---- Python ----

const PY_STR3: u8 = 1;
const PY_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "case", "class", "continue", "def", "del",
    "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with",
    "yield",
];
const PY_TYPES: &[&str] = &[
    "bool",
    "bytearray",
    "bytes",
    "complex",
    "dict",
    "float",
    "frozenset",
    "int",
    "list",
    "object",
    "set",
    "str",
    "tuple",
    "type",
];

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r\x0B]+")]
enum PyTok {
    #[regex(r"[A-Za-z_\x{80}-\x{10FFFF}][A-Za-z0-9_\x{80}-\x{10FFFF}]*")]
    Word,
    #[regex(r"[0-9][0-9A-Za-z_]*(\.[0-9A-Za-z_]*)?")]
    #[regex(r"\.[0-9][0-9A-Za-z_]*")]
    Number,
    #[token("#")]
    Hash,
    #[token("\"")]
    #[token("'")]
    Quote,
    #[token("@")]
    At,
}

fn python(s: &str, state: &State, out: &mut Out) -> State {
    let mut pos = 0;
    if state.mode == PY_STR3 {
        let close = state.tag.as_deref().unwrap_or("\"\"\"");
        let raw = state.n == 1;
        let mut esc = Out::default();
        match scan_quoted(s, 0, close, (!raw).then_some('\\'), false, &mut esc) {
            Some(end) => {
                out.push(0..end, Style::String);
                out.spans.append(&mut esc.spans);
                pos = end;
            }
            None => {
                out.push(0..s.len(), Style::String);
                out.spans.append(&mut esc.spans);
                return state.clone();
            }
        }
    }
    let mut lex = PyTok::lexer(&s[pos..]);
    let mut prev_kw: Option<&str> = None;
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        let Ok(t) = t else {
            prev_kw = None;
            continue;
        };
        match t {
            PyTok::Word => {
                let w = &s[a..b];
                let next = peek(s, b);
                if matches!(next, Some('"' | '\''))
                    && w.len() <= 2
                    && w.chars().all(|c| "rRbBuUfF".contains(c))
                {
                    let raw = w.contains(['r', 'R']);
                    match py_string(s, a, b, raw, out) {
                        Ok(end) => lex.bump(end - b),
                        Err(st) => return st,
                    }
                    prev_kw = None;
                    continue;
                }
                let style = if matches!(w, "True" | "False" | "None") {
                    Some(Style::ConstantBuiltin)
                } else if PY_KEYWORDS.contains(&w) {
                    Some(Style::Keyword)
                } else if prev_kw == Some("def") || next == Some('(') {
                    Some(Style::Function)
                } else if prev_kw == Some("class") {
                    Some(Style::Type)
                } else if PY_TYPES.contains(&w) {
                    Some(Style::TypeBuiltin)
                } else {
                    None
                };
                if let Some(st) = style {
                    out.push(a..b, st);
                }
                prev_kw = PY_KEYWORDS.contains(&w).then_some(w);
            }
            PyTok::Number => {
                out.push(a..b, Style::Number);
                prev_kw = None;
            }
            PyTok::Hash => {
                out.push(a..s.len(), Style::Comment);
                break;
            }
            PyTok::Quote => {
                match py_string(s, a, a, false, out) {
                    Ok(end) => lex.bump(end - b),
                    Err(st) => return st,
                }
                prev_kw = None;
            }
            PyTok::At => {
                // デコレーター
                let mut e = b;
                loop {
                    e = ident_end(s, e);
                    if peek(s, e) == Some('.') && peek(s, e + 1).is_some_and(is_ident) {
                        e += 1;
                    } else {
                        break;
                    }
                }
                if e > b && s[..a].trim().is_empty() {
                    out.push(a..e, Style::Attribute);
                    lex.bump(e - b);
                }
                prev_kw = None;
            }
        }
    }
    State::default()
}

/// Python の文字列 (`a` は前置きの始まり、`q` は引用符の位置)。閉じたら終わりの位置。
fn py_string(s: &str, a: usize, q: usize, raw: bool, out: &mut Out) -> Result<usize, State> {
    let quote = &s[q..q + 1];
    let triple = quote.repeat(3);
    let esc = (!raw).then_some('\\');
    let mut e = Out::default();
    if s[q..].starts_with(&triple) {
        let start = q + 3;
        let r = scan_quoted(s, start, &triple, esc, false, &mut e);
        out.push(a..r.unwrap_or(s.len()), Style::String);
        out.spans.append(&mut e.spans);
        return r.ok_or_else(|| {
            let mut st = State::new(PY_STR3, u32::from(raw));
            st.tag = Some(Arc::from(triple.as_str()));
            st
        });
    }
    let end = scan_quoted(s, q + 1, quote, esc, false, &mut e).unwrap_or(s.len());
    out.push(a..end, Style::String);
    out.spans.append(&mut e.spans);
    Ok(end)
}

// ---- YAML ----

/// ブロックの文字列 (`|`、`>`) の中。`n` は親の字下げ
const YAML_BLOCK: u8 = 1;
/// 複数行の `"…"` の中
const YAML_DQ: u8 = 2;
/// 複数行の `'…'` の中
const YAML_SQ: u8 = 3;

fn yaml(s: &str, state: &State, out: &mut Out) -> State {
    let indent = s.len() - s.trim_start_matches(' ').len();
    match state.mode {
        YAML_BLOCK => {
            if s.trim().is_empty() {
                return state.clone();
            }
            if indent as u32 > state.n {
                out.push(indent..s.len(), Style::String);
                return state.clone();
            }
        }
        YAML_DQ | YAML_SQ => {
            let (close, esc, dbl) = if state.mode == YAML_DQ {
                ("\"", Some('\\'), false)
            } else {
                ("'", None, true)
            };
            let mut e = Out::default();
            let r = scan_quoted(s, 0, close, esc, dbl, &mut e);
            out.push(0..r.unwrap_or(s.len()), Style::String);
            out.spans.append(&mut e.spans);
            match r {
                Some(end) => return yaml_rest(s, end, indent, out),
                None => return state.clone(),
            }
        }
        _ => {}
    }
    let mut i = indent;
    let rest = &s[i..];
    if rest.starts_with('#') {
        out.push(i..s.len(), Style::Comment);
        return State::default();
    }
    if rest.starts_with("---") || rest.starts_with("...") {
        return yaml_rest(s, i + 3, indent, out);
    }
    // 並びの印 `- ` を飛ばす
    while s[i..].starts_with("- ") || &s[i..] == "-" {
        i += 1;
        while peek(s, i) == Some(' ') {
            i += 1;
        }
    }
    // キー
    let key_end = match peek(s, i) {
        Some(q @ ('"' | '\'')) => {
            let mut e = Out::default();
            scan_quoted(
                s,
                i + 1,
                &q.to_string(),
                (q == '"').then_some('\\'),
                q == '\'',
                &mut e,
            )
        }
        _ => {
            let mut e = i;
            let mut found = None;
            while e < s.len() {
                let c = peek(s, e).expect("文字の境目");
                if c == ':' && matches!(peek(s, e + 1), None | Some(' ' | '\t')) {
                    found = Some(e);
                    break;
                }
                if c == '#' && e > i && s[..e].ends_with([' ', '\t']) {
                    break;
                }
                if matches!(c, '{' | '[' | '"' | '\'') && e == i {
                    break;
                }
                e += c.len_utf8();
            }
            found
        }
    };
    let mut at = i;
    if let Some(ke) = key_end
        && s[ke..].starts_with(':')
        && matches!(peek(s, ke + 1), None | Some(' ' | '\t'))
    {
        out.push(i..ke, Style::Property);
        at = ke + 1;
    }
    yaml_value(s, at, i, out)
}

/// `at` からの値。`key_col` は値の持ち主の字下げ (ブロックの文字列の終わりに使う)。
fn yaml_value(s: &str, at: usize, key_col: usize, out: &mut Out) -> State {
    let v = at + (s[at..].len() - s[at..].trim_start().len());
    let rest = &s[v..];
    if rest.is_empty() {
        return State::default();
    }
    match rest.as_bytes()[0] {
        b'#' => {
            out.push(v..s.len(), Style::Comment);
            State::default()
        }
        b'|' | b'>' => {
            // 印の後ろはコメントだけ
            if let Some(h) = rest.find(" #") {
                out.push(v + h + 1..s.len(), Style::Comment);
            }
            State::new(YAML_BLOCK, key_col as u32)
        }
        b'"' | b'\'' => {
            let dq = rest.starts_with('"');
            let mut e = Out::default();
            let r = if dq {
                scan_quoted(s, v + 1, "\"", Some('\\'), false, &mut e)
            } else {
                scan_quoted(s, v + 1, "'", None, true, &mut e)
            };
            out.push(v..r.unwrap_or(s.len()), Style::String);
            out.spans.append(&mut e.spans);
            match r {
                Some(end) => yaml_rest(s, end, key_col, out),
                None => State::new(if dq { YAML_DQ } else { YAML_SQ }, 0),
            }
        }
        b'&' | b'*' => {
            let e = v + 1 + rest[1..].find([' ', '\t']).unwrap_or(rest.len() - 1);
            out.push(v..e, Style::Label);
            yaml_value(s, e, key_col, out)
        }
        b'!' => {
            let e = v + rest.find([' ', '\t']).unwrap_or(rest.len());
            out.push(v..e, Style::Type);
            yaml_value(s, e, key_col, out)
        }
        b'[' | b'{' => yaml_flow(s, v, out),
        _ => {
            // 素の値 (コメントの前まで)
            let end = rest
                .match_indices('#')
                .find(|(i, _)| *i > 0 && rest[..*i].ends_with([' ', '\t']))
                .map_or(s.len(), |(i, _)| v + i);
            let val = s[v..end].trim_end();
            let style = yaml_scalar(val);
            if let Some(st) = style {
                out.push(v..v + val.len(), st);
            }
            if end < s.len() {
                out.push(end..s.len(), Style::Comment);
            }
            State::default()
        }
    }
}

/// 閉じた引用の後ろ (コメントだけ見る)。
fn yaml_rest(s: &str, at: usize, _key_col: usize, out: &mut Out) -> State {
    if let Some(h) = s[at..].find('#') {
        out.push(at + h..s.len(), Style::Comment);
    }
    State::default()
}

/// 素の値の色 (真偽、null、数)。
fn yaml_scalar(v: &str) -> Option<Style> {
    match v {
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" | "null" | "Null" | "NULL" | "~" => {
            Some(Style::ConstantBuiltin)
        }
        _ => {
            let t = v.strip_prefix(['-', '+']).unwrap_or(v);
            let num = !t.is_empty()
                && (t.starts_with(|c: char| c.is_ascii_digit()) || t.starts_with('.'))
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'));
            num.then_some(Style::Number)
        }
    }
}

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r\x0B,]+")]
enum FlowTok {
    #[token("\"")]
    Dq,
    #[token("'")]
    Sq,
    #[token("#")]
    Hash,
    #[regex(r"[^ \t\f\r\x0B,\[\]{}:#'\x22]+")]
    Plain,
}

/// 流れの形 (`[…]`、`{…}`) の値。行の中だけを見る。
fn yaml_flow(s: &str, at: usize, out: &mut Out) -> State {
    let mut lex = FlowTok::lexer(&s[at..]);
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (at + r.start, at + r.end);
        match t {
            Ok(FlowTok::Dq | FlowTok::Sq) => {
                let dq = s[a..].starts_with('"');
                let mut e = Out::default();
                let end = if dq {
                    scan_quoted(s, b, "\"", Some('\\'), false, &mut e)
                } else {
                    scan_quoted(s, b, "'", None, true, &mut e)
                }
                .unwrap_or(s.len());
                let style = if peek_past_space(s, end) == Some(':') {
                    Style::Property
                } else {
                    Style::String
                };
                out.push(a..end, style);
                out.spans.append(&mut e.spans);
                lex.bump(end - b);
            }
            Ok(FlowTok::Hash) => {
                if s[..a].ends_with([' ', '\t']) {
                    out.push(a..s.len(), Style::Comment);
                    break;
                }
            }
            Ok(FlowTok::Plain) => {
                if peek(s, b) == Some(':') {
                    out.push(a..b, Style::Property);
                } else if let Some(st) = yaml_scalar(&s[a..b]) {
                    out.push(a..b, st);
                }
            }
            Err(()) => {}
        }
    }
    State::default()
}

// ---- TOML ----

const TOML_ML_BASIC: u8 = 1;
const TOML_ML_LITERAL: u8 = 2;

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r]+")]
enum TomlTok {
    #[regex(r"[A-Za-z_][A-Za-z0-9_\-]*")]
    Bare,
    #[regex(r"[+\-]?[0-9][0-9A-Za-z_:.+\-]*")]
    Number,
    #[token("#")]
    Hash,
    #[token("\"")]
    Dq,
    #[token("'")]
    Sq,
}

fn toml(s: &str, state: &State, out: &mut Out) -> State {
    let mut pos = 0;
    if state.mode == TOML_ML_BASIC || state.mode == TOML_ML_LITERAL {
        let (close, esc) = if state.mode == TOML_ML_BASIC {
            ("\"\"\"", Some('\\'))
        } else {
            ("'''", None)
        };
        let mut e = Out::default();
        let r = scan_quoted(s, 0, close, esc, false, &mut e);
        out.push(0..r.unwrap_or(s.len()), Style::String);
        out.spans.append(&mut e.spans);
        match r {
            Some(end) => pos = end,
            None => return state.clone(),
        }
    }
    let t = s[pos..].trim_start();
    if pos == 0 && t.starts_with('[') {
        // 表の見出し
        let a = s.len() - t.len();
        let close = t.find(']').map_or(s.len(), |i| a + i);
        let inner = a + t.chars().take_while(|c| *c == '[').count();
        out.push(inner..close, Style::Property);
        if let Some(h) = s[close..].find('#') {
            out.push(close + h..s.len(), Style::Comment);
        }
        return State::default();
    }
    let mut lex = TomlTok::lexer(&s[pos..]);
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        match t {
            Ok(TomlTok::Bare) => {
                let w = &s[a..b];
                if matches!(peek_past_space(s, b), Some('=' | '.')) {
                    out.push(a..b, Style::Property);
                } else if w == "true" || w == "false" {
                    out.push(a..b, Style::ConstantBuiltin);
                } else if matches!(w, "inf" | "nan") {
                    out.push(a..b, Style::Number);
                }
            }
            Ok(TomlTok::Number) => {
                if matches!(peek_past_space(s, b), Some('=' | '.')) {
                    out.push(a..b, Style::Property);
                } else {
                    out.push(a..b, Style::Number);
                }
            }
            Ok(TomlTok::Hash) => {
                out.push(a..s.len(), Style::Comment);
                break;
            }
            Ok(q @ (TomlTok::Dq | TomlTok::Sq)) => {
                let (quote, esc) = if q == TomlTok::Dq {
                    ("\"", Some('\\'))
                } else {
                    ("'", None)
                };
                let triple = quote.repeat(3);
                let mut e = Out::default();
                if s[a..].starts_with(&triple) {
                    let r = scan_quoted(s, a + 3, &triple, esc, false, &mut e);
                    out.push(a..r.unwrap_or(s.len()), Style::String);
                    out.spans.append(&mut e.spans);
                    match r {
                        Some(end) => lex.bump(end - b),
                        None => {
                            let mode = if q == TomlTok::Dq {
                                TOML_ML_BASIC
                            } else {
                                TOML_ML_LITERAL
                            };
                            return State::new(mode, 0);
                        }
                    }
                    continue;
                }
                let end = scan_quoted(s, b, quote, esc, false, &mut e).unwrap_or(s.len());
                let style = if matches!(peek_past_space(s, end), Some('=' | '.')) {
                    Style::Property
                } else {
                    Style::String
                };
                out.push(a..end, style);
                out.spans.append(&mut e.spans);
                lex.bump(end - b);
            }
            Err(()) => {}
        }
    }
    State::default()
}

// ---- Bash ----

const SH_SQ: u8 = 1;
const SH_DQ: u8 = 2;
/// ヒアドキュメントの中 (`tag` は終わりの印、`n` が 1 なら行頭のタブを除いて比べる)
const SH_HEREDOC: u8 = 3;

const SH_KEYWORDS: &[&str] = &[
    "case", "coproc", "declare", "do", "done", "elif", "else", "esac", "export", "fi", "for",
    "function", "if", "in", "local", "readonly", "select", "then", "time", "typeset", "unset",
    "until", "while",
];

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r\x0B]+")]
enum ShTok {
    #[regex(r"[^ \t\f\r\x0B|&;()<>'\x22$`#\\={}]+")]
    Word,
    #[token("#")]
    Hash,
    #[token("'")]
    Sq,
    #[token("\"")]
    Dq,
    #[token("$")]
    Dollar,
    #[token("<<")]
    #[token("<<-")]
    Heredoc,
    #[token("|")]
    #[token("||")]
    #[token("&&")]
    #[token(";")]
    #[token(";;")]
    #[token("(")]
    #[token("{")]
    #[token("`")]
    Sep,
    #[token("=")]
    Eq,
    #[token("\\")]
    Backslash,
}

fn bash(s: &str, state: &State, out: &mut Out) -> State {
    let mut pos = 0;
    match state.mode {
        SH_HEREDOC => {
            let tag = state.tag.as_deref().unwrap_or("");
            let body = if state.n == 1 {
                s.trim_start_matches('\t')
            } else {
                s
            };
            if body == tag {
                out.push(s.len() - body.len()..s.len(), Style::Label);
                return State::default();
            }
            out.push(0..s.len(), Style::String);
            return state.clone();
        }
        SH_SQ => match s.find('\'') {
            Some(i) => {
                out.push(0..i + 1, Style::String);
                pos = i + 1;
            }
            None => {
                out.push(0..s.len(), Style::String);
                return state.clone();
            }
        },
        SH_DQ => match sh_dq(s, 0, 0, out) {
            Some(end) => pos = end,
            None => return state.clone(),
        },
        _ => {}
    }
    let mut lex = ShTok::lexer(&s[pos..]);
    let mut command = pos == 0 || s[..pos].trim().is_empty();
    let mut heredoc: Option<State> = None;
    // 代入 (X=1) の値を読むところ
    let mut value = false;
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        if value && t != Ok(ShTok::Word) {
            value = false;
        }
        match t {
            Ok(ShTok::Word) if value => {
                value = false;
                if s[a..b].chars().all(|c| c.is_ascii_digit()) {
                    out.push(a..b, Style::Number);
                }
            }
            Ok(ShTok::Word) => {
                let w = &s[a..b];
                if command && matches!(w, "[" | "[[" | "]" | "]]") {
                    command = false;
                } else if SH_KEYWORDS.contains(&w) && (command || w == "in" || w == "do") {
                    out.push(a..b, Style::Keyword);
                    command = !matches!(w, "in" | "function" | "for" | "select" | "case");
                } else if command && peek(s, b) == Some('=') {
                    out.push(a..b, Style::Property);
                } else if command {
                    out.push(a..b, Style::Function);
                    command = false;
                } else if w.chars().all(|c| c.is_ascii_digit()) {
                    out.push(a..b, Style::Number);
                }
            }
            Ok(ShTok::Hash) => {
                if a == 0 || s[..a].ends_with([' ', '\t', ';', '(']) {
                    out.push(a..s.len(), Style::Comment);
                    break;
                }
            }
            Ok(ShTok::Sq) => match s[b..].find('\'') {
                Some(i) => {
                    out.push(a..b + i + 1, Style::String);
                    lex.bump(i + 1);
                    command = false;
                }
                None => {
                    out.push(a..s.len(), Style::String);
                    return State::new(SH_SQ, 0);
                }
            },
            Ok(ShTok::Dq) => match sh_dq(s, b, a, out) {
                Some(end) => {
                    lex.bump(end - b);
                    command = false;
                }
                None => return State::new(SH_DQ, 0),
            },
            Ok(ShTok::Dollar) => {
                let end = sh_var(s, a, out);
                lex.bump(end - b);
                command = false;
            }
            Ok(ShTok::Heredoc) => {
                let strip = s[a..b].ends_with('-');
                let mut i = b;
                while peek(s, i) == Some(' ') {
                    i += 1;
                }
                let quote = peek(s, i).filter(|c| matches!(c, '\'' | '"'));
                let start = if quote.is_some() { i + 1 } else { i };
                let mut e = start;
                while let Some(c) = peek(s, e).filter(|c| is_ident(*c) || *c == '-') {
                    e += c.len_utf8();
                }
                if e > start {
                    // 閉じの引用符は、開きと同じものだけ含める
                    let end = if quote.is_some() && peek(s, e) == quote {
                        e + 1
                    } else {
                        e
                    };
                    out.push(i..end, Style::Label);
                    let mut st = State::new(SH_HEREDOC, u32::from(strip));
                    st.tag = Some(Arc::from(&s[start..e]));
                    heredoc = Some(st);
                    lex.bump(end - b);
                }
            }
            Ok(ShTok::Sep) => command = true,
            Ok(ShTok::Eq) => value = command && s[..a].ends_with(|c: char| is_ident(c)),
            Ok(ShTok::Backslash) => {
                if b < s.len() {
                    let w = peek(s, b).map_or(0, char::len_utf8);
                    lex.bump(w);
                }
            }
            Err(()) => {}
        }
    }
    heredoc.unwrap_or_default()
}

/// Bash の `"…"` の中 (`from` から)。`$名前` に色を付ける。閉じたら終わりの位置。
fn sh_dq(s: &str, from: usize, start: usize, out: &mut Out) -> Option<usize> {
    let mut i = from;
    let mut inner = Out::default();
    while i < s.len() {
        let c = peek(s, i).expect("文字の境目");
        match c {
            '"' => {
                out.push(start..i + 1, Style::String);
                out.spans.append(&mut inner.spans);
                return Some(i + 1);
            }
            '\\' => {
                let w = 1 + peek(s, i + 1).map_or(0, char::len_utf8);
                inner.push(i..i + w, Style::Escape);
                i += w;
            }
            '$' => i = sh_var(s, i, &mut inner).max(i + 1),
            _ => i += c.len_utf8(),
        }
    }
    out.push(start..s.len(), Style::String);
    out.spans.append(&mut inner.spans);
    None
}

/// `$名前`、`${…}`、`$1` などの変数。終わりの位置を返す (`$(` などは `$` だけ)。
fn sh_var(s: &str, at: usize, out: &mut Out) -> usize {
    let b = at + 1;
    match peek(s, b) {
        Some('{') => {
            let end = s[b..].find('}').map_or(s.len(), |i| b + i + 1);
            out.push(at..end, Style::Property);
            end
        }
        Some(c) if c.is_ascii_digit() || "?@#*$!-".contains(c) => {
            out.push(at..b + 1, Style::Property);
            b + 1
        }
        Some(c) if is_ident(c) => {
            let e = ident_end(s, b);
            out.push(at..e, Style::Property);
            e
        }
        _ => b,
    }
}

// ---- PowerShell ----

const PS_BLOCK: u8 = 1;
const PS_SQ: u8 = 2;
const PS_DQ: u8 = 3;
const PS_HERE_DQ: u8 = 4;
const PS_HERE_SQ: u8 = 5;

const PS_KEYWORDS: &[&str] = &[
    "begin",
    "break",
    "catch",
    "class",
    "clean",
    "continue",
    "data",
    "define",
    "do",
    "dynamicparam",
    "else",
    "elseif",
    "end",
    "enum",
    "exit",
    "filter",
    "finally",
    "for",
    "foreach",
    "from",
    "function",
    "hidden",
    "if",
    "in",
    "param",
    "process",
    "return",
    "static",
    "switch",
    "throw",
    "trap",
    "try",
    "until",
    "using",
    "var",
    "while",
    "workflow",
];

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r\x0B]+")]
enum PsTok {
    #[regex(r"[A-Za-z_\x{80}-\x{10FFFF}][A-Za-z0-9_\x{80}-\x{10FFFF}]*(-[A-Za-z_][A-Za-z0-9_]*)*")]
    Word,
    #[regex(r"[0-9][0-9A-Za-z_]*(\.[0-9][0-9A-Za-z_]*)?")]
    Number,
    #[token("#")]
    Hash,
    #[token("<#")]
    BlockComment,
    #[token("'")]
    Sq,
    #[token("\"")]
    Dq,
    #[token("@\"")]
    HereDq,
    #[token("@'")]
    HereSq,
    #[token("$")]
    Dollar,
    #[token("-")]
    Minus,
    #[token("[")]
    LBracket,
}

fn powershell(s: &str, state: &State, out: &mut Out) -> State {
    let mut pos = 0;
    match state.mode {
        PS_BLOCK => match s.find("#>") {
            Some(i) => {
                out.push(0..i + 2, Style::Comment);
                pos = i + 2;
            }
            None => {
                out.push(0..s.len(), Style::Comment);
                return state.clone();
            }
        },
        PS_HERE_DQ | PS_HERE_SQ => {
            let close = if state.mode == PS_HERE_DQ {
                "\"@"
            } else {
                "'@"
            };
            out.push(0..s.len(), Style::String);
            if s.trim_start().starts_with(close) {
                return State::default();
            }
            return state.clone();
        }
        PS_SQ => match ps_sq(s, 0, 0, out) {
            Some(end) => pos = end,
            None => return state.clone(),
        },
        PS_DQ => match ps_dq(s, 0, 0, out) {
            Some(end) => pos = end,
            None => return state.clone(),
        },
        _ => {}
    }
    let mut lex = PsTok::lexer(&s[pos..]);
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        match t {
            Ok(PsTok::Word) => {
                let w = &s[a..b];
                let lower = w.to_ascii_lowercase();
                if PS_KEYWORDS.contains(&lower.as_str()) {
                    out.push(a..b, Style::Keyword);
                } else if w.contains('-') || peek(s, b) == Some('(') {
                    // 動詞-名詞 のコマンド
                    out.push(a..b, Style::Function);
                }
            }
            Ok(PsTok::Number) => out.push(a..b, Style::Number),
            Ok(PsTok::Hash) => {
                out.push(a..s.len(), Style::Comment);
                break;
            }
            Ok(PsTok::BlockComment) => match s[b..].find("#>") {
                Some(i) => {
                    out.push(a..b + i + 2, Style::Comment);
                    lex.bump(i + 2);
                }
                None => {
                    out.push(a..s.len(), Style::Comment);
                    return State::new(PS_BLOCK, 0);
                }
            },
            Ok(PsTok::Sq) => match ps_sq(s, b, a, out) {
                Some(end) => lex.bump(end - b),
                None => return State::new(PS_SQ, 0),
            },
            Ok(PsTok::Dq) => match ps_dq(s, b, a, out) {
                Some(end) => lex.bump(end - b),
                None => return State::new(PS_DQ, 0),
            },
            Ok(t @ (PsTok::HereDq | PsTok::HereSq)) => {
                if s[b..].trim().is_empty() {
                    out.push(a..s.len(), Style::String);
                    return State::new(
                        if t == PsTok::HereDq {
                            PS_HERE_DQ
                        } else {
                            PS_HERE_SQ
                        },
                        0,
                    );
                }
                // 1行の @"…" は普通の文字列として読む
                let close = if t == PsTok::HereDq { "\"" } else { "'" };
                let end = s[b..].find(close).map_or(s.len(), |i| b + i + 1);
                out.push(a..end, Style::String);
                lex.bump(end - b);
            }
            Ok(PsTok::Dollar) => {
                let end = ps_var(s, a, out);
                lex.bump(end - b);
            }
            Ok(PsTok::Minus) => {
                // -Name の引数と、-eq などの演算子
                if s[..a].ends_with([' ', '\t']) && peek(s, b).is_some_and(char::is_alphabetic) {
                    let e = ident_end(s, b);
                    let w = s[b..e].to_ascii_lowercase();
                    let op = matches!(
                        w.as_str(),
                        "eq" | "ne"
                            | "gt"
                            | "ge"
                            | "lt"
                            | "le"
                            | "like"
                            | "notlike"
                            | "match"
                            | "notmatch"
                            | "contains"
                            | "notcontains"
                            | "in"
                            | "notin"
                            | "and"
                            | "or"
                            | "not"
                            | "xor"
                            | "band"
                            | "bor"
                            | "is"
                            | "isnot"
                            | "as"
                            | "replace"
                            | "split"
                            | "join"
                            | "f"
                    );
                    out.push(a..e, if op { Style::Keyword } else { Style::Parameter });
                    lex.bump(e - b);
                }
            }
            Ok(PsTok::LBracket) => {
                // [int]、[System.IO.File] の型
                let mut e = b;
                while let Some(c) =
                    peek(s, e).filter(|c| is_ident(*c) || matches!(c, '.' | '[' | ']' | ','))
                {
                    if c == ']' && !s[b..e].contains('[') {
                        break;
                    }
                    e += c.len_utf8();
                }
                if e > b && peek(s, e) == Some(']') {
                    out.push(b..e, Style::Type);
                    lex.bump(e - b);
                }
            }
            Err(()) => {}
        }
    }
    State::default()
}

/// PowerShell の `'…'` (`''` で引用符)。閉じたら終わりの位置。
fn ps_sq(s: &str, from: usize, start: usize, out: &mut Out) -> Option<usize> {
    let mut e = Out::default();
    let r = scan_quoted(s, from, "'", None, true, &mut e);
    out.push(start..r.unwrap_or(s.len()), Style::String);
    out.spans.append(&mut e.spans);
    r
}

/// PowerShell の `"…"` (`` ` `` でエスケープ、`$名前` に色)。閉じたら終わりの位置。
fn ps_dq(s: &str, from: usize, start: usize, out: &mut Out) -> Option<usize> {
    let mut i = from;
    let mut inner = Out::default();
    while i < s.len() {
        let c = peek(s, i).expect("文字の境目");
        match c {
            '"' if s[i + 1..].starts_with('"') => {
                inner.push(i..i + 2, Style::Escape);
                i += 2;
            }
            '"' => {
                out.push(start..i + 1, Style::String);
                out.spans.append(&mut inner.spans);
                return Some(i + 1);
            }
            '`' => {
                let w = 1 + peek(s, i + 1).map_or(0, char::len_utf8);
                inner.push(i..i + w, Style::Escape);
                i += w;
            }
            '$' => i = ps_var(s, i, &mut inner).max(i + 1),
            _ => i += c.len_utf8(),
        }
    }
    out.push(start..s.len(), Style::String);
    out.spans.append(&mut inner.spans);
    None
}

/// `$名前`、`${…}`、`$env:Path` などの変数。`$true` などは定数。終わりの位置を返す。
fn ps_var(s: &str, at: usize, out: &mut Out) -> usize {
    let b = at + 1;
    match peek(s, b) {
        Some('{') => {
            let end = s[b..].find('}').map_or(s.len(), |i| b + i + 1);
            out.push(at..end, Style::Property);
            end
        }
        Some(c) if is_ident(c) => {
            let mut e = ident_end(s, b);
            if peek(s, e) == Some(':') && peek(s, e + 1).is_some_and(is_ident) {
                e = ident_end(s, e + 1);
            }
            let w = s[b..e].to_ascii_lowercase();
            let st = if matches!(w.as_str(), "true" | "false" | "null") {
                Style::ConstantBuiltin
            } else {
                Style::Property
            };
            out.push(at..e, st);
            e
        }
        Some(c) if "_?^$".contains(c) => {
            out.push(at..b + 1, Style::Property);
            b + 1
        }
        _ => b,
    }
}

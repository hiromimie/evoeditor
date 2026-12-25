//! 設定とビルドのファイルの簡易の色付け (04 §9.6): INI、Properties、Dockerfile、Makefile。
//!
//! どれも行の頭で役目が決まるので、行の頭を見てから、残りを1文字ずつ読む。

use std::ops::Range;
use std::sync::Arc;

use super::{Out, State, Style, is_ident, peek, scan_quoted};

/// 言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Ini,
    Properties,
    Dockerfile,
    Makefile,
}

/// 前の行の続き (行の終わりの `\`)。
const CONT: u8 = 1;
/// Dockerfile のヒアドキュメントの中 (`tag` は終わりの印)
const HEREDOC: u8 = 2;
/// Makefile の、コマンドの行の続き
const RECIPE: u8 = 3;

/// 1行の色を求める。
pub(super) fn line(k: Kind, s: &str, state: &State, out: &mut Out) -> State {
    match k {
        Kind::Ini => ini(s, state, out),
        Kind::Properties => properties(s, state, out),
        Kind::Dockerfile => dockerfile(s, state, out),
        Kind::Makefile => makefile(s, state, out),
    }
}

/// 行の頭の空白の長さ。
fn indent(s: &str) -> usize {
    s.len() - s.trim_start().len()
}

/// `at` からの、空白までの語の終わり。
fn word_end(s: &str, at: usize) -> usize {
    s[at..]
        .find(char::is_whitespace)
        .map_or(s.len(), |i| at + i)
}

/// 行が `\` で終わるか。
fn continued(s: &str) -> bool {
    s.ends_with('\\')
}

/// 名前に使う文字の終わり。
fn name_end(s: &str, mut e: usize) -> usize {
    while let Some(c) = peek(s, e).filter(|c| is_ident(*c)) {
        e += c.len_utf8();
    }
    e
}

/// `open` で始まる組の終わり (入れ子を数える)。閉じなければ `None`。
fn balanced(s: &str, at: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in s[at..].char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(at + i + c.len_utf8());
            }
        }
    }
    None
}

/// 値がまるごと数か、決まった語なら、その色。
fn scalar(v: &str) -> Option<Style> {
    const WORDS: &[&str] = &["true", "false", "yes", "no", "on", "off", "null", "none"];
    if WORDS.iter().any(|w| v.eq_ignore_ascii_case(w)) {
        return Some(Style::ConstantBuiltin);
    }
    let digits = v.strip_prefix(['-', '+']).unwrap_or(v);
    let number = digits.starts_with(|c: char| c.is_ascii_digit())
        && digits
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '.' | 'x' | 'X' | '_'));
    // `1.0` と `0x1F` は数、`3d` や `10a` は語
    let plain = digits
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | '_'));
    (number && (plain || digits.starts_with("0x") || digits.starts_with("0X")))
        .then_some(Style::Number)
}

/// 変数の展開 (`${x}`、`$x`、`%x%`) に色を付ける。
fn expansions(s: &str, r: Range<usize>, dollar: bool, percent: bool, out: &mut Out) {
    let mut i = r.start;
    while i < r.end {
        let c = peek(s, i).expect("文字の境目");
        if dollar && c == '$' {
            let e = match peek(s, i + 1) {
                Some('{') => balanced(s, i + 1, '{', '}'),
                Some(n) if is_ident(n) => Some(name_end(s, i + 1)),
                _ => None,
            };
            if let Some(e) = e.filter(|e| *e <= r.end) {
                out.push(i..e, Style::Property);
                i = e;
                continue;
            }
        }
        if percent
            && c == '%'
            && let e = name_end(s, i + 1)
            && e > i + 1
            && peek(s, e) == Some('%')
        {
            out.push(i..e + 1, Style::Property);
            i = e + 1;
            continue;
        }
        i += c.len_utf8();
    }
}

/// INI と Properties の値。
fn value(s: &str, r: Range<usize>, percent: bool, out: &mut Out) {
    let start = r.start + indent(&s[r.clone()]);
    let v = s[start..r.end.max(start)].trim_end();
    let end = start + v.len();
    if let Some(q) = v.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let mut esc = Out::default();
        if let Some(e) = scan_quoted(
            s,
            start + 1,
            q.encode_utf8(&mut [0; 4]),
            None,
            false,
            &mut esc,
        )
        .filter(|e| *e <= end)
        {
            out.push(start..e, Style::String);
        }
    } else if let Some(st) = scalar(v) {
        out.push(start..end, st);
    }
    expansions(s, start..end, true, percent, out);
}

/// `[節]` の行なら色を付けて真。
fn section(s: &str, at: usize, out: &mut Out) -> bool {
    if !s[at..].starts_with('[') {
        return false;
    }
    let close = s[at..].rfind(']').map_or(s.len(), |i| at + i + 1);
    out.push(at..close, Style::Type);
    true
}

fn ini(s: &str, state: &State, out: &mut Out) -> State {
    // `.reg` の `hex:` の値の続き
    if state.mode == CONT {
        return if continued(s) {
            state.clone()
        } else {
            State::default()
        };
    }
    let at = indent(s);
    if s[at..].starts_with([';', '#']) {
        out.push(at..s.len(), Style::Comment);
        return State::default();
    }
    if section(s, at, out) {
        return State::default();
    }
    // キー。`.reg` は `"名前"=`
    let from = if s[at..].starts_with('"') {
        scan_quoted(s, at + 1, "\"", Some('\\'), false, &mut Out::default()).unwrap_or(at)
    } else {
        at
    };
    let Some(eq) = s[from..].find('=').map(|i| from + i) else {
        return State::default();
    };
    out.push(at..at + s[at..eq].trim_end().len(), Style::Property);
    // 空白の後の `;` からはコメント
    let end = s[eq + 1..]
        .match_indices(';')
        .map(|(i, _)| eq + 1 + i)
        .find(|i| s[..*i].ends_with([' ', '\t']))
        .unwrap_or(s.len());
    value(s, eq + 1..end, true, out);
    out.push(end..s.len(), Style::Comment);
    // INI の値は `\` で終わるパスのことがあるので、`hex` の値だけを続きとみなす
    if continued(s) && s[eq + 1..].trim_start().starts_with("hex") {
        return State::new(CONT, 0);
    }
    State::default()
}

fn properties(s: &str, state: &State, out: &mut Out) -> State {
    let next = if continued(s) {
        State::new(CONT, 0)
    } else {
        State::default()
    };
    if state.mode == CONT {
        expansions(s, 0..s.len(), true, false, out);
        return next;
    }
    let mut at = indent(s);
    if s[at..].starts_with(['#', ';', '!']) {
        out.push(at..s.len(), Style::Comment);
        return State::default();
    }
    if section(s, at, out) {
        return State::default();
    }
    if s[at..].starts_with("export ") {
        out.push(at..at + 6, Style::Keyword);
        at += 7;
        at += indent(&s[at..]);
    }
    // `名前=値`、`名前: 値`、`名前 値`
    let key = s[at..]
        .find(|c: char| matches!(c, '=' | ':') || c.is_whitespace())
        .map_or(s.len(), |i| at + i);
    out.push(at..key, Style::Property);
    let mut v = key + indent(&s[key..]);
    if s[v..].starts_with(['=', ':']) {
        v += 1;
    }
    value(s, v..s.len(), false, out);
    next
}

// ---- Dockerfile ----

const DOCKER: &[&str] = &[
    "ADD",
    "ARG",
    "CMD",
    "COPY",
    "ENTRYPOINT",
    "ENV",
    "EXPOSE",
    "FROM",
    "HEALTHCHECK",
    "LABEL",
    "MAINTAINER",
    "ONBUILD",
    "RUN",
    "SHELL",
    "STOPSIGNAL",
    "USER",
    "VOLUME",
    "WORKDIR",
];

fn dockerfile(s: &str, state: &State, out: &mut Out) -> State {
    if state.mode == HEREDOC {
        if state.tag.as_deref() == Some(s.trim()) {
            out.push(0..s.len(), Style::Label);
            return State::default();
        }
        out.push(0..s.len(), Style::String);
        return state.clone();
    }
    let mut at = indent(s);
    if s[at..].starts_with('#') {
        // 続きの途中のコメントは、続きを切らない
        out.push(at..s.len(), Style::Comment);
        return state.clone();
    }
    if s[at..].is_empty() {
        return state.clone();
    }
    let mut verb = "";
    if state.mode != CONT {
        loop {
            let e = word_end(s, at);
            let w = &s[at..e];
            let Some(known) = DOCKER.iter().find(|k| k.eq_ignore_ascii_case(w)) else {
                break;
            };
            out.push(at..e, Style::Keyword);
            verb = *known;
            at = e + indent(&s[e..]);
            if verb != "ONBUILD" {
                break;
            }
        }
    }
    let keys = matches!(verb, "ENV" | "ARG" | "LABEL");
    let mut tag = None;
    let mut i = at;
    // 語の頭にいる
    let mut head = true;
    while i < s.len() {
        let c = peek(s, i).expect("文字の境目");
        if c.is_whitespace() {
            head = true;
            i += c.len_utf8();
            continue;
        }
        if head {
            head = false;
            let e = word_end(s, i);
            let w = &s[i..e];
            if w.starts_with("--") && w.len() > 2 {
                let n = w.find('=').unwrap_or(w.len());
                out.push(i..i + n, Style::Attribute);
                i += n;
                continue;
            }
            if verb == "FROM" && w.eq_ignore_ascii_case("as") {
                out.push(i..e, Style::Keyword);
                i = e;
                continue;
            }
            if keys && let Some(n) = w.find('=').filter(|n| *n > 0) {
                out.push(i..i + n, Style::Property);
                i += n;
                continue;
            }
            if scalar(w) == Some(Style::Number) {
                out.push(i..e, Style::Number);
                i = e;
                continue;
            }
            if let Some(t) = w.strip_prefix("<<") {
                let t = t.strip_prefix('-').unwrap_or(t);
                let name = t.trim_matches(['"', '\'']);
                if !name.is_empty() && name.chars().all(is_ident) {
                    out.push(i..e, Style::Label);
                    tag = Some(Arc::from(name));
                    i = e;
                    continue;
                }
            }
        }
        i = shell_part(s, i, c, out);
    }
    if let Some(tag) = tag {
        return State {
            mode: HEREDOC,
            n: 0,
            tag: Some(tag),
        };
    }
    if continued(s.trim_end()) {
        State::new(CONT, 0)
    } else {
        State::default()
    }
}

/// シェルの文の1つの字句 (文字列、変数の展開)。次の位置を返す。
fn shell_part(s: &str, i: usize, c: char, out: &mut Out) -> usize {
    match c {
        '"' | '\'' => {
            let mut esc = Out::default();
            let e = (c == '"').then_some('\\');
            let Some(end) = scan_quoted(s, i + 1, c.encode_utf8(&mut [0; 4]), e, false, &mut esc)
            else {
                return i + 1;
            };
            out.push(i..end, Style::String);
            out.spans.append(&mut esc.spans);
            if c == '"' {
                expansions(s, i..end, true, false, out);
            }
            end
        }
        '$' => {
            let e = match peek(s, i + 1) {
                Some('{') => balanced(s, i + 1, '{', '}'),
                Some(n) if is_ident(n) => Some(name_end(s, i + 1)),
                _ => None,
            };
            let Some(e) = e else { return i + 1 };
            out.push(i..e, Style::Property);
            e
        }
        '\\' => i + 1 + peek(s, i + 1).map_or(0, char::len_utf8),
        _ => i + c.len_utf8(),
    }
}

// ---- Makefile ----

const MAKE: &[&str] = &[
    "-include", "define", "else", "endef", "endif", "export", "ifdef", "ifeq", "ifndef", "ifneq",
    "include", "override", "private", "sinclude", "undefine", "unexport", "vpath",
];
const MAKE_FN: &[&str] = &[
    "abspath",
    "addprefix",
    "addsuffix",
    "and",
    "basename",
    "call",
    "dir",
    "error",
    "eval",
    "file",
    "filter",
    "filter-out",
    "findstring",
    "firstword",
    "flavor",
    "foreach",
    "if",
    "info",
    "intcmp",
    "join",
    "lastword",
    "let",
    "notdir",
    "or",
    "origin",
    "patsubst",
    "realpath",
    "shell",
    "sort",
    "strip",
    "subst",
    "suffix",
    "value",
    "warning",
    "wildcard",
    "word",
    "wordlist",
    "words",
];

/// `$(x)`、`${x}`、`$@` の色と、終わり。
fn make_var(s: &str, i: usize, out: &mut Out) -> usize {
    let n = i + 1;
    let (open, close) = match peek(s, n) {
        Some('(') => ('(', ')'),
        Some('{') => ('{', '}'),
        Some('$') | None => return (n + 1).min(s.len()),
        Some(c) => {
            let e = n + c.len_utf8();
            out.push(i..e, Style::Property);
            return e;
        }
    };
    let end = balanced(s, n, open, close).unwrap_or(s.len());
    let e = s[n + 1..end]
        .find([' ', '\t', ')', '}', ',', ':'])
        .map_or(end, |k| n + 1 + k);
    if peek(s, e).is_some_and(char::is_whitespace) && MAKE_FN.contains(&&s[n + 1..e]) {
        // 関数の引数は、中の展開だけに色を付ける
        out.push(i..n + 1, Style::Property);
        out.push(n + 1..e, Style::Function);
        make_text(s, e..end, false, out);
        if s[..end].ends_with(close) {
            out.push(end - 1..end, Style::Property);
        }
    } else {
        out.push(i..end, Style::Property);
    }
    end
}

/// 展開と文字列に色を付ける。
fn make_text(s: &str, r: Range<usize>, strings: bool, out: &mut Out) {
    let mut i = r.start;
    while i < r.end {
        let c = peek(s, i).expect("文字の境目");
        i = match c {
            '$' => make_var(s, i, out),
            '\\' => i + 1 + peek(s, i + 1).map_or(0, char::len_utf8),
            '"' | '\'' if strings => {
                let mut esc = Out::default();
                let e = (c == '"').then_some('\\');
                match scan_quoted(s, i + 1, c.encode_utf8(&mut [0; 4]), e, false, &mut esc) {
                    Some(end) => {
                        out.push(i..end, Style::String);
                        out.spans.append(&mut esc.spans);
                        // 文字列の中でも make が展開する
                        make_text(s, i + 1..end - 1, false, out);
                        end
                    }
                    None => i + 1,
                }
            }
            _ => i + c.len_utf8(),
        };
    }
}

/// `$( )` の外で、`\` の付かない `#` の位置。
fn make_comment(s: &str) -> usize {
    s.match_indices('#')
        .map(|(i, _)| i)
        .find(|i| !s[..*i].ends_with('\\'))
        .unwrap_or(s.len())
}

fn makefile(s: &str, state: &State, out: &mut Out) -> State {
    let next = |mode| {
        if continued(s) {
            State::new(mode, 0)
        } else {
            State::default()
        }
    };
    if state.mode == RECIPE || state.mode == 0 && s.starts_with('\t') {
        let mut at = indent(s);
        if state.mode == 0 {
            if s[at..].starts_with('#') {
                out.push(at..s.len(), Style::Comment);
                return next(RECIPE);
            }
            let n = s[at..]
                .find(|c| !matches!(c, '@' | '-' | '+'))
                .unwrap_or(s.len() - at);
            out.push(at..at + n, Style::Attribute);
            at += n;
        }
        make_text(s, at..s.len(), true, out);
        return next(RECIPE);
    }
    let end = make_comment(s);
    if state.mode == CONT {
        make_text(s, 0..end, false, out);
        out.push(end..s.len(), Style::Comment);
        return next(CONT);
    }
    let mut at = indent(s);
    // 指令 (`export` と `override` の後ろには代入が続く)
    while at < end {
        let e = word_end(s, at).min(end);
        if !MAKE.contains(&&s[at..e]) {
            break;
        }
        out.push(at..e, Style::Keyword);
        at = e + indent(&s[e..]);
    }
    let at = at.min(end);
    make_text(s, at..end, false, out);
    // 代入かターゲット: `$( )` の外の最初の `=` か `:`
    let mut depth = 0usize;
    for (i, c) in s[at..end].char_indices() {
        let i = at + i;
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            '=' | ':' if depth == 0 => {
                let rest = s[i..].trim_start_matches(':');
                let name = s[at..i].trim_end_matches(['?', '+', '!', ' ', '\t']);
                let style = if rest.starts_with('=') {
                    Style::Property
                } else if name.starts_with('.') && !name.contains(char::is_whitespace) {
                    Style::Attribute
                } else {
                    Style::Function
                };
                out.push(at..at + name.len(), style);
                break;
            }
            _ => {}
        }
    }
    out.push(end..s.len(), Style::Comment);
    next(CONT)
}

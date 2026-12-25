//! 大文字と小文字を区別しない言語の簡易の色付け (04 §9.6): SQL、Visual Basic、バッチ。

use logos::Logos;

use super::{Out, State, Style, is_ident, peek, peek_past_space, scan_quoted};

/// 言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Sql,
    Vb,
    Batch,
}

/// SQL の `/* … */` の中。
const BLOCK: u8 = 1;
/// SQL の `'…'` の中。
const STRING: u8 = 2;

/// 1行の色を求める。
pub(super) fn line(k: Kind, s: &str, state: &State, out: &mut Out) -> State {
    match k {
        Kind::Sql => sql(s, state, out),
        Kind::Vb => {
            vb(s, out);
            State::default()
        }
        Kind::Batch => {
            batch(s, out);
            State::default()
        }
    }
}

/// 小文字の語の表 (並べてある) に、大文字と小文字を区別せずに当たるか。
fn has(table: &[&str], w: &str) -> bool {
    table
        .binary_search_by(|k| {
            let w = w.bytes().map(|b| b.to_ascii_lowercase());
            k.bytes().cmp(w)
        })
        .is_ok()
}

/// SQL と Visual Basic の字句。
#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r\x0B]+")]
enum Tok {
    #[regex(r"[A-Za-z_\x{80}-\x{10FFFF}][A-Za-z0-9_$\x{80}-\x{10FFFF}]*")]
    Word,
    #[regex(r"[0-9][0-9A-Za-z_]*(\.[0-9][0-9A-Za-z_]*)?")]
    #[regex(r"\.[0-9][0-9A-Za-z_]*")]
    #[regex(r"&[hHoObB][0-9A-Fa-f]+")]
    Number,
    #[token("--")]
    Dashes,
    #[token("/*")]
    Open,
    #[token("'")]
    Single,
    #[token("\"")]
    Double,
    #[token("`")]
    Back,
    #[token("[")]
    Bracket,
    #[regex(r"@@?[A-Za-z_][A-Za-z0-9_$]*")]
    At,
    #[token("::")]
    Cast,
    #[regex(r":[A-Za-z_][A-Za-z0-9_]*")]
    Bind,
    #[token("#")]
    Hash,
}

// ---- SQL ----

const SQL_KEYWORDS: &[&str] = &[
    "accessible",
    "add",
    "after",
    "all",
    "alter",
    "analyze",
    "and",
    "any",
    "apply",
    "as",
    "asc",
    "auto_increment",
    "autoincrement",
    "before",
    "begin",
    "between",
    "body",
    "break",
    "bulk",
    "by",
    "cascade",
    "case",
    "catch",
    "change",
    "check",
    "checkpoint",
    "close",
    "cluster",
    "clustered",
    "collate",
    "column",
    "comment",
    "commit",
    "concurrently",
    "connect",
    "constraint",
    "continue",
    "create",
    "cross",
    "current",
    "cursor",
    "cycle",
    "database",
    "deallocate",
    "declare",
    "default",
    "deferrable",
    "deferred",
    "delete",
    "delimiter",
    "deny",
    "desc",
    "describe",
    "deterministic",
    "disable",
    "distinct",
    "do",
    "drop",
    "each",
    "else",
    "elseif",
    "elsif",
    "enable",
    "end",
    "engine",
    "escape",
    "except",
    "exception",
    "exec",
    "execute",
    "exists",
    "exit",
    "explain",
    "fetch",
    "first",
    "following",
    "for",
    "force",
    "foreign",
    "from",
    "full",
    "function",
    "generated",
    "global",
    "go",
    "goto",
    "grant",
    "group",
    "grouping",
    "handler",
    "having",
    "identity",
    "if",
    "ignore",
    "ilike",
    "immediate",
    "in",
    "increment",
    "index",
    "inner",
    "inout",
    "insert",
    "instead",
    "intersect",
    "into",
    "is",
    "isnull",
    "isolation",
    "iterate",
    "join",
    "key",
    "language",
    "last",
    "lateral",
    "leave",
    "left",
    "level",
    "like",
    "limit",
    "local",
    "lock",
    "loop",
    "materialized",
    "maxvalue",
    "merge",
    "minus",
    "minvalue",
    "modify",
    "natural",
    "nextval",
    "no",
    "nocache",
    "nocount",
    "nolock",
    "nonclustered",
    "not",
    "notnull",
    "nowait",
    "nulls",
    "of",
    "off",
    "offset",
    "on",
    "only",
    "open",
    "option",
    "or",
    "order",
    "ordinality",
    "others",
    "out",
    "outer",
    "output",
    "over",
    "overlaps",
    "package",
    "partition",
    "perform",
    "pivot",
    "pragma",
    "preceding",
    "primary",
    "print",
    "prior",
    "privileges",
    "proc",
    "procedure",
    "public",
    "purge",
    "raise",
    "raiserror",
    "range",
    "read",
    "recursive",
    "references",
    "refresh",
    "regexp",
    "rename",
    "repeat",
    "replace",
    "restart",
    "restrict",
    "return",
    "returning",
    "returns",
    "revoke",
    "right",
    "rlike",
    "role",
    "rollback",
    "rollup",
    "row",
    "rows",
    "savepoint",
    "schema",
    "select",
    "sequence",
    "serializable",
    "session",
    "set",
    "show",
    "similar",
    "some",
    "start",
    "storage",
    "straight_join",
    "synonym",
    "table",
    "tablespace",
    "temp",
    "temporary",
    "then",
    "throw",
    "to",
    "top",
    "tran",
    "transaction",
    "trigger",
    "truncate",
    "try",
    "type",
    "unbounded",
    "uncommitted",
    "union",
    "unique",
    "unlock",
    "unpivot",
    "until",
    "update",
    "upsert",
    "use",
    "user",
    "using",
    "vacuum",
    "validate",
    "values",
    "view",
    "waitfor",
    "when",
    "where",
    "while",
    "window",
    "with",
    "within",
    "without",
    "work",
    "write",
];
const SQL_TYPES: &[&str] = &[
    "bigint",
    "bigserial",
    "binary",
    "binary_double",
    "binary_float",
    "bit",
    "blob",
    "bool",
    "boolean",
    "bytea",
    "char",
    "character",
    "clob",
    "date",
    "datetime",
    "datetime2",
    "datetimeoffset",
    "dec",
    "decimal",
    "double",
    "enum",
    "float",
    "image",
    "int",
    "int2",
    "int4",
    "int8",
    "integer",
    "interval",
    "json",
    "jsonb",
    "long",
    "longblob",
    "longtext",
    "mediumblob",
    "mediumint",
    "mediumtext",
    "money",
    "nchar",
    "nclob",
    "ntext",
    "number",
    "numeric",
    "nvarchar",
    "nvarchar2",
    "precision",
    "raw",
    "real",
    "rowid",
    "serial",
    "smalldatetime",
    "smallint",
    "smallmoney",
    "smallserial",
    "sql_variant",
    "text",
    "time",
    "timestamp",
    "timestamptz",
    "tinyblob",
    "tinyint",
    "tinytext",
    "uniqueidentifier",
    "unsigned",
    "uuid",
    "varbinary",
    "varchar",
    "varchar2",
    "varying",
    "xml",
    "year",
];
const SQL_CONSTS: &[&str] = &[
    "current_date",
    "current_time",
    "current_timestamp",
    "current_user",
    "false",
    "null",
    "rownum",
    "session_user",
    "sysdate",
    "systimestamp",
    "true",
    "unknown",
];

fn sql(s: &str, state: &State, out: &mut Out) -> State {
    let mut pos = 0;
    match state.mode {
        BLOCK => match s.find("*/") {
            Some(i) => {
                out.push(0..i + 2, Style::Comment);
                pos = i + 2;
            }
            None => {
                out.push(0..s.len(), Style::Comment);
                return state.clone();
            }
        },
        STRING => match quoted(s, 0, 0, "'", Style::String, out) {
            Some(e) => pos = e,
            None => return state.clone(),
        },
        _ => {
            // SQL*Plus の `REM`
            let t = s.trim_start();
            if t.get(..3).is_some_and(|w| w.eq_ignore_ascii_case("rem"))
                && t[3..].chars().next().is_none_or(char::is_whitespace)
            {
                out.push(s.len() - t.len()..s.len(), Style::Comment);
                return State::default();
            }
        }
    }
    let mut lex = Tok::lexer(&s[pos..]);
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        match t {
            Ok(Tok::Word) => {
                let w = &s[a..b];
                let style = if s[..a].ends_with('.') {
                    // `表.列` の列
                    (peek(s, b) == Some('(')).then_some(Style::Function)
                } else if has(SQL_CONSTS, w) {
                    Some(Style::ConstantBuiltin)
                } else if has(SQL_KEYWORDS, w) {
                    Some(Style::Keyword)
                } else if has(SQL_TYPES, w) {
                    Some(Style::TypeBuiltin)
                } else if peek(s, b) == Some('(') {
                    Some(Style::Function)
                } else {
                    None
                };
                if let Some(st) = style {
                    out.push(a..b, st);
                }
            }
            Ok(Tok::Number) if s[a..].starts_with('&') => {}
            Ok(Tok::Number) => out.push(a..b, Style::Number),
            Ok(Tok::Dashes) => {
                out.push(a..s.len(), Style::Comment);
                break;
            }
            Ok(Tok::Open) => match s[b..].find("*/") {
                Some(i) => {
                    out.push(a..b + i + 2, Style::Comment);
                    lex.bump(i + 2);
                }
                None => {
                    out.push(a..s.len(), Style::Comment);
                    return State::new(BLOCK, 0);
                }
            },
            Ok(Tok::Single) => match quoted(s, a, b, "'", Style::String, out) {
                Some(e) => lex.bump(e - b),
                None => return State::new(STRING, 0),
            },
            // 引用した名前。閉じなければ、ただの文字とみなす
            Ok(Tok::Double) => {
                if let Some(e) = scan_quoted(s, b, "\"", None, true, &mut Out::default()) {
                    out.push(a..e, Style::String);
                    lex.bump(e - b);
                }
            }
            Ok(Tok::Back) => {
                if let Some(i) = s[b..].find('`') {
                    out.push(a..b + i + 1, Style::Property);
                    lex.bump(i + 1);
                }
            }
            Ok(Tok::Bracket) => {
                // `[名前]` だけ。配列の `['a', 1]` は中を読む
                // 名前の長さには上限があるので、近くだけを見る (閉じない `[` が並ぶ長い行で遅くならない)
                let near = s.as_bytes()[b..].iter().take(512);
                let e = near.copied().position(|c| c == b']').map(|i| b + i);
                let named = |r: &str| {
                    r.starts_with(|c: char| is_ident(c) && !c.is_ascii_digit())
                        && !r.contains(['\'', '"', ','])
                };
                if let Some(e) = e.filter(|e| named(&s[b..*e])) {
                    out.push(a..e + 1, Style::Property);
                    lex.bump(e + 1 - b);
                }
            }
            Ok(Tok::At | Tok::Bind) => out.push(a..b, Style::Parameter),
            Ok(Tok::Cast | Tok::Hash) | Err(()) => {}
        }
    }
    State::default()
}

/// 二重にしてエスケープする引用。`a` は色の始まり、`b` は中身の始まり。閉じたら終わりの位置。
fn quoted(s: &str, a: usize, b: usize, q: &str, st: Style, out: &mut Out) -> Option<usize> {
    let mut esc = Out::default();
    let r = scan_quoted(s, b, q, None, true, &mut esc);
    out.push(a..r.unwrap_or(s.len()), st);
    out.spans.append(&mut esc.spans);
    r
}

// ---- Visual Basic ----

const VB_KEYWORDS: &[&str] = &[
    "addhandler",
    "addressof",
    "alias",
    "and",
    "andalso",
    "as",
    "async",
    "attribute",
    "await",
    "byref",
    "byval",
    "call",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "ctype",
    "declare",
    "default",
    "delegate",
    "dim",
    "directcast",
    "do",
    "each",
    "else",
    "elseif",
    "end",
    "enum",
    "erase",
    "error",
    "event",
    "exit",
    "explicit",
    "finally",
    "for",
    "friend",
    "function",
    "get",
    "gettype",
    "global",
    "gosub",
    "goto",
    "handles",
    "if",
    "implements",
    "imports",
    "in",
    "inherits",
    "interface",
    "is",
    "isnot",
    "iterator",
    "let",
    "lib",
    "like",
    "loop",
    "me",
    "mod",
    "module",
    "mustinherit",
    "mustoverride",
    "mybase",
    "myclass",
    "namespace",
    "narrowing",
    "new",
    "next",
    "not",
    "notinheritable",
    "notoverridable",
    "of",
    "on",
    "operator",
    "option",
    "optional",
    "or",
    "orelse",
    "overloads",
    "overridable",
    "overrides",
    "paramarray",
    "partial",
    "preserve",
    "private",
    "property",
    "protected",
    "public",
    "raiseevent",
    "readonly",
    "redim",
    "removehandler",
    "resume",
    "return",
    "select",
    "set",
    "shadows",
    "shared",
    "static",
    "step",
    "stop",
    "strict",
    "structure",
    "sub",
    "synclock",
    "then",
    "throw",
    "to",
    "try",
    "trycast",
    "type",
    "typeof",
    "until",
    "using",
    "wend",
    "when",
    "while",
    "widening",
    "with",
    "withevents",
    "writeonly",
    "xor",
    "yield",
];
const VB_TYPES: &[&str] = &[
    "boolean",
    "byte",
    "char",
    "collection",
    "currency",
    "date",
    "decimal",
    "double",
    "integer",
    "long",
    "longlong",
    "longptr",
    "object",
    "sbyte",
    "short",
    "single",
    "string",
    "uinteger",
    "ulong",
    "ushort",
    "variant",
];
const VB_CONSTS: &[&str] = &["empty", "false", "nothing", "null", "true"];

fn vb(s: &str, out: &mut Out) {
    let t = s.trim_start();
    let head = s.len() - t.len();
    if t.starts_with('#')
        && t[1..]
            .trim_start()
            .starts_with(|c: char| c.is_ascii_alphabetic())
    {
        // `#If`、`#Region`
        let n = 1 + t[1..].find(|c: char| !is_ident(c)).unwrap_or(t.len() - 1);
        out.push(head..head + n, Style::Attribute);
        return;
    }
    let mut lex = Tok::lexer(s);
    // 文の頭にいる (`Rem` はここだけ)
    let mut first = true;
    let mut prev = "";
    while let Some(t) = lex.next() {
        let (a, b) = (lex.span().start, lex.span().end);
        let start = std::mem::replace(&mut first, false) || s[..a].trim_end().ends_with(':');
        match t {
            Ok(Tok::Word) => {
                let w = &s[a..b];
                if start && w.eq_ignore_ascii_case("rem") {
                    out.push(a..s.len(), Style::Comment);
                    return;
                }
                let after = |list: &[&str]| list.iter().any(|k| prev.eq_ignore_ascii_case(k));
                let style = if s[..a].ends_with('.') {
                    (peek(s, b) == Some('(')).then_some(Style::Function)
                } else if has(VB_CONSTS, w) {
                    Some(Style::ConstantBuiltin)
                } else if has(VB_KEYWORDS, w) {
                    Some(Style::Keyword)
                } else if has(VB_TYPES, w) {
                    Some(Style::TypeBuiltin)
                } else if after(&["class", "module", "structure", "enum", "interface", "type"]) {
                    Some(Style::Type)
                } else if after(&["sub", "function"]) || peek(s, b) == Some('(') {
                    Some(Style::Function)
                } else {
                    None
                };
                if let Some(st) = style {
                    out.push(a..b, st);
                }
                prev = w;
                continue;
            }
            Ok(Tok::Number) => out.push(a..b, Style::Number),
            Ok(Tok::Single) => {
                out.push(a..s.len(), Style::Comment);
                return;
            }
            Ok(Tok::Double) => {
                let end = quoted(s, a, b, "\"", Style::String, out).unwrap_or(s.len());
                lex.bump(end - b);
            }
            Ok(_) | Err(()) => {}
        }
        prev = "";
    }
}

// ---- バッチ ----

const BATCH_KEYWORDS: &[&str] = &[
    "call",
    "cmdextversion",
    "defined",
    "do",
    "else",
    "endlocal",
    "equ",
    "errorlevel",
    "exist",
    "exit",
    "for",
    "geq",
    "goto",
    "gtr",
    "if",
    "in",
    "leq",
    "lss",
    "neq",
    "not",
    "setlocal",
    "shift",
];
/// 文の頭で、コマンドとして色を付けるもの。
const BATCH_COMMANDS: &[&str] = &[
    "assoc",
    "attrib",
    "cd",
    "chcp",
    "chdir",
    "choice",
    "cls",
    "cmd",
    "color",
    "copy",
    "date",
    "del",
    "dir",
    "echo",
    "erase",
    "find",
    "findstr",
    "forfiles",
    "ftype",
    "md",
    "mkdir",
    "mklink",
    "more",
    "move",
    "msg",
    "net",
    "path",
    "pause",
    "popd",
    "powershell",
    "prompt",
    "pushd",
    "rd",
    "reg",
    "ren",
    "rename",
    "rmdir",
    "robocopy",
    "schtasks",
    "set",
    "setx",
    "sort",
    "start",
    "taskkill",
    "tasklist",
    "time",
    "timeout",
    "title",
    "tree",
    "type",
    "ver",
    "verify",
    "vol",
    "where",
    "xcopy",
];

/// `%x%`、`%~dp0`、`%%i`、`!x!` の終わり。
fn batch_var(s: &str, i: usize) -> Option<usize> {
    let c = peek(s, i)?;
    let rest = &s[i + 1..];
    if c == '!' {
        let n = rest.find('!').filter(|n| *n > 0)?;
        return (!rest[..n].contains(char::is_whitespace)).then_some(i + n + 2);
    }
    let first = rest.chars().next()?;
    if first == '%' {
        // `%%i` と `%%~nxi`
        let body = rest[1..].strip_prefix('~').unwrap_or(&rest[1..]);
        let from = s.len() - body.len();
        let n = if body.len() == rest.len() - 1 {
            body.chars().next().filter(|c| is_ident(*c))?.len_utf8()
        } else {
            body.find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(body.len())
        };
        return (n > 0).then_some(from + n);
    }
    if first.is_ascii_digit() || first == '*' {
        return Some(i + 2);
    }
    if first == '~' {
        // `%~dp0`
        let n = rest[1..].find(|c: char| !c.is_ascii_alphabetic())?;
        return rest[1 + n..]
            .starts_with(|c: char| c.is_ascii_digit())
            .then_some(i + 1 + 1 + n + 1);
    }
    let n = rest.find('%')?;
    // `%x:a=b%` の中の空白は許す
    let name = rest[..n].split(':').next().unwrap_or("");
    (!name.is_empty() && !name.contains(char::is_whitespace)).then_some(i + n + 2)
}

fn batch(s: &str, out: &mut Out) {
    let t = s.trim_start();
    let mut i = s.len() - t.len();
    if t.starts_with("::") {
        out.push(i..s.len(), Style::Comment);
        return;
    }
    if t.starts_with(':') {
        let e = s[i..].find(char::is_whitespace).map_or(s.len(), |n| i + n);
        out.push(i..e, Style::Label);
        out.push(e..s.len(), Style::Comment);
        return;
    }
    // 文の頭にいる
    let mut head = true;
    // `echo` の後ろの文 (語に色を付けない)
    let mut free = false;
    // 変数は、文字列などの上に重ねて塗る
    let mut over = Out::default();
    while i < s.len() {
        let c = peek(s, i).expect("文字の境目");
        match c {
            '^' => {
                let e = i + 1 + peek(s, i + 1).map_or(0, char::len_utf8);
                out.push(i..e, Style::Escape);
                i = e;
            }
            '%' | '!' => {
                let e = batch_var(s, i).unwrap_or(i + 1);
                if e > i + 1 {
                    out.push(i..e, Style::Property);
                }
                head = false;
                i = e;
            }
            '"' if !free => {
                let e = s[i + 1..].find('"').map_or(s.len(), |n| i + n + 2);
                out.push(i..e, Style::String);
                let mut k = i;
                while k < e {
                    let c = peek(s, k).expect("文字の境目");
                    match matches!(c, '%' | '!').then(|| batch_var(s, k)).flatten() {
                        Some(v) if v <= e => {
                            over.push(k..v, Style::Property);
                            k = v;
                        }
                        _ => k += c.len_utf8(),
                    }
                }
                head = false;
                i = e;
            }
            '&' | '|' => {
                (head, free) = (true, false);
                i += 1;
            }
            '(' | ')' | '@' if !free => {
                head = true;
                i += 1;
            }
            '/' if !free && s[..i].ends_with(char::is_whitespace) => {
                let e = word(s, i + 1);
                out.push(i..e, Style::Attribute);
                i = e.max(i + 1);
            }
            ':' if !free => {
                // `goto :eof`、`call :sub`
                let e = word(s, i + 1);
                let jump = s[..i].trim_end().rsplit(char::is_whitespace).next();
                if jump.is_some_and(|w| {
                    let w = w.trim_start_matches(['@', '(']);
                    w.eq_ignore_ascii_case("goto") || w.eq_ignore_ascii_case("call")
                }) {
                    out.push(i..e, Style::Label);
                }
                i = e.max(i + 1);
            }
            c if is_ident(c) => {
                let e = word(s, i);
                let w = &s[i..e];
                if free {
                    i = e;
                    continue;
                }
                if head && w.eq_ignore_ascii_case("rem") {
                    out.push(i..s.len(), Style::Comment);
                    break;
                }
                let start = std::mem::replace(&mut head, false);
                if has(BATCH_KEYWORDS, w) {
                    out.push(i..e, Style::Keyword);
                    head = ["do", "else"].iter().any(|k| w.eq_ignore_ascii_case(k));
                } else if start && has(BATCH_COMMANDS, w) {
                    out.push(i..e, Style::Function);
                    if w.eq_ignore_ascii_case("echo") {
                        let rest = s[e..].trim();
                        let onoff =
                            rest.eq_ignore_ascii_case("on") || rest.eq_ignore_ascii_case("off");
                        free = !onoff;
                        if onoff {
                            let at = e + s[e..].find(rest).unwrap_or(0);
                            out.push(at..at + rest.len(), Style::ConstantBuiltin);
                            i = at + rest.len();
                            continue;
                        }
                    } else if w.eq_ignore_ascii_case("set") {
                        set_name(s, e, &mut over);
                    }
                } else if c.is_ascii_digit() && w.bytes().all(|b| b.is_ascii_digit()) {
                    out.push(i..e, Style::Number);
                }
                i = e;
            }
            _ => {
                i += c.len_utf8();
            }
        }
    }
    out.spans.append(&mut over.spans);
}

/// `at` からの語の終わり。
fn word(s: &str, at: usize) -> usize {
    s[at..]
        .find(|c: char| !(is_ident(c) || c == '-'))
        .map_or(s.len(), |n| at + n)
}

/// `set 名前=` の名前 (`/a`、`/p` と引用符は飛ばす)。
fn set_name(s: &str, at: usize, out: &mut Out) {
    let mut i = at;
    loop {
        i += s[i..].len() - s[i..].trim_start().len();
        match peek_past_space(s, i) {
            Some('/') => i = word(s, i + 1),
            Some('"') => i += 1,
            _ => break,
        }
    }
    let Some(eq) = s[i..].find('=').map(|n| i + n) else {
        return;
    };
    let name = s[i..eq].trim_end_matches(['+', '-', '*', '/', ' ', '\t']);
    if !name.is_empty() && !name.contains(['%', '!', '&', '|', '"', '(', ')']) {
        out.push(i..i + name.len(), Style::Property);
    }
}

/// 表が並んでいるか (二分探索のため)。
#[cfg(test)]
pub(super) fn tables() -> [(&'static str, &'static [&'static str]); 8] {
    [
        ("SQL_KEYWORDS", SQL_KEYWORDS),
        ("SQL_TYPES", SQL_TYPES),
        ("SQL_CONSTS", SQL_CONSTS),
        ("VB_KEYWORDS", VB_KEYWORDS),
        ("VB_TYPES", VB_TYPES),
        ("VB_CONSTS", VB_CONSTS),
        ("BATCH_KEYWORDS", BATCH_KEYWORDS),
        ("BATCH_COMMANDS", BATCH_COMMANDS),
    ]
}

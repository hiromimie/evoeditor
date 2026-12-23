//! C の仲間の簡易の色付け (04 §9.5): C、C++、C#、JavaScript、TypeScript、TSX、Rust、CSS、
//! Go、Java。
//!
//! コメントは `//` と `/* */`、文字列は引用符。言語ごとの違い (Rust の生の文字列、
//! C# の逐語的文字列、JavaScript のテンプレート文字列と正規表現など) は [`Spec`] で切り替える。

use logos::Logos;

use super::{Out, State, Style, is_ident, peek, peek_past_space, scan_quoted};

/// 行の始まりの状態。
const NORMAL: u8 = 0;
/// ブロックコメントの中 (`n` は入れ子の深さ)
const BLOCK: u8 = 1;
/// 説明のブロックコメントの中 (`/** */`)
const BLOCK_DOC: u8 = 2;
/// 複数行にわたる `"…"` の中
const STRING: u8 = 3;
/// Rust の生の文字列の中 (`n` は `#` の数)
const RUST_RAW: u8 = 4;
/// C++ の生の文字列の中 (`tag` は閉じの印)
const CPP_RAW: u8 = 5;
/// C# の逐語的文字列の中 (`@"…"`)
const CS_VERBATIM: u8 = 6;
/// C# の生の文字列の中 (`n` は引用符の数)
const CS_RAW: u8 = 7;
/// JavaScript のテンプレート文字列の中
const TEMPLATE: u8 = 8;
/// テンプレート文字列の `${ }` の中 (`n` は中の `{` の深さ)
const TEMPLATE_EXPR: u8 = 9;
/// Go の生の文字列の中 (`` `…` ``)
const GO_RAW: u8 = 10;
/// Java の複数行の文字列の中 (`"""…"""`)
const JAVA_TEXT: u8 = 11;

/// 言語ごとの決まり。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Spec {
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    consts: &'static [&'static str],
    /// 次の識別子を関数の名前にするキーワード
    def_fn: &'static [&'static str],
    /// 次の識別子を型の名前にするキーワード
    def_type: &'static [&'static str],
    /// 大文字で始まる識別子を型にする (すべて大文字なら定数)
    cap_types: bool,
    /// 説明のコメントの頭 (`///` など)
    doc_line: &'static [&'static str],
    rust: bool,
    cpp: bool,
    csharp: bool,
    js: bool,
    css: bool,
    go: bool,
    java: bool,
    /// 行頭の `#` を前処理の指令にする
    preproc: bool,
}

const C_KEYWORDS: &[&str] = &[
    "auto",
    "break",
    "case",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "enum",
    "extern",
    "for",
    "goto",
    "if",
    "inline",
    "register",
    "restrict",
    "return",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "volatile",
    "while",
    "_Alignas",
    "_Alignof",
    "_Atomic",
    "_Generic",
    "_Noreturn",
    "_Static_assert",
    "_Thread_local",
];
const C_TYPES: &[&str] = &[
    "char",
    "double",
    "float",
    "int",
    "long",
    "short",
    "signed",
    "unsigned",
    "void",
    "bool",
    "_Bool",
    "_Complex",
    "size_t",
    "ssize_t",
    "ptrdiff_t",
    "intptr_t",
    "uintptr_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "wchar_t",
];
const CPP_KEYWORDS: &[&str] = &[
    "auto",
    "break",
    "case",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "enum",
    "extern",
    "for",
    "goto",
    "if",
    "inline",
    "register",
    "return",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "volatile",
    "while",
    "alignas",
    "alignof",
    "and",
    "asm",
    "catch",
    "class",
    "concept",
    "consteval",
    "constexpr",
    "constinit",
    "const_cast",
    "co_await",
    "co_return",
    "co_yield",
    "decltype",
    "delete",
    "dynamic_cast",
    "explicit",
    "export",
    "final",
    "friend",
    "mutable",
    "namespace",
    "new",
    "noexcept",
    "not",
    "operator",
    "or",
    "override",
    "private",
    "protected",
    "public",
    "reinterpret_cast",
    "requires",
    "static_assert",
    "static_cast",
    "template",
    "this",
    "thread_local",
    "throw",
    "try",
    "typeid",
    "typename",
    "using",
    "virtual",
    "xor",
];
const CPP_TYPES: &[&str] = &[
    "char",
    "char8_t",
    "char16_t",
    "char32_t",
    "double",
    "float",
    "int",
    "long",
    "short",
    "signed",
    "unsigned",
    "void",
    "bool",
    "wchar_t",
    "size_t",
    "ptrdiff_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
];
const CS_KEYWORDS: &[&str] = &[
    "abstract",
    "as",
    "async",
    "await",
    "base",
    "break",
    "case",
    "catch",
    "checked",
    "class",
    "const",
    "continue",
    "default",
    "delegate",
    "do",
    "else",
    "enum",
    "event",
    "explicit",
    "extern",
    "finally",
    "fixed",
    "for",
    "foreach",
    "get",
    "global",
    "goto",
    "if",
    "implicit",
    "in",
    "init",
    "interface",
    "internal",
    "is",
    "lock",
    "namespace",
    "nameof",
    "new",
    "operator",
    "out",
    "override",
    "params",
    "partial",
    "private",
    "protected",
    "public",
    "readonly",
    "record",
    "ref",
    "required",
    "return",
    "sealed",
    "set",
    "sizeof",
    "stackalloc",
    "static",
    "struct",
    "switch",
    "this",
    "throw",
    "try",
    "typeof",
    "unchecked",
    "unsafe",
    "using",
    "var",
    "virtual",
    "volatile",
    "when",
    "where",
    "while",
    "with",
    "yield",
];
const CS_TYPES: &[&str] = &[
    "bool", "byte", "char", "decimal", "double", "dynamic", "float", "int", "long", "nint",
    "nuint", "object", "sbyte", "short", "string", "uint", "ulong", "ushort", "void",
];
const JS_KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "finally",
    "for",
    "from",
    "function",
    "get",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "of",
    "return",
    "set",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
];
const TS_KEYWORDS: &[&str] = &[
    "abstract",
    "as",
    "asserts",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "declare",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "finally",
    "for",
    "from",
    "function",
    "get",
    "if",
    "implements",
    "import",
    "in",
    "infer",
    "instanceof",
    "interface",
    "is",
    "keyof",
    "let",
    "module",
    "namespace",
    "new",
    "of",
    "override",
    "private",
    "protected",
    "public",
    "readonly",
    "return",
    "satisfies",
    "set",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "try",
    "type",
    "typeof",
    "unique",
    "var",
    "void",
    "while",
    "with",
    "yield",
];
const TS_TYPES: &[&str] = &[
    "any", "bigint", "boolean", "never", "number", "object", "string", "symbol", "unknown",
];
const JS_CONSTS: &[&str] = &["true", "false", "null", "undefined", "NaN", "Infinity"];
const RUST_KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "const",
    "continue",
    "crate",
    "dyn",
    "else",
    "enum",
    "extern",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "let",
    "loop",
    "macro_rules",
    "match",
    "mod",
    "move",
    "mut",
    "pub",
    "ref",
    "return",
    "self",
    "Self",
    "static",
    "struct",
    "super",
    "trait",
    "type",
    "union",
    "unsafe",
    "use",
    "where",
    "while",
    "yield",
];
const RUST_TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32",
    "f64", "bool", "char", "str",
];
const GO_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];
const GO_TYPES: &[&str] = &[
    "any",
    "bool",
    "byte",
    "comparable",
    "complex64",
    "complex128",
    "error",
    "float32",
    "float64",
    "int",
    "int8",
    "int16",
    "int32",
    "int64",
    "rune",
    "string",
    "uint",
    "uint8",
    "uint16",
    "uint32",
    "uint64",
    "uintptr",
];
const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "interface",
    "native",
    "new",
    "package",
    "permits",
    "private",
    "protected",
    "public",
    "record",
    "return",
    "sealed",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "var",
    "volatile",
    "while",
    "yield",
];
const JAVA_TYPES: &[&str] = &[
    "boolean", "byte", "char", "double", "float", "int", "long", "short", "void",
];

static C: Spec = Spec {
    keywords: C_KEYWORDS,
    types: C_TYPES,
    consts: &["true", "false", "NULL"],
    def_fn: &[],
    def_type: &["struct", "enum", "union"],
    cap_types: false,
    doc_line: &[],
    rust: false,
    cpp: false,
    csharp: false,
    js: false,
    css: false,
    go: false,
    java: false,
    preproc: true,
};
static CPP: Spec = Spec {
    keywords: CPP_KEYWORDS,
    types: CPP_TYPES,
    consts: &["true", "false", "nullptr", "NULL"],
    def_fn: &[],
    def_type: &["class", "struct", "enum", "union", "namespace", "concept"],
    cap_types: false,
    doc_line: &["///"],
    rust: false,
    cpp: true,
    csharp: false,
    js: false,
    css: false,
    go: false,
    java: false,
    preproc: true,
};
static CSHARP: Spec = Spec {
    keywords: CS_KEYWORDS,
    types: CS_TYPES,
    consts: &["true", "false", "null"],
    def_fn: &[],
    def_type: &[
        "class",
        "struct",
        "enum",
        "interface",
        "record",
        "namespace",
    ],
    cap_types: true,
    doc_line: &["///"],
    rust: false,
    cpp: false,
    csharp: true,
    js: false,
    css: false,
    go: false,
    java: false,
    preproc: true,
};
static JAVASCRIPT: Spec = Spec {
    keywords: JS_KEYWORDS,
    types: &[],
    consts: JS_CONSTS,
    def_fn: &["function"],
    def_type: &["class", "extends"],
    cap_types: true,
    doc_line: &[],
    rust: false,
    cpp: false,
    csharp: false,
    js: true,
    css: false,
    go: false,
    java: false,
    preproc: false,
};
static TYPESCRIPT: Spec = Spec {
    keywords: TS_KEYWORDS,
    types: TS_TYPES,
    consts: JS_CONSTS,
    def_fn: &["function"],
    def_type: &[
        "class",
        "extends",
        "implements",
        "interface",
        "type",
        "enum",
        "namespace",
    ],
    cap_types: true,
    doc_line: &[],
    rust: false,
    cpp: false,
    csharp: false,
    js: true,
    css: false,
    go: false,
    java: false,
    preproc: false,
};
static RUST: Spec = Spec {
    keywords: RUST_KEYWORDS,
    types: RUST_TYPES,
    consts: &["true", "false"],
    def_fn: &["fn"],
    def_type: &["struct", "enum", "trait", "union", "type"],
    cap_types: true,
    doc_line: &["///", "//!"],
    rust: true,
    cpp: false,
    csharp: false,
    js: false,
    css: false,
    go: false,
    java: false,
    preproc: false,
};
static CSS: Spec = Spec {
    keywords: &[],
    types: &[],
    consts: &[],
    def_fn: &[],
    def_type: &[],
    cap_types: false,
    doc_line: &[],
    rust: false,
    cpp: false,
    csharp: false,
    js: false,
    css: true,
    go: false,
    java: false,
    preproc: false,
};
static GO: Spec = Spec {
    keywords: GO_KEYWORDS,
    types: GO_TYPES,
    consts: &["true", "false", "nil", "iota"],
    def_fn: &["func"],
    def_type: &["type"],
    cap_types: false,
    doc_line: &[],
    rust: false,
    cpp: false,
    csharp: false,
    js: false,
    css: false,
    go: true,
    java: false,
    preproc: false,
};
static JAVA: Spec = Spec {
    keywords: JAVA_KEYWORDS,
    types: JAVA_TYPES,
    consts: &["true", "false", "null"],
    def_fn: &[],
    def_type: &[
        "class",
        "interface",
        "enum",
        "record",
        "extends",
        "implements",
    ],
    cap_types: true,
    doc_line: &[],
    rust: false,
    cpp: false,
    csharp: false,
    js: false,
    css: false,
    go: false,
    java: true,
    preproc: false,
};

/// 言語の名前から決まりを引く。
pub(crate) fn spec(id: &str) -> Option<&'static Spec> {
    Some(match id {
        "c" => &C,
        "cpp" => &CPP,
        "csharp" => &CSHARP,
        "javascript" => &JAVASCRIPT,
        "typescript" | "tsx" => &TYPESCRIPT,
        "rust" => &RUST,
        "css" => &CSS,
        "go" => &GO,
        "java" => &JAVA,
        _ => return None,
    })
}

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r\x0B]+")]
enum Tok {
    #[regex(r"[A-Za-z_$\x{80}-\x{10FFFF}][A-Za-z0-9_$\x{80}-\x{10FFFF}]*")]
    Ident,
    #[regex(r"[0-9][0-9A-Za-z_]*(\.[0-9][0-9A-Za-z_]*)?")]
    #[regex(r"\.[0-9][0-9A-Za-z_]*")]
    Number,
    #[token("//")]
    LineComment,
    #[token("/*")]
    BlockComment,
    #[token("\"")]
    Dq,
    #[token("'")]
    Sq,
    #[token("`")]
    Bt,
    #[token("#")]
    Hash,
    #[token("@")]
    At,
    #[token("(")]
    LParen,
    #[token(")")]
    #[token("]")]
    Close,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token("/")]
    Slash,
    #[token(".")]
    Dot,
}

/// 直前の字句 (正規表現の見分けと、定義の名前に使う)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prev<'a> {
    None,
    /// 値の後ろ (識別子、数、閉じの括弧、文字列)
    Value,
    Keyword(&'a str),
    Other,
}

/// 1行の色を求める。
pub(super) fn line(spec: &Spec, s: &str, state: &State, out: &mut Out) -> State {
    let mut st = state.clone();
    let mut pos = 0;
    loop {
        match st.mode {
            NORMAL | TEMPLATE_EXPR => match normal(spec, s, pos, &st, out) {
                Step::Next(p, ns) => {
                    pos = p;
                    st = ns;
                }
                Step::End(ns) => return ns,
            },
            _ => match resume(s, pos, &st, out) {
                Step::Next(p, ns) => {
                    pos = p;
                    st = ns;
                }
                Step::End(ns) => return ns,
            },
        }
    }
}

/// 読み進めた結果。
enum Step {
    /// 行の中で状態が変わった。続きを読む位置と新しい状態
    Next(usize, State),
    /// 行の終わりに着いた。次の行の始まりの状態
    End(State),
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
            let mut depth = st.n.max(1);
            let mut i = pos;
            let nested = st.n > 0;
            while i < s.len() {
                if s[i..].starts_with("*/") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 || !nested {
                        out.push(pos..i, style);
                        return Step::Next(i, State::new(NORMAL, 0));
                    }
                } else if nested && s[i..].starts_with("/*") {
                    depth += 1;
                    i += 2;
                } else {
                    i += s[i..].chars().next().map_or(1, char::len_utf8);
                }
            }
            out.push(pos..s.len(), style);
            Step::End(State::new(st.mode, if nested { depth } else { 0 }))
        }
        STRING => quoted_rest(s, pos, Some('\\'), false, st, out),
        RUST_RAW => {
            let close = format!("\"{}", "#".repeat(st.n as usize));
            close_or_end(s, pos, &close, st, Style::String, out)
        }
        CPP_RAW => {
            let close = st.tag.as_deref().unwrap_or(")\"").to_string();
            close_or_end(s, pos, &close, st, Style::String, out)
        }
        CS_VERBATIM => quoted_rest(s, pos, None, true, st, out),
        CS_RAW => {
            let close = "\"".repeat(st.n as usize);
            close_or_end(s, pos, &close, st, Style::String, out)
        }
        GO_RAW => close_or_end(s, pos, "`", st, Style::String, out),
        JAVA_TEXT => match java_text(s, pos, pos, out) {
            Some(end) => Step::Next(end, State::new(NORMAL, 0)),
            None => Step::End(st.clone()),
        },
        TEMPLATE => {
            let mut i = pos;
            let mut esc = Out::default();
            while i < s.len() {
                let rest = &s[i..];
                if rest.starts_with('`') {
                    out.push(pos..i + 1, Style::String);
                    out.spans.append(&mut esc.spans);
                    return Step::Next(i + 1, State::new(NORMAL, 0));
                }
                if rest.starts_with("${") {
                    out.push(pos..i + 2, Style::String);
                    out.spans.append(&mut esc.spans);
                    return Step::Next(i + 2, State::new(TEMPLATE_EXPR, 0));
                }
                let c = rest.chars().next().expect("文字の境目");
                if c == '\\' {
                    let w = 1 + peek(s, i + 1).map_or(0, char::len_utf8);
                    esc.push(i..i + w, Style::Escape);
                    i += w;
                } else {
                    i += c.len_utf8();
                }
            }
            out.push(pos..s.len(), Style::String);
            out.spans.append(&mut esc.spans);
            Step::End(st.clone())
        }
        _ => Step::End(State::default()),
    }
}

/// `"` で閉じる文字列の続き。
fn quoted_rest(
    s: &str,
    pos: usize,
    esc: Option<char>,
    doubled: bool,
    st: &State,
    out: &mut Out,
) -> Step {
    let mut e = Out::default();
    let r = scan_quoted(s, pos, "\"", esc, doubled, &mut e);
    let end = r.unwrap_or(s.len());
    out.push(pos..end, Style::String);
    out.spans.append(&mut e.spans);
    match r {
        Some(end) => Step::Next(end, State::new(NORMAL, 0)),
        None => Step::End(st.clone()),
    }
}

fn close_or_end(s: &str, pos: usize, close: &str, st: &State, style: Style, out: &mut Out) -> Step {
    match s[pos..].find(close) {
        Some(i) => {
            let end = pos + i + close.len();
            out.push(pos..end, style);
            Step::Next(end, State::new(NORMAL, 0))
        }
        None => {
            out.push(pos..s.len(), style);
            Step::End(st.clone())
        }
    }
}

/// 識別子の後ろの文字の並びが閉じの括弧まで続くとき、その位置 (Rust の `#[…]`)。
fn matching_bracket(s: &str, open_at: usize) -> usize {
    let mut depth = 0usize;
    for (i, c) in s[open_at..].char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return open_at + i + 1;
                }
            }
            _ => {}
        }
    }
    s.len()
}

/// 何の中でもないところを読む。
fn normal(spec: &Spec, s: &str, pos: usize, st: &State, out: &mut Out) -> Step {
    let in_template = st.mode == TEMPLATE_EXPR;
    let mut depth = st.n;
    let mut prev = Prev::None;
    let line_start = s[..pos].trim().is_empty();
    let mut lex = Tok::lexer(&s[pos..]);
    // 何の中でもないときの状態 (テンプレートの式の中なら、その深さを持ち越す。CSS は `{` の深さ)
    let carry = |depth: u32| {
        if in_template {
            State::new(TEMPLATE_EXPR, depth)
        } else if spec.css {
            State::new(NORMAL, depth)
        } else {
            State::new(NORMAL, 0)
        }
    };
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        let Ok(t) = t else {
            prev = Prev::Other;
            continue;
        };
        match t {
            Tok::Ident => {
                let word = &s[a..b];
                if spec.css {
                    // CSS の名前は `-` を含む
                    let mut e = b;
                    while let Some(c) = peek(s, e).filter(|c| is_ident(*c) || *c == '-') {
                        e += c.len_utf8();
                    }
                    lex.bump(e - b);
                    css_ident(s, a, e, depth, out);
                    prev = Prev::Value;
                    continue;
                }
                let next = peek(s, b);
                // 文字列の前置き (Rust の b"…"、C++ の u8"…" と R"(…)"、C# の $"…")
                if (next == Some('"') || (spec.rust && next == Some('#')))
                    && let Some(step) = prefixed_string(spec, s, a, b, word, out, &mut lex)
                {
                    match step {
                        Some(st) => return st,
                        None => {
                            prev = Prev::Value;
                            continue;
                        }
                    }
                }
                if spec.csharp
                    && word.starts_with('$')
                    && next == Some('@')
                    && peek(s, b + 1) == Some('"')
                {
                    // $@"…"
                    match verbatim(s, a, b + 2, out) {
                        Ok(end) => {
                            lex.bump(end - b);
                            prev = Prev::Value;
                            continue;
                        }
                        Err(step) => return step,
                    }
                }
                let style = ident_style(spec, s, word, b, prev);
                if let Some(style) = style {
                    let end = if style == Style::FunctionMacro {
                        b + 1
                    } else {
                        b
                    };
                    out.push(a..end, style);
                }
                prev = if spec.keywords.contains(&word) {
                    Prev::Keyword(word)
                } else {
                    Prev::Value
                };
            }
            Tok::Number => {
                out.push(a..b, Style::Number);
                prev = Prev::Value;
            }
            Tok::LineComment => {
                let doc = spec.doc_line.iter().any(|d| s[a..].starts_with(d))
                    && !s[a..].starts_with("////");
                out.push(
                    a..s.len(),
                    if doc {
                        Style::CommentDoc
                    } else {
                        Style::Comment
                    },
                );
                return Step::End(carry(depth));
            }
            Tok::BlockComment => {
                let doc = s[b..].starts_with('*') && !s[b..].starts_with("*/");
                let mode = if doc { BLOCK_DOC } else { BLOCK };
                let n = u32::from(spec.rust);
                out.push(
                    a..b,
                    if doc {
                        Style::CommentDoc
                    } else {
                        Style::Comment
                    },
                );
                match resume(s, b, &State::new(mode, n), out) {
                    Step::Next(p, _) => {
                        lex.bump(p - b);
                        prev = Prev::Other;
                    }
                    // テンプレートの式や CSS の深さより、コメントの状態を優先する
                    Step::End(ns) => return Step::End(ns),
                }
            }
            Tok::Dq => {
                if spec.csharp && s[b..].starts_with("\"\"") {
                    // C# の生の文字列 """…"""
                    let mut n = 3;
                    while s[a + n..].starts_with('"') {
                        n += 1;
                    }
                    let close = "\"".repeat(n);
                    match s[a + n..].find(&close) {
                        Some(i) => {
                            let end = a + n + i + n;
                            out.push(a..end, Style::String);
                            lex.bump(end - b);
                            prev = Prev::Value;
                            continue;
                        }
                        None => {
                            out.push(a..s.len(), Style::String);
                            return Step::End(State::new(CS_RAW, n as u32));
                        }
                    }
                }
                if spec.java && s[b..].starts_with("\"\"") {
                    // Java の複数行の文字列 """…"""
                    match java_text(s, a, b + 2, out) {
                        Some(end) => {
                            lex.bump(end - b);
                            prev = Prev::Value;
                            continue;
                        }
                        None => return Step::End(State::new(JAVA_TEXT, 0)),
                    }
                }
                match string_from(spec, s, a, b, out) {
                    Ok(end) => {
                        lex.bump(end - b);
                        prev = Prev::Value;
                    }
                    Err(ns) => return Step::End(ns),
                }
            }
            Tok::Sq => {
                let end = if spec.rust {
                    rust_quote(s, a, b, out)
                } else {
                    let mut esc = Out::default();
                    let end =
                        scan_quoted(s, b, "'", Some('\\'), false, &mut esc).unwrap_or(s.len());
                    out.push(a..end, Style::String);
                    out.spans.append(&mut esc.spans);
                    end
                };
                lex.bump(end - b);
                prev = Prev::Value;
            }
            Tok::Bt if spec.js => {
                out.push(a..b, Style::String);
                match resume(s, b, &State::new(TEMPLATE, 0), out) {
                    Step::Next(p, ns) if ns.mode == TEMPLATE_EXPR => return Step::Next(p, ns),
                    Step::Next(p, _) => {
                        lex.bump(p - b);
                        prev = Prev::Value;
                    }
                    Step::End(ns) => return Step::End(ns),
                }
            }
            Tok::Bt if spec.go => match s[b..].find('`') {
                Some(i) => {
                    let end = b + i + 1;
                    out.push(a..end, Style::String);
                    lex.bump(end - b);
                    prev = Prev::Value;
                }
                None => {
                    out.push(a..s.len(), Style::String);
                    return Step::End(State::new(GO_RAW, 0));
                }
            },
            Tok::Hash => {
                if spec.preproc && line_start && pos == 0 {
                    // 前処理の指令 (#include、#define、#region など)
                    let mut e = b;
                    while peek(s, e).is_some_and(|c| c == ' ' || c == '\t') {
                        e += 1;
                    }
                    let ws = e;
                    while let Some(c) = peek(s, e).filter(|c| is_ident(*c)) {
                        e += c.len_utf8();
                    }
                    out.push(a..b, Style::Keyword);
                    out.push(ws..e, Style::Keyword);
                    let word = &s[ws..e];
                    lex.bump(e - b);
                    if word == "include" || word == "import" {
                        let rest = e + s[e..].len() - s[e..].trim_start().len();
                        if s[rest..].starts_with('<') {
                            let end = s[rest..].find('>').map_or(s.len(), |i| rest + i + 1);
                            out.push(rest..end, Style::String);
                            lex.bump(end - e);
                        }
                    }
                    prev = Prev::Other;
                } else if spec.rust && (s[b..].starts_with('[') || s[b..].starts_with("![")) {
                    let open = if s[b..].starts_with('[') { b } else { b + 1 };
                    let end = matching_bracket(s, open);
                    out.push(a..end, Style::Attribute);
                    lex.bump(end - b);
                    prev = Prev::Other;
                } else if spec.css {
                    // #id (区画の外) か色 (区画の中)
                    let mut e = b;
                    while let Some(c) = peek(s, e).filter(|c| is_ident(*c) || *c == '-') {
                        e += c.len_utf8();
                    }
                    out.push(
                        a..e,
                        if depth > 0 {
                            Style::String
                        } else {
                            Style::Property
                        },
                    );
                    lex.bump(e - b);
                    prev = Prev::Value;
                } else {
                    prev = Prev::Other;
                }
            }
            Tok::At => {
                if spec.csharp && s[b..].starts_with('"') {
                    match verbatim(s, a, b + 1, out) {
                        Ok(end) => {
                            lex.bump(end - b);
                            prev = Prev::Value;
                        }
                        Err(step) => return step,
                    }
                } else if spec.java && ident_word(s, b) == "interface" {
                    // 注釈の型の定義 (@interface)
                    let e = b + "interface".len();
                    out.push(a..e, Style::Keyword);
                    lex.bump(e - b);
                    prev = Prev::Keyword("interface");
                } else if (spec.js || spec.css || spec.java) && peek(s, b).is_some_and(is_ident) {
                    // デコレーター (@Component)、Java の注釈 (@Override)、CSS の @media など
                    let mut e = b;
                    while let Some(c) =
                        peek(s, e).filter(|c| is_ident(*c) || (spec.css && *c == '-'))
                    {
                        e += c.len_utf8();
                    }
                    out.push(
                        a..e,
                        if spec.css {
                            Style::Keyword
                        } else {
                            Style::Attribute
                        },
                    );
                    lex.bump(e - b);
                    prev = Prev::Other;
                } else {
                    prev = Prev::Other;
                }
            }
            Tok::LBrace => {
                depth += 1;
                prev = Prev::Other;
            }
            Tok::RBrace => {
                if in_template && depth == 0 {
                    // テンプレート文字列へ戻る
                    return Step::Next(b, State::new(TEMPLATE, 0));
                }
                depth = depth.saturating_sub(1);
                prev = Prev::Value;
            }
            Tok::Close => prev = Prev::Value,
            Tok::Slash => {
                if spec.js
                    && regex_allowed(prev)
                    && let Some(end) = regex_end(s, b)
                {
                    out.push(a..end, Style::String);
                    lex.bump(end - b);
                    prev = Prev::Value;
                    continue;
                }
                prev = Prev::Other;
            }
            Tok::Dot => {
                if spec.css && depth == 0 {
                    // .class
                    let mut e = b;
                    while let Some(c) = peek(s, e).filter(|c| is_ident(*c) || *c == '-') {
                        e += c.len_utf8();
                    }
                    out.push(a..e, Style::Property);
                    lex.bump(e - b);
                    prev = Prev::Value;
                } else {
                    prev = Prev::Other;
                }
            }
            Tok::LParen | Tok::Bt => prev = Prev::Other,
        }
    }
    Step::End(carry(depth))
}

/// CSS の名前の色。区画 (`{ }`) の外は要素の名前、中は `名前:` なら性質の名前。
fn css_ident(s: &str, a: usize, e: usize, depth: u32, out: &mut Out) {
    let word = &s[a..e];
    if depth == 0 {
        out.push(a..e, Style::Tag);
    } else if peek(s, e) == Some('(') {
        out.push(a..e, Style::Function);
    } else if peek_past_space(s, e) == Some(':') {
        out.push(a..e, Style::Property);
    } else if word == "important" && s[..a].ends_with('!') {
        out.push(a - 1..e, Style::Keyword);
    }
}

/// `at` から始まる識別子 (なければ空)。
fn ident_word(s: &str, at: usize) -> &str {
    let rest = &s[at..];
    &rest[..rest.find(|c| !is_ident(c)).unwrap_or(rest.len())]
}

/// Java の複数行の文字列の中身を `from` から読み、`start` から色を付ける。閉じたら終わりの位置。
fn java_text(s: &str, start: usize, from: usize, out: &mut Out) -> Option<usize> {
    let mut esc = Out::default();
    let r = scan_quoted(s, from, "\"\"\"", Some('\\'), false, &mut esc);
    out.push(start..r.unwrap_or(s.len()), Style::String);
    out.spans.append(&mut esc.spans);
    r
}

/// 識別子の色。
fn ident_style(spec: &Spec, s: &str, word: &str, end: usize, prev: Prev<'_>) -> Option<Style> {
    if spec.keywords.contains(&word) {
        return Some(Style::Keyword);
    }
    if spec.consts.contains(&word) {
        return Some(Style::ConstantBuiltin);
    }
    if spec.types.contains(&word) {
        return Some(Style::TypeBuiltin);
    }
    if spec.rust && peek(s, end) == Some('!') && peek(s, end + 1) != Some('=') {
        return Some(Style::FunctionMacro);
    }
    if let Prev::Keyword(k) = prev {
        if spec.def_fn.contains(&k) {
            return Some(Style::Function);
        }
        if spec.def_type.contains(&k) {
            return Some(Style::Type);
        }
    }
    if peek(s, end) == Some('(') {
        return Some(Style::Function);
    }
    if spec.cap_types {
        let mut chars = word.chars();
        if chars.next().is_some_and(char::is_uppercase) {
            let upper = word
                .chars()
                .all(|c| c.is_uppercase() || c.is_ascii_digit() || c == '_');
            return Some(if upper && word.len() > 1 {
                Style::Constant
            } else {
                Style::Type
            });
        }
    }
    None
}

/// 前置きの付いた文字列。前置きでなければ `None`。行の中で閉じたら `Some(None)`、
/// 閉じなければ `Some(Some(行の終わりの状態))`。
fn prefixed_string(
    spec: &Spec,
    s: &str,
    a: usize,
    b: usize,
    word: &str,
    out: &mut Out,
    lex: &mut logos::Lexer<'_, Tok>,
) -> Option<Option<Step>> {
    if spec.rust && matches!(word, "r" | "br" | "cr") {
        let hashes = s[b..].chars().take_while(|c| *c == '#').count();
        if peek(s, b + hashes) != Some('"') {
            return None;
        }
        let start = b + hashes + 1;
        let close = format!("\"{}", "#".repeat(hashes));
        return Some(match s[start..].find(&close) {
            Some(i) => {
                let end = start + i + close.len();
                out.push(a..end, Style::String);
                lex.bump(end - b);
                None
            }
            None => {
                out.push(a..s.len(), Style::String);
                Some(Step::End(State::new(RUST_RAW, hashes as u32)))
            }
        });
    }
    if peek(s, b) != Some('"') {
        return None;
    }
    if spec.cpp && matches!(word, "R" | "u8R" | "uR" | "UR" | "LR") {
        let q = b + 1;
        let paren = s[q..].find('(').map(|i| q + i)?;
        let delim = &s[q..paren];
        if delim.len() > 16 || delim.contains([' ', ')', '\\']) {
            return None;
        }
        let close = format!("){delim}\"");
        return Some(match s[paren + 1..].find(&close) {
            Some(i) => {
                let end = paren + 1 + i + close.len();
                out.push(a..end, Style::String);
                lex.bump(end - b);
                None
            }
            None => {
                out.push(a..s.len(), Style::String);
                let mut st = State::new(CPP_RAW, 0);
                st.tag = Some(std::sync::Arc::from(close.as_str()));
                Some(Step::End(st))
            }
        });
    }
    let prefix = (spec.rust && matches!(word, "b" | "c"))
        || (spec.cpp && matches!(word, "u8" | "u" | "U" | "L"))
        || (!spec.cpp && !spec.rust && !spec.js && matches!(word, "L" | "u8" | "u" | "U"))
        || (spec.csharp && matches!(word, "$" | "$$"));
    if !prefix {
        return None;
    }
    lex.bump(1);
    Some(match string_from(spec, s, a, b + 1, out) {
        Ok(end) => {
            lex.bump(end - b - 1);
            None
        }
        Err(ns) => Some(Step::End(ns)),
    })
}

/// `a` から始まり、中身が `b` から始まる `"…"`。閉じたら終わりの位置、閉じなければ行の終わりの状態。
fn string_from(spec: &Spec, s: &str, a: usize, b: usize, out: &mut Out) -> Result<usize, State> {
    let mut esc = Out::default();
    match scan_quoted(s, b, "\"", Some('\\'), false, &mut esc) {
        Some(end) => {
            out.push(a..end, Style::String);
            out.spans.append(&mut esc.spans);
            Ok(end)
        }
        None => {
            out.push(a..s.len(), Style::String);
            out.spans.append(&mut esc.spans);
            // Rust の文字列は複数行にわたる。ほかは行の終わりの `\` で続く
            if spec.rust || s.ends_with('\\') {
                Err(State::new(STRING, 0))
            } else {
                Ok(s.len())
            }
        }
    }
}

/// C# の逐語的文字列 (`a` は `@` か `$`、中身は `b` から)。閉じたら終わりの位置、
/// 閉じなければ行の終わりの状態。
fn verbatim(s: &str, a: usize, b: usize, out: &mut Out) -> Result<usize, Step> {
    let mut esc = Out::default();
    let r = scan_quoted(s, b, "\"", None, true, &mut esc);
    out.push(a..r.unwrap_or(s.len()), Style::String);
    out.spans.append(&mut esc.spans);
    r.ok_or(Step::End(State::new(CS_VERBATIM, 0)))
}

/// Rust の `'`: 文字 (`'a'`、`'\n'`) か、生存期間とラベル (`'a`)。終わりの位置を返す。
fn rust_quote(s: &str, a: usize, b: usize, out: &mut Out) -> usize {
    match peek(s, b) {
        Some('\\') => {
            let mut esc = Out::default();
            let end = scan_quoted(s, b, "'", Some('\\'), false, &mut esc).unwrap_or(s.len());
            out.push(a..end, Style::String);
            out.spans.append(&mut esc.spans);
            end
        }
        Some(c) if peek(s, b + c.len_utf8()) == Some('\'') => {
            let end = b + c.len_utf8() + 1;
            out.push(a..end, Style::String);
            end
        }
        Some(c) if is_ident(c) => {
            let mut e = b;
            while let Some(c) = peek(s, e).filter(|c| is_ident(*c)) {
                e += c.len_utf8();
            }
            out.push(a..e, Style::Label);
            e
        }
        _ => b,
    }
}

/// `/` が正規表現の始まりになれる位置か (直前が値でない)。
fn regex_allowed(prev: Prev<'_>) -> bool {
    match prev {
        Prev::None | Prev::Other => true,
        Prev::Value => false,
        Prev::Keyword(k) => matches!(
            k,
            "return"
                | "typeof"
                | "case"
                | "do"
                | "else"
                | "in"
                | "of"
                | "new"
                | "delete"
                | "void"
                | "throw"
                | "yield"
                | "await"
                | "instanceof"
        ),
    }
}

/// 正規表現の終わり (フラグの後ろ)。行の中で閉じなければ `None`。
fn regex_end(s: &str, b: usize) -> Option<usize> {
    if s[b..].starts_with('/') || s[b..].starts_with('*') {
        return None;
    }
    let mut class = false;
    let mut it = s[b..].char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '\\' => {
                it.next();
            }
            '[' => class = true,
            ']' => class = false,
            '/' if !class => {
                let mut e = b + i + 1;
                while let Some(f) = peek(s, e).filter(char::is_ascii_alphabetic) {
                    e += f.len_utf8();
                }
                return Some(e);
            }
            _ => {}
        }
    }
    None
}

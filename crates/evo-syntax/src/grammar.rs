//! 同梱する文法と色付けの規則 (04 §9.1)。
//!
//! 規則は文法のクレートに入っているものを使う。TypeScript と TSX と C++ は、
//! 元にした言語の規則を後ろにつなぐ (前の規則が優先)。

use std::sync::{Arc, OnceLock};

use tree_sitter::{Language, Query};

/// 文法と、組み立てた規則。
pub(crate) struct Config {
    pub language: Language,
    pub query: Query,
    /// 捕まえた名前の番号から、スタイルの名前の番号へ (`None` は色を付けない)
    pub names: Vec<Option<u16>>,
    /// 装飾の名前 ([`STYLE_NAMES`] のどれか)
    pub styles: Vec<Arc<str>>,
}

/// 構文の木で色を付ける言語の名前。[`LITE_LANGUAGES`] と合わせると evo-core の `language` の表と同じ。
pub const LANGUAGES: &[&str] = &[
    "bash",
    "c",
    "cpp",
    "csharp",
    "css",
    "go",
    "html",
    "java",
    "javascript",
    "json",
    "markdown",
    "php",
    "powershell",
    "python",
    "rust",
    "toml",
    "tsx",
    "typescript",
    "xml",
    "yaml",
];

/// 文法を持たず、大きさによらず簡易の色付けだけで色を付ける言語の名前 (04 §9.6)。
pub const LITE_LANGUAGES: &[&str] = &[
    "batch",
    "dockerfile",
    "ini",
    "makefile",
    "properties",
    "sql",
    "vb",
];

/// 色を付けられる言語か。
pub fn has_language(id: &str) -> bool {
    LANGUAGES.contains(&id) || LITE_LANGUAGES.contains(&id)
}

fn source(id: &str) -> Option<(Language, String)> {
    let (lang, parts): (Language, &[&str]) = match id {
        "bash" => (
            tree_sitter_bash::LANGUAGE.into(),
            &[tree_sitter_bash::HIGHLIGHT_QUERY],
        ),
        "c" => (
            tree_sitter_c::LANGUAGE.into(),
            &[tree_sitter_c::HIGHLIGHT_QUERY],
        ),
        "cpp" => (
            tree_sitter_cpp::LANGUAGE.into(),
            &[
                tree_sitter_cpp::HIGHLIGHT_QUERY,
                tree_sitter_c::HIGHLIGHT_QUERY,
            ],
        ),
        "csharp" => (
            tree_sitter_c_sharp::LANGUAGE.into(),
            &[tree_sitter_c_sharp::HIGHLIGHTS_QUERY],
        ),
        "css" => (
            tree_sitter_css::LANGUAGE.into(),
            &[tree_sitter_css::HIGHLIGHTS_QUERY],
        ),
        "go" => (
            tree_sitter_go::LANGUAGE.into(),
            &[tree_sitter_go::HIGHLIGHTS_QUERY],
        ),
        "html" => (
            tree_sitter_html::LANGUAGE.into(),
            &[tree_sitter_html::HIGHLIGHTS_QUERY],
        ),
        "java" => (
            tree_sitter_java::LANGUAGE.into(),
            &[tree_sitter_java::HIGHLIGHTS_QUERY],
        ),
        "javascript" => (
            tree_sitter_javascript::LANGUAGE.into(),
            &[
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            ],
        ),
        "json" => (
            tree_sitter_json::LANGUAGE.into(),
            &[tree_sitter_json::HIGHLIGHTS_QUERY],
        ),
        "markdown" => (
            tree_sitter_md::LANGUAGE.into(),
            &[tree_sitter_md::HIGHLIGHT_QUERY_BLOCK],
        ),
        "php" => (
            tree_sitter_php::LANGUAGE_PHP.into(),
            &[tree_sitter_php::HIGHLIGHTS_QUERY],
        ),
        "powershell" => (
            tree_sitter_powershell::LANGUAGE.into(),
            &[tree_sitter_powershell::HIGHLIGHTS_QUERY],
        ),
        "python" => (
            tree_sitter_python::LANGUAGE.into(),
            &[tree_sitter_python::HIGHLIGHTS_QUERY],
        ),
        "rust" => (
            tree_sitter_rust::LANGUAGE.into(),
            &[tree_sitter_rust::HIGHLIGHTS_QUERY],
        ),
        "toml" => (
            tree_sitter_toml_ng::LANGUAGE.into(),
            &[tree_sitter_toml_ng::HIGHLIGHTS_QUERY],
        ),
        "tsx" => (
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            &[
                tree_sitter_typescript::HIGHLIGHTS_QUERY,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            ],
        ),
        "typescript" => (
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            &[
                tree_sitter_typescript::HIGHLIGHTS_QUERY,
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            ],
        ),
        "xml" => (
            tree_sitter_xml::LANGUAGE_XML.into(),
            &[tree_sitter_xml::XML_HIGHLIGHT_QUERY],
        ),
        "yaml" => (
            tree_sitter_yaml::LANGUAGE.into(),
            &[tree_sitter_yaml::HIGHLIGHTS_QUERY],
        ),
        _ => return None,
    };
    Some((lang, parts.join("\n")))
}

/// 装飾の名前 (05 §5.3 の約20個)。規則が付けた名前は、このどれかにそろえる。
pub const STYLE_NAMES: &[&str] = &[
    "attribute",
    "character",
    "comment",
    "comment.doc",
    "constant",
    "constant.builtin",
    "function",
    "function.builtin",
    "function.macro",
    "keyword",
    "keyword.control",
    "keyword.operator",
    "label",
    "markup.heading",
    "markup.link",
    "number",
    "operator",
    "property",
    "punctuation",
    "string",
    "string.escape",
    "tag",
    "type",
    "type.builtin",
    "variable.builtin",
    "variable.parameter",
];

/// 規則が付けた名前を、装飾の名前にそろえる。色を付けない名前は `None`。
pub(crate) fn canonical(name: &str) -> Option<&'static str> {
    if name.starts_with('_') {
        return None;
    }
    // 名前ごとの読み替え (前に書いたものが先)
    const ALIASES: &[(&str, &str)] = &[
        ("text.title", "markup.heading"),
        ("markup.heading", "markup.heading"),
        ("text.uri", "markup.link"),
        ("text.reference", "markup.link"),
        ("markup.link", "markup.link"),
        ("string.special.url", "markup.link"),
        ("text.literal", "string"),
        ("markup.raw", "string"),
        ("escape", "string.escape"),
        ("string.escape", "string.escape"),
        ("comment.documentation", "comment.doc"),
        ("comment.doc", "comment.doc"),
        ("constructor", "type"),
        ("variable.member", "property"),
        ("variable.other.member", "property"),
        ("variable.builtin", "variable.builtin"),
        ("variable.parameter", "variable.parameter"),
        ("field", "property"),
        ("method", "function"),
        ("macro", "function.macro"),
        ("function.special", "function.macro"),
        ("tag.attribute", "attribute"),
        ("tag.delimiter", "punctuation"),
        ("delimiter", "punctuation"),
        ("boolean", "constant.builtin"),
        ("float", "number"),
        ("constant.numeric", "number"),
        ("conditional", "keyword.control"),
        ("repeat", "keyword.control"),
        ("exception", "keyword.control"),
        ("include", "keyword"),
        ("storageclass", "keyword"),
    ];
    for (from, to) in ALIASES {
        if name == *from || name.strip_prefix(from).is_some_and(|r| r.starts_with('.')) {
            return Some(to);
        }
    }
    // いちばん長く一致する頭
    let mut n = name;
    loop {
        if let Some(s) = STYLE_NAMES.iter().find(|s| **s == n) {
            return Some(s);
        }
        n = &n[..n.rfind('.')?];
    }
}

/// 規則を組み立てる。規則の誤りは `Err` で返す (試験で確かめる)。
pub(crate) fn build(id: &str) -> Option<Result<Config, String>> {
    let (language, src) = source(id)?;
    let query = match Query::new(&language, &src) {
        Ok(q) => q,
        Err(e) => return Some(Err(format!("{id}: {e}"))),
    };
    let mut styles: Vec<Arc<str>> = Vec::new();
    let names = query
        .capture_names()
        .iter()
        .map(|n| {
            let n = canonical(n)?;
            let i = match styles.iter().position(|s| &**s == n) {
                Some(i) => i,
                None => {
                    styles.push(Arc::from(n));
                    styles.len() - 1
                }
            };
            u16::try_from(i).ok()
        })
        .collect();
    Some(Ok(Config {
        language,
        query,
        names,
        styles,
    }))
}

/// 言語の規則 (初めて使うときに組み立てる)。誤りのある規則は使わない。
pub(crate) fn config(id: &str) -> Option<&'static Config> {
    static CONFIGS: [OnceLock<Option<Config>>; LANGUAGES.len()] =
        [const { OnceLock::new() }; LANGUAGES.len()];
    let i = LANGUAGES.iter().position(|l| *l == id)?;
    CONFIGS[i]
        .get_or_init(|| match build(id)? {
            Ok(c) => Some(c),
            Err(e) => {
                log::warn!("色付けの規則を読めない: {e}");
                None
            }
        })
        .as_ref()
}

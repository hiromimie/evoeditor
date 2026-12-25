//! 言語の決め方 (04 §9.1、ADR-0054)。
//!
//! 拡張子とファイル名の表で決め、なければ1行目の `#!` で決める。modeline は読まない (NFR-307)。
//! 言語の名前は、設定の `[language.<名前>]` (06 §6.5) と、構文の色付け (evo-syntax) が使う。

use std::path::Path;

/// 言語の説明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Language {
    /// 名前 (設定と `view.set_language` で使う)
    pub id: &'static str,
    /// 状態表示に出す名前
    pub label: &'static str,
    /// 拡張子 (小文字、`.` なし)
    pub extensions: &'static [&'static str],
    /// ファイル名 (小文字)
    pub file_names: &'static [&'static str],
    /// `#!` の解釈系の名前
    pub interpreters: &'static [&'static str],
    /// 構文の木を使わず、大きさによらず簡易の色付けにする (04 §9.6)
    pub lite_only: bool,
}

/// 同梱する言語 (名前の順)。
pub const LANGUAGES: &[Language] = &[
    Language {
        id: "bash",
        label: "Bash",
        extensions: &["sh", "bash"],
        file_names: &[".bashrc", ".bash_profile", ".profile", ".bash_aliases"],
        interpreters: &["sh", "bash", "dash", "zsh", "ksh"],
        lite_only: false,
    },
    Language {
        id: "batch",
        label: "Batch",
        extensions: &["bat", "cmd"],
        file_names: &[],
        interpreters: &[],
        lite_only: true,
    },
    Language {
        id: "c",
        label: "C",
        extensions: &["c", "h"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "cpp",
        label: "C++",
        extensions: &[
            "cpp", "cc", "cxx", "c++", "hpp", "hh", "hxx", "h++", "ipp", "inl",
        ],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "csharp",
        label: "C#",
        extensions: &["cs", "csx"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "css",
        label: "CSS",
        extensions: &["css"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "dockerfile",
        label: "Dockerfile",
        extensions: &["dockerfile", "containerfile"],
        file_names: &["dockerfile", "containerfile"],
        interpreters: &[],
        lite_only: true,
    },
    Language {
        id: "go",
        label: "Go",
        extensions: &["go"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "html",
        label: "HTML",
        extensions: &["html", "htm", "xhtml"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "ini",
        label: "INI",
        extensions: &[
            "ini",
            "cfg",
            "inf",
            "reg",
            "editorconfig",
            "gitconfig",
            "gitmodules",
        ],
        file_names: &[".editorconfig", ".gitconfig", ".gitmodules"],
        interpreters: &[],
        lite_only: true,
    },
    Language {
        id: "java",
        label: "Java",
        extensions: &["java"],
        file_names: &[],
        interpreters: &["java"],
        lite_only: false,
    },
    Language {
        id: "javascript",
        label: "JavaScript",
        extensions: &["js", "mjs", "cjs", "jsx"],
        file_names: &[],
        interpreters: &["node", "nodejs"],
        lite_only: false,
    },
    Language {
        id: "json",
        label: "JSON",
        extensions: &["json", "jsonc", "json5"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "makefile",
        label: "Makefile",
        extensions: &["mk", "mak"],
        file_names: &["makefile", "gnumakefile"],
        interpreters: &[],
        lite_only: true,
    },
    Language {
        id: "markdown",
        label: "Markdown",
        extensions: &["md", "markdown", "mdown", "mkd"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "php",
        label: "PHP",
        extensions: &[
            "php", "phtml", "php3", "php4", "php5", "php7", "php8", "phps",
        ],
        file_names: &[],
        interpreters: &["php"],
        lite_only: false,
    },
    Language {
        id: "powershell",
        label: "PowerShell",
        extensions: &["ps1", "psm1", "psd1"],
        file_names: &[],
        interpreters: &["pwsh", "powershell"],
        lite_only: false,
    },
    Language {
        id: "properties",
        label: "Properties",
        extensions: &[
            "properties",
            "conf",
            "cnf",
            "env",
            "desktop",
            "service",
            "socket",
            "timer",
            "mount",
        ],
        file_names: &[".env", ".npmrc"],
        interpreters: &[],
        lite_only: true,
    },
    Language {
        id: "python",
        label: "Python",
        extensions: &["py", "pyw", "pyi"],
        file_names: &[],
        interpreters: &["python", "python3", "python2"],
        lite_only: false,
    },
    Language {
        id: "rust",
        label: "Rust",
        extensions: &["rs"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "sql",
        label: "SQL",
        extensions: &["sql", "ddl", "dml", "pls", "plsql", "pks", "pkb"],
        file_names: &[],
        interpreters: &[],
        lite_only: true,
    },
    Language {
        id: "toml",
        label: "TOML",
        extensions: &["toml"],
        file_names: &["cargo.lock"],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "tsx",
        label: "TSX",
        extensions: &["tsx"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "typescript",
        label: "TypeScript",
        extensions: &["ts", "mts", "cts"],
        file_names: &[],
        interpreters: &["deno", "ts-node"],
        lite_only: false,
    },
    Language {
        id: "vb",
        label: "Visual Basic",
        extensions: &["vb", "vbs", "bas", "cls", "frm"],
        file_names: &[],
        interpreters: &[],
        lite_only: true,
    },
    Language {
        id: "xml",
        label: "XML",
        extensions: &[
            "xml", "xsd", "xsl", "xslt", "svg", "csproj", "vbproj", "fsproj", "vcxproj", "props",
            "targets", "resx", "xaml", "plist", "config", "nuspec",
        ],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
    Language {
        id: "yaml",
        label: "YAML",
        extensions: &["yaml", "yml"],
        file_names: &[],
        interpreters: &[],
        lite_only: false,
    },
];

/// 名前から言語を引く。
pub fn by_id(id: &str) -> Option<&'static Language> {
    LANGUAGES.iter().find(|l| l.id == id)
}

/// パスと1行目から言語を決める。決まらなければ `None`。
pub fn detect(path: Option<&Path>, first_line: Option<&str>) -> Option<&'static Language> {
    if let Some(name) = path.and_then(Path::file_name).and_then(|n| n.to_str()) {
        let lower = name.to_lowercase();
        if let Some(l) = LANGUAGES
            .iter()
            .find(|l| l.file_names.contains(&lower.as_str()))
        {
            return Some(l);
        }
        // `Dockerfile.dev`、`.env.local`
        let family = [("dockerfile.", "dockerfile"), (".env.", "properties")];
        if let Some((_, id)) = family.iter().find(|(head, _)| lower.starts_with(head)) {
            return by_id(id);
        }
        if let Some((_, ext)) = lower.rsplit_once('.')
            && let Some(l) = LANGUAGES.iter().find(|l| l.extensions.contains(&ext))
        {
            return Some(l);
        }
    }
    first_line.and_then(by_shebang)
}

/// `#!` の行から言語を決める (`#!/usr/bin/env python3`、`#!/bin/sh -e` など)。
fn by_shebang(line: &str) -> Option<&'static Language> {
    let rest = line.strip_prefix("#!")?.trim();
    let mut words = rest.split_whitespace();
    let mut prog = words.next()?;
    let base = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_owned();
    if base(prog) == "env" {
        // env の後の選択肢 (-S など) を飛ばす
        prog = words.find(|w| !w.starts_with('-'))?;
    }
    let name = base(prog).to_lowercase();
    // python3.12 のような版の付いた名前も受ける
    let trimmed = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    LANGUAGES
        .iter()
        .find(|l| l.interpreters.contains(&name.as_str()) || l.interpreters.contains(&trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(path: &str, first: Option<&str>) -> Option<&'static str> {
        detect(Some(Path::new(path)), first).map(|l| l.id)
    }

    #[test]
    fn by_extension_and_name() {
        assert_eq!(id("main.rs", None), Some("rust"));
        assert_eq!(id("A.CS", None), Some("csharp"));
        assert_eq!(id("app.tsx", None), Some("tsx"));
        assert_eq!(id("main.go", None), Some("go"));
        assert_eq!(id("Main.java", None), Some("java"));
        assert_eq!(id("index.phtml", None), Some("php"));
        assert_eq!(id("x.csproj", None), Some("xml"));
        assert_eq!(id("Cargo.lock", None), Some("toml"));
        assert_eq!(id(".bashrc", None), Some("bash"));
        assert_eq!(id("RUN.BAT", None), Some("batch"));
        assert_eq!(id("Dockerfile", None), Some("dockerfile"));
        assert_eq!(id("Dockerfile.dev", None), Some("dockerfile"));
        assert_eq!(id("web.dockerfile", None), Some("dockerfile"));
        assert_eq!(id(".editorconfig", None), Some("ini"));
        assert_eq!(id("GNUmakefile", None), Some("makefile"));
        assert_eq!(id(".env", None), Some("properties"));
        assert_eq!(id(".env.local", None), Some("properties"));
        assert_eq!(id("nginx.conf", None), Some("properties"));
        assert_eq!(id("schema.sql", None), Some("sql"));
        assert_eq!(id("Module1.bas", None), Some("vb"));
        assert_eq!(id("README", None), None);
        assert_eq!(id("notes.txt", None), None);
    }

    #[test]
    fn by_first_line() {
        assert_eq!(id("run", Some("#!/usr/bin/env python3")), Some("python"));
        assert_eq!(id("run", Some("#!/bin/sh -e")), Some("bash"));
        assert_eq!(
            id("run", Some("#!/usr/bin/env -S deno run")),
            Some("typescript")
        );
        assert_eq!(id("artisan", Some("#!/usr/bin/env php")), Some("php"));
        assert_eq!(id("run", Some("#!/usr/bin/python3.12")), Some("python"));
        assert_eq!(
            id("run", Some("# vim: ft=rust")),
            None,
            "modeline は読まない"
        );
        // 拡張子が勝つ
        assert_eq!(id("a.rs", Some("#!/bin/sh")), Some("rust"));
    }

    #[test]
    fn table_is_sorted_and_unique() {
        for w in LANGUAGES.windows(2) {
            assert!(w[0].id < w[1].id);
        }
    }
}

//! 組み込みの言語サーバーの表 (04 §11.1)。
//!
//! 言語の ID は evo-core の言語の表 (04 §9.1) と同じ。ユーザーの設定 `[lsp.<言語>]` で変えられる。

/// 言語サーバーの起動のしかた。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerCommand {
    /// 実行ファイルの名前 (PATH から探す) か絶対パス
    pub program: String,
    /// 引数
    pub args: Vec<String>,
}

impl ServerCommand {
    fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }
}

/// 言語の組み込みの候補 (前から順に探す)。組み込みにしない言語は空。
pub fn builtin(language: &str) -> Vec<ServerCommand> {
    let c = ServerCommand::new;
    match language {
        "rust" => vec![c("rust-analyzer", &[])],
        "c" | "cpp" => vec![c("clangd", &[])],
        "csharp" => vec![c("csharp-ls", &[])],
        "python" => vec![
            c("pyright-langserver", &["--stdio"]),
            c("basedpyright-langserver", &["--stdio"]),
        ],
        "javascript" | "typescript" | "tsx" => {
            vec![c("typescript-language-server", &["--stdio"])]
        }
        "go" => vec![c("gopls", &[])],
        "java" => vec![c("jdtls", &[])],
        "php" => vec![
            c("intelephense", &["--stdio"]),
            c("phpactor", &["language-server"]),
        ],
        "json" => vec![c("vscode-json-language-server", &["--stdio"])],
        "css" => vec![c("vscode-css-language-server", &["--stdio"])],
        "html" => vec![c("vscode-html-language-server", &["--stdio"])],
        "yaml" => vec![c("yaml-language-server", &["--stdio"])],
        "toml" => vec![c("taplo", &["lsp", "stdio"])],
        "bash" => vec![c("bash-language-server", &["start"])],
        "markdown" => vec![c("marksman", &["server"])],
        "xml" => vec![c("lemminx", &[])],
        _ => Vec::new(),
    }
}

/// LSP の `languageId` (evo-core の ID と違うものだけ直す)。
pub fn language_id(language: &str) -> &str {
    match language {
        "bash" => "shellscript",
        "tsx" => "typescriptreact",
        other => other,
    }
}

/// 根の印 (フォルダを開いていないときに、ファイルから上へたどって探す。04 §11.1)。
pub const ROOT_MARKERS: &[&str] = &[
    ".git",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "composer.json",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        assert_eq!(builtin("rust")[0].program, "rust-analyzer");
        assert_eq!(builtin("python").len(), 2);
        assert_eq!(builtin("go")[0].program, "gopls");
        assert_eq!(builtin("java")[0].program, "jdtls");
        assert_eq!(builtin("php").len(), 2);
        assert!(builtin("powershell").is_empty());
        assert_eq!(language_id("tsx"), "typescriptreact");
        assert_eq!(language_id("rust"), "rust");
    }
}

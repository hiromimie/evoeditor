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

/// rustup の中継用の `rust-analyzer` が、本体がないので終わったときの、本体を入れるコマンド
/// (04 §11.1、ADR-0111)。`rust-analyzer` は、rustup があれば本体がなくても PATH で見つかる。
pub fn rustup_fix(stderr: &str) -> Option<String> {
    let missing = stderr.contains("Unknown binary 'rust-analyzer")
        || stderr.contains("rustup component add rust-analyzer")
        || (stderr.contains("'rust-analyzer") && stderr.contains("is not installed for the"));
    if !missing {
        return None;
    }
    let mut cmd = "rustup component add rust-analyzer".to_string();
    // どのフォルダで打っても同じ所に入るように、ツールチェーンの名前を付ける
    let name = stderr
        .split_once("toolchain '")
        .and_then(|(_, rest)| rest.split_once('\''))
        .map(|(name, _)| name)
        .filter(|n| {
            !n.is_empty()
                && !n.starts_with('-')
                && n.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        });
    if let Some(name) = name {
        cmd.push_str(" --toolchain ");
        cmd.push_str(name);
    }
    Some(cmd)
}

/// 標準エラー出力から、わけを伝える1行を選ぶ (`error` を含む最初の行、なければ最初の行)。
pub fn error_line(stderr: &str) -> Option<&str> {
    let lines = || stderr.lines().map(str::trim).filter(|l| !l.is_empty());
    lines()
        .find(|l| l.to_ascii_lowercase().contains("error"))
        .or_else(|| lines().next())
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
    fn rustup_proxy_without_the_component() {
        let add = "rustup component add rust-analyzer";
        let fix = |s: &str| rustup_fix(s);
        assert_eq!(
            fix("error: Unknown binary 'rust-analyzer' in official toolchain '1.97-x86_64-unknown-linux-gnu'.").as_deref(),
            Some("rustup component add rust-analyzer --toolchain 1.97-x86_64-unknown-linux-gnu")
        );
        assert_eq!(
            fix("error: 'rust-analyzer' is not installed for the custom toolchain 'my tool'.")
                .as_deref(),
            Some(add)
        );
        // ツールチェーンの名前は、打つコマンドに入れてよい文字だけのときに使う
        assert_eq!(
            fix("Unknown binary 'rust-analyzer' in official toolchain 'a; b'").as_deref(),
            Some(add)
        );
        assert_eq!(fix("error: toolchain '1.50' is not installed"), None);
        assert_eq!(fix("thread 'main' panicked"), None);
    }

    #[test]
    fn error_line_prefers_the_error() {
        assert_eq!(error_line("a\n  Error: b \nc"), Some("Error: b"));
        assert_eq!(error_line("\n a\nb"), Some("a"));
        assert_eq!(error_line(" \n"), None);
    }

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

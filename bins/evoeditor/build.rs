//! ヘルプの「バージョン情報」に出すビルドの情報を埋め込む (05 §2.11、ADR-0085)。
//!
//! git がない、リポジトリの外でビルドしたなど、分からないものは空にする (ビルドは止めない)。

use std::path::Path;
use std::process::Command;

/// 実行ファイルの中身を決めるもの (リポジトリの根から)。変更の印はここだけを見る。
const SOURCES: [&str; 5] = [
    "crates",
    "bins",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
];

fn main() {
    let root = Path::new("../..");
    for s in SOURCES {
        println!("cargo::rerun-if-changed={}", root.join(s).display());
    }
    // 親のフォルダの別のリポジトリを、このソースのコミットと取り違えない
    let here = git(&["rev-parse", "--show-prefix"]).is_some_and(|p| p == "bins/evoeditor/");
    let (mut commit, mut dirty) = (String::new(), false);
    if here {
        // コミットとブランチの切り替えで作り直す
        for f in ["HEAD", "logs/HEAD"] {
            if let Some(p) = git(&["rev-parse", "--git-path", f])
                && Path::new(&p).exists()
            {
                println!("cargo::rerun-if-changed={p}");
            }
        }
        commit = git(&["log", "-1", "--format=%h (%cs)", "--abbrev=10"]).unwrap_or_default();
        let specs = SOURCES.map(|s| format!(":/{s}"));
        let mut args = vec![
            "--no-optional-locks",
            "status",
            "--porcelain",
            "--untracked-files=no",
            "--",
        ];
        args.extend(specs.iter().map(String::as_str));
        dirty = git(&args).is_some_and(|s| !s.is_empty());
    }
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let rustc = run(&var("RUSTC"), &["--version"])
        .and_then(|v| v.split_whitespace().nth(1).map(str::to_owned))
        .unwrap_or_default();
    println!("cargo::rustc-env=EVO_COMMIT={commit}");
    println!(
        "cargo::rustc-env=EVO_DIRTY={}",
        if dirty { "1" } else { "" }
    );
    println!("cargo::rustc-env=EVO_TARGET={}", var("TARGET"));
    println!("cargo::rustc-env=EVO_PROFILE={}", var("PROFILE"));
    println!("cargo::rustc-env=EVO_RUSTC={rustc}");
}

fn git(args: &[&str]) -> Option<String> {
    run("git", args)
}

/// 標準出力の文字。失敗したら `None`。
fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

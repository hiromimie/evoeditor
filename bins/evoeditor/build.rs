//! ヘルプの「バージョン情報」に出すビルドの情報と、Windows の実行ファイルのアイコンを埋め込む
//! (05 §2.11、ADR-0085。06 §7、ADR-0107)。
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
    if var("CARGO_CFG_TARGET_OS") == "windows" && var("CARGO_CFG_TARGET_ENV") == "msvc" {
        let res = Path::new(&var("OUT_DIR")).join("icon.res");
        let ico = std::fs::read("evoeditor.ico").expect("evoeditor.ico を読めない");
        std::fs::write(&res, icon_res(&ico)).expect("icon.res を書けない");
        println!("cargo::rustc-link-arg-bins={}", res.display());
    }
}

/// ICO を、リンカにそのまま渡せる形 (.res) にする。rc.exe も追加の依存も要らない。
///
/// 絵を1枚ずつ `RT_ICON` に、その一覧を `RT_GROUP_ICON` に入れる。
fn icon_res(ico: &[u8]) -> Vec<u8> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    // .res は空のリソースで始まる
    let mut res = Vec::new();
    push_resource(&mut res, 0, 0, &[]);
    let mut group = ico[..6].to_vec();
    for (entry, id) in ico[6..].as_chunks::<16>().0.iter().zip(1..=count) {
        let at = |i: usize| {
            let b = entry[i..i + 4].try_into().expect("4 バイト");
            u32::from_le_bytes(b) as usize
        };
        let (len, start) = (at(8), at(12));
        push_resource(&mut res, RT_ICON, id, &ico[start..start + len]);
        // ICO の一覧との違いは、最後がファイルの中の位置ではなく番号になること
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    push_resource(&mut res, RT_GROUP_ICON, 1, &group);
    res
}

/// `RESOURCEHEADER` と中身を足し、4 バイトの境目までそろえる。
fn push_resource(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    const HEADER_LEN: u32 = 32;
    // 0 番は、最初の空のリソースだけ
    let flags: u16 = if kind == 0 { 0 } else { 0x1010 };
    let len = u32::try_from(data.len()).expect("アイコンが大きすぎる");
    res.extend_from_slice(&len.to_le_bytes());
    res.extend_from_slice(&HEADER_LEN.to_le_bytes());
    for v in [0xffff, kind, 0xffff, id, 0, 0, flags, 0, 0, 0, 0, 0] {
        res.extend_from_slice(&v.to_le_bytes());
    }
    res.extend_from_slice(data);
    res.resize(res.len().next_multiple_of(4), 0);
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

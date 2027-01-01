//! CI の検査 (09 §4)。`cargo run -p xtask -- <検査>` で動かす。
//!
//! - `layers`: クレートの間の依存が 02 §4 の層の表に従っているか
//! - `platform-only`: windows-sys と crossterm を evo-platform の外で使っていないか (ADR-0035)
//! - `i18n-keys`: 日本語と英語の文言 ID が過不足なくそろっているか (ADR-0046)
//! - `crt-static <exe>`: 実行ファイルが VCRUNTIME などの C ランタイムの DLL に依存していないか (06 §7)
//! - `build-paths <exe>`: 実行ファイルに、組み立てた所のパスが残っていないか (06 §7、ADR-0113)

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let result = match args.first().map(String::as_str) {
        Some("layers") => layers(&root),
        Some("platform-only") => platform_only(&root),
        Some("i18n-keys") => i18n_keys(&root),
        Some("crt-static") => match args.get(1) {
            Some(path) => crt_static(Path::new(path)),
            None => Err(vec!["使い方: xtask crt-static <実行ファイル>".to_owned()]),
        },
        Some("build-paths") => match args.get(1) {
            Some(path) => build_paths(&root, Path::new(path)),
            None => Err(vec!["使い方: xtask build-paths <実行ファイル>".to_owned()]),
        },
        Some("all") => {
            let mut errors = Vec::new();
            for check in [layers, platform_only, i18n_keys] {
                if let Err(mut e) = check(&root) {
                    errors.append(&mut e);
                }
            }
            if errors.is_empty() {
                Ok(())
            } else {
                Err(errors)
            }
        }
        _ => Err(vec![
            "使い方: xtask <layers | platform-only | i18n-keys | crt-static <exe> | build-paths <exe> | all>"
                .to_owned(),
        ]),
    };
    match result {
        Ok(()) => {
            println!("ok");
            ExitCode::SUCCESS
        }
        Err(errors) => {
            for e in errors {
                eprintln!("error: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .expect("xtask はワークスペースの直下にある")
        .to_path_buf()
}

/// ワークスペースのクレート (名前と、Cargo.toml を読んだ表とフォルダ)。
struct Member {
    name: String,
    dir: PathBuf,
    manifest: toml::Table,
}

fn members(root: &Path) -> Result<Vec<Member>, Vec<String>> {
    let mut out = Vec::new();
    for group in ["crates", "bins"] {
        let Ok(entries) = fs::read_dir(root.join(group)) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        dirs.sort();
        for dir in dirs {
            let path = dir.join("Cargo.toml");
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let manifest: toml::Table = text
                .parse()
                .map_err(|e| vec![format!("{} を読めない: {e}", path.display())])?;
            let name = manifest
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
                .ok_or_else(|| vec![format!("{} に package.name がない", path.display())])?
                .to_owned();
            out.push(Member {
                name,
                dir,
                manifest,
            });
        }
    }
    Ok(out)
}

/// 依存の名前を集める。`kind` は "dependencies" など。target ごとの表も含める。
fn dependency_names(manifest: &toml::Table, kind: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut collect = |table: Option<&toml::Value>| {
        if let Some(t) = table.and_then(|t| t.as_table()) {
            for (key, value) in t {
                // `foo = { package = "bar" }` の形なら実際の名前は bar
                let real = value.get("package").and_then(|p| p.as_str()).unwrap_or(key);
                names.insert(real.to_owned());
            }
        }
    };
    collect(manifest.get(kind));
    if let Some(targets) = manifest.get("target").and_then(|t| t.as_table()) {
        for target in targets.values() {
            collect(target.get(kind));
        }
    }
    names
}

/// 02 §4.1 の層の表。依存してよい evo-* を並べる。
/// まだ切り出していないクレートは、§1.2 の置き場所に合わせて読み替える
/// (evo-layout は evo-text の中、evo-diff と evo-encoding は evo-core の中)。
fn allowed_layers() -> BTreeMap<&'static str, &'static [&'static str]> {
    const LAYER0_3: &[&str] = &[
        "evo-text",
        "evo-ui",
        "evo-platform",
        "evo-layout",
        "evo-diff",
        "evo-encoding",
        "evo-i18n",
        "evo-theme",
        "evo-front",
        "evo-core",
        "evo-workspace",
        "evo-syntax",
        "evo-lsp",
        "evo-vcs",
    ];
    BTreeMap::from([
        ("evo-text", &[][..]),
        ("evo-ui", &[][..]),
        ("evo-platform", &[][..]),
        ("evo-layout", &["evo-text"][..]),
        ("evo-diff", &["evo-text"][..]),
        ("evo-encoding", &["evo-text"][..]),
        ("evo-i18n", &["evo-ui"][..]),
        ("evo-theme", &["evo-ui"][..]),
        ("evo-front", &["evo-ui", "evo-i18n"][..]),
        (
            "evo-core",
            &[
                "evo-text",
                "evo-ui",
                "evo-layout",
                "evo-diff",
                "evo-encoding",
            ][..],
        ),
        (
            "evo-workspace",
            &[
                "evo-text",
                "evo-ui",
                "evo-platform",
                "evo-layout",
                "evo-diff",
                "evo-encoding",
                "evo-core",
            ][..],
        ),
        (
            "evo-syntax",
            &[
                "evo-text",
                "evo-ui",
                "evo-platform",
                "evo-layout",
                "evo-diff",
                "evo-encoding",
                "evo-core",
            ][..],
        ),
        (
            "evo-vcs",
            &[
                "evo-text",
                "evo-ui",
                "evo-platform",
                "evo-layout",
                "evo-diff",
                "evo-encoding",
                "evo-core",
            ][..],
        ),
        ("evo-lsp", &["evo-text", "evo-platform"][..]),
        ("evo-app", LAYER0_3),
        // 再公開だけ。拡張点を作るときに evo-diff と evo-vcs を足す (ADR-0116)。
        (
            "evo-api",
            &[
                "evo-app",
                "evo-ui",
                "evo-text",
                "evo-platform",
                "evo-layout",
                "evo-i18n",
                "evo-theme",
                "evo-front",
            ][..],
        ),
        // evo-layout を切り出すまでは evo-text の layout モジュールを使う (02 §1.2)。
        (
            "evo-tui",
            &[
                "evo-ui",
                "evo-layout",
                "evo-platform",
                "evo-i18n",
                "evo-theme",
                "evo-front",
                "evo-text",
            ][..],
        ),
        (
            "evo-testkit",
            &[
                "evo-text",
                "evo-ui",
                "evo-platform",
                "evo-layout",
                "evo-diff",
                "evo-encoding",
                "evo-i18n",
                "evo-theme",
                "evo-core",
                "evo-workspace",
                "evo-syntax",
                "evo-lsp",
                "evo-vcs",
                "evo-app",
            ][..],
        ),
        ("evoeditor", &["evo-app", "evo-tui", "evo-platform"][..]),
    ])
}

fn layers(root: &Path) -> Result<(), Vec<String>> {
    let members = members(root)?;
    let table = allowed_layers();
    let names: BTreeSet<&str> = members.iter().map(|m| m.name.as_str()).collect();
    let mut errors = Vec::new();
    for m in &members {
        let Some(allowed) = table.get(m.name.as_str()) else {
            errors.push(format!(
                "{} は層の表 (02 §4.1、xtask の allowed_layers) にない",
                m.name
            ));
            continue;
        };
        for dep in dependency_names(&m.manifest, "dependencies") {
            if !names.contains(dep.as_str()) && !dep.starts_with("evo-") {
                continue; // 外部のクレート
            }
            if dep == "evo-testkit" {
                errors.push(format!(
                    "{} が evo-testkit を [dependencies] で使っている ([dev-dependencies] だけにする)",
                    m.name
                ));
            } else if !allowed.contains(&dep.as_str()) {
                errors.push(format!(
                    "{} は {} に依存してはいけない (02 §4.1)",
                    m.name, dep
                ));
            }
        }
        for dep in dependency_names(&m.manifest, "dev-dependencies") {
            if !names.contains(dep.as_str()) && !dep.starts_with("evo-") {
                continue;
            }
            if dep != "evo-testkit" && !allowed.contains(&dep.as_str()) {
                errors.push(format!(
                    "{} の [dev-dependencies] に {} がある (evo-testkit のほかは層の表の範囲だけ。02 §4.3)",
                    m.name, dep
                ));
            }
        }
        for dep in dependency_names(&m.manifest, "build-dependencies") {
            if dep.starts_with("evo-") {
                errors.push(format!(
                    "{} の [build-dependencies] に {} がある",
                    m.name, dep
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

const PLATFORM_CRATES: &[&str] = &["windows-sys", "windows", "crossterm", "winapi"];

fn platform_only(root: &Path) -> Result<(), Vec<String>> {
    let members = members(root)?;
    let mut errors = Vec::new();
    for m in &members {
        if m.name == "evo-platform" {
            continue;
        }
        for kind in ["dependencies", "dev-dependencies", "build-dependencies"] {
            for dep in dependency_names(&m.manifest, kind) {
                if PLATFORM_CRATES.contains(&dep.as_str()) {
                    errors.push(format!(
                        "{} の [{kind}] に {dep} がある (evo-platform の中だけで使う。ADR-0035)",
                        m.name
                    ));
                }
            }
        }
        let mut files = Vec::new();
        rust_files(&m.dir, &mut files);
        for file in files {
            let Ok(text) = fs::read_to_string(&file) else {
                continue;
            };
            for (n, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                for krate in ["windows_sys", "crossterm", "winapi"] {
                    if code.contains(&format!("{krate}::"))
                        || code.contains(&format!("use {krate}"))
                    {
                        errors.push(format!(
                            "{}:{}: {krate} を evo-platform の外で使っている (ADR-0035)",
                            file.display(),
                            n + 1
                        ));
                    }
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `locales/<言語>/*.ftl` を探して、日本語と英語の文言 ID と引数がそろっていることと、コードが
/// 引数を渡し忘れていないことを確かめる (09 §4)。
fn i18n_keys(root: &Path) -> Result<(), Vec<String>> {
    let mut dirs = Vec::new();
    find_dirs_named(root, "locales", &mut dirs);
    let mut errors = Vec::new();
    let mut messages = BTreeMap::new();
    for locales in dirs {
        let ja = ftl_ids(&locales.join("ja"));
        let en = ftl_ids(&locales.join("en"));
        let (ja, en) = match (ja, en) {
            (Ok(ja), Ok(en)) => (ja, en),
            (Err(e), _) | (_, Err(e)) => {
                errors.push(e);
                continue;
            }
        };
        for id in ja.difference(&en) {
            errors.push(format!(
                "{}: {id} が ja にあって en にない",
                locales.display()
            ));
        }
        for id in en.difference(&ja) {
            errors.push(format!(
                "{}: {id} が en にあって ja にない",
                locales.display()
            ));
        }
        match (ftl_args(&locales.join("ja")), ftl_args(&locales.join("en"))) {
            (Ok(ja), Ok(en)) => {
                for (id, args) in &ja {
                    if let Some(other) = en.get(id)
                        && other != args
                    {
                        errors.push(format!(
                            "{}: {id} の引数が違う (ja: {args:?}、en: {other:?})",
                            locales.display()
                        ));
                    }
                }
                messages.extend(ja);
            }
            (Err(e), _) | (_, Err(e)) => errors.push(e),
        }
    }
    let mut files = Vec::new();
    for dir in ["crates", "bins"] {
        rust_files(&root.join(dir), &mut files);
    }
    for path in files {
        // 試験は、文言を途中まで作って比べることがある
        if path.components().any(|c| c.as_os_str() == "tests") {
            continue;
        }
        match fs::read_to_string(&path) {
            Ok(src) => {
                for (line, id, missing) in missing_args(&src, &messages) {
                    errors.push(format!(
                        "{}:{line}: {id} に引数 {missing:?} を渡していない",
                        path.display()
                    ));
                }
            }
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// 文言 ID ごとの、文の中で使う引数 (`$名前`)。
fn ftl_args(dir: &Path) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{} を読めない: {e}", dir.display()))?;
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "ftl") {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut current: Option<String> = None;
        for line in text.lines() {
            if line.starts_with(|c: char| c.is_ascii_alphabetic()) {
                let Some((id, _)) = line.split_once('=') else {
                    continue;
                };
                let id = id.trim().to_owned();
                out.entry(id.clone()).or_default();
                current = Some(id);
            } else if line.trim().is_empty() || line.starts_with('#') {
                current = None;
            }
            let Some(args) = current.as_ref().and_then(|id| out.get_mut(id)) else {
                continue;
            };
            for part in line.split('$').skip(1) {
                let end = part
                    .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
                    .unwrap_or(part.len());
                args.insert(part[..end].to_owned());
            }
        }
    }
    Ok(out)
}

/// 後から引数を足す書き方 (`let m = Message::new(..); .. m.arg(..)`) で、引数を探す行の数。
const LATE_ARG_LINES: usize = 40;

/// `Message::new("id")` に続く `.arg("名前", ..)` と、引数を取らない `info("id")` を見て、文言が
/// 使う引数の渡し忘れを探す (行、文言 ID、足りない引数)。ID を文字列でじかに書いた所だけを見る。
fn missing_args(
    src: &str,
    messages: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<(usize, String, Vec<String>)> {
    let mut out = Vec::new();
    for call in ["Message::new(", ".info("] {
        for (at, _) in src.match_indices(call) {
            let rest = src[at + call.len()..].trim_start();
            let Some((id, rest)) = rest.strip_prefix('"').and_then(|r| r.split_once('"')) else {
                continue;
            };
            let Some(want) = messages.get(id) else {
                continue;
            };
            let given: BTreeSet<&str> = if call == ".info(" {
                BTreeSet::new()
            } else {
                let near: usize = rest
                    .split_inclusive('\n')
                    .take(LATE_ARG_LINES)
                    .map(str::len)
                    .sum();
                rest[..near]
                    .split(".arg(")
                    .skip(1)
                    .filter_map(|a| a.trim_start().strip_prefix('"')?.split('"').next())
                    .collect()
            };
            let missing: Vec<String> = want
                .iter()
                .filter(|a| !given.contains(a.as_str()))
                .cloned()
                .collect();
            if !missing.is_empty() {
                let line = src[..at].matches('\n').count() + 1;
                out.push((line, id.to_owned(), missing));
            }
        }
    }
    out
}

fn find_dirs_named(dir: &Path, name: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if file_name.starts_with('.') || file_name == "target" {
            continue;
        }
        if file_name == name {
            out.push(path);
        } else {
            find_dirs_named(&path, name, out);
        }
    }
}

fn ftl_ids(dir: &Path) -> Result<BTreeSet<String>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{} を読めない: {e}", dir.display()))?;
    let mut ids = BTreeSet::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "ftl") {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        for line in text.lines() {
            // 行頭から始まる `id =` か `-term =` だけを数える (属性や続きの行は字下げされる)。
            let Some(first) = line.chars().next() else {
                continue;
            };
            if !(first.is_ascii_alphabetic() || first == '-') {
                continue;
            }
            if let Some((id, _)) = line.split_once('=') {
                ids.insert(format!("{file}:{}", id.trim()));
            }
        }
    }
    Ok(ids)
}

/// 組み立てた所のフォルダ (利用者のフォルダ、Cargo のフォルダ、リポジトリ) のパスが
/// 実行ファイルに残っていれば失敗にする。組み立てたのと同じ所で動かす。
fn build_paths(root: &Path, exe: &Path) -> Result<(), Vec<String>> {
    let bytes = fs::read(exe).map_err(|e| vec![format!("{} を読めない: {e}", exe.display())])?;
    let mut dirs = BTreeSet::from([root.to_string_lossy().into_owned()]);
    for name in ["HOME", "USERPROFILE", "CARGO_HOME", "RUSTUP_HOME"] {
        dirs.extend(std::env::var(name));
    }
    // `/` や `C:\` は、どの実行ファイルにもありうるので調べない。
    dirs.retain(|d| d.trim_end_matches(['/', '\\']).len() > 3);
    let list: Vec<&str> = dirs.iter().map(String::as_str).collect();
    println!("{} で探すパス: {}", exe.display(), list.join(", "));
    let errors: Vec<String> = dirs
        .iter()
        .flat_map(|dir| find_path(&bytes, dir))
        .map(|found| format!("組み立てた所のパスが残っている (06 §7): {found}"))
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// `dir` で始まる文字列を UTF-8 と UTF-16LE で探す。大文字と小文字、`/` と `\` は区別しない
/// (Windows の C のコンパイラは、`assert` の場所を UTF-16 で残す)。
fn find_path(bytes: &[u8], dir: &str) -> Vec<String> {
    let fold = |b: u8| match b {
        b'\\' => b'/',
        b => b.to_ascii_lowercase(),
    };
    let dir = dir.trim_end_matches(['/', '\\']);
    // `assert` の式の中に入ったパスは、区切りが2つ重なる (`C:\\Users`)。
    let doubled = dir.replace('/', "//").replace('\\', "\\\\");
    let utf8 = |s: &str| s.as_bytes().to_vec();
    let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let needles: [(Vec<u8>, usize); 4] = [
        (utf8(dir), 1),
        (utf8(&doubled), 1),
        (utf16(dir), 2),
        (utf16(&doubled), 2),
    ];
    let mut out = Vec::new();
    for (mut needle, step) in needles {
        needle.iter_mut().for_each(|b| *b = fold(*b));
        for (at, window) in bytes.windows(needle.len()).enumerate() {
            if fold(window[0]) == needle[0]
                && window.iter().zip(&needle).all(|(&a, &b)| fold(a) == b)
            {
                let text = bytes[at..].iter().step_by(step).take(200);
                let text = text.take_while(|b| (0x20..0x7f).contains(*b));
                out.push(text.map(|&b| char::from(b)).collect());
            }
        }
    }
    out
}

/// PE の取り込み表 (通常と遅延) を読み、C ランタイムの DLL があれば失敗にする。
fn crt_static(path: &Path) -> Result<(), Vec<String>> {
    let bytes = fs::read(path).map_err(|e| vec![format!("{} を読めない: {e}", path.display())])?;
    let dlls = pe_imports(&bytes).map_err(|e| vec![format!("{}: {e}", path.display())])?;
    let bad: Vec<&String> = dlls
        .iter()
        .filter(|d| {
            let d = d.to_ascii_lowercase();
            d.starts_with("vcruntime")
                || d.starts_with("msvcp")
                || d.starts_with("ucrtbase")
                || d.starts_with("api-ms-win-crt-")
        })
        .collect();
    println!("{} の取り込む DLL: {}", path.display(), dlls.join(", "));
    if bad.is_empty() {
        Ok(())
    } else {
        Err(bad
            .into_iter()
            .map(|d| {
                format!("C ランタイムの DLL {d} に依存している (+crt-static でビルドする。06 §7)")
            })
            .collect())
    }
}

fn read_u16(b: &[u8], at: usize) -> Result<u16, String> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| "PE が途中で切れている".to_owned())
}

fn read_u32(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "PE が途中で切れている".to_owned())
}

fn pe_imports(b: &[u8]) -> Result<Vec<String>, String> {
    if b.get(0..2) != Some(b"MZ") {
        return Err("MZ の印がない".to_owned());
    }
    let pe = read_u32(b, 0x3c)? as usize;
    if b.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err("PE の印がない".to_owned());
    }
    let coff = pe + 4;
    let sections = read_u16(b, coff + 2)? as usize;
    let opt_size = read_u16(b, coff + 16)? as usize;
    let opt = coff + 20;
    let magic = read_u16(b, opt)?;
    let dirs = match magic {
        0x20b => opt + 112,
        0x10b => opt + 96,
        _ => return Err(format!("知らない optional header の magic {magic:#x}")),
    };
    let section_table = opt + opt_size;
    let rva_to_offset = |rva: u32| -> Result<usize, String> {
        for i in 0..sections {
            let s = section_table + i * 40;
            let vsize = read_u32(b, s + 8)?;
            let vaddr = read_u32(b, s + 12)?;
            let raw_size = read_u32(b, s + 16)?;
            let raw = read_u32(b, s + 20)?;
            if rva >= vaddr && rva < vaddr + vsize.max(raw_size) {
                return Ok((rva - vaddr + raw) as usize);
            }
        }
        Err(format!("RVA {rva:#x} がどの区画にもない"))
    };
    let read_name = |rva: u32| -> Result<String, String> {
        let off = rva_to_offset(rva)?;
        let end = b[off..]
            .iter()
            .position(|&c| c == 0)
            .ok_or("名前が終わらない")?;
        Ok(String::from_utf8_lossy(&b[off..off + end]).into_owned())
    };
    let mut dlls = Vec::new();
    // 通常の取り込み (データディレクトリの1番。記述子は20バイトで、名前は +12)
    let import_rva = read_u32(b, dirs + 8)?;
    if import_rva != 0 {
        let mut d = rva_to_offset(import_rva)?;
        loop {
            let name_rva = read_u32(b, d + 12)?;
            if name_rva == 0 {
                break;
            }
            dlls.push(read_name(name_rva)?);
            d += 20;
        }
    }
    // 遅延の取り込み (13番。記述子は32バイトで、名前は +4)
    let delay_rva = read_u32(b, dirs + 13 * 8)?;
    if delay_rva != 0 {
        let mut d = rva_to_offset(delay_rva)?;
        loop {
            let name_rva = read_u32(b, d + 4)?;
            if name_rva == 0 {
                break;
            }
            dlls.push(read_name(name_rva)?);
            d += 32;
        }
    }
    Ok(dlls)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_paths_are_found_in_both_encodings() {
        let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let mut bytes = b"\0c:/users/me/a.rs\0".to_vec();
        bytes.extend(utf16("C:\\Users\\me\\b.c\0src\\c.c\0"));
        bytes.extend(utf16("L\"C:\\\\Users\\\\me\\\\d.c\0"));
        assert_eq!(
            find_path(&bytes, "C:\\Users\\me\\"),
            [
                "c:/users/me/a.rs",
                "C:\\Users\\me\\b.c",
                "C:\\\\Users\\\\me\\\\d.c"
            ]
        );
        assert!(find_path(&bytes, "C:\\Users\\you").is_empty());
    }

    #[test]
    fn finds_missing_message_args() {
        let messages: BTreeMap<String, BTreeSet<String>> =
            [("plain", vec![]), ("failed", vec!["path", "reason"])]
                .into_iter()
                .map(|(id, a)| (id.to_owned(), a.into_iter().map(str::to_owned).collect()))
                .collect();
        let find = |src: &str| missing_args(src, &messages);
        assert!(find(r#"m(Message::new("failed").arg("path", p).arg("reason", r))"#).is_empty());
        assert!(
            find("Message::new(\n  \"failed\",\n)\n.arg(\"path\", p)\n.arg(\"reason\", r)")
                .is_empty()
        );
        // 後から足す
        assert!(
            find(
                r#"let m = Message::new("failed").arg("path", p);
            self.show(m.arg("reason", r));"#
            )
            .is_empty()
        );
        assert!(find(r#"self.info("plain"); Message::new(id)"#).is_empty());
        assert_eq!(
            find("\nMessage::new(\"failed\").arg(\"path\", p)"),
            [(2, "failed".to_owned(), vec!["reason".to_owned()])]
        );
        assert_eq!(find(r#"self.info("failed")"#).len(), 1);
    }
}

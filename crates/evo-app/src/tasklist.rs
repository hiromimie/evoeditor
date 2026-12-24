//! 動かせるタスクを集める (v0.6.16。04 §12.1、ADR-0096)。
//!
//! ファイルを読むだけで、何も動かさない。

use std::path::{Path, PathBuf};

use evo_core::sanitize::sanitize;
use evo_core::tasks::TaskItem;
use evo_platform::FileSystem;
use evo_ui::Message;
use toml::{Table, Value as Toml};

/// 設定のファイルの名前。
const TASKS_FILE: &str = "tasks.toml";
/// 1つの設定のファイルの大きさと、項目の数の上限。
const FILE_MAX: usize = 64 << 10;
const ITEMS_MAX: usize = 200;
/// 見つけるためのファイルの大きさの上限。
const FOUND_FILE_MAX: usize = 1 << 20;
/// `Makefile` から出すターゲットの数。
const TARGETS_MAX: usize = 30;

/// フォルダの設定、利用者の設定、見つけたものの順に集める。知らせは、読めなかったもの。
pub(crate) fn list(
    fs: &dyn FileSystem,
    root: &Path,
    config: &Path,
) -> (Vec<TaskItem>, Vec<Message>) {
    let (mut items, mut warnings) = (Vec::new(), Vec::new());
    let own = root.join(evo_core::WORKSPACE_DIR).join(TASKS_FILE);
    from_settings(fs, &own, root, true, &mut items, &mut warnings);
    let user = config.join(TASKS_FILE);
    from_settings(fs, &user, root, false, &mut items, &mut warnings);
    found(fs, root, &mut items);
    (items, warnings)
}

/// 小さなテキストのファイルを読む。ないか、読めなければ `None`。
fn read(fs: &dyn FileSystem, path: &Path, max: usize) -> Option<String> {
    let bytes = evo_platform::read_file(fs, path, max).ok()??;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

/// `tasks.toml` を読む。`inside` なら、`cwd` は `root` の外を指せない。
fn from_settings(
    fs: &dyn FileSystem,
    path: &Path,
    root: &Path,
    inside: bool,
    items: &mut Vec<TaskItem>,
    warnings: &mut Vec<Message>,
) {
    if !fs.exists(path) {
        return;
    }
    let file = sanitize(&path.to_string_lossy());
    let mut bad = |id: &str, what: String| {
        warnings.push(
            Message::new(id)
                .arg("file", file.clone())
                .arg("reason", sanitize(&what)),
        );
    };
    let Some(src) = read(fs, path, FILE_MAX) else {
        bad("config-parse-error", format!("> {} KB", FILE_MAX >> 10));
        return;
    };
    let table: Table = match src.parse() {
        Ok(t) => t,
        Err(e) => {
            bad("config-parse-error", e.to_string());
            return;
        }
    };
    let list = match table.get("task") {
        Some(Toml::Array(a)) => a.as_slice(),
        Some(_) => {
            bad("notice-task-bad-item", "task".to_owned());
            return;
        }
        None => &[],
    };
    if list.len() > ITEMS_MAX {
        bad("notice-task-bad-item", format!("> {ITEMS_MAX}"));
    }
    for (i, t) in list.iter().take(ITEMS_MAX).enumerate() {
        match item(t, root, inside) {
            Ok((name, command, dir)) => items.push(TaskItem {
                name,
                command,
                dir,
                source: TASKS_FILE.to_owned(),
            }),
            Err(key) => bad("notice-task-bad-item", format!("{}: {key}", i + 1)),
        }
    }
}

/// 1つの項目。読めなければ、だめなキーの名前。
fn item(t: &Toml, root: &Path, inside: bool) -> Result<(String, String, PathBuf), &'static str> {
    let text = |key: &'static str| match t.get(key) {
        None => Ok(None),
        Some(Toml::String(s)) if !s.contains(['\n', '\r', '\0']) => Ok(Some(s.trim().to_owned())),
        Some(_) => Err(key),
    };
    let need = |key| text(key)?.filter(|s| !s.is_empty()).ok_or(key);
    let (name, command) = (need("name")?, need("command")?);
    let dir = match text("cwd")?.filter(|s| !s.is_empty()) {
        Some(d) => evo_core::paths::from_input(&d, Some(root)),
        None => root.to_path_buf(),
    };
    if inside && !evo_core::paths::within(&dir, root) {
        return Err("cwd");
    }
    Ok((name, command, dir))
}

/// フォルダの直下のファイルから見つける。
fn found(fs: &dyn FileSystem, root: &Path, items: &mut Vec<TaskItem>) {
    let has = |name: &str| fs.metadata(&root.join(name)).is_ok_and(|m| !m.is_dir);
    let text = |name: &str| read(fs, &root.join(name), FOUND_FILE_MAX);
    let mut add = |source: &str, commands: &[String]| {
        items.extend(commands.iter().map(|c| TaskItem {
            name: c.clone(),
            command: c.clone(),
            dir: root.to_path_buf(),
            source: source.to_owned(),
        }));
    };
    let each = |head: &str, tails: &[&str]| -> Vec<String> {
        tails.iter().map(|t| format!("{head} {t}")).collect()
    };
    if has("Cargo.toml") {
        let list = ["build", "test", "check", "clippy", "run"];
        add("Cargo.toml", &each("cargo", &list));
    }
    if let Some(src) = text("package.json") {
        let tool = if has("pnpm-lock.yaml") {
            "pnpm run"
        } else if has("yarn.lock") {
            "yarn run"
        } else {
            "npm run"
        };
        add("package.json", &scripts(&src, tool));
    }
    if has("go.mod") {
        add(
            "go.mod",
            &each("go", &["build ./...", "test ./...", "vet ./..."]),
        );
    }
    // 名前だけでは作業フォルダから探さないので、`.\` か `./` を付ける
    let wrapper = |win: &str, other: &str, plain: &str| {
        let (name, head) = if cfg!(windows) {
            (win, ".\\")
        } else {
            (other, "./")
        };
        if has(name) {
            format!("{head}{name}")
        } else {
            plain.to_owned()
        }
    };
    if has("pom.xml") {
        let mvn = wrapper("mvnw.cmd", "mvnw", "mvn");
        add("pom.xml", &each(&mvn, &["compile", "test", "package"]));
    }
    if let Some(name) = ["build.gradle", "build.gradle.kts"]
        .into_iter()
        .find(|n| has(n))
    {
        let gradle = wrapper("gradlew.bat", "gradlew", "gradle");
        add(name, &each(&gradle, &["build", "test"]));
    }
    if let Some(name) = dotnet(fs, root) {
        add(&name, &each("dotnet", &["build", "test"]));
    }
    if let Some(src) = text("composer.json") {
        add("composer.json", &scripts(&src, "composer run"));
    }
    if let Some(name) = ["pyproject.toml", "pytest.ini", "setup.py"]
        .into_iter()
        .find(|n| has(n))
    {
        let python = if cfg!(windows) { "python" } else { "python3" };
        add(name, &[format!("{python} -m pytest")]);
    }
    if let Some((name, src)) = ["Makefile", "makefile", "GNUmakefile"]
        .into_iter()
        .find_map(|n| Some((n, text(n)?)))
    {
        let mut list = vec!["make".to_owned()];
        list.extend(targets(&src).iter().map(|t| format!("make {t}")));
        add(name, &list);
    }
}

/// そのままシェルに渡してよい名前か。
fn safe_name(s: &str) -> bool {
    let ok = |c: char| c.is_ascii_alphanumeric() || "_-:./".contains(c);
    !s.is_empty() && !s.starts_with('-') && s.chars().all(ok)
}

/// `scripts` の名前ごとのコマンド (名前の順)。
fn scripts(src: &str, tool: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(src) else {
        return Vec::new();
    };
    let Some(map) = v.get("scripts").and_then(|s| s.as_object()) else {
        return Vec::new();
    };
    map.keys()
        .filter(|k| safe_name(k))
        .take(ITEMS_MAX)
        .map(|k| format!("{tool} {k}"))
        .collect()
}

/// 直下の `*.sln` か `*.csproj` の名前。
fn dotnet(fs: &dyn FileSystem, root: &Path) -> Option<String> {
    let mut names: Vec<String> = fs
        .list_dir(root)
        .ok()?
        .into_iter()
        .map(|e| e.name)
        .collect();
    names.sort();
    ["sln", "slnx", "csproj"].iter().find_map(|ext| {
        names
            .iter()
            .find(|n| Path::new(n).extension().is_some_and(|e| e == *ext))
            .cloned()
    })
}

/// `Makefile` の、決まった名前のターゲット (書いてある順)。
fn targets(src: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in src.lines() {
        // `名前: ...`。`名前 := 値` は変数、`.PHONY` などは make への指示
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim_end();
        let plain = safe_name(name) && !name.starts_with('.') && !name.contains([':', '/']);
        if plain
            && !rest.starts_with('=')
            && !rest.starts_with(":=")
            && !out.iter().any(|t| t == name)
        {
            out.push(name.to_owned());
            if out.len() >= TARGETS_MAX {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_testkit::FakeFs;

    fn base(name: &str) -> PathBuf {
        PathBuf::from(if cfg!(windows) { "C:\\w" } else { "/w" }).join(name)
    }

    fn fs() -> FakeFs {
        let fs = FakeFs::new();
        for d in ["", "sub", ".evoeditor", "config"] {
            fs.mkdir(base(d));
        }
        fs
    }

    fn names(fs: &FakeFs) -> Vec<String> {
        let (items, _) = list(fs, &base(""), &base("config"));
        items.into_iter().map(|t| t.command).collect()
    }

    #[test]
    fn settings_come_before_found_ones() {
        let fs = fs();
        fs.put(
            base(".evoeditor/tasks.toml"),
            "[[task]]\nname = \"試験\"\ncommand = \"make test\"\ncwd = \"sub\"\n".as_bytes(),
        );
        fs.put(
            base("config/tasks.toml"),
            b"[[task]]\nname = \"mine\"\ncommand = \"x\"\n",
        );
        fs.put(base("Cargo.toml"), b"");
        let (items, warnings) = list(&fs, &base(""), &base("config"));
        assert_eq!(warnings, []);
        assert_eq!(items[0].name, "試験");
        assert_eq!(items[0].dir, base("sub"));
        assert_eq!((items[1].name.as_str(), &items[1].dir), ("mine", &base("")));
        assert_eq!(items[2].command, "cargo build");
        assert_eq!(items[2].source, "Cargo.toml");
    }

    /// だめな項目は知らせて、ほかの項目は使う。
    #[test]
    fn bad_items_are_reported() {
        let fs = fs();
        let src = "[[task]]\nname = \"a\"\n\
                   [[task]]\nname = \"b\"\ncommand = \"b\"\ncwd = \"../other\"\n\
                   [[task]]\nname = \"c\"\ncommand = \"c\"\n";
        fs.put(base(".evoeditor/tasks.toml"), src.as_bytes());
        let (items, warnings) = list(&fs, &base(""), &base("config"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "c");
        let ids: Vec<&str> = warnings.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["notice-task-bad-item"; 2]);
        fs.put(base(".evoeditor/tasks.toml"), b"[[task]");
        let (items, warnings) = list(&fs, &base(""), &base("config"));
        assert!(items.is_empty());
        assert_eq!(warnings[0].id, "config-parse-error");
    }

    #[test]
    fn scripts_and_targets_are_found() {
        let fs = fs();
        fs.put(
            base("package.json"),
            br#"{"scripts": {"test": "x", "build": "y", "bad;name": "z"}}"#,
        );
        let found = names(&fs);
        assert!(found.contains(&"npm run build".to_owned()), "{found:?}");
        assert!(found.contains(&"npm run test".to_owned()), "{found:?}");
        assert!(!found.iter().any(|c| c.contains(';')), "{found:?}");
        fs.put(base("pnpm-lock.yaml"), b"");
        assert!(names(&fs).contains(&"pnpm run test".to_owned()));
        let fs = self::fs();
        fs.put(
            base("Makefile"),
            b"X := 1\n.PHONY: all\nall: a.o\n\tcc\ntest:\n\t./t\n%.o: %.c\n",
        );
        let found = names(&fs);
        assert!(found.contains(&"make all".to_owned()), "{found:?}");
        assert!(found.contains(&"make test".to_owned()), "{found:?}");
        assert!(
            !found.iter().any(|c| c.contains(['%', '.', 'X'])),
            "{found:?}"
        );
    }
}

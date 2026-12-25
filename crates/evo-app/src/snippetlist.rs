//! 利用者の定型文 (`snippets.toml`) を読む (v0.6.17。04 §2.7、ADR-0097)。

use std::path::Path;
use std::sync::Arc;

use evo_core::sanitize::sanitize;
use evo_core::settings::Settings;
use evo_core::snippet::Snippet;
use evo_core::{SNIPPETS_FILE, language};
use evo_platform::FileSystem;
use evo_ui::Message;
use toml::{Table, Value as Toml};

/// 1つのファイルの大きさと、項目の数の上限。
const FILE_MAX: usize = 256 << 10;
const ITEMS_MAX: usize = 500;

/// `dir` の `snippets.toml` を読み、前に読んだものの前に足す。同じ `prefix` と言語のものは、
/// 後から読んだ方 (フォルダのもの) だけを残す。
pub(crate) fn add(
    fs: &dyn FileSystem,
    dir: &Path,
    settings: &mut Settings,
    warnings: &mut Vec<Message>,
) {
    let path = dir.join(SNIPPETS_FILE);
    if !fs.exists(&path) {
        return;
    }
    let mut bad = |id: &str, reason: String| {
        warnings.push(
            Message::new(id)
                .arg("file", sanitize(&path.to_string_lossy()))
                .arg("reason", sanitize(&reason)),
        );
    };
    let Ok(Some(bytes)) = evo_platform::read_file(fs, &path, FILE_MAX) else {
        bad("config-parse-error", format!("> {} KB", FILE_MAX >> 10));
        return;
    };
    let src = String::from_utf8_lossy(&bytes);
    let table: Table = match src.strip_prefix('\u{feff}').unwrap_or(&src).parse() {
        Ok(t) => t,
        Err(e) => {
            bad("config-parse-error", e.to_string());
            return;
        }
    };
    let list = match table.get("snippet") {
        Some(Toml::Array(a)) => a.as_slice(),
        Some(_) => {
            bad("notice-snippet-bad-item", "snippet".to_owned());
            return;
        }
        None => &[],
    };
    if list.len() > ITEMS_MAX {
        bad("notice-snippet-bad-item", format!("> {ITEMS_MAX}"));
    }
    let mut found: Vec<Snippet> = Vec::new();
    for (i, t) in list.iter().take(ITEMS_MAX).enumerate() {
        match item(t) {
            Ok(s) => found.push(s),
            Err(key) => bad("notice-snippet-bad-item", format!("{}: {key}", i + 1)),
        }
    }
    let keep = settings.snippets.iter().filter(|old| {
        !found
            .iter()
            .any(|s| s.prefix == old.prefix && s.languages == old.languages)
    });
    let keep: Vec<Snippet> = keep.cloned().collect();
    found.extend(keep);
    settings.snippets = Arc::new(found);
}

/// 1つの項目。読めなければ、だめなキーの名前。
fn item(t: &Toml) -> Result<Snippet, &'static str> {
    let one_line = |key: &'static str| match t.get(key) {
        None => Ok(String::new()),
        Some(Toml::String(s)) if !s.contains(['\n', '\r', '\0']) => Ok(s.trim().to_owned()),
        Some(_) => Err(key),
    };
    let strings = |v: &Toml| -> Option<Vec<String>> {
        let list = v.as_array()?.iter();
        list.map(|x| x.as_str().map(str::to_owned)).collect()
    };
    let prefix = one_line("prefix")?;
    if prefix.is_empty() {
        return Err("prefix");
    }
    let mut languages = match t.get("language") {
        None => Vec::new(),
        Some(Toml::String(s)) => vec![s.clone()],
        Some(v) => strings(v).ok_or("language")?,
    };
    if languages.iter().any(|l| language::by_id(l).is_none()) {
        return Err("language");
    }
    languages.sort();
    languages.dedup();
    let body = match t.get("body") {
        Some(Toml::String(s)) => s.replace("\r\n", "\n"),
        Some(v) => strings(v).ok_or("body")?.join("\n"),
        None => return Err("body"),
    };
    let body = body.strip_suffix('\n').unwrap_or(&body).to_owned();
    if body.is_empty() || body.contains('\0') {
        return Err("body");
    }
    Ok(Snippet {
        prefix,
        name: one_line("name")?,
        languages,
        body,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use evo_testkit::FakeFs;

    use super::*;

    fn dir(name: &str) -> PathBuf {
        PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" }).join(name)
    }

    #[test]
    fn items_are_read_and_bad_ones_are_skipped() {
        let fs = FakeFs::new();
        fs.mkdir(dir("c"));
        let src = r#"
[[snippet]]
prefix = "fn"
name = "関数"
language = "rust"
body = """
fn $1() {
	$0
}
"""
[[snippet]]
prefix = "inc"
language = ["cpp", "c"]
body = ["a", "b"]
[[snippet]]
body = "no prefix"
[[snippet]]
prefix = "x"
language = "nope"
body = "x"
[[snippet]]
prefix = "y"
body = 1
"#;
        fs.put(dir("c").join(SNIPPETS_FILE), src.as_bytes());
        let mut s = Settings::default();
        let mut w = Vec::new();
        add(&fs, &dir("c"), &mut s, &mut w);
        assert_eq!(s.snippets.len(), 2);
        assert_eq!(s.snippets[0].body, "fn $1() {\n\t$0\n}");
        assert_eq!(s.snippets[0].name, "関数");
        assert_eq!(s.snippets[1].languages, ["c", "cpp"]);
        assert_eq!(s.snippets[1].body, "a\nb");
        assert!(s.snippets[1].fits(Some("cpp")) && !s.snippets[1].fits(None));
        let reasons: Vec<String> = w.iter().map(|m| format!("{:?}", m.args[1].1)).collect();
        assert_eq!(reasons.len(), 3, "{reasons:?}");
        for (r, want) in reasons.iter().zip(["3: prefix", "4: language", "5: body"]) {
            assert!(r.contains(want), "{r}");
        }
        // 書き方の誤りは、前に読んだものを残して知らせる
        fs.put(dir("c").join(SNIPPETS_FILE), b"[[snippet]\n");
        w.clear();
        add(&fs, &dir("c"), &mut s, &mut w);
        assert_eq!((s.snippets.len(), w.len()), (2, 1));
    }

    #[test]
    fn the_folder_wins_for_the_same_prefix_and_language() {
        let fs = FakeFs::new();
        fs.mkdir(dir("c"));
        fs.mkdir(dir("w"));
        let one = |lang: &str, body: &str| {
            format!("[[snippet]]\nprefix = \"a\"\n{lang}body = \"{body}\"\n")
        };
        let user = one("", "user") + &one("language = \"go\"\n", "go");
        fs.put(dir("c").join(SNIPPETS_FILE), user.as_bytes());
        fs.put(dir("w").join(SNIPPETS_FILE), one("", "folder").as_bytes());
        let mut s = Settings::default();
        for d in ["c", "w"] {
            add(&fs, &dir(d), &mut s, &mut Vec::new());
        }
        let bodies: Vec<&str> = s.snippets.iter().map(|x| x.body.as_str()).collect();
        assert_eq!(bodies, ["folder", "go"]);
    }
}

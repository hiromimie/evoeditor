//! `config.toml` と `keymap.toml` の読み込み (06 §6.4、05 §3.5、ADR-0048)。
//!
//! 知らないキーは警告して無視する (`pro.*` は警告しない)。値の形が不正なキーは警告して
//! 既定の値を使い、設定ファイルは書き換えない。

use std::path::Path;

use evo_core::commands::UserBinding;
use evo_core::settings::{AmbiguousWidth, Settings, UiLanguage, parse_size};
use evo_platform::FileSystem;
use evo_text::Eol;
use evo_ui::{Message, Value};
use toml::{Table, Value as Toml};

use crate::util::write_atomic;

/// 設定ファイルの名前。
pub const CONFIG_FILE: &str = "config.toml";
/// キー割り当てのファイルの名前。
pub const KEYMAP_FILE: &str = "keymap.toml";

/// 初回に書く雛形。値はすべてコメントにして、既定のままにする。
pub const CONFIG_TEMPLATE: &str = r#"# evoeditor の設定 (再起動で反映)。行の先頭の # を外すと有効になる。
# evoeditor settings (applied on restart). Remove the leading # to enable a line.
version = 1

[editor]
# eol_default = "crlf"      # "crlf" | "lf" | "cr"
# tab_width = 4
# insert_spaces = false

[display]
# ambiguous_width = "narrow"  # "narrow" | "wide"
# show_bidi_controls = true
# show_zero_width = true
# wrap = false              # 折り返すか (Alt+Z でビューごとに切り替え) / wrap long lines (toggle per view with Alt+Z)
# kinsoku = true
# show_whitespace = false

[files]
# auto_reload = true        # 外部で変わったら読み直す (未保存の変更がないとき) / reload files changed outside (when unmodified)

[undo]
# max_entries = 10000
# max_bytes = "64MB"

[swap]
# delay_ms = 2000
# exclude = [".env", ".env.*", "*.pem", "*.key", "*.p12", "*.pfx", "*.kdbx", "id_rsa", "id_ed25519", "*.gpg"]
# expire_days = 30
# large_interval_s = 30

[cache]
# layout_screens = 4
# regex_bytes = "8MB"

[ui]
# language = "auto"          # "auto" | "ja" | "en"
"#;

fn warn_unknown(key: &str) -> Message {
    Message::new("config-unknown-key").arg("key", key)
}

fn warn_bad(key: &str) -> Message {
    Message::new("config-bad-value").arg("key", key)
}

fn int(v: &Toml) -> Option<i64> {
    v.as_integer()
}

fn size(v: &Toml) -> Option<u64> {
    match v {
        Toml::Integer(i) if *i >= 0 => Some(*i as u64),
        Toml::String(s) => parse_size(s),
        _ => None,
    }
}

/// `config.toml` の中身を読む。
pub fn parse_config(src: &str) -> (Settings, Vec<Message>) {
    let mut s = Settings::default();
    let mut warnings = Vec::new();
    let table: Table = match src.parse() {
        Ok(t) => t,
        Err(e) => {
            warnings.push(
                Message::new("config-parse-error")
                    .arg("file", CONFIG_FILE)
                    .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
            );
            return (s, warnings);
        }
    };
    for (k, v) in &table {
        match (k.as_str(), v) {
            ("version", v) => match int(v) {
                Some(n) => s.version = n,
                None => warnings.push(warn_bad("version")),
            },
            ("pro", _) => {}
            (section, Toml::Table(t)) => {
                for (k2, v2) in t {
                    let full = format!("{section}.{k2}");
                    if !apply(&mut s, &full, v2, &mut warnings) {
                        warnings.push(warn_unknown(&full));
                    }
                }
            }
            (k, _) => warnings.push(warn_unknown(k)),
        }
    }
    (s, warnings)
}

/// 1つのキーを当てる。知らないキーなら偽。
fn apply(s: &mut Settings, key: &str, v: &Toml, w: &mut Vec<Message>) -> bool {
    let mut bad = false;
    match key {
        "editor.eol_default" => match v.as_str().map(str::to_ascii_lowercase).as_deref() {
            Some("crlf") => s.eol_default = Eol::CrLf,
            Some("lf") => s.eol_default = Eol::Lf,
            Some("cr") => s.eol_default = Eol::Cr,
            _ => bad = true,
        },
        "editor.tab_width" => match int(v) {
            Some(n @ 1..=16) => s.tab_width = n as u32,
            _ => bad = true,
        },
        "editor.insert_spaces" => match v.as_bool() {
            Some(b) => s.insert_spaces = b,
            None => bad = true,
        },
        "display.ambiguous_width" => match v.as_str() {
            Some("narrow") => s.ambiguous_width = AmbiguousWidth::Narrow,
            Some("wide") => s.ambiguous_width = AmbiguousWidth::Wide,
            _ => bad = true,
        },
        "display.show_bidi_controls" => match v.as_bool() {
            Some(b) => s.show_bidi_controls = b,
            None => bad = true,
        },
        "display.show_zero_width" => match v.as_bool() {
            Some(b) => s.show_zero_width = b,
            None => bad = true,
        },
        "display.wrap" => match v.as_bool() {
            Some(b) => s.wrap = b,
            None => bad = true,
        },
        "display.kinsoku" => match v.as_bool() {
            Some(b) => s.kinsoku = b,
            None => bad = true,
        },
        "display.show_whitespace" => match v.as_bool() {
            Some(b) => s.show_whitespace = b,
            None => bad = true,
        },
        "files.auto_reload" => match v.as_bool() {
            Some(b) => s.auto_reload = b,
            None => bad = true,
        },
        "undo.max_entries" => match int(v) {
            Some(n) if n >= 1 => s.undo_max_entries = n as usize,
            _ => bad = true,
        },
        "undo.max_bytes" => match size(v) {
            Some(n) if n > 0 => s.undo_max_bytes = n,
            _ => bad = true,
        },
        "swap.delay_ms" => match int(v) {
            Some(n) if n >= 100 => s.swap_delay_ms = n as u64,
            _ => bad = true,
        },
        "swap.exclude" => match v.as_array() {
            Some(a) if a.iter().all(|x| x.is_str()) => {
                s.swap_exclude = a
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect();
            }
            _ => bad = true,
        },
        "swap.expire_days" => match int(v) {
            Some(n) if n >= 1 => s.swap_expire_days = n as u64,
            _ => bad = true,
        },
        "swap.large_interval_s" => match int(v) {
            Some(n) if n >= 1 => s.swap_large_interval_s = n as u64,
            _ => bad = true,
        },
        "cache.layout_screens" => match int(v) {
            Some(n @ 1..=64) => s.cache_layout_screens = n as u32,
            _ => bad = true,
        },
        "cache.regex_bytes" => match size(v) {
            Some(n) if n >= 1024 => s.cache_regex_bytes = n,
            _ => bad = true,
        },
        "ui.language" => match v.as_str() {
            Some("auto") => s.ui_language = UiLanguage::Auto,
            Some("ja") => s.ui_language = UiLanguage::Ja,
            Some("en") => s.ui_language = UiLanguage::En,
            _ => bad = true,
        },
        _ => return false,
    }
    if bad {
        w.push(warn_bad(key));
    }
    true
}

/// TOML の値を境界の値へ写す。
pub fn to_value(v: &Toml) -> Value {
    match v {
        Toml::String(s) => Value::String(s.clone()),
        Toml::Integer(i) => Value::Int(*i),
        Toml::Float(f) => Value::Float(*f),
        Toml::Boolean(b) => Value::Bool(*b),
        Toml::Datetime(d) => Value::String(d.to_string()),
        Toml::Array(a) => Value::Array(a.iter().map(to_value).collect()),
        Toml::Table(t) => Value::Object(t.iter().map(|(k, v)| (k.clone(), to_value(v))).collect()),
    }
}

/// `keymap.toml` の中身を読む。
pub fn parse_keymap(src: &str) -> (Vec<UserBinding>, Vec<Message>) {
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    let table: Table = match src.parse() {
        Ok(t) => t,
        Err(e) => {
            warnings.push(
                Message::new("config-parse-error")
                    .arg("file", KEYMAP_FILE)
                    .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
            );
            return (out, warnings);
        }
    };
    for (k, v) in &table {
        if k != "bind" {
            warnings.push(warn_unknown(k));
            continue;
        }
        let Some(arr) = v.as_array() else {
            warnings.push(warn_bad("bind"));
            continue;
        };
        for b in arr {
            let Some(t) = b.as_table() else {
                warnings.push(warn_bad("bind"));
                continue;
            };
            let (Some(key), Some(command)) = (
                t.get("key").and_then(Toml::as_str),
                t.get("command").and_then(Toml::as_str),
            ) else {
                warnings.push(warn_bad("bind"));
                continue;
            };
            out.push(UserBinding {
                key: key.to_owned(),
                command: command.to_owned(),
                when: t.get("when").and_then(Toml::as_str).map(str::to_owned),
                args: t.get("args").map(to_value).unwrap_or(Value::Null),
            });
        }
    }
    (out, warnings)
}

/// 設定の場所から読む。なければ雛形を書く (書けなくても続ける)。
pub fn load_from(
    fs: &dyn FileSystem,
    dir: &Path,
    writable: bool,
) -> (Settings, Vec<UserBinding>, Vec<Message>) {
    let read = |name: &str| -> Option<String> {
        let path = dir.join(name);
        let mut h = fs.open_read(&path).ok()?;
        let mut bytes = Vec::new();
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let n = h.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..n]);
        }
        let s = String::from_utf8_lossy(&bytes).into_owned();
        Some(s.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(s))
    };
    let mut warnings = Vec::new();
    if !writable {
        // 書き込めない場所では、読める設定だけで動き、保存しない。ほかの場所へは切り替えない (06 §6.1)
        warnings.push(Message::new("config-not-writable").arg("path", dir.display().to_string()));
    }
    let settings = match read(CONFIG_FILE) {
        Some(src) => {
            let (s, w) = parse_config(&src);
            warnings.extend(w);
            s
        }
        None => {
            if writable && !fs.exists(&dir.join(CONFIG_FILE)) {
                let _ = write_atomic(
                    fs,
                    &dir.join(CONFIG_FILE),
                    CONFIG_TEMPLATE.as_bytes(),
                    false,
                );
            }
            Settings::default()
        }
    };
    let binds = match read(KEYMAP_FILE) {
        Some(src) => {
            let (b, w) = parse_keymap(&src);
            warnings.extend(w);
            b
        }
        None => Vec::new(),
    };
    (settings, binds, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_is_default() {
        let (s, w) = parse_config(CONFIG_TEMPLATE);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn values_and_warnings() {
        let src = r#"
version = 1
unknown = 1
[editor]
tab_width = 8
eol_default = "lf"
insert_spaces = "yes"
[undo]
max_bytes = "1MB"
[pro]
anything = true
[ui]
language = "ja"
nope = 1
"#;
        let (s, w) = parse_config(src);
        assert_eq!(s.tab_width, 8);
        assert_eq!(s.eol_default, Eol::Lf);
        assert!(!s.insert_spaces);
        assert_eq!(s.undo_max_bytes, 1024 * 1024);
        assert_eq!(s.ui_language, UiLanguage::Ja);
        let ids: Vec<_> = w
            .iter()
            .map(|m| match &m.args[0].1 {
                evo_ui::MessageArg::Str(s) => s.clone(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(ids, ["editor.insert_spaces", "ui.nope", "unknown"]);
    }

    #[test]
    fn broken_file_gives_defaults() {
        let (s, w) = parse_config("[editor\n");
        assert_eq!(s, Settings::default());
        assert_eq!(w[0].id, "config-parse-error");
    }

    #[test]
    fn keymap() {
        let src = r#"
[[bind]]
key = "ctrl+shift+e"
command = "file.reopen_with_encoding"
args = { encoding = "shift_jis" }

[[bind]]
key = "ctrl+y"
command = ""
when = "editor"
"#;
        let (b, w) = parse_keymap(src);
        assert!(w.is_empty());
        assert_eq!(b.len(), 2);
        assert_eq!(
            b[0].args.get("encoding").and_then(Value::as_str),
            Some("shift_jis")
        );
        assert_eq!(b[1].command, "");
        assert_eq!(b[1].when.as_deref(), Some("editor"));
    }
}

//! 設定の項目の一覧と、1項目の変更 (06 §6.5.1、ADR-0118)。設定の画面を作る側が使う。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use evo_core::settings::Settings;
use evo_core::themes::BUILTIN_THEMES;
use evo_platform::FileSystem;
use evo_ui::{Message, Value};
use toml::{Table, Value as Toml};

use crate::App;
use crate::config::{self, CONFIG_FILE, Form, KEYS, KeyDef, Place};
use crate::rewrite;

/// 項目が受ける値の形。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingKind {
    /// 真偽
    Flag,
    /// 決まった文字列から選ぶ
    Choice(Vec<String>),
    /// 整数
    Number {
        /// 下限
        min: i64,
        /// 上限。なければ `None`
        max: Option<i64>,
    },
    /// 大きさ (`"64MB"` の形の文字列)
    Size {
        /// 下限 (バイト)
        min: u64,
    },
    /// 文字列
    Text,
    /// 文字列の列
    List,
}

/// 変えたものが、いつから効くか (06 §6.5)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingStart {
    /// すぐ
    Now,
    /// 次に開く文書から
    NextDocument,
    /// 次の起動から
    Restart,
}

/// 設定の項目1つ。値は、設定ファイルに書く形。
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SettingItem {
    /// キー (`editor.tab_width` など)
    pub key: &'static str,
    /// 受ける値の形
    pub kind: SettingKind,
    /// いつから効くか
    pub start: SettingStart,
    /// 既定の値
    pub default: Value,
    /// 利用者の設定での値。書いていなければ既定
    pub value: Value,
    /// 利用者の設定に書いてあるか
    pub written: bool,
    /// 開いているフォルダの設定が勝っていれば、その値
    pub folder: Option<Value>,
}

/// 設定の今の様子。
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct SettingsState {
    /// 項目 (06 §6.4 の表のうち、`version` と言語ごとのものを除く)
    pub items: Vec<SettingItem>,
    /// 利用者の設定の `pro` の中身 (解釈しない。06 §6.4)
    pub pro: BTreeMap<String, Value>,
    /// 利用者の設定のファイル
    pub file: PathBuf,
    /// 開いているフォルダの設定のファイル。なければ `None`
    pub folder_file: Option<PathBuf>,
    /// 今は書き換えられないわけ (書き方の誤り、タブで編集中)
    pub problem: Option<Message>,
}

fn start(key: &str) -> SettingStart {
    match key {
        "ui.language" | "git.path" | "syntax.enabled" => SettingStart::Restart,
        "undo.max_entries" | "undo.max_bytes" => SettingStart::NextDocument,
        _ => SettingStart::Now,
    }
}

fn kind(d: &KeyDef, themes: &[String]) -> SettingKind {
    match &d.rule.form {
        Form::Flag => SettingKind::Flag,
        Form::Choice(names) => SettingKind::Choice(names.iter().map(|s| (*s).to_owned()).collect()),
        Form::Theme => {
            let builtin = BUILTIN_THEMES.iter().map(|s| (*s).to_owned());
            let own = (themes.iter()).filter(|n| !BUILTIN_THEMES.contains(&n.as_str()));
            SettingKind::Choice(builtin.chain(own.cloned()).collect())
        }
        Form::Number(min, max) => SettingKind::Number {
            min: *min,
            max: *max,
        },
        Form::Size(min) => SettingKind::Size { min: *min },
        Form::Text => SettingKind::Text,
        Form::List => SettingKind::List,
    }
}

/// 一覧を作る。`root` は開いているフォルダと、信頼しているか。
fn state(fs: &dyn FileSystem, dir: &Path, root: Option<(&Path, bool)>) -> SettingsState {
    let file = dir.join(CONFIG_FILE);
    let mut problem = None;
    let mut read = |path: &Path| -> Table {
        let src = config::read_text(fs, path).unwrap_or_default();
        src.parse().unwrap_or_else(|e: toml::de::Error| {
            problem.get_or_insert(
                Message::new("config-parse-error")
                    .arg("file", path.display().to_string())
                    .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
            );
            Table::new()
        })
    };
    let user = read(&file);
    let folder_file = root
        .map(|(r, _)| config::workspace_config_path(r))
        .filter(|p| fs.exists(p));
    let folder = folder_file.as_deref().map(&mut read).unwrap_or_default();
    let trusted = root.is_some_and(|(_, t)| t);
    let themes = config::user_themes(fs, dir);
    let default = Settings::default();
    // 形の正しい値だけを、設定に書く形にそろえて返す
    let valid = |d: &KeyDef, t: &Table| {
        let v = written(d, t)?;
        let mut s = default.clone();
        (d.rule.set)(&mut s, v).then(|| (d.rule.get)(&s))
    };
    let items = KEYS.iter().map(|d| {
        let here = match d.place {
            Place::Workspace => true,
            Place::Trusted => trusted,
            _ => false,
        };
        let usual = (d.rule.get)(&default);
        SettingItem {
            key: d.key,
            kind: kind(d, &themes),
            start: start(d.key),
            value: valid(d, &user).unwrap_or_else(|| usual.clone()),
            default: usual,
            written: written(d, &user).is_some(),
            folder: here.then(|| valid(d, &folder)).flatten(),
        }
    });
    let pro = match user.get("pro").map(config::to_value) {
        Some(Value::Object(t)) => t,
        _ => BTreeMap::new(),
    };
    SettingsState {
        items: items.collect(),
        pro,
        file,
        folder_file,
        problem,
    }
}

fn written<'a>(d: &KeyDef, t: &'a Table) -> Option<&'a Toml> {
    let path: Vec<&str> = d.key.split('.').collect();
    rewrite::get(t, &path)
}

/// 境界の値を TOML の値へ写す。書けない値なら `None`。
fn to_toml(v: &Value) -> Option<Toml> {
    Some(match v {
        Value::Bool(b) => Toml::Boolean(*b),
        Value::Int(n) => Toml::Integer(*n),
        Value::Float(n) => Toml::Float(*n),
        Value::String(s) => Toml::String(s.clone()),
        Value::Array(a) => Toml::Array(a.iter().map(to_toml).collect::<Option<_>>()?),
        _ => return None,
    })
}

impl App {
    /// 開いているフォルダと、信頼しているか。
    pub(crate) fn root(&self) -> Option<(PathBuf, bool)> {
        self.core.workspace_root().map(|r| {
            let trusted = config::is_trusted(self.core.trust_list(), &r);
            (r, trusted)
        })
    }

    /// タブで開いて、保存していない変更があれば、そのわけ。
    fn being_edited(&self) -> Option<Message> {
        let file = self.dirs.config.join(CONFIG_FILE);
        self.core
            .has_unsaved_file(&file)
            .then(|| Message::new("setting-unsaved").arg("file", file.display().to_string()))
    }

    /// 設定の項目の一覧。呼ぶたびに、設定のファイルを読む。
    pub fn settings_state(&self) -> SettingsState {
        let root = self.root();
        let root = root.as_ref().map(|(p, t)| (p.as_path(), *t));
        let mut s = state(self.fs.as_ref(), &self.dirs.config, root);
        s.problem = self.being_edited().or(s.problem);
        s
    }

    /// 利用者の設定のファイルの1項目だけを書き換えて、読み直す。`None` なら、消して既定に戻す。
    /// `pro.` で始まるキーは、値を確かめずに書く。
    ///
    /// 書けなければ、わけを返す。そのときファイルは変わらない。
    pub fn change_setting(&mut self, key: &str, value: Option<&Value>) -> Result<(), Message> {
        let bad = || Message::new("config-bad-value").arg("key", key);
        let value = value.map(|v| to_toml(v).ok_or_else(bad)).transpose()?;
        match config::key_def(key) {
            Some(d) => {
                let mut s = Settings::default();
                if value.as_ref().is_some_and(|v| !(d.rule.set)(&mut s, v)) {
                    return Err(bad());
                }
            }
            None if key.starts_with("pro.") => {}
            None => return Err(Message::new("config-unknown-key").arg("key", key)),
        }
        if let Some(m) = self.being_edited() {
            return Err(m);
        }
        let (fs, dir) = (self.fs.as_ref(), &self.dirs.config);
        config::write_key(fs, dir, self.product.name, key, value.as_ref()).map_err(|reason| {
            Message::new("setting-not-saved")
                .arg("key", key)
                .arg("file", dir.join(CONFIG_FILE).display().to_string())
                .arg("reason", reason)
        })?;
        self.reload_settings(true);
        Ok(())
    }

    /// 配色を、設定を変えずに見せる (選んでいる間の試し見)。`None` なら設定のものに戻す。
    pub fn preview_theme(&mut self, name: Option<&str>) {
        let name = name.unwrap_or(&self.core.settings().theme).to_owned();
        if let Some(h) = self.on_theme.as_mut() {
            // 読めない所の警告は、決めて設定を読み直したときに出る
            let _ = h(&name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{parse_config, template_values};
    use evo_testkit::FakeFs;

    const DIR: &str = "C:/cfg";
    const ROOT: &str = "C:/w";

    fn item<'a>(s: &'a SettingsState, key: &str) -> &'a SettingItem {
        s.items.iter().find(|i| i.key == key).unwrap()
    }

    /// 既定の値は、そのまま設定に書ける。雛形の注釈の値とも同じ。
    #[test]
    fn defaults_can_be_written_back() {
        let s = state(&FakeFs::new(), Path::new(DIR), None);
        assert_eq!(s.items.len(), KEYS.len());
        let mut src = String::new();
        for i in &s.items {
            assert_eq!(i.value, i.default, "{}", i.key);
            assert!(!i.written && i.folder.is_none());
            src = rewrite::put(&src, i.key, &to_toml(&i.default).unwrap()).unwrap();
            let listed = match (&i.kind, &i.default) {
                (SettingKind::Choice(c), Value::String(v)) => c.contains(v),
                (SettingKind::Number { min, max }, Value::Int(n)) => {
                    n >= min && max.is_none_or(|m| *n <= m)
                }
                (SettingKind::Flag, Value::Bool(_))
                | (SettingKind::Size { .. } | SettingKind::Text, Value::String(_))
                | (SettingKind::List, Value::Array(_)) => true,
                _ => false,
            };
            assert!(listed, "{}: {:?}", i.key, i.kind);
        }
        assert_eq!(parse_config(&src), (Settings::default(), Vec::new()));
        // 雛形の注釈を外すと、既定と同じになる (改行だけは OS で違う)
        let (mut t, w) = parse_config(&template_values());
        assert!(w.is_empty(), "{w:?}");
        t.eol_default = Settings::default().eol_default;
        assert_eq!(t, Settings::default());
    }

    /// 選ぶものは全部、数は両端が、設定として読める。
    #[test]
    fn every_listed_value_is_accepted() {
        let s = state(&FakeFs::new(), Path::new(DIR), None);
        for i in &s.items {
            let d = config::key_def(i.key).unwrap();
            let ok = |v: Toml| (d.rule.set)(&mut Settings::default(), &v);
            match &i.kind {
                SettingKind::Choice(c) => {
                    for v in c {
                        let mut s = Settings::default();
                        assert!((d.rule.set)(&mut s, &Toml::String(v.clone())));
                        assert_eq!((d.rule.get)(&s), Value::String(v.clone()), "{}", i.key);
                    }
                    assert!(!ok(Toml::String("?".into())), "{}", i.key);
                }
                SettingKind::Number { min, max } => {
                    assert!(ok(Toml::Integer(*min)) && !ok(Toml::Integer(min - 1)));
                    assert!(max.is_none_or(|m| ok(Toml::Integer(m))), "{}", i.key);
                }
                SettingKind::Size { min } => {
                    assert!(ok(Toml::String(format!("{min}B"))), "{}", i.key);
                }
                _ => {}
            }
        }
    }

    #[test]
    fn levels_are_told_apart() {
        let fs = FakeFs::new();
        let (dir, root) = (Path::new(DIR), Path::new(ROOT));
        fs.put(
            dir.join(CONFIG_FILE),
            b"[editor]\ntab_width = 2\nauto_close = 3\n[undo]\nmax_bytes = 2048\n[pro.gui]\nfont = \"x\"\n",
        );
        fs.put(
            config::workspace_config_path(root),
            b"[editor]\ntab_width = 8\n[lsp]\nauto_completion = false\n[tree]\nwidth = 50\n",
        );
        let s = state(&fs, dir, Some((root, false)));
        let tab = item(&s, "editor.tab_width");
        assert_eq!((&tab.value, &tab.default), (&Value::Int(2), &Value::Int(4)));
        assert_eq!((tab.written, &tab.folder), (true, &Some(Value::Int(8))));
        // 形の正しくない値は、既定に見せる。書いてあることは分かる
        let close = item(&s, "editor.auto_close");
        assert_eq!((&close.value, close.written), (&Value::Bool(true), true));
        assert_eq!(item(&s, "undo.max_bytes").value, Value::from("2KB"));
        // 信頼していないフォルダのものと、フォルダに書けないものは使われていない
        assert_eq!(item(&s, "lsp.auto_completion").folder, None);
        assert_eq!(item(&s, "tree.width").folder, None);
        let s = state(&fs, dir, Some((root, true)));
        let lsp = item(&s, "lsp.auto_completion");
        assert_eq!(
            (lsp.written, &lsp.folder),
            (false, &Some(Value::Bool(false)))
        );
        assert!(s.pro.contains_key("gui") && s.problem.is_none());
        assert_eq!(s.folder_file, Some(config::workspace_config_path(root)));
        // 書き方の誤り
        fs.put(dir.join(CONFIG_FILE), b"[editor\n");
        let s = state(&fs, dir, None);
        assert_eq!(s.problem.unwrap().id, "config-parse-error");
    }
}

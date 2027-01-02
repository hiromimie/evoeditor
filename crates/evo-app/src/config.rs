//! `config.toml` と `keymap.toml` の読み込み (06 §6.4、05 §3.5、ADR-0048)。
//!
//! 知らないキーは警告して無視する (`pro.*` は警告せず、値を [`Settings::pro`] に入れる)。
//! 値の形が不正なキーは警告して既定の値を使い、設定ファイルは書き換えない。

use std::path::Path;

use evo_core::commands::UserBinding;
use evo_core::settings::{AmbiguousWidth, LanguageSettings, Settings, UiLanguage, parse_size};
use evo_core::themes::BUILTIN_THEMES;
use evo_platform::FileSystem;
use evo_text::Eol;
use evo_ui::{Message, Value};
use toml::{Table, Value as Toml};

use crate::snippetlist;
use crate::util::write_atomic;

/// 設定ファイルの名前。
pub const CONFIG_FILE: &str = "config.toml";
/// キー割り当てのファイルの名前。
pub const KEYMAP_FILE: &str = "keymap.toml";

/// 最初の起動で書く `keymap.toml` の雛形 (説明だけで、割り当ては書かない。ADR-0078)。
/// `{product}` には製品の名前を入れる ([`keymap_template`])。
const KEYMAP_TEMPLATE: &str = r#"# {product} のキーの割り当て ({product} の中で保存すると反映)。既定の割り当てに重ねる。
# Key bindings for {product} (applied when saved in {product}). These are layered over the defaults.
#
# 今効いているキーの一覧は、Ctrl+K K (ヘルプの「キーの割り当てを書き出す」) か、
# 端末から {product} --keys で出せる。そこから行を写して直す。
# To see the bindings in effect, press Ctrl+K K ("Export Key Bindings" in Help)
# or run {product} --keys, then copy lines from there.
#
# key     = キー。"ctrl+s"、"alt+shift+f"、"f5" など。2つ続けて押すキーは空白で区切る ("ctrl+k g")
#           Key. "ctrl+s", "alt+shift+f", "f5". Separate a two-key sequence with a space ("ctrl+k g")
# command = コマンドの ID。"" にすると、そのキーの既定の割り当てを外す
#           Command ID. "" removes the default binding of that key
# when    = 効く場所 (省くと "editor"): editor, input, confirm, menu, palette, diff, tree,
#           results, changes, commit, completion, hover, branches, stashes, commit_view, conflict
# os      = 使う OS (省くとすべて): "windows", "linux", "macos" か、その配列
#           OS to use it on (all if omitted): "windows", "linux", "macos", or an array of them
# args    = コマンドの引数 (なくてよい) / command arguments (optional)
#
# 例 / Examples:
#
# [[bind]]
# key = "ctrl+t"
# command = "tab.next"
#
# [[bind]]
# key = "ctrl+k e"
# command = "file.reopen_with_encoding"
# args = { encoding = "shift_jis" }
#
# [[bind]]
# key = "ctrl+shift+z"
# command = ""
# os = "linux"
"#;

/// 初回に書く `config.toml` の雛形。値はすべてコメントにして、既定のままにする。
/// `{product}` には製品の名前を入れる ([`config_template`])。
const CONFIG_TEMPLATE: &str = r#"# {product} の設定 ({product} の中で保存すると反映)。行の先頭の # を外すと有効になる。
# {product} settings (applied when saved in {product}). Remove the leading # to enable a line.
version = 1

[editor]
# eol_default = "crlf"      # "crlf" | "lf" | "cr" (既定は Windows が crlf、ほかは lf / default: crlf on Windows, lf elsewhere)
# tab_width = 4
# insert_spaces = false
# auto_indent = true        # 改行で字下げを引き継ぐ / keep the indentation on a new line
# detect_indent = true      # ファイルの中身から字下げを決める / detect the indentation from the file
# editorconfig = true       # .editorconfig の字下げを読む / read the indentation from .editorconfig
# trim_trailing_whitespace = false  # 保存で行末の空白を消す / remove trailing spaces on save
# insert_final_newline = false      # 保存で最後に改行を足す / end the file with a newline on save
# auto_close = true         # 括弧と引用符の閉じる側も入れる / insert the closing bracket or quote too
# format_on_save = false    # 保存のときに言語サーバーで整形する / format with the language server on save

[display]
# ambiguous_width = "narrow"  # "narrow" | "wide"
# show_bidi_controls = true
# show_zero_width = true
# wrap = false              # 折り返すか (Ctrl+K Z でビューごとに切り替え) / wrap long lines (toggle per view with Ctrl+K Z)
# kinsoku = true
# wrap_indent = true        # 折り返しの続きの行を字下げにそろえる / indent continued lines like the first one
# show_whitespace = false
# show_unencodable = true   # 保存の文字コードで表せない文字に印を付ける / mark characters the save encoding cannot represent
# current_line = true       # カーソルのある行を薄く示す / tint the line with the cursor
# match_brackets = true     # 対応する括弧を示す / show the matching bracket
# highlight_word = true     # カーソルのある名前と同じ名前を示す / tint other uses of the name at the cursor
# theme = "default"         # 配色 (Ctrl+K Y で見ながら選べる) / color theme (pick with a live preview: Ctrl+K Y)

[diff]
# ignore_whitespace = false # 差分で空白の違いを無視して開く / open diffs ignoring whitespace changes

[table]
# auto = true               # .csv と .tsv を表で見せる (Ctrl+K Shift+V で切り替え) / show .csv and .tsv as a table (toggle: Ctrl+K Shift+V)
# max_column_width = 40     # 表の列の幅の上限 (8〜200) / widest table column (8-200)

[syntax]
# enabled = true            # 構文の色付け / syntax highlighting

[tree]
# width = 30                # ファイルツリーの幅 / file tree width
# exclude = [".git"]
# show_ignored = true       # .gitignore に当たるものも薄く出す / show git-ignored files dimmed
# show_hidden = true        # 隠しファイルも出す / show hidden files (dotfiles, hidden attribute)
# sort = "name"             # 並べ方 name・kind・modified・size (逆は -desc) / sort order (append -desc to reverse)

[files]
# auto_reload = true        # 外部で変わったら読み直す (未保存の変更がないとき) / reload files changed outside (when unmodified)

[session]
# restore = true            # ファイルを渡さずに起動したとき、前回のタブを戻す / restore the last tabs when started without files
# recent_files = 50         # 残しておく最近のファイルの数 (0 で残さない) / recent files to remember (0: none)

[undo]
# max_entries = 10000
# max_bytes = "64MB"

[history]
# enabled = true            # 保存の前のファイルを PC ごとの場所に残す / keep the file before each save in a local history
# max_versions = 20         # 1ファイルの版の数 / versions per file
# max_total = "200MB"       # 全体の大きさ / total size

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

[git]
# path = ""                 # git の場所 (空なら PATH から探す) / path to git (empty: search PATH)
# pull_divergent = "ask"     # pull で分かれたとき: "ask"、"merge"、"rebase" / when pull diverges
# blame_width = 28          # blame の欄の桁数 (8〜80) / width of the blame column (8-80)
# fetch_prune = false       # fetch で remote から消えたブランチを片付ける / prune deleted remote branches on fetch

[update]
# check_on_start = false    # 起動のときに更新を確かめる (1日に1回まで) / check for updates on start (once a day)

[completion]
# words = true              # 言語サーバーがない文書で、文書の中の単語を候補に出す / words in open files when there is no language server
# snippets = true           # スニペットを候補に出す / offer snippets

# 言語ごとの設定。書けるのは editor.eol_default、editor.tab_width、editor.insert_spaces、
# editor.auto_indent、editor.detect_indent、editor.trim_trailing_whitespace、editor.insert_final_newline、
# editor.auto_close、editor.format_on_save、
# display.wrap、display.kinsoku、display.wrap_indent、display.show_whitespace だけ。
# Per-language settings (only the keys above).
# [language.rust]
# editor.insert_spaces = true
# [language.markdown]
# display.wrap = true
"#;

/// 最初の起動で書く `config.toml`。説明の中の名前は `product`。
pub fn config_template(product: &str) -> String {
    CONFIG_TEMPLATE.replace("{product}", product)
}

/// 最初の起動で書く `keymap.toml`。説明の中の名前は `product`。
pub fn keymap_template(product: &str) -> String {
    KEYMAP_TEMPLATE.replace("{product}", product)
}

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
    parse_onto(Settings::default(), src, CONFIG_FILE, Scope::User)
}

/// 設定のどの段を読むか (06 §6.5)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// ユーザーの設定 (すべてのキー)
    User,
    /// ワークスペースの設定。`true` なら信頼している
    Workspace(bool),
}

/// キーを書ける場所 (06 §6.4、§6.5。ADR-0072)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// ユーザーの設定と、信頼していないワークスペースの設定にも書ける (`editor`、`display`)
    Workspace,
    /// ワークスペースの設定には、信頼したときだけ書ける (外部のコマンドを動かす節。NFR-302)
    Trusted,
    /// ユーザーの設定にだけ書ける。ワークスペースでは節ごと受けない
    User,
    /// ユーザーの設定にだけ書ける。信頼が要る節の中でも、ワークスペースでは受けない (外部の
    /// コマンドを指す。リポジトリから動かさせない。v0.5。ADR-0068、ADR-0069)
    UserOnly,
}

/// 設定の1つのキー (06 §6.4。ADR-0072)。読み方、書ける場所、言語ごとの表に書けるかを
/// ここだけで決める。
struct KeyDef {
    key: &'static str,
    place: Place,
    /// `[language.<名前>]` に書けるか (06 §6.5)
    per_language: bool,
    /// 値を読んで当てる。値の形が不正なら偽 (既定の値のまま)
    set: fn(&mut Settings, &Toml) -> bool,
}

/// 真偽のキー。
macro_rules! flag {
    ($f:ident) => {
        |s: &mut Settings, v: &Toml| v.as_bool().map(|b| s.$f = b).is_some()
    };
}

/// 整数のキー。`$ok` は受ける値の範囲。
macro_rules! number {
    ($f:ident, $ty:ty, $ok:pat) => {
        |s: &mut Settings, v: &Toml| match int(v) {
            Some(n @ $ok) => {
                s.$f = n as $ty;
                true
            }
            _ => false,
        }
    };
}

/// 大きさのキー (`"64MB"` か整数)。`$ok` は受けるバイト数の範囲。
macro_rules! bytes {
    ($f:ident, $ok:pat) => {
        |s: &mut Settings, v: &Toml| match size(v) {
            Some(n @ $ok) => {
                s.$f = n;
                true
            }
            _ => false,
        }
    };
}

/// 文字列の列のキー。
macro_rules! strings {
    ($f:ident) => {
        |s: &mut Settings, v: &Toml| match v.as_array() {
            Some(a) if a.iter().all(|x| x.is_str()) => {
                s.$f = a
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect();
                true
            }
            _ => false,
        }
    };
}

const fn def(
    key: &'static str,
    place: Place,
    per_language: bool,
    set: fn(&mut Settings, &Toml) -> bool,
) -> KeyDef {
    KeyDef {
        key,
        place,
        per_language,
        set,
    }
}

/// 設定のキーの表 (06 §6.4)。`[lsp.<言語>]` の中は [`LSP_KEYS`]。
const KEYS: &[KeyDef] = &[
    def("editor.eol_default", Place::Workspace, true, |s, v| {
        match v.as_str().map(str::to_ascii_lowercase).as_deref() {
            Some("crlf") => s.eol_default = Eol::CrLf,
            Some("lf") => s.eol_default = Eol::Lf,
            Some("cr") => s.eol_default = Eol::Cr,
            _ => return false,
        }
        true
    }),
    def(
        "editor.tab_width",
        Place::Workspace,
        true,
        number!(tab_width, u32, 1..=16),
    ),
    def(
        "editor.insert_spaces",
        Place::Workspace,
        true,
        flag!(insert_spaces),
    ),
    def(
        "editor.auto_indent",
        Place::Workspace,
        true,
        flag!(auto_indent),
    ),
    def(
        "editor.detect_indent",
        Place::Workspace,
        true,
        flag!(detect_indent),
    ),
    def(
        "editor.editorconfig",
        Place::Workspace,
        false,
        flag!(editorconfig),
    ),
    def(
        "editor.trim_trailing_whitespace",
        Place::Workspace,
        true,
        flag!(trim_trailing_whitespace),
    ),
    def(
        "editor.insert_final_newline",
        Place::Workspace,
        true,
        flag!(insert_final_newline),
    ),
    def(
        "editor.auto_close",
        Place::Workspace,
        true,
        flag!(auto_close),
    ),
    def(
        "editor.format_on_save",
        Place::Workspace,
        true,
        flag!(format_on_save),
    ),
    def(
        "display.current_line",
        Place::Workspace,
        false,
        flag!(current_line),
    ),
    def(
        "display.match_brackets",
        Place::Workspace,
        false,
        flag!(match_brackets),
    ),
    def(
        "display.highlight_word",
        Place::Workspace,
        false,
        flag!(highlight_word),
    ),
    def(
        "session.recent_files",
        Place::User,
        false,
        number!(session_recent_files, usize, 0..=500),
    ),
    def(
        "display.ambiguous_width",
        Place::Workspace,
        false,
        |s, v| {
            match v.as_str() {
                Some("narrow") => s.ambiguous_width = AmbiguousWidth::Narrow,
                Some("wide") => s.ambiguous_width = AmbiguousWidth::Wide,
                _ => return false,
            }
            true
        },
    ),
    def(
        "display.show_bidi_controls",
        Place::Workspace,
        false,
        flag!(show_bidi_controls),
    ),
    def(
        "display.show_zero_width",
        Place::Workspace,
        false,
        flag!(show_zero_width),
    ),
    def("display.wrap", Place::Workspace, true, flag!(wrap)),
    def("display.kinsoku", Place::Workspace, true, flag!(kinsoku)),
    def(
        "display.wrap_indent",
        Place::Workspace,
        true,
        flag!(wrap_indent),
    ),
    def(
        "display.show_whitespace",
        Place::Workspace,
        true,
        flag!(show_whitespace),
    ),
    def(
        "display.show_unencodable",
        Place::Workspace,
        false,
        flag!(show_unencodable),
    ),
    def(
        "diff.ignore_whitespace",
        Place::Workspace,
        false,
        flag!(diff_ignore_whitespace),
    ),
    def("table.auto", Place::Workspace, false, flag!(table_auto)),
    def(
        "table.max_column_width",
        Place::Workspace,
        false,
        number!(table_max_column_width, u32, 8..=200),
    ),
    def("display.theme", Place::Workspace, false, |s, v| {
        match v.as_str() {
            Some(name) if is_theme_name(name) => {
                s.theme = name.to_owned();
                true
            }
            _ => false,
        }
    }),
    def("files.auto_reload", Place::User, false, flag!(auto_reload)),
    def(
        "session.restore",
        Place::User,
        false,
        flag!(session_restore),
    ),
    def(
        "history.enabled",
        Place::User,
        false,
        flag!(history_enabled),
    ),
    def(
        "history.max_versions",
        Place::User,
        false,
        |s, v| match int(v) {
            Some(n @ 1..) => {
                s.history_max_versions = n.min(1000) as u32;
                true
            }
            _ => false,
        },
    ),
    def(
        "history.max_total",
        Place::User,
        false,
        bytes!(history_max_total, 1..),
    ),
    def(
        "undo.max_entries",
        Place::User,
        false,
        number!(undo_max_entries, usize, 1..),
    ),
    def(
        "undo.max_bytes",
        Place::User,
        false,
        bytes!(undo_max_bytes, 1..),
    ),
    def(
        "swap.delay_ms",
        Place::User,
        false,
        number!(swap_delay_ms, u64, 100..),
    ),
    def("swap.exclude", Place::User, false, strings!(swap_exclude)),
    def(
        "swap.expire_days",
        Place::User,
        false,
        number!(swap_expire_days, u64, 1..),
    ),
    def(
        "swap.large_interval_s",
        Place::User,
        false,
        number!(swap_large_interval_s, u64, 1..),
    ),
    def(
        "cache.layout_screens",
        Place::User,
        false,
        number!(cache_layout_screens, u32, 1..=64),
    ),
    def(
        "cache.regex_bytes",
        Place::User,
        false,
        bytes!(cache_regex_bytes, 1024..),
    ),
    def("syntax.enabled", Place::User, false, flag!(syntax_enabled)),
    def(
        "tree.width",
        Place::User,
        false,
        number!(tree_width, u32, 10..=200),
    ),
    def(
        "tree.show_ignored",
        Place::User,
        false,
        flag!(tree_show_ignored),
    ),
    def(
        "tree.show_hidden",
        Place::User,
        false,
        flag!(tree_show_hidden),
    ),
    def("tree.exclude", Place::User, false, strings!(tree_exclude)),
    def("tree.sort", Place::User, false, |s, v| match v.as_str() {
        Some(m) if evo_core::settings::valid_tree_sort(m) => {
            s.tree_sort = m.to_owned();
            true
        }
        _ => false,
    }),
    def("git.path", Place::UserOnly, false, |s, v| {
        v.as_str().map(|p| s.git_path = p.to_string()).is_some()
    }),
    def("git.pull_divergent", Place::User, false, |s, v| {
        match v.as_str() {
            Some(m @ ("ask" | "merge" | "rebase")) => {
                s.git_pull_divergent = m.to_owned();
                true
            }
            _ => false,
        }
    }),
    def(
        "git.blame_width",
        Place::User,
        false,
        number!(git_blame_width, u32, 8..=80),
    ),
    def(
        "git.fetch_prune",
        Place::User,
        false,
        flag!(git_fetch_prune),
    ),
    def(
        "lsp.auto_completion",
        Place::Trusted,
        false,
        flag!(lsp_auto_completion),
    ),
    def(
        "lsp.signature_help",
        Place::Trusted,
        false,
        flag!(lsp_signature_help),
    ),
    def(
        "completion.words",
        Place::Workspace,
        false,
        flag!(completion_words),
    ),
    def(
        "completion.snippets",
        Place::Workspace,
        false,
        flag!(completion_snippets),
    ),
    def(
        "update.check_on_start",
        Place::UserOnly,
        false,
        flag!(update_check_on_start),
    ),
    def("ui.language", Place::User, false, |s, v| {
        match v.as_str() {
            Some("auto") => s.ui_language = UiLanguage::Auto,
            Some("ja") => s.ui_language = UiLanguage::Ja,
            Some("en") => s.ui_language = UiLanguage::En,
            _ => return false,
        }
        true
    }),
];

/// `[lsp.<言語>]` の中のキーと、書ける場所 (04 §11.1)。
const LSP_KEYS: &[(&str, Place)] = &[
    ("command", Place::UserOnly),
    ("args", Place::UserOnly),
    ("enabled", Place::UserOnly),
    ("initialization_options", Place::Trusted),
];

fn key_def(key: &str) -> Option<&'static KeyDef> {
    KEYS.iter().find(|d| d.key == key)
}

/// 外部のコマンドを動かす節。ワークスペースの設定では、信頼したときだけ読む (NFR-302)。
const COMMAND_SECTIONS: &[&str] = &["lsp", "git"];

/// 節 (`editor` など) をワークスペースの設定に書ける場所 (06 §6.5)。
fn section_place(section: &str) -> Place {
    if KEYS
        .iter()
        .any(|d| d.place == Place::Workspace && d.key.split('.').next() == Some(section))
    {
        Place::Workspace
    } else if COMMAND_SECTIONS.contains(&section) {
        Place::Trusted
    } else {
        Place::User
    }
}

/// `key` がユーザーの設定にだけ書けるキーか。
fn user_only(key: &str) -> bool {
    if let Some(d) = key_def(key) {
        return d.place == Place::UserOnly;
    }
    let parts: Vec<&str> = key.split('.').collect();
    match parts[..] {
        ["lsp", _, k] => LSP_KEYS
            .iter()
            .any(|(name, p)| *name == k && *p == Place::UserOnly),
        // 更新の節は、知らないキーも外から変えさせない
        ["update", _] => true,
        _ => false,
    }
}

/// 設定を `base` に重ねる。
fn parse_onto(mut s: Settings, src: &str, file: &str, scope: Scope) -> (Settings, Vec<Message>) {
    let mut warnings = Vec::new();
    let table: Table = match src.parse() {
        Ok(t) => t,
        Err(e) => {
            warnings.push(
                Message::new("config-parse-error")
                    .arg("file", file)
                    .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
            );
            return (s, warnings);
        }
    };
    for (k, v) in &table {
        let place = section_place(k);
        if let Scope::Workspace(trusted) = scope
            && !matches!(k.as_str(), "version" | "pro" | "language")
            && place != Place::Workspace
            && !(trusted && place == Place::Trusted)
        {
            if place == Place::Trusted && !trusted {
                warnings.push(Message::new("config-workspace-untrusted").arg("key", k.as_str()));
            } else {
                warnings.push(Message::new("config-workspace-key").arg("key", k.as_str()));
            }
            continue;
        }
        match (k.as_str(), v) {
            ("version", v) => match int(v) {
                Some(n) if scope == Scope::User => s.version = n,
                Some(_) => {}
                None => warnings.push(warn_bad("version")),
            },
            // 有償版のキー。解釈せずに渡す。フォルダの設定のものは渡さない (ADR-0109)
            ("pro", v) => {
                if scope == Scope::User
                    && let Value::Object(t) = to_value(v)
                {
                    s.pro = t;
                }
            }
            ("language", Toml::Table(langs)) => {
                for (name, v) in langs {
                    let key = format!("language.{name}");
                    if evo_core::language::by_id(name).is_none() {
                        warnings.push(warn_unknown(&key));
                        continue;
                    }
                    let Some(t) = v.as_table() else {
                        warnings.push(warn_bad(&key));
                        continue;
                    };
                    let l = parse_language(&key, t, &mut warnings);
                    let cur = s.languages.entry(name.clone()).or_default();
                    // キーごとに重ねる (後の段が勝つ)
                    cur.eol_default = l.eol_default.or(cur.eol_default);
                    cur.tab_width = l.tab_width.or(cur.tab_width);
                    cur.insert_spaces = l.insert_spaces.or(cur.insert_spaces);
                    cur.auto_indent = l.auto_indent.or(cur.auto_indent);
                    cur.detect_indent = l.detect_indent.or(cur.detect_indent);
                    cur.trim_trailing_whitespace =
                        l.trim_trailing_whitespace.or(cur.trim_trailing_whitespace);
                    cur.insert_final_newline = l.insert_final_newline.or(cur.insert_final_newline);
                    cur.auto_close = l.auto_close.or(cur.auto_close);
                    cur.format_on_save = l.format_on_save.or(cur.format_on_save);
                    cur.wrap = l.wrap.or(cur.wrap);
                    cur.kinsoku = l.kinsoku.or(cur.kinsoku);
                    cur.wrap_indent = l.wrap_indent.or(cur.wrap_indent);
                    cur.show_whitespace = l.show_whitespace.or(cur.show_whitespace);
                }
            }
            ("lsp", Toml::Table(t)) => parse_lsp(&mut s, t, scope, &mut warnings),
            (section, Toml::Table(t)) => {
                for (k2, v2) in t {
                    let full = format!("{section}.{k2}");
                    if matches!(scope, Scope::Workspace(_)) && user_only(&full) {
                        warnings.push(Message::new("config-workspace-user-only").arg("key", full));
                        continue;
                    }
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

/// 1つのキーを当てる。知らないキーなら偽。値の形が不正なら警告する。
fn apply(s: &mut Settings, key: &str, v: &Toml, w: &mut Vec<Message>) -> bool {
    let Some(d) = key_def(key) else {
        return false;
    };
    if !(d.set)(s, v) {
        w.push(warn_bad(key));
    }
    true
}

/// `[lsp]` と `[lsp.<言語>]` を読む (04 §11.1)。
fn parse_lsp(s: &mut Settings, t: &Table, scope: Scope, w: &mut Vec<Message>) {
    for (k, v) in t {
        let key = format!("lsp.{k}");
        if key_def(&key).is_some() {
            apply(s, &key, v, w);
            continue;
        }
        if evo_core::language::by_id(k).is_none() {
            w.push(warn_unknown(&key));
            continue;
        }
        let Some(inner) = v.as_table() else {
            w.push(warn_bad(&key));
            continue;
        };
        let mut l = s.lsp.get(k).cloned().unwrap_or_default();
        for (k2, v2) in inner {
            let full = format!("{key}.{k2}");
            if matches!(scope, Scope::Workspace(_)) && user_only(&full) {
                w.push(Message::new("config-workspace-user-only").arg("key", full));
                continue;
            }
            let ok = match k2.as_str() {
                "command" => v2.as_str().map(|c| l.command = Some(c.to_string())),
                "args" => v2.as_array().and_then(|a| {
                    a.iter()
                        .map(|x| x.as_str().map(str::to_string))
                        .collect::<Option<Vec<_>>>()
                        .map(|a| l.args = Some(a))
                }),
                "enabled" => v2.as_bool().map(|b| l.enabled = Some(b)),
                "initialization_options" => {
                    l.initialization_options = Some(toml_to_json(v2).to_string());
                    Some(())
                }
                _ => {
                    w.push(warn_unknown(&full));
                    continue;
                }
            };
            if ok.is_none() {
                w.push(warn_bad(&full));
            }
        }
        s.lsp.insert(k.clone(), l);
    }
}

/// TOML の値を JSON にする (`initialization_options`)。
fn toml_to_json(v: &Toml) -> serde_json::Value {
    use serde_json::Value as J;
    match v {
        Toml::String(s) => J::String(s.clone()),
        Toml::Integer(i) => J::from(*i),
        Toml::Float(f) => serde_json::Number::from_f64(*f).map_or(J::Null, J::Number),
        Toml::Boolean(b) => J::Bool(*b),
        Toml::Datetime(d) => J::String(d.to_string()),
        Toml::Array(a) => J::Array(a.iter().map(toml_to_json).collect()),
        Toml::Table(t) => J::Object(
            t.iter()
                .map(|(k, v)| (k.clone(), toml_to_json(v)))
                .collect(),
        ),
    }
}

/// テーマの名前として使えるか (ファイル名になるので、英数字と `-`、`_`、`.` だけ。05 §5.3)。
pub fn is_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// `[language.<名前>]` の表を読む (06 §6.5)。書けるキーは8つだけ。
fn parse_language(prefix: &str, t: &Table, w: &mut Vec<Message>) -> LanguageSettings {
    let mut l = LanguageSettings::default();
    for (section, v) in t {
        let Some(inner) = v.as_table() else {
            w.push(warn_unknown(&format!("{prefix}.{section}")));
            continue;
        };
        for (k, v) in inner {
            let key = format!("{section}.{k}");
            let full = format!("{prefix}.{key}");
            // 同じ検査をするため、既定の設定に一度当ててから取り出す
            let mut tmp = Settings::default();
            let mut tw = Vec::new();
            let known =
                key_def(&key).is_some_and(|d| d.per_language) && apply(&mut tmp, &key, v, &mut tw);
            if !known {
                w.push(warn_unknown(&full));
                continue;
            }
            if !tw.is_empty() {
                w.push(warn_bad(&full));
                continue;
            }
            match key.as_str() {
                "editor.eol_default" => l.eol_default = Some(tmp.eol_default),
                "editor.tab_width" => l.tab_width = Some(tmp.tab_width),
                "editor.insert_spaces" => l.insert_spaces = Some(tmp.insert_spaces),
                "editor.auto_indent" => l.auto_indent = Some(tmp.auto_indent),
                "editor.detect_indent" => l.detect_indent = Some(tmp.detect_indent),
                "editor.trim_trailing_whitespace" => {
                    l.trim_trailing_whitespace = Some(tmp.trim_trailing_whitespace);
                }
                "editor.insert_final_newline" => {
                    l.insert_final_newline = Some(tmp.insert_final_newline);
                }
                "editor.auto_close" => l.auto_close = Some(tmp.auto_close),
                "editor.format_on_save" => l.format_on_save = Some(tmp.format_on_save),
                "display.wrap" => l.wrap = Some(tmp.wrap),
                "display.kinsoku" => l.kinsoku = Some(tmp.kinsoku),
                "display.wrap_indent" => l.wrap_indent = Some(tmp.wrap_indent),
                _ => l.show_whitespace = Some(tmp.show_whitespace),
            }
        }
    }
    l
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
                os: match t.get("os") {
                    None => Vec::new(),
                    Some(Toml::String(o)) => vec![o.clone()],
                    Some(Toml::Array(a)) if a.iter().all(Toml::is_str) => a
                        .iter()
                        .filter_map(Toml::as_str)
                        .map(str::to_owned)
                        .collect(),
                    Some(_) => {
                        warnings.push(warn_bad("os"));
                        continue;
                    }
                },
            });
        }
    }
    (out, warnings)
}

/// 今効いているキーの割り当てを `keymap.toml` に貼れる形で返す (`evoeditor --keys`。ADR-0078)。
/// 設定の場所には何も書かない。`commands` は画面の側の操作。
pub fn keymap_listing(
    fs: &dyn FileSystem,
    dir: &Path,
    commands: &[evo_core::menu::FrontCommand],
) -> String {
    let mut km = evo_core::commands::Keymap::defaults();
    let mut registry = evo_core::commands::Registry::new();
    for c in commands {
        registry.add_front(c);
    }
    km.add_front(commands);
    if let Some(src) = read_text(fs, &dir.join(KEYMAP_FILE)) {
        let (b, _) = parse_keymap(&src);
        km.apply_user(&registry, &b);
    }
    km.to_toml()
}

/// 設定の場所のファイルを文字列で読む (BOM は外す)。読めなければ `None`。UTF-8 で書くものだが、
/// 日本語のコメントなどを別の文字コードで保存していても読む (04 §4.2)。
pub(crate) fn read_text(fs: &dyn FileSystem, path: &Path) -> Option<String> {
    Some(evo_core::encoding::decode_guess(&read_small(fs, path)?))
}

/// 設定の場所のファイルをそのまま読む。設定とテーマは小さいので、大きすぎるものは読まない。
fn read_small(fs: &dyn FileSystem, path: &Path) -> Option<Vec<u8>> {
    evo_platform::read_file(fs, path, 1 << 20).ok()?
}

/// テーマのフォルダの名前 (設定の場所の下。05 §5.3)。
pub const THEMES_DIR: &str = "themes";

/// 利用者のテーマの名前 (`themes` の下の `<名前>.toml`)。名前の順。
pub fn user_themes(fs: &dyn FileSystem, dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs
        .list_dir(&dir.join(THEMES_DIR))
        .unwrap_or_default()
        .into_iter()
        .filter(|e| !e.is_dir)
        .filter_map(|e| e.name.strip_suffix(".toml").map(str::to_owned))
        .filter(|n| is_theme_name(n))
        .collect();
    names.sort_unstable();
    names
}

/// 開いているフォルダの設定で決めたテーマ (06 §6.5)。
pub fn workspace_theme(fs: &dyn FileSystem, root: &Path) -> Option<String> {
    let t: Table = read_text(fs, &workspace_config_path(root))?.parse().ok()?;
    theme_of(&t).map(str::to_owned)
}

fn theme_of(t: &Table) -> Option<&str> {
    t.get("display")?.as_table()?.get("theme")?.as_str()
}

/// `config.toml` の `display.theme` だけを書き換える (05 §5.6)。ほかの行、コメント、改行は変えない。
/// なければ雛形から作る。書いた結果を読み直して、ほかの設定が変わるなら書かない。
/// `product` は、雛形の説明に書く製品の名前。
pub fn write_theme(
    fs: &dyn FileSystem,
    dir: &Path,
    product: &str,
    name: &str,
) -> Result<(), Message> {
    let path = dir.join(CONFIG_FILE);
    let fail = |reason: String| {
        Message::new("notice-theme-not-saved")
            .arg("theme", name)
            .arg("file", path.display().to_string())
            .arg("reason", evo_core::sanitize::sanitize(&reason))
    };
    let src = if fs.exists(&path) {
        // 読めないもの (UTF-8 でないものも) は、壊さないように書かない
        read_small(fs, &path)
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or_else(|| fail("UTF-8".into()))?
    } else {
        config_template(product)
    };
    let new = with_theme(&src, name).map_err(fail)?;
    if new == src {
        return Ok(());
    }
    write_atomic(fs, &path, new.as_bytes(), false, false).map_err(|e| fail(e.message))
}

/// 本文の `display.theme` を書き換えたもの。
fn with_theme(src: &str, name: &str) -> Result<String, String> {
    let parse = |s: &str| {
        let s = s.trim_prefix('\u{feff}');
        s.parse::<Table>().map_err(|e| e.to_string())
    };
    let old = parse(src)?;
    if theme_of(&old) == Some(name) {
        return Ok(src.to_owned());
    }
    let eol = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let line = format!("theme = \"{name}\"");
    let mut out: Vec<String> = src.split_inclusive('\n').map(str::to_owned).collect();
    let mut inside = false;
    // 書き換える行か、足す場所 (雛形のコメントの行の後ろ、なければ見出しの後ろ)
    let (mut hit, mut after, mut commented) = (None, None, false);
    for (i, l) in out.iter().enumerate() {
        let t = l.trim_start_matches('\u{feff}').trim();
        if t.starts_with('[') {
            let head = t.split('#').next().unwrap_or(t).trim();
            inside = head
                .strip_circumfix('[', ']')
                .is_some_and(|h| h.trim() == "display");
            if inside && after.is_none() {
                after = Some(i);
            }
            continue;
        }
        if !inside {
            continue;
        }
        let is_theme = |s: &str| {
            s.strip_prefix("theme")
                .is_some_and(|r| r.trim_start().starts_with('='))
        };
        if is_theme(t) {
            hit = Some(i);
            break;
        }
        if !commented
            && t.strip_prefix('#')
                .is_some_and(|r| is_theme(r.trim_start()))
        {
            after = Some(i);
            commented = true;
        }
    }
    if let Some(i) = hit {
        // 後ろのコメントは残す
        let l = &out[i];
        let body = l.trim_end_matches(['\r', '\n']);
        let end = &l[body.len()..];
        let indent = &body[..body.len() - body.trim_start().len()];
        let value = body.split_once('=').map_or("", |(_, v)| v).trim_start();
        let rest = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split_once(q).map_or("", |(_, r)| r),
            _ => value.find('#').map_or("", |i| &value[i..]),
        };
        let gap = if rest.starts_with('#') { "  " } else { "" };
        out[i] = format!("{indent}{line}{gap}{rest}{end}");
    } else {
        if let Some(last) = out.last_mut()
            && !last.ends_with('\n')
        {
            last.push_str(eol);
        }
        match after {
            Some(i) => out.insert(i + 1, format!("{line}{eol}")),
            None => out.push(format!("{eol}[display]{eol}{line}{eol}")),
        }
    }
    let new = out.concat();
    // 確かめ: 変わったのがテーマだけか
    let without = |mut t: Table| {
        if let Some(d) = t.get_mut("display").and_then(Toml::as_table_mut) {
            d.remove("theme");
            if d.is_empty() {
                t.remove("display");
            }
        }
        t
    };
    let table = parse(&new)?;
    if theme_of(&table) != Some(name) || without(table) != without(old) {
        return Err("display.theme".into());
    }
    Ok(new)
}

/// テーマの読み込みの結果 (05 §5.3)。
#[derive(Debug, Default)]
pub struct ThemeChain {
    /// 一番下に置く組み込みのテーマの名前
    pub base: String,
    /// 元にするものから順の (名前, 中身) の列。組み込みのテーマは入れない
    pub chain: Vec<(String, Value)>,
}

/// テーマのファイルを `inherits` をたどって読む (05 §5.3)。たどりは組み込みの名前
/// (`default`、`terminal`) で止まり、それを `base` にする (フロントエンドが一番下に置く)。
/// 読めないときは警告して空の列を返す (`default` を使う)。
pub fn theme_chain(fs: &dyn FileSystem, dir: &Path, name: &str) -> (ThemeChain, Vec<Message>) {
    let mut chain: Vec<(String, Value)> = Vec::new();
    let mut warnings = Vec::new();
    let mut cur = name.to_owned();
    let builtin = |n: &str| BUILTIN_THEMES.contains(&n);
    let fail = |w| (ThemeChain::default_base(), w);
    loop {
        if chain.iter().any(|(n, _)| *n == cur) {
            if !builtin(&cur) {
                warnings.push(Message::new("theme-cycle").arg("theme", cur));
                return fail(warnings);
            }
            // default.toml が組み込みの default を元にする
            break;
        }
        if chain.len() >= 8 || !is_theme_name(&cur) {
            warnings.push(Message::new("theme-cycle").arg("theme", cur));
            return fail(warnings);
        }
        let path = dir.join(THEMES_DIR).join(format!("{cur}.toml"));
        let Some(src) = read_text(fs, &path) else {
            if !builtin(&cur) {
                warnings.push(Message::new("theme-not-found").arg("theme", cur));
                return fail(warnings);
            }
            break;
        };
        let table: Table = match src.parse() {
            Ok(t) => t,
            Err(e) => {
                warnings.push(
                    Message::new("config-parse-error")
                        .arg("file", format!("{THEMES_DIR}/{cur}.toml"))
                        .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
                );
                return fail(warnings);
            }
        };
        let next = table.get("inherits").map(|v| v.as_str().map(str::to_owned));
        chain.push((cur.clone(), to_value(&Toml::Table(table))));
        match next {
            Some(Some(n)) => cur = n,
            Some(None) => {
                warnings.push(
                    Message::new("theme-bad-value")
                        .arg("theme", cur.clone())
                        .arg("key", "inherits"),
                );
                break;
            }
            // 組み込みと同じ名前のファイルで `inherits` がなければ、その組み込みを元にする
            None => break,
        }
    }
    chain.reverse();
    let base = if builtin(&cur) {
        cur
    } else {
        BUILTIN_THEMES[0].to_owned()
    };
    (ThemeChain { base, chain }, warnings)
}

impl ThemeChain {
    fn default_base() -> Self {
        Self {
            base: BUILTIN_THEMES[0].to_owned(),
            chain: Vec::new(),
        }
    }
}

/// ワークスペースの設定の置き場所 (`<フォルダ>/.evoeditor/config.toml`。06 §6.5)。
pub fn workspace_config_path(root: &Path) -> std::path::PathBuf {
    root.join(evo_core::WORKSPACE_DIR).join(CONFIG_FILE)
}

/// ワークスペースの設定を `base` に重ねる (06 §6.5)。ファイルがなければそのまま返す。
/// 信頼していなければ、表示と編集のキー (`editor.*`、`display.*`、言語ごとの表など) だけを使う。
/// 定型文 (`snippets.toml`) は文字を入れるだけなので、信頼に関わらず使う (ADR-0097)。
pub fn apply_workspace(
    fs: &dyn FileSystem,
    root: &Path,
    base: Settings,
    trusted: bool,
) -> (Settings, Vec<Message>) {
    let path = workspace_config_path(root);
    let (mut settings, mut warnings) = match read_text(fs, &path) {
        Some(src) => parse_onto(
            base,
            &src,
            &path.display().to_string(),
            Scope::Workspace(trusted),
        ),
        None => (base, Vec::new()),
    };
    snippetlist::add(
        fs,
        &root.join(evo_core::WORKSPACE_DIR),
        &mut settings,
        &mut warnings,
    );
    (settings, warnings)
}

pub use evo_core::is_trusted;

/// 信頼の一覧のファイルの名前 (06 §6.6)。
pub const TRUST_FILE: &str = "trust.toml";

/// 信頼の一覧を読む。なければ空。読めない行は警告する。
pub fn read_trust(fs: &dyn FileSystem, dir: &Path) -> (Vec<std::path::PathBuf>, Vec<Message>) {
    let Some(src) = read_text(fs, &dir.join(TRUST_FILE)) else {
        return (Vec::new(), Vec::new());
    };
    parse_trust(&src)
}

/// 信頼の一覧の中身を読む。
pub fn parse_trust(src: &str) -> (Vec<std::path::PathBuf>, Vec<Message>) {
    let mut w = Vec::new();
    let table: Table = match src.parse() {
        Ok(t) => t,
        Err(e) => {
            w.push(
                Message::new("config-parse-error")
                    .arg("file", TRUST_FILE)
                    .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
            );
            return (Vec::new(), w);
        }
    };
    let mut out = Vec::new();
    for (k, v) in &table {
        match (k.as_str(), v) {
            ("version", _) => {}
            ("trusted", Toml::Array(a)) => {
                for x in a {
                    // 前の版が書いた `e:sources` の形 (ドライブの後の区切りがない) も直して読む
                    match x.as_str().map(|s| evo_core::paths::from_input(s, None)) {
                        Some(p) if p.is_absolute() => out.push(p),
                        _ => w.push(warn_bad("trusted")),
                    }
                }
            }
            (k, _) => w.push(warn_unknown(k)),
        }
    }
    (out, w)
}

/// 信頼の一覧の中身を作る。
pub fn trust_toml(list: &[std::path::PathBuf]) -> String {
    let mut t = Table::new();
    t.insert("version".into(), Toml::Integer(1));
    t.insert(
        "trusted".into(),
        Toml::Array(
            list.iter()
                .map(|p| Toml::String(p.to_string_lossy().into_owned()))
                .collect(),
        ),
    );
    let mut s = String::from(
        "# 信頼しているフォルダ (エディタが書く。06 §6.6)\n# Trusted folders (written by the editor)\n",
    );
    s.push_str(&toml::to_string(&t).unwrap_or_default());
    s
}

/// evoeditor が書く小さな一覧を、読み直してから書く間の鍵。1つの evoeditor の中のジョブは
/// 別々のスレッドで動くので、間に割り込まれないようにする。
static LIST_FILES: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 一覧のファイルを読み直し、`change` を当てて原子的に書く (ADR-0090)。ほかの evoeditor が
/// 書いた分は残る。`change` が偽を返したら書かない。書き方が壊れていれば、書かずに `Err`。
fn update_list<T>(
    fs: &dyn FileSystem,
    path: &Path,
    parse: impl Fn(&str) -> T,
    change: impl Fn(&mut T) -> bool,
    render: impl Fn(&T) -> String,
) -> Result<(), String> {
    let _guard = LIST_FILES.lock().unwrap_or_else(|e| e.into_inner());
    let src = match read_text(fs, path) {
        Some(s) => s,
        None if fs.exists(path) => return Err(format!("{}: unreadable", path.display())),
        None => String::new(),
    };
    if let Err(e) = src.parse::<Table>() {
        return Err(format!("{}: {e}", path.display()));
    }
    let mut list = parse(&src);
    if !change(&mut list) {
        return Ok(());
    }
    write_atomic(fs, path, render(&list).as_bytes(), false, false).map_err(|e| e.message)
}

/// 信頼の一覧に `dir` を足すか外す。
pub fn update_trust(
    fs: &dyn FileSystem,
    config: &Path,
    dir: &Path,
    trusted: bool,
) -> Result<(), String> {
    update_list(
        fs,
        &config.join(TRUST_FILE),
        |s| parse_trust(s).0,
        |l| evo_core::set_trusted(l, dir, trusted),
        |l| trust_toml(l),
    )
}

/// よく使うフォルダと最近のフォルダのファイルの名前 (v0.6.5。05 §2.7.1)。
pub const BOOKMARKS_FILE: &str = "bookmarks.toml";

/// よく使うフォルダと最近のフォルダを読む。なければ空。読めない行は警告する。
pub fn read_bookmarks(
    fs: &dyn FileSystem,
    dir: &Path,
) -> (
    Vec<std::path::PathBuf>,
    Vec<std::path::PathBuf>,
    Vec<Message>,
) {
    let Some(src) = read_text(fs, &dir.join(BOOKMARKS_FILE)) else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    parse_bookmarks(&src)
}

/// よく使うフォルダのファイルの中身を読む。
pub fn parse_bookmarks(
    src: &str,
) -> (
    Vec<std::path::PathBuf>,
    Vec<std::path::PathBuf>,
    Vec<Message>,
) {
    let mut w = Vec::new();
    let table: Table = match src.parse() {
        Ok(t) => t,
        Err(e) => {
            w.push(
                Message::new("config-parse-error")
                    .arg("file", BOOKMARKS_FILE)
                    .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
            );
            return (Vec::new(), Vec::new(), w);
        }
    };
    let (mut marks, mut recent) = (Vec::new(), Vec::new());
    for (k, v) in &table {
        let out = match (k.as_str(), v) {
            ("version", _) => continue,
            ("bookmarks", Toml::Array(_)) => &mut marks,
            ("recent", Toml::Array(_)) => &mut recent,
            (k, _) => {
                w.push(warn_unknown(k));
                continue;
            }
        };
        let Toml::Array(a) = v else { continue };
        for x in a {
            match x.as_str().map(|s| evo_core::paths::from_input(s, None)) {
                Some(p) if p.is_absolute() => out.push(p),
                _ => w.push(warn_bad(k)),
            }
        }
    }
    (marks, recent, w)
}

/// よく使うフォルダのファイルの中身を作る。
pub fn bookmarks_toml(marks: &[std::path::PathBuf], recent: &[std::path::PathBuf]) -> String {
    let list = |l: &[std::path::PathBuf]| {
        Toml::Array(
            l.iter()
                .map(|p| Toml::String(p.to_string_lossy().into_owned()))
                .collect(),
        )
    };
    let mut t = Table::new();
    t.insert("version".into(), Toml::Integer(1));
    t.insert("bookmarks".into(), list(marks));
    t.insert("recent".into(), list(recent));
    let mut s = String::from(
        "# よく使うフォルダと最近のフォルダ (エディタが書く。05 §2.7.1)\n# Bookmarked and recent folders (written by the editor)\n",
    );
    s.push_str(&toml::to_string(&t).unwrap_or_default());
    s
}

/// よく使うフォルダと最近のフォルダに変更を当てる。
pub fn update_places(
    fs: &dyn FileSystem,
    config: &Path,
    change: &evo_core::jobs::PlaceChange,
) -> Result<(), String> {
    use evo_core::jobs::Places;
    update_list(
        fs,
        &config.join(BOOKMARKS_FILE),
        |s| {
            let (bookmarks, recent, _) = parse_bookmarks(s);
            Places { bookmarks, recent }
        },
        |p| p.apply(change),
        |p| bookmarks_toml(&p.bookmarks, &p.recent),
    )
}

/// 動作中の読み直し (v0.6.9。06 §6.5)。どれかのファイルの書き方に誤りがあれば、何も読まずに
/// `Err` (知らせる文) を返す。`root` は開いているフォルダと、信頼しているか。
pub fn reload(
    fs: &dyn FileSystem,
    dir: &Path,
    root: Option<(&Path, bool)>,
) -> Result<(Settings, Vec<UserBinding>, Vec<Message>), Vec<Message>> {
    let mut paths = vec![
        dir.join(CONFIG_FILE),
        dir.join(KEYMAP_FILE),
        dir.join(evo_core::SNIPPETS_FILE),
    ];
    if let Some((r, _)) = root {
        paths.push(workspace_config_path(r));
        paths.push(
            r.join(evo_core::WORKSPACE_DIR)
                .join(evo_core::SNIPPETS_FILE),
        );
    }
    let bad: Vec<Message> = paths
        .iter()
        .filter_map(|p| {
            let e = read_text(fs, p)?.parse::<Table>().err()?;
            Some(
                Message::new("config-parse-error")
                    .arg("file", p.display().to_string())
                    .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
            )
        })
        .collect();
    if !bad.is_empty() {
        return Err(bad);
    }
    let (mut settings, mut warnings) = match read_text(fs, &paths[0]) {
        Some(src) => parse_config(&src),
        None => Default::default(),
    };
    let (binds, w) = match read_text(fs, &paths[1]) {
        Some(src) => parse_keymap(&src),
        None => Default::default(),
    };
    warnings.extend(w);
    snippetlist::add(fs, dir, &mut settings, &mut warnings);
    if let Some((root, trusted)) = root {
        let (s, w) = apply_workspace(fs, root, settings, trusted);
        settings = s;
        warnings.extend(w);
    }
    Ok((settings, binds, warnings))
}

/// 設定の場所から読む。なければ雛形を書く (書けなくても続ける)。`product` は、雛形の説明に書く製品の名前。
pub fn load_from(
    fs: &dyn FileSystem,
    dir: &Path,
    product: &str,
    writable: bool,
) -> (Settings, Vec<UserBinding>, Vec<Message>) {
    let read = |name: &str| read_text(fs, &dir.join(name));
    let mut warnings = Vec::new();
    if !writable {
        // 書き込めない場所では、読める設定だけで動き、保存しない。ほかの場所へは切り替えない (06 §6.1)
        warnings.push(Message::new("config-not-writable").arg("path", dir.display().to_string()));
    }
    let mut settings = match read(CONFIG_FILE) {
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
                    config_template(product).as_bytes(),
                    false,
                    false,
                );
            }
            Settings::default()
        }
    };
    snippetlist::add(fs, dir, &mut settings, &mut warnings);
    let binds = match read(KEYMAP_FILE) {
        Some(src) => {
            let (b, w) = parse_keymap(&src);
            warnings.extend(w);
            b
        }
        None => {
            if writable && !fs.exists(&dir.join(KEYMAP_FILE)) {
                let _ = write_atomic(
                    fs,
                    &dir.join(KEYMAP_FILE),
                    keymap_template(product).as_bytes(),
                    false,
                    false,
                );
            }
            Vec::new()
        }
    };
    (settings, binds, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表のキーは、06 §6.4 の表と設定の雛形にすべて書いてある (ADR-0072)。
    #[test]
    fn key_table_matches_docs_and_template() {
        let docs = include_str!("../../../docs/06-platform.md");
        let mut section = "";
        let template: Vec<String> = CONFIG_TEMPLATE
            .lines()
            .filter_map(|l| {
                if let Some(name) = l.strip_circumfix('[', ']') {
                    section = name;
                    return None;
                }
                let k = l.strip_prefix("# ")?.split([' ', '=']).next()?;
                Some(format!("{section}.{k}"))
            })
            .collect();
        for d in KEYS {
            assert!(
                docs.contains(&format!("| `{}` |", d.key)),
                "06 §6.4 にない: {}",
                d.key
            );
            if !d.key.starts_with("lsp.") {
                assert!(template.iter().any(|t| t == d.key), "雛形にない: {}", d.key);
            }
        }
        // 言語ごとの表に書けるキーは13個 (06 §6.5)
        assert_eq!(KEYS.iter().filter(|d| d.per_language).count(), 13);
        // 同じキーを2度書かない
        for (i, d) in KEYS.iter().enumerate() {
            assert!(KEYS[i + 1..].iter().all(|e| e.key != d.key), "{}", d.key);
        }
    }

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
    fn language_tables() {
        let src = r#"
[editor]
tab_width = 8
[language.rust]
editor.insert_spaces = true
editor.tab_width = 4
[language.markdown.display]
wrap = true
[language.python]
editor.tab_width = 99
undo.max_entries = 5
[language.cobol]
editor.tab_width = 2
[display]
theme = "../x"
"#;
        let (s, w) = parse_config(src);
        assert_eq!(s.tab_width, 8);
        let rust = &s.languages["rust"];
        assert_eq!(rust.insert_spaces, Some(true));
        assert_eq!(rust.tab_width, Some(4));
        assert_eq!(s.languages["markdown"].wrap, Some(true));
        assert_eq!(s.languages["python"], LanguageSettings::default());
        assert!(!s.languages.contains_key("cobol"));
        assert_eq!(s.theme, "default");
        let keys: Vec<_> = w
            .iter()
            .map(|m| match &m.args[0].1 {
                evo_ui::MessageArg::Str(s) => format!("{}:{s}", m.id),
                _ => String::new(),
            })
            .collect();
        assert_eq!(
            keys,
            [
                "config-bad-value:display.theme",
                "config-unknown-key:language.cobol",
                "config-bad-value:language.python.editor.tab_width",
                "config-unknown-key:language.python.undo.max_entries",
            ]
        );
    }

    #[test]
    fn theme_files() {
        use evo_testkit::FakeFs;
        let fs = FakeFs::new();
        let dir = if cfg!(windows) {
            Path::new(r"C:\cfg")
        } else {
            Path::new("/cfg")
        };
        let themes = dir.join(THEMES_DIR);
        fs.mkdir(dir);
        fs.mkdir(&themes);
        fs.put(
            themes.join("base.toml"),
            b"version = 1\n[styles]\n\"syntax.string\" = { fg = \"red\" }\n",
        );
        fs.put(
            themes.join("mine.toml"),
            b"version = 1\ninherits = \"base\"\n",
        );
        fs.put(themes.join("a.toml"), b"inherits = \"b\"\n");
        fs.put(themes.join("b.toml"), b"inherits = \"a\"\n");
        fs.put(themes.join("default.toml"), b"inherits = \"default\"\n");
        fs.put(
            themes.join("calm.toml"),
            b"version = 1\ninherits = \"terminal\"\n",
        );
        let (c, w) = theme_chain(&fs, dir, "mine");
        assert!(w.is_empty());
        let names: Vec<_> = c.chain.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["base", "mine"]);
        assert_eq!(c.base, "default");
        let (c, w) = theme_chain(&fs, dir, "a");
        assert!(c.chain.is_empty());
        assert_eq!(c.base, "default");
        assert_eq!(w[0].id, "theme-cycle");
        let (c, w) = theme_chain(&fs, dir, "none");
        assert!(c.chain.is_empty());
        assert_eq!(w[0].id, "theme-not-found");
        // 組み込みの default と terminal はファイルがなくても警告しない (ADR-0059)
        let (c, w) = theme_chain(&FakeFs::new(), dir, "default");
        assert!(c.chain.is_empty() && w.is_empty());
        let (c, w) = theme_chain(&FakeFs::new(), dir, "terminal");
        assert!(c.chain.is_empty() && w.is_empty());
        assert_eq!(c.base, "terminal");
        let (c, w) = theme_chain(&fs, dir, "default");
        assert_eq!(c.chain.len(), 1);
        assert!(w.is_empty());
        // terminal を元にするテーマ
        let (c, w) = theme_chain(&fs, dir, "calm");
        assert!(w.is_empty());
        assert_eq!(c.chain.len(), 1);
        assert_eq!(c.base, "terminal");
    }

    #[test]
    fn workspace_overlay() {
        use evo_testkit::FakeFs;
        let fs = FakeFs::new();
        let root = if cfg!(windows) {
            std::path::PathBuf::from(r"C:\w")
        } else {
            std::path::PathBuf::from("/w")
        };
        let (base, _) = parse_config(
            "[editor]\ntab_width = 2\ninsert_spaces = true\n[language.rust]\neditor.tab_width = 8\ndisplay.wrap = true\n",
        );
        // ファイルがなければそのまま
        let (s, w) = apply_workspace(&fs, &root, base.clone(), false);
        assert_eq!(s, base);
        assert!(w.is_empty());
        fs.put(
            workspace_config_path(&root),
            b"version = 9\n[editor]\ntab_width = 3\n[display]\nwrap = true\n[undo]\nmax_entries = 1\n[lsp]\nx = 1\n[language.rust]\neditor.tab_width = 6\n",
        );
        let (s, w) = apply_workspace(&fs, &root, base.clone(), false);
        assert_eq!(s.version, base.version);
        assert_eq!(s.tab_width, 3);
        assert!(s.insert_spaces);
        assert!(s.wrap);
        assert_eq!(s.undo_max_entries, base.undo_max_entries);
        assert_eq!(s.languages["rust"].tab_width, Some(6));
        // キーごとに重ねるので、ユーザーの言語の表の残りは残る
        assert_eq!(s.languages["rust"].wrap, Some(true));
        let ids: Vec<String> = w
            .iter()
            .map(|m| match &m.args[0].1 {
                evo_ui::MessageArg::Str(a) => format!("{}:{a}", m.id),
                _ => String::new(),
            })
            .collect();
        assert_eq!(
            ids,
            [
                "config-workspace-untrusted:lsp",
                "config-workspace-key:undo"
            ]
        );
        let (_, w) = apply_workspace(&fs, &root, base.clone(), true);
        let ids: Vec<&str> = w.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["config-unknown-key", "config-workspace-key"]);
        // 言語サーバーのコマンドはユーザーの設定だけ。初期化の設定は信頼すれば書ける (04 §11.1)
        fs.put(
            workspace_config_path(&root),
            b"[lsp.rust]\ncommand = \"evil\"\nenabled = true\ninitialization_options = { check = { command = \"clippy\" } }\n",
        );
        let (s, w) = apply_workspace(&fs, &root, base, true);
        let l = &s.lsp["rust"];
        assert_eq!(l.command, None);
        assert_eq!(l.enabled, None);
        assert_eq!(
            l.initialization_options.as_deref(),
            Some(r#"{"check":{"command":"clippy"}}"#)
        );
        let ids: Vec<&str> = w.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            ["config-workspace-user-only", "config-workspace-user-only"]
        );
    }

    #[test]
    fn lsp_settings() {
        let (s, w) = parse_config(
            "[lsp]\nauto_completion = false\n[lsp.python]\ncommand = \"pylsp\"\nargs = [\"-v\"]\nenabled = false\n[lsp.nope]\ncommand = \"x\"\n[lsp.rust]\nargs = [1]\n",
        );
        assert!(!s.lsp_auto_completion);
        let p = &s.lsp["python"];
        assert_eq!(p.command.as_deref(), Some("pylsp"));
        assert_eq!(p.args.as_deref(), Some(&["-v".to_string()][..]));
        assert_eq!(p.enabled, Some(false));
        let ids: Vec<&str> = w.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["config-unknown-key", "config-bad-value"]);
    }

    #[test]
    fn trust_roundtrip() {
        let a = if cfg!(windows) {
            std::path::PathBuf::from(r"C:\a b\c")
        } else {
            std::path::PathBuf::from("/a b/c")
        };
        let src = trust_toml(std::slice::from_ref(&a));
        let (l, w) = parse_trust(&src);
        assert_eq!(l, [a]);
        assert!(w.is_empty());
        let (l, w) = parse_trust("trusted = [\"rel\", 3]\nfoo = 1\n");
        assert!(l.is_empty());
        assert_eq!(w.len(), 3);
        let fs = evo_testkit::FakeFs::new();
        let dir = std::path::Path::new(if cfg!(windows) { r"C:\cfg" } else { "/cfg" });
        fs.mkdir(dir);
        assert_eq!(read_trust(&fs, dir).0, Vec::<std::path::PathBuf>::new());
        update_trust(&fs, dir, dir, true).unwrap();
        assert_eq!(read_trust(&fs, dir).0, [dir.to_path_buf()]);
        // よく使うフォルダ (v0.6.5)
        assert!(read_bookmarks(&fs, dir).0.is_empty());
        use evo_core::jobs::PlaceChange;
        update_places(&fs, dir, &PlaceChange::Add(dir.to_path_buf())).unwrap();
        update_places(&fs, dir, &PlaceChange::Visit(dir.join("r"))).unwrap();
        let (m, r, w) = read_bookmarks(&fs, dir);
        assert_eq!((m, r), (vec![dir.to_path_buf()], vec![dir.join("r")]));
        assert!(w.is_empty(), "{w:?}");
    }

    /// ほかの evoeditor が書いた分を消さず、壊れたファイルには書かない (ADR-0090)。
    #[test]
    fn list_files_are_merged_not_overwritten() {
        use evo_core::jobs::PlaceChange;
        let fs = evo_testkit::FakeFs::new();
        let dir = Path::new(if cfg!(windows) { r"C:\cfg" } else { "/cfg" });
        fs.mkdir(dir);
        let at = |n: &str| dir.join(n);
        // 別の evoeditor が a を足した後で、こちらが b を足す
        fs.put(at(TRUST_FILE), trust_toml(&[at("a")]).as_bytes());
        update_trust(&fs, dir, &at("b"), true).unwrap();
        assert_eq!(read_trust(&fs, dir).0, [at("a"), at("b")]);
        // 外した分は戻らず、ほかは残る
        update_trust(&fs, dir, &at("a"), false).unwrap();
        update_trust(&fs, dir, &at("c"), true).unwrap();
        assert_eq!(read_trust(&fs, dir).0, [at("b"), at("c")]);
        fs.put(
            at(BOOKMARKS_FILE),
            bookmarks_toml(&[at("x")], &[at("y")]).as_bytes(),
        );
        update_places(&fs, dir, &PlaceChange::Add(at("z"))).unwrap();
        update_places(&fs, dir, &PlaceChange::Forget(at("y"))).unwrap();
        let (m, r, _) = read_bookmarks(&fs, dir);
        assert_eq!((m, r), (vec![at("x"), at("z")], vec![]));
        // 変わらなければ書かない
        fs.inject(evo_testkit::Fault::once(
            evo_testkit::Op::CreateNew,
            evo_platform::FsErrorKind::AccessDenied,
        ));
        update_trust(&fs, dir, &at("b"), true).unwrap();
        // 壊れたファイルは、そのまま残す
        fs.put(at(TRUST_FILE), b"trusted = [");
        assert!(update_trust(&fs, dir, &at("d"), true).is_err());
        assert_eq!(fs.get(at(TRUST_FILE)).as_deref(), Some(&b"trusted = ["[..]));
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
        // 2つ続けて押すキーと OS (ADR-0078)
        let src = r#"
bind = [
  { key = "ctrl+k e", command = "file.reopen_with_encoding", os = ["linux", "macos"] },
  { key = "ctrl+t", command = "tab.next", os = "windows" },
  { key = "ctrl+u", command = "tab.next", os = 3 },
]
"#;
        let (b, w) = parse_keymap(src);
        assert_eq!(w.len(), 1);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].os, ["linux", "macos"]);
        assert_eq!(b[1].os, ["windows"]);
        let (_, w) = parse_keymap(KEYMAP_TEMPLATE);
        assert!(w.is_empty());
        // 書き出した一覧はそのまま keymap.toml として読める
        let listing = evo_core::commands::Keymap::defaults().to_toml();
        let (b, w) = parse_keymap(&listing);
        assert!(w.is_empty(), "{w:?}");
        let mut km = evo_core::commands::Keymap::default();
        assert!(
            km.apply_user(&evo_core::commands::Registry::new(), &b)
                .is_empty()
        );
        assert_eq!(km.to_toml(), listing);
        // 画面の側の操作も並び、利用者の割り当てで替えられる
        let fs = evo_testkit::FakeFs::new();
        let dir = Path::new("/conf");
        fs.put(
            &dir.join(KEYMAP_FILE),
            b"[[bind]]\nkey = \"f12\"\ncommand = \"x.b\"\n",
        );
        let front = ["x.a", "x.b"].map(|id| evo_core::menu::FrontCommand {
            id: id.into(),
            menu: None,
            keys: vec![("ctrl+0".into(), evo_core::commands::Context::Editor)],
        });
        let listing = keymap_listing(&fs, dir, &front);
        for (key, id) in [("ctrl+0", "x.a"), ("f12", "x.b")] {
            let line = listing.lines().find(|l| l.contains(&format!("{key:?}")));
            assert!(line.is_some_and(|l| l.contains(id)), "{key}");
        }
    }

    /// 選んだテーマは `display.theme` の1項目だけを書き換え、ほかの行とコメントと改行を残す。
    #[test]
    fn theme_is_written_in_place() {
        for (src, want) in [
            // 雛形のコメントの行のすぐ後ろ
            (
                "[display]\n# theme = \"default\"\n# x = 1\n[git]\n",
                "[display]\n# theme = \"default\"\ntheme = \"mist\"\n# x = 1\n[git]\n",
            ),
            // ある行は値だけ。後ろのコメントは残す
            (
                "[display]\r\n  theme = 'light' # 昼用\r\nline_numbers = false\r\n",
                "[display]\r\n  theme = \"mist\" # 昼用\r\nline_numbers = false\r\n",
            ),
            // 節がない、最後に改行がない、BOM がある
            ("", "\n[display]\ntheme = \"mist\"\n"),
            (
                "\u{feff}[editor]\ntab_width = 2",
                "\u{feff}[editor]\ntab_width = 2\n\n[display]\ntheme = \"mist\"\n",
            ),
            // ほかの節の theme は触らない
            (
                "[pro]\ntheme = \"a\"\n[ display ] # 表示\n",
                "[pro]\ntheme = \"a\"\n[ display ] # 表示\ntheme = \"mist\"\n",
            ),
            // もう同じなら変えない
            ("display.theme = \"mist\"\n", "display.theme = \"mist\"\n"),
        ] {
            assert_eq!(with_theme(src, "mist").as_deref(), Ok(want), "{src:?}");
        }
        // 1行では直せない書き方と、壊れた設定は、書かずに知らせる
        for src in [
            "display.theme = \"light\"\n",
            "display = { theme = \"light\" }\n",
            "[display]\ntheme = \"\"\"\nlight\"\"\"\n",
            "[display\n",
        ] {
            assert!(with_theme(src, "mist").is_err(), "{src:?}");
        }
        let (s, w) = parse_config(&with_theme(CONFIG_TEMPLATE, "mist").unwrap());
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(
            s,
            Settings {
                theme: "mist".into(),
                ..Settings::default()
            }
        );
    }

    /// 雛形の説明には、渡された製品の名前だけを書く (ADR-0116)。
    #[test]
    fn templates_name_the_product() {
        for make in [config_template, keymap_template] {
            let text = make("my-editor");
            assert!(text.contains("# my-editor "), "{text}");
            assert!(!text.contains("{product}"), "{text}");
            assert!(
                !text.replace(".evoeditor", "").contains("evoeditor"),
                "{text}"
            );
            assert_eq!(text.replace("my-editor", "evoeditor"), make("evoeditor"));
        }
    }

    #[test]
    fn theme_file_is_kept_when_unreadable() {
        let fs = evo_testkit::FakeFs::new();
        let dir = Path::new("C:\\cfg");
        fs.mkdir(dir);
        fs.put(dir.join(CONFIG_FILE), b"# \x83\x65\n[display]\n");
        let e = write_theme(&fs, dir, "evoeditor", "mist").unwrap_err();
        assert_eq!(e.id, "notice-theme-not-saved");
        assert_eq!(
            fs.get(dir.join(CONFIG_FILE)).unwrap(),
            b"# \x83\x65\n[display]\n"
        );
        // なければ雛形から作る
        let new = Path::new("C:\\new");
        fs.mkdir(new);
        write_theme(&fs, new, "evoeditor", "mist").unwrap();
        let (s, _) = parse_config(&fs.get_string(new.join(CONFIG_FILE)).unwrap());
        assert_eq!(s.theme, "mist");
    }
}

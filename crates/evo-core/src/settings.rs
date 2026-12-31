//! 設定の型と既定値 (06 §6.4、ADR-0046)。TOML の読み込みは evo-app が行う (ADR-0048)。

use std::collections::BTreeMap;

use evo_text::Eol;
use evo_text::layout::DisplayOptions;
use evo_ui::Value;

/// 設定ファイルの形式の版。
pub const SETTINGS_VERSION: i64 = 1;

/// 東アジアの曖昧幅の扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbiguousWidth {
    /// 半角
    Narrow,
    /// 全角
    Wide,
}

/// 表示言語。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiLanguage {
    /// OS の言語
    Auto,
    /// 日本語
    Ja,
    /// 英語
    En,
}

/// 設定。キーと既定値は 06 §6.4。
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// `version`
    pub version: i64,
    /// `editor.eol_default`
    pub eol_default: Eol,
    /// `editor.tab_width`
    pub tab_width: u32,
    /// `editor.insert_spaces`
    pub insert_spaces: bool,
    /// `editor.auto_indent` (改行で字下げを引き継ぐ。v0.6.8、ADR-0087)
    pub auto_indent: bool,
    /// `editor.detect_indent` (文書の中身から字下げを決める。v0.6.8)
    pub detect_indent: bool,
    /// `editor.editorconfig` (`.editorconfig` の字下げを読む。v0.6.8。06 §6.5)
    pub editorconfig: bool,
    /// `editor.trim_trailing_whitespace` (保存で行末の空白を消す。v0.6.9、ADR-0088)
    pub trim_trailing_whitespace: bool,
    /// `editor.insert_final_newline` (保存で最後に改行を足す。v0.6.9)
    pub insert_final_newline: bool,
    /// `editor.auto_close` (括弧と引用符の閉じる側も入れる。v0.6.14、ADR-0094)
    pub auto_close: bool,
    /// `editor.format_on_save` (保存のときに言語サーバーで整形する。v0.6.14)
    pub format_on_save: bool,
    /// `table.auto` (CSV と TSV を開いたら、列をそろえた表で見せる。v0.6.15、ADR-0095)
    pub table_auto: bool,
    /// `table.max_column_width` (表の1つの列の幅の上限)
    pub table_max_column_width: u32,
    /// `display.current_line` (カーソルのある行を示す。v0.6.9)
    pub current_line: bool,
    /// `display.match_brackets` (対応する括弧を示す。v0.6.9)
    pub match_brackets: bool,
    /// `diff.ignore_whitespace` (差分のビューで空白の違いを無視する既定。ADR-0105)
    pub diff_ignore_whitespace: bool,
    /// `display.highlight_word` (カーソルのある名前と同じ名前を示す。v0.6.21)
    pub highlight_word: bool,
    /// `session.recent_files` (残す最近のファイルの数。v0.6.9。04 §8.8)
    pub session_recent_files: usize,
    /// `display.ambiguous_width`
    pub ambiguous_width: AmbiguousWidth,
    /// `display.show_bidi_controls`
    pub show_bidi_controls: bool,
    /// `display.show_zero_width`
    pub show_zero_width: bool,
    /// `display.wrap` (新しいビューの既定。ADR-0052)
    pub wrap: bool,
    /// `display.kinsoku`
    pub kinsoku: bool,
    /// `display.wrap_indent`
    pub wrap_indent: bool,
    /// `display.show_whitespace` (新しいビューの既定。ADR-0053)
    pub show_whitespace: bool,
    /// `files.auto_reload` (未保存の変更がない文書を尋ねずに読み直す。ADR-0053)
    pub auto_reload: bool,
    /// `session.restore` (前回の終了のときのタブと分割を戻す。04 §8.7、ADR-0063)
    pub session_restore: bool,
    /// `display.show_unencodable` (保存の文字コードで表せない文字に印を付ける。ADR-0064)
    pub show_unencodable: bool,
    /// `history.enabled` (保存の前のファイルをローカルの履歴に写す。ADR-0065)
    pub history_enabled: bool,
    /// `history.max_versions`
    pub history_max_versions: u32,
    /// `history.max_total` (バイト)
    pub history_max_total: u64,
    /// `undo.max_entries`
    pub undo_max_entries: usize,
    /// `undo.max_bytes`
    pub undo_max_bytes: u64,
    /// `swap.delay_ms`
    pub swap_delay_ms: u64,
    /// `swap.exclude`
    pub swap_exclude: Vec<String>,
    /// `swap.expire_days`
    pub swap_expire_days: u64,
    /// `swap.large_interval_s`
    pub swap_large_interval_s: u64,
    /// `cache.layout_screens`
    pub cache_layout_screens: u32,
    /// `cache.regex_bytes`
    pub cache_regex_bytes: u64,
    /// `ui.language`
    pub ui_language: UiLanguage,
    /// `display.theme` (v0.3。05 §5.3)
    pub theme: String,
    /// `syntax.enabled` (v0.3。04 §9)
    pub syntax_enabled: bool,
    /// `tree.width` (v0.3。05 §2.7)
    pub tree_width: u32,
    /// `tree.show_ignored` (v0.4。.gitignore などに当たるものも薄く出す。05 §2.7)
    pub tree_show_ignored: bool,
    /// `tree.show_hidden` (v0.6.5。名前が `.` で始まるものと OS の隠し属性のものも出す。05 §2.7.1)
    pub tree_show_hidden: bool,
    /// ツリーの並べ方 (`name`、`kind`、`modified`、`size`、逆は `-desc`。v0.6.5)
    pub tree_sort: String,
    /// `tree.exclude` (v0.3。05 §2.7)
    pub tree_exclude: Vec<String>,
    /// `[language.<名前>]` (v0.3。06 §6.5)。名前の順
    pub languages: BTreeMap<String, LanguageSettings>,
    /// `git.path` (v0.5。空なら PATH から探す。ユーザーの設定だけ。ADR-0069)
    pub git_path: String,
    /// `git.pull_divergent` (v0.6。`"ask"`、`"merge"`、`"rebase"`。04 §10.7.2)
    pub git_pull_divergent: String,
    /// `git.blame_width` (v0.6.1。blame の欄の桁数。05 §2.8.1)
    pub git_blame_width: u32,
    /// `git.fetch_prune` (v0.6.2。fetch で remote から消えたブランチを片付ける。04 §10.7.8)
    pub git_fetch_prune: bool,
    /// `update.check_on_start` (v0.5。ADR-0070)
    pub update_check_on_start: bool,
    /// `lsp.auto_completion` (v0.5。04 §11.3)
    pub lsp_auto_completion: bool,
    /// `lsp.signature_help` (関数の引数の案内を自動で出す。v0.6.14。04 §11.3.1)
    pub lsp_signature_help: bool,
    /// `[lsp.<言語>]` (v0.5。04 §11.1)
    pub lsp: BTreeMap<String, LspSettings>,
    /// `completion.words` (言語サーバーがない文書で、文書の中の単語を候補に出す。v0.6.17。04 §11.3.2)
    pub completion_words: bool,
    /// `completion.snippets` (スニペットを候補に出す。v0.6.17。04 §2.7)
    pub completion_snippets: bool,
    /// 利用者の定型文 (`snippets.toml`。フォルダのものが先)
    pub snippets: std::sync::Arc<Vec<crate::snippet::Snippet>>,
    /// `pro.*` (有償版のキー)。解釈しない。ユーザーの設定に書いた値だけが入る (ADR-0109)
    pub pro: BTreeMap<String, Value>,
}

/// 言語サーバーの設定 `[lsp.<言語>]` (04 §11.1)。書いていないキーは `None`。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LspSettings {
    /// `command` (ユーザーの設定だけ)
    pub command: Option<String>,
    /// `args` (ユーザーの設定だけ)
    pub args: Option<Vec<String>>,
    /// `enabled` (ユーザーの設定だけ)
    pub enabled: Option<bool>,
    /// `initialization_options` (JSON の文字列。信頼したワークスペースの設定でも書ける)
    pub initialization_options: Option<String>,
}

/// 言語ごとに変えられる設定 (06 §6.5)。書いていないキーは `None`。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LanguageSettings {
    /// `editor.eol_default`
    pub eol_default: Option<Eol>,
    /// `editor.tab_width`
    pub tab_width: Option<u32>,
    /// `editor.insert_spaces`
    pub insert_spaces: Option<bool>,
    /// `editor.auto_indent` (v0.6.8)
    pub auto_indent: Option<bool>,
    /// `editor.detect_indent` (v0.6.8)
    pub detect_indent: Option<bool>,
    /// `editor.trim_trailing_whitespace` (v0.6.9)
    pub trim_trailing_whitespace: Option<bool>,
    /// `editor.insert_final_newline` (v0.6.9)
    pub insert_final_newline: Option<bool>,
    /// `editor.auto_close` (v0.6.14)
    pub auto_close: Option<bool>,
    /// `editor.format_on_save` (v0.6.14)
    pub format_on_save: Option<bool>,
    /// `display.wrap`
    pub wrap: Option<bool>,
    /// `display.kinsoku`
    pub kinsoku: Option<bool>,
    /// `display.wrap_indent`
    pub wrap_indent: Option<bool>,
    /// `display.show_whitespace`
    pub show_whitespace: Option<bool>,
}

/// 1つの文書に効く設定 (既定、ユーザー、言語ごとを重ねた結果。06 §6.5)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocSettings {
    /// 新しい文書の改行
    pub eol_default: Eol,
    /// タブ文字の表示の幅
    pub tab_width: u32,
    /// Tab キーで空白を入れる
    pub insert_spaces: bool,
    /// Tab と Shift+Tab の段の幅 (設定では `tab_width` と同じ。v0.6.8、04 §2.1.1)
    pub indent_width: u32,
    /// 改行で字下げを引き継ぐ
    pub auto_indent: bool,
    /// 文書の中身から字下げを決める
    pub detect_indent: bool,
    /// 保存で行末の空白を消す
    pub trim_trailing_whitespace: bool,
    /// 保存で最後に改行を足す
    pub insert_final_newline: bool,
    /// 括弧と引用符の閉じる側も入れる
    pub auto_close: bool,
    /// 保存のときに整形する
    pub format_on_save: bool,
    /// 新しいビューで折り返すか
    pub wrap: bool,
    /// 禁則
    pub kinsoku: bool,
    /// 折り返しの続きの行の字下げをそろえる
    pub wrap_indent: bool,
    /// 新しいビューで空白を見せるか
    pub show_whitespace: bool,
}

impl DocSettings {
    /// 字下げの1段。
    pub fn indent_unit(&self) -> String {
        if self.insert_spaces {
            " ".repeat(self.indent_width.max(1) as usize)
        } else {
            "\t".into()
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            // Windows は CRLF、ほかは LF (06 §5、ADR-0066)
            eol_default: if cfg!(windows) { Eol::CrLf } else { Eol::Lf },
            tab_width: 4,
            insert_spaces: false,
            auto_indent: true,
            detect_indent: true,
            editorconfig: true,
            trim_trailing_whitespace: false,
            insert_final_newline: false,
            auto_close: true,
            format_on_save: false,
            table_auto: true,
            table_max_column_width: 40,
            current_line: true,
            match_brackets: true,
            diff_ignore_whitespace: false,
            highlight_word: true,
            session_recent_files: 50,
            ambiguous_width: AmbiguousWidth::Narrow,
            show_bidi_controls: true,
            show_zero_width: true,
            wrap: false,
            kinsoku: true,
            wrap_indent: true,
            show_whitespace: false,
            auto_reload: true,
            session_restore: true,
            show_unencodable: true,
            history_enabled: true,
            history_max_versions: 20,
            history_max_total: 200 * 1024 * 1024,
            undo_max_entries: 10_000,
            undo_max_bytes: 64 * 1024 * 1024,
            swap_delay_ms: 2000,
            swap_exclude: default_swap_exclude(),
            swap_expire_days: 30,
            swap_large_interval_s: 30,
            cache_layout_screens: 4,
            cache_regex_bytes: 8 * 1024 * 1024,
            ui_language: UiLanguage::Auto,
            theme: "default".into(),
            syntax_enabled: true,
            tree_width: 30,
            tree_exclude: vec![".git".into()],
            git_path: String::new(),
            git_pull_divergent: "ask".into(),
            git_blame_width: 28,
            git_fetch_prune: false,
            update_check_on_start: false,
            lsp_auto_completion: true,
            completion_words: true,
            completion_snippets: true,
            snippets: Default::default(),
            pro: BTreeMap::new(),
            lsp_signature_help: true,
            lsp: BTreeMap::new(),
            tree_show_ignored: true,
            tree_show_hidden: true,
            tree_sort: "name".into(),
            languages: BTreeMap::new(),
        }
    }
}

/// スワップを書かないファイルのパターンの既定 (ADR-0030)。
pub fn default_swap_exclude() -> Vec<String> {
    [
        ".env",
        ".env.*",
        "*.pem",
        "*.key",
        "*.p12",
        "*.pfx",
        "*.kdbx",
        "id_rsa",
        "id_ed25519",
        "*.gpg",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect()
}

impl Settings {
    /// 言語 (`None` は決まっていない) の文書に効く設定。言語ごとの値が勝つ (06 §6.5)。
    pub fn for_language(&self, language: Option<&str>) -> DocSettings {
        let base = DocSettings {
            eol_default: self.eol_default,
            tab_width: self.tab_width,
            insert_spaces: self.insert_spaces,
            indent_width: self.tab_width,
            auto_indent: self.auto_indent,
            detect_indent: self.detect_indent,
            trim_trailing_whitespace: self.trim_trailing_whitespace,
            insert_final_newline: self.insert_final_newline,
            auto_close: self.auto_close,
            format_on_save: self.format_on_save,
            wrap: self.wrap,
            kinsoku: self.kinsoku,
            wrap_indent: self.wrap_indent,
            show_whitespace: self.show_whitespace,
        };
        let Some(l) = language.and_then(|id| self.languages.get(id)) else {
            return base;
        };
        DocSettings {
            eol_default: l.eol_default.unwrap_or(base.eol_default),
            tab_width: l.tab_width.unwrap_or(base.tab_width),
            insert_spaces: l.insert_spaces.unwrap_or(base.insert_spaces),
            indent_width: l.tab_width.unwrap_or(base.indent_width),
            auto_indent: l.auto_indent.unwrap_or(base.auto_indent),
            detect_indent: l.detect_indent.unwrap_or(base.detect_indent),
            trim_trailing_whitespace: l
                .trim_trailing_whitespace
                .unwrap_or(base.trim_trailing_whitespace),
            insert_final_newline: l.insert_final_newline.unwrap_or(base.insert_final_newline),
            auto_close: l.auto_close.unwrap_or(base.auto_close),
            format_on_save: l.format_on_save.unwrap_or(base.format_on_save),
            wrap: l.wrap.unwrap_or(base.wrap),
            kinsoku: l.kinsoku.unwrap_or(base.kinsoku),
            wrap_indent: l.wrap_indent.unwrap_or(base.wrap_indent),
            show_whitespace: l.show_whitespace.unwrap_or(base.show_whitespace),
        }
    }

    /// 表示の設定 (言語の決まっていない文書のもの)。
    pub fn display_options(&self) -> DisplayOptions {
        self.display_options_for(&self.for_language(None))
    }

    /// 文書に効く設定から作る表示の設定。
    pub fn display_options_for(&self, doc: &DocSettings) -> DisplayOptions {
        DisplayOptions {
            tab_width: doc.tab_width.clamp(1, 16),
            ambiguous_wide: self.ambiguous_width == AmbiguousWidth::Wide,
            show_bidi_controls: self.show_bidi_controls,
            show_zero_width: self.show_zero_width,
            table: None,
        }
    }

    /// 設定に合わせた、端末のセルの幅で数える計測。
    pub fn cell_measure(&self) -> evo_text::layout::CellMeasure {
        evo_text::layout::CellMeasure {
            ambiguous_wide: self.ambiguous_width == AmbiguousWidth::Wide,
        }
    }

    /// ファイル名がスワップを書かないパターンに当たるか (ADR-0030)。
    pub fn is_swap_excluded(&self, file_name: &str) -> bool {
        let name = file_name.to_ascii_lowercase();
        self.swap_exclude
            .iter()
            .any(|p| glob_match(&p.to_ascii_lowercase(), &name))
    }
}

/// `*` と `?` だけを使う簡単なパターンの照合。
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ni));
            pi += 1;
        } else if let Some((sp, sn)) = star {
            pi = sp + 1;
            ni = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// `"64MB"` のような大きさを読む (`KB`、`MB`、`GB` と、単位のない数)。
pub fn parse_size(s: &str) -> Option<u64> {
    let s = s.trim();
    let upper = s.to_ascii_uppercase();
    let (num, mult) = if let Some(n) = upper.strip_suffix("GB") {
        (n, 1024 * 1024 * 1024)
    } else if let Some(n) = upper.strip_suffix("MB") {
        (n, 1024 * 1024)
    } else if let Some(n) = upper.strip_suffix("KB") {
        (n, 1024)
    } else if let Some(n) = upper.strip_suffix('B') {
        (n, 1)
    } else {
        (upper.as_str(), 1)
    };
    num.trim().parse::<u64>().ok()?.checked_mul(mult)
}

/// `tree.sort` の値として正しいか (v0.6.5)。
pub fn valid_tree_sort(v: &str) -> bool {
    matches!(
        v.trim_suffix("-desc"),
        "name" | "kind" | "modified" | "size"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("*.pem", "server.pem"));
        assert!(glob_match(".env", ".env"));
        assert!(glob_match(".env.*", ".env.local"));
        assert!(!glob_match("*.key", "keyboard.txt"));
        assert!(Settings::default().is_swap_excluded("Secret.KEY"));
    }

    #[test]
    fn language_overrides() {
        let mut s = Settings {
            tab_width: 8,
            ..Default::default()
        };
        s.languages.insert(
            "rust".into(),
            LanguageSettings {
                insert_spaces: Some(true),
                tab_width: Some(4),
                ..Default::default()
            },
        );
        let r = s.for_language(Some("rust"));
        assert!(r.insert_spaces);
        assert_eq!(r.tab_width, 4);
        assert_eq!(s.display_options_for(&r).tab_width, 4);
        // ほかの言語と、言語のない文書はユーザーの値
        assert_eq!(s.for_language(Some("python")).tab_width, 8);
        assert_eq!(s.for_language(None).tab_width, 8);
        assert!(!s.for_language(None).insert_spaces);
    }

    #[test]
    fn sizes() {
        assert_eq!(parse_size("64MB"), Some(64 * 1024 * 1024));
        assert_eq!(parse_size("8 kb"), Some(8 * 1024));
        assert_eq!(parse_size("100"), Some(100));
        assert_eq!(parse_size("x"), None);
    }
}

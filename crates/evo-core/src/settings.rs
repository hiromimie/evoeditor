//! 設定の型と既定値 (06 §6.4、ADR-0046)。TOML の読み込みは evo-app が行う (ADR-0048)。

use evo_text::Eol;
use evo_text::layout::DisplayOptions;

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
    /// `display.show_whitespace` (新しいビューの既定。ADR-0053)
    pub show_whitespace: bool,
    /// `files.auto_reload` (未保存の変更がない文書を尋ねずに読み直す。ADR-0053)
    pub auto_reload: bool,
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            eol_default: Eol::CrLf,
            tab_width: 4,
            insert_spaces: false,
            ambiguous_width: AmbiguousWidth::Narrow,
            show_bidi_controls: true,
            show_zero_width: true,
            wrap: false,
            kinsoku: true,
            show_whitespace: false,
            auto_reload: true,
            undo_max_entries: 10_000,
            undo_max_bytes: 64 * 1024 * 1024,
            swap_delay_ms: 2000,
            swap_exclude: default_swap_exclude(),
            swap_expire_days: 30,
            swap_large_interval_s: 30,
            cache_layout_screens: 4,
            cache_regex_bytes: 8 * 1024 * 1024,
            ui_language: UiLanguage::Auto,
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
    /// 表示の設定。
    pub fn display_options(&self) -> DisplayOptions {
        DisplayOptions {
            tab_width: self.tab_width.clamp(1, 16),
            ambiguous_wide: self.ambiguous_width == AmbiguousWidth::Wide,
            show_bidi_controls: self.show_bidi_controls,
            show_zero_width: self.show_zero_width,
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
    fn sizes() {
        assert_eq!(parse_size("64MB"), Some(64 * 1024 * 1024));
        assert_eq!(parse_size("8 kb"), Some(8 * 1024));
        assert_eq!(parse_size("100"), Some(100));
        assert_eq!(parse_size("x"), None);
    }
}

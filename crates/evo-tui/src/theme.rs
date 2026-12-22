//! テーマ (05 §5.3、ADR-0054。OQ-13)。
//!
//! スタイルの名前 (`syntax.keyword`、`diff.added` など) から、色と書体への対応を持つ。
//! ファイルを探して読むのは evo-app で、ここは読んだ値 ([`Value`]) を組み立てるだけにする
//! (境界には色の値を入れない。05 B1)。

use std::collections::BTreeMap;

use evo_ui::{Message, Value};

use crate::screen::{Color, Style};

/// 組み込みのテーマの名前 (落ち着いた暗い配色。05 §5.4、ADR-0059)。
pub const DEFAULT_THEME: &str = "default";

/// 組み込みの明るい配色のテーマの名前 (05 §5.4.1、ADR-0088)。
pub const LIGHT_THEME: &str = "light";

/// 組み込みの、端末の16色だけで作るテーマの名前 (05 §5.1、ADR-0059)。
pub const TERMINAL_THEME: &str = "terminal";

/// テーマの形式の版。
pub const THEME_VERSION: i64 = 1;

/// 1つのスタイルの指定。書いていない項目は `None` (下の層のまま)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThemeStyle {
    /// 文字の色
    pub fg: Option<Color>,
    /// 背景の色
    pub bg: Option<Color>,
    /// 太字
    pub bold: Option<bool>,
    /// 斜体
    pub italic: Option<bool>,
    /// 下線
    pub underline: Option<bool>,
}

impl ThemeStyle {
    /// 見た目に重ねる。背景があれば、反転をやめてその色で描く (ADR-0059)。
    pub fn apply(&self, s: &mut Style) {
        if let Some(c) = self.fg {
            s.fg = c;
        }
        if let Some(c) = self.bg {
            s.bg = c;
            s.reverse = false;
        }
        if let Some(b) = self.bold {
            s.bold = b;
        }
        if let Some(b) = self.italic {
            s.italic = b;
        }
        if let Some(b) = self.underline {
            s.underline = b;
        }
    }
}

/// テーマ。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Theme {
    styles: BTreeMap<String, ThemeStyle>,
}

impl Theme {
    /// 組み込みの `default` (24ビット色の落ち着いた暗い配色。05 §5.4、ADR-0059)。
    pub fn builtin() -> Self {
        Self::from_table(DEFAULT_STYLES)
    }

    /// 組み込みの `light` (明るい配色。05 §5.4.1、ADR-0088)。
    pub fn light() -> Self {
        Self::from_table(LIGHT_STYLES)
    }

    fn from_table(table: &[(&str, Option<u32>, Option<u32>, u8)]) -> Self {
        let mut t = Self::default();
        for (name, fg, bg, flags) in table {
            let st = ThemeStyle {
                fg: fg.map(hex),
                bg: bg.map(hex),
                bold: (flags & BOLD != 0).then_some(true),
                italic: (flags & ITALIC != 0).then_some(true),
                underline: (flags & UNDERLINE != 0).then_some(true),
            };
            t.styles.insert((*name).to_owned(), st);
        }
        t
    }

    /// 組み込みのテーマを名前で返す。組み込みでなければ `None`。
    pub fn builtin_named(name: &str) -> Option<Self> {
        match name {
            DEFAULT_THEME => Some(Self::builtin()),
            LIGHT_THEME => Some(Self::light()),
            TERMINAL_THEME => Some(Self::terminal()),
            _ => None,
        }
    }

    /// 組み込みの `terminal` (端末の16色だけ。地の色を塗らない。05 §5.1)。
    pub fn terminal() -> Self {
        use Color::{Blue, Cyan, Gray, Green, Magenta, Yellow};
        let fg = |c| ThemeStyle {
            fg: Some(c),
            ..Default::default()
        };
        let mut t = Self::default();
        for (name, st) in [
            (
                "syntax.keyword",
                ThemeStyle {
                    fg: Some(Blue),
                    bold: Some(true),
                    ..Default::default()
                },
            ),
            ("syntax.string", fg(Green)),
            ("syntax.character", fg(Green)),
            ("syntax.number", fg(Magenta)),
            ("syntax.constant", fg(Magenta)),
            (
                "syntax.comment",
                ThemeStyle {
                    fg: Some(Gray),
                    italic: Some(true),
                    ..Default::default()
                },
            ),
            ("syntax.function", fg(Cyan)),
            (
                "conflict.marker",
                ThemeStyle {
                    fg: Some(Magenta),
                    bold: Some(true),
                    ..Default::default()
                },
            ),
            // 対応する括弧 (v0.6.9)。カーソルのある行と置換の範囲は、16色では示さない
            (
                "bracket.match",
                ThemeStyle {
                    bold: Some(true),
                    underline: Some(true),
                    ..Default::default()
                },
            ),
            ("conflict.ours", fg(Green)),
            ("conflict.base", fg(Yellow)),
            ("conflict.theirs", fg(Cyan)),
            ("syntax.type", fg(Yellow)),
            ("syntax.attribute", fg(Magenta)),
            ("syntax.tag", fg(Blue)),
            ("syntax.label", fg(Magenta)),
            (
                "syntax.markup.heading",
                ThemeStyle {
                    fg: Some(Blue),
                    bold: Some(true),
                    ..Default::default()
                },
            ),
            (
                "syntax.markup.link",
                ThemeStyle {
                    fg: Some(Cyan),
                    underline: Some(true),
                    ..Default::default()
                },
            ),
        ] {
            t.styles.insert(name.to_owned(), st);
        }
        t
    }

    /// 画面全体の地の色 (`ui.text`)。端末の既定の色 (`Color::Default`) をこれに置き換える。
    /// テーマになければ端末の既定のまま。
    pub fn base(&self) -> (Color, Color) {
        let st = self.styles.get("ui.text").copied().unwrap_or_default();
        (
            st.fg.unwrap_or(Color::Default),
            st.bg.unwrap_or(Color::Default),
        )
    }

    /// 名前のスタイル。なければ最後の `.` から後ろを外して探す (05 §5.3)。
    pub fn lookup(&self, name: &str) -> Option<&ThemeStyle> {
        let mut n = name;
        loop {
            if let Some(s) = self.styles.get(n) {
                return Some(s);
            }
            n = &n[..n.rfind('.')?];
        }
    }

    /// テーマのファイルの中身を、元にするものから順に重ねて作る。`base` は一番下に置く
    /// 組み込みのテーマの名前 (知らない名前なら `default`)。`chain` は (名前, 中身) の列で、
    /// 最初が一番の元。誤りは警告にして、読めた分だけを使う。
    pub fn build(base: &str, chain: &[(String, Value)]) -> (Self, Vec<Message>) {
        let mut t = Self::builtin_named(base).unwrap_or_else(Self::builtin);
        let mut warnings = Vec::new();
        for (name, v) in chain {
            t.layer(name, v, &mut warnings);
        }
        (t, warnings)
    }

    fn layer(&mut self, file: &str, v: &Value, w: &mut Vec<Message>) {
        let bad = |key: &str| {
            Message::new("theme-bad-value")
                .arg("theme", file)
                .arg("key", key)
        };
        let Some(obj) = v.as_object() else {
            w.push(bad("*"));
            return;
        };
        for (k, v) in obj {
            match k.as_str() {
                "version" => {
                    if v.as_i64() != Some(THEME_VERSION) {
                        w.push(bad("version"));
                    }
                }
                "inherits" => {}
                "styles" => {
                    let Some(styles) = v.as_object() else {
                        w.push(bad("styles"));
                        continue;
                    };
                    for (name, v) in styles {
                        if !is_style_name(name) {
                            w.push(bad(name));
                            continue;
                        }
                        match parse_style(v) {
                            Some(st) => {
                                // 同じ名前は上の層が項目ごとに勝つ
                                let e = self.styles.entry(name.clone()).or_default();
                                *e = merge(*e, st);
                            }
                            None => w.push(bad(name)),
                        }
                    }
                }
                other => w.push(bad(other)),
            }
        }
    }
}

const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const UNDERLINE: u8 = 4;

/// 組み込みの `default` の色 (05 §5.4)。(名前, 前景, 背景, 書体)。
/// 色の対比 (NFR-403) は下の試験で確かめる。
const DEFAULT_STYLES: &[(&str, Option<u32>, Option<u32>, u8)] = &[
    // 画面の部品
    ("ui.text", Some(0xcdc8d6), Some(0x221f2b), 0),
    ("ui.gutter", Some(0x756f84), None, 0),
    ("ui.gutter.blame", Some(0x958fa3), None, 0),
    ("ui.gutter.current", Some(0xb7a6d6), None, 0),
    ("ui.nontext", Some(0x403a4d), None, 0),
    ("ui.separator", Some(0x3d3749), None, 0),
    ("ui.tabbar", Some(0x958fa3), Some(0x2a2633), 0),
    ("ui.tab.active", Some(0xe2dee9), Some(0x221f2b), 0),
    ("ui.statusbar", Some(0xd8d2e2), Some(0x3a3150), 0),
    ("ui.menubar", Some(0xcdc8d6), Some(0x2d2838), 0),
    ("ui.menubar.open", Some(0xf0edf5), Some(0x4a3d66), BOLD),
    ("ui.menu", Some(0xcdc8d6), Some(0x2d2838), 0),
    ("ui.menu.selected", Some(0xf0edf5), Some(0x4a3d66), 0),
    ("ui.palette", Some(0xcdc8d6), Some(0x2d2838), 0),
    ("ui.palette.selected", Some(0xf0edf5), Some(0x4a3d66), 0),
    ("ui.popup", Some(0xcdc8d6), Some(0x2d2838), 0),
    ("ui.popup.selected", Some(0xf0edf5), Some(0x4a3d66), 0),
    ("ui.popup.detail", Some(0x9a93a8), Some(0x2d2838), 0),
    ("ui.popup.code", Some(0xb7a6d6), Some(0x2d2838), 0),
    ("ui.tree", Some(0xbdb7c9), Some(0x1d1a25), 0),
    ("ui.tree.title", Some(0xb7a6d6), None, BOLD),
    (
        "ui.tree.title.focused",
        Some(0xf0edf5),
        Some(0x6a579e),
        BOLD,
    ),
    ("ui.tree.focused", None, Some(0x2a2440), 0),
    ("ui.tree.selected", Some(0xf0edf5), Some(0x54467a), 0),
    (
        "ui.tree.selected.inactive",
        Some(0xcdc8d6),
        Some(0x2d2838),
        0,
    ),
    ("ui.tree.dim", Some(0x756f84), None, 0),
    ("ui.hint", Some(0x958fa3), None, 0),
    ("ui.key", Some(0xa99bd0), None, 0),
    ("ui.field", None, Some(0x2a2633), 0),
    ("ui.choice.selected", Some(0xf0edf5), Some(0x4a3d66), 0),
    ("ui.scrollbar", None, Some(0x2a2633), 0),
    ("ui.scrollbar.thumb", None, Some(0x4a3d66), 0),
    ("ui.notice.error", Some(0xde8686), None, BOLD),
    ("ui.notice.warning", Some(0xd6b56e), None, BOLD),
    // 装飾
    ("selection", None, Some(0x3a3350), 0),
    ("ui.cursor.secondary", Some(0x221f2b), Some(0xa99bd0), 0),
    // v0.6.9 (05 §2.13)
    ("current_line", None, Some(0x282433), 0),
    ("bracket.match", Some(0xf2eefa), Some(0x574a72), BOLD),
    ("search.scope", None, Some(0x1c2737), 0),
    ("search.match", Some(0xe6dcc0), Some(0x574a33), 0),
    ("search.current", Some(0x221f2b), Some(0xc9a46a), BOLD),
    ("whitespace", Some(0x4d4759), None, 0),
    ("control", Some(0x8fbcc0), None, 0),
    ("control.bidi", Some(0xffffff), Some(0xa04848), BOLD),
    (
        "diagnostic.unencodable",
        Some(0xf2d6d6),
        Some(0x6a2f3a),
        UNDERLINE,
    ),
    ("diff.added", Some(0xa3bf8a), None, 0),
    ("diff.removed", Some(0xde8686), None, 0),
    ("diff.changed", Some(0xd6b56e), None, 0),
    ("diff.inline.added", Some(0xdbe8cf), Some(0x36472f), BOLD),
    ("diff.inline.removed", Some(0xf2d6d6), Some(0x55323a), BOLD),
    ("diff.inline.changed", Some(0xece3c8), Some(0x4d4532), BOLD),
    // 言語サーバーの診断 (v0.5。05 §2.9)
    ("diagnostic.error", Some(0xde8686), None, UNDERLINE),
    ("diagnostic.warning", Some(0xd6b56e), None, UNDERLINE),
    ("diagnostic.info", None, None, UNDERLINE),
    ("diagnostic.gutter.error", Some(0xde8686), None, BOLD),
    ("diagnostic.gutter.warning", Some(0xd6b56e), None, BOLD),
    ("diagnostic.gutter.info", Some(0x9a93a8), None, 0),
    ("diff.gutter.added", Some(0xa3bf8a), None, 0),
    ("diff.gutter.removed", Some(0xde8686), None, 0),
    ("diff.gutter.modified", Some(0xd6b56e), None, 0),
    ("tree.git.modified", Some(0xd6b56e), None, 0),
    ("tree.git.added", Some(0xa3bf8a), None, 0),
    ("tree.git.untracked", Some(0xa3bf8a), None, 0),
    ("tree.git.conflicted", Some(0xde8686), None, 0),
    ("tree.git.contains", Some(0xc9a46a), None, 0),
    ("tree.git.submodule", Some(0x8fb3c9), None, 0),
    ("suggestion", Some(0x756f84), None, 0),
    // 競合の塊 (v0.6。ADR-0076)。行の地の色で側を分ける
    ("conflict.marker", Some(0xd8cdf0), Some(0x4a3d66), BOLD),
    ("conflict.ours", None, Some(0x283528), 0),
    ("conflict.base", None, Some(0x36322a), 0),
    ("conflict.theirs", None, Some(0x26304a), 0),
    // 構文
    ("syntax.keyword", Some(0xc39ad6), None, 0),
    ("syntax.string", Some(0xa3bf8a), None, 0),
    ("syntax.string.escape", Some(0xc9a46a), None, 0),
    ("syntax.character", Some(0xa3bf8a), None, 0),
    ("syntax.number", Some(0xd6a07a), None, 0),
    ("syntax.constant", Some(0xd6a07a), None, 0),
    ("syntax.comment", Some(0x908aa0), None, ITALIC),
    ("syntax.function", Some(0x8fa3d9), None, 0),
    ("syntax.type", Some(0xd0b880), None, 0),
    ("syntax.property", Some(0xb8b0dc), None, 0),
    ("syntax.attribute", Some(0xd29bc0), None, 0),
    ("syntax.label", Some(0xd29bc0), None, 0),
    ("syntax.tag", Some(0xd6919a), None, 0),
    ("syntax.markup.heading", Some(0xa99bd0), None, BOLD),
    ("syntax.markup.link", Some(0x8fbcc0), None, UNDERLINE),
];

/// 組み込みの `light` の色 (05 §5.4.1、ADR-0088)。名前と書体は `DEFAULT_STYLES` と同じ。
const LIGHT_STYLES: &[(&str, Option<u32>, Option<u32>, u8)] = &[
    ("ui.text", Some(0x2f2a3a), Some(0xfaf8fc), 0),
    ("ui.gutter", Some(0x8a8398), None, 0),
    ("ui.gutter.blame", Some(0x6b647a), None, 0),
    ("ui.gutter.current", Some(0x5b4491), None, 0),
    ("ui.nontext", Some(0xcfc8dc), None, 0),
    ("ui.separator", Some(0xd5cee2), None, 0),
    ("ui.tabbar", Some(0x5f586d), Some(0xebe6f3), 0),
    ("ui.tab.active", Some(0x2f2a3a), Some(0xfaf8fc), 0),
    ("ui.statusbar", Some(0x2f2a3a), Some(0xd9cff0), 0),
    ("ui.menubar", Some(0x2f2a3a), Some(0xebe6f3), 0),
    ("ui.menubar.open", Some(0x241d33), Some(0xcdbff0), BOLD),
    ("ui.menu", Some(0x2f2a3a), Some(0xf1edf7), 0),
    ("ui.menu.selected", Some(0x241d33), Some(0xcdbff0), 0),
    ("ui.palette", Some(0x2f2a3a), Some(0xf1edf7), 0),
    ("ui.palette.selected", Some(0x241d33), Some(0xcdbff0), 0),
    ("ui.popup", Some(0x2f2a3a), Some(0xf1edf7), 0),
    ("ui.popup.selected", Some(0x241d33), Some(0xcdbff0), 0),
    ("ui.popup.detail", Some(0x5f586d), Some(0xf1edf7), 0),
    ("ui.popup.code", Some(0x5b4491), Some(0xf1edf7), 0),
    ("ui.tree", Some(0x3b3547), Some(0xf3eff8), 0),
    ("ui.tree.title", Some(0x5b4491), None, BOLD),
    (
        "ui.tree.title.focused",
        Some(0xffffff),
        Some(0x6a579e),
        BOLD,
    ),
    ("ui.tree.focused", None, Some(0xe9e2f5), 0),
    ("ui.tree.selected", Some(0x241d33), Some(0xcdbff0), 0),
    (
        "ui.tree.selected.inactive",
        Some(0x2f2a3a),
        Some(0xe2dbee),
        0,
    ),
    ("ui.tree.dim", Some(0x7b748a), None, 0),
    ("ui.hint", Some(0x5f586d), None, 0),
    ("ui.key", Some(0x5b4491), None, 0),
    ("ui.field", None, Some(0xebe6f3), 0),
    ("ui.choice.selected", Some(0x241d33), Some(0xcdbff0), 0),
    ("ui.scrollbar", None, Some(0xebe6f3), 0),
    ("ui.scrollbar.thumb", None, Some(0xbfb2dc), 0),
    ("ui.notice.error", Some(0xa3262e), None, BOLD),
    ("ui.notice.warning", Some(0x7a5200), None, BOLD),
    ("selection", None, Some(0xd8ccf2), 0),
    ("ui.cursor.secondary", Some(0xfaf8fc), Some(0x6a579e), 0),
    ("current_line", None, Some(0xf1edf7), 0),
    ("bracket.match", Some(0x241d33), Some(0xcdbff0), BOLD),
    ("search.scope", None, Some(0xe6eef8), 0),
    ("search.match", Some(0x3a2f10), Some(0xf3dfa0), 0),
    ("search.current", Some(0x241a05), Some(0xeba94a), BOLD),
    ("whitespace", Some(0xc3bbd3), None, 0),
    ("control", Some(0x1f6a70), None, 0),
    ("control.bidi", Some(0xffffff), Some(0xa04848), BOLD),
    (
        "diagnostic.unencodable",
        Some(0x6a1420),
        Some(0xf6d0d4),
        UNDERLINE,
    ),
    ("diff.added", Some(0x3d6b1f), None, 0),
    ("diff.removed", Some(0xa3262e), None, 0),
    ("diff.changed", Some(0x7a5200), None, 0),
    ("diff.inline.added", Some(0x1f3a0c), Some(0xc9e6b4), BOLD),
    ("diff.inline.removed", Some(0x5a1018), Some(0xf4c6ca), BOLD),
    ("diff.inline.changed", Some(0x4a3500), Some(0xf3e0a6), BOLD),
    ("diagnostic.error", Some(0xa3262e), None, UNDERLINE),
    ("diagnostic.warning", Some(0x7a5200), None, UNDERLINE),
    ("diagnostic.info", None, None, UNDERLINE),
    ("diagnostic.gutter.error", Some(0xa3262e), None, BOLD),
    ("diagnostic.gutter.warning", Some(0x7a5200), None, BOLD),
    ("diagnostic.gutter.info", Some(0x5f586d), None, 0),
    ("diff.gutter.added", Some(0x3d6b1f), None, 0),
    ("diff.gutter.removed", Some(0xa3262e), None, 0),
    ("diff.gutter.modified", Some(0x7a5200), None, 0),
    ("tree.git.modified", Some(0x7a5200), None, 0),
    ("tree.git.added", Some(0x3d6b1f), None, 0),
    ("tree.git.untracked", Some(0x3d6b1f), None, 0),
    ("tree.git.conflicted", Some(0xa3262e), None, 0),
    ("tree.git.contains", Some(0x85500c), None, 0),
    ("tree.git.submodule", Some(0x245f80), None, 0),
    ("suggestion", Some(0x8a8398), None, 0),
    ("conflict.marker", Some(0x241d33), Some(0xcdbff0), BOLD),
    ("conflict.ours", None, Some(0xe2f1da), 0),
    ("conflict.base", None, Some(0xf5eed8), 0),
    ("conflict.theirs", None, Some(0xdde7f8), 0),
    ("syntax.keyword", Some(0x7d2f9e), None, 0),
    ("syntax.string", Some(0x3d6b1f), None, 0),
    ("syntax.string.escape", Some(0x85500c), None, 0),
    ("syntax.character", Some(0x3d6b1f), None, 0),
    ("syntax.number", Some(0x994a12), None, 0),
    ("syntax.constant", Some(0x994a12), None, 0),
    ("syntax.comment", Some(0x6b647a), None, ITALIC),
    ("syntax.function", Some(0x2f51a8), None, 0),
    ("syntax.type", Some(0x755700), None, 0),
    ("syntax.property", Some(0x54489c), None, 0),
    ("syntax.attribute", Some(0x97307a), None, 0),
    ("syntax.label", Some(0x97307a), None, 0),
    ("syntax.tag", Some(0xa0304a), None, 0),
    ("syntax.markup.heading", Some(0x5b4491), None, BOLD),
    ("syntax.markup.link", Some(0x1f6a70), None, UNDERLINE),
];

fn hex(n: u32) -> Color {
    Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

fn merge(lower: ThemeStyle, upper: ThemeStyle) -> ThemeStyle {
    ThemeStyle {
        fg: upper.fg.or(lower.fg),
        bg: upper.bg.or(lower.bg),
        bold: upper.bold.or(lower.bold),
        italic: upper.italic.or(lower.italic),
        underline: upper.underline.or(lower.underline),
    }
}

/// スタイルの名前として使えるか (英小文字、数字、`_`、`-`、`.`)。
fn is_style_name(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.')
        })
}

fn parse_style(v: &Value) -> Option<ThemeStyle> {
    let obj = v.as_object()?;
    let mut st = ThemeStyle::default();
    for (k, v) in obj {
        match k.as_str() {
            "fg" => st.fg = Some(parse_color(v.as_str()?)?),
            "bg" => st.bg = Some(parse_color(v.as_str()?)?),
            "bold" => st.bold = Some(v.as_bool()?),
            "italic" => st.italic = Some(v.as_bool()?),
            "underline" => st.underline = Some(v.as_bool()?),
            _ => return None,
        }
    }
    Some(st)
}

/// 色の名前か `#rrggbb` を読む。
pub fn parse_color(s: &str) -> Option<Color> {
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        return Some(Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8));
    }
    Some(match s {
        "default" => Color::Default,
        "black" => Color::Black,
        "red" => Color::Red,
        "green" => Color::Green,
        "yellow" => Color::Yellow,
        "blue" => Color::Blue,
        "magenta" => Color::Magenta,
        "cyan" => Color::Cyan,
        "white" => Color::Ansi(7),
        "bright_black" => Color::Gray,
        "bright_red" => Color::Ansi(9),
        "bright_green" => Color::Ansi(10),
        "bright_yellow" => Color::Ansi(11),
        "bright_blue" => Color::Ansi(12),
        "bright_magenta" => Color::Ansi(13),
        "bright_cyan" => Color::Ansi(14),
        "bright_white" => Color::White,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(pairs: &[(&str, Value)]) -> Value {
        Value::object(pairs.iter().map(|(k, v)| (*k, v.clone())))
    }

    #[test]
    fn lookup_falls_back_by_dots() {
        let t = Theme::terminal();
        assert_eq!(
            t.lookup("syntax.keyword.control").and_then(|s| s.fg),
            Some(Color::Blue)
        );
        assert!(t.lookup("syntax.variable").is_none());
        assert!(t.lookup("selection").is_none());
    }

    #[test]
    fn layers_and_warnings() {
        let user = obj(&[
            ("version", Value::Int(1)),
            ("inherits", Value::from("default")),
            (
                "styles",
                obj(&[
                    (
                        "syntax.keyword",
                        obj(&[("fg", Value::from("#ff8000")), ("bold", Value::Bool(false))]),
                    ),
                    ("syntax.string", obj(&[("fg", Value::from("purple"))])),
                    ("Bad Name", obj(&[("fg", Value::from("red"))])),
                ]),
            ),
            ("extra", Value::Int(1)),
        ]);
        let (t, w) = Theme::build(TERMINAL_THEME, &[("mine".into(), user)]);
        let k = t.lookup("syntax.keyword").unwrap();
        assert_eq!(k.fg, Some(Color::Rgb(0xff, 0x80, 0)));
        assert_eq!(k.bold, Some(false));
        // 読めない色は警告して、組み込みのまま
        assert_eq!(t.lookup("syntax.string").unwrap().fg, Some(Color::Green));
        let keys: Vec<_> = w
            .iter()
            .map(|m| match &m.args[1].1 {
                evo_ui::MessageArg::Str(s) => s.clone(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(keys, ["extra", "Bad Name", "syntax.string"]);
    }

    #[test]
    fn builtin_names_and_base() {
        assert_eq!(
            Theme::builtin().base(),
            (hex(0xcdc8d6), hex(0x221f2b)),
            "default は地の色を持つ"
        );
        assert_eq!(Theme::terminal().base(), (Color::Default, Color::Default));
        assert!(Theme::builtin_named("nope").is_none());
        // 知らない名前を一番下に置こうとしたら default
        let (t, _) = Theme::build("nope", &[]);
        assert_eq!(t, Theme::builtin());
    }

    /// 背景のある項目は反転をやめる (ADR-0059)。
    #[test]
    fn bg_cancels_reverse() {
        let mut s = Style::reversed();
        ThemeStyle {
            bg: Some(Color::Blue),
            ..Default::default()
        }
        .apply(&mut s);
        assert!(!s.reverse);
        let mut s = Style::reversed();
        ThemeStyle {
            fg: Some(Color::Blue),
            ..Default::default()
        }
        .apply(&mut s);
        assert!(s.reverse);
    }

    fn luminance(c: Color) -> f64 {
        let Color::Rgb(r, g, b) = c else {
            panic!("default は24ビット色で書く: {c:?}")
        };
        let f = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
    }

    fn contrast(a: Color, b: Color) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// 組み込みのテーマの色の対比 (NFR-403、05 §5.4、§5.4.1)。本文と構文は 4.5 以上、補助は 3 以上。
    #[test]
    fn builtins_have_enough_contrast() {
        // 名前の一覧は同じ
        assert!(
            Theme::builtin()
                .styles
                .keys()
                .eq(Theme::light().styles.keys())
        );
        for t in [Theme::builtin(), Theme::light()] {
            enough_contrast(&t);
        }
    }

    fn enough_contrast(t: &Theme) {
        let (text, ground) = t.base();
        for (name, st) in &t.styles {
            let Some(fg) = st.fg else { continue };
            let bg = st.bg.unwrap_or(match name.as_str() {
                n if n.starts_with("ui.tree.") => t.styles["ui.tree"].bg.unwrap(),
                _ => ground,
            });
            let min = match name.as_str() {
                // 目立たせないもの
                "ui.nontext" | "ui.separator" | "whitespace" => continue,
                "ui.gutter" | "ui.gutter.blame" | "ui.tree.dim" | "suggestion" => 3.0,
                _ => 4.5,
            };
            let c = contrast(fg, bg);
            assert!(c >= min, "{name}: 対比 {c:.2} < {min}");
        }
        // フォーカスのあるツリーの地の上 (名前、Git の印、薄い行)
        let on = t.styles["ui.tree.focused"].bg.unwrap();
        for (name, st) in &t.styles {
            let min = match name.as_str() {
                "ui.tree.dim" => 3.0,
                "ui.tree" | "ui.hint" | "tree.marked" => 4.5,
                n if n.starts_with("tree.git.") => 4.5,
                _ => continue,
            };
            let Some(fg) = st.fg else { continue };
            let c = contrast(fg, on);
            assert!(
                c >= min,
                "{name}: フォーカスのあるツリーで対比 {c:.2} < {min}"
            );
        }
        // 選択の上の本文
        let sel = t.styles["selection"].bg.unwrap();
        assert!(contrast(text, sel) >= 4.5);
        // 地の色だけを変える装飾の上の、本文と構文 (v0.6.9)
        for ground in ["current_line", "search.scope"] {
            let bg = t.styles[ground].bg.unwrap();
            for (name, st) in &t.styles {
                let Some(fg) = st.fg.filter(|_| name.starts_with("syntax.")) else {
                    continue;
                };
                let c = contrast(fg, bg);
                assert!(c >= 4.5, "{ground} の上の {name}: 対比 {c:.2}");
            }
            assert!(contrast(text, bg) >= 4.5);
        }
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("bright_white"), Some(Color::White));
        assert_eq!(parse_color("#0a0B0c"), Some(Color::Rgb(10, 11, 12)));
        assert_eq!(parse_color("#fff"), None);
        assert_eq!(parse_color("pink"), None);
    }
}

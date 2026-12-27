//! テーマ (05 §5.3、ADR-0054。OQ-13)。
//!
//! スタイルの名前 (`syntax.keyword`、`diff.added` など) から、色と書体への対応を持つ。
//! ファイルを探して読むのは evo-app で、ここは読んだ値 ([`Value`]) を組み立てるだけにする
//! (境界には色の値を入れない。05 B1)。

use std::collections::BTreeMap;

use evo_ui::{Message, Value};

use crate::screen::{Color, Style};

mod palette;

use palette::Palette;

/// 既定のテーマの名前 (落ち着いた暗い配色。05 §5.4、ADR-0059)。
pub const DEFAULT_THEME: &str = "default";

/// 組み込みの、端末の16色だけで作るテーマの名前 (05 §5.1、ADR-0059)。
pub const TERMINAL_THEME: &str = "terminal";

/// 24ビット色で作る組み込みのテーマ (05 §5.4、ADR-0089)。
const PALETTES: &[(&str, Palette)] = &[
    (DEFAULT_THEME, Palette::DEFAULT),
    ("midnight", Palette::MIDNIGHT),
    ("forest", Palette::FOREST),
    ("graphite", Palette::GRAPHITE),
    ("light", Palette::LIGHT),
    ("paper", Palette::PAPER),
    ("mist", Palette::MIST),
    ("contrast-dark", Palette::CONTRAST_DARK),
    ("contrast-light", Palette::CONTRAST_LIGHT),
];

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
        Self::from_palette(&Palette::DEFAULT)
    }

    fn from_palette(p: &Palette) -> Self {
        let mut t = Self::default();
        for (name, fg, bg, flags) in p.styles() {
            let st = ThemeStyle {
                fg: fg.map(hex),
                bg: bg.map(hex),
                bold: (flags & BOLD != 0).then_some(true),
                italic: (flags & ITALIC != 0).then_some(true),
                underline: (flags & UNDERLINE != 0).then_some(true),
            };
            t.styles.insert(name.to_owned(), st);
        }
        t
    }

    /// 組み込みのテーマを名前で返す。組み込みでなければ `None`。
    pub fn builtin_named(name: &str) -> Option<Self> {
        if name == TERMINAL_THEME {
            return Some(Self::terminal());
        }
        PALETTES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, p)| Self::from_palette(p))
    }

    /// 組み込みのテーマの名前。
    pub fn builtin_names() -> impl Iterator<Item = &'static str> {
        PALETTES.iter().map(|(n, _)| *n).chain([TERMINAL_THEME])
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
            // カーソルのある名前と同じ名前 (v0.6.21)
            (
                "word.match",
                ThemeStyle {
                    underline: Some(true),
                    ..Default::default()
                },
            ),
            // スニペットの、まだ移っていない埋める所 (v0.6.17)
            (
                "snippet.stop",
                ThemeStyle {
                    fg: Some(Cyan),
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
                                // 本文の地だけを変えたテーマで、フォーカスのない区画に下の層の地が
                                // 残ると、文字が読めなくなることがある
                                if name == "ui.text"
                                    && st.bg.is_some()
                                    && !styles.contains_key("ui.text.inactive")
                                {
                                    self.styles.remove("ui.text.inactive");
                                }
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

    /// 本文の地だけを変えたテーマは、フォーカスのない区画にもその地を使う。
    #[test]
    fn inactive_ground_follows_text() {
        let build = |styles: &[(&str, Value)]| {
            Theme::build(
                "default",
                &[("mine".into(), obj(&[("styles", obj(styles))]))],
            )
            .0
        };
        let white = || obj(&[("bg", Value::from("#ffffff"))]);
        let gray = || obj(&[("bg", Value::from("#dddddd"))]);
        let inactive = |t: &Theme| t.lookup("ui.text.inactive").unwrap().bg;
        assert_eq!(
            inactive(&build(&[("ui.text", white())])),
            Some(hex(0xffffff))
        );
        let both = [("ui.text", white()), ("ui.text.inactive", gray())];
        assert_eq!(inactive(&build(&both)), Some(hex(0xdddddd)));
        // 地に触れないテーマでは、組み込みのまま
        let fg = obj(&[("fg", Value::from("#ffffff"))]);
        assert_eq!(
            inactive(&build(&[("ui.text", fg)])),
            Some(hex(Palette::DEFAULT.panel))
        );
    }

    #[test]
    fn builtin_names_and_base() {
        assert_eq!(
            Theme::builtin().base(),
            (hex(Palette::DEFAULT.text), hex(Palette::DEFAULT.ground)),
            "default は地の色を持つ"
        );
        assert_eq!(Theme::terminal().base(), (Color::Default, Color::Default));
        assert!(Theme::builtin_named("nope").is_none());
        assert!(Theme::builtin_names().all(|n| Theme::builtin_named(n).is_some()));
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

    /// 組み込みのテーマの色の対比 (NFR-403、05 §5.4)。本文と構文は 4.5 以上、補助は 3 以上。
    /// 高コントラストのテーマは 7 以上と 4.5 以上。
    #[test]
    fn builtins_have_enough_contrast() {
        for (name, p) in PALETTES {
            let high = name.starts_with("contrast-");
            enough_contrast(
                name,
                &Theme::from_palette(p),
                if high { 7.0 } else { 4.5 },
                if high { 4.5 } else { 3.0 },
            );
        }
    }

    fn enough_contrast(theme: &str, t: &Theme, body: f64, aid: f64) {
        let (text, ground) = t.base();
        let bg = |name: &str| t.styles[name].bg.unwrap();
        let check = |name: &str, fg: Color, on: &str, ground: Color, min: f64| {
            let c = contrast(fg, ground);
            assert!(c >= min, "{theme}: {on} の上の {name}: 対比 {c:.2} < {min}");
        };
        for (name, st) in &t.styles {
            let Some(fg) = st.fg else { continue };
            let min = match name.as_str() {
                // 目立たせないもの
                "ui.nontext" | "ui.separator" | "whitespace" => continue,
                "ui.gutter" | "suggestion" | "ui.disabled" | "table.separator" => aid,
                _ => body,
            };
            // 地を持つものはその上、持たないものは出る面の上
            let grounds: Vec<(&str, Color)> = match (st.bg, name.as_str()) {
                (Some(b), _) => vec![("自分の地", b)],
                (None, n) if n.starts_with("ui.tree.") || n.starts_with("tree.") => vec![
                    ("ui.tree", bg("ui.tree")),
                    ("ui.tree.focused", bg("ui.tree.focused")),
                ],
                (None, n) if n.starts_with("ui.notice.") => vec![("ui.panel", bg("ui.panel"))],
                (None, "ui.disabled") => vec![("ui.panel", bg("ui.panel"))],
                (None, "ui.hint" | "ui.key") => vec![
                    ("ui.text", ground),
                    ("ui.panel", bg("ui.panel")),
                    ("ui.tree.focused", bg("ui.tree.focused")),
                ],
                _ => vec![("ui.text", ground), ("current_line", bg("current_line"))],
            };
            for (on, g) in grounds {
                check(name, fg, on, g, min);
            }
        }
        // 地の色だけを変える装飾の上の、本文と構文
        for on in [
            "selection",
            "word.match",
            "search.scope",
            "conflict.ours",
            "conflict.base",
            "conflict.theirs",
            "ui.text.inactive",
            "ui.field",
            "ui.field.active",
        ] {
            check("ui.text", text, on, bg(on), body);
            for (name, st) in &t.styles {
                if !name.starts_with("syntax.") || on.starts_with("ui.") {
                    continue;
                }
                let min = if name == "syntax.comment" { 3.0 } else { 4.5 };
                check(name, st.fg.unwrap(), on, bg(on), min);
            }
        }
    }

    /// フォーカスの塗りは、周りの面との対比が 3 以上で、どの部品でも同じ色 (05 §5.5、ADR-0089)。
    #[test]
    fn focus_is_visible() {
        for (name, p) in PALETTES {
            let t = Theme::from_palette(p);
            for around in ["ui.text", "ui.tree", "ui.tree.focused", "ui.panel"] {
                let c = contrast(hex(p.focus), t.styles[around].bg.unwrap());
                assert!(c >= 3.0, "{name}: {around} とフォーカスの対比 {c:.2}");
            }
            for part in [
                "ui.tab.focused",
                "ui.tree.selected",
                "ui.menu.selected",
                "ui.palette.selected",
                "ui.popup.selected",
                "ui.choice.selected",
                "ui.field.label",
                "list.current",
            ] {
                assert_eq!(t.styles[part].bg, Some(hex(p.focus)), "{name}: {part}");
            }
        }
    }

    /// 256色に置き換えても、文字とフォーカスが見え、地の色が別の色みに化けない。
    #[test]
    fn readable_in_256_colors() {
        let to256 = |c: u32| {
            let [r, g, b] = [16, 8, 0].map(|s| (c >> s & 0xff) as u8);
            let (r, g, b) = crate::screen::ansi256(crate::screen::nearest256(r, g, b));
            u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
        };
        for (name, p) in PALETTES {
            for on in [p.ground, p.panel, p.bar, p.raised] {
                let (text, on2) = (hex(to256(p.text)), to256(on));
                let c = contrast(text, hex(on2));
                assert!(c >= 7.0, "{name}: {on:06x} の上の本文 {c:.2}");
                let c = contrast(hex(to256(p.accent)), hex(on2));
                assert!(c >= 4.0, "{name}: {on:06x} の上のアクセント {c:.2}");
                assert!(chroma(on2) < 0.03, "{name}: {on:06x} が {on2:06x} になる");
            }
            assert_ne!(to256(p.ground), to256(p.panel), "{name}: フォーカスの面");
            for other in [p.ground, p.line, p.select] {
                assert_ne!(to256(p.word), to256(other), "{name}: 同じ名前の地");
            }
            let c = contrast(hex(to256(p.text)), hex(to256(p.word)));
            assert!(c >= 4.5, "{name}: 同じ名前の上の本文 {c:.2}");
            let c = contrast(hex(to256(p.focus)), hex(to256(p.ground)));
            assert!(c >= 3.0, "{name}: フォーカスと地 {c:.2}");
            let c = contrast(hex(to256(p.on_focus)), hex(to256(p.focus)));
            // 太字で出す。256色では近い色が粗いので、24ビット色の 4.5 より緩める
            assert!(c >= 3.5, "{name}: フォーカスの上の文字 {c:.2}");
        }
    }

    /// ツリーと編集の区画の面は、フォーカスのある側とない側で見分けられる (05 §5.5)。
    #[test]
    fn focused_surface_differs() {
        for (name, p) in PALETTES {
            let t = Theme::from_palette(p);
            for (on, off) in [
                ("ui.text", "ui.text.inactive"),
                ("ui.tree.focused", "ui.tree"),
            ] {
                assert_eq!(t.styles[on].bg, Some(hex(p.ground)), "{name}: {on}");
                assert_eq!(t.styles[off].bg, Some(hex(p.panel)), "{name}: {off}");
            }
            let d = (oklab(linear(p.ground))[0] - oklab(linear(p.panel))[0]).abs();
            assert!(d >= 0.055, "{name}: 面の明るさの差 {d:.3}");
        }
    }

    /// 同じ名前の地は、本文の地、カーソルのある行、選択、検索の一致と見分けられる (05 §5.4)。
    #[test]
    fn same_names_are_visible() {
        let far = |a: u32, b: u32| {
            let (a, b) = (oklab(linear(a)), oklab(linear(b)));
            (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
        };
        for (name, p) in PALETTES {
            for (on, color, min) in [
                ("本文の地", p.ground, 0.12),
                ("カーソルのある行", p.line, 0.10),
                ("選択", p.select, 0.05),
                ("検索の一致", p.found, 0.09),
            ] {
                let d = far(p.word, color);
                assert!(d >= min, "{name}: 同じ名前と{on}の差 {d:.3} < {min}");
            }
        }
    }

    /// 24ビットの色を OKLab に (明るさ、a、b)。
    fn oklab(c: [f64; 3]) -> [f64; 3] {
        let [r, g, b] = c;
        let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
        let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
        let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
        [
            0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
        ]
    }

    fn linear(c: u32) -> [f64; 3] {
        [16, 8, 0].map(|s| {
            let v = f64::from(c >> s & 0xff) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    }

    fn chroma(c: u32) -> f64 {
        let [_, a, b] = oklab(linear(c));
        a.hypot(b)
    }

    /// 目の疲れとにじみ (ハレーション) を防ぐ決まり (05 §5.4): 広い面の彩度を抑え、鮮やかな地の上に
    /// 鮮やかな文字を置かず、ふつうのテーマでは白と黒の両端を使わない。
    #[test]
    fn colors_are_calm() {
        for (name, p) in PALETTES {
            for (part, c) in [
                ("ground", p.ground),
                ("panel", p.panel),
                ("bar", p.bar),
                ("raised", p.raised),
            ] {
                assert!(chroma(c) <= 0.045, "{name}: {part} の彩度 {:.3}", chroma(c));
            }
            for (part, f, b, _) in p.styles() {
                if let Some(f) = f {
                    assert!(chroma(f) <= 0.17, "{name}: {part} の彩度 {:.3}", chroma(f));
                    if let Some(b) = b {
                        assert!(
                            chroma(b) <= 0.06 || chroma(f) <= 0.04,
                            "{name}: {part} は地と文字がどちらも鮮やか"
                        );
                    }
                }
            }
            if !name.starts_with("contrast-") {
                let c = contrast(hex(p.text), hex(p.ground));
                assert!((7.0..=14.0).contains(&c), "{name}: 本文の対比 {c:.2}");
                assert!(!matches!(p.ground, 0x000000 | 0xffffff), "{name}");
            }
        }
    }

    /// 構文の色は5つまで、画面全体でも決まった役目の色だけを使う (05 §5.4)。
    #[test]
    fn colors_are_few() {
        for (name, p) in PALETTES {
            let mut hues: Vec<u32> = p
                .styles()
                .iter()
                .filter(|r| r.0.starts_with("syntax.") && !r.0.starts_with("syntax.markup"))
                .filter_map(|r| r.1)
                .filter(|c| *c != p.text && *c != p.comment)
                .collect();
            hues.sort_unstable();
            hues.dedup();
            assert!(hues.len() <= 5, "{name}: 構文の色が {} 色", hues.len());
        }
    }

    /// 色の見え方が違う人にも、追加・削除・変更の色が区別できる (1型と2型の見え方をまねて比べる)。
    #[test]
    fn meaning_survives_color_blindness() {
        const PROTAN: [[f64; 3]; 3] = [
            [0.152_286, 1.052_583, -0.204_868],
            [0.114_503, 0.786_281, 0.099_216],
            [-0.003_882, -0.048_116, 1.051_998],
        ];
        const DEUTAN: [[f64; 3]; 3] = [
            [0.367_322, 0.860_646, -0.227_968],
            [0.280_085, 0.672_501, 0.047_413],
            [-0.011_820, 0.042_940, 0.968_881],
        ];
        let seen = |c: u32, m: &[[f64; 3]; 3]| {
            let v = linear(c);
            oklab(m.map(|r| (r[0] * v[0] + r[1] * v[1] + r[2] * v[2]).clamp(0.0, 1.0)))
        };
        for (name, p) in PALETTES {
            for m in [&PROTAN, &DEUTAN] {
                for (what, a, b, min) in [
                    ("追加と削除", p.green, p.red, 0.045),
                    ("変更と削除", p.yellow, p.red, 0.045),
                    ("追加と変更", p.green, p.yellow, 0.045),
                    ("追加と削除の地", p.green_tint, p.red_tint, 0.03),
                ] {
                    let (x, y) = (seen(a, m), seen(b, m));
                    let d = (0..3).map(|i| (x[i] - y[i]).powi(2)).sum::<f64>().sqrt();
                    assert!(d >= min, "{name}: {what}の差 {d:.3} < {min}");
                }
            }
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

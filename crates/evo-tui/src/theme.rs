//! テーマ (05 §5.3、ADR-0054。OQ-13)。
//!
//! スタイルの名前 (`syntax.keyword`、`diff.added` など) から、色と書体への対応を持つ。
//! ファイルを探して読むのは evo-app で、ここは読んだ値 ([`Value`]) を組み立てるだけにする
//! (境界には色の値を入れない。05 B1)。

use std::collections::BTreeMap;

use evo_ui::{Message, Value};

use crate::screen::{Color, Style};

/// 組み込みのテーマの名前。
pub const DEFAULT_THEME: &str = "default";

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
    /// 見た目に重ねる。
    pub fn apply(&self, s: &mut Style) {
        if let Some(c) = self.fg {
            s.fg = c;
        }
        if let Some(c) = self.bg {
            s.bg = c;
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
    /// 組み込みの `default` (端末の16色だけ。05 §5.1)。
    pub fn builtin() -> Self {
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

    /// テーマのファイルの中身を、元にするものから順に重ねて作る。`chain` は
    /// (名前, 中身) の列で、最初が一番の元。組み込みの `default` は `chain` に入れず、
    /// 常に一番下に置く。誤りは警告にして、読めた分だけを使う。
    pub fn build(chain: &[(String, Value)]) -> (Self, Vec<Message>) {
        let mut t = Self::builtin();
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
        let t = Theme::builtin();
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
        let (t, w) = Theme::build(&[("mine".into(), user)]);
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
    fn colors() {
        assert_eq!(parse_color("bright_white"), Some(Color::White));
        assert_eq!(parse_color("#0a0B0c"), Some(Color::Rgb(10, 11, 12)));
        assert_eq!(parse_color("#fff"), None);
        assert_eq!(parse_color("pink"), None);
    }
}

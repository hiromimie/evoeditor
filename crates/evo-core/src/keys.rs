//! キーの組の文字列 (`"ctrl+s"`、`"ctrl+k g"` など) の解析と表示 (05 §3.5、ADR-0048、ADR-0078)。

use std::fmt;

use evo_ui::{KeyCode, KeyEvent, Modifiers};

/// キーの組。比べやすいように正規化してある。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyChord {
    /// キー
    pub code: KeyCode,
    /// 修飾キー
    pub mods: Modifiers,
}

impl KeyChord {
    /// 入力から作る。英字は小文字にして Shift を立て、英字以外の文字は Shift を無視する。
    pub fn from_event(ev: &KeyEvent) -> Self {
        let mut mods = ev.mods;
        let code = match ev.code {
            KeyCode::Char(c) if c.is_ascii_alphabetic() => {
                if c.is_ascii_uppercase() {
                    mods.shift = true;
                }
                KeyCode::Char(c.to_ascii_lowercase())
            }
            KeyCode::Char(c) => {
                mods.shift = false;
                KeyCode::Char(c)
            }
            other => other,
        };
        Self { code, mods }
    }

    /// `"ctrl+shift+s"` の形を読む。
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase();
        if s.is_empty() {
            return None;
        }
        let mut mods = Modifiers::NONE;
        let parts: Vec<&str> = s.split('+').collect();
        // "ctrl++" のように最後が + のとき
        let (mod_parts, key) = if s == "+" {
            (&parts[..0], "+")
        } else if s.ends_with("++") {
            (&parts[..parts.len() - 2], "+")
        } else {
            (&parts[..parts.len() - 1], parts[parts.len() - 1])
        };
        for m in mod_parts {
            match m.trim() {
                "ctrl" | "control" => mods.ctrl = true,
                "alt" => mods.alt = true,
                "shift" => mods.shift = true,
                _ => return None,
            }
        }
        let code = match key.trim() {
            "enter" | "return" => KeyCode::Enter,
            "tab" => KeyCode::Tab,
            "backspace" => KeyCode::Backspace,
            "delete" | "del" => KeyCode::Delete,
            "insert" | "ins" => KeyCode::Insert,
            "esc" | "escape" => KeyCode::Esc,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pageup" | "pgup" => KeyCode::PageUp,
            "pagedown" | "pgdn" => KeyCode::PageDown,
            "space" => KeyCode::Char(' '),
            "alt" if mod_parts.is_empty() => return Some(Self::alt_tap()),
            k if k.len() > 1 && k.starts_with('f') => {
                let n: u8 = k[1..].parse().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                KeyCode::F(n)
            }
            k => {
                let mut chars = k.chars();
                let c = chars.next()?;
                if chars.next().is_some() {
                    return None;
                }
                KeyCode::Char(c)
            }
        };
        Some(Self::from_event(&KeyEvent::new(code, mods)))
    }

    /// Alt だけ。
    pub fn alt_tap() -> Self {
        Self {
            code: KeyCode::AltTap,
            mods: Modifiers::NONE,
        }
    }

    /// どの OS と端末でも届くキーか (ADR-0078)。Ctrl+英字 (Shift なし、Ctrl+Space を除く)、
    /// F キー、矢印などと Shift つき、Enter、Tab、Esc、Backspace、Delete、文字。
    pub fn portable(&self) -> bool {
        let m = self.mods;
        if m.alt || self.code == KeyCode::AltTap {
            return false;
        }
        if m.ctrl {
            return !m.shift && matches!(self.code, KeyCode::Char(c) if c.is_ascii_alphabetic());
        }
        true
    }

    /// `keymap.toml` に書く形 (`ctrl+shift+s`)。
    pub fn to_config(&self) -> String {
        if self.code == KeyCode::AltTap {
            return "alt".into();
        }
        let mut s = String::new();
        if self.mods.ctrl {
            s.push_str("ctrl+");
        }
        if self.mods.alt {
            s.push_str("alt+");
        }
        if self.mods.shift {
            s.push_str("shift+");
        }
        match self.code {
            KeyCode::Char(' ') => s.push_str("space"),
            KeyCode::Char(c) => s.push(c),
            KeyCode::Enter => s.push_str("enter"),
            KeyCode::Tab => s.push_str("tab"),
            KeyCode::Backspace => s.push_str("backspace"),
            KeyCode::Delete => s.push_str("delete"),
            KeyCode::Insert => s.push_str("insert"),
            KeyCode::Esc => s.push_str("esc"),
            KeyCode::Left => s.push_str("left"),
            KeyCode::Right => s.push_str("right"),
            KeyCode::Up => s.push_str("up"),
            KeyCode::Down => s.push_str("down"),
            KeyCode::Home => s.push_str("home"),
            KeyCode::End => s.push_str("end"),
            KeyCode::PageUp => s.push_str("pageup"),
            KeyCode::PageDown => s.push_str("pagedown"),
            KeyCode::F(n) => s.push_str(&format!("f{n}")),
            _ => s.push('?'),
        }
        s
    }
}

/// 押す順のキー。1つか、前置きのキーと続けて押すキーの2つ (ADR-0078)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeySeq {
    /// 1つ目 (2つのときは前置きのキー)
    pub first: KeyChord,
    /// 続けて押すキー
    pub second: Option<KeyChord>,
}

impl From<KeyChord> for KeySeq {
    fn from(first: KeyChord) -> Self {
        Self {
            first,
            second: None,
        }
    }
}

impl KeySeq {
    /// `"ctrl+k g"` の形を読む。前置きにできるのは Ctrl か Alt つきのキーだけ。
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = s.split_whitespace();
        let first = KeyChord::parse(parts.next()?)?;
        let second = match parts.next() {
            None => None,
            Some(p) => {
                if !(first.mods.ctrl || first.mods.alt) {
                    return None;
                }
                let k = KeyChord::parse(p)?;
                if k.code == KeyCode::AltTap {
                    return None;
                }
                Some(k)
            }
        };
        if parts.next().is_some() {
            return None;
        }
        Some(Self { first, second })
    }

    /// どの OS と端末でも届くか (ADR-0078)。
    pub fn portable(&self) -> bool {
        match self.second {
            None => self.first.portable(),
            // 前置きの後のキーは、Ctrl か Alt を足さなければ届く
            Some(k) => self.first.portable() && !k.mods.alt && (!k.mods.ctrl || k.portable()),
        }
    }

    /// `keymap.toml` に書く形。
    pub fn to_config(&self) -> String {
        match self.second {
            None => self.first.to_config(),
            Some(k) => format!("{} {}", self.first.to_config(), k.to_config()),
        }
    }
}

impl fmt::Display for KeySeq {
    /// 表示の形 (`Ctrl+K G`)。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.first)?;
        if let Some(k) = self.second {
            write!(f, " {k}")?;
        }
        Ok(())
    }
}

impl fmt::Display for KeyChord {
    /// 表示の形 (`Ctrl+Shift+S`)。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.code == KeyCode::AltTap {
            return f.write_str("Alt");
        }
        if self.mods.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.mods.alt {
            f.write_str("Alt+")?;
        }
        if self.mods.shift {
            f.write_str("Shift+")?;
        }
        match self.code {
            KeyCode::Char(' ') => f.write_str("Space"),
            KeyCode::Char(c) => write!(f, "{}", c.to_ascii_uppercase()),
            KeyCode::Enter => f.write_str("Enter"),
            KeyCode::Tab => f.write_str("Tab"),
            KeyCode::Backspace => f.write_str("Backspace"),
            KeyCode::Delete => f.write_str("Delete"),
            KeyCode::Insert => f.write_str("Insert"),
            KeyCode::Esc => f.write_str("Esc"),
            KeyCode::Left => f.write_str("←"),
            KeyCode::Right => f.write_str("→"),
            KeyCode::Up => f.write_str("↑"),
            KeyCode::Down => f.write_str("↓"),
            KeyCode::Home => f.write_str("Home"),
            KeyCode::End => f.write_str("End"),
            KeyCode::PageUp => f.write_str("PageUp"),
            KeyCode::PageDown => f.write_str("PageDown"),
            KeyCode::F(n) => write!(f, "F{n}"),
            _ => f.write_str("?"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_show() {
        let k = KeyChord::parse("ctrl+shift+s").unwrap();
        assert_eq!(k.to_string(), "Ctrl+Shift+S");
        assert_eq!(
            k,
            KeyChord::from_event(&KeyEvent::new(KeyCode::Char('S'), Modifiers::CTRL))
        );
        assert_eq!(KeyChord::parse("shift+f3").unwrap().to_string(), "Shift+F3");
        assert_eq!(KeyChord::parse("alt").unwrap(), KeyChord::alt_tap());
        assert_eq!(KeyChord::parse("ctrl++").unwrap().to_string(), "Ctrl++");
        assert!(KeyChord::parse("hyper+x").is_none());
        assert!(KeyChord::parse("f99").is_none());
        assert!(KeyChord::parse("").is_none());
    }

    #[test]
    fn sequences() {
        let k = KeySeq::parse("ctrl+k g").unwrap();
        assert_eq!(k.to_string(), "Ctrl+K G");
        assert_eq!(k.to_config(), "ctrl+k g");
        assert!(k.portable());
        assert_eq!(
            KeySeq::parse("ctrl+k shift+home").unwrap().to_string(),
            "Ctrl+K Shift+Home"
        );
        assert!(KeySeq::parse("g g").is_none());
        assert!(KeySeq::parse("ctrl+k g h").is_none());
        assert!(KeySeq::parse("ctrl+k alt").is_none());
        assert!(!KeySeq::parse("ctrl+shift+p").unwrap().portable());
        assert!(!KeySeq::parse("alt+p").unwrap().portable());
        assert!(!KeySeq::parse("ctrl+space").unwrap().portable());
        assert!(!KeySeq::parse("ctrl+tab").unwrap().portable());
        assert!(KeySeq::parse("f1").unwrap().portable());
        assert!(KeySeq::parse("shift+f3").unwrap().portable());
        assert!(KeySeq::parse("ctrl+s").unwrap().portable());
        for s in [
            "ctrl+shift+s",
            "ctrl+k shift+home",
            "alt+f",
            "f10",
            "ctrl+/",
            "space",
            "ctrl+k +",
            "ctrl+k -",
        ] {
            assert_eq!(KeySeq::parse(s).unwrap().to_config(), s);
        }
    }
}

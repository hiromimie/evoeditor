//! キーの組の文字列 (`"ctrl+s"` など) の解析と表示 (05 §3.5、ADR-0048)。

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
        let (mod_parts, key) = if s.ends_with("++") {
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
}

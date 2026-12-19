//! VT の入力の解釈 (06 §4.2、ADR-0034)。
//!
//! Windows では `ENABLE_VIRTUAL_TERMINAL_INPUT` で受け取った文字の列を、キー、貼り付け
//! (bracketed paste)、マウス、フォーカスに直す。win32-input-mode の列
//! (`CSI Vk;Sc;Uc;Kd;Cs;Rc _`) も解釈する。OS に依存しないので、どこでも試験できる。

use crate::terminal::{Key, KeyMods, MouseButton, MouseKind, TermEvent};

const ESC: char = '\u{1b}';
const PASTE_END: &str = "\u{1b}[201~";

/// 入力の解釈器。
#[derive(Debug, Default)]
pub struct VtParser {
    buf: String,
    paste: Option<String>,
    /// win32-input-mode で、Alt を押してから他のキーを押していない
    alt_alone: bool,
    /// win32-input-mode で、キーを持たずに届いた文字 (貼り付けの中身など) を解釈する
    inner: Option<Box<VtParser>>,
    /// win32-input-mode で、サロゲートの組の前半 (後半のキーを待つ)
    high: Option<u32>,
}

impl VtParser {
    /// 作る。
    pub fn new() -> Self {
        Self::default()
    }

    /// 文字を足し、解釈できたイベントを `out` に足す。
    pub fn feed(&mut self, s: &str, out: &mut Vec<TermEvent>) {
        self.buf.push_str(s);
        self.parse(out, false);
    }

    /// しばらく入力がなかったときに呼ぶ。残った ESC を Esc キーにする。
    pub fn flush(&mut self, out: &mut Vec<TermEvent>) {
        self.parse(out, true);
        if let Some(inner) = self.inner.as_mut() {
            inner.flush(out);
        }
    }

    /// 解釈しきれずに残っている入力があるか (ESC の後の待ち)。
    pub fn pending(&self) -> bool {
        (!self.buf.is_empty() && self.paste.is_none())
            || self.inner.as_ref().is_some_and(|i| i.pending())
    }

    fn parse(&mut self, out: &mut Vec<TermEvent>, timeout: bool) {
        loop {
            if let Some(p) = self.paste.as_mut() {
                // 貼り付けの中は、終わりの印まで文字として集める
                match self.buf.find(PASTE_END) {
                    Some(i) => {
                        p.push_str(&self.buf[..i]);
                        self.buf.drain(..i + PASTE_END.len());
                        let text = self.paste.take().unwrap_or_default();
                        out.push(TermEvent::Paste(text));
                        continue;
                    }
                    None => {
                        // 終わりの印の途中かもしれない分は残す
                        let keep = partial_suffix(&self.buf, PASTE_END);
                        let take = self.buf.len() - keep;
                        p.push_str(&self.buf[..take]);
                        self.buf.drain(..take);
                        return;
                    }
                }
            }
            if self.buf.is_empty() {
                return;
            }
            match self.parse_one(timeout) {
                Parsed::Event(e, n) => {
                    self.buf.drain(..n);
                    if let Some(e) = e {
                        self.track_alt(&e, out);
                        out.push(e);
                    }
                }
                Parsed::PasteStart(n) => {
                    self.buf.drain(..n);
                    self.paste = Some(String::new());
                }
                Parsed::Win32(w, n) => {
                    self.buf.drain(..n);
                    self.win32(w, out);
                }
                Parsed::Incomplete => return,
            }
        }
    }

    fn track_alt(&mut self, _e: &TermEvent, _out: &mut [TermEvent]) {
        self.alt_alone = false;
    }

    fn win32(&mut self, w: Win32Key, out: &mut Vec<TermEvent>) {
        const VK_MENU: u16 = 0x12;
        let mods = KeyMods {
            shift: w.state & 0x10 != 0,
            ctrl: w.state & 0x0C != 0,
            alt: w.state & 0x03 != 0,
        };
        if w.vk == VK_MENU {
            if w.down {
                if w.repeat <= 1 && !self.alt_alone {
                    self.alt_alone = true;
                }
            } else if self.alt_alone {
                self.alt_alone = false;
                out.push(TermEvent::Key(Key::AltTap, KeyMods::default()));
            }
            return;
        }
        if !w.down {
            return;
        }
        if !matches!(w.vk, 0x10 | 0x11 | 0x14 | 0x5B | 0x5C) {
            self.alt_alone = false;
        }
        // 文字は UTF-16 の単位で届くので、サロゲートの組をつなぐ (絵文字など)
        let mut w = w;
        if (0xD800..0xDC00).contains(&w.ch) {
            self.high = Some(w.ch);
            return;
        }
        if (0xDC00..0xE000).contains(&w.ch) {
            let Some(hi) = self.high.take() else {
                return;
            };
            w.ch = 0x10000 + ((hi - 0xD800) << 10) + (w.ch - 0xDC00);
        } else {
            self.high = None;
        }
        // 貼り付けの途中では、改行やタブのキーも中身の文字として集める
        if w.ch != 0 && self.inner.as_ref().is_some_and(|i| i.paste.is_some()) {
            if let Some(c) = char::from_u32(w.ch) {
                let s = c.to_string().repeat(usize::from(w.repeat.max(1)));
                self.inner.get_or_insert_with(Box::default).feed(&s, out);
            }
            return;
        }
        // 文字を持たない合成のキー (vk = 0) は文字の列として扱う (貼り付けの中身など)
        if w.vk == 0 {
            if let Some(c) = char::from_u32(w.ch) {
                let mut s = String::new();
                for _ in 0..w.repeat.max(1) {
                    s.push(c);
                }
                self.inner.get_or_insert_with(Box::default).feed(&s, out);
            }
            return;
        }
        let key = match w.vk {
            0x08 => Some(Key::Backspace),
            0x09 => Some(Key::Tab),
            0x0D => Some(Key::Enter),
            0x1B => Some(Key::Esc),
            0x21 => Some(Key::PageUp),
            0x22 => Some(Key::PageDown),
            0x23 => Some(Key::End),
            0x24 => Some(Key::Home),
            0x25 => Some(Key::Left),
            0x26 => Some(Key::Up),
            0x27 => Some(Key::Right),
            0x28 => Some(Key::Down),
            0x2D => Some(Key::Insert),
            0x2E => Some(Key::Delete),
            0x70..=0x87 => Some(Key::F((w.vk - 0x6F) as u8)),
            0x10 | 0x11 | 0x14 | 0x5B | 0x5C | 0x5D => None,
            _ => {
                // 文字のキー: Ctrl を押していれば vk から文字を求める
                let c = if mods.ctrl && (0x41..=0x5A).contains(&w.vk) {
                    char::from_u32(u32::from(w.vk) + 0x20)
                } else if mods.ctrl && (0x30..=0x39).contains(&w.vk) {
                    char::from_u32(u32::from(w.vk))
                } else if mods.ctrl && w.vk == 0xBF && !mods.shift {
                    // VK_OEM_2 (US 配列と JIS 配列の `/` のキー)。文字は制御文字で届く (06 §4.2)
                    Some('/')
                } else {
                    char::from_u32(w.ch).filter(|c| !c.is_control())
                };
                if let Some(c) = c {
                    // AltGr (Ctrl+Alt) で文字が入るときは文字として渡す
                    let altgr = mods.ctrl
                        && mods.alt
                        && w.ch != 0
                        && !char::from_u32(w.ch).is_some_and(char::is_control);
                    let m = if altgr {
                        KeyMods {
                            shift: false,
                            ctrl: false,
                            alt: false,
                        }
                    } else {
                        KeyMods {
                            shift: mods.shift && (mods.ctrl || mods.alt),
                            ..mods
                        }
                    };
                    let c = if altgr {
                        char::from_u32(w.ch).unwrap_or(c)
                    } else {
                        c
                    };
                    for _ in 0..w.repeat.max(1) {
                        out.push(TermEvent::Key(Key::Char(c), m));
                    }
                }
                return;
            }
        };
        if let Some(k) = key {
            for _ in 0..w.repeat.max(1) {
                out.push(TermEvent::Key(k.clone(), mods));
            }
        }
    }

    fn parse_one(&self, timeout: bool) -> Parsed {
        let s = self.buf.as_str();
        let mut chars = s.chars();
        let Some(c) = chars.next() else {
            return Parsed::Incomplete;
        };
        if c != ESC {
            return Parsed::Event(Some(plain_char(c)), c.len_utf8());
        }
        let rest = &s[1..];
        let Some(n) = rest.chars().next() else {
            return if timeout {
                Parsed::Event(Some(TermEvent::Key(Key::Esc, KeyMods::default())), 1)
            } else {
                Parsed::Incomplete
            };
        };
        match n {
            '[' => self.parse_csi(&s[2..], timeout),
            'O' => {
                // SS3: F1〜F4 と、一部の端末の矢印
                let Some(f) = s[2..].chars().next() else {
                    return if timeout {
                        Parsed::Event(Some(TermEvent::Key(Key::Char('O'), KeyMods::ALT)), 2)
                    } else {
                        Parsed::Incomplete
                    };
                };
                let key = match f {
                    'P' => Key::F(1),
                    'Q' => Key::F(2),
                    'R' => Key::F(3),
                    'S' => Key::F(4),
                    'A' => Key::Up,
                    'B' => Key::Down,
                    'C' => Key::Right,
                    'D' => Key::Left,
                    'H' => Key::Home,
                    'F' => Key::End,
                    _ => return Parsed::Event(None, 3),
                };
                Parsed::Event(Some(TermEvent::Key(key, KeyMods::default())), 3)
            }
            ESC => {
                // ESC ESC: 1つ目を Esc キーにする
                Parsed::Event(Some(TermEvent::Key(Key::Esc, KeyMods::default())), 1)
            }
            c => {
                // Alt+文字
                let ev = match plain_char(c) {
                    TermEvent::Key(k, mut m) => {
                        m.alt = true;
                        TermEvent::Key(k, m)
                    }
                    e => e,
                };
                Parsed::Event(Some(ev), 1 + c.len_utf8())
            }
        }
    }

    fn parse_csi(&self, body: &str, timeout: bool) -> Parsed {
        // パラメーターと中間のバイトの後に、終わりの文字 (0x40〜0x7E) が来る
        let mut end = None;
        for (i, c) in body.char_indices() {
            if ('\u{40}'..='\u{7e}').contains(&c) {
                end = Some((i, c));
                break;
            }
            if !(('\u{20}'..='\u{3f}').contains(&c)) {
                // 列の途中に別の文字: 壊れた列として ESC [ を捨てる
                return Parsed::Event(None, 2);
            }
        }
        let Some((i, fin)) = end else {
            return if timeout || body.len() > 64 {
                Parsed::Event(Some(TermEvent::Key(Key::Char('['), KeyMods::ALT)), 2)
            } else {
                Parsed::Incomplete
            };
        };
        let params = &body[..i];
        let total = 2 + i + fin.len_utf8();
        if params == "200" && fin == '~' {
            return Parsed::PasteStart(total);
        }
        if fin == '_' {
            let v: Vec<u32> = params.split(';').map(|p| p.parse().unwrap_or(0)).collect();
            let get = |k: usize| v.get(k).copied().unwrap_or(0);
            return Parsed::Win32(
                Win32Key {
                    vk: get(0) as u16,
                    ch: get(2),
                    down: get(3) != 0,
                    state: get(4),
                    repeat: get(5).max(1) as u16,
                },
                total,
            );
        }
        if let Some(m) = params.strip_prefix('<') {
            return Parsed::Event(parse_sgr_mouse(m, fin), total);
        }
        let nums: Vec<u32> = params
            .split(';')
            .map(|p| p.split(':').next().unwrap_or("").parse().unwrap_or(0))
            .collect();
        let mods = mods_from(nums.get(1).copied().unwrap_or(1));
        let key = match fin {
            'A' => Some(Key::Up),
            'B' => Some(Key::Down),
            'C' => Some(Key::Right),
            'D' => Some(Key::Left),
            'H' => Some(Key::Home),
            'F' => Some(Key::End),
            'Z' => {
                return Parsed::Event(
                    Some(TermEvent::Key(
                        Key::Tab,
                        KeyMods {
                            shift: true,
                            ..KeyMods::default()
                        },
                    )),
                    total,
                );
            }
            'P' => Some(Key::F(1)),
            'Q' => Some(Key::F(2)),
            'R' if nums.len() <= 2 => Some(Key::F(3)),
            'S' => Some(Key::F(4)),
            'I' if params.is_empty() => return Parsed::Event(Some(TermEvent::Focus(true)), total),
            'O' if params.is_empty() => return Parsed::Event(Some(TermEvent::Focus(false)), total),
            '~' => match nums.first().copied().unwrap_or(0) {
                1 | 7 => Some(Key::Home),
                2 => Some(Key::Insert),
                3 => Some(Key::Delete),
                4 | 8 => Some(Key::End),
                5 => Some(Key::PageUp),
                6 => Some(Key::PageDown),
                11 => Some(Key::F(1)),
                12 => Some(Key::F(2)),
                13 => Some(Key::F(3)),
                14 => Some(Key::F(4)),
                15 => Some(Key::F(5)),
                17 => Some(Key::F(6)),
                18 => Some(Key::F(7)),
                19 => Some(Key::F(8)),
                20 => Some(Key::F(9)),
                21 => Some(Key::F(10)),
                23 => Some(Key::F(11)),
                24 => Some(Key::F(12)),
                201 => None, // 対になる開始のない終わりの印は捨てる
                _ => None,
            },
            'u' => {
                // CSI 文字コード ; 修飾 u (一部の端末の拡張)
                let c = nums.first().copied().and_then(char::from_u32);
                c.map(|c| match c {
                    '\r' => Key::Enter,
                    '\t' => Key::Tab,
                    '\u{7f}' | '\u{8}' => Key::Backspace,
                    '\u{1b}' => Key::Esc,
                    c => Key::Char(c),
                })
            }
            _ => None,
        };
        Parsed::Event(key.map(|k| TermEvent::Key(k, mods)), total)
    }
}

enum Parsed {
    Event(Option<TermEvent>, usize),
    PasteStart(usize),
    Win32(Win32Key, usize),
    Incomplete,
}

#[derive(Debug, Clone, Copy)]
struct Win32Key {
    vk: u16,
    ch: u32,
    down: bool,
    state: u32,
    repeat: u16,
}

fn mods_from(n: u32) -> KeyMods {
    let b = n.saturating_sub(1);
    KeyMods {
        shift: b & 1 != 0,
        alt: b & 2 != 0,
        ctrl: b & 4 != 0,
    }
}

fn plain_char(c: char) -> TermEvent {
    let none = KeyMods::default();
    let ctrl = KeyMods {
        ctrl: true,
        ..KeyMods::default()
    };
    match c {
        '\r' | '\n' => TermEvent::Key(Key::Enter, none),
        '\t' => TermEvent::Key(Key::Tab, none),
        '\u{7f}' => TermEvent::Key(Key::Backspace, none),
        '\u{8}' => TermEvent::Key(Key::Char('h'), ctrl),
        '\u{0}' => TermEvent::Key(Key::Char(' '), ctrl),
        // Ctrl+/ (Ctrl+_ と同じ 0x1F で届く。06 §4.2)
        '\u{1f}' => TermEvent::Key(Key::Char('/'), ctrl),
        c if (c as u32) < 0x20 => {
            let base = char::from_u32(c as u32 + 0x60).unwrap_or('?');
            TermEvent::Key(Key::Char(base), ctrl)
        }
        c => TermEvent::Key(Key::Char(c), none),
    }
}

fn parse_sgr_mouse(m: &str, fin: char) -> Option<TermEvent> {
    let v: Vec<u32> = m.split(';').map(|p| p.parse().unwrap_or(0)).collect();
    let (b, x, y) = (*v.first()?, *v.get(1)?, *v.get(2)?);
    let mods = KeyMods {
        shift: b & 4 != 0,
        alt: b & 8 != 0,
        ctrl: b & 16 != 0,
    };
    let col = x.saturating_sub(1) as u16;
    let row = y.saturating_sub(1) as u16;
    if b & 64 != 0 {
        let lines = if b & 1 != 0 { 3 } else { -3 };
        if b & 2 != 0 {
            return Some(TermEvent::Scroll {
                lines: 0,
                cols: lines,
                col,
                row,
            });
        }
        return Some(TermEvent::Scroll {
            lines,
            cols: 0,
            col,
            row,
        });
    }
    let button = match b & 3 {
        0 => MouseButton::Left,
        1 => MouseButton::Middle,
        2 => MouseButton::Right,
        _ => MouseButton::Left,
    };
    let kind = if fin == 'm' {
        MouseKind::Release
    } else if b & 32 != 0 {
        if b & 3 == 3 {
            return None; // ボタンなしの移動は使わない
        }
        MouseKind::Drag
    } else {
        MouseKind::Press
    };
    Some(TermEvent::Mouse {
        kind,
        button,
        mods,
        col,
        row,
    })
}

/// `s` の末尾が `pat` の先頭の一部と一致する長さ。
fn partial_suffix(s: &str, pat: &str) -> usize {
    for n in (1..pat.len()).rev() {
        if s.len() >= n && s.is_char_boundary(s.len() - n) && pat.starts_with(&s[s.len() - n..]) {
            return n;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Vec<TermEvent> {
        let mut p = VtParser::new();
        let mut out = Vec::new();
        p.feed(s, &mut out);
        p.flush(&mut out);
        out
    }

    fn key(k: Key) -> TermEvent {
        TermEvent::Key(k, KeyMods::default())
    }

    #[test]
    fn plain_and_control() {
        assert_eq!(parse("a"), vec![key(Key::Char('a'))]);
        assert_eq!(parse("\r"), vec![key(Key::Enter)]);
        assert_eq!(parse("\u{7f}"), vec![key(Key::Backspace)]);
        assert_eq!(
            parse("\u{8}"),
            vec![TermEvent::Key(Key::Char('h'), KeyMods::CTRL)]
        );
        assert_eq!(
            parse("\u{13}"),
            vec![TermEvent::Key(Key::Char('s'), KeyMods::CTRL)]
        );
        assert_eq!(parse("\u{1b}"), vec![key(Key::Esc)]);
        assert_eq!(
            parse("\u{1f}"),
            vec![TermEvent::Key(Key::Char('/'), KeyMods::CTRL)]
        );
        assert_eq!(
            parse("\u{1b}x"),
            vec![TermEvent::Key(Key::Char('x'), KeyMods::ALT)]
        );
    }

    #[test]
    fn csi_keys() {
        assert_eq!(parse("\u{1b}[A"), vec![key(Key::Up)]);
        assert_eq!(
            parse("\u{1b}[1;5C"),
            vec![TermEvent::Key(Key::Right, KeyMods::CTRL)]
        );
        assert_eq!(parse("\u{1b}[3~"), vec![key(Key::Delete)]);
        assert_eq!(
            parse("\u{1b}[13;2~"),
            vec![TermEvent::Key(Key::F(3), KeyMods::SHIFT)]
        );
        assert_eq!(parse("\u{1b}OP"), vec![key(Key::F(1))]);
        assert_eq!(parse("\u{1b}[21~"), vec![key(Key::F(10))]);
        assert_eq!(parse("\u{1b}[I"), vec![TermEvent::Focus(true)]);
    }

    #[test]
    fn bracketed_paste_split_anywhere() {
        let input = "x\u{1b}[200~ab\r\nc\u{1b}[D\u{1b}[201~y";
        for split in 0..input.len() {
            if !input.is_char_boundary(split) {
                continue;
            }
            let mut p = VtParser::new();
            let mut out = Vec::new();
            p.feed(&input[..split], &mut out);
            p.feed(&input[split..], &mut out);
            p.flush(&mut out);
            assert_eq!(
                out,
                vec![
                    key(Key::Char('x')),
                    TermEvent::Paste("ab\r\nc\u{1b}[D".into()),
                    key(Key::Char('y'))
                ],
                "split {split}"
            );
        }
    }

    #[test]
    fn mouse_sgr() {
        assert_eq!(
            parse("\u{1b}[<0;10;5M"),
            vec![TermEvent::Mouse {
                kind: MouseKind::Press,
                button: MouseButton::Left,
                mods: KeyMods::default(),
                col: 9,
                row: 4
            }]
        );
        assert_eq!(
            parse("\u{1b}[<65;1;1M"),
            vec![TermEvent::Scroll {
                lines: 3,
                cols: 0,
                col: 0,
                row: 0
            }]
        );
    }

    #[test]
    fn win32_input_mode() {
        // Ctrl+H と Backspace を区別できる
        assert_eq!(
            parse("\u{1b}[72;35;8;1;8;1_"),
            vec![TermEvent::Key(Key::Char('h'), KeyMods::CTRL)]
        );
        assert_eq!(
            parse("\u{1b}[8;14;8;1;8;1_"),
            vec![TermEvent::Key(Key::Backspace, KeyMods::CTRL)]
        );
        // Ctrl+/ (VK_OEM_2。文字は 0x1F で届く)
        assert_eq!(
            parse("\u{1b}[191;53;31;1;8;1_"),
            vec![TermEvent::Key(Key::Char('/'), KeyMods::CTRL)]
        );
        // Alt だけを押して離す
        assert_eq!(
            parse("\u{1b}[18;56;0;1;2;1_\u{1b}[18;56;0;0;0;1_"),
            vec![TermEvent::Key(Key::AltTap, KeyMods::default())]
        );
        // Alt+F は AltTap にならない
        let ev = parse("\u{1b}[18;56;0;1;2;1_\u{1b}[70;33;102;1;2;1_\u{1b}[18;56;0;0;0;1_");
        assert_eq!(ev, vec![TermEvent::Key(Key::Char('f'), KeyMods::ALT)]);
        // vk = 0 の文字 (貼り付けの中身) は文字の列になり、貼り付けの印も解釈する
        let mut s = String::new();
        for c in "\u{1b}[200~é\u{1b}[201~".chars() {
            s.push_str(&format!("\u{1b}[0;0;{};1;0;1_", c as u32));
        }
        assert_eq!(parse(&s), vec![TermEvent::Paste("é".into())]);
    }

    fn w32(vk: u16, ch: u32) -> String {
        format!("\u{1b}[{vk};0;{ch};1;0;1_\u{1b}[{vk};0;{ch};0;0;1_")
    }

    #[test]
    fn win32_ctrl_shift_tab_keeps_modifiers() {
        // Ctrl (0x08) と Shift (0x10) を押した Tab
        let s = "\u{1b}[9;15;9;1;24;1_\u{1b}[9;15;9;0;24;1_";
        assert_eq!(
            parse(s),
            vec![TermEvent::Key(
                Key::Tab,
                KeyMods {
                    shift: true,
                    ctrl: true,
                    alt: false
                }
            )]
        );
    }

    #[test]
    fn win32_surrogate_pairs_join() {
        // 絵文字は UTF-16 の単位ごとに届く
        let s = w32(0, 0xD83D) + &w32(0, 0xDE00);
        assert_eq!(
            parse(&s),
            vec![TermEvent::Key(Key::Char('😀'), KeyMods::default())]
        );
        // 後半だけなら捨てる
        assert_eq!(parse(&w32(0, 0xDE00)), vec![]);
    }

    #[test]
    fn win32_paste_keeps_newlines_inside() {
        // 疑似コンソールは貼り付けの中の改行を Enter のキーにして届ける
        let mut s = String::new();
        for c in "\u{1b}[200~a".chars() {
            s += &w32(0, c as u32);
        }
        s += &w32(0x0D, 13);
        s += &w32(0x09, 9);
        s += &w32(0, 'b' as u32);
        for c in "\u{1b}[201~".chars() {
            s += &w32(0, c as u32);
        }
        s += &w32(0x0D, 13);
        assert_eq!(
            parse(&s),
            vec![
                TermEvent::Paste("a\r\tb".into()),
                TermEvent::Key(Key::Enter, KeyMods::default())
            ]
        );
    }
}

//! Windows 以外の端末 (crossterm)。v0.1 は型を検査するためだけに置く (06 §9)。

use std::io::{self, Write};
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};

use crate::terminal::{
    ENTER_SEQ, Key, KeyMods, LEAVE_SEQ, MouseButton, MouseKind, TermEvent, TermInput, Terminal,
};

#[derive(Debug)]
pub(crate) struct CtTerminal {
    active: bool,
    taken: bool,
}

impl CtTerminal {
    pub(crate) fn open() -> io::Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        let mut t = Self {
            active: true,
            taken: false,
        };
        t.write_all(ENTER_SEQ.as_bytes())?;
        Ok(t)
    }
}

impl Terminal for CtTerminal {
    fn size(&self) -> io::Result<(u16, u16)> {
        crossterm::terminal::size()
    }

    fn take_input(&mut self) -> Option<Box<dyn TermInput>> {
        if self.taken {
            return None;
        }
        self.taken = true;
        Some(Box::new(CtInput))
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut o = io::stdout().lock();
        o.write_all(bytes)?;
        o.flush()
    }

    fn restore(&mut self) {
        if self.active {
            self.active = false;
            let _ = self.write_all(LEAVE_SEQ.as_bytes());
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }

    fn is_supported_terminal(&self) -> bool {
        true
    }
}

impl Drop for CtTerminal {
    fn drop(&mut self) {
        self.restore();
    }
}

#[derive(Debug)]
struct CtInput;

fn mods(m: KeyModifiers) -> KeyMods {
    KeyMods {
        shift: m.contains(KeyModifiers::SHIFT),
        ctrl: m.contains(KeyModifiers::CONTROL),
        alt: m.contains(KeyModifiers::ALT),
    }
}

impl TermInput for CtInput {
    fn read(&mut self, timeout: Duration) -> io::Result<Vec<TermEvent>> {
        let mut out = Vec::new();
        if !event::poll(timeout)? {
            return Ok(out);
        }
        while event::poll(Duration::ZERO)? {
            let e = match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    let key = match k.code {
                        KeyCode::Char(c) => Key::Char(c),
                        KeyCode::Enter => Key::Enter,
                        KeyCode::Tab => Key::Tab,
                        KeyCode::BackTab => Key::Tab,
                        KeyCode::Backspace => Key::Backspace,
                        KeyCode::Delete => Key::Delete,
                        KeyCode::Insert => Key::Insert,
                        KeyCode::Esc => Key::Esc,
                        KeyCode::Left => Key::Left,
                        KeyCode::Right => Key::Right,
                        KeyCode::Up => Key::Up,
                        KeyCode::Down => Key::Down,
                        KeyCode::Home => Key::Home,
                        KeyCode::End => Key::End,
                        KeyCode::PageUp => Key::PageUp,
                        KeyCode::PageDown => Key::PageDown,
                        KeyCode::F(n) => Key::F(n),
                        _ => continue,
                    };
                    let mut m = mods(k.modifiers);
                    if matches!(k.code, KeyCode::Char(_)) && !m.ctrl && !m.alt {
                        m.shift = false;
                    }
                    if k.code == KeyCode::BackTab {
                        m.shift = true;
                    }
                    TermEvent::Key(key, m)
                }
                Event::Paste(s) => TermEvent::Paste(s),
                Event::Resize(w, h) => TermEvent::Resize(w, h),
                Event::FocusGained => TermEvent::Focus(true),
                Event::FocusLost => TermEvent::Focus(false),
                Event::Mouse(m) => {
                    let md = mods(m.modifiers);
                    let (col, row) = (m.column, m.row);
                    let b = |b: event::MouseButton| match b {
                        event::MouseButton::Left => MouseButton::Left,
                        event::MouseButton::Right => MouseButton::Right,
                        event::MouseButton::Middle => MouseButton::Middle,
                    };
                    match m.kind {
                        MouseEventKind::Down(x) => TermEvent::Mouse {
                            kind: MouseKind::Press,
                            button: b(x),
                            mods: md,
                            col,
                            row,
                        },
                        MouseEventKind::Up(x) => TermEvent::Mouse {
                            kind: MouseKind::Release,
                            button: b(x),
                            mods: md,
                            col,
                            row,
                        },
                        MouseEventKind::Drag(x) => TermEvent::Mouse {
                            kind: MouseKind::Drag,
                            button: b(x),
                            mods: md,
                            col,
                            row,
                        },
                        MouseEventKind::ScrollDown => TermEvent::Scroll {
                            lines: 3,
                            cols: 0,
                            col,
                            row,
                        },
                        MouseEventKind::ScrollUp => TermEvent::Scroll {
                            lines: -3,
                            cols: 0,
                            col,
                            row,
                        },
                        MouseEventKind::ScrollRight => TermEvent::Scroll {
                            lines: 0,
                            cols: 3,
                            col,
                            row,
                        },
                        MouseEventKind::ScrollLeft => TermEvent::Scroll {
                            lines: 0,
                            cols: -3,
                            col,
                            row,
                        },
                        _ => continue,
                    }
                }
                _ => continue,
            };
            out.push(e);
        }
        Ok(out)
    }
}

//! Windows 以外の端末 (crossterm。06 §9.2)。

use std::io::{self, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};

use crate::terminal::{
    ENTER_SEQ, Key, KeyMods, LEAVE_SEQ, MouseButton, MouseKind, TermEvent, TermInput, Terminal,
};

#[derive(Debug)]
pub(crate) struct CtTerminal {
    active: bool,
    taken: bool,
    /// キーを区別して送る拡張 (kitty の方式) を尋ねるスレッド。入力を読む前に待つ
    probe: Arc<Probe>,
}

/// 拡張を使えるかを端末に尋ねた結果。答えは往復の時間だけ遅れる (答えない端末では 2 秒) ので、
/// 最初の画面を待たせずに裏で尋ねる。
#[derive(Debug, Default)]
struct Probe {
    /// 尋ね終えたら、有効にしたか
    enhanced: Mutex<Option<bool>>,
    done: Condvar,
}

impl Probe {
    fn run(&self) {
        // 落ちても、待っている側を起こす
        let on = std::panic::catch_unwind(crossterm::terminal::supports_keyboard_enhancement)
            .is_ok_and(|r| r.unwrap_or(false));
        if on {
            let mut o = io::stdout().lock();
            let _ = o.write_all(PUSH_KEYS.as_bytes()).and_then(|()| o.flush());
        }
        *self.enhanced.lock().unwrap_or_else(|e| e.into_inner()) = Some(on);
        self.done.notify_all();
    }

    /// 尋ね終えるのを待ち、有効にしたかを返す。
    fn wait(&self) -> bool {
        let mut g = self.enhanced.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match *g {
                Some(on) => return on,
                None => g = self.done.wait(g).unwrap_or_else(|e| e.into_inner()),
            }
        }
    }
}

/// キーを区別して送る拡張を有効にする列 (DISAMBIGUATE_ESCAPE_CODES を積む)。
const PUSH_KEYS: &str = "\u{1b}[>1u";
/// 積んだ拡張を戻す列。
const POP_KEYS: &str = "\u{1b}[<1u";

impl CtTerminal {
    pub(crate) fn open() -> io::Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        let mut t = Self {
            active: true,
            taken: false,
            probe: Arc::default(),
        };
        t.write_all(ENTER_SEQ.as_bytes())?;
        // 代替画面に入ってから積む。代替画面と通常の画面は積み方を別に持つので、
        // 異常終了で戻せなくても、代替画面を出れば元に戻る (05 §3.3、06 §9.2)
        let probe = t.probe.clone();
        let started = std::thread::Builder::new()
            .name("evo-keys".into())
            .spawn(move || probe.run());
        if started.is_err() {
            t.probe.run();
        }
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
        Some(Box::new(CtInput(Some(self.probe.clone()))))
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut o = io::stdout().lock();
        o.write_all(bytes)?;
        o.flush()
    }

    fn restore(&mut self) {
        if self.active {
            self.active = false;
            if self.probe.wait() {
                let _ = self.write_all(POP_KEYS.as_bytes());
            }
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
struct CtInput(Option<Arc<Probe>>);

fn mods(m: KeyModifiers) -> KeyMods {
    KeyMods {
        shift: m.contains(KeyModifiers::SHIFT),
        ctrl: m.contains(KeyModifiers::CONTROL),
        alt: m.contains(KeyModifiers::ALT),
    }
}

impl TermInput for CtInput {
    fn read(&mut self, timeout: Duration) -> io::Result<Vec<TermEvent>> {
        if let Some(p) = self.0.take() {
            // 答えを読むスレッドと、入力を取り合わない
            p.wait();
        }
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

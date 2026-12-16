//! evo-tui: 端末のフロントエンド (02 §1.1、05 §4、06 §4)。
//!
//! 画面は前のフレームとの差分だけを書き、同期出力 (DEC 2026) で囲む。
//! 本文の文字列に含まれる制御文字は、コアの表示の規則に加えて、書き出す直前にも除く。

#![warn(missing_docs)]

pub mod draw;
pub mod i18n;
pub mod screen;

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use evo_platform::{Clipboard, Key, KeyMods, MouseButton, MouseKind, TermEvent, Terminal};
use evo_ui::{
    ClipboardRequest, Effect, Event, Host, KeyCode, KeyEvent, Modifiers, PasteSource,
    PointerButton, PointerEvent, PointerKind, ScrollAmount, ShellModel, ViewModel, ViewRequest,
    Waker,
};

pub use evo_text::layout::CellMeasure;
pub use i18n::{Lang, Translator};

use draw::Layout;
use screen::Screen;

/// ループに届くもの。
enum Msg {
    Input(Vec<TermEvent>),
    InputClosed,
    Wake,
}

struct ChannelWaker(Sender<Msg>);

impl Waker for ChannelWaker {
    fn notify(&self) {
        let _ = self.0.send(Msg::Wake);
    }
}

/// 端末の入力をエディタのイベントに直す。
pub fn map_key(key: Key, mods: KeyMods) -> KeyEvent {
    let code = match key {
        Key::Char(c) => KeyCode::Char(c),
        Key::Enter => KeyCode::Enter,
        Key::Tab => KeyCode::Tab,
        Key::Backspace => KeyCode::Backspace,
        Key::Delete => KeyCode::Delete,
        Key::Insert => KeyCode::Insert,
        Key::Esc => KeyCode::Esc,
        Key::Left => KeyCode::Left,
        Key::Right => KeyCode::Right,
        Key::Up => KeyCode::Up,
        Key::Down => KeyCode::Down,
        Key::Home => KeyCode::Home,
        Key::End => KeyCode::End,
        Key::PageUp => KeyCode::PageUp,
        Key::PageDown => KeyCode::PageDown,
        Key::F(n) => KeyCode::F(n),
        Key::AltTap => KeyCode::AltTap,
    };
    KeyEvent::new(
        code,
        Modifiers {
            ctrl: mods.ctrl,
            alt: mods.alt,
            shift: mods.shift,
        },
    )
}

fn map_mods(m: KeyMods) -> Modifiers {
    Modifiers {
        ctrl: m.ctrl,
        alt: m.alt,
        shift: m.shift,
    }
}

/// 描画と入力の変換をまとめたもの。端末の入出力は持たない (試験で使える)。
#[derive(Debug)]
pub struct Frontend {
    tr: Translator,
    measure: CellMeasure,
    width: u16,
    height: u16,
    prev: Option<Screen>,
    layout: Layout,
    sent_size: Option<(u32, u32)>,
    last_view: Option<ViewModel>,
    last_shell: Option<ShellModel>,
    dragging: bool,
}

impl Frontend {
    /// 作る。
    pub fn new(lang: Lang, measure: CellMeasure, width: u16, height: u16) -> Self {
        Self {
            tr: Translator::new(lang),
            measure,
            width: width.max(1),
            height: height.max(1),
            prev: None,
            layout: Layout::default(),
            sent_size: None,
            last_view: None,
            last_shell: None,
            dragging: false,
        }
    }

    /// 翻訳する人。
    pub fn translator(&self) -> &Translator {
        &self.tr
    }

    /// 端末の大きさが変わった。
    pub fn set_size(&mut self, width: u16, height: u16) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.prev = None;
    }

    /// 前の画面を捨てて、次は全体を書く。
    pub fn invalidate(&mut self) {
        self.prev = None;
    }

    /// 最後に描いた画面。
    pub fn screen(&self) -> Option<&Screen> {
        self.prev.as_ref()
    }

    /// 端末の入力をエディタのイベントに直す。
    pub fn map_input(&mut self, ev: TermEvent) -> Vec<Event> {
        match ev {
            TermEvent::Key(k, m) => vec![Event::Key(map_key(k, m))],
            TermEvent::Paste(text) => vec![Event::Paste {
                text,
                source: PasteSource::Bracketed,
            }],
            TermEvent::Resize(w, h) => {
                self.set_size(w, h);
                Vec::new()
            }
            TermEvent::Focus(f) => vec![Event::Focus(f)],
            TermEvent::Scroll {
                lines, cols, row, ..
            } => {
                let Some(shell) = &self.last_shell else {
                    return Vec::new();
                };
                if row >= self.layout.editor_rows || shell.menu.is_some() || shell.help.is_some() {
                    return Vec::new();
                }
                let view = shell.editor;
                let mut out = Vec::new();
                if lines != 0 {
                    out.push(Event::Scroll {
                        view,
                        amount: ScrollAmount::Lines(lines),
                    });
                }
                if cols != 0 {
                    out.push(Event::Scroll {
                        view,
                        amount: ScrollAmount::Columns(cols),
                    });
                }
                out
            }
            TermEvent::Mouse {
                kind,
                button,
                mods,
                col,
                row,
            } => self.map_mouse(kind, button, mods, col, row),
        }
    }

    fn map_mouse(
        &mut self,
        kind: MouseKind,
        button: MouseButton,
        mods: KeyMods,
        col: u16,
        row: u16,
    ) -> Vec<Event> {
        let (Some(shell), Some(vm), Some(scr)) = (&self.last_shell, &self.last_view, &self.prev)
        else {
            return Vec::new();
        };
        if shell.menu.is_some() || shell.help.is_some() || shell.confirm.is_some() {
            return Vec::new();
        }
        let kind = match kind {
            MouseKind::Press => PointerKind::Press,
            MouseKind::Drag => PointerKind::Drag,
            MouseKind::Release => PointerKind::Release,
        };
        let button = match button {
            MouseButton::Left => PointerButton::Left,
            MouseButton::Middle => PointerButton::Middle,
            MouseButton::Right => PointerButton::Right,
        };
        let in_editor = row < self.layout.editor_rows;
        if kind == PointerKind::Press && !in_editor {
            return Vec::new();
        }
        if kind == PointerKind::Release && !self.dragging {
            return Vec::new();
        }
        self.dragging = match kind {
            PointerKind::Press => button == PointerButton::Left,
            PointerKind::Release => false,
            _ => self.dragging,
        };
        let row = row.min(self.layout.editor_rows.saturating_sub(1)) as usize;
        let x = col.saturating_sub(self.layout.gutter);
        let pos = match vm.lines.get(row).or(vm.lines.last()) {
            Some(line) if row < vm.lines.len() => draw::pos_at(scr, line, x),
            Some(line) => line.range.end,
            None => 0,
        };
        vec![Event::Pointer(PointerEvent {
            kind,
            button,
            mods: map_mods(mods),
            view: shell.editor,
            pos,
        })]
    }

    /// 画面を描き、端末に書くバイト列を返す。区画の大きさが変わればホストに知らせる。
    pub fn render(&mut self, host: &mut dyn Host) -> String {
        let mut shell = host.shell();
        let mut digits = self.last_view.as_ref().map_or(1, |v| v.gutter_digits);
        let mut lay;
        let mut vm;
        // 区画の大きさをホストに合わせる。行番号の桁が変わると幅も変わるので、桁が落ち着くまで繰り返す
        let mut tries = 0;
        loop {
            lay = draw::layout(
                &shell,
                &self.tr,
                &self.measure,
                self.width,
                self.height,
                digits,
            );
            let size = (u32::from(lay.editor_rows), u32::from(lay.text_width));
            if self.sent_size != Some(size) {
                self.sent_size = Some(size);
                let _ = host.handle(vec![Event::Resize {
                    rows: size.0,
                    width: size.1,
                }]);
                shell = host.shell();
            }
            vm = host.view(&ViewRequest {
                view: shell.editor,
                rows: u32::from(lay.editor_rows),
            });
            tries += 1;
            if vm.gutter_digits == digits || tries >= 4 {
                break;
            }
            digits = vm.gutter_digits;
        }
        let mut scr = Screen::new(self.width, self.height, self.measure);
        draw::draw(&mut scr, &lay, &self.tr, &shell, &vm);
        let out = scr.diff(self.prev.as_ref());
        self.prev = Some(scr);
        self.layout = lay;
        self.last_view = Some(vm);
        self.last_shell = Some(shell);
        out
    }
}

/// 端末での実行の設定。
#[derive(Debug, Clone)]
pub struct TuiOptions {
    /// 表示言語
    pub lang: Lang,
    /// 幅の測り方
    pub measure: CellMeasure,
}

/// 端末のフロントエンドの実行。
pub struct Tui {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    opts: TuiOptions,
}

impl std::fmt::Debug for Tui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tui")
    }
}

impl Tui {
    /// 作る。
    pub fn new(opts: TuiOptions) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx, opts }
    }

    /// ホストがループを起こすための Waker。
    pub fn waker(&self) -> Arc<dyn Waker> {
        Arc::new(ChannelWaker(self.tx.clone()))
    }

    /// 終わるまで回す。`deadline` はホストの次のタイマーの時刻。
    pub fn run<H: Host>(
        self,
        host: &mut H,
        term: &mut dyn Terminal,
        clipboard: &mut dyn Clipboard,
        deadline: impl Fn(&H) -> Option<Instant>,
    ) -> io::Result<()> {
        let (w, h) = term.size().unwrap_or((80, 24));
        let mut fe = Frontend::new(self.opts.lang, self.opts.measure, w, h);
        if let Some(mut input) = term.take_input() {
            let tx = self.tx.clone();
            std::thread::Builder::new()
                .name("evo-input".into())
                .spawn(move || {
                    loop {
                        match input.read(Duration::from_millis(500)) {
                            Ok(evs) if evs.is_empty() => {}
                            Ok(evs) => {
                                if tx.send(Msg::Input(evs)).is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                log::error!("入力を読めない: {e}");
                                let _ = tx.send(Msg::InputClosed);
                                break;
                            }
                        }
                    }
                })?;
        }
        let mut pending: Vec<Event> = Vec::new();
        let mut first = true;
        loop {
            if !first {
                let timeout = deadline(host)
                    .map(|d| d.saturating_duration_since(Instant::now()))
                    .unwrap_or(Duration::from_secs(3600));
                let msg = match self.rx.recv_timeout(timeout) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                };
                let mut msgs: Vec<Msg> = msg.into_iter().collect();
                // たまっている分もまとめて処理する
                while let Ok(m) = self.rx.try_recv() {
                    msgs.push(m);
                }
                for m in msgs {
                    match m {
                        Msg::Input(evs) => {
                            for ev in evs {
                                pending.extend(fe.map_input(ev));
                            }
                        }
                        Msg::InputClosed => {
                            return Err(io::Error::other("端末の入力が閉じた"));
                        }
                        Msg::Wake => {}
                    }
                }
            }
            first = false;
            // 効果を処理して、追いの入力 (クリップボードの読み出し) があれば続ける
            let mut quit = false;
            for _ in 0..8 {
                let effects = host.handle(std::mem::take(&mut pending));
                for e in effects {
                    match e {
                        Effect::Clipboard(ClipboardRequest::Write(s)) => {
                            if !clipboard.set(&s) {
                                log::warn!("クリップボードに書けない");
                            }
                        }
                        Effect::Clipboard(ClipboardRequest::Read) => {
                            if let Some(text) = clipboard.get() {
                                pending.push(Event::Paste {
                                    text,
                                    source: PasteSource::Clipboard,
                                });
                            }
                        }
                        Effect::Quit => quit = true,
                        _ => {}
                    }
                }
                if pending.is_empty() {
                    break;
                }
            }
            if quit {
                return Ok(());
            }
            let (w, h) = term.size().unwrap_or((80, 24));
            if (w, h) != (fe.width, fe.height) {
                fe.set_size(w, h);
            }
            let out = fe.render(host);
            term.write_all(out.as_bytes())?;
        }
    }
}

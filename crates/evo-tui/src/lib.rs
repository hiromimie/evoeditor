//! evo-tui: 端末のフロントエンド (02 §1.1、05 §4、06 §4)。
//!
//! 画面は前のフレームとの差分だけを書き、同期出力 (DEC 2026) で囲む。
//! 本文の文字列に含まれる制御文字は、コアの表示の規則に加えて、書き出す直前にも除く。

#![warn(missing_docs)]

pub mod draw;
pub mod i18n;
pub mod screen;
pub mod theme;

use std::collections::BTreeMap;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use evo_platform::{Clipboard, Key, KeyMods, MouseButton, MouseKind, TermEvent, Terminal};
use evo_ui::{
    ClipboardRequest, Effect, Event, Host, KeyCode, KeyEvent, Modifiers, PaneId, PasteSource,
    PointerButton, PointerEvent, PointerKind, ScrollAmount, ShellModel, Value, ViewModel,
    ViewRequest, Waker,
};

pub use evo_text::layout::CellMeasure;
pub use i18n::{Lang, Translator};

use draw::Layout;
use screen::{Hit, Screen};

/// 入力を読み、画面のスレッドへ渡す。読めなくなるか、渡す先がなくなると戻る。
fn read_input(input: &mut dyn evo_platform::TermInput, tx: &std::sync::mpsc::Sender<Msg>) {
    loop {
        match input.read(Duration::from_millis(500)) {
            Ok(evs) if evs.is_empty() => {}
            Ok(evs) => {
                if tx.send(Msg::Input(evs)).is_err() {
                    return;
                }
            }
            Err(e) => {
                log::error!("入力を読めない: {e}");
                return;
            }
        }
    }
}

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

/// 引いている画面の部品 (05 §2.13)。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Grab {
    /// 分割の境目
    Split(draw::Boundary),
    /// ツリーの右の境目
    Tree,
    /// スクロールバー (区画の番号、つまみの上の端からつかんだ所までの行数)
    Bar(usize, u16),
    /// 押しただけで済んだもの (離すまでの動きを捨てる)
    Done,
}

fn command(id: &str, args: impl IntoIterator<Item = (&'static str, Value)>) -> Vec<Event> {
    vec![Event::Command(
        evo_ui::CommandRequest::user(id, evo_ui::Invoker::Palette).with_args(Value::object(args)),
    )]
}

fn int(n: impl TryInto<i64>) -> Value {
    Value::Int(n.try_into().unwrap_or(i64::MAX))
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
    sent_size: BTreeMap<PaneId, (u32, u32)>,
    /// 送ったツリーの行数
    sent_tree_rows: Option<u32>,
    views: Vec<ViewModel>,
    last_shell: Option<ShellModel>,
    /// 左のボタンで引いている区画 (`layout.panes` の番号)
    dragging: Option<usize>,
    /// 左のボタンで引いている、画面の部品 (05 §2.13)
    grab: Option<Grab>,
    /// 押した行 (一番上の行から引き始めたかを見る)
    drag_row: u16,
    theme: Arc<theme::Theme>,
    depth: evo_ui::ColorDepth,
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
            sent_size: BTreeMap::new(),
            sent_tree_rows: None,
            views: Vec::new(),
            last_shell: None,
            dragging: None,
            grab: None,
            drag_row: 0,
            // 16色の端末では terminal を使う (ADR-0059)
            theme: Arc::new(theme::Theme::terminal()),
            depth: evo_ui::ColorDepth::Ansi16,
        }
    }

    /// テーマと使える色の数を決める (05 §5.3、§8)。次は全体を書く。
    pub fn set_theme(&mut self, theme: Arc<theme::Theme>, depth: evo_ui::ColorDepth) {
        self.theme = theme;
        self.depth = depth;
        self.prev = None;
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
                lines,
                cols,
                col,
                row,
                ..
            } => {
                let Some(shell) = &self.last_shell else {
                    return Vec::new();
                };
                if shell.menu.is_some() {
                    return Vec::new();
                }
                // キーの一覧とパレットは、ポインタの場所によらずそれを送る (05 §2.12)
                if shell.help.is_some() || shell.palette.is_some() {
                    return if lines != 0 {
                        vec![Event::Scroll {
                            view: shell.editor,
                            amount: ScrollAmount::Lines(lines),
                        }]
                    } else {
                        Vec::new()
                    };
                }
                if row >= self.layout.editor_rows {
                    return Vec::new();
                }
                // ツリーの上のホイール (v0.6.5)
                if let Some((tw, _)) = self.layout.tree
                    && col < tw
                {
                    return if lines != 0 {
                        vec![Event::TreeScroll { lines }]
                    } else {
                        Vec::new()
                    };
                }
                // ポインタの下の区画を動かす。境目やタブの行なら前に出ている区画
                let view = self
                    .layout
                    .pane_at(col, row)
                    .or(self.layout.focused())
                    .map_or(shell.editor, |p| p.view);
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
        let (Some(shell), Some(scr)) = (&self.last_shell, &self.prev) else {
            return Vec::new();
        };
        // 引いている画面の部品は、離すまでそれに渡す
        if let Some(g) = self.grab.clone()
            && kind != MouseKind::Press
        {
            if kind == MouseKind::Release {
                self.grab = None;
            }
            return self.drag_part(&g, col, row);
        }
        self.grab = None;
        let hit = (kind == MouseKind::Press && button == MouseButton::Left)
            .then(|| scr.hit_at(col, row).cloned());
        // 上に重なっているもの: 確認、キーの一覧、メニュー、パレットの順に、それだけが押せる
        if shell.confirm.is_some()
            || shell.help.is_some()
            || shell.menu.is_some()
            || shell.palette.is_some()
        {
            let Some(hit) = hit else {
                return Vec::new();
            };
            let ev = match hit {
                Some(Hit::Choice(i)) if shell.confirm.is_some() => {
                    command("confirm.accept", [("index", int(i))])
                }
                _ if shell.confirm.is_some() || shell.help.is_some() => Vec::new(),
                Some(Hit::Menu(i)) => command("menu.open", [("index", int(i))]),
                Some(Hit::MenuItem(i)) => command("menu.accept", [("index", int(i))]),
                Some(Hit::PaletteItem(i)) => command("palette.accept", [("index", int(i))]),
                Some(Hit::Nothing) => Vec::new(),
                // 外を押したら閉じる
                _ if shell.menu.is_some() => command("menu.close", []),
                _ => command("palette.cancel", []),
            };
            self.grab = Some(Grab::Done);
            return ev;
        }
        // 入力欄を開いている間は、タブを切り替えない
        match hit.flatten() {
            Some(Hit::Tab(v)) if shell.input.is_none() => {
                self.grab = Some(Grab::Done);
                return command("tab.activate", [("view", int(v.0))]);
            }
            Some(Hit::Command(id)) => {
                self.grab = Some(Grab::Done);
                return command(id, []);
            }
            _ => {}
        }
        // (選んでいる途中で通ったり離したりしたときは、下の区画の操作に渡す)
        if row == self.layout.status_row && self.dragging.is_none() {
            return Vec::new();
        }
        if kind == MouseKind::Press
            && button == MouseButton::Left
            && let Some(g) = self.grab_at(col, row)
        {
            self.dragging = None;
            self.grab = Some(g.clone());
            // バーのつまみの外を押したら、すぐ送る。ほかは引いたときに動かす
            return match g {
                Grab::Bar(..) => self.drag_part(&g, col, row),
                _ => Vec::new(),
            };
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
        // ツリーの上: 押したときだけ渡す (引いて動かす操作は入れない。v0.6.5)
        if let (Some((tw, rows)), Some(t)) = (self.layout.tree, &shell.tree)
            && col < tw
            && row < self.layout.editor_rows
            && self.dragging.is_none()
        {
            if kind != PointerKind::Press {
                return Vec::new();
            }
            let index = (row >= 1 && row <= rows).then(|| u32::from(row - 1));
            let on_marker = index.and_then(|i| t.rows.get(i as usize)).is_some_and(|r| {
                let x = (r.depth * 2 + 1) as u16;
                matches!(r.kind, evo_ui::TreeRowKind::Folder { .. }) && (col == x || col + 1 == x)
            });
            return vec![Event::TreePointer {
                kind,
                button,
                row: index,
                on_marker,
            }];
        }
        // 押したときは下の区画、引いている間と離したときは押した区画
        let index = match kind {
            PointerKind::Press => {
                let Some(i) = self
                    .layout
                    .panes
                    .iter()
                    .position(|p| p.contains_text(col, row))
                else {
                    // タブの行の端や、下の区画
                    return Vec::new();
                };
                i
            }
            _ => match self.dragging {
                Some(i) => i,
                None if kind == PointerKind::Release => return Vec::new(),
                None => match self
                    .layout
                    .panes
                    .iter()
                    .position(|p| p.contains_text(col, row))
                {
                    Some(i) => i,
                    None => return Vec::new(),
                },
            },
        };
        if kind == PointerKind::Press {
            self.drag_row = row;
        }
        self.dragging = match kind {
            PointerKind::Press if button == PointerButton::Left => Some(index),
            PointerKind::Press | PointerKind::Release => None,
            _ => self.dragging,
        };
        let (Some(pane), Some(vm)) = (self.layout.panes.get(index), self.views.get(index)) else {
            return Vec::new();
        };
        // 左右並びの差分のビューなら、押した側の列
        let cols = draw::view_columns(pane, vm);
        let (rect, lines) = cols
            .iter()
            .rev()
            .find(|(r, _)| col >= r.x)
            .or(cols.first())
            .map(|(r, l)| (r.clone(), *l))
            .expect("列がある");
        let rect = &rect;
        // 引いている間に区画の上下へ出た行数 (05 §2.12)
        let overflow = if kind != PointerKind::Drag {
            0
        } else if row < rect.y {
            i32::from(row) - i32::from(rect.y)
        } else if row == 0 && self.drag_row > 0 {
            // 区画が画面の一番上にあると、その上へは出られない。下から来たら、出たとみなす
            -1
        } else {
            (i32::from(row) - i32::from(rect.y + rect.rows.saturating_sub(1))).max(0)
        };
        let row = row.saturating_sub(rect.y).min(rect.rows.saturating_sub(1)) as usize;
        let x = col
            .saturating_sub(rect.x + rect.gutter)
            .min(rect.text_width);
        // 片側にない行 (空の行) を押したら、上の行の終わりに置く
        let row = (0..=row.min(lines.len().saturating_sub(1)))
            .rev()
            .find(|&r| lines[r].line != u64::MAX)
            .unwrap_or(row);
        let pos = match lines.get(row).or(lines.last()) {
            Some(line) if line.line == u64::MAX => return Vec::new(),
            Some(line) if row < lines.len() => {
                // 折り返した行の右の外を押したら、その表示行の最後の文字の前に置く
                let wrapped = lines.get(row + 1).is_some_and(|n| n.line == line.line);
                let w: u32 = line.segments.iter().map(|s| s.width).sum();
                let x = if wrapped && u32::from(x) >= w {
                    (w.saturating_sub(1)) as u16
                } else {
                    x
                };
                draw::pos_at(scr, line, x)
            }
            Some(line) => line.range.end,
            None => 0,
        };
        // 折りたたみの印を押したら開閉する (05 §2.14)
        if kind == PointerKind::Press
            && button == PointerButton::Left
            && col + 1 == rect.x + rect.gutter
            && let Some(l) = lines.get(row).filter(|l| l.gutter.fold.is_some())
        {
            self.dragging = None;
            self.grab = Some(Grab::Done);
            return command(
                "view.toggle_fold",
                [("line", int(l.line)), ("view", int(rect.view.0))],
            );
        }
        // 折り返した行の続きでは、行の頭からの桁が分からない
        let first = lines.get(row).is_some_and(|l| l.gutter.number.is_some());
        vec![Event::Pointer(PointerEvent {
            kind,
            button,
            mods: map_mods(mods),
            view: rect.view,
            pos,
            overflow,
            col: (first && cols.len() == 1).then_some(u32::from(x)),
        })]
    }

    /// 押した所にある、引いて動かせる部品 (05 §2.13)。
    fn grab_at(&self, col: u16, row: u16) -> Option<Grab> {
        if row >= self.layout.editor_rows {
            return None;
        }
        if self.layout.tree.is_some_and(|(tw, _)| col == tw) {
            return Some(Grab::Tree);
        }
        let bar =
            self.layout.panes.iter().enumerate().find(|(_, p)| {
                p.scrollbar && col == p.x + p.width && row >= p.y && row < p.y + p.rows
            });
        if let Some((i, p)) = bar {
            let (top, len) = draw::scroll_thumb(p.rows, &self.views.get(i)?.scroll);
            let at = row - p.y;
            // つまみの上なら、つかんだ所を保つ。外なら、つまみの真ん中をそこへ
            let offset = if at >= top && at < top + len {
                at - top
            } else {
                len / 2
            };
            return Some(Grab::Bar(i, offset));
        }
        // 内側の分割の境目が先に入っている
        self.layout
            .boundaries
            .iter()
            .find(|b| b.contains(col, row))
            .cloned()
            .map(Grab::Split)
    }

    /// つかんだ部品を、ポインタの位置まで動かす。
    fn drag_part(&self, g: &Grab, col: u16, row: u16) -> Vec<Event> {
        match g {
            Grab::Done => Vec::new(),
            Grab::Tree => command("tree.set_width", [("width", int(col))]),
            Grab::Split(b) => command(
                "view.set_split",
                [
                    (
                        "path",
                        Value::Array(b.path.iter().map(|i| int(*i)).collect()),
                    ),
                    ("index", int(b.index)),
                    ("permille", int(b.permille(col, row))),
                ],
            ),
            Grab::Bar(i, offset) => {
                let (Some(p), Some(v)) = (self.layout.panes.get(*i), self.views.get(*i)) else {
                    return Vec::new();
                };
                let top = row.saturating_sub(p.y).min(p.rows).saturating_sub(*offset);
                if top == draw::scroll_thumb(p.rows, &v.scroll).0 {
                    return Vec::new(); // つまみは動かない
                }
                let Some(line) = draw::scroll_line_at(p.rows, v.scroll.total_lines, top) else {
                    return Vec::new();
                };
                vec![Event::Scroll {
                    view: p.view,
                    amount: ScrollAmount::ToLine(u32::try_from(line).unwrap_or(u32::MAX)),
                }]
            }
        }
    }

    /// 文字の幅の測り方を変える (設定を読み直したとき。06 §6.5)。
    pub fn set_measure(&mut self, measure: CellMeasure) {
        self.measure = measure;
        self.prev = None;
    }

    /// 画面を描き、端末に書くバイト列を返す。区画の大きさが変わればホストに知らせる。
    pub fn render(&mut self, host: &mut dyn Host) -> String {
        let mut shell = host.shell();
        let mut digits: BTreeMap<PaneId, u32> = self
            .layout
            .panes
            .iter()
            .zip(&self.views)
            .map(|(p, v)| (p.pane, v.gutter_digits))
            .collect();
        let mut lay;
        let mut views;
        // 区画の大きさをホストに合わせる。行番号の桁が変わると幅も変わるので、桁が落ち着くまで繰り返す
        let mut tries = 0;
        loop {
            lay = draw::layout(
                &shell,
                &self.tr,
                &self.measure,
                self.width,
                self.height,
                &|id| digits.get(&id).copied().unwrap_or(1),
            );
            let mut resize = Vec::new();
            for p in &lay.panes {
                let size = (u32::from(p.rows), u32::from(p.text_width));
                if self.sent_size.get(&p.pane) != Some(&size) {
                    self.sent_size.insert(p.pane, size);
                    resize.push(Event::Resize {
                        pane: (!shell.panes.is_empty()).then_some(p.pane),
                        rows: size.0,
                        width: size.1,
                    });
                }
            }
            self.sent_size
                .retain(|id, _| lay.panes.iter().any(|p| p.pane == *id));
            if let Some((_, rows)) = lay.tree
                && self.sent_tree_rows != Some(u32::from(rows))
            {
                self.sent_tree_rows = Some(u32::from(rows));
                resize.push(Event::TreeResize {
                    rows: u32::from(rows),
                });
            }
            if !resize.is_empty() {
                let _ = host.handle(resize);
                shell = host.shell();
            }
            views = lay
                .panes
                .iter()
                .map(|p| {
                    host.view(&ViewRequest {
                        view: p.view,
                        rows: u32::from(p.rows),
                    })
                })
                .collect::<Vec<_>>();
            tries += 1;
            let mut settled = true;
            for (p, v) in lay.panes.iter().zip(&views) {
                if digits.get(&p.pane).copied().unwrap_or(1) != v.gutter_digits {
                    digits.insert(p.pane, v.gutter_digits);
                    settled = false;
                }
            }
            if settled || tries >= 4 {
                break;
            }
        }
        let mut scr = Screen::new(self.width, self.height, self.measure);
        scr.set_theme(self.theme.clone());
        scr.set_color_depth(self.depth);
        draw::draw(&mut scr, &lay, &self.tr, &shell, &views);
        let out = scr.diff(self.prev.as_ref());
        self.prev = Some(scr);
        if self.dragging.is_some_and(|i| i >= lay.panes.len()) {
            self.dragging = None;
        }
        self.layout = lay;
        self.views = views;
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
    /// テーマ (05 §5.3)
    pub theme: Arc<theme::Theme>,
    /// 使える色の数 (05 §8)
    pub colors: evo_ui::ColorDepth,
}

/// 動いている間に替えられる見た目 (設定を読み直したとき。v0.6.9。06 §6.5)。
#[derive(Debug, Clone)]
pub struct Appearance {
    /// テーマ
    pub theme: Arc<theme::Theme>,
    /// 使える色の数
    pub colors: evo_ui::ColorDepth,
    /// 幅の測り方
    pub measure: CellMeasure,
}

/// 次に描くときに当てる見た目の置き場所。
pub type AppearanceSlot = Arc<std::sync::Mutex<Option<Appearance>>>;

/// 端末のフロントエンドの実行。
pub struct Tui {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    opts: TuiOptions,
    next: AppearanceSlot,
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
        Self {
            tx,
            rx,
            opts,
            next: AppearanceSlot::default(),
        }
    }

    /// 見た目を替えるための置き場所。入れておくと、次に描くときに当てる。
    pub fn appearance(&self) -> AppearanceSlot {
        self.next.clone()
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
        fe.set_theme(self.opts.theme.clone(), self.opts.colors);
        if let Some(mut input) = term.take_input() {
            let tx = self.tx.clone();
            std::thread::Builder::new()
                .name("evo-input".into())
                .spawn(move || {
                    let read = AssertUnwindSafe(|| read_input(input.as_mut(), &tx));
                    if catch_unwind(read).is_err() {
                        log::error!("入力を読むスレッドが落ちた");
                    }
                    // 入力がなければ操作できないので、端末を戻して終わる (06 §6.2)
                    let _ = tx.send(Msg::InputClosed);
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
            let next = self.next.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(a) = next {
                fe.set_measure(a.measure);
                fe.set_theme(a.theme, a.colors);
            }
            let out = fe.render(host);
            term.write_all(out.as_bytes())?;
        }
    }
}

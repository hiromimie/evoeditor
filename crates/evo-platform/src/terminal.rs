//! 端末 (06 §4)。
//!
//! evo-tui はこの trait を通して入力を受け取り、描画する。Windows の実装は VT の入力を
//! 自前で解釈する (ADR-0034)。ほかの OS は crossterm で読む。

use std::io;
use std::time::Duration;

/// 端末の入力のイベント。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermEvent {
    /// キー
    Key(Key, KeyMods),
    /// bracketed paste で届いた文字列
    Paste(String),
    /// マウスのボタン
    Mouse {
        /// 押した、離した、押したまま動かした
        kind: MouseKind,
        /// ボタン
        button: MouseButton,
        /// 修飾キー
        mods: KeyMods,
        /// 列 (0 から)
        col: u16,
        /// 行 (0 から)
        row: u16,
    },
    /// ホイール (正は下と右)
    Scroll {
        /// 縦の行数
        lines: i32,
        /// 横の桁数
        cols: i32,
        /// 列
        col: u16,
        /// 行
        row: u16,
    },
    /// 大きさが変わった (列、行)
    Resize(u16, u16),
    /// フォーカス
    Focus(bool),
}

/// キー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    /// 文字
    Char(char),
    /// Enter
    Enter,
    /// Tab
    Tab,
    /// Backspace
    Backspace,
    /// Delete
    Delete,
    /// Insert
    Insert,
    /// Esc
    Esc,
    /// ←
    Left,
    /// →
    Right,
    /// ↑
    Up,
    /// ↓
    Down,
    /// Home
    Home,
    /// End
    End,
    /// PageUp
    PageUp,
    /// PageDown
    PageDown,
    /// ファンクションキー
    F(u8),
    /// Alt だけを押して離した
    AltTap,
}

/// 修飾キー。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyMods {
    /// Shift
    pub shift: bool,
    /// Ctrl
    pub ctrl: bool,
    /// Alt
    pub alt: bool,
}

impl KeyMods {
    /// Ctrl
    pub const CTRL: KeyMods = KeyMods {
        shift: false,
        ctrl: true,
        alt: false,
    };
    /// Alt
    pub const ALT: KeyMods = KeyMods {
        shift: false,
        ctrl: false,
        alt: true,
    };
    /// Shift
    pub const SHIFT: KeyMods = KeyMods {
        shift: true,
        ctrl: false,
        alt: false,
    };
}

/// マウスのボタン。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    /// 左
    Left,
    /// 中
    Middle,
    /// 右
    Right,
}

/// マウスの操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    /// 押した
    Press,
    /// 離した
    Release,
    /// 押したまま動かした
    Drag,
}

/// 入力の読み手。入力スレッドへ移せる。
pub trait TermInput: Send {
    /// 入力を待つ。`timeout` までに何もなければ空を返す。
    fn read(&mut self, timeout: Duration) -> io::Result<Vec<TermEvent>>;
}

/// 端末。作るとモードを設定し、`restore` か破棄で元に戻す (06 §4.1)。
pub trait Terminal: Send {
    /// 大きさ (列、行)。
    fn size(&self) -> io::Result<(u16, u16)>;
    /// 入力の読み手を取り出す (1回だけ)。
    fn take_input(&mut self) -> Option<Box<dyn TermInput>>;
    /// まとめて書き出す。
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// モードを元に戻す。何度呼んでもよい。
    fn restore(&mut self);
    /// Windows Terminal の中で動いているか (06 §1、ADR-0025)。
    fn is_supported_terminal(&self) -> bool;
}

/// 画面の設定を入れる列 (代替画面、bracketed paste、マウス、フォーカス)。
pub(crate) const ENTER_SEQ: &str = "\u{1b}[?1049h\u{1b}[?2004h\u{1b}[?1000h\u{1b}[?1002h\u{1b}[?1006h\u{1b}[?1004h\u{1b}[?9001h\u{1b}[H\u{1b}[2J";
/// 画面の設定を戻す列。
pub(crate) const LEAVE_SEQ: &str = "\u{1b}[?9001l\u{1b}[?1004l\u{1b}[?1006l\u{1b}[?1002l\u{1b}[?1000l\u{1b}[?2004l\u{1b}[0m\u{1b}[?25h\u{1b}[0 q\u{1b}[?1049l";

/// 端末を開く。
pub fn open_terminal() -> io::Result<Box<dyn Terminal>> {
    #[cfg(windows)]
    {
        Ok(Box::new(crate::win::console::WinTerminal::open()?))
    }
    #[cfg(not(windows))]
    {
        Ok(Box::new(crate::unix::CtTerminal::open()?))
    }
}

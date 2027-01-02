//! フロントエンドからの入力 (05 §3.1)。

use crate::host::Capabilities;
use crate::value::Value;
use crate::view::ViewId;

/// 入力。
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Event {
    /// キー。キーマップの解決はコアが行う
    Key(KeyEvent),
    /// IME
    Ime(ImeEvent),
    /// 貼り付け
    Paste {
        /// 貼り付けた文字列
        text: String,
        /// 出どころ
        source: PasteSource,
    },
    /// マウス
    Pointer(PointerEvent),
    /// 入力欄かパレットの欄の中を、左のボタンで押した (0.11。05 §2.22)
    FieldPointer {
        /// 種類
        kind: PointerKind,
        /// 上からの欄の番号 (パレットでは 0)
        field: usize,
        /// 欄に出している文字列の中の位置 (バイト)
        pos: usize,
        /// 修飾キー (Shift なら、選択を伸ばす)
        mods: Modifiers,
    },
    /// スクロール
    Scroll {
        /// 対象のビュー
        view: ViewId,
        /// 量
        amount: ScrollAmount,
    },
    /// ビューの選択を、始まりとカーソルの位置で決める (0.10。読み上げのソフトや再変換から)。
    /// 同じ位置なら選択なし。位置は書記素の境界に寄せる
    Select {
        /// 対象のビュー
        view: ViewId,
        /// 選択の始まり (バイト)
        anchor: usize,
        /// カーソル (バイト)
        head: usize,
    },
    /// 表示できる大きさ (行数と、計測の単位の幅)
    Resize {
        /// 区画 (05 §2.5.2)。`None` なら前に出ている区画
        pane: Option<crate::shell::PaneId>,
        /// 本文を描ける行数 (タブの帯を除く)
        rows: u32,
        /// 本文を描ける幅 (行番号の欄を除く)
        width: u32,
    },
    /// ファイルツリーの表示できる行数 (v0.3。05 §2.7)
    TreeResize {
        /// 行数
        rows: u32,
    },
    /// ファイルツリーの上のマウス (v0.6.5。05 §2.7.1)
    TreePointer {
        /// 種類
        kind: PointerKind,
        /// ボタン
        button: PointerButton,
        /// 見えている行の番号 (0 が `TreeModel::rows` の最初)。行の外なら `None`
        row: Option<u32>,
        /// 行の頭の印 (▸ ▾) の上か
        on_marker: bool,
    },
    /// ファイルツリーの上のホイール (v0.6.5)
    TreeScroll {
        /// 行の数 (正は下へ)
        lines: i32,
    },
    /// フォーカスを得た (true) か失った (false)
    Focus(bool),
    /// コマンド
    Command(CommandRequest),
    /// 能力が変わった
    CapabilitiesChanged(Capabilities),
}

/// キー入力。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyEvent {
    /// キー
    pub code: KeyCode,
    /// 修飾キー
    pub mods: Modifiers,
}

impl KeyEvent {
    /// 作る。
    pub fn new(code: KeyCode, mods: Modifiers) -> Self {
        Self { code, mods }
    }

    /// 修飾キーなしの文字。
    pub fn char(c: char) -> Self {
        Self::new(KeyCode::Char(c), Modifiers::NONE)
    }
}

/// キー。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum KeyCode {
    /// 文字 (Shift を押していれば、その結果の文字)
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
    /// ファンクションキー (1〜24)
    F(u8),
    /// Alt キーだけを押して離した (メニューを開くため。05 §3.3)
    AltTap,
}

/// 修飾キー。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Modifiers {
    /// Ctrl
    pub ctrl: bool,
    /// Alt
    pub alt: bool,
    /// Shift
    pub shift: bool,
}

impl Modifiers {
    /// なし
    pub const NONE: Modifiers = Modifiers {
        ctrl: false,
        alt: false,
        shift: false,
    };
    /// Ctrl
    pub const CTRL: Modifiers = Modifiers {
        ctrl: true,
        alt: false,
        shift: false,
    };
    /// Shift
    pub const SHIFT: Modifiers = Modifiers {
        ctrl: false,
        alt: false,
        shift: true,
    };
    /// Alt
    pub const ALT: Modifiers = Modifiers {
        ctrl: false,
        alt: true,
        shift: false,
    };
    /// Ctrl+Shift
    pub const CTRL_SHIFT: Modifiers = Modifiers {
        ctrl: true,
        alt: false,
        shift: true,
    };
}

/// IME (05 §3.1)。TUI では端末が未確定の文字列を表示するので、確定だけが届く (06 §4.2)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ImeEvent {
    /// 未確定の文字列
    Preedit {
        /// 文字列
        text: String,
        /// 未確定の文字列の中のカーソル (バイト)
        cursor: Option<usize>,
        /// 変換している文節の範囲 (バイト。分からなければ `None`。0.10)
        target: Option<std::ops::Range<usize>>,
    },
    /// 確定
    Commit {
        /// 確定した文字列
        text: String,
    },
    /// 取り消し
    Cancel,
}

/// 貼り付けの出どころ (ADR-0034)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum PasteSource {
    /// 端末の bracketed paste
    Bracketed,
    /// クリップボードの読み出しの結果
    Clipboard,
}

/// マウスの入力。位置はフロントエンドが論理位置に直して渡す (05 §3.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PointerEvent {
    /// 種類
    pub kind: PointerKind,
    /// ボタン
    pub button: PointerButton,
    /// 修飾キー
    pub mods: Modifiers,
    /// 対象のビュー
    pub view: ViewId,
    /// 当たった文書のバイト位置 (書記素の境界)
    pub pos: usize,
    /// ポインタが区画の上 (負) か下 (正) に出た行の数。区画の中なら 0 (0.7。05 §2.12)
    pub overflow: i32,
    /// 見えている本文の左端から数えた、ポインタの表示の桁 (行の終わりより右も数える。横の
    /// スクロールは足さない)。折り返した行の続きなど、分からなければ `None` (0.9。04 §2.3)
    pub col: Option<u32>,
}

/// マウスの入力の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum PointerKind {
    /// 押した
    Press,
    /// 押したまま動かした
    Drag,
    /// 離した
    Release,
}

/// マウスのボタン。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum PointerButton {
    /// 左
    Left,
    /// 右
    Right,
    /// 中
    Middle,
}

/// スクロールの量。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ScrollAmount {
    /// 行数 (正で下へ)
    Lines(i32),
    /// 計測の単位の幅 (正で右へ)
    Columns(i32),
    /// この行 (0 から) が表示の一番上に来るように (スクロールバー。契約 0.8)
    ToLine(u32),
}

/// コマンドの要求 (05 §3.1)。
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CommandRequest {
    /// コマンド ID (`edit.undo` など)
    pub id: String,
    /// 引数
    pub args: Value,
    /// 出どころ (ADR-0043)
    pub origin: EditOrigin,
    /// 呼び出し元 (ADR-0045)
    pub invoker: Invoker,
}

impl CommandRequest {
    /// 利用者がメニューなどから呼ぶコマンド。
    pub fn user(id: impl Into<String>, invoker: Invoker) -> Self {
        Self {
            id: id.into(),
            args: Value::Null,
            origin: EditOrigin::User,
            invoker,
        }
    }

    /// 引数を付ける。
    pub fn with_args(mut self, args: Value) -> Self {
        self.args = args;
        self
    }
}

/// 編集の出どころ (ADR-0043)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum EditOrigin {
    /// 利用者
    #[default]
    User,
    /// AI
    Ai,
    /// 外部のエージェント
    Agent,
    /// LSP
    Lsp,
    /// 外部でのファイルの変更
    External,
}

/// コマンドの呼び出し元 (ADR-0045)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Invoker {
    /// キー
    #[default]
    Key,
    /// メニューやパレット
    Palette,
    /// 外部からの操作
    External,
    /// 拡張
    Extension,
}

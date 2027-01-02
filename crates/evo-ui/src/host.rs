//! 窓口の trait、フロントエンド向けの効果、能力 (05 §2.1、§6.1、§8)。

use std::ops::Range;

use crate::event::Event;
use crate::message::Notice;
use crate::shell::ShellModel;
use crate::view::{ViewId, ViewModel, ViewRequest};

/// フロントエンドから見た窓口 (ADR-0035)。evo-app が実装する。
pub trait Host {
    /// たまった入力をまとめて渡す (空の列でもよい)。実装は先にジョブの結果と
    /// シェルの通知を Core に入れ、次に入力を届いた順に入れる。
    /// 返すのはフロントエンド向けの効果だけで、`Redraw` は1つにまとめる。
    fn handle(&mut self, events: Vec<Event>) -> Vec<Effect>;
    /// 見えている範囲の表示モデル。
    fn view(&mut self, request: &ViewRequest) -> ViewModel;
    /// 画面全体の構成。
    fn shell(&mut self) -> ShellModel;
    /// ビューの本文の一部 (0.10)。読み上げのソフトや再変換に使う。1回に [`TEXT_LIMIT`] まで。
    /// 範囲は文字の境目へ広げずに縮めてそろえ、実際に返した範囲も返す。ビューがなければ `None`。
    fn text(&self, view: ViewId, range: Range<usize>) -> Option<TextSlice> {
        let _ = (view, range);
        None
    }
}

/// [`Host::text`] で1回に受け取れる大きさ (バイト)。
pub const TEXT_LIMIT: usize = 1024 * 1024;

/// 本文の一部 (0.10)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TextSlice {
    /// 文書の版番号 (`ViewModel::version` と同じ)
    pub version: u64,
    /// 文書全体の長さ (バイト)
    pub len: usize,
    /// 返した範囲 (バイト)
    pub range: Range<usize>,
    /// 本文そのまま (制御文字も入る。画面には `ViewModel` を描く)
    pub text: String,
}

/// evo-app のスレッドからフロントエンドのループを起こす。
pub trait Waker: Send + Sync {
    /// 起こす。
    fn notify(&self);
}

/// フロントエンド向けの効果 (05 §6.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Effect {
    /// 表示の更新が要る (ビュー単位。空なら全体)
    Redraw(Vec<ViewId>),
    /// クリップボード
    Clipboard(ClipboardRequest),
    /// 利用者への表示 (ステータスの領域にも出る)
    Notice(Notice),
    /// フロントエンドが登録したコマンドが選ばれた (ID。0.11。05 §2.22)
    Command(String),
    /// 終了。確認を経た後にだけ出る (ADR-0036)
    Quit,
}

/// クリップボードの要求。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ClipboardRequest {
    /// 書き込む
    Write(String),
    /// 読み出す。結果は `Event::Paste` (出どころはクリップボード) で戻す
    Read,
}

/// フロントエンドの能力 (05 §8)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Capabilities {
    /// プロポーショナルフォント
    pub proportional: bool,
    /// ピクセル単位のスクロール
    pub pixel_scroll: bool,
    /// 色数
    pub colors: ColorDepth,
    /// IME の未確定文字列をフロントエンドがその場に出せるか (TUI は端末が出す)
    pub inline_preedit: bool,
    /// マウス
    pub mouse: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            proportional: false,
            pixel_scroll: false,
            colors: ColorDepth::Ansi16,
            inline_preedit: false,
            mouse: true,
        }
    }
}

/// 色数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ColorDepth {
    /// 16色
    Ansi16,
    /// 256色
    Ansi256,
    /// 24ビット
    TrueColor,
}

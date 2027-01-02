//! evoeditor の境界型と、フロントエンドから見た窓口の trait [`Host`] (05)。
//!
//! 境界にはセルの座標もピクセルも色の値も入れない (05 B1)。位置は文書のバイト位置、
//! 見た目は装飾の種類で表す。外部のクレートには依存しない (serde は任意の feature)。
//! 列挙には `#[non_exhaustive]` を付ける (05 B8)。フロントエンドは知らない種類を無視する。

mod event;
mod host;
mod message;
mod shell;
mod value;
mod view;

pub use event::{
    CommandRequest, EditOrigin, Event, ImeEvent, Invoker, KeyCode, KeyEvent, Modifiers,
    PasteSource, PointerButton, PointerEvent, PointerKind, ScrollAmount,
};
pub use host::{
    Capabilities, ClipboardRequest, ColorDepth, Effect, Host, TEXT_LIMIT, TextSlice, Waker,
};
pub use message::{Message, MessageArg, Notice, Severity};
pub use shell::{
    ConfirmModel, DriveKind, GitMark, HelpModel, HelpRow, InputField, InputKind, InputModel,
    InputToggle, KeyTarget, MenuChild, MenuGroup, MenuItem, MenuModel, PaletteItem, PaletteModel,
    PaneId, PaneModel, PopupItem, PopupKind, PopupLine, PopupModel, ShellModel, SignatureModel,
    SplitDir, SplitModel, StatusItem, TabModel, TreeModel, TreeRow, TreeRowKind,
};
pub use value::Value;
pub use view::{
    ControlCharKind, CursorShape, Decoration, DiagSeverity, DiffKind, DisplayLine, FoldMark,
    Gutter, Preedit, ScrollInfo, Segment, ViewCursor, ViewId, ViewModel, ViewRequest,
    WhitespaceKind,
};

/// 境界の契約の版番号 (ADR-0037)。互換を壊す変更で major、追加で minor を上げる。
/// GUI の試作で境界を確かめるまでは 0.x にし、その間は互換を壊す変更でも minor を上げる (ADR-0048)。
/// 0.2: 区画とタブ、`Resize` の区画 (v0.2。ADR-0053)。
/// 0.3: 状態表示の言語、ファイルツリー (v0.3。ADR-0054)。
/// 0.6: ツリーのキーの案内、行の印、ツリーのマウス (v0.6.5。ADR-0084)。
/// 0.7: 入力欄の選択、隠れた知らせの文、ポインタが区画の外に出た行数 (v0.6.8。ADR-0087)。
/// 0.9: 引数の案内、折りたたみの印、ポインタの表示の桁 (v0.6.14。ADR-0094)。
/// 0.10: 未確定の文字列の文節と入力欄、選択の始まり、キーの届く所、本文の読み取りと選択
/// (v0.6.31。ADR-0114)。
/// 0.11: 子のメニュー、欄の中を押した位置、画面の側の操作 (v0.8.0。ADR-0117)。
pub const CONTRACT_VERSION: ContractVersion = ContractVersion {
    major: 0,
    minor: 11,
};

/// 契約の版番号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ContractVersion {
    /// 互換を壊す変更で上げる
    pub major: u16,
    /// 追加で上げる
    pub minor: u16,
}

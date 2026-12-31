//! 表示モデル (05 §4、§5)。

use std::borrow::Cow;
use std::ops::Range;

/// ビューの ID。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ViewId(pub u64);

/// 表示モデルの要求 (05 §4.1)。スクロールの基準はビューが持つ (05 §4.3)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ViewRequest {
    /// 対象のビュー
    pub view: ViewId,
    /// 見えている行数
    pub rows: u32,
}

/// 見えている範囲の表示モデル。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ViewModel {
    /// ビュー
    pub view: ViewId,
    /// 文書の版番号
    pub version: u64,
    /// 表示行 (v0.1 は折り返さないので論理行と同じ)
    pub lines: Vec<DisplayLine>,
    /// カーソル
    pub cursors: Vec<ViewCursor>,
    /// カーソルの形
    pub cursor_shape: CursorShape,
    /// スクロールの情報
    pub scroll: ScrollInfo,
    /// 行番号の欄の最大の桁数 (欄の幅を決めるため)
    pub gutter_digits: u32,
    /// 左右並びの差分のビューの列 (05 §2.6)。列の行は位置合わせした行でそろえ、
    /// 片側にない行は、本文の範囲を持たない空の行 (`line` が `u64::MAX`) で埋める。
    /// 空でなければ `lines` は使わない
    pub columns: Vec<Vec<DisplayLine>>,
    /// 行番号の左に診断の印の1桁を取るか (言語サーバーが付いている文書。v0.5)。
    /// 真なら `gutter_digits` はその1桁を含み、印は欄の一番左に描く
    pub diag_column: bool,
    /// 行番号の左に取る blame の欄の桁数 (区切りの1桁を含む。0 は出さない。v0.6.1)。
    /// `gutter_digits` はこの桁を含み、欄は行番号の欄の一番左に描く
    pub blame_width: u32,
    /// 主カーソルの位置に出す、日本語入力の未確定の文字列 (0.10)。行の区間にも、
    /// 仮想の文字として入っている
    pub preedit: Option<Preedit>,
}

/// 日本語入力の未確定の文字列 (0.10。制御文字を除いた後のもの)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Preedit {
    /// 文字列
    pub text: String,
    /// 文字列の中のカーソル (バイト)
    pub cursor: usize,
    /// 変換している文節の範囲 (バイト)
    pub target: Option<Range<usize>>,
}

/// 表示行。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DisplayLine {
    /// 論理行の番号 (0 から)
    pub line: u64,
    /// 文書の中のバイト範囲 (とても長い行では一部分。ADR-0033)
    pub range: Range<usize>,
    /// 行の版番号 (内容か表示の設定が変わったら変わる。キャッシュの無効化に使う)
    pub version: u64,
    /// 範囲の始まりの表示桁 (横にスクロールしていれば 0 より大きい)
    pub start_col: u32,
    /// テキストの区間
    pub segments: Vec<Segment>,
    /// 行全体の装飾 (diff の行など)
    pub line_decorations: Vec<Decoration>,
    /// 行番号の欄
    pub gutter: Gutter,
}

/// テキストの区間。`text` は制御文字を含まない (05 B6)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Segment {
    /// 描く文字列。タブは空白で表す
    pub text: String,
    /// 本文のバイト範囲。仮想の文字 (制御文字の表記、IME の未確定文字列) なら元の文字の範囲か `None`
    pub source: Option<Range<usize>>,
    /// 幅 (計測の単位)
    pub width: u32,
    /// 装飾
    pub decorations: Vec<Decoration>,
    /// 仮想の文字か
    pub is_virtual: bool,
}

/// 行番号の欄。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Gutter {
    /// 行番号 (1 から)。続きの行なら `None`
    pub number: Option<u64>,
    /// 差分の印
    pub diff: Option<DiffKind>,
    /// その行の一番重い診断 (v0.5。05 §2.9)。`ViewModel::diag_column` のときだけ
    pub diag: Option<DiagSeverity>,
    /// blame の欄の文字 (v0.6.1。05 §2.8.1)。`ViewModel::blame_width` が 0 でないときだけ
    pub blame: Option<String>,
    /// 折りたたみの印 (0.9。v0.6.14。05 §2.14)
    pub fold: Option<FoldMark>,
}

/// 折りたたみの印 (0.9)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FoldMark {
    /// 閉じている
    Closed,
    /// 開いている (閉じられる)
    Open,
}

/// 診断の重さ (v0.5。05 §2.9)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DiagSeverity {
    /// 情報とヒント
    Info,
    /// 警告
    Warning,
    /// エラー
    Error,
}

impl DiagSeverity {
    /// スタイルの名前の後ろ (`diagnostic.<名前>`)。
    pub fn name(self) -> &'static str {
        match self {
            DiagSeverity::Info => "info",
            DiagSeverity::Warning => "warning",
            DiagSeverity::Error => "error",
        }
    }
}

/// カーソル。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ViewCursor {
    /// 文書のバイト位置
    pub pos: usize,
    /// 選択の始まり (0.10)。選択がなければ `pos` と同じ
    pub anchor: usize,
    /// 主カーソルか
    pub primary: bool,
}

/// カーソルの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum CursorShape {
    /// 挿入
    #[default]
    Bar,
    /// 上書き
    Block,
    /// 見せない (読み取り専用の一時ビューなど)
    Hidden,
}

/// スクロールの情報 (スクロールバーに使う)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ScrollInfo {
    /// 全体の行数
    pub total_lines: u64,
    /// 先頭に見えている論理行
    pub first_line: u64,
    /// 一番上にいて、これより上へ送れない (0.10。折り返しでは表示行で数える)
    pub at_start: bool,
    /// 最後の行が一番上に来ていて、これより下へ送れない (0.10)
    pub at_end: bool,
}

/// 装飾 (05 §5)。色はフロントエンドが決める。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Decoration {
    /// 選択
    Selection,
    /// 検索の一致
    SearchMatch,
    /// 現在の一致
    SearchCurrent,
    /// IME の未確定文字列
    Preedit,
    /// 未確定文字列のうち、変換している文節 (0.10)
    PreeditTarget,
    /// 空白の可視化
    Whitespace(WhitespaceKind),
    /// 制御文字の表記
    ControlChar(ControlCharKind),
    /// 構文の色付け (意味の名前)
    Syntax(Cow<'static, str>),
    /// 診断 (重要度の名前)
    Diagnostic(Cow<'static, str>),
    /// diff の行
    DiffLine(DiffKind),
    /// diff の行内の差分
    DiffInline(DiffKind),
    /// 補完の候補 (ADR-0043)
    Suggestion,
    /// 名前つきの汎用の装飾 (ADR-0040)
    Named(Cow<'static, str>),
}

/// 空白の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum WhitespaceKind {
    /// 空白
    Space,
    /// 全角空白
    Ideographic,
    /// タブ
    Tab,
    /// CRLF
    CrLf,
    /// LF
    Lf,
    /// CR
    Cr,
}

/// 制御文字の表記の種類 (ADR-0031)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ControlCharKind {
    /// C0 と DEL
    C0,
    /// C1
    C1,
    /// 双方向テキストの制御文字 (目立つ見た目にする)
    Bidi,
    /// ゼロ幅の文字
    ZeroWidth,
    /// 不正な書記素
    Invalid,
}

/// diff の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum DiffKind {
    /// 追加
    Added,
    /// 削除
    Removed,
    /// 変更
    Modified,
}

//! シェルのモデル: 画面全体の構成 (05 §7)。

use crate::message::{Message, Notice};
use crate::view::{DiagSeverity, Preedit, ViewId};

/// 区画の ID (05 §2.5)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PaneId(pub u64);

/// 分割の向き。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum SplitDir {
    /// 左右に並べる
    Horizontal,
    /// 上下に並べる
    Vertical,
}

/// 分割の木 (05 §2.5.4)。大きさの割合は v0.6.9 で足した (05 §2.13)。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SplitModel {
    /// 区画
    Leaf(PaneId),
    /// 子を並べる節
    Node {
        /// 向き
        dir: SplitDir,
        /// 子 (左から、上から)
        children: Vec<SplitModel>,
        /// 子の大きさの割合 (千分率。子と同じ順で同じ数、合計 1000。契約 0.8)
        #[cfg_attr(feature = "serde", serde(default))]
        weights: Vec<u32>,
    },
}

impl Default for SplitModel {
    fn default() -> Self {
        SplitModel::Leaf(PaneId::default())
    }
}

/// 区画と、そのタブ (05 §7.1)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PaneModel {
    /// ID
    pub id: PaneId,
    /// タブ
    pub tabs: Vec<TabModel>,
    /// 前に出ているタブの番号
    pub active: usize,
}

impl PaneModel {
    /// 前に出ているビュー。
    pub fn active_view(&self) -> Option<ViewId> {
        self.tabs.get(self.active).map(|t| t.view)
    }
}

/// タブ。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TabModel {
    /// ビュー
    pub view: ViewId,
    /// 名前 (制御文字を除いた後のもの)。`None` なら名前のない文書
    pub title: Option<String>,
    /// 差分のビューなら見出し
    pub diff_title: Option<Message>,
    /// 未保存の変更がある
    pub modified: bool,
    /// 読み取り専用
    pub read_only: bool,
    /// 外部で変更された (確認を後で出す。04 §5.6)
    pub external_changed: bool,
}

/// コマンドパレット (05 §3.2.2、§7.1)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PaletteModel {
    /// 入力した文字列
    pub query: String,
    /// 入力欄のカーソル (バイト)
    pub cursor: usize,
    /// 選んでいる範囲 (バイト。選んでいなければ `None`。0.8)
    pub selection: Option<std::ops::Range<usize>>,
    /// カーソルの位置に出す未確定の文字列 (0.10)
    pub preedit: Option<Preedit>,
    /// 候補 (よい順)
    pub items: Vec<PaletteItem>,
    /// 選んでいる候補
    pub selected: usize,
    /// その場所の操作の一覧 (右クリックや Shift+F10) か (0.11。05 §2.22)
    pub actions: bool,
    /// 選んでいる候補の、開いている子のメニュー (操作の一覧だけ。0.11)
    pub child: Option<MenuChild>,
}

/// パレットの候補。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PaletteItem {
    /// コマンド ID (子のある候補では空)
    pub command: String,
    /// 名前
    pub label: Message,
    /// 分類の名前
    pub category: Message,
    /// 今のキー割り当て
    pub key: Option<String>,
    /// 名前の中で一致した文字の番号 (文字単位。ID で一致したときは空)
    pub matched: Vec<usize>,
    /// 今使えるか (使えなければ薄く出す。選ぶとわけを知らせる。v0.6.0、ADR-0077)
    pub enabled: bool,
    /// この候補の上に区切り線を引く (操作の一覧だけ。0.11)
    pub separator: bool,
    /// 子のメニューの候補 (操作の一覧だけ。0.11)
    pub items: Vec<PaletteItem>,
}

/// 画面全体の構成。編集の領域 (区画とタブ)、ステータス、入力欄、確認、Notice、メニュー、ヘルプ。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ShellModel {
    /// 前に出ているビュー
    pub editor: ViewId,
    /// 分割の木 (05 §2.5.1)
    pub layout: SplitModel,
    /// 区画 (分割の木の葉の順)
    pub panes: Vec<PaneModel>,
    /// 前に出ている区画
    pub focus: PaneId,
    /// ステータスの項目
    pub status: Vec<StatusItem>,
    /// コマンドパレット (v0.2)
    pub palette: Option<PaletteModel>,
    /// 入力欄 (検索、置換、パス)
    pub input: Option<InputModel>,
    /// 確認
    pub confirm: Option<ConfirmModel>,
    /// 利用者への表示
    pub notice: Option<Notice>,
    /// 出している知らせに隠れた知らせがあるときの文 (0.7。05 §2.12)
    pub notice_more: Option<Message>,
    /// メニュー
    pub menu: Option<MenuModel>,
    /// ヘルプ
    pub help: Option<HelpModel>,
    /// ファイルツリー (v0.3。出していなければ `None`。05 §2.7)
    pub tree: Option<TreeModel>,
    /// 浮かぶ要素 (補完の一覧、ホバー。v0.5。05 §2.9)
    pub popup: Option<PopupModel>,
    /// 引数の案内 (0.9。v0.6.14。05 §2.14)
    pub signature: Option<SignatureModel>,
    /// キーが届く所 (0.10)
    pub key_target: KeyTarget,
    /// 文字の入力を受けるか (0.10)。偽の間は、日本語入力を切ってよい
    pub text_input: bool,
    /// 前置きのキー (Ctrl+K など) の後なら、そのキーの表示 (0.10)
    pub key_prefix: Option<String>,
}

/// キーが届く所 (0.10)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum KeyTarget {
    /// 本文 (前に出ているビュー)
    #[default]
    Editor,
    /// ファイルツリー
    Tree,
    /// 入力欄
    Input,
    /// コマンドパレット
    Palette,
    /// メニュー
    Menu,
    /// ヘルプ
    Help,
    /// 確認
    Confirm,
}

/// 引数の案内 (0.9)。ビューの主カーソルの行の上 (入らなければ下) に、1行で出す。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SignatureModel {
    /// 出すビュー
    pub view: ViewId,
    /// 関数の形 (1行)
    pub label: String,
    /// 強調する今の引数 (`label` のバイトの範囲)
    pub active: Option<std::ops::Range<usize>>,
    /// 今の形の番号 (0 から)
    pub index: usize,
    /// 形の数
    pub count: usize,
}

/// 浮かぶ要素 (v0.5。05 §2.9)。ビューの主カーソルの下 (入らなければ上) に出す。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PopupModel {
    /// 出すビュー
    pub view: ViewId,
    /// 中身
    pub kind: PopupKind,
}

/// 浮かぶ要素の中身。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PopupKind {
    /// 補完の一覧 (見えている行だけ)
    List {
        /// 見えている候補 (`first` 番目から)
        items: Vec<PopupItem>,
        /// 選んでいる候補の番号 (すべての中の)
        selected: usize,
        /// 最初の行の番号
        first: usize,
        /// 候補の数 (すべて)
        total: usize,
    },
    /// ホバーの文 (見えている行だけ)
    Text {
        /// 見えている行 (`first` 番目から)
        lines: Vec<PopupLine>,
        /// 最初の行の番号
        first: usize,
        /// 行の数 (すべて)
        total: usize,
    },
}

/// 補完の候補の1行 (制御文字を除いた後のもの)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PopupItem {
    /// 見出し
    pub label: String,
    /// 補足 (型など)
    pub detail: Option<String>,
}

/// ホバーの1行 (制御文字を除いた後のもの)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PopupLine {
    /// 中身
    pub text: String,
    /// コードの囲みの中か
    pub code: bool,
}

/// ファイルツリー (05 §2.7、§7.1)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TreeModel {
    /// 根のフォルダの名前 (制御文字を除いた後のもの)
    pub root: String,
    /// 見えている行 (`first` 番目から)
    pub rows: Vec<TreeRow>,
    /// 最初の行の番号
    pub first: usize,
    /// 行の数 (すべて)
    pub total: usize,
    /// フォーカスがあるか
    pub focused: bool,
    /// 幅 (計測の単位)
    pub width: u32,
    /// ドライブの一覧を出している (`root` は空)
    pub drives: bool,
    /// 区画の一番下に出すキーの案内 (訳した後の文字列。空なら出さない。v0.6.5。ADR-0084)
    pub hint: String,
}

/// ツリーの1行。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TreeRow {
    /// 深さ (根の直下が 0)
    pub depth: u32,
    /// 名前 (制御文字を除いた後のもの)。`Loading`、`More`、`Error` では空
    pub name: String,
    /// 種類
    pub kind: TreeRowKind,
    /// 選んでいるか
    pub selected: bool,
    /// Git の状態の印 (v0.4。05 §2.8)
    pub git: Option<GitMark>,
    /// 印を付けている (v0.6.5。05 §2.7.1)
    pub marked: bool,
}

/// ツリーの行の Git の状態の印 (05 §2.8)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum GitMark {
    /// 変えた (ステージしたかを問わない)
    Modified,
    /// 足した (ステージした新しいファイル)
    Added,
    /// 追跡していない
    Untracked,
    /// 競合している
    Conflicted,
    /// フォルダの中に変更がある
    Contains,
    /// サブモジュール (v0.6.2)
    Submodule,
    /// 中に変更があるサブモジュール (v0.6.2)
    SubmoduleModified,
}

/// ドライブの種類 (06 §6.7)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum DriveKind {
    /// 固定のディスク
    Fixed,
    /// 取り外せるドライブ
    Removable,
    /// ネットワーク
    Network,
    /// CD や DVD
    Optical,
    /// RAM ディスク
    Ram,
    /// 分からない
    Unknown,
}

/// ツリーの行の種類。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum TreeRowKind {
    /// フォルダ
    Folder {
        /// .gitignore などに当たる (v0.4。薄く出す)
        ignored: bool,
        /// 展開しているか
        expanded: bool,
        /// リンク。`Some(true)` は根の外を指す
        link: Option<bool>,
    },
    /// ファイル
    File {
        /// .gitignore などに当たる (v0.4。薄く出す)
        ignored: bool,
        /// リンク。`Some(true)` は根の外を指す
        link: Option<bool>,
        /// クラウドだけにある
        offline: bool,
    },
    /// ドライブ (ドライブの一覧。v0.4)
    Drive {
        /// 種類
        kind: DriveKind,
        /// ラベル。`None` はまだ読んでいない
        label: Option<String>,
        /// 中身がない (空の CD など。薄く出す)
        empty: bool,
    },
    /// よく使うフォルダか最近のフォルダ (ドライブの一覧の下。v0.6.5)。名前はフルパス
    Place {
        /// 最近根にしたフォルダ (偽なら登録したもの)
        recent: bool,
    },
    /// 読み込み中
    Loading,
    /// 上限で省いた残り
    More(u64),
    /// 読めなかった (理由)
    Error(String),
}

/// ステータスの項目 (05 §7.3)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum StatusItem {
    /// ファイル名 (制御文字を除いた後のもの)
    FileName(String),
    /// 名前のない新規の文書
    Untitled,
    /// diff の一時ビュー (見出し)
    DiffTitle(Message),
    /// 未保存の変更がある
    Modified,
    /// 文字コードと BOM
    Encoding {
        /// 文字コードの名前
        name: String,
        /// BOM の有無
        bom: bool,
    },
    /// 新しく入力する改行
    Eol {
        /// `CRLF`、`LF`、`CR`
        name: String,
        /// 改行が混在しているか
        mixed: bool,
    },
    /// 読み取り専用 (理由つき)
    ReadOnly(Message),
    /// 読み込み中
    Loading {
        /// 読んだバイト数
        done: u64,
        /// 全体のバイト数
        total: u64,
    },
    /// 文字コードの推定の確度が低い
    LowConfidence,
    /// カーソルの位置 (1 から。列は書記素単位)
    Position {
        /// 行
        line: u64,
        /// 列
        column: u64,
    },
    /// カーソルの数 (2つ以上のとき。v0.5)
    Cursors(u64),
    /// 検索の一致の数
    Search {
        /// 今の一致の番号 (1 から)
        current: Option<u64>,
        /// 一致の数
        total: u64,
        /// 上限で数えるのをやめたか (ADR-0048)
        capped: bool,
    },
    /// スワップを書けない (NFR-108)
    SwapUnavailable,
    /// 開いているフォルダを信頼していない (v0.4。06 §6.6)
    Restricted,
    /// Git のブランチ名 (切り離した HEAD なら短いハッシュ。制御文字を除いた後のもの。v0.4)
    Branch(String),
    /// upstream より進んでいる数と遅れている数 (どちらかが 0 でないとき。v0.5)
    GitAheadBehind {
        /// 進んでいる数
        ahead: u32,
        /// 遅れている数
        behind: u32,
    },
    /// git が見つからない、古い (v0.5)
    GitUnavailable,
    /// 信頼していないので git を動かしていない (v0.5)
    GitRestricted,
    /// 裏の操作の途中経過 (fetch、push など。v0.5)
    Job(Message),
    /// 診断の数 (どちらかが 0 でないとき。v0.5。05 §2.9)
    Diagnostics {
        /// エラー
        errors: u64,
        /// 警告
        warnings: u64,
    },
    /// カーソルの位置の診断の1行目 (制御文字を除いた後のもの。v0.5)
    DiagnosticHere(DiagSeverity, String),
    /// 言語サーバーの状態 (起動中か止まった。動いているときは出さない。v0.5)。
    /// 言語の名前の横に印を付ける
    LanguageServer {
        /// 起動中なら真、止まったなら偽
        starting: bool,
    },
    /// 構文の色付けの言語 (04 §9.1)
    Language {
        /// 言語の表示名
        name: String,
        /// 解析を打ち切って色を付けていない (04 §9.2)
        stopped: bool,
    },
}

/// 入力欄。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct InputModel {
    /// 種類
    pub kind: InputKind,
    /// 見出し
    pub title: Message,
    /// 欄 (置換は2つ)
    pub fields: Vec<InputField>,
    /// 入力を受けている欄の番号
    pub active: usize,
    /// 切り替え (大文字と小文字の区別など)
    pub toggles: Vec<InputToggle>,
    /// 補足
    pub hint: Option<Message>,
    /// 候補 (文字コードの名前など)
    pub candidates: Vec<String>,
}

/// 入力欄の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum InputKind {
    /// 検索
    Find,
    /// 置換
    Replace,
    /// 開くパス
    OpenPath,
    /// 保存するパス
    SavePath,
    /// 比べるファイルのパス
    DiffPath,
    /// 文字コードの名前
    Encoding,
    /// 開くフォルダのパス (v0.3)
    FolderPath,
    /// ファイルツリーの新しい名前 (新規、名前の変更。v0.3)
    Name,
    /// ファイルツリーで動かす先のパス (v0.4)
    MovePath,
    /// プロジェクト全体の検索 (v0.4)
    ProjectFind,
    /// 比べる開いている文書 (v0.4)
    DiffDocument,
}

/// 1つの欄。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct InputField {
    /// 名前
    pub label: Message,
    /// 文字列 (制御文字を除いた後のもの)
    pub text: String,
    /// カーソル (バイト)
    pub cursor: usize,
    /// 選んでいる範囲 (バイト。選んでいなければ `None`。0.7)
    pub selection: Option<std::ops::Range<usize>>,
    /// カーソルの位置に出す未確定の文字列 (0.10)
    pub preedit: Option<Preedit>,
}

/// 入力欄の切り替え。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct InputToggle {
    /// 名前
    pub label: Message,
    /// 切り替えるコマンド
    pub command: String,
    /// キーの表示
    pub key: Option<String>,
    /// 入っているか
    pub on: bool,
}

/// 確認 (05 §7.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ConfirmModel {
    /// 文言
    pub message: Message,
    /// 詳しい内容 (diff の要約など。制御文字を除いた後のもの)
    pub details: Vec<String>,
    /// 選択肢 (文言とコマンド ID)
    pub choices: Vec<(Message, String)>,
    /// 選んでいる選択肢
    pub selected: usize,
}

/// メニュー (05 §7.1.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MenuModel {
    /// 見出しの列 (ファイル / 編集 / 検索 / 表示 / ヘルプ)
    pub groups: Vec<MenuGroup>,
    /// 開いている見出し
    pub open: usize,
    /// 選んでいる項目
    pub selected: usize,
    /// 選んでいる項目の、開いている子のメニュー (0.11。05 §2.22)
    pub child: Option<MenuChild>,
}

/// 開いている子のメニュー (0.11)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MenuChild {
    /// 子の中で選んでいる項目。`None` なら、開いて見せているだけで、キーは親に届く
    pub selected: Option<usize>,
}

/// メニューの見出し。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MenuGroup {
    /// 名前
    pub label: Message,
    /// 項目
    pub items: Vec<MenuItem>,
}

/// メニューの項目。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MenuItem {
    /// 名前
    pub label: Message,
    /// コマンド ID (子のある項目では空)
    pub command: String,
    /// 今のキー割り当て (`Ctrl+S` など)
    pub key: Option<String>,
    /// 使えるか
    pub enabled: bool,
    /// この項目の上に区切り線を引く (v0.6.0。ADR-0077)
    pub separator: bool,
    /// 子のメニューの項目 (0.11)。子の中に、さらに子はない
    pub items: Vec<MenuItem>,
}

/// F1 のヘルプ。コマンドの登録簿とキー割り当てから作る (05 §7.1.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HelpModel {
    /// 行
    pub rows: Vec<HelpRow>,
    /// 先頭に見えている行
    pub scroll: u32,
    /// 設定の場所など、末尾に添える行 (制御文字を除いた後のもの)
    pub footer: Vec<Message>,
}

/// ヘルプの1行。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HelpRow {
    /// コマンドの名前
    pub label: Message,
    /// コマンド ID
    pub command: String,
    /// キー
    pub keys: Vec<String>,
}

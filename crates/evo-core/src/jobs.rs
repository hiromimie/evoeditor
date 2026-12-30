//! サービス向けの効果とイベント (05 §3.2、§6.2。ADR-0035)。
//!
//! 境界の版番号 (CONTRACT_VERSION) の対象外。evo-app が実行し、結果をイベントで返す。

pub use crate::gitcmd::{GitRemoteOp, GitTouches, GitTraits};
use std::path::PathBuf;
use std::time::Instant;

use evo_text::{ChangeSet, Eol, EolCounts, Text};
use evo_ui::{Message, Notice};

use crate::diff::DiffView;
use crate::encoding::TextEncoding;
use crate::search::{Matches, SearchQuery};

/// 文書の ID。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocId(pub u64);

/// ジョブの番号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(pub u64);

/// タイマーの番号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(pub u64);

/// 外部の変更を比べる値 (04 §5.1 の表)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileStamp {
    /// 更新時刻 (100 ナノ秒単位など、プラットフォームの値)
    pub modified: Option<u64>,
    /// 大きさ (バイト)
    pub size: u64,
    /// ボリュームのシリアル番号とファイル ID。信用できないファイルシステムでは `None` (ADR-0044)
    pub file_id: Option<(u64, u128)>,
    /// 時刻の精度が粗いファイルシステム (FAT など) か
    pub coarse_time: bool,
}

/// 開いたとき (または保存したとき) の記録。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileRecord {
    /// 比べる値
    pub stamp: FileStamp,
    /// 内容のハッシュ (xxh3)
    pub hash: u64,
}

/// サービス向けの効果。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ServiceEffect {
    /// ジョブを起動する
    Job(JobRequest),
    /// セッションを書く (正常な終了のとき。04 §8.7)。すぐに書き終える
    SaveSession(Box<crate::session::Session>),
    /// 最近のファイルを書く (正常な終了のとき。v0.6.9。04 §8.8)。すぐに書き終える。
    /// 今のファイルを読み直し、`opened` を先頭に、`gone` を除いて合わせる
    SaveRecentFiles {
        /// この起動の間に開いたファイル (新しい順)
        opened: Vec<PathBuf>,
        /// なくなっていたファイル
        gone: Vec<PathBuf>,
        /// 残す数 (0 なら残っていた分も消す)
        limit: usize,
    },
    /// 設定、キー割り当て、テーマを読み直す (v0.6.9。06 §6.5)。
    /// シェルは読めたら `ServiceEvent::Settings` を返す
    ReloadConfig,
    /// テーマを画面に当てる (選んでいる途中の試し見も。v0.6.10。05 §5.6)。設定は変えない
    ShowTheme(String),
    /// 選んだテーマを `config.toml` の `display.theme` に書く (v0.6.10。06 §6.5)
    SaveTheme(String),
    /// ジョブを取り消す
    CancelJob(JobId),
    /// その時刻に `ServiceEvent::Timer` で起こす
    Timer {
        /// 番号
        id: TimerId,
        /// 時刻
        at: Instant,
    },
    /// スワップ用のスレッドへの依頼 (届いた順に実行する。ADR-0044)
    Swap(SwapRequest),
    /// 復旧の操作 (起動時の確認の結果)
    Recovery(RecoveryAction),
    /// これらのフォルダを再帰なしで監視する (前の指定を置き換える。04 §5.6)。
    /// 監視できない場所はシェルが外す
    Watch(Vec<PathBuf>),
    /// 構文の色付けのスレッドへの依頼 (届いた順に処理する。04 §9.2)
    Syntax(SyntaxRequest),
    /// ブラウザーで開く (https の URL だけ。v0.5)
    OpenUrl(String),
    /// OS のファイラーで示すか、既定のアプリで開く (v0.6.5。05 §2.7.1)。
    /// 実行ファイルとスクリプトはシェルの側でも断る
    OpenPath {
        /// パス
        path: PathBuf,
        /// 真なら OS のファイラーで示す
        reveal: bool,
    },
    /// 言語サーバーの係への依頼 (届いた順に処理する。v0.5。04 §11)
    Lsp(LspRequest),
    /// 文書を閉じた。ほかのプロセスに見せる「開いている」印を消す (04 §6)
    DocClosed(DocId),
    /// 開いている文書のファイルの場所が変わった。「開いている」印を移す (v0.6.23)
    DocMoved {
        /// 文書
        doc: DocId,
        /// 新しいパス
        path: PathBuf,
    },
}

/// 言語サーバーの係への依頼 (v0.5。04 §11)。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum LspRequest {
    /// 文書を渡す (言語サーバーがなければ起こす)
    Open(Box<LspOpen>),
    /// 使える言語サーバーが PC にあるかを調べる (起動はしない)。あれば `LspEvent::Found` で返す。
    /// 信頼していないフォルダの文書で、信頼するかを尋ねる前に使う
    Find {
        /// 文書
        doc: DocId,
        /// 言語の ID
        language: &'static str,
        /// 設定で決めた実行ファイル (なければ組み込みの表)
        command: Option<String>,
    },
    /// 本文が変わった (`changes` は前に渡した版からの変更)
    Change {
        /// 文書
        doc: DocId,
        /// 版番号
        version: u64,
        /// 本文の写し (変更の後)
        text: Text,
        /// 変更
        changes: evo_text::ChangeSet,
    },
    /// 保存した
    Save(DocId),
    /// 閉じた (渡すのをやめる)
    Close(DocId),
    /// 動いている言語サーバーを知らせる (`LspEvent::Status` で返す)
    Status,
    /// 開いていないファイルの診断を求める (`LspEvent::Published` で返す。v0.6.17。04 §11.3.3)
    Published,
    /// 言語サーバーを起こし直す (`doc` の `None` はすべて)
    Restart {
        /// 文書
        doc: Option<DocId>,
        /// スニペットを使えると伝える (設定が変わっていることがある。v0.6.17)
        snippets: bool,
    },
    /// 言語サーバーを止める (`None` はすべて)
    Stop(Option<DocId>),
    /// 終える (`shutdown` と `exit` を送り、1秒で終わらなければ止める)
    Shutdown,
    /// 位置について尋ねる (補完、ホバー、定義、参照、名前の変更。04 §11.3)。
    /// 答えは `LspEvent::Answer` で返す
    Query {
        /// 問い合わせの番号 (Core が決める)
        id: u64,
        /// 文書
        doc: DocId,
        /// 版番号 (この版の本文の位置)
        version: u64,
        /// 位置 (本文のバイト)
        pos: usize,
        /// 何を尋ねるか
        kind: LspQuery,
    },
    /// 問い合わせを取り消す (`$/cancelRequest`)
    Cancel(u64),
    /// `LspEvent::ApplyEdit` の答え (v0.6.14)
    EditApplied {
        /// `LspEvent::ApplyEdit` の番号
        token: u64,
        /// 当てたか
        applied: bool,
    },
}

/// 位置について尋ねること (v0.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspQuery {
    /// 補完 (`trigger` は区切りの文字で求めたとき)
    Completion {
        /// 区切りの文字
        trigger: Option<char>,
    },
    /// ホバー
    Hover,
    /// 定義へ移動
    Definition,
    /// 実装へ移動 (v0.6.21)
    Implementation,
    /// 型の定義へ移動 (v0.6.21)
    TypeDefinition,
    /// 参照
    References,
    /// 名前の変更 (新しい名前)
    Rename(String),
    /// 整形 (v0.6.14。04 §11.3.1)
    Format {
        /// 整形する範囲 (`None` は文書全体)
        range: Option<std::ops::Range<usize>>,
        /// 字下げの幅
        width: u32,
        /// 字下げを空白にするか
        spaces: bool,
    },
    /// コードアクションの一覧
    CodeActions {
        /// 範囲 (選択、なければカーソルの位置)
        range: std::ops::Range<usize>,
        /// この種類だけを求める (`source.organizeImports` など)
        only: Option<&'static str>,
    },
    /// 選んだコードアクションの編集を求める (`LspCodeAction::raw`)
    Action(String),
    /// コードアクションに付いたコマンドを動かす (`LspAnswer::Action` の `command`)
    Execute(String),
    /// 引数の案内
    Signature {
        /// 打った文字 (手で求めたときと、移動で求め直すときは `None`)
        trigger: Option<char>,
        /// もう出しているか
        again: bool,
    },
    /// 文書のシンボル
    DocumentSymbols,
    /// プロジェクトのシンボル (打った文字)
    WorkspaceSymbols(String),
    /// プロジェクトのシンボルの位置を本文の位置にする。答えは `LspAnswer::Locations`
    SymbolLocation {
        /// ファイル
        path: PathBuf,
        /// 行 (0 から)
        line: u32,
        /// 行の中の位置 (言語サーバーの数え方)
        character: u32,
    },
}

/// コードアクション (v0.6.14)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspCodeAction {
    /// 見出し (制御文字を除く前)
    pub title: String,
    /// 種類 (`quickfix` など。なければ空)
    pub kind: String,
    /// 届いた形のままの JSON (選んだときに `LspQuery::Action` で返す)
    pub raw: String,
}

/// 関数の形 (v0.6.14)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspSignature {
    /// 1行の文
    pub label: String,
    /// 今の引数 (文のバイトの範囲)
    pub active: Option<std::ops::Range<usize>>,
}

/// シンボルの種類 (v0.6.14)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    /// モジュール、名前空間、パッケージ
    Module,
    /// クラス
    Class,
    /// 構造体
    Struct,
    /// 列挙型
    Enum,
    /// 列挙型の値
    EnumMember,
    /// インターフェース、トレイト
    Interface,
    /// 関数
    Function,
    /// メソッド
    Method,
    /// フィールド、プロパティ
    Field,
    /// 定数
    Constant,
    /// 変数
    Variable,
    /// 型
    Type,
    /// マクロ
    Macro,
    /// 見出し (Markdown)
    Heading,
    /// 上のどれでもない
    Other,
}

impl SymbolKind {
    /// LSP の番号から。
    pub fn from_lsp(n: u8) -> Self {
        match n {
            2..=4 => Self::Module,
            5 | 19 => Self::Class,
            6 | 9 => Self::Method,
            7 | 8 => Self::Field,
            10 => Self::Enum,
            11 => Self::Interface,
            12 => Self::Function,
            13 => Self::Variable,
            14 => Self::Constant,
            22 => Self::EnumMember,
            23 => Self::Struct,
            26 => Self::Type,
            _ => Self::Other,
        }
    }

    /// 文言 ID の終わり (`symbol-kind-…`)。
    pub fn name(self) -> &'static str {
        match self {
            Self::Module => "module",
            Self::Class => "class",
            Self::Struct => "struct",
            Self::Enum => "enum",
            Self::EnumMember => "enum-member",
            Self::Interface => "interface",
            Self::Function => "function",
            Self::Method => "method",
            Self::Field => "field",
            Self::Constant => "constant",
            Self::Variable => "variable",
            Self::Type => "type",
            Self::Macro => "macro",
            Self::Heading => "heading",
            Self::Other => "other",
        }
    }
}

/// 文書のシンボル (v0.6.14。位置は本文のバイト)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// 名前
    pub name: String,
    /// 種類
    pub kind: SymbolKind,
    /// 深さ
    pub depth: usize,
    /// 名前の位置
    pub pos: usize,
    /// 全体の範囲
    pub range: std::ops::Range<usize>,
}

/// 文書のシンボルの数の上限 (04 §11.3.1)。
pub const MAX_SYMBOLS: usize = 10_000;

/// プロジェクトのシンボル (v0.6.14)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSymbol {
    /// 名前
    pub name: String,
    /// 種類
    pub kind: SymbolKind,
    /// 入っているもの (モジュールなど。なければ空)
    pub container: String,
    /// ファイル
    pub path: PathBuf,
    /// 行 (0 から)
    pub line: u32,
    /// 行の中の位置 (言語サーバーの数え方)
    pub character: u32,
}

/// 補完の候補 (v0.5。位置は本文のバイト)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompletionItem {
    /// 見出し
    pub label: String,
    /// 補足 (型など)
    pub detail: Option<String>,
    /// 絞り込みに使う文字列
    pub filter: String,
    /// 置き換える範囲 (問い合わせた版の本文)
    pub range: std::ops::Range<usize>,
    /// 入れる文字列
    pub insert: String,
    /// ほかの所の編集 (use 文の追加など)
    pub extra: Vec<(std::ops::Range<usize>, String)>,
    /// `insert` は、埋める所の印の付いたスニペット (v0.6.17。04 §2.7)
    pub snippet: bool,
    /// 2行目からの字下げを直さず、そのまま入れる (v0.6.17)
    pub as_is: bool,
}

/// 定義と参照の行き先 (v0.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspLocation {
    /// パス
    pub path: PathBuf,
    /// 行 (0 から)
    pub line: usize,
    /// 行の中のバイトの位置
    pub column: usize,
    /// 行の中身 (読めなければ空)
    pub preview: String,
}

/// 名前の変更の、1つのファイルの編集 (v0.5。位置は本文のバイト)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspFileEdit {
    /// パス
    pub path: PathBuf,
    /// 開いている文書 (その版の本文の位置)。`None` ならファイルの中身の位置
    pub doc: Option<(DocId, u64)>,
    /// 編集 (位置の順、重ならない)。行の番号と、置き換える前の行の中身も持つ
    pub edits: Vec<LspTextEdit>,
}

/// 1つの置き換え (v0.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspTextEdit {
    /// 範囲
    pub range: std::ops::Range<usize>,
    /// 新しい文字列
    pub text: String,
    /// 行 (0 から)
    pub line: usize,
    /// 行の中のバイトの位置
    pub column: usize,
    /// 置き換える前の範囲の中身 (当てる前に確かめる)
    pub old: String,
    /// 置き換える前の行の中身
    pub before: String,
    /// 置き換えた後の行の中身
    pub after: String,
}

/// 問い合わせの答え (v0.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspAnswer {
    /// 補完の候補 (`incomplete` なら入力を続けたら尋ね直す)
    Completion {
        /// 候補
        items: Vec<CompletionItem>,
        /// 一覧が途中か
        incomplete: bool,
    },
    /// 補完に答えなかった (尋ねた後に本文が変わったなど。ADR-0093)
    Dropped,
    /// ホバーの文 (なければ `None`)
    Hover(Option<String>),
    /// 行き先
    Locations(Vec<LspLocation>),
    /// 名前の変更の編集
    Rename(Vec<LspFileEdit>),
    /// 整形の編集 (位置は尋ねた版の本文。v0.6.14)
    Format(Vec<(std::ops::Range<usize>, String)>),
    /// コードアクションの一覧
    CodeActions(Vec<LspCodeAction>),
    /// 選んだコードアクションの編集と、後に動かすコマンド
    Action {
        /// 編集
        files: Vec<LspFileEdit>,
        /// コマンド (`LspQuery::Execute` で返す)
        command: Option<String>,
    },
    /// コマンドが終わった
    Executed,
    /// 引数の案内 (形がなければ空)
    Signature {
        /// 形
        list: Vec<LspSignature>,
        /// 今の形
        index: usize,
    },
    /// 文書のシンボル (文書の順)
    DocumentSymbols(Vec<Symbol>),
    /// プロジェクトのシンボル
    WorkspaceSymbols(Vec<WorkspaceSymbol>),
    /// 言語サーバーができない、つながっていない
    Unsupported,
    /// 失敗した (言語サーバーの文)
    Failed(String),
}

/// 文書を言語サーバーに渡す依頼 (v0.5。04 §11.1)。
#[derive(Debug, Clone)]
pub struct LspOpen {
    /// 文書
    pub doc: DocId,
    /// パス
    pub path: PathBuf,
    /// 言語の ID (04 §9.1)
    pub language: &'static str,
    /// 開いているフォルダ (ファイルがその下にあるとき)。`None` なら根の印から探す
    pub folder: Option<PathBuf>,
    /// 版番号
    pub version: u64,
    /// 本文の写し
    pub text: Text,
    /// ユーザーの設定 `[lsp.<言語>]` の `command` と `args`
    pub command: Option<(String, Vec<String>)>,
    /// `initialization_options` (JSON の文字列)
    pub init_options: Option<String>,
    /// スニペットを使えると伝える (設定 `completion.snippets`。v0.6.17)
    pub snippets: bool,
}

/// 診断 (本文のバイト範囲。v0.5。05 §2.9)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diag {
    /// 範囲
    pub range: std::ops::Range<usize>,
    /// 重さ
    pub severity: evo_ui::DiagSeverity,
    /// 文 (出どころを前に付けたもの。制御文字を除く前)
    pub message: String,
}

/// 診断の一覧の件数の上限 (04 §11.3.3)。
pub const MAX_LISTED_DIAGNOSTICS: usize = 10_000;

/// 診断の一覧の1行 (重さの印と、文の1行目)。
pub fn diagnostic_line(severity: evo_ui::DiagSeverity, message: &str) -> String {
    let mark = match severity {
        evo_ui::DiagSeverity::Error => "E",
        evo_ui::DiagSeverity::Warning => "W",
        evo_ui::DiagSeverity::Info => "i",
    };
    format!("{mark} {}", message.lines().next().unwrap_or_default())
}

/// 言語サーバーの状態 (v0.5)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspServerState {
    /// 起動中 (初期化を待っている)
    Starting,
    /// 動いている
    Running,
    /// 止まった (落ちて起こし直しをやめた、止めた)
    Stopped,
}

/// 動いている言語サーバーの一覧の1行 (`lsp.status`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspServerInfo {
    /// 言語の ID
    pub language: String,
    /// 実行ファイル
    pub program: String,
    /// 根
    pub root: PathBuf,
    /// 状態
    pub state: LspServerState,
    /// 落ちた回数
    pub crashes: u32,
}

/// 言語サーバーの係からの知らせ (v0.5。04 §11)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LspEvent {
    /// 診断 (`version` は位置を求めた本文の版)
    Diagnostics {
        /// 文書
        doc: DocId,
        /// 版番号
        version: u64,
        /// 診断 (位置の順)
        items: Vec<Diag>,
    },
    /// 文書の言語サーバーの状態が変わった
    State {
        /// 文書
        docs: Vec<DocId>,
        /// 状態
        state: LspServerState,
    },
    /// 言語サーバーが見つからない (言語ごとに1回だけ知らせる)
    Missing {
        /// 言語の ID
        language: String,
        /// 探した実行ファイル
        program: String,
    },
    /// 落ちた (`gave_up` なら3分に3回を超えたので起こし直さない)
    Crashed {
        /// 言語の ID
        language: String,
        /// 起こし直しをやめたか
        gave_up: bool,
    },
    /// 起動したが、使えるようになる前に終わった。起こし直さない (ADR-0111)
    NotStarted {
        /// 言語の ID
        language: String,
        /// 終了コード
        code: Option<i32>,
        /// 言語サーバーが出した誤りの行
        reason: Option<String>,
        /// 直すために打つコマンド (分かるときだけ)
        fix: Option<String>,
    },
    /// 起動に失敗した
    Failed {
        /// 言語の ID
        language: String,
        /// 理由
        reason: String,
    },
    /// `LspRequest::Status` の答え
    Status(Vec<LspServerInfo>),
    /// `LspRequest::Published` の答え
    Published {
        /// ファイルごとの診断 (パスの順。`preview` は一覧の行)
        files: Vec<FileHits>,
        /// 上限を超えたので、残りを省いた
        capped: bool,
    },
    /// 使える言語サーバーが PC にある (`LspRequest::Find` の答え)
    Found(DocId),
    /// この文書の言語の言語サーバーがない (組み込みの表にも設定にもない)。渡すのをやめる
    Detached(DocId),
    /// 問い合わせの答え
    Answer {
        /// 問い合わせの番号
        id: u64,
        /// 答え
        answer: LspAnswer,
    },
    /// 補完を求める区切りの文字 (言語サーバーが動き始めたとき)
    Triggers {
        /// 文書
        docs: Vec<DocId>,
        /// 区切りの文字
        chars: Vec<char>,
        /// 引数の案内を求める文字 (v0.6.14)
        signature: Vec<char>,
    },
    /// 言語サーバーが本文の書き換えを求めた。動かしたコマンドの答えを待っている間だけ届く
    /// (v0.6.14)。`LspRequest::EditApplied` で答える
    ApplyEdit {
        /// 番号
        token: u64,
        /// もとのコマンドの問い合わせの番号
        query: u64,
        /// 編集
        files: Vec<LspFileEdit>,
    },
}

/// 構文の色付けのスレッドへの依頼 (04 §9.2)。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum SyntaxRequest {
    /// 本文を解析し、範囲の色を求める
    Update {
        /// 文書
        doc: DocId,
        /// 版番号
        version: u64,
        /// 言語の名前 (04 §9.1)
        language: &'static str,
        /// 本文の写し
        text: Text,
        /// 前に送った版からの変更。`None` なら全体を解析し直す
        changes: Option<ChangeSet>,
        /// 色を求めるバイトの範囲
        range: std::ops::Range<usize>,
        /// 構文の木を作らず、行ごとの字句解析で色を付ける (2MB を超える文書。04 §9.5、ADR-0058)
        lite: bool,
    },
    /// 文書のシンボルを構文の木から作る (v0.6.14。04 §11.3.1)。答えは `ServiceEvent::Symbols`
    Symbols {
        /// 文書
        doc: DocId,
        /// 版番号
        version: u64,
        /// 言語の名前
        language: &'static str,
        /// 本文の写し
        text: Text,
    },
    /// 文書の木を捨てる (閉じた、色を付けなくなった)
    Close(DocId),
}

/// 色の付いた範囲。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxSpan {
    /// 本文のバイト範囲
    pub range: std::ops::Range<usize>,
    /// スタイルの名前から `syntax.` を除いたもの (`keyword`、`string.special` など)
    pub name: std::sync::Arc<str>,
}

/// 構文の色付けの結果。
#[derive(Debug, Clone)]
pub struct SyntaxResult {
    /// 文書
    pub doc: DocId,
    /// 元にした版番号
    pub version: u64,
    /// 色を求めた範囲
    pub range: std::ops::Range<usize>,
    /// 色の付いた範囲 (重ならず、前から順)
    pub spans: Vec<SyntaxSpan>,
    /// 解析を時間の上限で打ち切った (04 §9.2)
    pub timed_out: bool,
}

/// ジョブの要求。
#[derive(Debug, Clone)]
pub struct JobRequest {
    /// 番号
    pub id: JobId,
    /// 対象の文書
    pub doc: DocId,
    /// 元にした版番号
    pub version: u64,
    /// 中身
    pub kind: JobKind,
}

/// ジョブの種類。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum JobKind {
    /// 読み込み (04 §4)
    Load(LoadRequest),
    /// 標準入力を終わりまで読む (v0.6.16。04 §8.9)。取り消したら、そこまでの分を返す
    ReadStdin {
        /// 文字コード (`None` なら判定する)
        encoding: Option<TextEncoding>,
    },
    /// 末尾を追っているファイルの、書き足された分を読む (v0.6.16。04 §5.7)
    Follow {
        /// パス
        path: PathBuf,
        /// 読んでいる途中の状態
        reader: std::sync::Arc<std::sync::Mutex<crate::follow::FollowReader>>,
        /// 読み始めるときの上限 (大きければ、最後のこの分だけを読む)
        cap: u64,
    },
    /// 選んだ範囲を外部コマンドに通す (v0.6.16。04 §2.6)
    Filter(Box<crate::filter::FilterRequest>),
    /// 動かせるタスクを集める (v0.6.16。04 §12.1)
    ListTasks {
        /// 開いているフォルダ
        root: PathBuf,
    },
    /// タスクを動かす (v0.6.16。04 §12.2)。出力は途中の結果で送る
    RunTask(Box<crate::tasks::TaskSpec>),
    /// 保存 (04 §5)
    Save(SaveRequest),
    /// 長い行の表示桁の目印を前もって作る (ADR-0033)
    Marks {
        /// 本文の写し
        text: Text,
        /// 表示の設定
        opts: evo_text::layout::DisplayOptions,
        /// 計測
        measure: evo_text::layout::CellMeasure,
    },
    /// 外部の変更を確かめる (NFR-106)
    CheckExternal {
        /// パス
        path: PathBuf,
        /// 記録
        record: FileRecord,
    },
    /// 一致を数える
    Search {
        /// 本文の写し
        text: Text,
        /// 探す範囲 (v0.6.9。04 §7)
        range: std::ops::Range<usize>,
        /// 条件
        query: SearchQuery,
        /// 正規表現のキャッシュの上限
        cache_bytes: usize,
    },
    /// パスの補完の候補を調べる (v0.6.9。05 §2.13)
    CompletePath {
        /// 調べるフォルダ
        dir: PathBuf,
        /// 名前の始まり
        prefix: String,
        /// フォルダだけを候補にする
        folders_only: bool,
    },
    /// すべて置換の変更セットを作る (04 §7)
    ReplaceAll {
        /// 本文の写し
        text: Text,
        /// 置き換える範囲 (v0.6.9。04 §7)
        range: std::ops::Range<usize>,
        /// 条件
        query: SearchQuery,
        /// 置換の文字列
        replacement: String,
        /// 文書の改行
        eol: Eol,
        /// 正規表現のキャッシュの上限
        cache_bytes: usize,
    },
    /// 差分 (04 §7.1)
    Diff {
        /// 今の本文の写し
        text: Text,
        /// 比べる相手
        other: DiffSource,
    },
    /// 2つの本文を比べる (差分のビューの比べ直し、開いている文書同士。v0.4)
    DiffTexts {
        /// 左 (古い側)
        left: Text,
        /// 右 (新しい側)
        right: Text,
        /// 見出し
        title: Message,
    },
    /// フォルダの中身を読む (ファイルツリー。再帰しない。05 §2.7)
    ListDir {
        /// フォルダ
        path: PathBuf,
        /// ツリーの根 (リンクが根の外を指すかを見る)
        root: PathBuf,
        /// 隠す名前 (`tree.exclude`)
        exclude: Vec<String>,
        /// .gitignore などに当たるものも出す (`tree.show_ignored`)
        show_ignored: bool,
        /// 隠しファイルも出す (`tree.show_hidden`。v0.6.5)
        show_hidden: bool,
        /// 大きさと変えた日時も読む (名前以外で並べるとき。v0.6.5)
        with_meta: bool,
    },
    /// ファイルの情報 (`tree.info`。v0.6.5)。フォルダは中を数える
    FileInfo(PathBuf),
    /// フォルダ同士を比べる (v0.6.5。05 §2.7.1)。読むだけで書き換えない
    CompareFolders {
        /// 左
        left: PathBuf,
        /// 右
        right: PathBuf,
        /// 隠す名前 (`tree.exclude`)
        exclude: Vec<String>,
        /// .gitignore などに当たるものも比べる
        with_ignored: bool,
        /// 件数の上限
        limit: usize,
    },
    /// よく使うフォルダと最近のフォルダ (`bookmarks.toml`) に変更を当てる (v0.6.5)。
    /// ほかの evoeditor が書いた分を消さないよう、一覧ではなく変更を渡す (ADR-0090)
    UpdatePlaces(PlaceChange),
    /// ファイルの操作 (ファイルツリー。05 §2.7)。順に行い、項目ごとの結果を返す (ADR-0090)
    FileOps(Vec<FileOp>),
    /// 信頼の一覧 (`trust.toml`) に、このフォルダを足すか外す (06 §6.6、ADR-0090)
    UpdateTrust {
        /// フォルダ
        dir: PathBuf,
        /// 足すか (偽なら、このフォルダと下を外す)
        trusted: bool,
    },
    /// ドライブの一覧 (ラベルは読まない。05 §2.7)
    Volumes,
    /// ドライブのラベルを読む
    VolumeLabel(PathBuf),
    /// プロジェクト全体の検索 (04 §7.2)。途中の結果は `ServiceEvent::Partial` で返す
    SearchProject(Box<ProjectSearch>),
    /// ファイル名で開くための一覧 (05 §3.2.3)。途中の結果は `ServiceEvent::Partial` で返す
    ListFiles(Box<ListFiles>),
    /// 定義か使っている所を名前で探す (v0.6.22。04 §11.3.4)
    FindName(Box<NameSearch>),
    /// ローカルの履歴の版の一覧 (v0.4.8。ADR-0065)
    ListHistory(PathBuf),
    /// プロジェクト全体の置換で、開いていないファイルを書き換えて保存する (v0.4.8)
    ReplaceInFiles(Box<ProjectReplace>),
    /// フォルダの一括変換の対象を調べる (v0.4.10。ADR-0067)
    ScanFolder(Box<FolderScan>),
    /// フォルダの一括変換で、開いていないファイルを書き換える (v0.4.10。ADR-0067)
    ConvertFiles(Box<FolderConvert>),
    /// 保存できない文字を探す (ADR-0064)。`from` から後ろ、終わりまで行ったら頭から
    FindUnencodable {
        /// 本文の写し
        text: Text,
        /// 保存の文字コード
        encoding: TextEncoding,
        /// 探し始める位置
        from: usize,
    },
    /// 文字数を数える (v0.6.8。04 §2.1.1)
    CountChars {
        /// 本文の写し
        text: Text,
        /// 選んでいる範囲 (なければ空)
        ranges: Vec<std::ops::Range<usize>>,
    },
    /// 条件に合う行を集める (v0.6.15。04 §7.3)
    ExtractLines(Box<crate::extract::ExtractSpec>),
    /// 直したほうがよさそうな文字を探す (v0.6.15。04 §7.4)
    CheckCharacters(Box<crate::charcheck::CharCheckSpec>),
    /// 表の列の幅を求める (v0.6.15。04 §2.5)
    Table {
        /// 本文の写し
        text: Text,
        /// 区切りの文字と、幅の上限
        table: evo_text::table::TableOptions,
        /// 表示の設定
        opts: evo_text::layout::DisplayOptions,
        /// 計測
        measure: evo_text::layout::CellMeasure,
    },
    /// 文書に効く `.editorconfig` の字下げを読む (v0.6.8。06 §6.5)
    EditorConfig(PathBuf),
    /// フォルダから上へたどって `.git` があるかだけを見る (git を動かさない。v0.5)
    GitProbe(PathBuf),
    /// フォルダから上へたどって Git のリポジトリを探す (04 §10.1)
    GitDiscover(PathBuf),
    /// Git の状態 (ブランチと変更の一覧) を求める
    GitStatus(PathBuf),
    /// index にあるファイルの内容を、文書の文字コードで読む (変更行の比べる相手。04 §10.2)
    GitBase {
        /// 作業ツリーの一番上
        workdir: PathBuf,
        /// ファイル
        path: PathBuf,
        /// 文書の文字コード
        encoding: TextEncoding,
    },
    /// 新しい版があるかを調べる (v0.5。06 §6.9、ADR-0070)。
    /// `auto` は起動のときの確認 (前に調べてから 24 時間たっていなければ調べない)
    UpdateCheck {
        /// 起動のときの確認か
        auto: bool,
    },
    /// 調べた版に更新する (落として、確かめて、exe を入れ替える)。途中は `ServiceEvent::Partial`
    UpdateInstall {
        /// タグ (`v0.5.1`)
        tag: String,
    },
    /// GitHub にサインインする (device flow。v0.5。06 §6.10、ADR-0071)。
    /// コードは `ServiceEvent::Partial` の `JobOutcome::GithubCode` で返す
    GithubSignIn,
    /// GitHub からサインアウトする (保存したトークンを消す)
    GithubSignOut,
    /// サインインしているアカウントを調べる (保存したものを読むだけで、通信しない)
    GithubStatus,
    /// v0.6 で足した Git の操作 (04 §10.7)。結果は `JobOutcome::GitRan`。
    /// 遠くと通信する操作の途中経過は `JobOutcome::GitProgress`
    GitRun {
        /// 作業ツリーの一番上
        workdir: PathBuf,
        /// `.git` のフォルダ
        git_dir: PathBuf,
        /// 操作
        cmd: Box<GitCmd>,
    },
    /// 変更行を求める (index の内容と本文を行単位で比べる。改行の違いは比べない)
    GitMarks {
        /// index の内容。`None` は未追跡 (全体が追加)
        base: Option<Text>,
        /// 本文の写し
        text: Text,
    },
}

/// v0.6 の Git の操作 (04 §10.7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitCmd {
    /// 今のブランチの upstream を設定する (`origin/main`)。設定したら pull する
    SetUpstream(String),
    /// ブランチの一覧
    Branches,
    /// ブランチを作って切り替える (元。`None` は HEAD)
    BranchCreate {
        /// 名前
        name: String,
        /// 元
        start: Option<String>,
    },
    /// 切り替える (`remote` なら remote のブランチを追跡する手元のブランチへ)
    Switch {
        /// 名前
        name: String,
        /// remote のブランチか
        remote: bool,
        /// 先に stash するか
        stash: bool,
    },
    /// 名前を変える
    BranchRename {
        /// 今の名前
        old: String,
        /// 新しい名前
        new: String,
    },
    /// 消す (`force` はマージしていなくても)
    BranchDelete {
        /// 名前
        name: String,
        /// 強制
        force: bool,
    },
    /// remote のブランチを消す
    RemoteBranchDelete {
        /// remote
        remote: String,
        /// ブランチ
        branch: String,
    },
    /// pull
    Pull(GitPullMode),
    /// 強制の push (`--force-with-lease`)
    PushForce,
    /// マージする
    Merge {
        /// ブランチ
        branch: String,
        /// やり方
        mode: GitMergeMode,
    },
    /// 止まっている操作を続ける
    Continue(GitOperation),
    /// 止まっている操作をやめる
    Abort(GitOperation),
    /// 今のコミットを飛ばす
    Skip(GitOperation),
    /// stash に入れる
    StashPush {
        /// メッセージ
        message: String,
        /// 未追跡のファイルも
        untracked: bool,
    },
    /// stash の一覧
    Stashes,
    /// stash を当てる (`pop` は当てて消す)
    StashApply {
        /// 名前 (`stash@{0}`)
        name: String,
        /// 当てて消すか
        pop: bool,
    },
    /// stash を消す
    StashDrop(String),
    /// 変更を捨てる。捨てる前にローカルの履歴に写す (ADR-0075)
    Discard {
        /// 追跡しているファイル
        paths: Vec<PathBuf>,
        /// ステージした変更も捨てるか
        staged: bool,
        /// ごみ箱へ送る未追跡のファイル
        untracked: Vec<PathBuf>,
        /// ローカルの履歴の上限 (`None` は写さない)
        history: Option<HistoryLimits>,
    },
    /// 未追跡のファイルの一覧 (clean の対象)
    Untracked,
    /// 未追跡のファイルをごみ箱へ送る (`remove` なら完全に消す)。送れなかったものを返す
    Clean {
        /// ファイルとフォルダ
        paths: Vec<PathBuf>,
        /// 完全に消すか
        remove: bool,
    },
    /// ファイルをステージする (なければ削除をステージする)
    StageFile(PathBuf),
    /// ファイルのステージを取り消す (index を HEAD の内容に戻す)
    UnstageFile(PathBuf),
    /// 渡した本文を index に書く (ハンクと行の単位のステージと取り消し)
    StageText {
        /// ファイル
        path: PathBuf,
        /// 本文
        text: Text,
        /// 文字コード
        encoding: TextEncoding,
        /// BOM を付けるか
        bom: bool,
    },
    /// index の内容でコミットする (v0.5 からフックが動く。ADR-0069)
    Commit {
        /// メッセージ
        message: String,
        /// フックを動かすか (偽なら `--no-verify`)
        verify: bool,
        /// 直前のコミットを直すか (`--amend`。v0.6)
        amend: bool,
    },
    /// 今のブランチの remote から取ってくる (v0.5。04 §10.6)
    Fetch {
        /// remote で消えたブランチも片付けるか (`--prune`。v0.6.2)
        prune: bool,
    },
    /// push する (v0.5。04 §10.6)
    Push {
        /// `origin` に同じ名前で push して追跡を設定するか
        set_upstream: bool,
    },
    /// 全部ステージする
    StageAll,
    /// 全部外す
    UnstageAll,
    /// 決まったファイルとフォルダをステージする (ツリーの印。05 §2.7.1)
    StagePaths(Vec<PathBuf>),
    /// 決まったファイルとフォルダのステージを外す
    UnstagePaths(Vec<PathBuf>),
    /// HEAD のメッセージと、HEAD が upstream にあるか (amend)
    HeadMessage,
    /// `.git` の中のメッセージのファイル (`MERGE_MSG`、`SQUASH_MSG`)
    GitFileMessage(String),
    /// コミットの中身
    ShowCommit(String),
    /// 2つの版のファイルの内容 (比べる)。`rev` は `HEAD`、`:2`、ハッシュなど
    Blobs {
        /// ファイル
        path: PathBuf,
        /// 左の版
        left: String,
        /// 右の版
        right: String,
        /// 文字コード
        encoding: TextEncoding,
    },
    /// 競合のファイル全体を片側にする (前の中身はローカルの履歴へ)
    TakeSide {
        /// ファイル
        path: PathBuf,
        /// 今の側か
        ours: bool,
        /// ローカルの履歴の上限
        history: Option<HistoryLimits>,
    },
    /// 競合を解決済みにする (`keep` が偽なら消して解決)
    Resolve {
        /// ファイル
        path: PathBuf,
        /// 残すか
        keep: bool,
    },
    /// `.gitignore` に1行足す (開いていないとき)。`untrack` があれば追跡もやめる
    Ignore {
        /// 足す行
        line: String,
        /// 追跡をやめるファイル
        untrack: Option<PathBuf>,
    },
    /// 追跡しているファイルか
    IsTracked(PathBuf),
    /// 履歴 (v0.6.1。04 §10.7.4)。`file` があればそのファイルの履歴
    Log {
        /// ファイル
        file: Option<PathBuf>,
        /// 絞り込み
        filter: GitLogFilter,
        /// 読む数
        limit: usize,
    },
    /// 過去のコミットへ切り替える (切り離した HEAD)
    SwitchDetach(String),
    /// 2つの版の間で変わったファイル (`three_dot` なら分かれた所から)
    Compare {
        /// 左の版
        left: String,
        /// 右の版
        right: String,
        /// `A...B` の形か
        three_dot: bool,
    },
    /// 本文の各行を、どのコミットで入ったか (blame)
    Blame {
        /// ファイル
        path: PathBuf,
        /// 今の本文
        text: Text,
        /// 文字コード
        encoding: TextEncoding,
        /// BOM を付けるか
        bom: bool,
        /// 求めたときの文書の版番号
        version: u64,
    },
    /// タグの一覧 (v0.6.2。04 §10.7.5)
    Tags,
    /// タグを作る (`message` があれば注釈付き。`target` がなければ HEAD)
    TagCreate {
        /// 名前
        name: String,
        /// 注釈のメッセージ
        message: Option<String>,
        /// 指すコミット
        target: Option<String>,
    },
    /// タグを消す (手元)
    TagDelete(String),
    /// タグを push する
    TagPush(String),
    /// remote からタグを消す
    TagDeleteRemote(String),
    /// remote の一覧
    Remotes,
    /// remote を足す
    RemoteAdd {
        /// 名前
        name: String,
        /// URL
        url: String,
    },
    /// remote を消す
    RemoteRemove(String),
    /// remote の名前を変える
    RemoteRename {
        /// 今の名前
        old: String,
        /// 新しい名前
        new: String,
    },
    /// remote の URL を変える
    RemoteSetUrl {
        /// 名前
        name: String,
        /// URL
        url: String,
    },
    /// すべての remote から fetch する
    FetchAll {
        /// remote で消えたブランチも片付けるか
        prune: bool,
    },
    /// clone する (作業ツリーには置く先の親のフォルダを渡す)。結果は作ったフォルダ (`Paths`)
    Clone {
        /// URL
        url: String,
        /// 作るフォルダの名前
        name: String,
        /// どこまで取るか (v0.6.7)
        mode: GitCloneMode,
    },
    /// フォルダを新しいリポジトリにする (作業ツリーにそのフォルダを渡す)
    Init,
    /// サブモジュールを取ってきて記録した版にする
    SubmoduleUpdate,
    /// サブモジュールを足す
    SubmoduleAdd {
        /// URL
        url: String,
        /// リポジトリの中の相対パス
        path: String,
    },
    /// 名前とメールの今の値 (`Identity`)
    Identity,
    /// 名前とメールを設定する (`global` ならすべてのリポジトリ)
    SetIdentity {
        /// 名前
        name: String,
        /// メール
        email: String,
        /// すべてのリポジトリか
        global: bool,
    },
    /// `<元>..HEAD` に push 済みのコミットがあるか (`Pushed`。v0.6.3)
    Pushed(String),
    /// rebase (先。v0.6.3)
    Rebase(String),
    /// 対話の rebase の予定の一覧 (`Todo`)
    RebaseTodo(String),
    /// 対話の rebase (元、直した予定の一覧)
    RebaseInteractive {
        /// 元
        base: String,
        /// 予定の一覧 (git の形)
        todo: String,
    },
    /// 対話の rebase が止まった所と HEAD のメッセージ (`RebaseStop`)
    RebaseStop,
    /// rebase の止まった所で、HEAD の件名を直して (amend) 続ける (v0.6.4)
    RewordContinue(String),
    /// cherry-pick
    CherryPick(String),
    /// revert
    Revert(String),
    /// reset
    Reset {
        /// やり方
        mode: GitResetMode,
        /// 先
        rev: String,
        /// `--hard` で変わるファイルを写すローカルの履歴の上限 (`None` は写さない)
        history: Option<HistoryLimits>,
    },
    /// HEAD の動いた記録 (読む数。`Log`。v0.6.7。04 §10.7.9)
    Reflog(usize),
    /// 作業ツリーの一覧 (`Worktrees`)
    Worktrees,
    /// 作業ツリーを足す
    WorktreeAdd {
        /// フォルダ
        path: PathBuf,
        /// ブランチ (空なら切り離した HEAD)
        branch: String,
        /// 起点 (`None` は HEAD。remote にだけあるブランチなら、それを追跡する)
        start: Option<String>,
    },
    /// 作業ツリーにあるコミットしていない変更 (`Paths`)
    WorktreeChanges(PathBuf),
    /// 作業ツリーを消す。フォルダはごみ箱へ送る。送れない場所なら何もせずに `Bool(false)`、
    /// `remove` なら git に消させる (変更があれば git が断る)
    WorktreeRemove {
        /// フォルダ
        path: PathBuf,
        /// ごみ箱を使わないか
        remove: bool,
    },
    /// フォルダのなくなった作業ツリーの記録を片付ける
    WorktreePrune,
    /// 作業ツリーをロックする、外す
    WorktreeLock {
        /// フォルダ
        path: PathBuf,
        /// ロックするか
        lock: bool,
    },
    /// 二分探索の状態 (`Bisect`)
    Bisect,
    /// 二分探索を始める (`Bisect`)
    BisectStart {
        /// 悪い版
        bad: String,
        /// 良い版
        good: String,
    },
    /// 二分探索で、今のコミットに印を付ける (`Bisect`)
    BisectMark(GitBisectMark),
    /// コミットをパッチのファイルにする (`Paths`)
    FormatPatch {
        /// 版か範囲 (`A..B`)
        range: String,
        /// 置くフォルダ
        dir: PathBuf,
    },
    /// 手元の変更をパッチのファイルにする (変更がなければ `Bool(false)`)
    DiffPatch {
        /// どの変更か
        source: GitPatchSource,
        /// 作るファイル
        file: PathBuf,
    },
    /// パッチのファイルを調べる (`Patch`)
    PatchInfo(PathBuf),
    /// パッチの変更だけを当てる
    PatchApply {
        /// パッチのファイル
        file: PathBuf,
        /// 3方向で当てる (合わない所は競合にする) か
        three_way: bool,
    },
    /// パッチをコミットとして当てる
    PatchAm(PathBuf),
    /// sparse checkout の状態 (`Sparse`)
    Sparse,
    /// 選んだフォルダだけにすると範囲の外になる、無視されたファイル (`Paths`)
    SparseIgnored(Vec<String>),
    /// 取り出すフォルダを決める
    SparseSet(Vec<String>),
    /// 全部のファイルを取り出す形に戻す
    SparseDisable,
    /// Git LFS の状態 (`Lfs`)
    Lfs,
    /// 送り先にある LFS のロック (`LfsLocks`)
    LfsLocks,
    /// LFS のファイルをロックする、外す
    LfsLock {
        /// ファイル
        path: PathBuf,
        /// ロックするか
        lock: bool,
        /// ほかの人のロックも外すか
        force: bool,
    },
    /// 形 (`*.psd`) を LFS で扱う、扱わない
    LfsTrack {
        /// 形
        pattern: String,
        /// 扱うか
        on: bool,
    },
    /// LFS の中身を取ってくる
    LfsPull,
    /// 古い LFS の中身を手元から消す
    LfsPrune,
    /// このリポジトリに LFS を設定する
    LfsInstall,
}

/// clone でどこまで取るか (v0.6.7。04 §10.7.9)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitCloneMode {
    /// 全部
    Full,
    /// ファイルの中身は、必要になったときに取る
    Blobless,
    /// さらに、最初は一番上のファイルだけを取り出す
    Sparse,
}

/// 作業ツリー (v0.6.7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktree {
    /// フォルダ
    pub path: PathBuf,
    /// ブランチ (切り離した HEAD なら `None`)
    pub branch: Option<String>,
    /// HEAD の短いハッシュ
    pub hash: String,
    /// 元の作業ツリーか
    pub main: bool,
    /// 今の作業ツリーか
    pub current: bool,
    /// ロックしているか
    pub locked: bool,
    /// フォルダがなくなっているか
    pub missing: bool,
}

/// 二分探索の印 (v0.6.7)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitBisectMark {
    /// 良い
    Good,
    /// 悪い
    Bad,
    /// 飛ばす
    Skip,
}

/// 二分探索の候補のコミット。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBisectCommit {
    /// コミット
    pub commit: GitLogCommit,
    /// 付いている印
    pub mark: Option<GitBisectMark>,
    /// 今取り出しているか
    pub current: bool,
}

/// 二分探索の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBisect {
    /// 良い版と悪い版の両方が決まっているか
    pub ready: bool,
    /// 候補 (新しい順。多ければ途中まで)
    pub commits: Vec<GitBisectCommit>,
    /// 候補の数
    pub total: usize,
    /// あと何回ほど試すか
    pub steps: u32,
    /// 原因のコミット (見つかったとき)
    pub found: Option<GitLogCommit>,
    /// 残りが飛ばしたコミットだけか
    pub only_skipped: bool,
}

/// パッチにする手元の変更 (v0.6.7)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitPatchSource {
    /// ステージした変更
    Staged,
    /// ステージしていない変更
    Unstaged,
    /// 両方
    Both,
}

/// パッチのファイルの中身 (v0.6.7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitPatchInfo {
    /// コミットとして当てられる (メールの形) か
    pub mail: bool,
    /// コミットの数
    pub commits: usize,
    /// 変えるファイル
    pub files: Vec<String>,
}

/// sparse checkout の状態 (v0.6.7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSparse {
    /// HEAD にあるフォルダ (相対。区切りは `/`。名前の順)
    pub dirs: Vec<String>,
    /// 取り出しているフォルダ (sparse checkout でなければ `None`)
    pub chosen: Option<Vec<String>>,
    /// フォルダ単位でない (パターンで決めている) か
    pub patterns: bool,
}

/// LFS のファイル (v0.6.7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLfsFile {
    /// 絶対パス
    pub path: PathBuf,
    /// 中身が手元にあるか
    pub downloaded: bool,
    /// 大きさの表示
    pub size: String,
}

/// LFS のロック (v0.6.7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLfsLock {
    /// 絶対パス
    pub path: PathBuf,
    /// ロックした人
    pub owner: String,
    /// 自分のロックか
    pub ours: bool,
}

/// LFS の状態 (v0.6.7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLfs {
    /// LFS で扱うファイルの形
    pub patterns: Vec<String>,
    /// ファイル
    pub files: Vec<GitLfsFile>,
    /// 手元で覚えている自分のロック
    pub locks: Vec<GitLfsLock>,
    /// `git lfs install` を済ませたか
    pub installed: bool,
}

/// reset のやり方 (v0.6.3)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitResetMode {
    /// `--soft`
    Soft,
    /// `--mixed`
    Mixed,
    /// `--hard`
    Hard,
}

/// 対話の rebase の予定の1行 (v0.6.3)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitTodo {
    /// 短いハッシュ
    pub hash: String,
    /// 件名
    pub subject: String,
}

/// タグ (v0.6.2)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitTag {
    /// 名前
    pub name: String,
    /// 指すコミットの短いハッシュ
    pub hash: String,
    /// 時刻
    pub date: String,
    /// 注釈付きか
    pub annotated: bool,
    /// 注釈のメッセージの1行目 (軽量ならコミットの件名)
    pub subject: String,
}

/// remote (v0.6.2)。URL は表示用 (パスワードを伏せたもの)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRemote {
    /// 名前
    pub name: String,
    /// fetch の URL
    pub fetch_url: String,
    /// push の URL (fetch と違うときだけ)
    pub push_url: Option<String>,
}

/// 履歴の絞り込み (v0.6.1)。空の欄は使わない。
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct GitLogFilter {
    /// メッセージに含む語
    pub message: String,
    /// 作者に含む語
    pub author: String,
    /// パス
    pub path: String,
}

impl GitLogFilter {
    /// 何も絞り込んでいないか。
    pub fn is_empty(&self) -> bool {
        self.message.is_empty() && self.author.is_empty() && self.path.is_empty()
    }
}

/// 履歴の1行 (グラフだけの行は `commit` が `None`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLogLine {
    /// グラフの文字
    pub graph: String,
    /// コミット
    pub commit: Option<GitLogCommit>,
}

/// 履歴のコミット。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLogCommit {
    /// ハッシュ
    pub hash: String,
    /// 作者
    pub author: String,
    /// 時刻
    pub date: String,
    /// ref の名前 (`HEAD -> main, origin/main, tag: v1`)
    pub refs: String,
    /// 件名
    pub subject: String,
}

/// blame の1行。まだコミットしていない行は `hash` が `None`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBlameLine {
    /// ハッシュ
    pub hash: Option<String>,
    /// 作者
    pub author: String,
    /// 日付
    pub date: String,
    /// 件名
    pub summary: String,
}

/// pull のやり方 (04 §10.7.2)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitPullMode {
    /// git の設定のまま (なければ fast-forward だけ)
    Default,
    /// マージ
    Merge,
    /// rebase
    Rebase,
}

/// マージのやり方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitMergeMode {
    /// git の設定のまま
    Default,
    /// `--no-ff`
    NoFf,
    /// `--squash`
    Squash,
}

/// 止まっている操作 (04 §10.7.1)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitOperation {
    /// マージ
    Merge,
    /// rebase (今の番号、全体の数)
    Rebase(u32, u32),
    /// cherry-pick
    CherryPick,
    /// revert
    Revert,
    /// パッチの適用 (今の番号、全体の数。v0.6.7)
    Am(u32, u32),
    /// 二分探索 (v0.6.7)
    Bisect,
}

/// ブランチ (04 §10.7.2)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBranch {
    /// 名前
    pub name: String,
    /// remote のブランチなら remote の名前
    pub remote: Option<String>,
    /// 今のブランチか
    pub current: bool,
    /// upstream との差
    pub ahead_behind: Option<(u32, u32)>,
    /// 最後のコミットの時刻
    pub date: String,
    /// 最後のコミットの件名
    pub subject: String,
}

/// stash。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStash {
    /// 名前 (`stash@{0}`)
    pub name: String,
    /// 時刻
    pub date: String,
    /// メッセージ
    pub message: String,
}

/// コミットの中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitInfo {
    /// ハッシュ
    pub hash: String,
    /// 作者
    pub author: String,
    /// 時刻
    pub date: String,
    /// 親
    pub parents: Vec<String>,
    /// メッセージ
    pub message: String,
    /// 変更したファイル (種類の1文字、絶対パス)
    pub files: Vec<(char, PathBuf)>,
}

/// v0.6 の Git の操作の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitReply {
    /// 終わった (git の出力の最後の行たち)
    Done(String),
    /// ブランチの一覧
    Branches(Vec<GitBranch>),
    /// stash の一覧
    Stashes(Vec<GitStash>),
    /// コミットの中身
    Commit(Box<GitCommitInfo>),
    /// 2つの版の内容 (なければ空)
    Texts(Text, Text),
    /// パスの一覧
    Paths(Vec<PathBuf>),
    /// メッセージ (と、HEAD が upstream にあるか)
    Message(String, bool),
    /// はい、いいえ
    Bool(bool),
    /// 履歴 (v0.6.1)
    Log(Vec<GitLogLine>),
    /// 変わったファイル (種類の1文字、絶対パス) と、分かれた所のコミット (`A...B` のとき)
    Files(Vec<(char, PathBuf)>, Option<String>),
    /// blame (本文の行ごと)
    Blame(Vec<GitBlameLine>),
    /// タグの一覧 (v0.6.2)
    Tags(Vec<GitTag>),
    /// remote の一覧 (v0.6.2)
    Remotes(Vec<GitRemote>),
    /// 名前とメール (v0.6.2)
    Identity(String, String),
    /// push 済みか (v0.6.3)
    Pushed(bool),
    /// 対話の rebase の予定の一覧と、push 済みのコミットを含むか (v0.6.3)
    Todo(Vec<GitTodo>, bool),
    /// 対話の rebase が止まった所 (言葉、元のハッシュ) と、HEAD のメッセージ (v0.6.3)
    RebaseStop(Option<(String, String)>, String),
    /// 作業ツリーの一覧 (v0.6.7)
    Worktrees(Vec<GitWorktree>),
    /// 二分探索の状態 (探していなければ `None`)
    Bisect(Option<Box<GitBisect>>),
    /// パッチの中身
    Patch(GitPatchInfo),
    /// sparse checkout の状態
    Sparse(GitSparse),
    /// LFS の状態
    Lfs(Box<GitLfs>),
    /// LFS のロック
    LfsLocks(Vec<GitLfsLock>),
}

/// Git のリポジトリの場所 (04 §10.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepo {
    /// 作業ツリーの一番上
    pub workdir: PathBuf,
    /// `.git` のフォルダ
    pub git_dir: PathBuf,
    /// 作業ツリーのみんなで使う `.git` のフォルダ (足した作業ツリーでは `git_dir` と違う。
    /// ブランチはこちらにある。v0.6.7)
    pub common_dir: PathBuf,
}

/// HEAD の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitHead {
    /// ブランチ (名前)
    Branch(String),
    /// 切り離した HEAD (短いハッシュ)
    Detached(String),
    /// まだコミットのないブランチ (名前)
    Unborn(String),
}

/// 変更の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitChangeKind {
    /// 足した
    Added,
    /// 変えた
    Modified,
    /// 消した
    Deleted,
    /// 追跡していない
    Untracked,
    /// 競合している
    Conflicted,
}

/// 1つの変更。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChange {
    /// 絶対パス
    pub path: PathBuf,
    /// 種類
    pub kind: GitChangeKind,
}

/// Git の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitInfo {
    /// HEAD
    pub head: GitHead,
    /// upstream より進んでいる数と遅れている数 (upstream がなければ `None`。v0.5)
    pub ahead_behind: Option<(u32, u32)>,
    /// ステージした変更 (パスの順)
    pub staged: Vec<GitChange>,
    /// ステージしていない変更 (未追跡を含む。パスの順)
    pub unstaged: Vec<GitChange>,
    /// 止まっている操作 (v0.6。04 §10.7.1)
    pub operation: Option<GitOperation>,
    /// 競合のうち、片側か両側がファイルを消したもの (v0.6)
    pub conflict_deleted: Vec<PathBuf>,
    /// サブモジュールのフォルダ (v0.6.2。`.gitmodules` から)
    pub submodules: Vec<PathBuf>,
}

/// Git の操作の失敗 (04 §10.3)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// index がほかのプログラムにロックされている
    Locked,
    /// `user.name` か `user.email` がない
    NoIdentity,
    /// ステージした変更がない
    NothingStaged,
    /// 今のブランチに upstream がない (ブランチの名前。v0.5)
    NoUpstream(String),
    /// ブランチにいない (切り離した HEAD など。v0.5)
    NoBranch,
    /// 止めた (v0.5)
    Cancelled,
    /// 文字コードで表せない文字がある
    Unencodable,
    /// 手元の変更が切り替え先などとぶつかる (v0.6)
    LocalChanges,
    /// 競合で止まった (v0.6)
    Conflicts,
    /// 手元と remote が分かれている (v0.6)
    Diverged,
    /// マージしていないブランチ (v0.6)
    NotMerged,
    /// remote がない (v0.6.2)
    NoRemote,
    /// 作業ツリーにコミットしていない変更がある (v0.6.7)
    WorktreeDirty,
    /// 版が見つからない (版の名前)
    NoRevision(String),
    /// 二分探索の良い版が、悪い版より新しい
    BisectOrder,
    /// 同じ名前のファイルがある (パス)
    Exists(String),
    /// パッチが当たらない (何も変えていない。わけ)
    PatchFailed(String),
    /// パッチの途中で止まった (わけ)
    PatchStopped(String),
    /// ステージした変更があるのでできない
    HasStaged,
    /// git-lfs が入っていない
    NoLfs,
    /// その他
    Other(String),
}

/// git が使えない理由 (v0.5。04 §10.6)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitMissing {
    /// 見つからない
    NotFound,
    /// 古い (`git --version` の文)
    TooOld(String),
    /// 起動できない、版が読めない (理由)
    Broken(String),
}

/// 変更行の印 (本文の行の範囲。削除は範囲が空で、その行の前で消えたことを表す)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMark {
    /// 行 (0 から、終わりを含まない)
    pub lines: std::ops::Range<usize>,
    /// 種類
    pub kind: evo_ui::DiffKind,
}

/// プロジェクト全体の置換の要求 (開いていないファイル。v0.4.8。ADR-0065)。
#[derive(Debug, Clone)]
pub struct ProjectReplace {
    /// ファイルと、置換する行 (0 から、並び順)
    pub files: Vec<(PathBuf, Vec<usize>)>,
    /// 条件
    pub query: SearchQuery,
    /// 置換の文字列
    pub replacement: String,
    /// 正規表現のキャッシュの上限
    pub cache_bytes: usize,
    /// 改行のないファイルで置換の文字列の改行に使う改行
    pub default_eol: Eol,
    /// ローカルの履歴に写す上限 (写さないなら `None`)
    pub history: Option<HistoryLimits>,
    /// 範囲を決めた置き換え (名前の変更。v0.5)。ファイルごとに、範囲、元の中身、新しい文字列
    pub exact: Vec<ExactEdits>,
}

/// 1つのファイルの、範囲を決めた置き換え (名前の変更。v0.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExactEdits {
    /// パス
    pub path: PathBuf,
    /// 置き換え (範囲はファイルの中身のバイト、元の中身、新しい文字列。位置の順、重ならない)
    pub edits: Vec<(std::ops::Range<usize>, String, String)>,
}

/// プロジェクト全体の置換で飛ばした理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceSkip {
    /// 検索の後にファイルが変わった
    Changed,
    /// 保存の文字コードで表せない文字ができる
    Unencodable,
    /// 読み取り専用
    ReadOnly,
    /// 読めない (文字コードを往復できないものを含む)
    Unreadable,
    /// 保存に失敗した
    Failed,
    /// 開いている文書に未保存の変更がある (フォルダの一括変換。v0.4.10)
    Modified,
}

/// 変換の目的 (変えないものは `None`。v0.4.10。ADR-0067)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConvertTarget {
    /// 文字コードと BOM の有無
    pub encoding: Option<(TextEncoding, bool)>,
    /// 改行
    pub eol: Option<Eol>,
}

/// フォルダの一括変換の対象を調べる要求。
#[derive(Debug, Clone)]
pub struct FolderScan {
    /// 対象のフォルダ
    pub root: PathBuf,
    /// ファイル名の絞り込み (検索と同じ glob)
    pub files: String,
    /// 隠す名前 (`tree.exclude`)
    pub exclude: Vec<String>,
    /// これより大きいファイルは飛ばす (バイト)
    pub max_file: u64,
    /// 変える必要があるファイルの数の上限
    pub cap: usize,
    /// 目的
    pub target: ConvertTarget,
}

/// 変える必要があるファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertItem {
    /// パス
    pub path: PathBuf,
    /// 今の文字コード
    pub encoding: TextEncoding,
    /// 今の BOM の有無
    pub bom: bool,
    /// 今の改行 (改行がなければ `None`)
    pub eol: Option<Eol>,
    /// 改行が混ざっている
    pub mixed: bool,
    /// 新しい文字コードで表せない文字がある
    pub unencodable: bool,
    /// 調べたときの記録 (後で変わったかを見る)
    pub record: FileRecord,
}

/// 調べた結果の集計。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScanSummary {
    /// 調べたファイルの数
    pub files: usize,
    /// 読めずに飛ばしたファイルの数 (大きい、テキストでないなど)
    pub skipped: usize,
    /// 上限で打ち切った
    pub capped: bool,
    /// 止めた
    pub stopped: bool,
    /// 絞り込みの誤り
    pub error: Option<String>,
}

/// フォルダの一括変換で、開いていないファイルを書き換える要求。
#[derive(Debug, Clone)]
pub struct FolderConvert {
    /// ファイルと、調べたときの記録
    pub files: Vec<(PathBuf, FileRecord)>,
    /// 目的
    pub target: ConvertTarget,
    /// ローカルの履歴に写す上限 (写さないなら `None`)
    pub history: Option<HistoryLimits>,
}

/// プロジェクト全体の置換の結果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplaceSummary {
    /// 書き換えたファイルの数
    pub files: usize,
    /// 置換した一致の数
    pub replaced: usize,
    /// 飛ばしたファイル
    pub skipped: Vec<(PathBuf, ReplaceSkip)>,
}

/// プロジェクト全体の検索の要求。
#[derive(Debug, Clone)]
pub struct ProjectSearch {
    /// 探すフォルダ (ツリーの根)
    pub root: PathBuf,
    /// 条件
    pub query: SearchQuery,
    /// ファイル名の絞り込み (glob を `,` で区切る。`!` で除く)
    pub files: String,
    /// .gitignore などに当たるものも探す
    pub include_ignored: bool,
    /// 隠す名前 (`tree.exclude`)
    pub exclude: Vec<String>,
    /// 開いている文書 (保存前の本文で探す)
    pub open: Vec<(PathBuf, Text)>,
    /// 正規表現のキャッシュの上限
    pub cache_bytes: usize,
    /// 一致の数の上限
    pub cap: usize,
    /// これより大きいファイルは飛ばす (バイト)
    pub max_file: u64,
}

/// ファイル名で開くための一覧の要求 (05 §3.2.3)。
#[derive(Debug, Clone)]
pub struct ListFiles {
    /// 集めるフォルダ
    pub root: PathBuf,
    /// 隠す名前 (`tree.exclude`)
    pub exclude: Vec<String>,
    /// 集める数の上限
    pub cap: usize,
}

/// 言語サーバーなしで、定義か使っている所を名前で探す要求 (v0.6.22。04 §11.3.4)。
#[derive(Debug, Clone)]
pub struct NameSearch {
    /// 探すフォルダ
    pub root: PathBuf,
    /// 今の文書のパス。`root` の外にあっても探し、結果の先頭に出す
    pub path: PathBuf,
    /// 今の文書の言語
    pub language: &'static str,
    /// 名前
    pub name: String,
    /// 定義だけを探すか (`false` なら使っている所)
    pub definitions: bool,
    /// 隠す名前 (`tree.exclude`)
    pub exclude: Vec<String>,
    /// 開いている文書 (保存前の本文で探す)
    pub open: Vec<(PathBuf, Text)>,
    /// 正規表現のキャッシュの上限
    pub cache_bytes: usize,
    /// 見つける数の上限
    pub cap: usize,
    /// これより大きいファイルは飛ばす (バイト)
    pub max_file: u64,
}

/// 名前で探した結果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NameHits {
    /// 探したフォルダ
    pub root: PathBuf,
    /// 見つけた所 (今の文書に近いファイルから)
    pub files: Vec<FileHits>,
    /// 上限で打ち切ったか
    pub capped: bool,
}

/// 1つのファイルの一致。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHits {
    /// パス
    pub path: PathBuf,
    /// 一致 (行の順)
    pub hits: Vec<Hit>,
}

/// 1つの一致。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// 行 (0 から)
    pub line: usize,
    /// 行の中のバイトの位置
    pub column: usize,
    /// 行の中身 (前後を切り詰め、制御文字を除く前のもの)
    pub preview: String,
}

/// プロジェクト全体の検索の終わり。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProjectSummary {
    /// 探したファイルの数
    pub files: usize,
    /// 大きすぎるかテキストでないので飛ばしたファイルの数
    pub skipped: usize,
    /// 上限に達してやめた
    pub capped: bool,
    /// 止められた
    pub stopped: bool,
    /// 条件の誤り (正規表現か glob)
    pub error: Option<String>,
}

/// ドライブの一覧の1件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveInfo {
    /// 一番上のフォルダ
    pub root: PathBuf,
    /// 種類
    pub kind: evo_ui::DriveKind,
}

/// よく使うフォルダと最近のフォルダ (05 §2.7.1)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    /// 登録したフォルダ
    pub bookmarks: Vec<PathBuf>,
    /// 最近根にしたフォルダ (新しいものが先)
    pub recent: Vec<PathBuf>,
}

/// [`Places`] の1つの変更。画面の一覧とファイルの両方に同じものを当てる (ADR-0090)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceChange {
    /// 根にした (最近のフォルダの先頭へ)
    Visit(PathBuf),
    /// 登録する
    Add(PathBuf),
    /// 登録から外す
    Remove(PathBuf),
    /// 登録と最近のフォルダの両方から外す
    Forget(PathBuf),
}

impl Places {
    /// 最近のフォルダの上限。
    pub const RECENT_MAX: usize = 10;

    /// 変更を当てる。変わったら真。
    pub fn apply(&mut self, change: &PlaceChange) -> bool {
        use crate::paths::same;
        let before = self.clone();
        match change {
            PlaceChange::Visit(d) => {
                self.recent.retain(|p| !same(p, d));
                self.recent.insert(0, d.clone());
                self.recent.truncate(Self::RECENT_MAX);
            }
            PlaceChange::Add(d) => {
                if !self.bookmarks.iter().any(|p| same(p, d)) {
                    self.bookmarks.push(d.clone());
                }
            }
            PlaceChange::Remove(d) => self.bookmarks.retain(|p| !same(p, d)),
            PlaceChange::Forget(d) => {
                self.bookmarks.retain(|p| !same(p, d));
                self.recent.retain(|p| !same(p, d));
            }
        }
        *self != before
    }
}

/// ファイルツリーからのファイルの操作。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileOp {
    /// 空のファイルを作る (あれば失敗する)
    CreateFile(PathBuf),
    /// フォルダを作る (あれば失敗する)
    CreateDir(PathBuf),
    /// 名前を変える (先があれば失敗する)
    Rename {
        /// 元
        from: PathBuf,
        /// 先
        to: PathBuf,
    },
    /// ごみ箱へ送る (フォルダは中身ごと)。送れない場所なら何もせず `NoTrash` を返す
    Trash(PathBuf),
    /// 完全に消す (フォルダは中身ごと)
    Remove(PathBuf),
    /// コピーする (フォルダは中身ごと。先があれば失敗する)
    Copy {
        /// 元
        from: PathBuf,
        /// 先
        to: PathBuf,
    },
    /// 動かす (先があれば失敗する)。別のボリュームへは、コピーして確かめてから元をごみ箱へ
    Move {
        /// 元
        from: PathBuf,
        /// 先
        to: PathBuf,
    },
    /// 先にあるものをごみ箱へ送ってから、中の操作 (コピーか移動) を行う (上書き。v0.6.5)
    Overwrite(Box<FileOp>),
    /// 空のファイルか空のフォルダなら、ごみ箱へ送る (新規を戻す。v0.6.5)
    TrashIfEmpty(PathBuf),
    /// まとめて名前を変える (元と先)。入れ替えもできる。どれか1つでも失敗したら、全部を
    /// 元の名前に戻す (ADR-0090)
    RenameMany(Vec<(PathBuf, PathBuf)>),
}

/// ファイルの操作の進み具合 (ADR-0090)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileOpsProgress {
    /// 終わった項目の数 (失敗したものも数える)
    pub done: usize,
    /// 今の項目の中で、写し終えたファイルの数 (フォルダのとき)
    pub files: u64,
    /// 今のファイルかフォルダの名前
    pub name: String,
    /// 大きなファイルの割合 (%)
    pub percent: Option<u8>,
}

/// ファイルの操作の失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOpError {
    /// 同じ名前がある
    Exists,
    /// ごみ箱へ送れない場所
    NoTrash,
    /// フォルダをその中へ動かそうとした
    IntoItself,
    /// リンクのフォルダは中身ごとのコピーをしない
    LinkedFolder(PathBuf),
    /// コピーした中身が元と合わない
    Mismatch(PathBuf),
    /// 中身がある (新規を戻すとき。v0.6.5)
    NotEmpty,
    /// 途中でやめた (ADR-0090)
    Cancelled,
    /// まとめての操作の中の、この場所での失敗
    At(PathBuf, Box<FileOpError>),
    /// まとめての名前の変更に失敗し、元に戻せないものが残った
    Stuck {
        /// 今の場所と元の場所
        left: Vec<(PathBuf, PathBuf)>,
        /// 最初の失敗のわけ
        reason: String,
    },
    /// その他 (OS の文)
    Other(String),
}

/// フォルダの中身 (並べ、隠すものを除いた後)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirListing {
    /// 項目 (フォルダが先、名前の順)
    pub entries: Vec<TreeEntry>,
    /// 上限を超えて省いた数
    pub more: usize,
}

/// フォルダの中の1つの項目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// 名前
    pub name: String,
    /// フォルダか
    pub is_dir: bool,
    /// リンク。`Some(true)` は根の外を指す
    pub link: Option<bool>,
    /// クラウドだけにあるファイル
    pub offline: bool,
    /// .gitignore などに当たる (v0.4。05 §2.7)
    pub ignored: bool,
    /// 隠しファイル (名前が `.` で始まるか OS の隠し属性。v0.6.5。ADR-0084)
    pub hidden: bool,
    /// 大きさ (`with_meta` のときだけ。v0.6.5)
    pub size: Option<u64>,
    /// 変えた日時 (`with_meta` のときだけ。比べるだけに使う)
    pub modified: Option<u64>,
}

/// フォルダ同士を比べた1件の結果 (v0.6.5。05 §2.7.1)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderDiff {
    /// 左だけにある
    LeftOnly,
    /// 右だけにある
    RightOnly,
    /// 中身が違う
    Differ,
    /// 同じ
    Same,
}

/// フォルダ同士を比べた結果 (v0.6.5)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderComparison {
    /// 根からの相対のパスと結果 (パスの順)
    pub items: Vec<(PathBuf, FolderDiff)>,
    /// 上限で止めた
    pub stopped: bool,
}

/// ファイルの情報 (`tree.info`。v0.6.5。05 §2.7.1)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileInfo {
    /// フォルダか
    pub is_dir: bool,
    /// 大きさ (フォルダは中の合計)
    pub size: u64,
    /// 作った日時 (UNIX 時刻の秒)
    pub created: Option<i64>,
    /// 変えた日時 (UNIX 時刻の秒)
    pub modified: Option<i64>,
    /// 地方時と UTC の差 (秒)
    pub offset: i64,
    /// 読み取り専用
    pub readonly: bool,
    /// OS の隠し属性
    pub hidden: bool,
    /// リンクの先
    pub link: Option<PathBuf>,
    /// クラウドだけにある
    pub offline: bool,
    /// テキストなら文字コードの名前と改行 (先頭 64KB の見立て)。テキストでなければ `None`
    pub text: Option<(String, String)>,
    /// フォルダの中の (ファイル、フォルダ) の数
    pub counts: Option<(u64, u64)>,
    /// 数えるのを上限で止めた
    pub stopped: bool,
}

/// 読み込みの要求。
#[derive(Debug, Clone)]
pub struct LoadRequest {
    /// パス
    pub path: PathBuf,
    /// 利用者が指定した文字コード (判定の段 0)
    pub encoding: Option<TextEncoding>,
    /// 前から知っている文字コード (読み直し、前の起動で開いていたタブなど)。判定と合わせて決める
    /// (04 §4.2)。`encoding` があれば使わない
    pub hint: Option<TextEncoding>,
    /// テキストでないと判断しても開く (利用者が「テキストとして開く」を選んだ)
    pub allow_binary: bool,
    /// 日本語以外の文字コードと判定しても開く (利用者が確認した)
    pub allow_other_encoding: bool,
    /// 読み直しのときの、今の本文の写し。結果に最小の差分の変更セットを付ける (ADR-0040)
    pub reload_from: Option<Text>,
}

/// 保存の要求。
#[derive(Debug, Clone)]
pub struct SaveRequest {
    /// 保存先
    pub path: PathBuf,
    /// 本文の写し
    pub text: Text,
    /// 文字コード
    pub encoding: TextEncoding,
    /// BOM を書くか
    pub bom: bool,
    /// 開いたときの記録 (外部の変更を確かめる)。新規と名前を付けて保存は `None`
    pub record: Option<FileRecord>,
    /// 外部の変更を確かめずに上書きする (利用者が選んだ)
    pub overwrite_external: bool,
    /// 元のファイルが消えていても、同じパスに作る (利用者が選んだ)
    pub recreate_missing: bool,
    /// 読み取り専用の属性を外して保存する (利用者が選んだ)
    pub clear_readonly: bool,
    /// 名前を付けて保存で、既にあるファイルを上書きしてよい (利用者が確認した)
    pub replace_existing: bool,
    /// 置き換える前のファイルをローカルの履歴に写す (v0.4.8。ADR-0065)。写さないなら `None`
    pub history: Option<HistoryLimits>,
}

/// ローカルの履歴の上限 (v0.4.8。ADR-0065)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryLimits {
    /// 1ファイルの版の数
    pub max_versions: u32,
    /// 全体の大きさ (バイト)
    pub max_total: u64,
}

/// ローカルの履歴の1つの版。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryVersion {
    /// 写したファイル
    pub file: PathBuf,
    /// 写した時刻 (表示用。PC の時間帯)
    pub when: String,
    /// 大きさ (バイト)
    pub size: u64,
}

/// 差分の相手。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum DiffSource {
    /// 保存済みの内容 (文字コードは、文書のものを手がかりに決める)
    Saved {
        /// パス
        path: PathBuf,
        /// 文字コード
        encoding: TextEncoding,
    },
    /// 別のファイル (文字コードは判定する)
    File(PathBuf),
    /// 開いている文書 (v0.4。左も編集できる)
    Document(DocId),
    /// クリップボードの中身 (v0.4.7。ADR-0064。左は読み取り専用)
    Clipboard,
    /// ローカルの履歴の版 (v0.4.8。ADR-0065。文字コードは文書のものを手がかりに決める)
    History {
        /// 履歴のファイル
        file: PathBuf,
        /// 文字コード
        encoding: TextEncoding,
        /// 写した時刻 (見出し用)
        when: String,
    },
    /// Git の過去の版 (v0.6.1。05 §2.8.1)。左は読み取り専用
    Revision {
        /// 作業ツリーの一番上
        workdir: PathBuf,
        /// ファイル
        path: PathBuf,
        /// 版 (`HEAD~3`、ハッシュなど)
        rev: String,
        /// 文書の文字コード
        encoding: TextEncoding,
    },
    /// Git (v0.4。05 §2.8)。`staged` が偽なら index と文書、真なら HEAD と index を比べる
    Git {
        /// 作業ツリーの一番上
        workdir: PathBuf,
        /// ファイル
        path: PathBuf,
        /// 文書の文字コード
        encoding: TextEncoding,
        /// ステージした変更か
        staged: bool,
    },
}

impl DiffSource {
    /// index に書くときの文字コードにする。HEAD と index の比較では、index の内容を読んだ文字コード。
    pub(crate) fn set_index_encoding(&mut self, read: Option<(TextEncoding, bool)>) {
        if let (DiffSource::Git { encoding, .. }, Some((e, _))) = (self, read) {
            *encoding = e;
        }
    }
}

/// スワップ用のスレッドへの依頼。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum SwapRequest {
    /// 書く
    Write {
        /// 文書
        doc: DocId,
        /// 版番号
        version: u64,
        /// 本文の写し
        text: Text,
        /// 記録
        meta: SwapMeta,
    },
    /// 消す (書いた版が `up_to` 以下のときだけ。ADR-0044)
    Delete {
        /// 文書
        doc: DocId,
        /// 版番号
        up_to: u64,
    },
}

/// スワップに書く記録 (04 §6 の「中身」)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapMeta {
    /// 元のパス (名前のない文書は `None`)
    pub path: Option<PathBuf>,
    /// 文字コード
    pub encoding: TextEncoding,
    /// BOM
    pub bom: bool,
    /// 元の内容のハッシュ
    pub original_hash: Option<u64>,
}

/// 起動時に見つかった、復旧の候補。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum RecoveryItem {
    /// 残っていたスワップ (生きているプロセスのものは除いてある)
    Swap {
        /// スワップのパス
        swap: PathBuf,
        /// 元のパス
        original: Option<PathBuf>,
        /// スワップの本文
        text: Text,
        /// 記録
        meta: SwapMeta,
        /// 元のファイルの今の本文 (読めたとき。diff を見せる)
        original_text: Option<Text>,
        /// 元のファイルの今の記録
        original_record: Option<FileRecord>,
    },
    /// 「保存中」の印 (04 §5.2)
    Marker {
        /// 印のパス
        marker: PathBuf,
        /// 対象のパス
        target: PathBuf,
        /// バックアップのパス
        backup: PathBuf,
        /// 状態
        state: MarkerState,
    },
    /// 残った一時ファイルかバックアップ (04 §5.5)
    Leftover {
        /// パス
        path: PathBuf,
        /// 名前から分かる元のパス
        original: PathBuf,
        /// バックアップ (.bak) か。偽なら一時ファイル (.tmp)
        backup: bool,
    },
}

/// 「保存中」の印の状態 (04 §5.2 の表)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerState {
    /// 書き終えていた
    Completed,
    /// 途中まで書かれている、消えている
    Incomplete,
    /// バックアップがない
    BackupMissing,
}

/// 復旧の操作。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecoveryAction {
    /// ファイルを消す (スワップ、一時ファイル、バックアップ)
    Delete(PathBuf),
    /// バックアップを対象へ戻す (原子的に置き換える)
    RestoreBackup {
        /// バックアップ
        backup: PathBuf,
        /// 対象
        target: PathBuf,
    },
    /// 印とバックアップを片付ける (書き終えていた)
    CleanupMarker {
        /// 印
        marker: PathBuf,
        /// バックアップ
        backup: PathBuf,
    },
    /// 印だけを消す (今のままにする。バックアップは残す)
    DropMarker(PathBuf),
    /// バックアップから戻して、印を消す
    RestoreMarker {
        /// 印
        marker: PathBuf,
        /// バックアップ
        backup: PathBuf,
        /// 対象
        target: PathBuf,
    },
}

/// サービスからのイベント。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ServiceEvent {
    /// 言語サーバーの係からの知らせ (v0.5)
    Lsp(LspEvent),
    /// 前回のセッションを戻す (04 §8.7)。数は見つからなかったファイルの数
    RestoreSession(Box<crate::session::Session>, usize),
    /// ジョブの結果
    JobDone {
        /// 番号
        id: JobId,
        /// 文書
        doc: DocId,
        /// 元にした版番号
        version: u64,
        /// 結果
        outcome: JobOutcome,
    },
    /// ジョブの途中経過 (シェルの通知)
    Progress {
        /// 番号
        id: JobId,
        /// 文書
        doc: DocId,
        /// 済んだ量 (バイト)
        done: u64,
        /// 全体の量
        total: u64,
        /// 読み込みの最初の塊の本文 (最初の画面を出すため。ADR-0046)
        preview: Option<Text>,
    },
    /// ジョブの途中の結果 (プロジェクト全体の検索)。ジョブはまだ終わっていない
    Partial {
        /// 番号
        id: JobId,
        /// 結果
        outcome: JobOutcome,
    },
    /// タイマー
    Timer(TimerId),
    /// スワップを書けたか (NFR-108)
    SwapStatus {
        /// 文書
        doc: DocId,
        /// 書けたか
        ok: bool,
    },
    /// 起動時に見つかった復旧の候補
    Recovery(Vec<RecoveryItem>),
    /// 設定を読み直した (v0.6.9。06 §6.5)
    Settings(Box<crate::reload::Reloaded>),
    /// 利用者に知らせること (設定の警告など)
    Notice(Notice),
    /// 監視しているファイルが変わったかもしれない (シェルの通知。04 §5.6)
    FileChanged {
        /// パス。`None` は監視があふれた (どれが変わったか分からない)
        path: Option<PathBuf>,
        /// 種類
        kind: FileChange,
    },
    /// 構文の色付けの結果
    Syntax(SyntaxResult),
    /// `SyntaxRequest::Symbols` の答え (v0.6.14)
    Symbols {
        /// 文書
        doc: DocId,
        /// 版番号
        version: u64,
        /// シンボル。文法に名前の規則がないか、解析できなければ `None`
        list: Option<Vec<Symbol>>,
    },
}

/// 監視の通知の種類 (04 §5.6)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileChange {
    /// 変わった (作られた、書かれた)
    Changed,
    /// 消えた
    Removed,
    /// 名前が変わった
    Renamed,
    /// 監視があふれた
    Overflow,
}

/// ジョブの結果。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum JobOutcome {
    /// 読み込めた
    Loaded(Box<Loaded>),
    /// 読み込めなかった
    LoadFailed(LoadError),
    /// 標準入力を読んだ (v0.6.16)
    Stdin(Box<StdinRead>),
    /// 末尾を追うファイルを確かめた (v0.6.16)
    Follow(crate::follow::FollowStep),
    /// 外部コマンドに通した、範囲ごとの結果 (v0.6.16)
    Filtered(Result<Vec<String>, crate::filter::FilterFailure>),
    /// タスクの一覧と、読めなかったものの知らせ (v0.6.16)
    TaskList(Vec<crate::tasks::TaskItem>, Vec<Message>),
    /// タスクの出力の一部 (v0.6.16)
    TaskOutput(crate::tasks::TaskChunk),
    /// タスクが終わった (v0.6.16)
    TaskEnded(crate::tasks::TaskEnd),
    /// 保存できた
    Saved(Saved),
    /// 保存できなかった
    SaveFailed(SaveFailure),
    /// 外部の変更の確かめ
    External(ExternalState),
    /// 一致
    Matches(Matches),
    /// パスの補完の候補 (名前と、フォルダか。名前の順。v0.6.9)
    PathNames(Vec<(String, bool)>),
    /// 長い行の目印
    Marks(Vec<evo_text::colcache::PrebuiltMarks>),
    /// すべて置換の変更セットと件数。`Err` は上限を超えた (ADR-0048) か、パターンの誤り
    ReplaceAll(Result<(ChangeSet, usize), ReplaceAllError>),
    /// 差分
    Diff(Box<DiffResult>),
    /// 差分を作れなかった (文言)
    DiffFailed(Message),
    /// フォルダの中身。`Err` は読めなかった理由 (OS の文)
    Listed(Result<DirListing, String>),
    /// ファイルの情報 (v0.6.5)。`Err` は読めなかった理由 (OS の文)
    FileInfo(Result<Box<FileInfo>, String>),
    /// フォルダ同士を比べた結果 (v0.6.5)
    FoldersCompared(Result<Box<FolderComparison>, String>),
    /// ファイルの操作の結果 (項目ごと。頼んだ順)
    FileOpsDone(Vec<Result<(), FileOpError>>),
    /// ファイルの操作の途中経過 (`ServiceEvent::Partial` で送る)
    FileOpsProgress(FileOpsProgress),
    /// 設定などのファイルを書いた結果。`Err` は OS の文
    Written(Result<(), String>),
    /// ドライブの一覧
    Volumes(Vec<DriveInfo>),
    /// ドライブのラベル。`None` は中身がないか読めない
    VolumeLabel(Option<String>),
    /// プロジェクト全体の検索の途中の結果
    ProjectHits(Vec<FileHits>),
    /// プロジェクト全体の検索の終わり
    ProjectDone(ProjectSummary),
    /// ファイルの一覧の途中の結果 (根からの相対のパス)
    FileList(Vec<PathBuf>),
    /// ファイルの一覧の終わり。`true` は上限で打ち切った
    FileListDone(bool),
    /// 名前で探した結果 (v0.6.22)
    Names(NameHits),
    /// ローカルの履歴の版 (新しい順。v0.4.8)
    History(Vec<HistoryVersion>),
    /// プロジェクト全体の置換の結果 (v0.4.8)
    Replaced(ReplaceSummary),
    /// フォルダの一括変換の対象 (v0.4.10)
    FolderScanned(Vec<ConvertItem>, ScanSummary),
    /// 保存できない最初の文字の位置 (ADR-0064)
    Unencodable(Option<usize>),
    /// 数えた文字数 (v0.6.8)
    CharCounts(Box<crate::chars::CharReport>),
    /// 抜き出した行。`Err` は条件の誤り (v0.6.15)
    Extracted(Box<Result<crate::extract::Extracted, String>>),
    /// 文字の点検の結果 (v0.6.15)
    CharCheck(Box<crate::charcheck::CharFindings>),
    /// 表の列の幅 (v0.6.15)
    Table(Box<evo_text::table::Table>),
    /// `.editorconfig` の字下げ (v0.6.8)
    EditorConfig(crate::editorconfig::IndentRules),
    /// 上のフォルダに `.git` があるか (v0.5)
    GitProbe(bool),
    /// リポジトリを探した結果 (`Ok(None)` はリポジトリでない。`Err` は git が使えない)
    GitRepo(Result<Option<GitRepo>, GitMissing>),
    /// fetch と push の途中経過 (git の出力の最後の行。v0.5)
    GitProgress(String),
    /// Git の状態
    GitStatus(Result<GitInfo, String>),
    /// index の内容 (`Ok(None)` は index にない)
    GitBase(Result<Option<Text>, String>),
    /// 変更行
    GitMarks(Vec<LineMark>),
    /// Git の操作の結果
    GitRan(Result<GitReply, GitError>),
    /// 更新を調べた結果 (`Ok(None)` は最新か、起動のときの確認を飛ばした。v0.5)
    UpdateChecked(Result<Option<UpdateFound>, Message>),
    /// 更新の進み具合 (落とした量、全体の量)
    UpdateProgress(u64, Option<u64>),
    /// 更新の結果 (`Ok` は入れ替えたタグ)
    UpdateInstalled(Result<String, Message>),
    /// サインインのコード (v0.5。06 §6.10)
    GithubCode(GithubCode),
    /// サインイン、サインアウト、状態の結果 (`Ok(None)` はサインインしていない)
    GithubAccount(Result<Option<GithubAccount>, Message>),
    /// 取り消された
    Cancelled,
}

/// GitHub のサインインのコード (v0.5。05 §2.9)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubCode {
    /// 利用者がブラウザーで入れるコード (`ABCD-1234`)
    pub user_code: String,
    /// コードを入れるページ
    pub uri: String,
}

/// サインインしている GitHub のアカウント (v0.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubAccount {
    /// ログイン名
    pub login: String,
    /// OS の資格情報ストアに保存したか (偽ならこの起動の間だけ)
    pub stored: bool,
}

/// 見つけた新しい版 (v0.5。06 §6.9)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateFound {
    /// タグ (`v0.5.1`)
    pub tag: String,
    /// リリースノート
    pub notes: String,
    /// リリースのページ
    pub page: String,
    /// deb か rpm で入れたときの、入れ直すコマンド (v0.6.12。ADR-0091)。
    /// あれば自分では入れ替えず、これを案内する
    pub package_command: Option<String>,
}

/// すべて置換ができなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceAllError {
    /// 一致が上限を超えた
    TooMany(usize),
    /// パターンの誤り
    Pattern(String),
}

/// 読み込んだ結果。
#[derive(Debug, Clone)]
pub struct Loaded {
    /// 本文
    pub text: Text,
    /// 文字コード
    pub encoding: TextEncoding,
    /// BOM
    pub bom: bool,
    /// 改行の内訳
    pub eols: EolCounts,
    /// 記録
    pub record: FileRecord,
    /// 確信が低い (04 §4.2)
    pub low_confidence: bool,
    /// 往復が一致しなかった最初の本文の位置 (読み取り専用で開く。NFR-104)
    pub roundtrip_error: Option<usize>,
    /// 同じ文字が前と違う番号で書いてある、最初の本文の位置 (保存すると番号がそろう。04 §4.1)
    pub mixed_codes: Option<usize>,
    /// ほかのプロセスが同じファイルを編集中 (ADR-0044)
    pub other_process: bool,
    /// 最も長い行のバイト数 (上限の Notice に使う。ADR-0033)
    pub max_line_len: usize,
    /// 読み直しのときの、最小の差分の変更セット
    pub reload_changes: Option<ChangeSet>,
}

impl Loaded {
    /// 何も変えずに保存すると、元のバイト列に戻るか (NFR-104)。
    pub fn is_faithful(&self) -> bool {
        self.roundtrip_error.is_none() && self.mixed_codes.is_none()
    }
}

/// 標準入力を読んだ結果 (v0.6.16。04 §8.9)。
#[derive(Debug, Clone)]
pub struct StdinRead {
    /// 本文 (記録は空)
    pub loaded: Loaded,
    /// テキストでないと判断した
    pub binary: bool,
    /// 途中で止めた
    pub stopped: bool,
    /// 上限を超えたので、残りを捨てた
    pub too_large: bool,
    /// 途中で読めなくなったわけ (OS の文)
    pub error: Option<String>,
}

impl StdinRead {
    /// 何も読めなかった。
    pub fn failed(reason: String) -> Self {
        Self {
            loaded: Loaded {
                text: Text::new(),
                encoding: TextEncoding::Utf8,
                bom: false,
                eols: EolCounts::default(),
                record: FileRecord::default(),
                low_confidence: false,
                roundtrip_error: None,
                mixed_codes: None,
                other_process: false,
                max_line_len: 0,
                reload_changes: None,
            },
            binary: false,
            stopped: false,
            too_large: false,
            error: Some(reason),
        }
    }
}

/// 読み込めなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    /// ない (新規ファイルとして開く)
    NotFound,
    /// フォルダ
    IsDirectory,
    /// 権限がない (OS の文。制御文字を除く前のもの)
    Denied(String),
    /// ほかのプロセスがロックしている
    Locked,
    /// 予約名 (`CON` など)
    ReservedName,
    /// 普通のファイルでない (名前つきパイプ、デバイスなど)
    NotRegular,
    /// テキストでない (04 §4.3)
    Binary,
    /// 文字コードがはっきりしない。どれで開くかを確かめる。候補と、それで読んだ最初の行
    ConfirmEncoding(Vec<(TextEncoding, String)>),
    /// 読み込み中に外部で変更された (04 §4.4)
    ChangedDuringLoad,
    /// その他 (OS の文)
    Other(String),
}

/// 保存できた結果。
#[derive(Debug, Clone)]
pub struct Saved {
    /// 新しい記録
    pub record: FileRecord,
    /// 知らせること (バックアップを消せなかった、旧版を残した など)
    pub notes: Vec<Notice>,
}

/// 保存できなかった結果。
#[derive(Debug, Clone)]
pub struct SaveFailure {
    /// 種類
    pub kind: SaveFailKind,
    /// 伝える文言 (元のファイルがどうなったかを含む。04 §5.3)
    pub message: Message,
}

/// 保存の失敗の種類 (利用者に選ばせる分岐)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SaveFailKind {
    /// 知らせるだけ。`suggest_save_as` なら名前を付けて保存を勧める
    Plain {
        /// 名前を付けて保存を勧めるか
        suggest_save_as: bool,
    },
    /// 表せない文字 (本文のバイト位置)
    Unencodable(usize),
    /// 外部で変更されていた (NFR-106)
    ExternalChanged,
    /// 元のファイルが消えていた
    OriginalMissing,
    /// 読み取り専用の属性
    ReadOnlyFile,
    /// 名前を付けて保存の先に、既にファイルがある
    Exists,
}

/// 外部の変更の確かめの結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalState {
    /// 変わっていない
    Unchanged,
    /// 変わった (新しい比べる値)
    Changed(FileStamp),
    /// 消えた
    Missing,
}

/// 差分の結果。
#[derive(Debug, Clone)]
pub struct DiffResult {
    /// 表示
    pub view: DiffView,
    /// 見出し
    pub title: Message,
    /// 左 (比べた相手) の本文
    pub left: Text,
    /// 右の本文を読み直したとき (HEAD と index の比較の index)。`None` なら右は文書の本文
    pub right: Option<Text>,
    /// Git の index に書くときの文字コードと BOM の有無
    pub right_encoding: Option<(TextEncoding, bool)>,
}

/// 目印を前もって作る行の長さの下限 (これより短い行は、その場で数えても 16ms に収まる)。
pub const PREBUILD_MIN_LINE: usize = 256 * 1024;

/// 長い行の目印を作る (ジョブのスレッドで呼ぶ。ADR-0033)。作るのは長い順でなく先頭から
/// [`PREBUILD_MAX_LINES`] 行まで。`cancelled` が真を返したら、そこまでのものを返す。
pub fn build_marks(
    text: &Text,
    opts: &evo_text::layout::DisplayOptions,
    measure: &evo_text::layout::CellMeasure,
    cancelled: &dyn Fn() -> bool,
) -> Vec<evo_text::colcache::PrebuiltMarks> {
    let mut out = Vec::new();
    for line in 0..text.len_lines() {
        if out.len() >= PREBUILD_MAX_LINES || cancelled() {
            break;
        }
        let (start, end) = (text.line_start(line), text.line_end(line));
        if end - start < PREBUILD_MIN_LINE {
            continue;
        }
        match evo_text::colcache::PrebuiltMarks::build(text, start, end, opts, measure, cancelled) {
            Some(m) => out.push(m),
            None => break,
        }
    }
    out
}

/// 目印を前もって作る行の数の上限 (目印のキャッシュが持つ行の数より少なくする)。
pub const PREBUILD_MAX_LINES: usize = 4;

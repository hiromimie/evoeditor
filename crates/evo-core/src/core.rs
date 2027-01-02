//! Core: ワークスペース全体の状態機械 (05 §2.2。ADR-0028、ADR-0035)。

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use evo_text::layout::{DisplayOptions, Measure};
use evo_text::{ChangeSet, Edit, Origin, Range, Selection, Text};
use evo_ui::{
    Capabilities, CommandRequest, EditOrigin, Effect, Event, ImeEvent, Invoker, Message, Notice,
    PasteSource, ScrollAmount, ViewId, ViewModel, ViewRequest,
};

use crate::commands::{Context, Keymap, Registry};
use crate::document::{DocState, Document, View};
use crate::history::GroupKind;
use crate::jobs::{DocId, JobId, JobKind, JobRequest, ServiceEffect, ServiceEvent, TimerId};
use crate::keys::KeyChord;
use crate::settings::Settings;
use crate::ui::{ConfirmState, HelpState, InputState, MenuState};
use crate::workspace::Pane;
use evo_ui::{PaneId, SplitModel as Split};

/// 表示に依存する問い合わせ (05 §2.2)。evo-app が evo-layout と計測から作り、`Env` に入れて毎回渡す。
pub trait LayoutQuery {
    /// 計測。
    fn measure(&self) -> &dyn Measure;
    /// 固定幅の計測なら、その値 (ジョブのスレッドへ渡して、長い行の目印を前もって作る。ADR-0033)。
    fn cells(&self) -> Option<evo_text::layout::CellMeasure> {
        None
    }
}

impl Env<'_> {
    /// 半角と全角の区別 (桁) で数える計測。描くときの計測と関係なく、文字の種類を決めるのに使う。
    pub(crate) fn cell_measure(
        &self,
        settings: &crate::settings::Settings,
    ) -> evo_text::layout::CellMeasure {
        self.layout
            .cells()
            .unwrap_or_else(|| settings.cell_measure())
    }
}

/// 固定幅 (端末のセル幅) の問い合わせ。試験と TUI で使う。
#[derive(Debug, Clone, Copy, Default)]
pub struct CellLayout(pub evo_text::layout::CellMeasure);

impl LayoutQuery for CellLayout {
    fn measure(&self) -> &dyn Measure {
        &self.0
    }

    fn cells(&self) -> Option<evo_text::layout::CellMeasure> {
        Some(self.0)
    }
}

/// 毎回の呼び出しで外から渡すもの。
pub struct Env<'a> {
    /// 表示の問い合わせ
    pub layout: &'a dyn LayoutQuery,
    /// 今の時刻 (試験を決定的にするため外から渡す)
    pub now: Instant,
}

impl std::fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Env").field("now", &self.now).finish()
    }
}

/// Core への入力。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum CoreEvent {
    /// フロントエンドからの入力
    Ui(Event),
    /// サービスからのイベント
    Service(ServiceEvent),
}

/// Core の効果。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum CoreEffect {
    /// フロントエンド向け
    Ui(Effect),
    /// サービス向け
    Service(ServiceEffect),
}

/// ジョブの目的 (結果をどう扱うか)。
#[derive(Debug, Clone)]
pub(crate) enum JobPurpose {
    /// 開く
    Open,
    /// 別の文字コードで開き直す
    Reopen,
    /// 標準入力を読む (v0.6.16。04 §8.9)
    Stdin,
    /// 末尾を追っていて、書き足しを確かめた (v0.6.16。04 §5.7)
    Follow,
    /// 末尾を追うのをやめて、読み直した
    FollowEnd(crate::follow::FollowMark),
    /// 選んだ範囲を外部コマンドに通す (文書と、通した範囲。v0.6.16。04 §2.6)
    Filter(DocId, Vec<std::ops::Range<usize>>),
    /// タスクの一覧を集める (v0.6.16。04 §12.1)
    ListTasks,
    /// タスクを動かす (v0.6.16。04 §12.2)
    Task,
    /// 読み直す。`auto` は監視による自動の読み直し (04 §5.6)
    Reload { auto: bool },
    /// 保存。`then` は成功したときの続き
    Save { then: Option<AfterSave> },
    /// 外部の変更の確かめ
    CheckExternal(DocId),
    /// パスの補完 (v0.6.9。05 §2.13)
    CompletePath,
    /// 一致を数える
    Count,
    /// すべて置換
    ReplaceAll,
    /// 差分 (相手と、開き直すときに保つ行)
    Diff(crate::jobs::DiffSource, Option<usize>),
    /// 長い行の目印を前もって作る (ADR-0033)
    Marks(DocId, DisplayOptions),
    /// ファイルツリー (05 §2.7)
    Tree(crate::tree::TreeJob),
    /// 信頼の一覧を書く (06 §6.6)
    WriteTrust,
    /// プロジェクト全体の検索 (04 §7.2)
    Project,
    /// ファイル名で開くための一覧 (05 §3.2.3)
    Finder,
    /// 保存できない文字を探す (ビュー、文書の版番号。ADR-0064)
    Unencodable(ViewId, u64),
    /// 文字数を数えた (v0.6.8)
    CountChars,
    /// 行の抜き出し (表なら区切りの文字。v0.6.15)
    ExtractLines(Option<u8>),
    /// 文字の点検 (文書と、調べた範囲。v0.6.15)
    CharCheck(DocId, Vec<std::ops::Range<usize>>),
    /// 表の列の幅を求める (v0.6.15)
    Table(DocId),
    /// `.editorconfig` を読んだ (v0.6.8。読んだときのパス)
    EditorConfig(PathBuf),
    /// ローカルの履歴の版の一覧 (文書。v0.4.8)
    History(DocId),
    /// プロジェクト全体の置換 (開いている文書の分の結果。v0.4.8)
    ProjectReplace(Box<crate::jobs::ReplaceSummary>),
    /// フォルダの一括変換の対象を調べる (v0.4.10)
    ConvertScan,
    /// フォルダの一括変換 (開いている文書の分の結果。v0.4.10)
    FolderConvert(Box<crate::jobs::ReplaceSummary>),
    /// 定義か使っている所を名前で探す (v0.6.22。04 §11.3.4)
    FindName,
    /// 差分のビューを比べ直す (ビュー、左の文書の版番号)。v0.4
    DiffUpdate(ViewId, Option<u64>),
    /// Git (04 §10。v0.4)
    Git(crate::git::GitJob),
    /// 更新 (v0.5。06 §6.9)
    Update,
    /// GitHub のサインイン (v0.5。06 §6.10)
    Github,
    /// 名前の変更 (開いている文書の分の結果。v0.5。04 §11.3)
    LspRename(Box<crate::jobs::ReplaceSummary>),
}

/// 保存に成功したときの続き。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AfterSave {
    /// 終了する
    Quit,
    /// タブを閉じる
    CloseView(ViewId),
    /// 区画を閉じる
    ClosePane(PaneId),
    /// このタブのほかを閉じる (v0.6.9)
    CloseOthers(ViewId),
    /// すべて保存の1つ (v0.6.9)
    All,
    /// 待っている Git の操作を動かす (v0.6。ADR-0075)
    GitPending,
    /// 待っているタスクを動かす (v0.6.16。04 §12.2)
    TaskPending,
}

/// 知らせの履歴に残す数 (05 §2.12)。
const NOTICES_MAX: usize = 100;
/// 複数のカーソルに一度に入れる文字の、合わせた大きさの上限。
const MAX_SPREAD: usize = 256 << 20;

/// タイマーの目的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TimerPurpose {
    /// スワップを書く時機
    Swap(DocId),
    /// 一致を数え直す
    Recount(DocId),
    /// 監視の通知をまとめてから外部の変更を確かめる (04 §5.6)
    Watch(DocId),
    /// 末尾を追っている文書の書き足しを確かめる (v0.6.16。04 §5.7)
    Follow(DocId),
    /// 差分のビューを比べ直す (05 §2.6。v0.4)
    DiffRefresh(ViewId),
    /// Git の変更行を比べ直す (04 §10.2)
    GitMarks(DocId),
    /// blame を求め直す (v0.6.1)
    GitBlame(DocId),
    /// Git の監視の通知をまとめてから読み直す (04 §10.1)
    GitChanged,
    /// 監視の通知をまとめてからツリーのフォルダを読み直す (04 §5.6)
    TreeChanged,
    /// 起動のときに更新を調べる (v0.5。06 §6.9)
    UpdateCheck,
    /// 区画の端を越えて選んでいる間の送り (v0.6.8。05 §2.12)
    DragScroll,
    /// 保存の前の整形の答えを待つのをやめる (v0.6.14。04 §11.3.1)
    FormatSave(DocId),
    /// 表の列の幅を求め直す (v0.6.15。04 §2.5)
    Table(DocId),
    /// 記録した操作の再生を続ける (v0.6.21。04 §2.8)
    Macro,
}

/// 検索の条件。ワークスペースに1つ (05 §2.5.2)。一致は文書ごと、強調と起点はビューごとに持つ。
#[derive(Debug, Clone, Default)]
pub(crate) struct SearchState {
    /// 条件
    pub query: crate::search::SearchQuery,
    /// 置換の文字列
    pub replacement: String,
    /// 組み立てた検索
    pub searcher: Option<crate::search::Searcher>,
    /// 置換の対象の範囲 (置換の欄を開いている間だけ。v0.6.9。04 §7)
    pub scope: Option<crate::find::Scope>,
    /// 入力しながらの検索が、数えるジョブの結果を待っている (文書と起点)
    pub await_from: Option<(DocId, usize)>,
    /// 今の条件で数えているジョブと、数え終わった文書とその版 (前の条件で数えたものと、編集で
    /// 写しただけのものを、次へ進むのに使わない)
    pub counting: Option<JobId>,
    pub counted: Option<(DocId, u64)>,
    /// 行の抜き出しで、合わない行を集める (v0.6.15。04 §7.3)
    pub invert: bool,
    /// 前に探した語と、前に置き換えた語 (新しい順。v0.6.9)
    pub finds: Vec<String>,
    pub replaces: Vec<String>,
}

/// コアの本体。
#[derive(Debug)]
pub struct Core {
    pub(crate) settings: Settings,
    /// 最後に読んだ設定 (`settings` は画面で切り替えた分を含む。v0.6.9。06 §6.5)
    pub(crate) loaded: Settings,
    pub(crate) caps: Capabilities,
    pub(crate) registry: Registry,
    pub(crate) keymap: Keymap,
    /// 押した前置きのキー (Ctrl+K など。続けて押すキーを待っている。ADR-0078)
    pub(crate) key_prefix: Option<KeyChord>,
    /// 日本語入力の未確定の文字列と、受けた場所 (05 §2.19)
    pub(crate) preedit: Option<(crate::ime::PreeditPlace, evo_ui::Preedit)>,
    pub(crate) docs: BTreeMap<DocId, Document>,
    pub(crate) views: BTreeMap<ViewId, View>,
    /// 区画 (05 §2.5)
    pub(crate) panes: BTreeMap<PaneId, Pane>,
    /// 分割の木
    pub(crate) layout: Split,
    /// 前に出ている区画
    pub(crate) focus: PaneId,
    /// いま処理している文書 (ジョブの結果、確認、入力欄の対象)。`None` なら前に出ているビューの文書
    pub(crate) target: Option<DocId>,
    /// 終了やタブを閉じるときに「保存しない」と答えた文書 (同じ操作の中で二度尋ねない)
    pub(crate) discarded: std::collections::BTreeSet<DocId>,
    pub(crate) input: Option<InputState>,
    pub(crate) confirms: VecDeque<ConfirmState>,
    pub(crate) menu: Option<MenuState>,
    /// メニューの中身 (見出しの順。05 §7.1.1)
    pub(crate) menus: Vec<Vec<crate::menu::Node>>,
    /// 入力欄かパレットの欄を、最後に押した所
    pub(crate) field_mouse: Option<crate::mouse::FieldMouse>,
    pub(crate) help: Option<HelpState>,
    /// コマンドパレット (05 §3.2.2)
    pub(crate) palette: Option<crate::palette::PaletteState>,
    /// パレットで使ったコマンド (新しい順。保存しない)
    pub(crate) palette_recent: Vec<String>,
    /// ツリーの幅をキーで変えたとき、その幅 (セッションに残す。v0.6.5。ADR-0084)
    pub(crate) tree_width: Option<u32>,
    /// ファイラーとしての状態 (戻す、仮のタブ、ダブルクリック。v0.6.5)
    pub(crate) filer: crate::tree::Filer,
    /// ファイル名で開くで、この起動の間に開いたファイル (新しい順。05 §3.2.3)
    pub(crate) finder_recent: Vec<std::path::PathBuf>,
    /// 最近のファイルと、閉じたタブ (v0.6.9。04 §8.8)
    pub(crate) recent: crate::recent::RecentState,
    /// すべて保存の途中 (v0.6.9。04 §8.8)
    pub(crate) save_all: Option<crate::recent::SaveAll>,
    /// 次のクリップボードの読み出しを、差分の相手にする (`diff.with_clipboard`。ADR-0064)
    pub(crate) clipboard_diff: bool,
    /// 差分のビューで編集している間の変更 (04 §7.2)
    pub(crate) diff_changes: Option<Vec<ChangeSet>>,
    /// 設定の場所 (`settings.open` で開く `config.toml` のフォルダ)
    pub(crate) config_dir: Option<PathBuf>,
    /// 利用者のテーマの名前 (v0.6.10。05 §5.6)
    pub(crate) user_themes: Vec<String>,
    /// 画面に出しているテーマの名前 (選んでいる途中の試し見も)
    pub(crate) shown_theme: String,
    /// 起動したときのカレントディレクトリ (`tree.toggle`、05 §2.7)。
    pub(crate) working_dir: Option<PathBuf>,
    /// フロントエンドが訳したコマンドと分類の名前 (文言 ID から)
    pub(crate) labels: std::collections::HashMap<String, String>,
    pub(crate) notice: Option<Notice>,
    /// 知らせの履歴 (古い順。05 §2.12)
    pub(crate) notices: VecDeque<Notice>,
    /// 出している知らせの後に、まだ利用者の入力がない
    notice_fresh: bool,
    /// 出している知らせに隠れた知らせの数
    pub(crate) notice_hidden: u64,
    pub(crate) search: SearchState,
    next_id: u64,
    pub(crate) jobs: BTreeMap<JobId, JobPurpose>,
    pub(crate) timers: BTreeMap<TimerId, TimerPurpose>,
    pub(crate) out: Vec<CoreEffect>,
    pub(crate) redraw: bool,
    pub(crate) quit_requested: bool,
    /// 設定の場所など、ヘルプの末尾に添える行
    pub(crate) help_footer: Vec<Message>,
    /// バージョン情報の本文 (05 §2.11)
    pub(crate) about: String,
    /// 製品の名前
    pub(crate) product_name: String,
    /// 製品の版
    pub(crate) product_version: String,
    /// 復旧の候補の待ち行列
    pub(crate) recovery: VecDeque<crate::jobs::RecoveryItem>,
    /// 復旧の確認を出しているか
    pub(crate) recovery_active: bool,
    /// 復旧の確認の後に開くファイル
    pub(crate) deferred_open: Vec<crate::files::OpenRequest>,
    /// 戻る・進むの位置 (v0.6.8。05 §2.12)
    pub(crate) nav: crate::nav::NavState,
    /// マウスで選んでいる状態 (v0.6.8)
    pub(crate) mouse: Option<crate::mouse::MouseState>,
    /// 矩形でコピーした中身 (v0.6.14。04 §2.3)
    pub(crate) column_clip: Option<crate::column::ColumnClip>,
    /// 監視を頼んでいるフォルダ (04 §5.6)
    pub(crate) watched: Vec<PathBuf>,
    /// ファイルツリー (v0.3。05 §2.7)。フォルダを開くまでは `None`
    pub(crate) tree: Option<crate::tree::TreeState>,
    /// 信頼しているフォルダの一覧 (v0.4。06 §6.6)
    pub(crate) trust: Vec<PathBuf>,
    /// 信頼の確認画面の状態 (v0.5。ADR-0068)
    pub(crate) trust_run: crate::trust::TrustRun,
    /// プロジェクト全体の検索 (v0.4。04 §7.2)
    pub(crate) project: crate::project::ProjectState,
    /// Git (v0.4。04 §10)
    pub(crate) git: crate::git::GitState,
    /// 更新 (v0.5。06 §6.9)
    pub(crate) update: crate::update::UpdateState,
    /// GitHub のサインイン (v0.5)
    pub(crate) github: crate::github::GithubState,
    /// 言語サーバー (v0.5)
    pub(crate) lsp: crate::lsp::LspCoreState,
    /// 言語サーバーへの問い合わせ (v0.5)
    pub(crate) q: crate::lspquery::QueryState,
    /// 埋めている途中のスニペット (外側から順。04 §2.7)
    pub(crate) runs: Vec<crate::snippets::Run>,
    /// タスクと外部コマンド (v0.6.16。04 §12、§2.6)
    pub(crate) tasks: crate::tasks::TaskState,
    /// 名前で探している (v0.6.22)
    pub(crate) names: Option<crate::names::NameRun>,
    /// 記録した操作と、その記録、再生 (v0.6.21。04 §2.8)
    pub(crate) macros: crate::macros::Macros,
}

impl Core {
    /// 作る。新しい空の文書を1つ開いた状態にする (04 §8.1)。
    pub fn new(settings: Settings, keymap: Keymap, capabilities: Capabilities) -> Self {
        let registry = Registry::new();
        let mut core = Self {
            caps: capabilities,
            menus: crate::menu::build(&registry, &[]),
            registry,
            keymap,
            key_prefix: None,
            preedit: None,
            docs: BTreeMap::new(),
            views: BTreeMap::new(),
            panes: BTreeMap::new(),
            layout: Split::Leaf(PaneId(0)),
            focus: PaneId(0),
            target: None,
            discarded: Default::default(),
            input: None,
            confirms: VecDeque::new(),
            menu: None,
            field_mouse: None,
            help: None,
            palette: None,
            palette_recent: Vec::new(),
            tree_width: None,
            filer: crate::tree::Filer::default(),
            finder_recent: Vec::new(),
            recent: Default::default(),
            save_all: None,
            clipboard_diff: false,
            diff_changes: None,
            config_dir: None,
            user_themes: Vec::new(),
            shown_theme: settings.theme.clone(),
            working_dir: None,
            labels: Default::default(),
            notice: None,
            notices: VecDeque::new(),
            notice_fresh: false,
            notice_hidden: 0,
            search: SearchState::default(),
            watched: Vec::new(),
            tree: None,
            trust: Vec::new(),
            trust_run: Default::default(),
            project: Default::default(),
            git: Default::default(),
            update: Default::default(),
            github: Default::default(),
            lsp: Default::default(),
            q: Default::default(),
            runs: Vec::new(),
            tasks: Default::default(),
            names: None,
            macros: Default::default(),
            next_id: 1,
            jobs: BTreeMap::new(),
            timers: BTreeMap::new(),
            out: Vec::new(),
            redraw: false,
            quit_requested: false,
            help_footer: Vec::new(),
            about: String::new(),
            product_name: String::new(),
            product_version: String::new(),
            recovery: VecDeque::new(),
            recovery_active: false,
            deferred_open: Vec::new(),
            nav: Default::default(),
            mouse: None,
            column_clip: None,
            loaded: settings.clone(),
            settings,
        };
        let doc = core.new_document();
        let vid = ViewId(core.alloc());
        let view = core.new_view(vid, doc);
        core.views.insert(vid, view);
        let pane = PaneId(core.alloc());
        core.panes.insert(pane, Pane::new(vid, 24, 80));
        core.layout = Split::Leaf(pane);
        core.focus = pane;
        core
    }

    /// キーの割り当てを替える。
    pub fn set_keymap(&mut self, keymap: Keymap) {
        self.keymap = keymap;
    }

    /// 設定。
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// コマンドの登録簿。
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// コマンドの登録簿 (拡張の登録に使う)。
    pub fn registry_mut(&mut self) -> &mut Registry {
        &mut self.registry
    }

    /// キー割り当て。
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// ヘルプの末尾に添える行 (設定の場所など。ADR-0041) を決める。
    pub fn set_help_footer(&mut self, footer: Vec<Message>) {
        self.help_footer = footer;
    }

    /// 能力。
    pub fn capabilities(&self) -> Capabilities {
        self.caps
    }

    /// 前に出ているビュー。
    pub fn active_view(&self) -> ViewId {
        self.panes[&self.focus].active_view()
    }

    /// 前に出ているビューのコマンドが向く文書 (差分のビューなら比べている元の文書)。
    pub fn main_document(&self) -> DocId {
        self.main_id()
    }

    /// 前に出ている区画。
    pub fn focused_pane(&self) -> PaneId {
        self.focus
    }

    /// 分割の木。
    pub fn layout(&self) -> &Split {
        &self.layout
    }

    /// 文書を読む (試験と問い合わせ用)。
    pub fn document(&self, id: DocId) -> Option<&Document> {
        self.docs.get(&id)
    }

    /// ビューを読む。
    pub fn view_state(&self, id: ViewId) -> Option<&View> {
        self.views.get(&id)
    }

    /// 試験用: 前に出ているビューの選択を決める (本文の長さと文字の境目に収める)。
    #[doc(hidden)]
    pub fn set_selection_for_test(&mut self, sel: Selection) {
        let text = self.cur_doc().text.clone();
        let len = text.len_bytes();
        let fix = |p: usize| snap(&text, p.min(len));
        let ranges = sel
            .ranges()
            .iter()
            .map(|r| Range::new(fix(r.anchor), fix(r.head)))
            .collect();
        self.cur_view_mut().selection = Selection::new(ranges, sel.primary_index());
    }

    /// 設定の場所を知らせる (`settings.open` で使う。06 §6.5)。
    pub fn set_config_dir(&mut self, dir: PathBuf) {
        self.config_dir = Some(dir);
    }

    /// 起動したときのカレントディレクトリを知らせる (フォルダを開いていないときの
    /// `tree.toggle` で使う。05 §2.7)。
    pub fn set_working_dir(&mut self, dir: PathBuf) {
        self.working_dir = Some(dir);
    }

    /// 未保存の文書があるか (コンソールを閉じるときなど)。
    pub fn has_unsaved(&self) -> bool {
        self.docs.values().any(Document::is_modified)
    }

    /// そのファイルの文書を開いていて、保存していない変更があるか。
    pub fn has_unsaved_file(&self, path: &std::path::Path) -> bool {
        let here = |d: &Document| {
            d.path
                .as_deref()
                .is_some_and(|p| crate::paths::same(p, path))
        };
        self.docs.values().any(|d| d.is_modified() && here(d))
    }

    pub(crate) fn alloc(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub(crate) fn new_document(&mut self) -> DocId {
        let id = DocId(self.alloc());
        let doc = Document::new(
            id,
            self.settings.eol_default,
            self.settings.undo_max_entries,
            self.settings.undo_max_bytes,
        );
        self.docs.insert(id, doc);
        id
    }

    /// 今の文書の表示の設定 (言語ごとの設定を重ねたもの。06 §6.5)。
    pub(crate) fn display_options(&self) -> DisplayOptions {
        self.display_options_of(self.cur_doc())
    }

    /// 文書の表示の設定。
    pub(crate) fn display_options_of(&self, doc: &Document) -> DisplayOptions {
        let mut opts = self.settings.display_options_for(&self.doc_settings(doc));
        opts.table = doc.table.as_ref().map(|t| t.grid().clone());
        opts
    }

    /// 文書に効く設定 (既定、ユーザー、言語ごとを重ねたもの。06 §6.5)。
    pub(crate) fn doc_settings(&self, doc: &Document) -> crate::settings::DocSettings {
        let mut s = self.settings.for_language(doc.language.map(|l| l.id));
        // 字下げだけは、中身からの判定と `.editorconfig` を重ねる (04 §2.1.1、06 §6.5)
        if let Some(found) = doc.indent.filter(|_| s.detect_indent) {
            s.insert_spaces = found.spaces;
            s.indent_width = found.width.unwrap_or(s.indent_width);
        }
        if let Some(rules) = &doc.editorconfig {
            s.insert_spaces = rules.spaces.unwrap_or(s.insert_spaces);
            s.tab_width = rules.tab_width.unwrap_or(s.tab_width);
            s.indent_width = rules.size.unwrap_or(s.indent_width);
        }
        s
    }

    /// 文書のパスが決まったら、`.editorconfig` を読むジョブを出す (06 §6.5)。
    pub(crate) fn request_editorconfig(&mut self, doc: DocId) {
        if !self.settings.editorconfig {
            return;
        }
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        if d.editorconfig_for == d.path {
            return;
        }
        d.editorconfig_for = d.path.clone();
        d.editorconfig = None;
        if let Some(path) = d.path.clone() {
            self.start_job(
                doc,
                crate::jobs::JobKind::EditorConfig(path.clone()),
                JobPurpose::EditorConfig(path),
            );
        }
    }

    pub(crate) fn editorconfig_done(
        &mut self,
        doc: DocId,
        path: &std::path::Path,
        rules: crate::editorconfig::IndentRules,
    ) {
        if let Some(d) = self.docs.get_mut(&doc)
            && d.path.as_deref() == Some(path)
        {
            d.editorconfig = Some(rules);
            self.redraw = true;
        }
    }

    /// パスと1行目から文書の言語を決め直す (04 §9.1)。利用者が選んだ言語は変えない。
    pub(crate) fn detect_language(&mut self, doc: DocId) {
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        let lang = self.language_for(d, &d.text);
        self.set_language(doc, lang);
        self.request_editorconfig(doc);
    }

    /// 文書 `d` に本文 `text` を入れたときの言語。利用者が選んでいればそのまま。
    pub(crate) fn language_for(
        &self,
        d: &Document,
        text: &Text,
    ) -> Option<&'static crate::language::Language> {
        if d.language_fixed {
            return d.language;
        }
        let first = (text.len_bytes() > 0).then(|| {
            let mut end = text.line_end(0).min(256);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.slice_to_string(0..end)
        });
        crate::language::detect(d.path.as_deref(), first.as_deref())
    }

    /// 文書の言語を変える。変わったら、その文書のビューの既定 (折り返し、空白の可視化) を
    /// 言語ごとの設定に合わせる (06 §6.5)。
    pub(crate) fn set_language(
        &mut self,
        doc: DocId,
        lang: Option<&'static crate::language::Language>,
    ) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        if d.language == lang {
            return;
        }
        d.language = lang;
        let ds = self.doc_settings(&self.docs[&doc]);
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            v.wrap = ds.wrap;
            v.show_whitespace = ds.show_whitespace;
        }
        self.redraw = true;
    }

    /// 1つの入力を処理して、効果を返す。
    pub fn handle(&mut self, event: CoreEvent, env: &Env<'_>) -> Vec<CoreEffect> {
        self.redraw = false;
        if let CoreEvent::Ui(
            Event::Key(_)
            | Event::Ime(_)
            | Event::Paste { .. }
            | Event::Pointer(_)
            | Event::Select { .. }
            | Event::TreePointer { .. },
        ) = &event
        {
            self.notice_fresh = false;
        }
        match event {
            CoreEvent::Ui(e) => self.handle_ui(e, env),
            CoreEvent::Service(e) => self.handle_service(e, env),
        }
        self.after_handle();
        self.sync_theme();
        if self.redraw {
            self.out.push(CoreEffect::Ui(Effect::Redraw(Vec::new())));
        }
        std::mem::take(&mut self.out)
    }

    /// 見えている範囲の表示モデル。
    pub fn view(&self, request: &ViewRequest, env: &Env<'_>) -> ViewModel {
        crate::render::view_model(self, request, env)
    }

    /// 画面全体の構成。
    pub fn shell(&self) -> evo_ui::ShellModel {
        crate::render::shell_model(self)
    }

    /// 計測 ([`LayoutQuery`]) を取り替えた後に呼ぶ (05 §2.2)。前の幅で覚えたものを捨てる。
    pub fn layout_changed(&mut self, env: &Env<'_>) {
        for d in self.docs.values() {
            d.forget_cols();
        }
        for v in self.views.values_mut() {
            v.sticky_col = None;
            v.scroll_col = 0;
        }
        let tables: Vec<_> = self
            .docs
            .iter()
            .filter_map(|(id, d)| Some((*id, d.table.as_ref()?.delimiter())))
            .collect();
        for (id, delimiter) in tables {
            self.table_start(id, delimiter, env);
        }
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// ビューの本文の一部 (05 §2.19)。
    pub fn text(&self, view: ViewId, range: std::ops::Range<usize>) -> Option<evo_ui::TextSlice> {
        let doc = self.docs.get(&self.views.get(&view)?.doc)?;
        let t = &doc.text;
        let len = t.len_bytes();
        // 文字の途中なら、範囲を縮める
        let mut start = range.start.min(len);
        while !t.is_char_boundary(start) {
            start += 1;
        }
        let mut end = range
            .end
            .min(len)
            .min(start + evo_ui::TEXT_LIMIT)
            .max(start);
        while !t.is_char_boundary(end) {
            end -= 1;
        }
        Some(evo_ui::TextSlice {
            version: doc.version,
            len,
            range: start..end,
            text: t.slice_to_string(start..end),
        })
    }

    pub(crate) fn emit_ui(&mut self, e: Effect) {
        if let Effect::Clipboard(evo_ui::ClipboardRequest::Write(s)) = &e
            && self.macro_copied(s)
        {
            return;
        }
        self.out.push(CoreEffect::Ui(e));
    }

    pub(crate) fn emit(&mut self, e: ServiceEffect) {
        self.out.push(CoreEffect::Service(e));
    }

    /// 利用者に知らせる (ステータスにも出す)。利用者の入力をはさまずに重なったら、重いほうを
    /// 画面に残す (05 §2.12)。
    pub(crate) fn notify(&mut self, notice: Notice) {
        if self.macro_heard(&notice) {
            return;
        }
        if self.notices.back() != Some(&notice) {
            self.notices.push_back(notice.clone());
            if self.notices.len() > NOTICES_MAX {
                self.notices.pop_front();
            }
        }
        match &self.notice {
            Some(cur) if self.notice_fresh && *cur == notice => {}
            Some(cur) if self.notice_fresh && cur.severity > notice.severity => {
                self.notice_hidden += 1;
            }
            Some(cur) if self.notice_fresh => {
                // 次の知らせに進んだだけの案内は、隠れた数に入れない
                if cur.severity > evo_ui::Severity::Info {
                    self.notice_hidden += 1;
                }
                self.notice = Some(notice.clone());
            }
            _ => {
                self.notice_hidden = 0;
                self.notice = Some(notice.clone());
            }
        }
        self.notice_fresh = true;
        self.emit_ui(Effect::Notice(notice));
        self.redraw = true;
    }

    pub(crate) fn info(&mut self, id: &str) {
        self.notify(Notice::info(Message::new(id)));
    }

    pub(crate) fn warn(&mut self, m: Message) {
        self.notify(Notice::warning(m));
    }

    pub(crate) fn start_job(&mut self, doc: DocId, kind: JobKind, purpose: JobPurpose) -> JobId {
        let id = JobId(self.alloc());
        let version = self.docs.get(&doc).map_or(0, |d| d.version);
        self.jobs.insert(id, purpose);
        self.emit(ServiceEffect::Job(JobRequest {
            id,
            doc,
            version,
            kind,
        }));
        id
    }

    pub(crate) fn cancel_job(&mut self, id: JobId) {
        if self.jobs.remove(&id).is_some() {
            self.emit(ServiceEffect::CancelJob(id));
        }
    }

    pub(crate) fn set_timer(&mut self, purpose: TimerPurpose, at: Instant) {
        // 同じ目的のタイマーは1つにする
        self.timers.retain(|_, p| *p != purpose);
        let id = TimerId(self.alloc());
        self.timers.insert(id, purpose);
        self.emit(ServiceEffect::Timer { id, at });
    }

    /// 今のフォーカスの文脈 (05 §2.3)。
    pub(crate) fn context(&self) -> Context {
        if !self.confirms.is_empty() {
            Context::Confirm
        } else if self.menu.is_some() || self.help.is_some() {
            Context::Menu
        } else if self.palette.is_some() {
            Context::Palette
        } else if self.input.is_some() {
            Context::Input
        } else if self.tree_focused() {
            Context::Tree
        } else {
            Context::Editor
        }
    }

    pub(crate) fn cur_view(&self) -> &View {
        &self.views[&self.active_view()]
    }

    pub(crate) fn cur_view_mut(&mut self) -> &mut View {
        let id = self.active_view();
        self.views.get_mut(&id).expect("ビューがある")
    }

    pub(crate) fn cur_doc(&self) -> &Document {
        &self.docs[&self.cur_view().doc]
    }

    /// 前に出ている区画。
    pub(crate) fn pane(&self) -> &Pane {
        &self.panes[&self.focus]
    }

    /// ビューを持つ区画。
    pub(crate) fn pane_of(&self, view: ViewId) -> Option<&Pane> {
        self.panes.values().find(|p| p.tabs.contains(&view))
    }

    pub(crate) fn pane_mut(&mut self) -> &mut Pane {
        self.panes.get_mut(&self.focus).expect("区画がある")
    }

    /// 処理の対象の文書。`target` があればそれ、なければ前に出ているビューのコマンドが向く文書。
    pub(crate) fn main_id(&self) -> DocId {
        self.target.unwrap_or_else(|| {
            let v = self.cur_view();
            v.source.unwrap_or(v.doc)
        })
    }

    pub(crate) fn main(&self) -> &Document {
        &self.docs[&self.main_id()]
    }

    pub(crate) fn main_mut(&mut self) -> &mut Document {
        let id = self.main_id();
        self.docs.get_mut(&id).expect("文書がある")
    }

    /// 表示している文書 (検索の対象)。`target` があればそれ、なければ前に出ているビューの文書。
    pub(crate) fn shown_id(&self) -> DocId {
        self.target.unwrap_or_else(|| self.cur_view().doc)
    }

    pub(crate) fn shown_mut(&mut self) -> &mut Document {
        let id = self.shown_id();
        self.docs.get_mut(&id).expect("文書がある")
    }

    /// 文書を表示するビューのどれかが検索の一致を見せているか。
    pub(crate) fn highlighting(&self, doc: DocId) -> bool {
        self.views
            .values()
            .any(|v| v.doc == doc && v.search_highlight)
    }

    /// 処理の対象の文書の選択。前に出ているビューが表示していればその選択、なければ文書を表示するほかのビューの選択。
    pub(crate) fn main_selection(&self) -> Selection {
        let main = self.main_id();
        if self.cur_view().doc == main {
            return self.cur_view().selection.clone();
        }
        self.views
            .values()
            .find(|v| v.doc == main)
            .map_or_default(|v| v.selection.clone())
    }

    /// 前に出ているビューが処理の対象の文書を表示しているか。
    pub(crate) fn cur_view_is_main(&self) -> bool {
        self.cur_view().doc == self.main_id()
    }

    /// `doc` を処理の対象にして `f` を呼ぶ (ジョブの結果、確認、入力欄の続き)。
    pub(crate) fn with_doc<R>(&mut self, doc: DocId, f: impl FnOnce(&mut Self) -> R) -> R {
        let prev = self.target.replace(doc);
        let r = f(self);
        self.target = prev;
        r
    }

    /// キーを解決する文脈を、優先の順に返す (05 §3.5、ADR-0072)。文脈を足すときはここだけを直す。
    fn key_contexts(&self, ctx: Context, k: &evo_ui::KeyEvent) -> Vec<Context> {
        let mut out = Vec::with_capacity(4);
        match ctx {
            Context::Editor => {
                // 補完の一覧とホバー (v0.5。05 §2.9)
                // 選んでいる候補が打った文字と同じなら、Enter は改行にする (ADR-0093)
                let plain_enter = k.code == evo_ui::KeyCode::Enter
                    && self.popup_context() == Some(Context::Completion)
                    && self.lsp_completion_is_typed();
                if !plain_enter {
                    out.extend(self.popup_context());
                }
                // スニペットの埋める所 (05 §2.17)
                out.extend(self.in_snippet().then_some(Context::Snippet));
                // 文書の役目ごとの文脈 (差分、一覧、コミットのメッセージ)
                out.extend(self.role_context());
                // 競合の印がある文書 (v0.6。05 §2.8.1)
                out.extend(self.conflict_context());
                // 表の表示の間 (v0.6.15。04 §2.5)
                out.extend(self.in_table().then_some(Context::Table));
                // どの一覧にも共通のキー (05 §3.6)
                if self.in_list() {
                    out.push(Context::List);
                }
                out.push(Context::Editor);
            }
            Context::Tree => {
                out.push(Context::Tree);
                // ツリーでは、割り当てのない Ctrl、Alt、ファンクションキーを editor で解決する
                if k.mods.ctrl || k.mods.alt || matches!(k.code, evo_ui::KeyCode::F(_)) {
                    out.push(Context::Editor);
                }
            }
            other => out.push(other),
        }
        out
    }

    fn handle_ui(&mut self, e: Event, env: &Env<'_>) {
        if !self.macro_event(&e, env) {
            return;
        }
        match e {
            Event::Key(mut k) => {
                let ctx = self.context();
                // 変更の一覧とフォルダの一覧では、日本語入力がオンのときの全角の空白も Space と
                // 同じにする (05 §2.8)
                if k.code == evo_ui::KeyCode::Char('\u{3000}')
                    && ctx == Context::Editor
                    && self.space_list()
                {
                    k.code = evo_ui::KeyCode::Char(' ');
                }
                // 一覧のタブ (読み取り専用) の文字のキー (ADR-0077)
                let list = (ctx == Context::Editor)
                    .then(|| self.list_context())
                    .flatten();
                // rebase の予定の一覧では、Caps Lock の大文字も小文字のキーと同じにする (ADR-0083)
                if ctx == Context::Editor
                    && self.role_context() == Some(Context::RebaseTodo)
                    && !k.mods.ctrl
                    && !k.mods.alt
                    && let evo_ui::KeyCode::Char(c) = k.code
                {
                    let h = if ('\u{ff21}'..='\u{ff5a}').contains(&c) {
                        char::from_u32(c as u32 - 0xfee0).unwrap_or(c)
                    } else {
                        c
                    };
                    if h.is_ascii_alphabetic() {
                        k.code = evo_ui::KeyCode::Char(h.to_ascii_lowercase());
                        k.mods.shift = false;
                    }
                }
                if ctx == Context::Editor
                    && self.in_list()
                    && let evo_ui::KeyCode::Char(c) = k.code
                    && ('\u{ff01}'..='\u{ff5e}').contains(&c)
                {
                    // 全角の英数字と記号 (日本語入力の全角英数) も半角と同じにする
                    if let Some(h) = char::from_u32(c as u32 - 0xfee0) {
                        k.code = evo_ui::KeyCode::Char(h);
                    }
                }
                // メニューの見出しの頭文字: 全角の英字と、Caps Lock の大文字も同じにする (ADR-0078)
                if ctx == Context::Menu
                    && !k.mods.ctrl
                    && !k.mods.alt
                    && let evo_ui::KeyCode::Char(c) = k.code
                {
                    let h = if ('\u{ff21}'..='\u{ff5a}').contains(&c) {
                        char::from_u32(c as u32 - 0xfee0).unwrap_or(c)
                    } else {
                        c
                    };
                    if h.is_ascii_alphabetic() {
                        k.code = evo_ui::KeyCode::Char(h.to_ascii_lowercase());
                        k.mods.shift = false;
                    }
                }
                let chord = KeyChord::from_event(&k);
                // 前置きのキーの後 (ADR-0078)
                if let Some(first) = self.key_prefix.take() {
                    self.redraw = true;
                    self.key_after_prefix(ctx, first, k, env);
                    return;
                }
                let contexts = self.key_contexts(ctx, &k);
                if contexts.iter().any(|c| self.keymap.is_prefix(*c, &chord)) {
                    self.key_prefix = Some(chord);
                    self.redraw = true;
                    return;
                }
                let mut bound = contexts
                    .iter()
                    .find_map(|c| self.keymap.resolve(*c, &chord).cloned());
                if bound.is_none()
                    && let Some(list) = list
                    && chord.mods.shift
                    && !chord.mods.ctrl
                    && !chord.mods.alt
                    && matches!(chord.code, evo_ui::KeyCode::Char(c) if c.is_ascii_alphabetic())
                {
                    // Caps Lock で大文字になった文字も、割り当てがなければ小文字のキーとして扱う
                    let mut lower = chord;
                    lower.mods.shift = false;
                    bound = self.keymap.resolve(list, &lower).cloned();
                }
                if let Some(b) = bound {
                    let req = CommandRequest::user(b.command, Invoker::Key).with_args(b.args);
                    self.command(req, env);
                } else if ctx == Context::Tree {
                    // ツリーでは文字を入れず、頭の文字で飛ぶ (v0.6.5)
                    if let evo_ui::KeyCode::Char(c) = k.code
                        && !k.mods.ctrl
                        && !k.mods.alt
                        && !c.is_control()
                    {
                        self.tree_type(&c.to_string(), env.now);
                    }
                } else if let evo_ui::KeyCode::Char(c) = k.code {
                    if !k.mods.ctrl && !k.mods.alt {
                        self.type_char(c, env);
                    } else if k.mods.ctrl && k.mods.alt && ctx != Context::Editor {
                        // AltGr で入る文字 (Ctrl+Alt と同じに見える)
                        self.type_char(c, env);
                    } else if k.mods.ctrl && k.mods.alt && self.cur_doc().is_editable() {
                        self.macro_inserted(&c.to_string());
                        self.insert_typed(&c.to_string(), env);
                    }
                }
            }
            Event::Ime(_) if self.key_prefix.is_some() => {
                // 前置きの後の文字が日本語入力に取られた (ADR-0078)
                self.key_prefix = None;
                self.redraw = true;
                self.info("notice-key-prefix-ime");
            }
            Event::Pointer(_)
            | Event::FieldPointer { .. }
            | Event::Select { .. }
            | Event::Paste { .. }
                if self.key_prefix.is_some() =>
            {
                self.key_prefix = None;
                self.redraw = true;
            }
            Event::Ime(evo_ui::ImeEvent::Commit { text }) if self.context() == Context::Tree => {
                self.tree_type(&text, env.now);
            }
            Event::Paste {
                text,
                source: PasteSource::Bracketed,
            } if self.context() == Context::Tree => self.tree_pasted(&text),
            Event::Ime(_) if self.context() == Context::Tree => {}
            Event::Ime(ime) => self.handle_ime(ime, env),
            Event::Paste { text, source } => self.paste(text, source, env),
            Event::Pointer(p) => {
                self.tree_unfocus();
                self.macro_pointer(p.kind);
                self.pointer(p, env);
            }
            Event::FieldPointer {
                kind,
                field,
                pos,
                mods,
            } => {
                self.macro_pointer(kind);
                self.field_pointer(kind, field, pos, mods.shift, env);
            }
            Event::Select { view, anchor, head } => self.select_in(view, anchor, head, env),
            Event::TreeResize { rows } => self.tree_resize(rows),
            Event::TreePointer {
                kind,
                button,
                row,
                on_marker,
            } => self.tree_pointer(kind, button, row, on_marker, env),
            Event::TreeScroll { lines } => self.tree_scroll(lines),
            Event::Scroll { view, amount } => self.scroll(view, amount, env),
            Event::Resize { pane, rows, width } => {
                let id = pane.unwrap_or(self.focus);
                let Some(p) = self.panes.get_mut(&id) else {
                    return;
                };
                p.rows = rows.max(1);
                p.width = width.max(1);
                self.ensure_visible(env);
                self.redraw = true;
            }
            Event::Focus(true) => self.check_all_external(),
            Event::Focus(false) => {}
            Event::Command(req) => self.command(req, env),
            Event::CapabilitiesChanged(c) => {
                self.caps = c;
                self.redraw = true;
            }
            _ => {}
        }
    }

    /// 前置きのキーに続けて押したキーを解決する (ADR-0078)。
    fn key_after_prefix(
        &mut self,
        ctx: Context,
        first: KeyChord,
        mut k: evo_ui::KeyEvent,
        env: &Env<'_>,
    ) {
        if k.code == evo_ui::KeyCode::Esc && k.mods == evo_ui::Modifiers::NONE {
            return;
        }
        // 全角の英数字 (日本語入力の全角英数) は半角と同じにする
        if let evo_ui::KeyCode::Char(c) = k.code
            && ('\u{ff01}'..='\u{ff5e}').contains(&c)
            && let Some(h) = char::from_u32(c as u32 - 0xfee0)
        {
            k.code = evo_ui::KeyCode::Char(h);
        }
        // 日本語入力で確定した文字は、普通の文字のキーとして届く (ADR-0078)
        if let evo_ui::KeyCode::Char(c) = k.code
            && !c.is_ascii()
            && !k.mods.ctrl
            && !k.mods.alt
        {
            self.info("notice-key-prefix-ime");
            return;
        }
        let contexts = self.key_contexts(ctx, &evo_ui::KeyEvent::new(first.code, first.mods));
        let second = KeyChord::from_event(&k);
        let mut tries = vec![second];
        // Ctrl を押したままでもよい (Ctrl+K Ctrl+G は Ctrl+K G)
        if second.mods.ctrl {
            let mut t = second;
            t.mods.ctrl = false;
            tries.push(t);
        }
        // Caps Lock で大文字になった文字は、割り当てがなければ小文字のキーとして扱う
        for t in tries.clone() {
            if t.mods.shift
                && !t.mods.alt
                && matches!(t.code, evo_ui::KeyCode::Char(c) if c.is_ascii_alphabetic())
            {
                let mut l = t;
                l.mods.shift = false;
                tries.push(l);
            }
        }
        let bound = tries.iter().find_map(|t| {
            contexts
                .iter()
                .find_map(|c| self.keymap.resolve_seq(*c, &first, t).cloned())
        });
        match bound {
            Some(b) => {
                let req = CommandRequest::user(b.command, Invoker::Key).with_args(b.args);
                self.command(req, env);
            }
            None => {
                let seq = crate::keys::KeySeq {
                    first,
                    second: Some(second),
                };
                self.notify(Notice::info(
                    Message::new("notice-key-unbound").arg("key", seq.to_string()),
                ));
            }
        }
    }

    pub(crate) fn type_char(&mut self, c: char, env: &Env<'_>) {
        self.macro_typed(c);
        match self.context() {
            Context::Input => self.input_insert(&c.to_string(), env),
            Context::Palette => self.palette_insert(&c.to_string()),
            Context::Confirm => self.confirm_hotkey(c, env),
            // メニューの頭文字は割り当て (`menu` の文脈) で解決するので、ここには来ない
            Context::Menu | Context::Tree => {}
            // 編集の区画 (`context` は、その中の細かい文脈までは返さない)
            _ => {
                if self.cur_view().source.is_some() {
                    // 差分のビュー: 元の文書へ写して入れる (05 §2.6)
                    let s = c.to_string();
                    self.diff_edit(env, false, |c| c.insert_typed(&s, env));
                } else if self.cur_doc().is_editable() {
                    // 表のセルの値として直して入れるときは、組にしない (04 §2.5)
                    let mut buf = [0u8; 4];
                    let care = self.table_needs_care(c.encode_utf8(&mut buf));
                    if care || !self.auto_close_typed(c, env) {
                        self.insert_typed(&c.to_string(), env);
                    }
                    if !self.macros.active() {
                        self.lsp_typed(c);
                        self.signature_typed(c);
                    }
                } else if self.list_context().is_some() {
                    self.list_key_notice(c);
                } else {
                    self.read_only_notice();
                }
            }
        }
    }

    pub(crate) fn handle_ime(&mut self, ime: ImeEvent, env: &Env<'_>) {
        if let ImeEvent::Commit { text } = &ime {
            self.macro_committed(text);
        }
        match ime {
            ImeEvent::Preedit {
                text,
                cursor,
                target,
            } => self.set_preedit(&text, cursor, target),
            ImeEvent::Commit { text } => {
                self.preedit = None;
                if matches!(text.as_str(), " " | "\u{3000}")
                    && self.context() == Context::Editor
                    && self.space_list()
                {
                    // 変更の一覧で、日本語入力が確定した空白は Space と同じにする (05 §2.8)
                    let k = evo_ui::KeyEvent::new(
                        evo_ui::KeyCode::Char(' '),
                        evo_ui::Modifiers::default(),
                    );
                    self.handle_ui(Event::Key(k), env);
                    self.redraw = true;
                    return;
                }
                match self.context() {
                    Context::Editor if self.cur_view().source.is_some() => {
                        self.diff_edit(env, false, |c| {
                            let text = c.main().eol.normalize(&text);
                            c.replace_selection(&text, GroupKind::Other, Origin::User, env);
                        });
                    }
                    Context::Editor if self.cur_doc().is_editable() => {
                        // IME の確定は1回分 (04 §3)
                        let text = self.main().eol.normalize(&text);
                        self.replace_selection(&text, GroupKind::Other, Origin::User, env);
                    }
                    Context::Input => self.input_insert(&text, env),
                    Context::Palette => self.palette_insert(&text),
                    Context::Editor if self.list_context().is_some() => {
                        // 一覧で日本語入力が確定した1文字 (全角の英字など) はキーと同じに扱う
                        let mut cs = text.chars();
                        match (cs.next(), cs.next()) {
                            (Some(c), None) => {
                                let k = evo_ui::KeyEvent::new(
                                    evo_ui::KeyCode::Char(c),
                                    evo_ui::Modifiers::default(),
                                );
                                self.handle_ui(Event::Key(k), env);
                            }
                            _ => self.info("notice-git-list-ime"),
                        }
                    }
                    _ => {}
                }
                self.redraw = true;
            }
            ImeEvent::Cancel => {
                self.preedit = None;
                self.redraw = true;
            }
            _ => {}
        }
    }

    pub(crate) fn paste(&mut self, text: String, source: PasteSource, env: &Env<'_>) {
        self.macro_pasted(&text, source);
        if source == PasteSource::Clipboard && std::mem::take(&mut self.clipboard_diff) {
            self.start_diff_clipboard(text);
            return;
        }
        match self.context() {
            Context::Editor if self.cur_view().source.is_some() => {
                self.diff_edit(env, false, |c| {
                    let text = c.main().eol.normalize(&text);
                    c.replace_selection(&text, GroupKind::Other, Origin::User, env);
                });
            }
            Context::Editor => {
                if !self.cur_doc().is_editable() {
                    self.read_only_notice();
                    return;
                }
                // 改行は文書の改行に合わせる (ADR-0022 の補足)。貼り付けは1回分
                let text = self.main().eol.normalize_owned(text);
                self.paste_text(text, env);
            }
            Context::Input => {
                let one_line = self.input.as_ref().is_some_and(|i| !i.allows_newline());
                let text = if one_line {
                    text.lines().next().unwrap_or("").to_string()
                } else {
                    text
                };
                self.input_insert(&text, env);
            }
            Context::Palette => self.palette_insert(&text),
            _ => {}
        }
    }

    fn scroll(&mut self, view: ViewId, amount: ScrollAmount, env: &Env<'_>) {
        if self.help.is_some() {
            if let (Some(h), ScrollAmount::Lines(n)) = (self.help.as_mut(), amount) {
                h.scroll = (h.scroll as i64 + n as i64).max(0) as u32;
            }
            let last = self.help_last_row();
            if let Some(h) = self.help.as_mut() {
                h.scroll = h.scroll.min(last);
            }
            self.redraw = true;
            return;
        }
        // パレットを開いている間は、候補の選択を送る (05 §2.12)
        if self.palette.is_some() {
            if let ScrollAmount::Lines(n) = amount {
                self.palette_scroll(n);
            }
            return;
        }
        if self.menu.is_some() {
            return;
        }
        // 区画に出ているビューなら、前に出ていなくても動かす (ポインタの下の区画)
        let view = if view == ViewId(0) {
            self.active_view()
        } else {
            view
        };
        if self.pane_of(view).is_none() {
            return;
        }
        let Some(v) = self.views.get(&view) else {
            return;
        };
        if self.wrap_options(v).is_some() {
            match amount {
                ScrollAmount::Lines(n) => self.scroll_rows(view, i64::from(n), env),
                ScrollAmount::ToLine(n) => {
                    let last = self
                        .docs
                        .get(&v.doc)
                        .map_or(0, |d| d.text.len_lines().saturating_sub(1));
                    let line = self.hidden(v).line_at(n as usize).min(last);
                    if let Some(v) = self.views.get_mut(&view) {
                        v.scroll_line = line;
                        v.scroll_off = 0;
                    }
                }
                _ => {}
            }
            self.redraw = true;
            return;
        }
        let lines = self.docs.get(&v.doc).map_or(1, |d| d.text.len_lines());
        let hidden = self.hidden(v);
        let Some(v) = self.views.get_mut(&view) else {
            return;
        };
        match amount {
            ScrollAmount::Lines(n) => {
                v.scroll_line = hidden.step(v.scroll_line, n as isize, lines).0;
            }
            ScrollAmount::ToLine(n) => {
                v.scroll_line = hidden.line_at(n as usize).min(lines.saturating_sub(1));
            }
            ScrollAmount::Columns(n) => {
                v.scroll_col = (v.scroll_col as i64 + n as i64).max(0) as u32;
            }
            _ => {}
        }
        self.redraw = true;
    }

    /// 名前空間をまとめて受ける関数に、このコマンドの行がない。登録簿に足して受け手を書き忘れた
    /// ときだけ来る (試験 `every_builtin_command_is_handled` で見つける)。
    pub(crate) fn no_handler(&mut self, id: &str) {
        self.warn(Message::new("notice-unknown-command").arg("id", crate::sanitize::sanitize(id)));
    }

    /// コマンドを実行する (05 §3.1)。キー、メニュー、外部からの操作は、すべてここを通る。
    pub(crate) fn command(&mut self, req: CommandRequest, env: &Env<'_>) {
        let id = req.id.as_str();
        if self.registry.get(id).is_none() {
            self.warn(
                Message::new("notice-unknown-command").arg("id", crate::sanitize::sanitize(id)),
            );
            return;
        }
        // メニューやヘルプから選んだコマンドは、閉じてから実行する
        if !id.starts_with("menu.") && self.context() == Context::Menu && id != "help.show" {
            self.menu = None;
            self.help = None;
        }
        self.redraw = true;
        if !self.macro_command(&req) {
            return;
        }
        self.command_now(&req, env);
        self.macro_ran(id);
    }

    fn command_now(&mut self, req: &CommandRequest, env: &Env<'_>) {
        let id = req.id.as_str();
        match crate::dispatch::handler(id) {
            Some(h) if self.cur_view().source.is_some() && self.is_edit_command(id) => {
                // 差分のビューの中の編集: 元の文書へ写して実行する (05 §2.6、v0.4)
                let rebuild = matches!(id, "edit.undo" | "edit.redo");
                self.diff_edit(env, rebuild, |c| {
                    if !c.command_enabled(id) && req.invoker != Invoker::Key {
                        c.notice_info(Message::new("notice-command-disabled"));
                        return;
                    }
                    h(c, req, env);
                });
            }
            Some(h) => {
                let enabled = self.command_enabled(id);
                // Git のリポジトリがないときは、理由 (git がない、信頼していない) を Git の
                // コマンドの側で知らせる (v0.5。05 §2.8)
                // 進行中の操作がないときの続ける、やめる、飛ばすも、わけを知らせる (ADR-0077)
                let git_reason = id.starts_with("git.")
                    && (self.git.repo.is_none()
                        || matches!(id, "git.continue" | "git.abort" | "git.skip"));
                // 画面のない環境の OS 連携も、わけを知らせる (v0.6.5)
                let os_reason = matches!(id, "tree.reveal_in_os" | "tree.open_with_default");
                if !enabled && req.invoker != Invoker::Key && !git_reason && !os_reason {
                    // メニュー、パレット、外部からは、条件を満たさないコマンドを実行しない。
                    // キーからは、コマンドの中の確かめ (読み取り専用の知らせなど) に任せる
                    self.notice_info(Message::new("notice-command-disabled"));
                    return;
                }
                h(self, req, env);
            }
            // フロントエンドが登録した操作は、フロントエンドが行う (05 §2.22)
            None if self.registry.get(id).is_some() => self.emit_ui(Effect::Command(id.to_owned())),
            None => {
                self.warn(
                    Message::new("notice-unknown-command").arg("id", crate::sanitize::sanitize(id)),
                );
            }
        }
    }

    /// Space で操作する一覧か (変更、sparse checkout のフォルダ、文字の点検)。
    fn space_list(&self) -> bool {
        matches!(
            self.role_context(),
            Some(Context::Changes | Context::Sparse | Context::CharCheck)
        )
    }

    /// 一覧で使わない文字を押した (日本語入力がオンのことが多い。v0.6.4)。
    fn list_key_notice(&mut self, c: char) {
        if c.is_ascii_graphic() {
            self.notify(Notice::info(
                Message::new("notice-git-list-key").arg("key", c.to_ascii_uppercase().to_string()),
            ));
        } else {
            self.info("notice-git-list-ime");
        }
    }

    pub(crate) fn read_only_notice(&mut self) {
        let doc = self.cur_doc();
        let m = if doc.is_loading() {
            Message::new("notice-loading-readonly")
        } else if let Some(r) = &doc.read_only {
            Message::new("notice-readonly").arg("reason", r.message())
        } else {
            return;
        };
        self.notify(Notice::info(m));
    }

    // ---- 編集の土台 ----

    /// 変更を当て、履歴に入れる。`sel_after` は変更の後の選択。
    pub(crate) fn apply_change(
        &mut self,
        cs: ChangeSet,
        sel_after: Selection,
        kind: GroupKind,
        env: &Env<'_>,
    ) {
        if cs.is_identity() {
            return;
        }
        let sel_before = self.main_selection();
        let doc_id = self.main_id();
        let doc = self.docs.get_mut(&doc_id).expect("文書がある");
        let protected = doc.saved_state;
        doc.history.record(
            cs.clone(),
            sel_before,
            sel_after.clone(),
            kind,
            env.now,
            protected,
        );
        doc.apply(&cs);
        doc.last_edit = Some(env.now);
        self.after_change(&cs, sel_after, env);
    }

    /// 本文が変わった後の共通の処理 (選択、検索の一致、スワップの時機)。
    pub(crate) fn after_change(&mut self, cs: &ChangeSet, sel_after: Selection, env: &Env<'_>) {
        let len = self.main().text.len_bytes();
        let main = self.main_id();
        let text = self.main().text.clone();
        let version = self.main().version;
        for v in self.views.values_mut() {
            if v.doc == main {
                v.selection = v.selection.map(cs).clamp(len);
                crate::autoclose::map_closers(&mut v.closers, cs, &text);
                v.folds.map(cs, &text, version);
            }
        }
        if self.cur_view_is_main() {
            self.cur_view_mut().selection = sel_after.clamp(len);
            self.cur_view_mut().sticky_col = None;
        }
        self.on_doc_changed(main, cs, env);
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// すべての選択を同じ文字列で置き換える (入力、貼り付け、IME の確定)。
    pub(crate) fn replace_selection(
        &mut self,
        s: &str,
        kind: GroupKind,
        origin: Origin,
        env: &Env<'_>,
    ) {
        let n = self.cur_view().selection.ranges().len();
        self.replace_each(&vec![s; n], kind, origin, env);
    }

    /// 選択をそれぞれの文字列で置き換える (`texts` は選択の数だけ。複数カーソルの貼り付け)。
    /// 新しいカーソルは各挿入の後ろに置く。
    pub(crate) fn replace_each(
        &mut self,
        texts: &[&str],
        kind: GroupKind,
        origin: Origin,
        env: &Env<'_>,
    ) {
        if self.refuse_huge(texts) {
            return;
        }
        if !self.table_replace(texts, kind, origin, env) {
            let texts = texts.iter().map(|s| (*s).to_owned()).collect();
            self.replace_raw(texts, kind, origin, env);
        }
    }

    /// カーソルの数だけ増えて大きくなりすぎる入力を断る。小さな貼り付けでも、カーソルが多いと
    /// メモリを使い切るおそれがあるため (04 §2.2)。カーソルが1つのときは断らない。
    fn refuse_huge(&mut self, texts: &[&str]) -> bool {
        let huge = texts.len() > 1 && texts.iter().map(|s| s.len()).sum::<usize>() > MAX_SPREAD;
        if huge {
            self.warn(
                Message::new("notice-paste-too-big")
                    .arg("cursors", texts.len())
                    .arg("limit", MAX_SPREAD >> 20),
            );
        }
        huge
    }

    /// 選択をそのまま置き換える (表の間でも、セルの値として扱わない)。
    fn replace_raw(&mut self, texts: Vec<String>, kind: GroupKind, origin: Origin, env: &Env<'_>) {
        let sel = self.cur_view().selection.clone();
        let text = &self.main().text;
        let mut delta: isize = 0;
        let mut ranges = Vec::new();
        for (r, s) in sel.ranges().iter().zip(&texts) {
            let start = (r.start() as isize + delta) as usize;
            ranges.push(Range::point(start + s.len()));
            delta += s.len() as isize - (r.end() - r.start()) as isize;
        }
        let edits = sel.ranges().iter().zip(texts);
        let edits = edits.map(|(r, s)| Edit::new(r.start()..r.end(), s));
        let cs = ChangeSet::from_edits(text, origin, edits);
        let after = Selection::new(ranges, sel.primary_index());
        self.apply_change(cs, after, kind, env);
    }

    /// 貼り付け。行の数とカーソルの数が同じなら1行ずつ配る (04 §2.2)。
    pub(crate) fn paste_text(&mut self, text: String, env: &Env<'_>) {
        if self.column_paste(&text, env) {
            return;
        }
        let n = self.cur_view().selection.ranges().len();
        let rows = self.table_pastes_rows(&text);
        if n == 1 && (rows || !self.in_table()) {
            // 大きな貼り付けの写しを増やさないよう、そのまま変更へ渡す (ADR-0114)
            self.replace_raw(vec![text], GroupKind::Other, Origin::User, env);
            return;
        }
        if rows {
            if !self.refuse_huge(&vec![&*text; n]) {
                self.replace_raw(vec![text; n], GroupKind::Other, Origin::User, env);
            }
            return;
        }
        if n > 1 {
            let eol = self.main().eol.as_str();
            let body = text.trim_suffix(eol);
            let lines: Vec<&str> = body.split(eol).collect();
            if lines.len() == n {
                self.replace_each(&lines, GroupKind::Other, Origin::User, env);
                return;
            }
        }
        self.replace_selection(&text, GroupKind::Other, Origin::User, env);
    }

    pub(crate) fn insert_typed(&mut self, s: &str, env: &Env<'_>) {
        // 空白や改行の入力はまとまりを切る (04 §3)
        let ws = s.chars().all(char::is_whitespace);
        if ws {
            self.main_mut().history.seal();
        }
        self.replace_selection(s, GroupKind::Typing, Origin::User, env);
        if ws {
            self.main_mut().history.seal();
        }
    }

    /// 主カーソルが見えるようにスクロールする。
    pub(crate) fn ensure_visible(&mut self, env: &Env<'_>) {
        if self.target.is_some() && !self.cur_view_is_main() {
            // 後ろのタブの文書の処理では、前のビューを動かさない
            return;
        }
        // 検索や移動で折りたたみの中に入ったら開く (04 §2.4)
        self.reveal_cursors(self.active_view());
        let rows = self.pane().rows as usize;
        let width = self.pane().width;
        if let Some(wo) = self.wrap_options(self.cur_view()) {
            self.ensure_visible_wrapped(&wo, rows.max(1), env);
            return;
        }
        let side_by_side = self.side_by_side();
        let width = if side_by_side {
            // 左右並びは、区画の幅を2つの列で分ける
            let space = env.layout.measure().space();
            (width / space / 2).saturating_sub(1).max(1) * space
        } else {
            width
        };
        let opts = self.display_options();
        let text = self.cur_doc().text.clone();
        let head = self
            .cur_view()
            .selection
            .primary()
            .head
            .min(text.len_bytes());
        let line = text.line_of(head);
        let col = self
            .cur_doc()
            .cols(&opts)
            .column_at(
                &evo_text::Reader::new(&text),
                head,
                &opts,
                env.layout.measure(),
            )
            .col;
        if side_by_side {
            self.ensure_visible_rows(rows.max(1));
        }
        let hidden = self.hidden(self.cur_view());
        let pinned = self.table_pinned(self.cur_view());
        let v = self.cur_view_mut();
        if !side_by_side {
            let top = hidden.shown(v.scroll_line);
            let (at, first) = (hidden.index_of(line), hidden.index_of(top));
            v.scroll_line = if pinned && line <= top {
                // 一番上の1行は、残した見出しの行に隠れる (05 §2.15)
                hidden.line_at(at.saturating_sub(1))
            } else if line < top {
                line
            } else if at >= first + rows {
                hidden.line_at(at + 1 - rows)
            } else {
                top
            };
        }
        let space = env.layout.measure().space();
        let margin = (width / space / 8).min(8) * space;
        if col < v.scroll_col {
            v.scroll_col = col.saturating_sub(margin);
        } else if col + space > v.scroll_col + width {
            v.scroll_col = (col + space + margin).saturating_sub(width);
        }
    }

    // ---- スワップの時機 (04 §6) ----

    pub(crate) fn schedule_swap(&mut self, env: &Env<'_>) {
        let doc = self.main();
        if !self.swap_allowed(doc) {
            return;
        }
        let delay = self.swap_delay(doc);
        let id = doc.id;
        self.set_timer(TimerPurpose::Swap(id), env.now + delay);
    }

    pub(crate) fn swap_delay(&self, doc: &Document) -> Duration {
        let base = Duration::from_millis(self.settings.swap_delay_ms);
        if doc.text.len_bytes() > crate::LARGE_FILE_BYTES {
            base.max(Duration::from_secs(self.settings.swap_large_interval_s))
        } else {
            base
        }
    }

    pub(crate) fn swap_allowed(&self, doc: &Document) -> bool {
        if doc.is_loading() || !doc.is_normal() || doc.follow.is_some() {
            return false;
        }
        if matches!(
            doc.read_only,
            Some(
                crate::document::ReadOnly::LoadAborted
                    | crate::document::ReadOnly::RoundTrip { .. }
            )
        ) {
            return false;
        }
        match doc.file_name() {
            Some(name) => !self.settings.is_swap_excluded(&name),
            None => true,
        }
    }

    fn on_timer(&mut self, id: TimerId, env: &Env<'_>) {
        let Some(purpose) = self.timers.remove(&id) else {
            return;
        };
        match purpose {
            TimerPurpose::Swap(doc_id) => {
                let Some(doc) = self.docs.get(&doc_id) else {
                    return;
                };
                if !self.swap_allowed(doc) || !doc.is_modified() {
                    return;
                }
                if doc.swapped_version == Some(doc.version) {
                    return;
                }
                let delay = self.swap_delay(doc);
                if let Some(last) = doc.last_edit
                    && env.now < last + delay
                {
                    // まだ編集が続いている
                    let at = last + delay;
                    self.set_timer(TimerPurpose::Swap(doc_id), at);
                    return;
                }
                self.write_swap(doc_id);
            }
            TimerPurpose::FormatSave(doc) => self.format_save_timeout(doc, env),
            TimerPurpose::Recount(doc) => {
                if self.docs.contains_key(&doc) {
                    self.with_doc(doc, Self::recount);
                }
            }
            TimerPurpose::Watch(doc) if self.docs.get(&doc).is_some_and(|d| d.follow.is_some()) => {
                self.follow_poll(doc, env);
            }
            TimerPurpose::Watch(doc) => self.check_external_doc(doc),
            TimerPurpose::Follow(doc) => self.follow_poll(doc, env),
            TimerPurpose::Table(doc) => self.table_rebuild(doc, env),
            TimerPurpose::DiffRefresh(vid) => self.diff_refresh_job(vid),
            TimerPurpose::GitMarks(doc) => self.git_marks_job(doc),
            TimerPurpose::GitBlame(doc) => self.blame_job(doc),
            TimerPurpose::GitChanged => self.git_changed(),
            TimerPurpose::TreeChanged => self.tree_reread(env.now),
            TimerPurpose::UpdateCheck => self.update_check(true),
            TimerPurpose::DragScroll => self.drag_scroll(env),
            TimerPurpose::Macro => self.macro_timer(env),
        }
    }

    /// 今の内容をスワップに書く。
    pub(crate) fn write_swap(&mut self, doc: DocId) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        d.swapped_version = Some(d.version);
        let req = crate::jobs::SwapRequest::Write {
            doc,
            version: d.version,
            text: d.text.clone(),
            meta: crate::jobs::SwapMeta {
                path: d.path.clone(),
                encoding: d.encoding,
                bom: d.bom,
                original_hash: d.record.map(|r| r.hash),
            },
        };
        self.emit(ServiceEffect::Swap(req));
    }

    /// スワップを消す (保存した、変更がなくなった。ADR-0044)。
    pub(crate) fn delete_swap(&mut self, doc_id: DocId, up_to: u64) {
        if let Some(d) = self.docs.get_mut(&doc_id) {
            if d.swapped_version.is_none() {
                return;
            }
            if d.swapped_version.is_some_and(|v| v <= up_to) {
                d.swapped_version = None;
            }
        }
        self.emit(ServiceEffect::Swap(crate::jobs::SwapRequest::Delete {
            doc: doc_id,
            up_to,
        }));
    }

    fn handle_service(&mut self, e: ServiceEvent, env: &Env<'_>) {
        match e {
            ServiceEvent::Lsp(e) => self.lsp_event(e, env),
            ServiceEvent::JobDone {
                id,
                doc,
                version,
                outcome,
            } => {
                let Some(purpose) = self.jobs.remove(&id) else {
                    return; // 取り消したジョブ
                };
                if let JobPurpose::Tree(job) = purpose {
                    self.tree_job_done(job, outcome, env);
                    return;
                }
                if let JobPurpose::Git(job) = purpose {
                    self.git_job_done(id, job, version, outcome, env);
                    return;
                }
                if let JobPurpose::Update = purpose {
                    self.update_done(id, outcome);
                    return;
                }
                if let JobPurpose::Github = purpose {
                    self.github_done(id, outcome);
                    return;
                }
                if let JobPurpose::Project = purpose {
                    self.project_outcome(id, outcome);
                    return;
                }
                if let JobPurpose::ConvertScan = purpose {
                    self.convert_scanned(id, outcome);
                    return;
                }
                if let JobPurpose::CompletePath = purpose {
                    self.completion_done(id, outcome, env);
                    return;
                }
                if let JobPurpose::Finder = purpose {
                    self.finder_outcome(id, outcome);
                    return;
                }
                if let JobPurpose::FindName = purpose {
                    self.names_found(id, outcome, env);
                    return;
                }
                if let JobPurpose::DiffUpdate(vid, left_version) = purpose {
                    // 比べている間に変わっていたら捨てる (次のタイマーで比べ直す)
                    let fresh = self.docs.get(&doc).is_some_and(|d| d.version == version)
                        && self.diff_left_version(vid) == left_version;
                    match outcome {
                        crate::jobs::JobOutcome::Diff(r) if fresh => self.diff_update(vid, *r),
                        crate::jobs::JobOutcome::DiffFailed(m) => self.notify(Notice::error(m)),
                        _ => {}
                    }
                    return;
                }
                if let JobPurpose::WriteTrust = purpose {
                    if let crate::jobs::JobOutcome::Written(Err(e)) = outcome {
                        self.notify(Notice::error(
                            Message::new("notice-trust-write-failed")
                                .arg("reason", crate::sanitize::sanitize(&e)),
                        ));
                    }
                    return;
                }
                if let JobPurpose::ListTasks = purpose {
                    if let crate::jobs::JobOutcome::TaskList(list, warnings) = outcome {
                        self.tasks_listed(id, list, warnings);
                    }
                    return;
                }
                if let JobPurpose::Task = purpose {
                    if let crate::jobs::JobOutcome::TaskEnded(end) = outcome {
                        self.task_ended(id, &end, env);
                    }
                    return;
                }
                if let JobPurpose::Filter(doc, parts) = purpose {
                    self.tasks.filter = None;
                    self.redraw = true;
                    match outcome {
                        crate::jobs::JobOutcome::Filtered(r) if self.docs.contains_key(&doc) => {
                            self.with_doc(doc, |c| c.filter_done(version, &parts, r, env));
                        }
                        crate::jobs::JobOutcome::Cancelled => self.info("notice-filter-stopped"),
                        _ => {}
                    }
                    self.task_quit_check(env);
                    return;
                }
                if !self.docs.contains_key(&doc) {
                    return; // 閉じた文書
                }
                if let JobPurpose::Follow = purpose {
                    // 変わっていないときは、描き直さない
                    if let crate::jobs::JobOutcome::Follow(step) = outcome {
                        self.follow_stepped(id, doc, step, env);
                    }
                    return;
                }
                self.with_doc(doc, |c| c.job_done(id, doc, version, purpose, outcome, env));
                self.redraw = true;
            }
            ServiceEvent::Partial { id, outcome } => match self.jobs.get(&id) {
                Some(JobPurpose::Project) => self.project_outcome(id, outcome),
                Some(JobPurpose::Finder) => self.finder_outcome(id, outcome),
                Some(JobPurpose::Task) => {
                    if let crate::jobs::JobOutcome::TaskOutput(chunk) = outcome {
                        self.task_output(id, chunk, env);
                    }
                }
                Some(JobPurpose::Git(_)) => {
                    if let crate::jobs::JobOutcome::GitProgress(line) = outcome {
                        self.git_progress(id, line);
                    }
                }
                Some(JobPurpose::Update) => {
                    if let crate::jobs::JobOutcome::UpdateProgress(done, total) = outcome {
                        self.update_progress(id, done, total);
                    }
                }
                Some(JobPurpose::Github) => self.github_partial(id, outcome),
                Some(JobPurpose::Tree(_)) => {
                    if let crate::jobs::JobOutcome::FileOpsProgress(p) = outcome {
                        self.ops_progress(id, p);
                    }
                }
                _ => {}
            },
            ServiceEvent::Progress {
                id,
                doc,
                done,
                total,
                preview,
            } => {
                if !self.jobs.contains_key(&id) {
                    return;
                }
                if let Some(d) = self.docs.get_mut(&doc)
                    && let DocState::Loading { job, .. } = d.state
                    && job == id
                {
                    d.state = DocState::Loading { job, done, total };
                    if let Some(p) = preview {
                        d.set_text(p);
                    }
                    self.redraw = true;
                }
            }
            ServiceEvent::Timer(id) => self.on_timer(id, env),
            ServiceEvent::SwapStatus { doc, ok } => {
                if let Some(d) = self.docs.get_mut(&doc)
                    && d.swap_unavailable == ok
                {
                    d.swap_unavailable = !ok;
                    self.redraw = true;
                }
            }
            ServiceEvent::Recovery(items) => self.recovery_found(items, env),
            ServiceEvent::Notice(n) => self.notify(n),
            ServiceEvent::Settings(r) => {
                self.apply_reloaded(*r);
                self.tables_refresh(env);
            }
            ServiceEvent::RestoreSession(s, missing) => self.restore_session(*s, missing, env),
            ServiceEvent::FileChanged { path, kind } => self.file_changed(path, kind, env),
            ServiceEvent::Syntax(r) => self.syntax_done(r),
            ServiceEvent::Symbols { doc, version, list } => self.tree_symbols(doc, version, list),
        }
    }

    // ---- 終了 (04 §8.6) ----

    /// 終了。未保存の文書を順に前に出して尋ねる (04 §8.6、05 §2.5.3)。
    pub(crate) fn quit(&mut self, env: &Env<'_>) {
        self.target = None;
        // ファイルの操作の途中なら、先にどうするかを決める (ADR-0090)
        if self.ask_quit_during_ops() {
            return;
        }
        // タスクと外部コマンドは、止まるのを待ってから終わる (子プロセスを残さない)
        if self.ask_quit_during_task() {
            return;
        }
        // 読み込み中は保存できないので、取り消して終わる
        let loading: Vec<JobId> = self
            .docs
            .values()
            .filter_map(|d| match d.state {
                DocState::Loading { job, .. } => Some(job),
                _ => None,
            })
            .collect();
        for job in loading {
            self.cancel_job(job);
        }
        let ask = self
            .docs
            .values()
            .find(|d| d.is_modified() && !d.is_loading() && !self.discarded.contains(&d.id))
            .map(|d| d.id);
        if let Some(doc) = ask {
            self.show_document(doc);
            self.with_doc(doc, |c| c.ask_save_before(crate::ui::Pending::Quit, env));
            return;
        }
        self.finish_quit();
    }

    pub(crate) fn finish_quit(&mut self) {
        if self.settings.session_restore {
            let s = self.session_snapshot();
            self.emit(ServiceEffect::SaveSession(Box::new(s)));
        }
        self.save_recent_files();
        self.quit_requested = true;
        self.emit_ui(Effect::Quit);
    }
}

pub(crate) fn edit_origin(o: EditOrigin) -> Origin {
    match o {
        EditOrigin::User => Origin::User,
        EditOrigin::Ai => Origin::Ai,
        EditOrigin::Agent => Origin::Agent,
        EditOrigin::Lsp => Origin::Lsp,
        EditOrigin::External => Origin::External,
        _ => Origin::User,
    }
}

/// 位置をテキストの中に収めて、書記素の境界にそろえる。
pub(crate) fn snap(text: &Text, pos: usize) -> usize {
    let pos = pos.min(text.len_bytes());
    if evo_text::is_grapheme_boundary(text, pos) {
        pos
    } else {
        evo_text::prev_grapheme_boundary(text, pos)
    }
}

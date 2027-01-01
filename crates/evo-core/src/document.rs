//! 文書とビュー (04 §1.4、05 §2.3。ADR-0035)。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use evo_text::{ChangeSet, Eol, Selection, Text};
use evo_ui::{Message, ViewId};

use crate::encoding::TextEncoding;
use crate::history::History;
use crate::jobs::{DocId, FileRecord, JobId};

/// 位置の写像に使う、最近の変更セットの数。
const RECENT_CHANGES: usize = 64;
/// 最近の変更セットの合わせた大きさの上限 (04 §1.4、ADR-0072)。直前の1件は超えても残す。
const RECENT_BYTES: usize = 16 * 1024 * 1024;

/// 差分の一時ビューの1行: 種類と、(前の本文, 後の本文) の行番号。
/// 差分の一時ビューの付け足し (05 §2.6)。
#[derive(Debug, Clone)]
pub struct DiffExtra {
    /// 行内の差分のある行と、その範囲 (行の始まりからのバイト)
    pub inline: crate::diff::Inline,
    /// 左右並びの行 (左に出す行、右に出す行)
    pub rows: Vec<crate::diff::Pair>,
    /// 行から、左右並びの行の番号へ
    pub row_of: Vec<u32>,
    /// 比べた相手 (`diff.refresh` で比べ直す)
    pub other: crate::jobs::DiffSource,
    /// 左の本文 (開いている文書と比べるときは、その文書の本文を使う)
    pub left: evo_text::Text,
    /// 行の空白の違いを無視して比べているか (v0.6.1)
    pub ignore_ws: bool,
}

pub type DiffLineInfo = crate::diff::DiffLine;

/// 文書の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocState {
    /// 使える
    Ready,
    /// 読み込み中 (読み取り専用。ADR-0046)
    Loading {
        /// 読み込みのジョブ
        job: JobId,
        /// 読んだバイト数
        done: u64,
        /// 全体
        total: u64,
    },
}

/// 読み取り専用の理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOnly {
    /// 往復の確認に失敗した (NFR-104)。保存できない
    RoundTrip {
        /// 行 (1 から)
        line: u64,
        /// 列 (1 から、書記素単位)
        column: u64,
    },
    /// 同じ文字が違う番号で書いてあり、保存すると番号がそろう (04 §4.1)。利用者が明示すれば
    /// 編集できる
    MixedCodes {
        /// 行 (1 から)
        line: u64,
        /// 列 (1 から、書記素単位)
        column: u64,
    },
    /// ほかのプロセスが編集中 (ADR-0044)。利用者が明示すれば編集できる
    OtherProcess,
    /// 読み込みを中止した (04 §4.4)。保存もスワップもできない
    LoadAborted,
    /// 差分の一時ビュー
    Diff,
    /// プロジェクト全体の検索の結果のタブ (v0.4)
    Results,
    /// Git の変更の一覧のタブ (v0.4)
    GitChanges,
    /// Git の index の内容 (HEAD と index の差分の右。v0.4)
    GitIndex,
    /// Git のブランチ、stash、コミットの中身の一覧のタブ (v0.6)
    GitList,
    /// フォルダ同士を比べた一覧のタブ (v0.6.5)
    FolderCompare,
    /// バージョン情報のタブ (v0.6.6)
    About,
    /// 文字の点検の一覧のタブ (v0.6.15)
    CharCheck,
    /// タスクの出力のタブ (v0.6.16)
    TaskOutput,
    /// 末尾を追っている (v0.6.16。04 §5.7)
    Following {
        /// 前の部分を省いているか
        partial: bool,
    },
}

impl ReadOnly {
    /// 状態表示の文言。
    pub fn message(&self) -> Message {
        match self {
            ReadOnly::RoundTrip { line, column } => Message::new("status-readonly-roundtrip")
                .arg("line", *line)
                .arg("column", *column),
            ReadOnly::MixedCodes { line, column } => Message::new("status-readonly-mixed-codes")
                .arg("line", *line)
                .arg("column", *column),
            ReadOnly::OtherProcess => Message::new("status-readonly-other-process"),
            ReadOnly::LoadAborted => Message::new("status-readonly-load-aborted"),
            ReadOnly::Diff => Message::new("status-readonly-diff"),
            ReadOnly::Results => Message::new("status-readonly-results"),
            ReadOnly::GitChanges => Message::new("status-readonly-git-changes"),
            ReadOnly::GitIndex => Message::new("status-readonly-git-index"),
            ReadOnly::GitList => Message::new("status-readonly-git-list"),
            ReadOnly::FolderCompare => Message::new("status-readonly-folder-compare"),
            ReadOnly::About => Message::new("status-readonly-about"),
            ReadOnly::CharCheck => Message::new("status-readonly-char-check"),
            ReadOnly::TaskOutput => Message::new("status-readonly-task-output"),
            ReadOnly::Following { partial: false } => Message::new("status-readonly-following"),
            ReadOnly::Following { partial: true } => {
                Message::new("status-readonly-following-partial")
            }
        }
    }

    /// 読み込んだ内容が、保存しても元のバイト列に戻らないため。
    pub(crate) fn of_loaded(l: &crate::jobs::Loaded) -> Option<Self> {
        let at = |pos| crate::render::line_col(&l.text, pos);
        match (l.roundtrip_error.map(at), l.mixed_codes.map(at)) {
            (Some((line, column)), _) => Some(ReadOnly::RoundTrip { line, column }),
            (None, Some((line, column))) => Some(ReadOnly::MixedCodes { line, column }),
            (None, None) => None,
        }
    }

    /// `file.enable_editing` で編集できるようにできるか。
    pub fn can_enable_editing(&self) -> bool {
        matches!(self, ReadOnly::OtherProcess | ReadOnly::MixedCodes { .. })
    }

    /// 保存してよいか。
    pub fn allows_save(&self) -> bool {
        matches!(self, ReadOnly::OtherProcess)
    }
}

/// 長い行の目印と、それを作ったときの本文と設定。
#[derive(Debug, Clone, Default)]
pub(crate) struct ColState {
    epoch: u64,
    version: u64,
    opts: Option<evo_text::layout::DisplayOptions>,
    cache: evo_text::colcache::ColumnCache,
}

/// 文書の役目 (04 §1.4、ADR-0057)。特別なタブは、役目ごとのデータをここに持つ。
#[derive(Debug, Clone, Default)]
pub(crate) enum DocRole {
    /// 普通の文書
    #[default]
    Normal,
    /// 差分のビュー
    Diff(Box<DiffData>),
    /// プロジェクト全体の検索の結果のタブ (v0.4)
    Results(Box<crate::project::Results>),
    /// Git の変更の一覧のタブ (v0.4)
    GitChanges(Box<crate::git::ChangesList>),
    /// Git のコミットのメッセージ (v0.4)
    CommitMessage,
    /// Git の index の内容 (HEAD と index の差分の右。v0.4)
    GitIndex,
    /// Git のブランチ、stash、コミットの中身の一覧のタブ (v0.6)
    GitList(Box<crate::gitops::GitList>),
    /// 対話の rebase の予定の一覧 (v0.6.3)
    RebaseTodo(Box<crate::gitrewrite::RebaseTodo>),
    /// sparse checkout で取り出すフォルダの一覧 (v0.6.7)
    Sparse(Box<crate::gitsparse::SparseList>),
    /// フォルダ同士を比べた一覧 (v0.6.5)
    FolderCompare(Box<crate::tree::FolderCompareList>),
    /// まとめて名前の変更の、名前の一覧 (v0.6.11)
    RenameList(Box<crate::tree::RenameList>),
    /// バージョン情報 (v0.6.6)
    About,
    /// 文字の点検の一覧 (v0.6.15)
    CharCheck(Box<crate::charlist::CharList>),
    /// タスクの出力 (v0.6.16)
    Task(Box<crate::tasks::TaskOutput>),
}

/// 差分のビューのデータ。
#[derive(Debug, Clone)]
pub(crate) struct DiffData {
    /// 行の種類と行番号
    pub lines: std::sync::Arc<Vec<DiffLineInfo>>,
    /// 行内の差分と左右並びの行 (v0.2)
    pub extra: Box<DiffExtra>,
}

/// 見出しと、求めたときの (差し替えた回数、版)。
type Headings = ((u64, u64), std::sync::Arc<Vec<(usize, usize)>>);

/// 文書。
#[derive(Debug, Clone)]
pub struct Document {
    /// ID
    pub id: DocId,
    /// 本文
    pub text: Text,
    /// undo の履歴
    pub history: History,
    /// 版番号 (編集のたびに1つ上げる。戻さない)
    pub version: u64,
    /// 本文を丸ごと差し替えた回数 (長い行の目印を捨てる判断に使う)
    pub(crate) text_epoch: u64,
    /// 長い行の表示桁の目印 (NFR-205)
    pub(crate) cols: std::cell::RefCell<ColState>,
    /// Markdown の見出し (行、段) と、求めたときの版
    headings: std::cell::RefCell<Option<Headings>>,
    /// パス (名前のない新規の文書は `None`)
    pub path: Option<PathBuf>,
    /// 言語 (04 §9.1)。決まっていなければ `None`
    pub language: Option<&'static crate::language::Language>,
    /// 言語を利用者が選んだ (`view.set_language`)。パスが変わっても決め直さない
    pub language_fixed: bool,
    /// 開いたときの記録 (新規は `None`)
    pub record: Option<FileRecord>,
    /// 文字コード (保存に使う。04 §4.5)
    pub encoding: TextEncoding,
    /// BOM
    pub bom: bool,
    /// 新しく入力する改行 (04 §8.5)
    pub eol: Eol,
    /// 開いたときに改行が混在していたか
    pub eol_mixed: bool,
    /// 文字コードの推定の確信が低い
    pub low_confidence: bool,
    /// 状態
    pub state: DocState,
    /// 読み取り専用の理由
    pub read_only: Option<ReadOnly>,
    /// 中身から判定した字下げ (v0.6.8。04 §2.1.1)
    pub(crate) indent: Option<crate::indent::Indent>,
    /// `.editorconfig` の字下げと、それを求めたパス (v0.6.8。06 §6.5)
    pub(crate) editorconfig: Option<crate::editorconfig::IndentRules>,
    pub(crate) editorconfig_for: Option<std::path::PathBuf>,
    /// 保存した時点の履歴の状態の番号 (04 §3)
    pub saved_state: Option<u64>,
    /// 走っている保存のジョブと、そのときの履歴の状態の番号
    pub saving: Option<(JobId, u64)>,
    /// 最近の変更セット (当てた後の版番号と組で。ジョブの結果の位置を写す)
    pub recent: VecDeque<(u64, ChangeSet)>,
    /// `recent` の変更セットの合わせた大きさ (`ChangeSet::byte_size`)
    recent_bytes: usize,
    /// 最後にスワップを書いた版番号
    pub swapped_version: Option<u64>,
    /// 最後に編集した時刻
    pub last_edit: Option<std::time::Instant>,
    /// スワップを書けない
    pub swap_unavailable: bool,
    /// 文書の役目 (普通の文書か、差分のビューなどの特別なタブか。04 §1.4、ADR-0057)
    pub(crate) role: DocRole,
    /// 特別なタブの見出し (差分、検索の結果、変更の一覧、コミットのメッセージ)
    pub(crate) title: Option<Message>,
    /// 外部の変更を無視すると答えた比べる値 (同じ変更を何度も尋ねない)
    pub ignored_external: Option<crate::jobs::FileStamp>,
    /// 後ろのタブで外部の変更が見つかった。前に出したときに確認を出す (04 §5.6)
    pub external_pending: Option<crate::jobs::FileStamp>,
    /// 読み込みか保存の最中に監視の通知が来た。終わってから確かめる (04 §5.6)
    pub recheck: bool,
    /// 最後の読み込みの要求 (確認の後に出し直す)
    pub(crate) last_load: Option<crate::jobs::LoadRequest>,
    /// 最後の保存の要求 (確認の後に出し直す)
    pub(crate) last_save: Option<(crate::jobs::SaveRequest, Option<crate::core::AfterSave>)>,
    /// 保存のジョブの後に待たせた保存
    pub(crate) save_queued: Option<Option<crate::core::AfterSave>>,
    /// 検索の一致 (元にした版番号と)。写せないほど古くなったら捨てる (05 §2.5.2)
    pub(crate) matches: Option<(u64, crate::search::Matches)>,
    /// 一致を数えているジョブ
    pub(crate) count_job: Option<JobId>,
    /// 構文の色付け (04 §9)
    pub(crate) syntax: crate::syntax::SyntaxState,
    /// 読み終えたら動かす行と列 (行の中のバイト)
    pub(crate) pending_goto: Option<(usize, usize)>,
    /// 読み終えて動かしたら、その位置の一致を選んで強調する (結果のタブから開いた。v0.4.8)
    pub(crate) pending_match: Option<crate::search::SearchQuery>,
    /// 読み終えたら動かす行と桁 (書記素。どちらも0から)。ファイル名で開くの `:行` (ADR-0062)
    pub(crate) pending_goto_char: Option<(usize, Option<usize>)>,
    /// Git の変更行 (v0.4。04 §10.2)。リポジトリの外や大きすぎる文書では `None`
    pub(crate) git: Option<Box<crate::git::DocGit>>,
    /// 競合の塊 (印がなければ `None`。v0.6、ADR-0076)
    pub(crate) conflicts: Option<Vec<crate::conflict::Block>>,
    /// 読み終えたら index との差分を開く (変更の一覧から開いた。v0.4)
    pub(crate) pending_git_diff: bool,
    /// 開いたファイルがなかったときに入れておく本文 (v0.6.16)
    pub(crate) template: Option<std::borrow::Cow<'static, str>>,
    /// 読み終えたら、この版と比べる (ファイルの履歴から。v0.6.1)
    pub(crate) pending_revision: Option<String>,
    /// blame の欄 (v0.6.1)
    pub(crate) blame: Option<Box<crate::blame::DocBlame>>,
    /// 読み終えたら表示の一番上にする行 (セッションの復元。04 §8.7)
    pub(crate) pending_top: Option<usize>,
    /// まだ読んでいない (セッションの復元で、前に出したときに読む。04 §8.7)
    pub(crate) deferred: Option<Box<crate::session::DeferredOpen>>,
    /// 言語サーバーに渡している (v0.5。04 §11)。渡していなければ `None`
    pub(crate) lsp: Option<Box<crate::lsp::DocLsp>>,
    /// 表の表示 (v0.6.15。04 §2.5)。表にしていなければ `None`
    pub(crate) table: Option<Box<crate::table::TableState>>,
    /// 末尾を追っている (v0.6.16。04 §5.7)。追っていなければ `None`
    pub(crate) follow: Option<Box<crate::follow::FollowState>>,
}

impl Document {
    /// 新しい空の文書 (04 §8.4 の既定)。
    pub fn new(id: DocId, eol: Eol, max_entries: usize, max_bytes: u64) -> Self {
        Self {
            id,
            text: Text::new(),
            history: History::new(max_entries, max_bytes),
            version: 0,
            text_epoch: 0,
            headings: std::cell::RefCell::default(),
            cols: Default::default(),
            path: None,
            language: None,
            language_fixed: false,
            record: None,
            encoding: TextEncoding::Utf8,
            bom: false,
            eol,
            eol_mixed: false,
            low_confidence: false,
            state: DocState::Ready,
            read_only: None,
            indent: None,
            editorconfig: None,
            editorconfig_for: None,
            saved_state: Some(0),
            saving: None,
            recent: VecDeque::new(),
            recent_bytes: 0,
            swapped_version: None,
            last_edit: None,
            swap_unavailable: false,
            role: DocRole::Normal,
            title: None,
            ignored_external: None,
            external_pending: None,
            recheck: false,
            last_load: None,
            last_save: None,
            save_queued: None,
            matches: None,
            count_job: None,
            syntax: Default::default(),
            pending_goto: None,
            pending_match: None,
            pending_goto_char: None,
            git: None,
            conflicts: None,
            pending_git_diff: false,
            template: None,
            pending_revision: None,
            blame: None,
            pending_top: None,
            deferred: None,
            lsp: None,
            table: None,
            follow: None,
        }
    }

    /// 普通の文書か (特別なタブでないか)。
    pub(crate) fn is_normal(&self) -> bool {
        matches!(self.role, DocRole::Normal)
    }

    /// 差分のビューか。
    pub(crate) fn is_diff(&self) -> bool {
        matches!(self.role, DocRole::Diff(_))
    }

    /// 差分のビューのデータ。
    pub(crate) fn diff(&self) -> Option<&DiffData> {
        match &self.role {
            DocRole::Diff(d) => Some(d),
            _ => None,
        }
    }

    /// 差分のビューのデータ (書き換える)。
    pub(crate) fn diff_mut(&mut self) -> Option<&mut DiffData> {
        match &mut self.role {
            DocRole::Diff(d) => Some(d),
            _ => None,
        }
    }

    /// 検索の結果のタブか。
    pub(crate) fn is_results(&self) -> bool {
        matches!(self.role, DocRole::Results(_))
    }

    /// 行を選んで操作する一覧のタブか (05 §3.6)。
    pub(crate) fn is_list(&self) -> bool {
        matches!(
            self.role,
            DocRole::Results(_)
                | DocRole::GitChanges(_)
                | DocRole::GitList(_)
                | DocRole::RebaseTodo(_)
                | DocRole::Sparse(_)
                | DocRole::CharCheck(_)
                | DocRole::Task(_)
                | DocRole::FolderCompare(_)
        )
    }

    /// 名前がなく、何も書いていない文書か (開くときにタブを使い回す)。
    pub fn is_pristine(&self) -> bool {
        self.path.is_none()
            && self.version == 0
            && !self.is_diff()
            && !self.is_loading()
            && self.text.len_bytes() == 0
    }

    /// 未保存の変更があるか。
    pub fn is_modified(&self) -> bool {
        !matches!(
            self.role,
            DocRole::Diff(_)
                | DocRole::GitChanges(_)
                | DocRole::CommitMessage
                | DocRole::GitIndex
                | DocRole::RebaseTodo(_)
                | DocRole::Sparse(_)
                | DocRole::CharCheck(_)
                | DocRole::Task(_)
                | DocRole::RenameList(_)
        ) && self.saved_state != Some(self.history.state_id())
    }

    /// 読み込み中か。
    pub fn is_loading(&self) -> bool {
        matches!(self.state, DocState::Loading { .. })
    }

    /// 編集できるか。
    pub fn is_editable(&self) -> bool {
        !self.is_loading() && self.read_only.is_none()
    }

    /// 本文に変更セットを当て、版番号を上げる (履歴には入れない)。
    pub fn apply(&mut self, cs: &ChangeSet) {
        cs.apply(&mut self.text);
        self.syntax.map(cs);
        self.version += 1;
        self.recent_bytes += cs.byte_size();
        self.recent.push_back((self.version, cs.clone()));
        // 件数か大きさの上限を超えたら古いものから捨てる。直前の1件は残す (04 §1.4)
        while self.recent.len() > RECENT_CHANGES
            || (self.recent_bytes > RECENT_BYTES && self.recent.len() > 1)
        {
            if let Some((_, old)) = self.recent.pop_front() {
                self.recent_bytes -= old.byte_size();
            }
        }
    }

    /// `from` の版から今の版までの変更セットを順に返す。足りなければ `None` (結果は捨てる)。
    pub fn changes_since(&self, from: u64) -> Option<Vec<&ChangeSet>> {
        if from == self.version {
            return Some(Vec::new());
        }
        let first = self.recent.front()?.0;
        if from + 1 < first {
            return None;
        }
        Some(
            self.recent
                .iter()
                .filter(|(v, _)| *v > from)
                .map(|(_, c)| c)
                .collect(),
        )
    }

    /// 本文を丸ごと差し替える (版番号は変えない。目印は捨てる)。
    pub(crate) fn set_text(&mut self, text: Text) {
        self.text = text;
        self.text_epoch += 1;
        self.syntax.clear();
    }

    /// Markdown の見出し (行、段)。本文が変わったときだけ求め直す。
    pub(crate) fn headings(&self) -> std::sync::Arc<Vec<(usize, usize)>> {
        let now = (self.text_epoch, self.version);
        let mut slot = self.headings.borrow_mut();
        match slot.as_ref() {
            Some((at, list)) if *at == now => list.clone(),
            _ => {
                let list = crate::symbols::headings(&self.text);
                let list = std::sync::Arc::new(list.into_iter().map(|h| (h.0, h.1)).collect());
                *slot = Some((now, std::sync::Arc::clone(&list)));
                list
            }
        }
    }

    /// 計測が変わった: 覚えている表示桁を捨てる。
    pub(crate) fn forget_cols(&self) {
        *self.cols.borrow_mut() = ColState::default();
    }

    /// 長い行の表示桁の目印。本文と表示の設定に合わせてから返す。
    pub(crate) fn cols(
        &self,
        opts: &evo_text::layout::DisplayOptions,
    ) -> std::cell::RefMut<'_, evo_text::colcache::ColumnCache> {
        let mut st = self.cols.borrow_mut();
        let stale_opts = st.opts.as_ref() != Some(opts);
        if stale_opts || st.epoch != self.text_epoch {
            st.cache.clear();
        } else if st.version != self.version {
            match self.changes_since(st.version) {
                Some(cs) => {
                    for c in cs {
                        st.cache.apply(c);
                    }
                }
                None => st.cache.clear(),
            }
        }
        st.opts = Some(opts.clone());
        st.epoch = self.text_epoch;
        st.version = self.version;
        std::cell::RefMut::map(st, |s| &mut s.cache)
    }

    /// 本文を置き換える (開き直し。履歴は捨てる。04 §4.5)。
    pub fn reset_text(&mut self, text: Text, max_entries: usize, max_bytes: u64) {
        self.set_text(text);
        self.syntax.timed_out = false;
        self.version += 1;
        self.recent.clear();
        self.recent_bytes = 0;
        self.history = History::new(max_entries, max_bytes);
        self.saved_state = Some(self.history.state_id());
    }

    /// ファイル名 (表示用)。
    pub fn file_name(&self) -> Option<String> {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
    }
}

/// ビュー。
#[derive(Debug, Clone)]
pub struct View {
    /// ID
    pub id: ViewId,
    /// 表示する文書
    pub doc: DocId,
    /// 選択
    pub selection: Selection,
    /// 先頭に見えている論理行 (05 §4.3)
    pub scroll_line: usize,
    /// 先頭に見えている表示行の、論理行の中のバイト位置 (折り返すときだけ使う。05 §4.3)
    pub scroll_off: usize,
    /// 横のスクロール (計測の単位。折り返さないときだけ使う)
    pub scroll_col: u32,
    /// 折り返すか (FR-106)
    pub wrap: bool,
    /// 空白と改行を見せるか (FR-107)
    pub show_whitespace: bool,
    /// 差分のビューをインライン (1列) で見せるか。既定は左右並び (05 §2.6)
    pub diff_inline: bool,
    /// 上下移動で保つ列 (計測の単位)
    pub sticky_col: Option<u32>,
    /// マウスで選択中か
    pub dragging: bool,
    /// 自動で入れた閉じる括弧と引用符の位置 (v0.6.14。04 §2.1.3)
    pub(crate) closers: Vec<usize>,
    /// 閉じている折りたたみ (v0.6.14。04 §2.4)
    pub(crate) folds: crate::folding::Folds,
    /// 矩形選択のモード (v0.6.14。04 §2.3)
    pub(crate) column: Option<crate::column::ColumnState>,
    /// 差分のビューのとき、比べている元の文書 (保存などのコマンドはこちらへ向ける)
    pub source: Option<DocId>,
    /// 検索の一致を見せるか (検索欄を閉じて Esc を押すまで)
    pub(crate) search_highlight: bool,
    /// 入力しながらの検索の起点
    pub(crate) search_origin: Option<usize>,
}

impl View {
    /// 作る。
    pub fn new(id: ViewId, doc: DocId) -> Self {
        Self {
            id,
            doc,
            selection: Selection::point(0),
            scroll_line: 0,
            scroll_off: 0,
            scroll_col: 0,
            wrap: false,
            show_whitespace: false,
            diff_inline: false,
            sticky_col: None,
            dragging: false,
            closers: Vec::new(),
            folds: Default::default(),
            column: None,
            source: None,
            search_highlight: false,
            search_origin: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_text::{Edit, Origin};

    /// 最近の変更は、大きさの上限を超えたら古いものから捨て、直前の1件は残す (ADR-0072)。
    #[test]
    fn recent_changes_are_capped_by_size() {
        let mut d = Document::new(DocId(1), Eol::Lf, 100, 1 << 30);
        let big = "x".repeat(9 * 1024 * 1024);
        for _ in 0..3 {
            let cs = ChangeSet::from_edits(&d.text, Origin::User, [Edit::new(0..0, big.clone())]);
            d.apply(&cs);
        }
        assert_eq!(d.recent.len(), 1);
        assert_eq!(d.recent_bytes, d.recent[0].1.byte_size());
        assert!(d.changes_since(d.version - 1).is_some());
        assert!(d.changes_since(d.version - 2).is_none());
        // 小さい変更は件数の上限まで持つ
        for _ in 0..(RECENT_CHANGES + 5) {
            let cs = ChangeSet::from_edits(&d.text, Origin::User, [Edit::new(0..0, "a")]);
            d.apply(&cs);
        }
        assert_eq!(d.recent.len(), RECENT_CHANGES);
        let sum: usize = d.recent.iter().map(|(_, c)| c.byte_size()).sum();
        assert_eq!(d.recent_bytes, sum);
    }
}

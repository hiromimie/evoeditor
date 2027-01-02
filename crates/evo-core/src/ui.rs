//! 入力欄、確認、メニュー、ヘルプ (05 §7)。

use std::path::PathBuf;

use evo_text::Eol;
use evo_ui::{ClipboardRequest, CommandRequest, Effect, InputKind, MenuChild, Message, Value};

use crate::core::{AfterSave, Core, Env};
use crate::encoding::TextEncoding;
pub(crate) use crate::field::Field;
use crate::field::FieldEdit;
use crate::jobs::{FileStamp, LoadRequest, RecoveryAction, RecoveryItem};
use crate::menu::MenuGroupId;

/// 入力欄の目的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InputPurpose {
    Find,
    Replace,
    Open,
    SaveAs(Option<AfterSave>),
    DiffFile,
    Reopen,
    SaveEncoding,
    /// フォルダを開く (v0.3)
    OpenFolder,
    /// ツリーで新しいファイルかフォルダを作る
    TreeNew {
        dir: PathBuf,
        folder: bool,
    },
    /// ツリーで名前を変える
    TreeRename(PathBuf),
    /// ツリーで動かす (v0.4)
    TreeMove(PathBuf),
    /// 印を付けたものを動かす先のフォルダ (v0.6.5)
    TreeMoveMany(Vec<PathBuf>),
    /// プロジェクト全体の検索 (v0.4)
    ProjectFind,
    /// 比べる開いている文書 (候補のパス。v0.4)
    DiffDocument(Vec<String>),
    /// 行番号で移動 (v0.4.5)
    GotoLine,
    /// プロジェクト全体の置換の文字列 (v0.4.8)
    ProjectReplace,
    /// フォルダの一括変換 (対象のフォルダ。v0.4.10)
    ConvertFolder(PathBuf),
    /// 名前の変更の新しい名前 (v0.5)
    LspRename,
    /// 新しいブランチの名前 (起点。v0.6)
    GitBranchCreate(Option<String>),
    /// ブランチの新しい名前 (元の名前。v0.6)
    GitBranchRename(String),
    /// stash のメッセージ (未追跡も含めるか。v0.6)
    GitStash(bool),
    /// 履歴の絞り込み (メッセージ、作者、パス。v0.6.1)
    GitLogFilter,
    /// 版の名前 (使い道。v0.6.1)
    GitRevision(crate::gitlog::RevPurpose),
    /// 対話の rebase で直す件名 (予定の行。v0.6.4)
    GitTodoReword(usize),
    /// タグの名前とメッセージ (付けるコミット。v0.6.2)
    GitTagCreate(Option<String>),
    /// remote の名前と URL (v0.6.2)
    GitRemoteAdd,
    /// remote の新しい名前 (今の名前)
    GitRemoteRename(String),
    /// remote の新しい URL (名前)
    GitRemoteSetUrl(String),
    /// clone の URL、置く場所、フォルダの名前 (部分的な clone か)
    GitClone(bool),
    /// サブモジュールの URL とパス
    GitSubmoduleAdd,
    /// 名前とメール
    GitIdentity,
    /// 作業ツリーのブランチとフォルダ (起点。v0.6.7)
    GitWorktreeAdd(Option<String>),
    /// 二分探索の悪い版と良い版 (v0.6.7)
    GitBisectStart,
    /// パッチにする版か範囲と、置くフォルダ (v0.6.7)
    GitPatchCreate,
    /// 手元の変更から作るパッチのファイル (v0.6.7)
    GitPatchChanges(crate::jobs::GitPatchSource),
    /// 当てるパッチのファイル (v0.6.7)
    GitPatchApply,
    /// 行の抜き出しの条件 (v0.6.15)
    ExtractLines,
    /// LFS で扱うファイルの形 (v0.6.7)
    GitLfsTrack,
    /// 選んだ範囲を通す外部コマンド (v0.6.16。04 §2.6)
    FilterCommand,
    /// 打って動かすコマンド (v0.6.16。04 §12.1)
    TaskCommand,
    /// 記録した操作を繰り返す回数 (v0.6.21。04 §2.8)
    MacroTimes,
}

impl InputPurpose {
    /// 名前の入力欄 (`InputKind::Name`) の見出しの文言 ID。コマンドの名前と同じものは、その文言を使う
    /// (05 §2.12)。目的を足したときに見出しを忘れないよう、すべてを並べる。
    pub(crate) fn name_title(&self) -> &'static str {
        use crate::gitlog::RevPurpose as R;
        match self {
            Self::TreeNew { folder: true, .. } => "input-title-new-folder",
            Self::TreeNew { folder: false, .. } => "input-title-new-file",
            Self::TreeRename(_) => "input-title-rename",
            Self::GotoLine => "cmd-cursor-goto-line",
            Self::ProjectReplace => "cmd-search-replace-in-project",
            Self::LspRename => "cmd-lsp-rename",
            Self::GitBranchCreate(_) => "cmd-git-branch-create",
            Self::GitBranchRename(_) => "cmd-git-branch-rename",
            Self::GitStash(false) => "cmd-git-stash",
            Self::GitStash(true) => "cmd-git-stash-include-untracked",
            Self::GitLogFilter => "cmd-git-log-filter",
            Self::GitRevision(p) => match p {
                R::Checkout => "cmd-git-checkout-revision",
                R::DiffWith(_) => "cmd-git-diff-with-revision",
                R::Compare => "cmd-git-compare-revisions",
                R::CherryPick => "cmd-git-cherry-pick",
                R::Revert => "cmd-git-revert",
                R::Reset => "cmd-git-reset",
                R::RebaseBase => "cmd-git-rebase-interactive",
            },
            Self::GitTodoReword(_) => "cmd-git-todo-reword",
            Self::GitTagCreate(_) => "cmd-git-tag-create",
            Self::GitRemoteAdd => "cmd-git-remote-add",
            Self::GitRemoteRename(_) => "cmd-git-remote-rename",
            Self::GitRemoteSetUrl(_) => "cmd-git-remote-set-url",
            Self::GitClone(false) => "cmd-git-clone",
            Self::GitClone(true) => "cmd-git-clone-partial",
            Self::GitSubmoduleAdd => "cmd-git-submodule-add",
            Self::GitIdentity => "cmd-git-set-identity",
            Self::GitWorktreeAdd(_) => "cmd-git-worktree-add",
            Self::GitBisectStart => "cmd-git-bisect-start",
            Self::GitPatchCreate => "cmd-git-patch-create",
            Self::GitPatchChanges(_) => "cmd-git-patch-from-changes",
            Self::GitPatchApply => "cmd-git-patch-apply",
            Self::GitLfsTrack => "cmd-git-lfs-track",
            Self::FilterCommand => "cmd-edit-filter-command",
            Self::TaskCommand => "cmd-task-run-command",
            Self::MacroTimes => "cmd-macro-play-times",
            // 名前の入力欄を使わない目的 (見出しは入力欄の種類で決まる)
            Self::Find
            | Self::Replace
            | Self::ExtractLines
            | Self::Open
            | Self::SaveAs(_)
            | Self::DiffFile
            | Self::Reopen
            | Self::SaveEncoding
            | Self::OpenFolder
            | Self::TreeMove(_)
            | Self::TreeMoveMany(_)
            | Self::ProjectFind
            | Self::DiffDocument(_)
            | Self::ConvertFolder(_) => "input-title-open",
        }
    }
}

/// 入力欄の状態。
#[derive(Debug, Clone)]
pub(crate) struct InputState {
    pub kind: InputKind,
    pub purpose: InputPurpose,
    pub fields: Vec<Field>,
    pub active: usize,
    pub candidate: Option<usize>,
    /// パターンの誤りなど
    pub error: Option<String>,
    /// 対象の文書 (開いたときの処理の対象。05 §2.5.2)
    pub doc: Option<crate::jobs::DocId>,
    /// 前に使った語を見ている位置と、打ちかけの文字 (v0.6.9。04 §7)
    pub recall: Option<(usize, String)>,
    /// 開いてから中身を変えた
    pub edited: bool,
    /// パスの補完 (v0.6.9。05 §2.13)
    pub completion: Option<crate::complete::Completion>,
}

impl InputState {
    pub fn new(kind: InputKind, purpose: InputPurpose, fields: Vec<Field>) -> Self {
        Self {
            kind,
            purpose,
            fields,
            active: 0,
            candidate: None,
            error: None,
            doc: None,
            recall: None,
            edited: false,
            completion: None,
        }
    }

    /// 改行を入れてよいか (検索の文字列だけ)。
    pub fn allows_newline(&self) -> bool {
        matches!(
            self.purpose,
            InputPurpose::Find | InputPurpose::Replace | InputPurpose::ExtractLines
        )
    }

    pub fn field(&mut self) -> &mut Field {
        &mut self.fields[self.active]
    }

    pub fn candidates(&self) -> Vec<String> {
        match &self.purpose {
            InputPurpose::ConvertFolder(_) if self.active == 1 => {
                crate::convert::eol_candidates(&self.fields[1].text, self.candidate.is_some())
            }
            InputPurpose::ConvertFolder(_) if self.active == 0 => {
                let prefix = self.fields[0].text.to_ascii_lowercase();
                std::iter::once(crate::convert::KEEP)
                    .chain(crate::encoding::ENCODING_CANDIDATES.iter().copied())
                    .filter(|c| self.candidate.is_some() || c.starts_with(prefix.trim()))
                    .map(str::to_string)
                    .collect()
            }
            InputPurpose::Reopen | InputPurpose::SaveEncoding => {
                let prefix = self.fields[0].text.to_ascii_lowercase();
                crate::encoding::ENCODING_CANDIDATES
                    .iter()
                    .filter(|c| self.candidate.is_some() || c.starts_with(prefix.trim()))
                    .map(|c| (*c).to_string())
                    .collect()
            }
            InputPurpose::DiffDocument(list) => {
                let q = self.fields[0].text.to_lowercase();
                list.iter()
                    .filter(|c| self.candidate.is_some() || c.to_lowercase().contains(q.trim()))
                    .cloned()
                    .collect()
            }
            _ => self.completion.as_ref().map_or_default(|c| c.list.clone()),
        }
    }

    /// 画面に並べる候補。パスの候補はどれも同じフォルダの中なので、最後の名前だけにする。
    pub(crate) fn shown_candidates(&self) -> Vec<String> {
        match &self.completion {
            Some(c) => c.list.iter().map(|p| last_name(p).to_owned()).collect(),
            None => self.candidates(),
        }
    }
}

/// パスの最後の名前 (フォルダの区切りは残す)。
fn last_name(path: &str) -> &str {
    let body = path.trim_end_matches(std::path::is_separator);
    let start = body.rfind(std::path::is_separator).map_or(0, |i| i + 1);
    &path[start..]
}

/// 確認の後に続ける操作。
#[derive(Debug, Clone)]
pub(crate) enum Pending {
    Quit,
    /// タブを閉じる (05 §2.5.3)
    CloseView(evo_ui::ViewId),
    /// 区画を閉じる (05 §2.5.4)
    ClosePane(evo_ui::PaneId),
    /// このタブのほかを閉じる (v0.6.9。04 §8.8)
    CloseOthers(evo_ui::ViewId),
}

/// 確認の選択肢を選んだときの操作。
#[derive(Debug, Clone)]
pub(crate) enum ConfirmAction {
    Cancel,
    SaveThen(Pending),
    DiscardThen(Pending),
    Reopen(TextEncoding),
    LoadWith(Box<LoadRequest>),
    GotoPos(usize),
    SaveAsUtf8,
    ShowSavedDiff,
    SaveOverwrite,
    SaveRecreate,
    SaveAs,
    SaveClearReadonly,
    SaveReplaceExisting(PathBuf, Option<AfterSave>),
    Reload,
    IgnoreExternal(FileStamp),
    /// 新しく入れる改行だけを変える種類を選ぶ (ADR-0100)
    ChooseNewEol,
    SetEol(Eol, bool),
    Recovery(RecoveryAction),
    RestoreSwap(Box<RecoveryItem>),
    Later,
    /// ツリーの操作 (v0.4、v0.6.5)
    Tree(Box<crate::tree::TreeConfirm>),
    /// 信頼の確認の答え (v0.5)
    Trust(crate::trust::TrustAnswer),
    /// upstream を設定して push する (v0.5)
    GitPushUpstream,
    /// この版に更新する (タグ。v0.5)
    UpdateInstall(String),
    /// リリースのページを開く (URL。v0.5)
    UpdatePage(String),
    /// 落としている更新を止める (v0.5)
    UpdateStop,
    /// サインインのページを開く (URL。v0.5)
    GithubOpen(String),
    /// サインインをやめる (v0.5)
    GithubStop,
    /// Git の操作 (v0.6。ADR-0075)
    Git(Box<crate::gitops::GitConfirm>),
    /// タスク (v0.6.16。04 §12.2)
    Task(Box<crate::tasks::TaskConfirm>),
}

/// 確認の状態。
#[derive(Debug, Clone)]
pub(crate) struct ConfirmState {
    pub message: Message,
    pub details: Vec<String>,
    pub choices: Vec<(Message, ConfirmAction)>,
    pub selected: usize,
    /// Esc で選ぶもの
    pub cancel: ConfirmAction,
    /// 対象の文書 (出したときの処理の対象。05 §2.5.2)
    pub doc: Option<crate::jobs::DocId>,
}

impl ConfirmState {
    pub fn new(message: Message, choices: Vec<(&str, ConfirmAction)>) -> Self {
        let cancel = choices
            .last()
            .map(|c| c.1.clone())
            .unwrap_or(ConfirmAction::Cancel);
        Self {
            message,
            details: Vec::new(),
            choices: choices
                .into_iter()
                .map(|(id, a)| (Message::new(id), a))
                .collect(),
            selected: 0,
            cancel,
            doc: None,
        }
    }

    pub fn details(mut self, d: Vec<String>) -> Self {
        self.details = d;
        self
    }
}

/// メニューの状態。
#[derive(Debug, Clone, Copy)]
pub(crate) struct MenuState {
    pub open: usize,
    pub selected: usize,
    /// 選んでいる項目の、開いている子 (ADR-0117)
    pub child: Option<MenuChild>,
}

impl MenuState {
    pub fn at(open: usize) -> Self {
        let (selected, child) = (0, None);
        Self {
            open,
            selected,
            child,
        }
    }
}

/// 引数の番号。
pub(crate) fn index_arg(args: &Value, name: &str) -> Option<usize> {
    let i = args.get(name).and_then(Value::as_i64)?;
    Some(usize::try_from(i).unwrap_or(0))
}

/// ヘルプの状態。
#[derive(Debug, Clone, Copy)]
pub(crate) struct HelpState {
    pub scroll: u32,
}

impl Core {
    pub(crate) fn push_confirm(&mut self, mut c: ConfirmState) {
        if c.doc.is_none() {
            c.doc = Some(self.main_id());
        }
        self.confirms.push_back(c);
        self.redraw = true;
    }

    /// 未保存の文書を、続ける操作の前に確かめる (04 §8.3、§8.6)。
    pub(crate) fn ask_save_before(&mut self, then: Pending, _env: &Env<'_>) {
        let name = self
            .main()
            .file_name()
            .map(|n| crate::sanitize::sanitize(&n));
        let message = match name {
            Some(n) => Message::new("confirm-unsaved").arg("name", n),
            None => Message::new("confirm-unsaved-untitled"),
        };
        self.push_confirm(ConfirmState::new(
            message,
            vec![
                ("choice-save", ConfirmAction::SaveThen(then.clone())),
                ("choice-discard", ConfirmAction::DiscardThen(then)),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        ));
    }

    // ---- 入力欄 ----

    pub(crate) fn open_input(&mut self, mut input: InputState) {
        if !matches!(input.purpose, InputPurpose::Find | InputPurpose::Replace) {
            input.doc = Some(self.main_id());
        }
        self.input = Some(input);
        self.redraw = true;
    }

    pub(crate) fn input_insert(&mut self, s: &str, env: &Env<'_>) {
        let Some(input) = self.input.as_mut() else {
            return;
        };
        input.candidate = None;
        input.field().replace(s);
        self.input_changed(env);
    }

    pub(crate) fn input_select_all(&mut self) {
        if let Some(i) = self.input.as_mut() {
            i.field().select_all();
        }
    }

    pub(crate) fn input_copy(&mut self, cut: bool, env: &Env<'_>) {
        let Some(input) = self.input.as_mut() else {
            return;
        };
        // 選んでいればその部分、いなければ欄の全体 (05 §2.12)
        let Some(text) = input.field().copy(cut) else {
            return;
        };
        self.emit_ui(Effect::Clipboard(ClipboardRequest::Write(text)));
        if cut {
            self.input_changed(env);
        }
    }

    pub(crate) fn input_changed(&mut self, env: &Env<'_>) {
        self.redraw = true;
        let Some(input) = self.input.as_mut() else {
            return;
        };
        input.recall = None;
        input.completion = None;
        input.edited = true;
        if matches!(input.purpose, InputPurpose::Find | InputPurpose::Replace) {
            let pattern = input.fields[0].text.clone();
            let replacement = input.fields.get(1).map(|f| f.text.clone());
            self.search.query.pattern = pattern;
            if let Some(r) = replacement {
                self.search.replacement = r;
            }
            if input.active == 0 {
                self.incremental_search(env);
            }
        }
    }

    pub(crate) fn input_command(&mut self, id: &str, args: &Value, env: &Env<'_>) {
        // パスの欄の Tab は補完 (05 §2.13)、検索の欄の ↑↓ は前に使った語 (04 §7)
        let done = match id {
            "input.next_field" => self.complete_path(),
            "input.candidate_prev" => self.recall_search(true, env),
            "input.candidate_next" => self.recall_search(false, env),
            _ => false,
        };
        if done {
            self.redraw = true;
            return;
        }
        let Some(input) = self.input.as_mut() else {
            return;
        };
        if let Some(done) = id
            .strip_prefix("input.")
            .and_then(|op| input.field().edit(op))
        {
            if done == FieldEdit::Changed {
                input.candidate = None;
                self.input_changed(env);
            }
            self.redraw = true;
            return;
        }
        match id {
            "input.next_field" | "input.prev_field" => {
                let n = input.fields.len();
                input.active = if id == "input.next_field" {
                    (input.active + 1) % n
                } else {
                    (input.active + n - 1) % n
                };
                input.candidate = None;
                input.recall = None;
                let f = input.field();
                if !f.text.ends_with(['/', '\\']) {
                    f.select_all();
                }
            }
            "input.candidate_prev" | "input.candidate_next" => {
                let list = input.candidates();
                if !list.is_empty() {
                    let len = list.len();
                    let i = match (input.candidate, id) {
                        (None, "input.candidate_next") => 0,
                        (None, _) => len - 1,
                        (Some(i), "input.candidate_next") => (i + 1) % len,
                        (Some(i), _) => (i + len - 1) % len,
                    };
                    input.candidate = Some(i);
                    input.field().set(list[i].clone());
                }
            }
            "input.cancel" => {
                let (purpose, edited) = (input.purpose.clone(), input.edited);
                let scoped = self.search_scope_on();
                self.input = None;
                if matches!(purpose, InputPurpose::Find | InputPurpose::Replace) {
                    self.cur_view_mut().search_origin = None;
                    self.search.scope = None;
                    if edited {
                        self.remember_search();
                    }
                    if scoped {
                        self.search.counted = None;
                        self.recount(); // 範囲の外の一致も示す
                    }
                }
            }
            "input.accept" => {
                // 欄の文字を決めてから (OS の画面で選んだとき。05 §2.22)
                if let Some(Value::Array(texts)) = args.get("texts") {
                    for (f, t) in input.fields.iter_mut().zip(texts) {
                        f.set(t.as_str().unwrap_or_default().to_owned());
                    }
                    self.input_changed(env);
                }
                let replace = args.get("replace").and_then(Value::as_bool) == Some(true);
                self.input_accept(false, replace, env);
            }
            "input.accept_previous" => self.input_accept(true, false, env),
            _ => self.no_handler(id),
        }
        self.redraw = true;
    }

    fn input_accept(&mut self, previous: bool, replace: bool, env: &Env<'_>) {
        match self.input.as_ref().and_then(|i| i.doc) {
            Some(d) if self.docs.contains_key(&d) => {
                self.with_doc(d, |c| c.input_accept_now(previous, replace, env));
            }
            Some(_) => self.input = None, // 対象の文書が閉じた
            None => self.input_accept_now(previous, replace, env),
        }
    }

    fn input_accept_now(&mut self, previous: bool, replace: bool, env: &Env<'_>) {
        let Some(input) = self.input.clone() else {
            return;
        };
        let text = input.fields[0].text.clone();
        match input.purpose {
            InputPurpose::Find => self.find_step(!previous, env),
            InputPurpose::Replace => {
                if input.active == 1 && !previous {
                    self.replace_one(env);
                } else {
                    self.find_step(!previous, env);
                }
            }
            InputPurpose::ExtractLines => self.extract_accept(text),
            InputPurpose::FilterCommand => self.filter_accept(&text),
            InputPurpose::TaskCommand => self.task_command_accept(&text),
            InputPurpose::MacroTimes => self.macro_times(&text, env),
            InputPurpose::Open => {
                if text.trim().is_empty() {
                    return;
                }
                self.input = None;
                self.request_open(self.input_path(&text), None, false, env);
            }
            InputPurpose::SaveAs(then) => {
                if text.trim().is_empty() {
                    return;
                }
                self.input = None;
                self.save_to(self.input_path(&text), then, replace, env);
            }
            InputPurpose::DiffFile => {
                if text.trim().is_empty() {
                    return;
                }
                self.input = None;
                self.start_diff_file(self.input_path(&text));
            }
            InputPurpose::OpenFolder => {
                if text.trim().is_empty() {
                    return;
                }
                self.input = None;
                self.open_folder(self.input_path(&text));
            }
            InputPurpose::TreeNew { dir, folder } => self.tree_accept_new(dir, folder, &text),
            InputPurpose::TreeRename(from) => self.tree_accept_rename(from, &text),
            InputPurpose::TreeMove(from) => self.tree_accept_move(from, &text),
            InputPurpose::TreeMoveMany(list) => self.tree_accept_move_many(list, &text),
            InputPurpose::DiffDocument(_) => self.start_diff_document(text.trim()),
            InputPurpose::GotoLine => self.goto_accept(&text, env),
            InputPurpose::ProjectReplace => {
                self.input = None;
                self.project_replace_plan(text);
            }
            InputPurpose::LspRename => self.lsp_rename_accept(text),
            InputPurpose::GitBranchCreate(start) => self.git_branch_create_accept(start, &text),
            InputPurpose::GitBranchRename(old) => self.git_branch_rename_accept(old, &text),
            InputPurpose::GitStash(untracked) => self.git_stash_accept(untracked, &text),
            InputPurpose::GitTodoReword(row) => self.git_todo_reword_accept(row, &text),
            InputPurpose::GitLogFilter | InputPurpose::GitRevision(_) => {
                let fields: Vec<String> = input.fields.iter().map(|f| f.text.clone()).collect();
                self.git_rev_input_accept(input.purpose.clone(), &fields, env);
            }
            InputPurpose::GitTagCreate(_)
            | InputPurpose::GitRemoteAdd
            | InputPurpose::GitRemoteRename(_)
            | InputPurpose::GitRemoteSetUrl(_)
            | InputPurpose::GitClone(_)
            | InputPurpose::GitSubmoduleAdd
            | InputPurpose::GitIdentity => {
                let fields: Vec<String> = input.fields.iter().map(|f| f.text.clone()).collect();
                self.git_repo_input_accept(&input.purpose, &fields);
            }
            InputPurpose::GitWorktreeAdd(_)
            | InputPurpose::GitBisectStart
            | InputPurpose::GitPatchCreate
            | InputPurpose::GitPatchChanges(_)
            | InputPurpose::GitPatchApply
            | InputPurpose::GitLfsTrack => {
                let fields: Vec<String> = input.fields.iter().map(|f| f.text.clone()).collect();
                self.git_more_input_accept(&input.purpose, &fields);
            }
            InputPurpose::ConvertFolder(folder) => {
                let field = |i: usize| input.fields.get(i).map_or_default(|f| f.text.clone());
                self.convert_folder_accept(folder, &field(0), &field(1), field(2));
            }
            InputPurpose::ProjectFind => {
                let files = self
                    .input
                    .as_ref()
                    .and_then(|i| i.fields.get(1))
                    .map_or_default(|f| f.text.clone());
                let pattern = self
                    .input
                    .as_ref()
                    .map_or_default(|i| i.fields[0].text.clone());
                self.project_accept(pattern, files);
            }
            InputPurpose::Reopen | InputPurpose::SaveEncoding => {
                let Some((enc, bom)) = TextEncoding::parse_with_bom(&text) else {
                    if let Some(i) = self.input.as_mut() {
                        i.error = Some(crate::sanitize::sanitize(&text));
                    }
                    self.redraw = true;
                    return;
                };
                self.input = None;
                if input.purpose == InputPurpose::Reopen {
                    self.reopen_with(enc, env);
                } else {
                    self.set_save_encoding(enc, bom);
                }
            }
        }
    }

    // ---- 確認 ----

    pub(crate) fn confirm_command(&mut self, id: &str, args: &Value, env: &Env<'_>) {
        let Some(c) = self.confirms.front_mut() else {
            return;
        };
        let n = c.choices.len().max(1);
        match id {
            "confirm.prev" => c.selected = (c.selected + n - 1) % n,
            "confirm.next" => c.selected = (c.selected + 1) % n,
            "confirm.first" => c.selected = 0,
            "confirm.last" => c.selected = n - 1,
            "confirm.accept" => {
                if let Some(i) = args.get("index").and_then(Value::as_i64) {
                    c.selected = (i.max(0) as usize).min(n - 1);
                }
                let action = c.choices.get(c.selected).map(|x| x.1.clone());
                let doc = c.doc;
                self.confirms.pop_front();
                if let Some(a) = action {
                    self.confirm_action_for(doc, a, env);
                }
            }
            "confirm.cancel" => {
                let a = c.cancel.clone();
                let doc = c.doc;
                self.confirms.pop_front();
                self.confirm_action_for(doc, a, env);
            }
            _ => self.no_handler(id),
        }
        self.redraw = true;
    }

    /// 選択肢の頭文字のキーで選ぶ (Y / N など)。v0.1 は数字だけ。
    pub(crate) fn confirm_hotkey(&mut self, c: char, env: &Env<'_>) {
        if let Some(d) = c.to_digit(10)
            && d >= 1
        {
            let args = Value::object([("index", Value::Int(i64::from(d) - 1))]);
            self.confirm_command("confirm.accept", &args, env);
        }
    }

    /// 確認を出したときの文書を対象にして、選んだ操作を行う。文書が閉じていれば、
    /// 文書に関わらない操作 (復旧) だけを行う。
    fn confirm_action_for(
        &mut self,
        doc: Option<crate::jobs::DocId>,
        a: ConfirmAction,
        env: &Env<'_>,
    ) {
        match doc {
            Some(d) if self.docs.contains_key(&d) => self.with_doc(d, |c| c.confirm_action(a, env)),
            Some(_) => {
                if matches!(
                    a,
                    ConfirmAction::Later
                        | ConfirmAction::Recovery(_)
                        | ConfirmAction::RestoreSwap(_)
                        | ConfirmAction::Tree(_)
                        | ConfirmAction::Trust(_)
                        | ConfirmAction::GitPushUpstream
                        | ConfirmAction::UpdateInstall(_)
                        | ConfirmAction::UpdatePage(_)
                        | ConfirmAction::UpdateStop
                        | ConfirmAction::GithubOpen(_)
                        | ConfirmAction::GithubStop
                        | ConfirmAction::Git(_)
                        | ConfirmAction::Task(_)
                ) {
                    self.confirm_action(a, env);
                }
            }
            None => self.confirm_action(a, env),
        }
    }

    fn confirm_action(&mut self, a: ConfirmAction, env: &Env<'_>) {
        match a {
            ConfirmAction::Cancel => self.discarded.clear(),
            ConfirmAction::Later => self.next_recovery(env),
            ConfirmAction::Tree(c) => self.tree_confirmed(*c, env),
            ConfirmAction::Trust(a) => self.trust_answered(a),
            ConfirmAction::GitPushUpstream => self.git_push(true),
            ConfirmAction::UpdateInstall(tag) => self.update_install(tag),
            ConfirmAction::UpdatePage(url) => self.update_open_page(url),
            ConfirmAction::UpdateStop => self.update_stop(),
            ConfirmAction::GithubOpen(url) => self.github_open(url),
            ConfirmAction::GithubStop => self.github_stop(),
            ConfirmAction::Git(c) => self.git_confirmed(*c, env),
            ConfirmAction::Task(c) => self.task_confirmed(*c, env),
            ConfirmAction::SaveThen(p) => {
                let then = match p {
                    Pending::Quit => AfterSave::Quit,
                    Pending::CloseView(v) => AfterSave::CloseView(v),
                    Pending::ClosePane(p) => AfterSave::ClosePane(p),
                    Pending::CloseOthers(v) => AfterSave::CloseOthers(v),
                };
                self.cmd_save(Some(then), env);
            }
            ConfirmAction::DiscardThen(p) => {
                let doc = self.main();
                let (id, v) = (doc.id, doc.version);
                self.delete_swap(id, v);
                self.discarded.insert(id);
                self.target = None;
                match p {
                    Pending::Quit => self.quit(env),
                    Pending::CloseView(v) => self.close_tab(Some(v), env),
                    Pending::ClosePane(p) => self.close_pane(Some(p), env),
                    Pending::CloseOthers(v) => self.close_other_tabs(Some(v), env),
                }
            }
            ConfirmAction::Reopen(enc) => self.reopen_now(enc),
            ConfirmAction::LoadWith(req) => self.load_with(*req),
            ConfirmAction::GotoPos(pos) => {
                let pos = crate::core::snap(&self.main().text, pos);
                self.cur_view_mut().selection = evo_text::Selection::point(pos);
                self.ensure_visible(env);
            }
            ConfirmAction::SaveAsUtf8 => {
                self.main_mut().encoding = TextEncoding::Utf8;
                self.cmd_save(None, env);
            }
            ConfirmAction::ShowSavedDiff => self.cmd_diff_saved(),
            ConfirmAction::SaveOverwrite => self.save_with(|r| r.overwrite_external = true),
            ConfirmAction::SaveRecreate => self.save_with(|r| r.recreate_missing = true),
            ConfirmAction::SaveClearReadonly => self.save_with(|r| r.clear_readonly = true),
            ConfirmAction::SaveAs => self.cmd_save_as(&Value::Null, None, env),
            ConfirmAction::SaveReplaceExisting(path, then) => self.save_to(path, then, true, env),
            ConfirmAction::Reload => self.cmd_reload(),
            ConfirmAction::IgnoreExternal(stamp) => self.main_mut().ignored_external = Some(stamp),
            ConfirmAction::ChooseNewEol => self.ask_eol(false),
            ConfirmAction::SetEol(eol, align) => self.set_eol(eol, align, env),
            ConfirmAction::Recovery(action) => {
                self.emit(crate::jobs::ServiceEffect::Recovery(action));
                self.next_recovery(env);
            }
            ConfirmAction::RestoreSwap(item) => {
                self.restore_swap(*item, env);
                self.next_recovery(env);
            }
        }
    }

    // ---- メニューとヘルプ (05 §7.1.1) ----

    /// `menu.open`。`index` があれば、その見出しを開く (マウスで押したとき。もう一度押すと閉じる)。
    pub(crate) fn open_menu(&mut self, args: &Value) {
        let index = args
            .get("index")
            .and_then(Value::as_i64)
            .and_then(|i| usize::try_from(i).ok())
            .filter(|i| *i < MenuGroupId::ALL.len());
        if let Some(open) = index {
            self.help = None;
            self.close_palette();
            self.menu = match self.menu {
                Some(m) if m.open == open => None,
                _ => Some(MenuState::at(open)),
            };
        } else if self.menu.is_some() {
            self.menu = None;
        } else {
            self.help = None;
            self.menu = Some(MenuState::at(0));
        }
        self.redraw = true;
    }

    pub(crate) fn toggle_help(&mut self) {
        if self.help.is_some() {
            self.help = None;
        } else {
            self.menu = None;
            self.help = Some(HelpState { scroll: 0 });
        }
        self.redraw = true;
    }

    pub(crate) fn menu_command(&mut self, id: &str, args: &Value, env: &Env<'_>) {
        // Alt+文字: その見出しを直接開く (開いていれば、その見出しへ移る。ADR-0077)
        if let Some(name) = id.strip_prefix("menu.open_") {
            let Some(open) = MenuGroupId::ALL
                .iter()
                .position(|g| g.label_id().strip_prefix("menu-") == Some(name))
            else {
                return;
            };
            self.help = None;
            self.close_palette();
            self.menu = Some(MenuState::at(open));
            self.redraw = true;
            return;
        }
        let rows = self.pane().rows;
        let last = self.help_last_row();
        if let Some(h) = self.help.as_mut() {
            match id {
                "menu.up" => h.scroll = h.scroll.saturating_sub(1),
                "menu.down" => h.scroll += 1,
                "menu.page_up" => h.scroll = h.scroll.saturating_sub(rows),
                "menu.page_down" => h.scroll += rows,
                "menu.first" => h.scroll = 0,
                "menu.last" => h.scroll = last,
                "menu.close" | "menu.back" | "menu.accept" => {
                    self.help = None;
                    self.redraw = true;
                    return;
                }
                // 見出しの移動は、キーの案内では何もしない
                "menu.left" | "menu.right" | "menu.select" => {}
                _ => {
                    self.no_handler(id);
                    return;
                }
            }
            h.scroll = h.scroll.min(last);
            self.redraw = true;
            return;
        }
        let Some(mut m) = self.menu else {
            return;
        };
        let groups = MenuGroupId::ALL.len();
        let menus = std::mem::take(&mut self.menus);
        let top = crate::menu::rows(&menus[m.open]);
        // 選んでいる項目と、その子の数
        let subs = |i: usize| top.get(i).map_or(0, |r| crate::menu::rows(r.items).len());
        let inside = m.child.and_then(|c| c.selected);
        let (at, count) = match inside {
            Some(c) => (c, subs(m.selected).max(1)),
            None => (m.selected, top.len().max(1)),
        };
        let mut run = None;
        let mut close = false;
        let moved = match id {
            "menu.up" => Some((at + count - 1) % count),
            "menu.down" => Some((at + 1) % count),
            "menu.page_up" | "menu.first" => Some(0),
            "menu.page_down" | "menu.last" => Some(count - 1),
            _ => None,
        };
        match id {
            _ if let Some(to) = moved => match inside {
                Some(_) => m.child = Some(MenuChild { selected: Some(to) }),
                None => (m.selected, m.child) = (to, None),
            },
            "menu.left" if inside.is_some() => m.child = None,
            "menu.left" => m = MenuState::at((m.open + groups - 1) % groups),
            "menu.right" if inside.is_none() && subs(m.selected) > 0 => {
                m.child = Some(MenuChild { selected: Some(0) });
            }
            "menu.right" => m = MenuState::at((m.open + 1) % groups),
            "menu.back" if inside.is_some() => m.child = None,
            "menu.close" | "menu.back" => close = true,
            "menu.select" | "menu.accept" => {
                if let Some(i) = index_arg(args, "index") {
                    m.selected = i.min(top.len().saturating_sub(1));
                    m.child = None;
                }
                let n = subs(m.selected);
                if n > 0 {
                    let to = index_arg(args, "child").map(|i| i.min(n - 1));
                    m.child = Some(MenuChild {
                        selected: to.or(m.child.and_then(|c| c.selected)),
                    });
                }
                if id == "menu.accept" {
                    match m.child.as_mut() {
                        Some(c) if c.selected.is_none() => c.selected = Some(0),
                        c => {
                            let sub = top.get(m.selected).map(|r| crate::menu::rows(r.items));
                            run = match c.and_then(|c| c.selected) {
                                Some(c) => sub.and_then(|s| s.get(c).map(|r| r.id.to_owned())),
                                None => top.get(m.selected).map(|r| r.id.to_owned()),
                            };
                            close = true;
                        }
                    }
                }
            }
            _ => self.no_handler(id),
        }
        drop(top);
        self.menus = menus;
        self.menu = (!close).then_some(m);
        self.redraw = true;
        if let Some(cmd) = run {
            self.command(CommandRequest::user(cmd, evo_ui::Invoker::Palette), env);
        }
    }

    // ---- Esc ----

    pub(crate) fn view_cancel(&mut self, env: &Env<'_>) {
        if self.cur_doc().is_diff() {
            self.close_diff(env);
            return;
        }
        // 見るだけのタブも Esc で閉じる (05 §3.6)
        if matches!(self.cur_doc().role, crate::document::DocRole::About)
            && self.cur_view().selection.primary().is_empty()
            && !self.cur_view().search_highlight
        {
            self.close_tab(None, env);
            return;
        }
        // 引数の案内を消す (v0.6.14。04 §11.3.1)
        if self.signature_close() {
            return;
        }
        // 矩形選択を終える (v0.6.14。04 §2.3)
        if self.column_cancel() {
            return;
        }
        // カーソルが2つ以上なら、主のカーソルだけを残す (04 §2.2)
        if self.keep_primary_only() {
            return;
        }
        if self.cur_view().search_highlight {
            self.cur_view_mut().search_highlight = false;
            self.redraw = true;
            return;
        }
        // 選択を解く
        let v = self.cur_view_mut();
        let p = v.selection.primary();
        v.selection = evo_text::Selection::point(p.head);
        self.notice = None;
        self.notice_hidden = 0;
        self.redraw = true;
    }
}

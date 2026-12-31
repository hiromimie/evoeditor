//! コマンドの登録簿とキー割り当て (05 §3、ADR-0040、ADR-0043、ADR-0045、ADR-0046)。
//!
//! 登録簿は Core に一つだけ置く。各コマンドは ID、名前の文言 ID、メニューの置き場所、
//! 引数のスキーマ (JSON Schema) を持つ。メニューと F1 のヘルプは、ここと今のキー割り当てから作る。

use std::collections::BTreeMap;

use evo_ui::Value;

use crate::keys::{KeyChord, KeySeq};

/// キー割り当てが効く先 (05 §3.5)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Context {
    /// 編集の領域
    Editor,
    /// 入力欄
    Input,
    /// 確認
    Confirm,
    /// メニュー (とヘルプ)
    Menu,
    /// コマンドパレット (v0.2。ADR-0053)
    Palette,
    /// 差分のビュー (`editor` の中の文脈。割り当てがなければ `editor` で解決する)
    Diff,
    /// ファイルツリー (v0.3。ADR-0054)
    Tree,
    /// 検索の結果のタブ (`editor` の中の文脈。v0.4)
    Results,
    /// Git の変更の一覧のタブ (`editor` の中の文脈。v0.4)
    Changes,
    /// コミットのメッセージの文書 (`editor` の中の文脈。v0.4)
    Commit,
    /// 補完の一覧 (`editor` の中の文脈。v0.5)
    Completion,
    /// ホバー (`editor` の中の文脈。v0.5)
    Hover,
    /// ブランチの一覧のタブ (`editor` の中の文脈。v0.6)
    Branches,
    /// stash の一覧のタブ (`editor` の中の文脈。v0.6)
    Stashes,
    /// コミットの中身のタブ (`editor` の中の文脈。v0.6)
    CommitView,
    /// 競合の印がある文書 (`editor` の中の文脈。v0.6)
    Conflict,
    /// 履歴の一覧のタブ (`editor` の中の文脈。v0.6.1)
    Log,
    /// タグの一覧のタブ (`editor` の中の文脈。v0.6.2)
    Tags,
    /// remote の一覧のタブ (`editor` の中の文脈。v0.6.2)
    Remotes,
    /// 対話の rebase の予定の文書 (`editor` の中の文脈。v0.6.3)
    RebaseTodo,
    /// reflog の一覧のタブ (`editor` の中の文脈。v0.6.7)
    Reflog,
    /// 作業ツリーの一覧のタブ (`editor` の中の文脈。v0.6.7)
    Worktrees,
    /// 二分探索のタブ (`editor` の中の文脈。v0.6.7)
    Bisect,
    /// Git LFS のタブ (`editor` の中の文脈。v0.6.7)
    Lfs,
    /// sparse checkout のフォルダの一覧のタブ (`editor` の中の文脈。v0.6.7)
    Sparse,
    /// フォルダ同士を比べた一覧のタブ (`editor` の中の文脈。v0.6.5)
    FolderCompare,
    /// まとめて名前の変更の文書 (`editor` の中の文脈。v0.6.11)
    RenameList,
    /// どの一覧のタブにも共通のキー (一覧ごとの文脈の次に見る。v0.6.10。ADR-0089)
    List,
    /// 表の表示をしている文書 (`editor` の中の文脈。v0.6.15)
    Table,
    /// 文字の点検の一覧のタブ (`editor` の中の文脈。v0.6.15)
    CharCheck,
    /// タスクの出力のタブ (`editor` の中の文脈。v0.6.16)
    TaskOutput,
    /// スニペットの埋める所にいる (`editor` の中の文脈。補完の一覧の次に見る。v0.6.17)
    Snippet,
}

impl Context {
    /// `when` の名前から。
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "editor" => Some(Context::Editor),
            "input" => Some(Context::Input),
            "confirm" => Some(Context::Confirm),
            "menu" => Some(Context::Menu),
            "palette" => Some(Context::Palette),
            "diff" => Some(Context::Diff),
            "results" => Some(Context::Results),
            "changes" => Some(Context::Changes),
            "commit" => Some(Context::Commit),
            "completion" => Some(Context::Completion),
            "hover" => Some(Context::Hover),
            "tree" => Some(Context::Tree),
            "branches" => Some(Context::Branches),
            "stashes" => Some(Context::Stashes),
            "commit_view" => Some(Context::CommitView),
            "conflict" => Some(Context::Conflict),
            "log" => Some(Context::Log),
            "tags" => Some(Context::Tags),
            "remotes" => Some(Context::Remotes),
            "rebase_todo" => Some(Context::RebaseTodo),
            "reflog" => Some(Context::Reflog),
            "worktrees" => Some(Context::Worktrees),
            "bisect" => Some(Context::Bisect),
            "lfs" => Some(Context::Lfs),
            "sparse" => Some(Context::Sparse),
            "folder_compare" => Some(Context::FolderCompare),
            "rename_list" => Some(Context::RenameList),
            "list" => Some(Context::List),
            "table" => Some(Context::Table),
            "char_check" => Some(Context::CharCheck),
            "task_output" => Some(Context::TaskOutput),
            "snippet" => Some(Context::Snippet),
            _ => None,
        }
    }

    /// `when` の名前。
    pub fn name(self) -> &'static str {
        match self {
            Context::Editor => "editor",
            Context::Input => "input",
            Context::Confirm => "confirm",
            Context::Menu => "menu",
            Context::Palette => "palette",
            Context::Diff => "diff",
            Context::Results => "results",
            Context::Changes => "changes",
            Context::Commit => "commit",
            Context::Completion => "completion",
            Context::Hover => "hover",
            Context::Tree => "tree",
            Context::Branches => "branches",
            Context::Stashes => "stashes",
            Context::CommitView => "commit_view",
            Context::Conflict => "conflict",
            Context::Log => "log",
            Context::Tags => "tags",
            Context::Remotes => "remotes",
            Context::RebaseTodo => "rebase_todo",
            Context::Reflog => "reflog",
            Context::Worktrees => "worktrees",
            Context::Bisect => "bisect",
            Context::Lfs => "lfs",
            Context::Sparse => "sparse",
            Context::FolderCompare => "folder_compare",
            Context::RenameList => "rename_list",
            Context::List => "list",
            Context::Table => "table",
            Context::CharCheck => "char_check",
            Context::TaskOutput => "task_output",
            Context::Snippet => "snippet",
        }
    }
}

/// メニューの見出し (05 §7.1.1)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MenuGroupId {
    /// ファイル
    File,
    /// 編集
    Edit,
    /// 検索
    Search,
    /// 表示
    View,
    /// Git (v0.6。ADR-0075)
    Git,
    /// ツリー (v0.6.5。ADR-0084)
    Tree,
    /// 実行 (v0.6.16。ADR-0096)
    Run,
    /// ヘルプ
    Help,
}

impl MenuGroupId {
    /// 並び順。
    pub const ALL: [MenuGroupId; 8] = [
        MenuGroupId::File,
        MenuGroupId::Edit,
        MenuGroupId::Search,
        MenuGroupId::View,
        MenuGroupId::Tree,
        MenuGroupId::Run,
        MenuGroupId::Git,
        MenuGroupId::Help,
    ];

    /// 見出しの文言 ID。
    pub fn label_id(self) -> &'static str {
        match self {
            MenuGroupId::File => "menu-file",
            MenuGroupId::Edit => "menu-edit",
            MenuGroupId::Search => "menu-search",
            MenuGroupId::View => "menu-view",
            MenuGroupId::Git => "menu-git",
            MenuGroupId::Tree => "menu-tree",
            MenuGroupId::Run => "menu-run",
            MenuGroupId::Help => "menu-help",
        }
    }
}

/// コマンドの有効の条件 (05 §3.2.2。ADR-0053)。決まった条件の AND で、式の言語は持たない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Conditions(u16);

impl Conditions {
    /// 条件なし (いつも有効)
    pub const NONE: Self = Self(0);
    /// 文書が読み取り専用でなく、読み込み中でもない
    pub const EDITABLE: Self = Self(1);
    /// 空でない選択がある
    pub const HAS_SELECTION: Self = Self(1 << 1);
    /// 文書に名前 (パス) がある
    pub const HAS_PATH: Self = Self(1 << 2);
    /// 前に出ているビューが差分のビュー
    pub const IN_DIFF: Self = Self(1 << 3);
    /// 区画が2つ以上ある
    pub const HAS_SPLIT: Self = Self(1 << 4);
    /// 検索の条件が入っている
    pub const SEARCHING: Self = Self(1 << 5);
    /// フォルダを開いている (ファイルツリーがある)
    pub const HAS_TREE: Self = Self(1 << 6);
    /// フォーカスを移す先が2つ以上ある (区画が2つ以上か、ツリーを出している)
    pub const CAN_FOCUS_STEP: Self = Self(1 << 7);
    /// 開いたフォルダが Git のリポジトリの中 (v0.4)
    pub const HAS_REPO: Self = Self(1 << 8);
    /// Git の進行中の操作 (マージ、rebase など) がある (v0.6.0。ADR-0077)
    pub const GIT_OPERATION: Self = Self(1 << 9);
    /// 画面のある環境 (OS のファイラーやアプリを出せる。v0.6.5)
    pub const DESKTOP: Self = Self(1 << 10);
    /// フォルダを開いているか、今の文書に場所がある (v0.6.9。04 §7.2)
    pub const HAS_ROOT: Self = Self(1 << 11);

    /// 両方の条件。
    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// `other` の条件をすべて含むか。
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// コマンドの説明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// ID (`edit.undo` など。有償版は `pro.*`)
    pub id: String,
    /// メニューの置き場所
    pub menu: Option<MenuGroupId>,
    /// 引数のスキーマ (JSON Schema)。引数がなければ `None`
    pub args_schema: Option<String>,
    /// ヘルプとメニューに出すか (入力欄の中のカーソル移動などは出さない)
    pub listed: bool,
    /// 拡張が登録したコマンドか (実行は evo-app に任せる。ADR-0045)
    pub extension: bool,
    /// 有効の条件
    pub when: Conditions,
}

impl CommandSpec {
    /// 名前の文言 ID (`cmd-file-save` の形)。
    pub fn label_id(&self) -> String {
        command_label_id(&self.id)
    }
}

/// コマンド ID から名前の文言 ID を作る。
pub fn command_label_id(id: &str) -> String {
    format!("cmd-{}", id.replace(['.', '_'], "-"))
}

/// (ID、メニュー、引数のスキーマ、ヘルプとメニューに出すか)
type Builtin = (
    &'static str,
    Option<MenuGroupId>,
    Option<&'static str>,
    bool,
);

/// 組み込みのコマンドの有効の条件。ここにないコマンドは、いつも有効。
const WHEN: &[(&str, Conditions)] = &[
    ("diff.apply_hunk", Conditions::IN_DIFF),
    ("diff.next_hunk", Conditions::IN_DIFF),
    ("diff.previous_hunk", Conditions::IN_DIFF),
    ("diff.revert_hunk", Conditions::IN_DIFF),
    ("diff.refresh", Conditions::IN_DIFF),
    ("diff.take_left", Conditions::IN_DIFF),
    ("diff.take_right", Conditions::IN_DIFF),
    ("diff.toggle_layout", Conditions::IN_DIFF),
    ("diff.with_saved", Conditions::HAS_PATH),
    (
        "edit.cut",
        Conditions::EDITABLE.and(Conditions::HAS_SELECTION),
    ),
    ("edit.copy", Conditions::HAS_SELECTION),
    ("edit.delete_backward", Conditions::EDITABLE),
    ("edit.delete_forward", Conditions::EDITABLE),
    ("edit.delete_lines", Conditions::EDITABLE),
    ("edit.delete_word_backward", Conditions::EDITABLE),
    ("edit.delete_word_forward", Conditions::EDITABLE),
    ("edit.duplicate_lines_down", Conditions::EDITABLE),
    ("edit.duplicate_lines_up", Conditions::EDITABLE),
    ("edit.filter_command", Conditions::EDITABLE),
    ("edit.from_unicode_escape", Conditions::EDITABLE),
    ("edit.indent", Conditions::EDITABLE),
    ("edit.join_lines", Conditions::EDITABLE),
    ("edit.move_lines_down", Conditions::EDITABLE),
    ("edit.move_lines_up", Conditions::EDITABLE),
    ("edit.newline", Conditions::EDITABLE),
    ("edit.outdent", Conditions::EDITABLE),
    ("edit.paste", Conditions::EDITABLE),
    ("edit.remove_duplicate_lines", Conditions::EDITABLE),
    ("edit.sort_lines_ascending", Conditions::EDITABLE),
    ("edit.sort_lines_descending", Conditions::EDITABLE),
    ("edit.to_fullwidth", Conditions::EDITABLE),
    ("edit.to_fullwidth_katakana", Conditions::EDITABLE),
    ("edit.to_halfwidth", Conditions::EDITABLE),
    ("edit.to_hiragana", Conditions::EDITABLE),
    ("edit.to_katakana", Conditions::EDITABLE),
    ("edit.to_lowercase", Conditions::EDITABLE),
    ("edit.to_unicode_escape", Conditions::EDITABLE),
    ("edit.to_uppercase", Conditions::EDITABLE),
    ("edit.toggle_comment", Conditions::EDITABLE),
    ("snippet.insert", Conditions::EDITABLE),
    ("lsp.format", Conditions::EDITABLE),
    (
        "lsp.format_selection",
        Conditions::EDITABLE.and(Conditions::HAS_SELECTION),
    ),
    ("lsp.code_action", Conditions::EDITABLE),
    ("lsp.organize_imports", Conditions::EDITABLE),
    ("file.history", Conditions::HAS_PATH),
    ("file.reload", Conditions::HAS_PATH),
    ("file.reopen_with_encoding", Conditions::HAS_PATH),
    (
        "search.replace_all",
        Conditions::EDITABLE.and(Conditions::SEARCHING),
    ),
    ("task.run", Conditions::HAS_ROOT),
    ("task.edit", Conditions::HAS_ROOT),
    ("view.toggle_follow", Conditions::HAS_PATH),
    ("view.close_diff", Conditions::IN_DIFF),
    ("view.close_pane", Conditions::HAS_SPLIT),
    ("view.pane_wider", Conditions::HAS_SPLIT),
    ("view.pane_narrower", Conditions::HAS_SPLIT),
    ("view.pane_taller", Conditions::HAS_SPLIT),
    ("view.pane_shorter", Conditions::HAS_SPLIT),
    ("view.equalize_panes", Conditions::HAS_SPLIT),
    ("view.focus_next", Conditions::CAN_FOCUS_STEP),
    ("view.focus_previous", Conditions::CAN_FOCUS_STEP),
    ("tree.refresh", Conditions::HAS_TREE),
    (
        "tree.reveal_active",
        Conditions::HAS_TREE.and(Conditions::HAS_PATH),
    ),
    ("tree.new_file", Conditions::HAS_TREE),
    ("tree.new_folder", Conditions::HAS_TREE),
    ("tree.rename", Conditions::HAS_TREE),
    ("tree.rename_many", Conditions::HAS_TREE),
    ("tree.parent", Conditions::HAS_TREE),
    ("tree.set_root", Conditions::HAS_TREE),
    ("tree.delete", Conditions::HAS_TREE),
    ("tree.cut", Conditions::HAS_TREE),
    ("tree.copy", Conditions::HAS_TREE),
    ("tree.paste", Conditions::HAS_TREE),
    ("tree.move", Conditions::HAS_TREE),
    ("tree.drives", Conditions::HAS_TREE),
    ("tree.context_menu", Conditions::HAS_TREE),
    ("tree.duplicate", Conditions::HAS_TREE),
    ("tree.copy_path", Conditions::HAS_TREE),
    ("tree.copy_path_full", Conditions::HAS_TREE),
    ("tree.copy_path_relative", Conditions::HAS_TREE),
    ("tree.copy_name", Conditions::HAS_TREE),
    ("tree.collapse_all", Conditions::HAS_TREE),
    ("tree.wider", Conditions::HAS_TREE),
    ("tree.narrower", Conditions::HAS_TREE),
    ("tree.mark", Conditions::HAS_TREE),
    ("tree.mark_up", Conditions::HAS_TREE),
    ("tree.mark_down", Conditions::HAS_TREE),
    ("tree.mark_all", Conditions::HAS_TREE),
    ("tree.unmark_all", Conditions::HAS_TREE),
    ("tree.peek", Conditions::HAS_TREE),
    ("tree.undo", Conditions::HAS_TREE),
    (
        "tree.reveal_in_os",
        Conditions::HAS_TREE.and(Conditions::DESKTOP),
    ),
    (
        "tree.open_with_default",
        Conditions::HAS_TREE.and(Conditions::DESKTOP),
    ),
    ("tree.info", Conditions::HAS_TREE),
    ("tree.compare", Conditions::HAS_TREE),
    ("tree.sort", Conditions::HAS_TREE),
    ("tree.sort_name", Conditions::HAS_TREE),
    ("tree.sort_kind", Conditions::HAS_TREE),
    ("tree.sort_modified", Conditions::HAS_TREE),
    ("tree.sort_size", Conditions::HAS_TREE),
    ("tree.sort_reverse", Conditions::HAS_TREE),
    ("tree.back", Conditions::HAS_TREE),
    ("tree.forward", Conditions::HAS_TREE),
    ("tree.bookmarks", Conditions::HAS_TREE),
    ("tree.add_bookmark", Conditions::HAS_TREE),
    ("tree.remove_bookmark", Conditions::HAS_TREE),
    (
        "tree.git_stage",
        Conditions::HAS_TREE.and(Conditions::HAS_REPO),
    ),
    (
        "tree.git_unstage",
        Conditions::HAS_TREE.and(Conditions::HAS_REPO),
    ),
    (
        "tree.git_discard",
        Conditions::HAS_TREE.and(Conditions::HAS_REPO),
    ),
    ("search.in_project", Conditions::HAS_ROOT),
    ("workspace.trust", Conditions::HAS_ROOT),
    ("workspace.untrust", Conditions::HAS_ROOT),
    ("git.changes", Conditions::HAS_REPO),
    ("git.stage", Conditions::HAS_REPO),
    ("git.unstage", Conditions::HAS_REPO),
    (
        "git.stage_hunk",
        Conditions::HAS_REPO.and(Conditions::IN_DIFF),
    ),
    (
        "git.unstage_hunk",
        Conditions::HAS_REPO.and(Conditions::IN_DIFF),
    ),
    ("git.commit", Conditions::HAS_REPO),
    ("git.commit_confirm", Conditions::HAS_REPO),
    ("git.open_change", Conditions::HAS_REPO),
    ("git.commit_no_verify", Conditions::HAS_REPO),
    ("git.fetch", Conditions::HAS_REPO),
    ("git.push", Conditions::HAS_REPO),
    ("git.cancel", Conditions::HAS_REPO),
    // v0.6.0 (05 §2.8.1、ADR-0074)
    ("git.branches", Conditions::HAS_REPO),
    ("git.branch_create", Conditions::HAS_REPO),
    ("git.switch", Conditions::HAS_REPO),
    ("git.branch_rename", Conditions::HAS_REPO),
    ("git.branch_delete", Conditions::HAS_REPO),
    ("git.pull", Conditions::HAS_REPO),
    ("git.push_force", Conditions::HAS_REPO),
    ("git.merge", Conditions::HAS_REPO),
    ("git.merge_no_ff", Conditions::HAS_REPO),
    ("git.merge_squash", Conditions::HAS_REPO),
    (
        "git.continue",
        Conditions::HAS_REPO.and(Conditions::GIT_OPERATION),
    ),
    (
        "git.abort",
        Conditions::HAS_REPO.and(Conditions::GIT_OPERATION),
    ),
    (
        "git.skip",
        Conditions::HAS_REPO.and(Conditions::GIT_OPERATION),
    ),
    ("git.merge_selected", Conditions::HAS_REPO),
    ("git.stash", Conditions::HAS_REPO),
    ("git.stash_include_untracked", Conditions::HAS_REPO),
    ("git.stashes", Conditions::HAS_REPO),
    ("git.stash_apply", Conditions::HAS_REPO),
    ("git.stash_pop", Conditions::HAS_REPO),
    ("git.stash_drop", Conditions::HAS_REPO),
    ("git.discard", Conditions::HAS_REPO),
    ("git.discard_all", Conditions::HAS_REPO),
    ("git.commit_amend", Conditions::HAS_REPO),
    ("git.stage_all", Conditions::HAS_REPO),
    ("git.unstage_all", Conditions::HAS_REPO),
    ("git.clean", Conditions::HAS_REPO),
    ("git.ignore", Conditions::HAS_REPO),
    ("git.take_ours_file", Conditions::HAS_REPO),
    ("git.take_theirs_file", Conditions::HAS_REPO),
    ("git.compare_conflict", Conditions::HAS_REPO),
    ("git.stash_show", Conditions::HAS_REPO),
    // v0.6.1 (05 §2.8.1、ADR-0074)
    ("git.log", Conditions::HAS_REPO),
    (
        "git.log_file",
        Conditions::HAS_REPO.and(Conditions::HAS_PATH),
    ),
    ("git.log_filter", Conditions::HAS_REPO),
    ("git.log_open", Conditions::HAS_REPO),
    ("git.checkout_revision", Conditions::HAS_REPO),
    ("git.diff_with_revision", Conditions::HAS_REPO),
    ("git.compare_revisions", Conditions::HAS_REPO),
    ("git.blame", Conditions::HAS_REPO.and(Conditions::HAS_PATH)),
    ("git.blame_open_commit", Conditions::HAS_REPO),
    (
        "git.stage_lines",
        Conditions::HAS_REPO.and(Conditions::IN_DIFF),
    ),
    (
        "git.unstage_lines",
        Conditions::HAS_REPO.and(Conditions::IN_DIFF),
    ),
    ("diff.toggle_ignore_whitespace", Conditions::IN_DIFF),
    // v0.6.2 (05 §2.8.1、ADR-0081)
    ("git.tags", Conditions::HAS_REPO),
    ("git.tag_create", Conditions::HAS_REPO),
    ("git.tag_delete", Conditions::HAS_REPO),
    ("git.tag_push", Conditions::HAS_REPO),
    ("git.tag_delete_remote", Conditions::HAS_REPO),
    ("git.tag_show", Conditions::HAS_REPO),
    ("git.remotes", Conditions::HAS_REPO),
    ("git.remote_add", Conditions::HAS_REPO),
    ("git.remote_remove", Conditions::HAS_REPO),
    ("git.remote_rename", Conditions::HAS_REPO),
    ("git.remote_set_url", Conditions::HAS_REPO),
    ("git.fetch_all", Conditions::HAS_REPO),
    ("git.submodule_update", Conditions::HAS_REPO),
    ("git.submodule_add", Conditions::HAS_REPO),
    ("git.set_identity", Conditions::HAS_REPO),
    ("git.rebase", Conditions::HAS_REPO),
    ("git.rebase_interactive", Conditions::HAS_REPO),
    ("git.rebase_todo_confirm", Conditions::HAS_REPO),
    ("git.todo_pick", Conditions::HAS_REPO),
    ("git.todo_reword", Conditions::HAS_REPO),
    ("git.todo_edit", Conditions::HAS_REPO),
    ("git.todo_squash", Conditions::HAS_REPO),
    ("git.todo_fixup", Conditions::HAS_REPO),
    ("git.todo_drop", Conditions::HAS_REPO),
    ("git.todo_cycle", Conditions::HAS_REPO),
    ("git.todo_move_up", Conditions::HAS_REPO),
    ("git.todo_move_down", Conditions::HAS_REPO),
    ("git.todo_undo", Conditions::HAS_REPO),
    ("git.todo_show", Conditions::HAS_REPO),
    ("git.todo_cancel", Conditions::HAS_REPO),
    ("git.cherry_pick", Conditions::HAS_REPO),
    ("git.revert", Conditions::HAS_REPO),
    ("git.reset", Conditions::HAS_REPO),
    ("git.undo_last_commit", Conditions::HAS_REPO),
    // v0.6.7
    ("git.reflog", Conditions::HAS_REPO),
    ("git.worktrees", Conditions::HAS_REPO),
    ("git.worktree_add", Conditions::HAS_REPO),
    ("git.worktree_open", Conditions::HAS_REPO),
    ("git.worktree_remove", Conditions::HAS_REPO),
    ("git.worktree_lock", Conditions::HAS_REPO),
    ("git.worktree_prune", Conditions::HAS_REPO),
    ("git.bisect", Conditions::HAS_REPO),
    ("git.bisect_start", Conditions::HAS_REPO),
    ("git.bisect_good", Conditions::HAS_REPO),
    ("git.bisect_bad", Conditions::HAS_REPO),
    ("git.bisect_skip", Conditions::HAS_REPO),
    ("git.bisect_reset", Conditions::HAS_REPO),
    ("git.patch_create", Conditions::HAS_REPO),
    ("git.patch_from_changes", Conditions::HAS_REPO),
    ("git.patch_apply", Conditions::HAS_REPO),
    ("git.sparse", Conditions::HAS_REPO),
    ("git.sparse_toggle", Conditions::HAS_REPO),
    ("git.sparse_expand", Conditions::HAS_REPO),
    ("git.sparse_apply", Conditions::HAS_REPO),
    ("git.sparse_disable", Conditions::HAS_REPO),
    ("git.sparse_cancel", Conditions::HAS_REPO),
    ("git.lfs", Conditions::HAS_REPO),
    ("git.lfs_open", Conditions::HAS_REPO),
    ("git.lfs_lock", Conditions::HAS_REPO),
    ("git.lfs_unlock", Conditions::HAS_REPO),
    ("git.lfs_locks", Conditions::HAS_REPO),
    ("git.lfs_track", Conditions::HAS_REPO),
    ("git.lfs_untrack", Conditions::HAS_REPO),
    ("git.lfs_pull", Conditions::HAS_REPO),
    ("git.lfs_install", Conditions::HAS_REPO),
    ("git.lfs_prune", Conditions::HAS_REPO),
    ("conflict.next", Conditions::HAS_REPO),
    ("conflict.previous", Conditions::HAS_REPO),
    ("conflict.take_ours", Conditions::HAS_REPO),
    ("conflict.take_theirs", Conditions::HAS_REPO),
    ("conflict.take_both", Conditions::HAS_REPO),
    ("conflict.take_base", Conditions::HAS_REPO),
];

fn builtin_when(id: &str) -> Conditions {
    WHEN.iter()
        .find(|(i, _)| *i == id)
        .map_or(Conditions::NONE, |(_, c)| *c)
}

const ENCODING_ARGS: &str =
    r#"{"type":"object","properties":{"encoding":{"type":"string"}},"required":["encoding"]}"#;
const SAVE_ENCODING_ARGS: &str = r#"{"type":"object","properties":{"encoding":{"type":"string"},"bom":{"type":"boolean"}},"required":["encoding"]}"#;
const EOL_ARGS: &str = r#"{"type":"object","properties":{"eol":{"enum":["crlf","lf","cr"]},"align":{"type":"boolean"}}}"#;
const OPEN_ARGS: &str = r#"{"type":"object","properties":{"path":{"type":"string"},"encoding":{"type":"string"},"background":{"type":"boolean"},"line":{"type":"integer"},"column":{"type":"integer"},"follow":{"type":"boolean"}}}"#;
const PROJECT_ARGS: &str =
    r#"{"type":"object","properties":{"query":{"type":"string"},"files":{"type":"string"}}}"#;
const FOLD_ARGS: &str = r#"{"type":"object","properties":{"line":{"type":"integer","minimum":0},"view":{"type":"integer"}}}"#;
const GOTO_ARGS: &str = r#"{"type":"object","properties":{"line":{"type":"integer","minimum":1},"column":{"type":"integer","minimum":1}}}"#;
const CONVERT_ARGS: &str = r#"{"type":"object","properties":{"encoding":{"type":"string"},"eol":{"enum":["keep","crlf","lf","cr"]},"files":{"type":"string"}}}"#;
const PATH_ARGS: &str = r#"{"type":"object","properties":{"path":{"type":"string"}}}"#;
const TEXT_ARGS: &str =
    r#"{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}"#;
const APPLY_ARGS: &str = r#"{"type":"object","properties":{"version":{"type":"integer"},"edits":{"type":"array","items":{"type":"object","properties":{"start":{"type":"integer"},"end":{"type":"integer"},"text":{"type":"string"}},"required":["start","end","text"]}}},"required":["version","edits"]}"#;
const LANGUAGE_ARGS: &str = r#"{"type":"object","properties":{"language":{"type":"string"}}}"#;
const THEME_ARGS: &str = r#"{"type":"object","properties":{"theme":{"type":"string"}}}"#;
const TABLE_ARGS: &str = r#"{"type":"object","properties":{"delimiter":{"type":"string"}}}"#;
const TAB_ARGS: &str =
    r#"{"type":"object","properties":{"view":{"type":"integer"}},"required":["view"]}"#;
const WIDTH_ARGS: &str =
    r#"{"type":"object","properties":{"width":{"type":"integer"}},"required":["width"]}"#;
const SPLIT_ARGS: &str = r#"{"type":"object","properties":{"path":{"type":"array","items":{"type":"integer"}},"index":{"type":"integer"},"permille":{"type":"integer"}},"required":["path","index","permille"]}"#;
const TASK_ARGS: &str = r#"{"type":"object","properties":{"name":{"type":"string"}}}"#;
const SNIPPET_ARGS: &str = r#"{"type":"object","properties":{"prefix":{"type":"string"}}}"#;
const TIMES_ARGS: &str =
    r#"{"type":"object","properties":{"times":{"type":"integer","minimum":1,"maximum":10000}}}"#;
const COMMAND_ARGS: &str = r#"{"type":"object","properties":{"command":{"type":"string"}}}"#;
const FIND_ARGS: &str = r#"{"type":"object","properties":{"query":{"type":"string"},"case":{"type":"boolean"},"word":{"type":"boolean"},"regex":{"type":"boolean"},"replacement":{"type":"string"}}}"#;

use MenuGroupId::{
    Edit as ME, File as MF, Git as MG, Help as MH, Run as MR, Search as MS, Tree as MT, View as MV,
};

/// v0.1 のコマンド (05 §3.3)。並び順がメニューとヘルプの順になる。
const BUILTINS: &[Builtin] = &[
    // ファイル
    ("file.new", Some(MF), None, true),
    ("file.open", Some(MF), Some(OPEN_ARGS), true),
    ("file.find", Some(MF), None, true),
    ("file.recent", Some(MF), None, true),
    ("file.save", Some(MF), None, true),
    ("file.save_as", Some(MF), Some(PATH_ARGS), true),
    ("file.save_all", Some(MF), None, true),
    ("file.reload", Some(MF), None, true),
    ("file.history", Some(MF), None, true),
    ("file.convert_folder", Some(MF), Some(CONVERT_ARGS), true),
    (
        "file.reopen_with_encoding",
        Some(MF),
        Some(ENCODING_ARGS),
        true,
    ),
    (
        "file.set_save_encoding",
        Some(MF),
        Some(SAVE_ENCODING_ARGS),
        true,
    ),
    ("file.choose_encoding", None, None, true),
    ("file.set_eol", Some(MF), Some(EOL_ARGS), true),
    ("file.cancel_load", Some(MF), None, true),
    ("file.enable_editing", Some(MF), None, true),
    ("file.open_folder", Some(MF), Some(PATH_ARGS), true),
    ("settings.open", Some(MF), None, true),
    ("settings.open_keymap", Some(MF), None, true),
    ("settings.reload", Some(MF), None, true),
    ("workspace.trust", Some(MF), None, true),
    ("workspace.untrust", Some(MF), None, true),
    ("tab.close", Some(MF), None, true),
    ("tab.close_others", Some(MF), None, true),
    ("tab.reopen_closed", Some(MF), None, true),
    ("tab.activate", None, Some(TAB_ARGS), false),
    ("app.quit", Some(MF), None, true),
    // 編集
    ("edit.undo", Some(ME), None, true),
    ("edit.redo", Some(ME), None, true),
    ("edit.cut", Some(ME), None, true),
    ("edit.copy", Some(ME), None, true),
    ("edit.paste", Some(ME), None, true),
    ("edit.select_all", Some(ME), None, true),
    // 複数カーソル (v0.5。04 §2.2)
    ("selection.add_next_match", Some(ME), None, true),
    ("selection.select_all_matches", Some(ME), None, true),
    ("selection.toggle_column", Some(ME), None, true),
    ("cursor.add_above", Some(ME), None, true),
    ("cursor.add_below", Some(ME), None, true),
    ("edit.indent", Some(ME), None, true),
    ("edit.outdent", Some(ME), None, true),
    ("edit.toggle_comment", Some(ME), None, true),
    ("edit.duplicate_lines_down", Some(ME), None, true),
    ("edit.duplicate_lines_up", Some(ME), None, true),
    ("edit.move_lines_up", Some(ME), None, true),
    ("edit.move_lines_down", Some(ME), None, true),
    ("edit.delete_lines", Some(ME), None, true),
    ("edit.join_lines", Some(ME), None, true),
    ("edit.sort_lines_ascending", Some(ME), None, true),
    ("edit.sort_lines_descending", Some(ME), None, true),
    ("edit.remove_duplicate_lines", Some(ME), None, true),
    ("edit.to_uppercase", Some(ME), None, true),
    ("edit.to_lowercase", Some(ME), None, true),
    ("edit.to_halfwidth", Some(ME), None, true),
    ("edit.to_fullwidth", Some(ME), None, true),
    ("edit.to_fullwidth_katakana", Some(ME), None, true),
    ("edit.to_katakana", Some(ME), None, true),
    ("edit.to_hiragana", Some(ME), None, true),
    // v0.6.22 (04 §2.10)
    ("edit.to_unicode_escape", Some(ME), None, true),
    ("edit.from_unicode_escape", Some(ME), None, true),
    ("edit.filter_command", Some(ME), Some(COMMAND_ARGS), true),
    ("snippet.insert", Some(ME), Some(SNIPPET_ARGS), true),
    ("snippet.edit", Some(ME), None, true),
    // キー操作の記録と再生 (v0.6.21。04 §2.8)
    ("macro.toggle_record", Some(ME), None, true),
    ("macro.play", Some(ME), None, true),
    ("macro.play_times", Some(ME), Some(TIMES_ARGS), true),
    ("snippet.next", None, None, false),
    ("snippet.previous", None, None, false),
    ("snippet.end", None, None, false),
    ("edit.newline", None, None, true),
    ("edit.delete_backward", None, None, true),
    ("edit.delete_forward", None, None, true),
    ("edit.delete_word_backward", None, None, true),
    ("edit.delete_word_forward", None, None, true),
    ("edit.insert_text", None, Some(TEXT_ARGS), false),
    ("edit.apply", None, Some(APPLY_ARGS), false),
    // 検索
    ("search.find", Some(MS), Some(FIND_ARGS), true),
    ("search.replace", Some(MS), Some(FIND_ARGS), true),
    ("search.next", Some(MS), None, true),
    ("search.previous", Some(MS), None, true),
    ("search.replace_one", None, None, true),
    ("search.replace_all", Some(MS), None, true),
    ("search.toggle_case", None, None, true),
    ("search.toggle_word", None, None, true),
    ("search.toggle_width_insensitive", None, None, true),
    ("search.toggle_regex", None, None, true),
    ("search.toggle_in_selection", None, None, true),
    ("search.extract_lines", Some(MS), None, true),
    ("search.toggle_invert", None, None, true),
    ("search.in_project", Some(MS), Some(PROJECT_ARGS), true),
    ("cursor.goto_line", Some(MS), Some(GOTO_ARGS), true),
    ("cursor.matching_bracket", Some(MS), None, true),
    ("search.cancel_project", Some(MS), None, true),
    ("search.replace_in_project", Some(MS), None, true),
    ("search.replace_in_project_apply", Some(MS), None, true),
    ("search.toggle_replace_line", None, None, true),
    ("search.next_unencodable", Some(MS), None, true),
    ("search.open_result", None, None, false),
    ("search.toggle_include_ignored", None, None, true),
    // 表示
    // 見つけやすいように「表示」の最初に置く (ADR-0089)
    ("view.set_theme", Some(MV), Some(THEME_ARGS), true),
    ("diff.with_saved", Some(MV), None, true),
    ("diff.with_file", Some(MV), Some(PATH_ARGS), true),
    ("diff.next_hunk", Some(MV), None, true),
    ("diff.previous_hunk", Some(MV), None, true),
    ("diff.apply_hunk", Some(MV), None, true),
    ("diff.revert_hunk", Some(MV), None, true),
    ("diff.take_left", Some(MV), None, true),
    ("diff.take_right", Some(MV), None, true),
    ("diff.refresh", Some(MV), None, true),
    ("diff.toggle_ignore_whitespace", Some(MV), None, true),
    ("diff.with_document", Some(MV), Some(PATH_ARGS), true),
    ("diff.toggle_layout", Some(MV), None, true),
    ("diff.with_clipboard", Some(MV), None, true),
    ("view.char_info", Some(MV), None, true),
    ("view.check_characters", Some(MV), None, true),
    ("view.count_characters", Some(MV), None, true),
    ("view.notices", Some(MV), None, true),
    ("view.close_diff", Some(MV), None, true),
    ("tab.next", Some(MV), None, true),
    ("tab.previous", Some(MV), None, true),
    ("view.split_right", Some(MV), None, true),
    ("view.split_down", Some(MV), None, true),
    ("view.focus_next", Some(MV), None, true),
    ("view.focus_previous", Some(MV), None, true),
    ("view.close_pane", Some(MV), None, true),
    ("view.pane_wider", Some(MV), None, true),
    ("view.pane_narrower", Some(MV), None, true),
    ("view.pane_taller", Some(MV), None, true),
    ("view.pane_shorter", Some(MV), None, true),
    ("view.equalize_panes", Some(MV), None, true),
    ("view.set_split", None, Some(SPLIT_ARGS), false),
    ("view.toggle_table", Some(MV), Some(TABLE_ARGS), true),
    ("table.insert_row", Some(MV), None, true),
    ("table.insert_column_right", Some(MV), None, true),
    ("table.insert_column_left", Some(MV), None, true),
    ("table.delete_column", Some(MV), None, true),
    ("table.next_irregular", Some(MV), None, true),
    ("table.previous_irregular", Some(MV), None, true),
    ("table.next_cell", None, None, true),
    ("table.previous_cell", None, None, true),
    ("table.cell_below", None, None, true),
    ("chars.toggle", None, None, true),
    ("chars.open", None, None, true),
    ("chars.apply", None, None, true),
    ("view.toggle_wrap", Some(MV), None, true),
    ("view.toggle_fold", Some(MV), Some(FOLD_ARGS), true),
    ("view.fold_all", Some(MV), None, true),
    ("view.unfold_all", Some(MV), None, true),
    ("view.toggle_whitespace", Some(MV), None, true),
    ("view.toggle_follow", Some(MV), None, true),
    ("view.set_language", Some(MV), Some(LANGUAGE_ARGS), true),
    ("view.actions", None, None, true),
    ("list.refresh", None, None, false),
    ("list.close", None, None, false),
    // Git (v0.6 でメニュー「Git」に移す。ADR-0075)
    ("git.changes", Some(MG), None, true),
    ("git.commit", Some(MG), None, true),
    ("git.commit_amend", Some(MG), None, true),
    ("git.fetch", Some(MG), None, true),
    ("git.pull", Some(MG), None, true),
    ("git.push", Some(MG), None, true),
    ("git.log", Some(MG), None, true),
    ("git.branches", Some(MG), None, true),
    ("git.branch_create", Some(MG), None, true),
    ("git.switch", Some(MG), None, true),
    ("git.merge", Some(MG), None, true),
    ("git.stash", Some(MG), None, true),
    ("git.stashes", Some(MG), None, true),
    ("git.continue", Some(MG), None, true),
    ("git.abort", Some(MG), None, true),
    ("git.more", Some(MG), None, true),
    // メニューには出さず、パレットと `git.more` から使う (ADR-0077)
    ("git.stage", None, None, true),
    ("git.unstage", None, None, true),
    ("git.stage_all", None, None, true),
    ("git.unstage_all", None, None, true),
    ("git.stage_hunk", None, None, true),
    ("git.unstage_hunk", None, None, true),
    ("git.push_force", None, None, true),
    ("git.merge_no_ff", None, None, true),
    ("git.merge_squash", None, None, true),
    ("git.skip", None, None, true),
    ("git.stash_include_untracked", None, None, true),
    ("git.discard", None, None, true),
    ("git.discard_all", None, None, true),
    ("git.clean", None, None, true),
    ("git.ignore", None, None, true),
    ("git.take_ours_file", None, None, true),
    ("git.take_theirs_file", None, None, true),
    ("git.compare_conflict", None, None, true),
    ("git.merge_selected", None, None, false),
    ("git.commit_confirm", None, None, true),
    ("git.commit_no_verify", None, None, true),
    ("git.cancel", None, None, true),
    ("git.branch_rename", None, None, true),
    ("git.branch_delete", None, None, true),
    ("git.stash_apply", None, None, true),
    ("git.stash_pop", None, None, true),
    ("git.stash_drop", None, None, true),
    ("git.open_change", None, None, false),
    ("git.stash_show", None, None, false),
    // v0.6.1 (05 §2.8.1)
    ("git.log_file", None, None, true),
    ("git.log_filter", None, None, true),
    ("git.log_open", None, None, false),
    ("git.checkout_revision", None, None, true),
    ("git.diff_with_revision", None, None, true),
    ("git.compare_revisions", None, None, true),
    ("git.blame", None, None, true),
    ("git.blame_open_commit", None, None, true),
    ("git.stage_lines", None, None, true),
    ("git.unstage_lines", None, None, true),
    // v0.6.2 (05 §2.8.1)
    ("git.tags", None, None, true),
    ("git.tag_create", None, None, true),
    ("git.tag_delete", None, None, true),
    ("git.tag_push", None, None, true),
    ("git.tag_delete_remote", None, None, true),
    ("git.tag_show", None, None, false),
    ("git.remotes", None, None, true),
    ("git.remote_add", None, None, true),
    ("git.remote_remove", None, None, true),
    ("git.remote_rename", None, None, true),
    ("git.remote_set_url", None, None, true),
    ("git.fetch_all", None, None, true),
    ("git.clone", None, None, true),
    ("git.init", None, None, true),
    ("git.submodule_update", None, None, true),
    ("git.submodule_add", None, None, true),
    ("git.set_identity", None, None, true),
    ("git.rebase", None, None, true),
    ("git.rebase_interactive", None, None, true),
    ("git.rebase_todo_confirm", None, None, true),
    ("git.todo_pick", None, None, true),
    ("git.todo_reword", None, None, true),
    ("git.todo_edit", None, None, true),
    ("git.todo_squash", None, None, true),
    ("git.todo_fixup", None, None, true),
    ("git.todo_drop", None, None, true),
    ("git.todo_cycle", None, None, true),
    ("git.todo_move_up", None, None, true),
    ("git.todo_move_down", None, None, true),
    ("git.todo_undo", None, None, true),
    ("git.todo_show", None, None, true),
    ("git.todo_cancel", None, None, true),
    ("git.cherry_pick", None, None, true),
    ("git.revert", None, None, true),
    ("git.reset", None, None, true),
    ("git.undo_last_commit", None, None, true),
    // v0.6.7 (ADR-0086)
    ("git.clone_partial", None, None, true),
    ("git.reflog", None, None, true),
    ("git.worktrees", None, None, true),
    ("git.worktree_add", None, None, true),
    ("git.worktree_open", None, None, false),
    ("git.worktree_remove", None, None, true),
    ("git.worktree_lock", None, None, true),
    ("git.worktree_prune", None, None, true),
    ("git.bisect", None, None, true),
    ("git.bisect_start", None, None, true),
    ("git.bisect_good", None, None, true),
    ("git.bisect_bad", None, None, true),
    ("git.bisect_skip", None, None, true),
    ("git.bisect_reset", None, None, true),
    ("git.patch_create", None, None, true),
    ("git.patch_from_changes", None, None, true),
    ("git.patch_apply", None, None, true),
    ("git.sparse", None, None, true),
    ("git.sparse_toggle", None, None, false),
    ("git.sparse_expand", None, None, false),
    ("git.sparse_apply", None, None, true),
    ("git.sparse_disable", None, None, true),
    ("git.sparse_cancel", None, None, false),
    ("git.lfs", None, None, true),
    ("git.lfs_open", None, None, false),
    ("git.lfs_lock", None, None, true),
    ("git.lfs_unlock", None, None, true),
    ("git.lfs_locks", None, None, true),
    ("git.lfs_track", None, None, true),
    ("git.lfs_untrack", None, None, true),
    ("git.lfs_pull", None, None, true),
    ("git.lfs_install", None, None, true),
    ("git.lfs_prune", None, None, true),
    ("conflict.next", None, None, true),
    ("conflict.previous", None, None, true),
    ("conflict.take_ours", None, None, true),
    ("conflict.take_theirs", None, None, true),
    ("conflict.take_both", None, None, true),
    ("conflict.take_base", None, None, true),
    ("lsp.next_diagnostic", Some(MV), None, true),
    ("lsp.previous_diagnostic", Some(MV), None, true),
    ("lsp.diagnostics", Some(MV), None, true),
    ("lsp.status", None, None, true),
    ("lsp.restart", None, None, true),
    ("lsp.stop", None, None, true),
    ("lsp.complete", Some(ME), None, true),
    ("lsp.hover", Some(MV), None, true),
    ("lsp.goto_definition", Some(MV), None, true),
    ("lsp.goto_implementation", Some(MV), None, true),
    ("lsp.goto_type_definition", Some(MV), None, true),
    ("lsp.references", Some(MV), None, true),
    ("lsp.rename", Some(ME), None, true),
    // 整形、コードアクション、引数の案内、シンボル (v0.6.14。04 §11.3.1、ADR-0094)
    ("lsp.format", Some(ME), None, true),
    ("lsp.format_selection", Some(ME), None, true),
    ("lsp.code_action", Some(ME), None, true),
    ("lsp.organize_imports", Some(ME), None, true),
    ("lsp.signature_help", Some(MV), None, true),
    ("lsp.document_symbols", Some(MV), None, true),
    ("lsp.workspace_symbols", Some(MV), None, true),
    ("cursor.back", Some(MV), None, true),
    ("cursor.forward", Some(MV), None, true),
    // 補完の一覧とホバーの中の操作 (一覧には出さない)
    ("lsp.completion_next", None, None, false),
    ("lsp.completion_page_up", None, None, false),
    ("lsp.completion_page_down", None, None, false),
    ("lsp.completion_previous", None, None, false),
    ("lsp.completion_accept", None, None, false),
    ("lsp.popup_close", None, None, false),
    ("lsp.hover_page_down", None, None, false),
    ("lsp.hover_page_up", None, None, false),
    ("github.sign_in", Some(MF), None, true),
    ("github.sign_out", Some(MF), None, true),
    ("github.status", None, None, true),
    // ツリー (メニューの並びは TREE_MENU。v0.6.5 で見出し「ツリー」へ移した。ADR-0084)
    ("tree.toggle", Some(MT), None, true),
    ("tree.reveal_active", Some(MT), None, true),
    ("tree.refresh", Some(MT), None, true),
    ("tree.parent", Some(MT), None, true),
    ("tree.set_root", Some(MT), None, true),
    ("tree.new_file", Some(MT), None, true),
    ("tree.new_folder", Some(MT), None, true),
    ("tree.rename", Some(MT), None, true),
    ("tree.rename_many", Some(MT), None, true),
    ("tree.rename_apply", None, None, true),
    ("tree.delete", Some(MT), None, true),
    ("tree.cut", Some(MT), None, true),
    ("tree.copy", Some(MT), None, true),
    ("tree.paste", Some(MT), None, true),
    ("tree.move", Some(MT), Some(PATH_ARGS), true),
    ("tree.drives", Some(MT), None, true),
    ("tree.context_menu", None, None, true),
    ("tree.duplicate", Some(MT), None, true),
    ("tree.copy_path", Some(MT), None, true),
    ("tree.copy_path_full", None, None, true),
    ("tree.copy_path_relative", None, None, true),
    ("tree.copy_name", None, None, true),
    ("tree.toggle_ignored", Some(MT), None, true),
    ("tree.toggle_hidden", Some(MT), None, true),
    ("tree.collapse_all", Some(MT), None, true),
    ("tree.wider", None, None, true),
    ("tree.narrower", None, None, true),
    ("tree.set_width", None, Some(WIDTH_ARGS), false),
    ("tree.more", Some(MT), None, true),
    // v0.6.5 (05 §2.7.1)
    ("tree.mark", Some(MT), None, true),
    ("tree.mark_up", None, None, true),
    ("tree.mark_down", None, None, true),
    ("tree.mark_all", Some(MT), None, true),
    ("tree.unmark_all", Some(MT), None, true),
    ("tree.peek", None, None, true),
    ("tree.undo", Some(MT), None, true),
    ("tree.stop", Some(MT), None, true),
    // v0.6.5 (05 §2.7.1)
    ("tree.reveal_in_os", Some(MT), None, true),
    ("tree.open_with_default", Some(MT), None, true),
    ("tree.info", Some(MT), None, true),
    ("tree.sort", Some(MT), None, true),
    ("tree.sort_name", None, None, true),
    ("tree.sort_kind", None, None, true),
    ("tree.sort_modified", None, None, true),
    ("tree.sort_size", None, None, true),
    ("tree.sort_reverse", None, None, true),
    ("tree.back", Some(MT), None, true),
    ("tree.forward", Some(MT), None, true),
    ("tree.bookmarks", Some(MT), None, true),
    ("tree.add_bookmark", Some(MT), None, true),
    ("tree.remove_bookmark", Some(MT), None, true),
    // v0.6.5 (05 §2.7.1)
    ("tree.compare", Some(MT), None, true),
    ("tree.compare_open", None, None, false),
    ("tree.compare_toggle_same", None, None, false),
    ("tree.compare_refresh", None, None, false),
    ("tree.compare_stop", None, None, false),
    ("tree.git_stage", Some(MT), None, true),
    ("tree.git_unstage", Some(MT), None, true),
    ("tree.git_discard", Some(MT), None, true),
    ("tree.open", None, None, false),
    ("tree.expand", None, None, false),
    ("tree.collapse", None, None, false),
    ("tree.up", None, None, false),
    ("tree.down", None, None, false),
    ("tree.page_up", None, None, false),
    ("tree.page_down", None, None, false),
    ("tree.home", None, None, false),
    ("tree.end", None, None, false),
    ("tree.leave", None, None, false),
    // 実行 (v0.6.16。05 §7.1.1、ADR-0096)
    ("task.run", Some(MR), Some(TASK_ARGS), true),
    ("task.run_command", Some(MR), Some(COMMAND_ARGS), true),
    ("task.rerun", Some(MR), None, true),
    ("task.stop", Some(MR), None, true),
    ("task.show_output", Some(MR), None, true),
    ("task.next_result", Some(MR), None, true),
    ("task.previous_result", Some(MR), None, true),
    ("task.edit", Some(MR), None, true),
    ("task.open_result", None, None, true),
    ("palette.open", Some(MV), None, true),
    ("palette.accept", None, None, false),
    ("palette.cancel", None, None, false),
    ("palette.next", None, None, false),
    ("palette.page_up", None, None, false),
    ("palette.page_down", None, None, false),
    ("palette.previous", None, None, false),
    ("palette.delete_backward", None, None, false),
    ("palette.cursor_left", None, None, false),
    ("palette.cursor_right", None, None, false),
    ("palette.cursor_start", None, None, false),
    ("palette.cursor_end", None, None, false),
    ("palette.word_left", None, None, false),
    ("palette.word_right", None, None, false),
    ("palette.select_left", None, None, false),
    ("palette.select_right", None, None, false),
    ("palette.select_start", None, None, false),
    ("palette.select_end", None, None, false),
    ("palette.select_word_left", None, None, false),
    ("palette.select_word_right", None, None, false),
    ("palette.delete_forward", None, None, false),
    ("palette.delete_word_backward", None, None, false),
    ("palette.delete_word_forward", None, None, false),
    // ヘルプ
    ("help.show", Some(MH), None, true),
    ("help.keys", Some(MH), None, true),
    ("app.check_update", Some(MH), None, true),
    ("help.about", Some(MH), None, true),
    ("menu.open", None, None, true),
    ("menu.open_file", None, None, true),
    ("menu.open_edit", None, None, true),
    ("menu.open_search", None, None, true),
    ("menu.open_view", None, None, true),
    ("menu.open_git", None, None, true),
    ("menu.open_tree", None, None, true),
    ("menu.open_run", None, None, true),
    ("menu.open_help", None, None, true),
    // カーソルと選択
    ("cursor.left", None, None, true),
    ("cursor.right", None, None, true),
    ("cursor.up", None, None, true),
    ("cursor.down", None, None, true),
    ("cursor.line_start", None, None, true),
    ("cursor.line_end", None, None, true),
    ("cursor.page_up", None, None, true),
    ("cursor.page_down", None, None, true),
    ("cursor.word_left", None, None, true),
    ("cursor.word_right", None, None, true),
    ("cursor.doc_start", None, None, true),
    ("cursor.doc_end", None, None, true),
    ("select.left", None, None, true),
    ("select.right", None, None, true),
    ("select.up", None, None, true),
    ("select.down", None, None, true),
    ("select.line_start", None, None, true),
    ("select.line_end", None, None, true),
    ("select.page_up", None, None, true),
    ("select.page_down", None, None, true),
    ("select.word_left", None, None, true),
    ("select.word_right", None, None, true),
    ("select.doc_start", None, None, true),
    ("select.doc_end", None, None, true),
    ("view.cancel", None, None, false),
    // 入力欄、確認、メニューの中の操作 (一覧には出さない)
    ("input.accept", None, None, false),
    ("input.accept_previous", None, None, false),
    ("input.cancel", None, None, false),
    ("input.next_field", None, None, false),
    ("input.prev_field", None, None, false),
    ("input.cursor_left", None, None, false),
    ("input.cursor_right", None, None, false),
    ("input.cursor_start", None, None, false),
    ("input.cursor_end", None, None, false),
    ("input.delete_backward", None, None, false),
    ("input.delete_forward", None, None, false),
    ("input.word_left", None, None, false),
    ("input.word_right", None, None, false),
    ("input.select_left", None, None, false),
    ("input.select_right", None, None, false),
    ("input.select_start", None, None, false),
    ("input.select_end", None, None, false),
    ("input.select_word_left", None, None, false),
    ("input.select_word_right", None, None, false),
    ("input.delete_word_backward", None, None, false),
    ("input.delete_word_forward", None, None, false),
    ("input.candidate_prev", None, None, false),
    ("input.candidate_next", None, None, false),
    ("confirm.prev", None, None, false),
    ("confirm.next", None, None, false),
    ("confirm.first", None, None, false),
    ("confirm.last", None, None, false),
    ("confirm.accept", None, None, false),
    ("confirm.cancel", None, None, false),
    ("menu.left", None, None, false),
    ("menu.right", None, None, false),
    ("menu.up", None, None, false),
    ("menu.down", None, None, false),
    ("menu.page_up", None, None, false),
    ("menu.page_down", None, None, false),
    ("menu.first", None, None, false),
    ("menu.last", None, None, false),
    ("menu.accept", None, None, false),
    ("menu.close", None, None, false),
];

/// メニューで、上に区切り線を引く項目 (v0.6.0。ADR-0077)。
/// メニュー「ツリー」の並び (05 §7.1.1。ADR-0084)。ほかの見出しにある項目も置ける。
pub(crate) const TREE_MENU: &[&str] = &[
    "tree.toggle",
    "tree.reveal_active",
    "tree.new_file",
    "tree.new_folder",
    "tree.rename",
    "tree.rename_many",
    "tree.delete",
    "tree.cut",
    "tree.copy",
    "tree.paste",
    "tree.move",
    "tree.duplicate",
    "tree.copy_path",
    "tree.mark",
    "tree.mark_all",
    "tree.unmark_all",
    "tree.undo",
    "tree.stop",
    "tree.reveal_in_os",
    "tree.open_with_default",
    "tree.info",
    "tree.compare",
    "file.open_folder",
    "tree.parent",
    "tree.set_root",
    "tree.drives",
    "tree.bookmarks",
    "tree.add_bookmark",
    "tree.back",
    "tree.forward",
    "tree.sort",
    "tree.toggle_ignored",
    "tree.toggle_hidden",
    "tree.collapse_all",
    "tree.refresh",
    "tree.more",
];

/// メニュー「ツリー」で、前に区切り線を引く項目。
pub(crate) const TREE_SEPARATORS: &[&str] = &[
    "tree.new_file",
    "tree.mark",
    "tree.reveal_in_os",
    "file.open_folder",
    "tree.toggle_ignored",
    "tree.more",
];

pub(crate) const MENU_SEPARATORS: &[&str] = &[
    "git.fetch",
    "git.log",
    "git.stash",
    "git.continue",
    "git.more",
    "task.show_output",
    "task.edit",
];

/// 既定のキー割り当て (05 §3.3。ADR-0036、ADR-0046)。
const DEFAULT_KEYS: &[(Context, &str, &str)] = &[
    (Context::Editor, "ctrl+s", "file.save"),
    (Context::Editor, "ctrl+shift+s", "file.save_as"),
    (Context::Editor, "ctrl+o", "file.open"),
    (Context::Editor, "ctrl+p", "file.find"),
    (Context::Palette, "ctrl+p", "file.find"),
    (Context::Editor, "ctrl+z", "edit.undo"),
    (Context::Editor, "ctrl+y", "edit.redo"),
    (Context::Editor, "ctrl+shift+z", "edit.redo"),
    (Context::Editor, "ctrl+f", "search.find"),
    (Context::Editor, "ctrl+h", "search.replace"),
    (Context::Editor, "f3", "search.next"),
    (Context::Editor, "shift+f3", "search.previous"),
    (Context::Editor, "ctrl+shift+f", "search.in_project"),
    (Context::Results, "enter", "search.open_result"),
    (Context::Results, "r", "search.replace_in_project"),
    (Context::Results, "space", "search.toggle_replace_line"),
    (
        Context::Results,
        "ctrl+enter",
        "search.replace_in_project_apply",
    ),
    // Ctrl+Enter が届かない端末のため (Linux の多くの端末、tmux。ADR-0066)
    (
        Context::Results,
        "ctrl+d",
        "search.replace_in_project_apply",
    ),
    (Context::Changes, "enter", "git.open_change"),
    (Context::Changes, "space", "git.stage"),
    // 一覧のタブの文字のキー (v0.6.0。ADR-0077)
    (Context::Changes, "a", "git.stage_all"),
    (Context::Changes, "u", "git.unstage_all"),
    (Context::Changes, "d", "git.discard"),
    (Context::Changes, "c", "git.commit"),
    (Context::Changes, "f", "git.fetch"),
    (Context::Changes, "p", "git.pull"),
    (Context::Changes, "h", "git.push"),
    (Context::Changes, "b", "git.branches"),
    (Context::Changes, "s", "git.stash"),
    (Context::Changes, "i", "git.ignore"),
    (Context::Changes, "o", "git.take_ours_file"),
    (Context::Changes, "t", "git.take_theirs_file"),
    (Context::Branches, "enter", "git.switch"),
    (Context::Branches, "f2", "git.branch_rename"),
    (Context::Branches, "delete", "git.branch_delete"),
    (Context::Branches, "n", "git.branch_create"),
    (Context::Branches, "m", "git.merge_selected"),
    (Context::Branches, "f", "git.fetch"),
    (Context::Branches, "p", "git.pull"),
    (Context::Stashes, "enter", "git.stash_show"),
    (Context::Stashes, "delete", "git.stash_drop"),
    (Context::Stashes, "a", "git.stash_apply"),
    (Context::Stashes, "p", "git.stash_pop"),
    (Context::Stashes, "s", "git.stash"),
    (Context::CommitView, "enter", "git.open_change"),
    // 履歴の一覧 (v0.6.1)
    (Context::Log, "enter", "git.log_open"),
    // F はどの Git の一覧でも fetch、/ は探す・絞り込む (v0.6.10。ADR-0089)
    (Context::Log, "/", "git.log_filter"),
    (Context::Log, "f", "git.fetch"),
    (Context::Log, "n", "git.branch_create"),
    (Context::Log, "c", "git.checkout_revision"),
    (Context::Log, "d", "git.diff_with_revision"),
    (Context::Log, "r", "git.compare_revisions"),
    (Context::Log, "t", "git.tag_create"),
    (Context::Log, "p", "git.cherry_pick"),
    (Context::Log, "v", "git.revert"),
    (Context::Log, "x", "git.reset"),
    (Context::Log, "i", "git.rebase_interactive"),
    (Context::RebaseTodo, "ctrl+enter", "git.rebase_todo_confirm"),
    (Context::RebaseTodo, "ctrl+d", "git.rebase_todo_confirm"),
    (Context::RebaseTodo, "p", "git.todo_pick"),
    (Context::RebaseTodo, "r", "git.todo_reword"),
    (Context::RebaseTodo, "e", "git.todo_edit"),
    (Context::RebaseTodo, "s", "git.todo_squash"),
    (Context::RebaseTodo, "f", "git.todo_fixup"),
    (Context::RebaseTodo, "d", "git.todo_drop"),
    (Context::RebaseTodo, "space", "git.todo_cycle"),
    (Context::RebaseTodo, "shift+up", "git.todo_move_up"),
    (Context::RebaseTodo, "shift+down", "git.todo_move_down"),
    (Context::RebaseTodo, "ctrl+k up", "git.todo_move_up"),
    (Context::RebaseTodo, "ctrl+k down", "git.todo_move_down"),
    (Context::RebaseTodo, "ctrl+z", "git.todo_undo"),
    (Context::RebaseTodo, "enter", "git.todo_show"),
    (Context::RebaseTodo, "esc", "git.todo_cancel"),
    // タグと remote の一覧 (v0.6.2。ADR-0081)
    (Context::Tags, "enter", "git.tag_show"),
    (Context::Tags, "n", "git.tag_create"),
    (Context::Tags, "h", "git.tag_push"),
    (Context::Tags, "delete", "git.tag_delete"),
    (Context::Remotes, "n", "git.remote_add"),
    (Context::Remotes, "e", "git.remote_set_url"),
    (Context::Remotes, "f2", "git.remote_rename"),
    (Context::Remotes, "delete", "git.remote_remove"),
    (Context::Remotes, "f", "git.fetch_all"),
    // v0.6.7 (ADR-0086)
    (Context::Log, "b", "git.bisect_start"),
    (Context::Log, "e", "git.patch_create"),
    (Context::Log, "w", "git.worktree_add"),
    (Context::Branches, "w", "git.worktree_add"),
    (Context::Reflog, "enter", "git.log_open"),
    (Context::Reflog, "n", "git.branch_create"),
    (Context::Reflog, "c", "git.checkout_revision"),
    (Context::Reflog, "x", "git.reset"),
    (Context::Reflog, "t", "git.tag_create"),
    (Context::Worktrees, "enter", "git.worktree_open"),
    (Context::Worktrees, "n", "git.worktree_add"),
    (Context::Worktrees, "delete", "git.worktree_remove"),
    (Context::Worktrees, "l", "git.worktree_lock"),
    (Context::Worktrees, "p", "git.worktree_prune"),
    (Context::Bisect, "enter", "git.log_open"),
    (Context::Bisect, "n", "git.bisect_start"),
    (Context::Bisect, "g", "git.bisect_good"),
    (Context::Bisect, "b", "git.bisect_bad"),
    (Context::Bisect, "s", "git.bisect_skip"),
    (Context::Bisect, "x", "git.bisect_reset"),
    (Context::Lfs, "enter", "git.lfs_open"),
    (Context::Lfs, "l", "git.lfs_lock"),
    (Context::Lfs, "u", "git.lfs_unlock"),
    (Context::Lfs, "r", "git.lfs_locks"),
    (Context::Lfs, "t", "git.lfs_track"),
    (Context::Lfs, "delete", "git.lfs_untrack"),
    (Context::Lfs, "p", "git.lfs_pull"),
    (Context::Lfs, "i", "git.lfs_install"),
    (Context::Sparse, "space", "git.sparse_toggle"),
    (Context::Sparse, "enter", "git.sparse_expand"),
    (Context::Sparse, "ctrl+d", "git.sparse_apply"),
    (Context::Sparse, "ctrl+enter", "git.sparse_apply"),
    (Context::Sparse, "x", "git.sparse_disable"),
    (Context::Sparse, "esc", "git.sparse_cancel"),
    (Context::Conflict, "f7", "conflict.next"),
    (Context::Conflict, "shift+f7", "conflict.previous"),
    // Git の入口とメニューの見出し (v0.6.0。ADR-0077)
    (Context::Editor, "ctrl+shift+g", "git.changes"),
    (Context::Commit, "ctrl+enter", "git.commit_confirm"),
    (Context::Commit, "ctrl+d", "git.commit_confirm"),
    (Context::Editor, "ctrl+a", "edit.select_all"),
    (Context::Editor, "ctrl+d", "selection.add_next_match"),
    (
        Context::Editor,
        "ctrl+shift+l",
        "selection.select_all_matches",
    ),
    (Context::Editor, "f8", "lsp.next_diagnostic"),
    (Context::Editor, "shift+f8", "lsp.previous_diagnostic"),
    (Context::Editor, "ctrl+space", "lsp.complete"),
    (Context::Editor, "ctrl+k i", "lsp.hover"),
    (Context::Editor, "f12", "lsp.goto_definition"),
    (Context::Editor, "shift+f12", "lsp.references"),
    (Context::Editor, "f2", "lsp.rename"),
    (Context::Completion, "down", "lsp.completion_next"),
    (Context::Completion, "up", "lsp.completion_previous"),
    (Context::Completion, "enter", "lsp.completion_accept"),
    (Context::Completion, "tab", "lsp.completion_accept"),
    (Context::Completion, "esc", "lsp.popup_close"),
    (Context::Hover, "pagedown", "lsp.hover_page_down"),
    (Context::Hover, "pageup", "lsp.hover_page_up"),
    (Context::Hover, "esc", "lsp.popup_close"),
    (Context::Editor, "ctrl+c", "edit.copy"),
    (Context::Editor, "ctrl+x", "edit.cut"),
    (Context::Editor, "ctrl+v", "edit.paste"),
    (Context::Editor, "f10", "menu.open"),
    (Context::Editor, "alt", "menu.open"),
    (Context::Editor, "f1", "palette.open"),
    (Context::Editor, "ctrl+n", "file.new"),
    (Context::Editor, "ctrl+w", "tab.close"),
    (Context::Editor, "ctrl+f4", "tab.close"),
    (Context::Editor, "ctrl+tab", "tab.next"),
    (Context::Editor, "ctrl+shift+tab", "tab.previous"),
    (Context::Editor, "ctrl+pagedown", "tab.next"),
    (Context::Editor, "ctrl+pageup", "tab.previous"),
    // 端末やキーボードに取られにくい組 (Windows の文書の切り替えの慣例)
    (Context::Editor, "ctrl+f6", "tab.next"),
    (Context::Editor, "ctrl+shift+f6", "tab.previous"),
    (Context::Editor, "f6", "view.focus_next"),
    (Context::Editor, "shift+f6", "view.focus_previous"),
    (Context::Editor, "ctrl+shift+p", "palette.open"),
    (Context::Input, "ctrl+shift+p", "palette.open"),
    // Windows Terminal と多くの Linux の端末で Ctrl+Shift+P が届かないため (ADR-0054)
    (Context::Editor, "ctrl+b", "tree.toggle"),
    (Context::Tree, "ctrl+b", "tree.toggle"),
    (Context::Tree, "up", "tree.up"),
    (Context::Tree, "down", "tree.down"),
    (Context::Tree, "pageup", "tree.page_up"),
    (Context::Tree, "pagedown", "tree.page_down"),
    (Context::Tree, "home", "tree.home"),
    (Context::Tree, "end", "tree.end"),
    (Context::Tree, "right", "tree.expand"),
    (Context::Tree, "left", "tree.collapse"),
    (Context::Tree, "enter", "tree.open"),
    (Context::Tree, "f2", "tree.rename"),
    (Context::Tree, "delete", "tree.delete"),
    (Context::Tree, "ctrl+x", "tree.cut"),
    (Context::Tree, "ctrl+c", "tree.copy"),
    (Context::Tree, "ctrl+v", "tree.paste"),
    (Context::Tree, "esc", "tree.leave"),
    // 根を変える (05 §2.7)
    (Context::Tree, "backspace", "tree.parent"),
    (Context::Tree, "ctrl+o", "file.open_folder"),
    (Context::Diff, "f7", "diff.next_hunk"),
    (Context::Diff, "f5", "diff.refresh"),
    (Context::Diff, "shift+f7", "diff.previous_hunk"),
    (Context::Palette, "ctrl+shift+p", "palette.cancel"),
    (Context::Palette, "esc", "palette.cancel"),
    (Context::Palette, "enter", "palette.accept"),
    (Context::Palette, "down", "palette.next"),
    (Context::Palette, "up", "palette.previous"),
    (Context::Palette, "backspace", "palette.delete_backward"),
    (Context::Palette, "left", "palette.cursor_left"),
    (Context::Palette, "right", "palette.cursor_right"),
    (Context::Palette, "home", "palette.cursor_start"),
    (Context::Palette, "end", "palette.cursor_end"),
    (Context::Palette, "delete", "palette.delete_forward"),
    (Context::Palette, "shift+left", "palette.select_left"),
    (Context::Palette, "shift+right", "palette.select_right"),
    (Context::Palette, "shift+home", "palette.select_start"),
    (Context::Palette, "shift+end", "palette.select_end"),
    (Context::Palette, "ctrl+left", "palette.word_left"),
    (Context::Palette, "ctrl+right", "palette.word_right"),
    (
        Context::Palette,
        "ctrl+shift+left",
        "palette.select_word_left",
    ),
    (
        Context::Palette,
        "ctrl+shift+right",
        "palette.select_word_right",
    ),
    (
        Context::Palette,
        "ctrl+backspace",
        "palette.delete_word_backward",
    ),
    (
        Context::Palette,
        "ctrl+delete",
        "palette.delete_word_forward",
    ),
    (Context::Palette, "ctrl+k left", "palette.word_left"),
    (Context::Palette, "ctrl+k right", "palette.word_right"),
    (
        Context::Palette,
        "ctrl+k shift+left",
        "palette.select_word_left",
    ),
    (
        Context::Palette,
        "ctrl+k shift+right",
        "palette.select_word_right",
    ),
    (
        Context::Palette,
        "ctrl+k backspace",
        "palette.delete_word_backward",
    ),
    (
        Context::Palette,
        "ctrl+k delete",
        "palette.delete_word_forward",
    ),
    (Context::Palette, "ctrl+a", "edit.select_all"),
    (Context::Palette, "ctrl+c", "edit.copy"),
    (Context::Palette, "ctrl+x", "edit.cut"),
    (Context::Palette, "ctrl+v", "edit.paste"),
    (Context::Editor, "ctrl+q", "app.quit"),
    (Context::Editor, "left", "cursor.left"),
    (Context::Editor, "right", "cursor.right"),
    (Context::Editor, "up", "cursor.up"),
    (Context::Editor, "down", "cursor.down"),
    (Context::Editor, "home", "cursor.line_start"),
    (Context::Editor, "end", "cursor.line_end"),
    (Context::Editor, "pageup", "cursor.page_up"),
    (Context::Editor, "pagedown", "cursor.page_down"),
    (Context::Editor, "ctrl+left", "cursor.word_left"),
    (Context::Editor, "ctrl+right", "cursor.word_right"),
    (Context::Editor, "ctrl+home", "cursor.doc_start"),
    (Context::Editor, "ctrl+end", "cursor.doc_end"),
    (Context::Editor, "shift+left", "select.left"),
    (Context::Editor, "shift+right", "select.right"),
    (Context::Editor, "shift+up", "select.up"),
    (Context::Editor, "shift+down", "select.down"),
    (Context::Editor, "shift+home", "select.line_start"),
    (Context::Editor, "shift+end", "select.line_end"),
    (Context::Editor, "shift+pageup", "select.page_up"),
    (Context::Editor, "shift+pagedown", "select.page_down"),
    (Context::Editor, "ctrl+shift+left", "select.word_left"),
    (Context::Editor, "ctrl+shift+right", "select.word_right"),
    (Context::Editor, "ctrl+shift+home", "select.doc_start"),
    (Context::Editor, "ctrl+shift+end", "select.doc_end"),
    (Context::Editor, "backspace", "edit.delete_backward"),
    (Context::Editor, "delete", "edit.delete_forward"),
    (
        Context::Editor,
        "ctrl+backspace",
        "edit.delete_word_backward",
    ),
    (Context::Editor, "ctrl+delete", "edit.delete_word_forward"),
    (Context::Editor, "enter", "edit.newline"),
    (Context::Editor, "tab", "edit.indent"),
    (Context::Editor, "shift+tab", "edit.outdent"),
    // 行番号で移動と行の操作 (v0.4.5。ADR-0062)
    (Context::Editor, "ctrl+g", "cursor.goto_line"),
    (Context::Editor, "ctrl+/", "edit.toggle_comment"),
    (Context::Editor, "esc", "view.cancel"),
    (Context::Input, "enter", "input.accept"),
    (Context::Input, "shift+enter", "input.accept_previous"),
    (Context::Input, "esc", "input.cancel"),
    (Context::Input, "tab", "input.next_field"),
    (Context::Input, "shift+tab", "input.prev_field"),
    (Context::Input, "left", "input.cursor_left"),
    (Context::Input, "right", "input.cursor_right"),
    (Context::Input, "home", "input.cursor_start"),
    (Context::Input, "end", "input.cursor_end"),
    (Context::Input, "backspace", "input.delete_backward"),
    (Context::Input, "delete", "input.delete_forward"),
    (Context::Input, "up", "input.candidate_prev"),
    (Context::Input, "down", "input.candidate_next"),
    (Context::Input, "shift+left", "input.select_left"),
    (Context::Input, "shift+right", "input.select_right"),
    (Context::Input, "shift+home", "input.select_start"),
    (Context::Input, "shift+end", "input.select_end"),
    (Context::Input, "ctrl+left", "input.word_left"),
    (Context::Input, "ctrl+right", "input.word_right"),
    (Context::Input, "ctrl+shift+left", "input.select_word_left"),
    (
        Context::Input,
        "ctrl+shift+right",
        "input.select_word_right",
    ),
    (
        Context::Input,
        "ctrl+backspace",
        "input.delete_word_backward",
    ),
    (Context::Input, "ctrl+delete", "input.delete_word_forward"),
    (Context::Input, "ctrl+k left", "input.word_left"),
    (Context::Input, "ctrl+k right", "input.word_right"),
    (
        Context::Input,
        "ctrl+k shift+left",
        "input.select_word_left",
    ),
    (
        Context::Input,
        "ctrl+k shift+right",
        "input.select_word_right",
    ),
    (
        Context::Input,
        "ctrl+k backspace",
        "input.delete_word_backward",
    ),
    (Context::Input, "ctrl+k delete", "input.delete_word_forward"),
    (Context::Input, "ctrl+a", "edit.select_all"),
    (Context::Input, "ctrl+c", "edit.copy"),
    (Context::Input, "ctrl+x", "edit.cut"),
    (Context::Input, "ctrl+v", "edit.paste"),
    (Context::Input, "f3", "search.next"),
    (Context::Input, "shift+f3", "search.previous"),
    (Context::Input, "ctrl+q", "app.quit"),
    (Context::Confirm, "left", "confirm.prev"),
    (Context::Confirm, "up", "confirm.prev"),
    (Context::Confirm, "shift+tab", "confirm.prev"),
    (Context::Confirm, "right", "confirm.next"),
    (Context::Confirm, "down", "confirm.next"),
    (Context::Confirm, "tab", "confirm.next"),
    (Context::Confirm, "enter", "confirm.accept"),
    (Context::Confirm, "esc", "confirm.cancel"),
    (Context::Menu, "left", "menu.left"),
    (Context::Menu, "right", "menu.right"),
    (Context::Menu, "up", "menu.up"),
    (Context::Menu, "down", "menu.down"),
    (Context::Menu, "pageup", "menu.page_up"),
    (Context::Menu, "pagedown", "menu.page_down"),
    (Context::Menu, "enter", "menu.accept"),
    (Context::Menu, "esc", "menu.close"),
    (Context::Menu, "f10", "menu.close"),
    (Context::Menu, "alt", "menu.close"),
    (Context::Menu, "f1", "palette.open"),
    // どの OS と端末でも届くキー (v0.6.0。ADR-0078)。上の今のキーは別名として残す
    (Context::Editor, "ctrl+k p", "palette.open"),
    (Context::Editor, "ctrl+k h", "help.show"),
    (Context::Editor, "ctrl+k k", "help.keys"),
    (Context::Editor, "ctrl+k m", "menu.open"),
    (Context::Editor, "ctrl+k s", "file.save_as"),
    (Context::Editor, "ctrl+k f", "search.in_project"),
    (Context::Editor, "ctrl+k g", "git.changes"),
    (Context::Editor, "ctrl+k tab", "tab.next"),
    (Context::Editor, "ctrl+k shift+tab", "tab.previous"),
    (Context::Editor, "ctrl+k t", "tree.toggle"),
    (Context::Editor, "ctrl+k z", "view.toggle_wrap"),
    (Context::Editor, "ctrl+k left", "cursor.word_left"),
    (Context::Editor, "ctrl+k right", "cursor.word_right"),
    (Context::Editor, "ctrl+k shift+left", "select.word_left"),
    (Context::Editor, "ctrl+k shift+right", "select.word_right"),
    (Context::Editor, "ctrl+k home", "cursor.doc_start"),
    (Context::Editor, "ctrl+k end", "cursor.doc_end"),
    (Context::Editor, "ctrl+k shift+home", "select.doc_start"),
    (Context::Editor, "ctrl+k shift+end", "select.doc_end"),
    (
        Context::Editor,
        "ctrl+k backspace",
        "edit.delete_word_backward",
    ),
    (Context::Editor, "ctrl+k delete", "edit.delete_word_forward"),
    (Context::Editor, "ctrl+k b", "cursor.back"),
    (Context::Editor, "ctrl+k up", "edit.move_lines_up"),
    (Context::Editor, "ctrl+k down", "edit.move_lines_down"),
    (Context::Editor, "ctrl+k d", "edit.duplicate_lines_down"),
    (Context::Editor, "ctrl+k shift+d", "edit.duplicate_lines_up"),
    (Context::Editor, "ctrl+k /", "edit.toggle_comment"),
    (Context::Editor, "ctrl+k l", "selection.select_all_matches"),
    (Context::Editor, "ctrl+k shift+up", "cursor.add_above"),
    (Context::Editor, "ctrl+k shift+down", "cursor.add_below"),
    (Context::Editor, "ctrl+k space", "lsp.complete"),
    // v0.6.8 (ADR-0087)
    (Context::Editor, "ctrl+k x", "edit.delete_lines"),
    (Context::Editor, "ctrl+k j", "edit.join_lines"),
    (Context::Editor, "ctrl+k u", "edit.to_uppercase"),
    (Context::Editor, "ctrl+k shift+u", "edit.to_lowercase"),
    (Context::Editor, "ctrl+k shift+b", "cursor.forward"),
    (Context::Editor, "ctrl+k w", "view.notices"),
    // v0.6.9 (ADR-0088)
    (Context::Editor, "ctrl+k ]", "cursor.matching_bracket"),
    (Context::Editor, "ctrl+k shift+t", "tab.reopen_closed"),
    (Context::Editor, "ctrl+k r", "file.recent"),
    (Context::Editor, "ctrl+k a", "file.save_all"),
    (Context::Editor, "ctrl+k o", "tab.close_others"),
    (Context::Editor, "ctrl+k .", "view.pane_wider"),
    (Context::Editor, "ctrl+k ,", "view.pane_narrower"),
    (Context::Editor, "ctrl+k pageup", "view.pane_taller"),
    (Context::Editor, "ctrl+k pagedown", "view.pane_shorter"),
    (Context::Editor, "ctrl+k =", "view.equalize_panes"),
    // v0.6.14 (ADR-0094)
    (Context::Editor, "ctrl+k e", "lsp.format"),
    (Context::Editor, "ctrl+k v", "selection.toggle_column"),
    (Context::Editor, "ctrl+k [", "view.toggle_fold"),
    (Context::Editor, "ctrl+k 0", "view.fold_all"),
    (Context::Editor, "ctrl+k 9", "view.unfold_all"),
    (Context::Editor, "ctrl+k shift+e", "lsp.format_selection"),
    (Context::Editor, "ctrl+k c", "lsp.code_action"),
    (Context::Editor, "ctrl+k shift+i", "lsp.signature_help"),
    (Context::Editor, "ctrl+k n", "lsp.document_symbols"),
    (Context::Editor, "ctrl+k shift+n", "lsp.workspace_symbols"),
    // v0.6.15 (ADR-0095)
    (Context::Editor, "ctrl+k shift+c", "view.check_characters"),
    (Context::Editor, "ctrl+k shift+v", "view.toggle_table"),
    (
        Context::Editor,
        "ctrl+k shift+x",
        "edit.remove_duplicate_lines",
    ),
    (Context::Editor, "ctrl+k shift+f", "search.extract_lines"),
    (Context::Input, "ctrl+k n", "search.toggle_invert"),
    (Context::Table, "tab", "table.next_cell"),
    (Context::Table, "shift+tab", "table.previous_cell"),
    (Context::Table, "enter", "table.cell_below"),
    (Context::Table, "ctrl+k enter", "table.insert_row"),
    // 列の追加と削除 (v0.6.21。ADR-0103)
    (Context::Table, "ctrl+k +", "table.insert_column_right"),
    (Context::Table, "ctrl+k -", "table.delete_column"),
    (Context::Table, "f7", "table.next_irregular"),
    (Context::Table, "shift+f7", "table.previous_irregular"),
    // 端末で動く強み (v0.6.16。ADR-0096)
    (Context::Editor, "ctrl+k shift+r", "task.run"),
    (Context::Editor, "ctrl+k shift+a", "task.rerun"),
    (Context::Editor, "ctrl+k shift+o", "task.show_output"),
    (Context::Editor, "ctrl+k shift+q", "task.stop"),
    (Context::Editor, "ctrl+k shift+p", "edit.filter_command"),
    (Context::Editor, "ctrl+k shift+l", "view.toggle_follow"),
    (Context::Editor, "f4", "task.next_result"),
    (Context::Editor, "shift+f4", "task.previous_result"),
    (Context::TaskOutput, "enter", "task.open_result"),
    (Context::TaskOutput, "f4", "task.next_result"),
    (Context::TaskOutput, "shift+f4", "task.previous_result"),
    // スニペットと診断の一覧 (v0.6.17。ADR-0097)
    (Context::Editor, "ctrl+k shift+s", "snippet.insert"),
    (Context::Snippet, "tab", "snippet.next"),
    (Context::Snippet, "shift+tab", "snippet.previous"),
    (Context::Snippet, "esc", "snippet.end"),
    (Context::Editor, "ctrl+k shift+m", "lsp.diagnostics"),
    // 実装と型の定義 (v0.6.21。04 §11.3、ADR-0103)
    (Context::Editor, "ctrl+k shift+j", "lsp.goto_implementation"),
    (Context::Editor, "ctrl+f12", "lsp.goto_implementation"),
    // キー操作の記録と再生 (v0.6.21。04 §2.8、ADR-0103)。検索の欄の中でも、記録を終えられる
    (Context::Editor, "ctrl+k shift+k", "macro.toggle_record"),
    (Context::Editor, "shift+f9", "macro.toggle_record"),
    (Context::Input, "ctrl+k shift+k", "macro.toggle_record"),
    (Context::Input, "shift+f9", "macro.toggle_record"),
    (Context::Editor, "ctrl+k shift+g", "macro.play"),
    (Context::Editor, "f9", "macro.play"),
    (Context::Editor, "ctrl+k shift+h", "macro.play_times"),
    (
        Context::Editor,
        "ctrl+k shift+y",
        "lsp.goto_type_definition",
    ),
    (Context::CharCheck, "space", "chars.toggle"),
    (Context::CharCheck, "enter", "chars.open"),
    (Context::CharCheck, "ctrl+d", "chars.apply"),
    (Context::CharCheck, "ctrl+enter", "chars.apply"),
    (Context::Input, "ctrl+k s", "search.toggle_in_selection"),
    (Context::Conflict, "ctrl+k 1", "conflict.take_ours"),
    (Context::Conflict, "ctrl+k 2", "conflict.take_theirs"),
    (Context::Conflict, "ctrl+k 3", "conflict.take_both"),
    (Context::Conflict, "ctrl+k 4", "conflict.take_base"),
    (Context::Input, "f1", "palette.open"),
    (Context::Input, "ctrl+k p", "palette.open"),
    (Context::Input, "ctrl+k c", "search.toggle_case"),
    (Context::Input, "ctrl+k w", "search.toggle_word"),
    (
        Context::Input,
        "ctrl+k k",
        "search.toggle_width_insensitive",
    ),
    (Context::Input, "ctrl+k r", "search.toggle_regex"),
    (Context::Input, "ctrl+k i", "search.toggle_include_ignored"),
    (Context::Input, "ctrl+k a", "search.replace_all"),
    (Context::Palette, "f1", "palette.cancel"),
    (Context::Palette, "ctrl+k p", "palette.cancel"),
    (Context::Tree, "ctrl+k up", "tree.parent"),
    (Context::Tree, "ctrl+k down", "tree.set_root"),
    (Context::Tree, "ctrl+k t", "tree.toggle"),
    // ファイラーとしての操作 (v0.6.5。05 §2.7.1、ADR-0084)
    (Context::Tree, "ctrl+k .", "tree.context_menu"),
    (Context::Tree, "shift+f10", "tree.context_menu"),
    (Context::Tree, "ctrl+n", "tree.new_file"),
    (Context::Tree, "ctrl+k n", "tree.new_folder"),
    (Context::Tree, "ctrl+k d", "tree.duplicate"),
    (Context::Tree, "ctrl+k c", "tree.copy_path"),
    (Context::Tree, "ctrl+k e", "tree.reveal_in_os"),
    (Context::Tree, "ctrl+k o", "tree.open_with_default"),
    (Context::Tree, "ctrl+k i", "tree.info"),
    (Context::Tree, "ctrl+k [", "tree.back"),
    (Context::Tree, "ctrl+k ]", "tree.forward"),
    (Context::Tree, "ctrl+k j", "tree.bookmarks"),
    (Context::Tree, "ctrl+k =", "tree.compare"),
    (Context::FolderCompare, "enter", "tree.compare_open"),
    (Context::FolderCompare, "h", "tree.compare_toggle_same"),
    (Context::FolderCompare, "r", "tree.compare_refresh"),
    (Context::Tree, "f5", "tree.refresh"),
    (Context::Tree, "ctrl+k r", "tree.refresh"),
    (Context::Tree, "ctrl+k left", "tree.collapse_all"),
    (Context::Tree, "ctrl+k shift+right", "tree.wider"),
    (Context::Tree, "ctrl+k shift+left", "tree.narrower"),
    // v0.6.5
    (Context::Tree, "space", "tree.mark"),
    (Context::Tree, "shift+up", "tree.mark_up"),
    (Context::Tree, "shift+down", "tree.mark_down"),
    (Context::Tree, "ctrl+a", "tree.mark_all"),
    (Context::Tree, "ctrl+z", "tree.undo"),
    (Context::Menu, "ctrl+k m", "menu.close"),
    (Context::Menu, "ctrl+k h", "help.show"),
    // ファイルの操作とまとめて名前の変更 (v0.6.11。05 §2.7.1、ADR-0090)
    (Context::Editor, "ctrl+k q", "tree.stop"),
    (Context::RenameList, "ctrl+enter", "tree.rename_apply"),
    (Context::RenameList, "ctrl+d", "tree.rename_apply"),
    // 操作の統一 (v0.6.10。05 §3.6、ADR-0089)。どの一覧でも同じキー
    (Context::List, "esc", "list.close"),
    (Context::List, "f5", "list.refresh"),
    (Context::List, "/", "search.find"),
    (Context::List, "?", "view.actions"),
    (Context::List, "ctrl+k .", "view.actions"),
    (Context::Editor, "shift+f10", "view.actions"),
    (Context::Tree, "?", "tree.context_menu"),
    (Context::Tree, "/", "file.find"),
    // Delete は消す・捨てる、N は作る・足す
    (Context::Changes, "delete", "git.discard"),
    (Context::Stashes, "n", "git.stash"),
    (Context::Lfs, "n", "git.lfs_track"),
    // 枠の中の移動
    (Context::Palette, "pageup", "palette.page_up"),
    (Context::Palette, "pagedown", "palette.page_down"),
    (Context::Completion, "pageup", "lsp.completion_page_up"),
    (Context::Completion, "pagedown", "lsp.completion_page_down"),
    (Context::Menu, "home", "menu.first"),
    (Context::Menu, "end", "menu.last"),
    (Context::Confirm, "home", "confirm.first"),
    (Context::Confirm, "end", "confirm.last"),
    // メニュー、ヘルプ、終了は、入力欄と枠の中からも
    (Context::Input, "f10", "menu.open"),
    (Context::Input, "ctrl+k m", "menu.open"),
    (Context::Input, "ctrl+k h", "help.show"),
    (Context::Palette, "f10", "menu.open"),
    (Context::Palette, "ctrl+k m", "menu.open"),
    (Context::Palette, "ctrl+k h", "help.show"),
    (Context::Palette, "ctrl+q", "app.quit"),
    (Context::Menu, "ctrl+k p", "palette.open"),
    (Context::Menu, "ctrl+q", "app.quit"),
    // 配色を選ぶ
    (Context::Editor, "ctrl+k y", "view.set_theme"),
    // メニューを開いた後は、見出しの頭文字で見出しへ移る (ADR-0078)
    (Context::Menu, "f", "menu.open_file"),
    (Context::Menu, "e", "menu.open_edit"),
    (Context::Menu, "s", "menu.open_search"),
    (Context::Menu, "v", "menu.open_view"),
    (Context::Menu, "g", "menu.open_git"),
    (Context::Menu, "t", "menu.open_tree"),
    (Context::Menu, "r", "menu.open_run"),
    (Context::Menu, "h", "menu.open_help"),
];

/// コマンドの登録簿。
#[derive(Debug, Clone)]
pub struct Registry {
    specs: Vec<CommandSpec>,
    /// `specs` の番号を ID の順に並べたもの (二分探索で引く。ADR-0114)
    order: Vec<usize>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    /// v0.1 のコマンドを入れた登録簿。
    pub fn new() -> Self {
        let specs: Vec<CommandSpec> = BUILTINS
            .iter()
            .map(|(id, menu, schema, listed)| CommandSpec {
                id: (*id).to_owned(),
                menu: *menu,
                args_schema: schema.map(str::to_owned),
                listed: *listed,
                extension: false,
                when: builtin_when(id),
            })
            .collect();
        let mut order: Vec<usize> = (0..specs.len()).collect();
        order.sort_by(|&a, &b| specs[a].id.cmp(&specs[b].id));
        Self { specs, order }
    }

    /// 拡張がコマンドを登録する。同じ ID があれば断る。
    pub fn register(&mut self, mut spec: CommandSpec) -> Result<(), String> {
        let Err(at) = self.find(&spec.id) else {
            return Err(spec.id);
        };
        spec.extension = true;
        self.order.insert(at, self.specs.len());
        self.specs.push(spec);
        Ok(())
    }

    /// ID で探す。
    pub fn get(&self, id: &str) -> Option<&CommandSpec> {
        self.find(id).ok().map(|at| &self.specs[self.order[at]])
    }

    /// `order` の中の場所。なければ入れる場所。
    fn find(&self, id: &str) -> Result<usize, usize> {
        self.order
            .binary_search_by(|&i| self.specs[i].id.as_str().cmp(id))
    }

    /// すべて (登録順)。
    pub fn all(&self) -> &[CommandSpec] {
        &self.specs
    }
}

/// キー割り当ての1件。
#[derive(Debug, Clone, PartialEq)]
pub struct Binding {
    /// コマンド ID
    pub command: String,
    /// 引数
    pub args: Value,
}

/// 利用者の割り当て (`keymap.toml` の `[[bind]]`) を読んだもの。
#[derive(Debug, Clone, PartialEq)]
pub struct UserBinding {
    /// `key`
    pub key: String,
    /// `command` (空なら既定を外す)
    pub command: String,
    /// `when` (省略は editor)
    pub when: Option<String>,
    /// `args`
    pub args: Value,
    /// `os` (省略はどの OS でも。ADR-0078)
    pub os: Vec<String>,
}

/// 今の OS の名前 (`keymap.toml` の `os`。ADR-0078)。
pub fn current_os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// キー割り当て。
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    map: BTreeMap<(Context, KeySeq), Binding>,
    /// コマンドの順に並べたキー (引数つきの割り当ては除く)。同じコマンドの中は
    /// `keys_for` の順 (ADR-0114)
    by_command: Vec<(Box<str>, Context, KeySeq)>,
}

impl Keymap {
    /// 既定の割り当て。
    pub fn defaults() -> Self {
        let mut map = BTreeMap::new();
        for (ctx, key, cmd) in DEFAULT_KEYS {
            let chord = KeySeq::parse(key).expect("既定のキーは読める");
            map.insert(
                (*ctx, chord),
                Binding {
                    command: (*cmd).to_owned(),
                    args: Value::Null,
                },
            );
        }
        let mut out = Self {
            map,
            by_command: Vec::new(),
        };
        out.index();
        out
    }

    /// `map` から `by_command` を作り直す。`map` を変えたら呼ぶ。
    fn index(&mut self) {
        let plain = self.map.iter().filter(|(_, b)| b.args.is_null());
        self.by_command = plain
            .map(|((c, k), b)| (b.command.as_str().into(), *c, *k))
            .collect();
        self.by_command.sort_by(|(a, _, x), (b, _, y)| {
            let rank = |k: &KeySeq| (!k.portable(), k.second.is_some());
            a.cmp(b).then_with(|| rank(x).cmp(&rank(y)))
        });
    }

    /// 利用者の割り当てを重ねる。読めないものは警告の文言として返す (05 §3.5)。
    pub fn apply_user(&mut self, registry: &Registry, binds: &[UserBinding]) -> Vec<String> {
        let mut warnings = Vec::new();
        for b in binds {
            if let Some(bad) =
                b.os.iter()
                    .find(|o| !matches!(o.as_str(), "windows" | "linux" | "macos"))
            {
                warnings.push(format!("os={bad}"));
                continue;
            }
            if !b.os.is_empty() && !b.os.iter().any(|o| o == current_os()) {
                continue;
            }
            let Some(chord) = KeySeq::parse(&b.key) else {
                warnings.push(format!("key={}", b.key));
                continue;
            };
            let ctx = match b.when.as_deref() {
                None => Context::Editor,
                Some(w) => match Context::from_name(w) {
                    Some(c) => c,
                    None => {
                        warnings.push(format!("when={w}"));
                        continue;
                    }
                },
            };
            if b.command.is_empty() {
                self.map.remove(&(ctx, chord));
                continue;
            }
            if registry.get(&b.command).is_none() {
                warnings.push(format!("command={}", b.command));
                continue;
            }
            self.map.insert(
                (ctx, chord),
                Binding {
                    command: b.command.clone(),
                    args: b.args.clone(),
                },
            );
        }
        self.index();
        warnings
    }

    /// キーを解決する。
    pub fn resolve(&self, ctx: Context, chord: &KeyChord) -> Option<&Binding> {
        self.map.get(&(ctx, KeySeq::from(*chord)))
    }

    /// 前置きのキーと続けて押したキーを解決する (ADR-0078)。
    pub fn resolve_seq(
        &self,
        ctx: Context,
        first: &KeyChord,
        second: &KeyChord,
    ) -> Option<&Binding> {
        self.map.get(&(
            ctx,
            KeySeq {
                first: *first,
                second: Some(*second),
            },
        ))
    }

    /// このキーで始まる2つ続きの割り当てがあるか (前置きのキーか)。
    pub fn is_prefix(&self, ctx: Context, chord: &KeyChord) -> bool {
        let lo = KeySeq {
            first: *chord,
            second: None,
        };
        self.map
            .range((ctx, lo)..)
            .take_while(|((c, k), _)| *c == ctx && k.first == *chord)
            .any(|((_, k), _)| k.second.is_some())
    }

    /// コマンドに割り当てたキー (表示用)。引数つきの割り当ては含めない。
    /// どの OS と端末でも届くキーを先に、短いものを先に並べる (ADR-0078)。
    pub fn keys_for(&self, ctx: Context, command: &str) -> Vec<KeySeq> {
        let from = self.by_command.partition_point(|(c, ..)| &**c < command);
        self.by_command[from..]
            .iter()
            .take_while(|(c, ..)| &**c == command)
            .filter(|(_, c, _)| *c == ctx)
            .map(|(_, _, k)| *k)
            .collect()
    }

    /// すべての割り当て (文脈、キー、割り当て)。
    pub fn all(&self) -> impl Iterator<Item = (Context, KeySeq, &Binding)> {
        self.map.iter().map(|((c, k), b)| (*c, *k, b))
    }

    /// 今の割り当てを `keymap.toml` にそのまま貼れる形で書く (`help.keys`、`--keys`。ADR-0078)。
    pub fn to_toml(&self) -> String {
        let mut out = String::from(
            "# 今効いているキーの割り当て (既定と keymap.toml を重ねたもの)\n\
             # Key bindings in effect (defaults plus keymap.toml)\n\
             # 変えたい行を keymap.toml の bind = [ ... ] に写して直す。command = \"\" で外す。\n\
             # Copy a line into bind = [ ... ] in keymap.toml and edit it. command = \"\" removes it.\n\
             # (*) 届かない端末や OS があるキー / may not reach some terminals or OSes\n\
             bind = [\n",
        );
        let mut rows: Vec<(Context, KeySeq, &Binding)> = self.all().collect();
        rows.sort_by(|a, b| {
            (a.0, &a.2.command, !a.1.portable(), a.1).cmp(&(
                b.0,
                &b.2.command,
                !b.1.portable(),
                b.1,
            ))
        });
        let mut last = None;
        for (ctx, key, b) in rows {
            if last != Some(ctx) {
                out.push_str(&format!("  # when = \"{}\"\n", ctx.name()));
                last = Some(ctx);
            }
            let args = if b.args.is_null() {
                String::new()
            } else {
                format!(", args = {}", value_to_toml(&b.args))
            };
            let mark = if key.portable() { "" } else { "  # (*)" };
            out.push_str(&format!(
                "  {{ key = \"{}\", command = \"{}\", when = \"{}\"{args} }},{mark}\n",
                key.to_config(),
                b.command,
                ctx.name()
            ));
        }
        out.push_str("]\n");
        out
    }
}

/// 引数を TOML の値の形で書く (`to_toml` 用)。
fn value_to_toml(v: &Value) -> String {
    match v {
        Value::Null => "\"\"".into(),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::String(s) => format!("{s:?}"),
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(value_to_toml).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(o) => format!(
            "{{ {} }}",
            o.iter()
                .map(|(k, v)| format!("{k} = {}", value_to_toml(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_ui::{KeyCode, KeyEvent, Modifiers};

    #[test]
    fn defaults_resolve() {
        let km = Keymap::defaults();
        let ev = KeyEvent::new(KeyCode::Char('s'), Modifiers::CTRL);
        let b = km
            .resolve(Context::Editor, &KeyChord::from_event(&ev))
            .unwrap();
        assert_eq!(b.command, "file.save");
        let reg = Registry::new();
        for (_, _, cmd) in DEFAULT_KEYS {
            assert!(reg.get(cmd).is_some(), "{cmd} が登録簿にない");
        }
    }

    #[test]
    fn user_overlay() {
        let reg = Registry::new();
        let mut km = Keymap::defaults();
        let w = km.apply_user(
            &reg,
            &[
                UserBinding {
                    key: "ctrl+y".into(),
                    command: String::new(),
                    when: None,
                    args: Value::Null,
                    os: Vec::new(),
                },
                UserBinding {
                    key: "ctrl+shift+e".into(),
                    command: "file.reopen_with_encoding".into(),
                    when: None,
                    args: Value::object([("encoding", Value::from("shift_jis"))]),
                    os: Vec::new(),
                },
                UserBinding {
                    key: "ctrl+k".into(),
                    command: "no.such".into(),
                    when: None,
                    args: Value::Null,
                    os: Vec::new(),
                },
                UserBinding {
                    key: "bad+key".into(),
                    command: "edit.undo".into(),
                    when: Some("menu".into()),
                    args: Value::Null,
                    os: Vec::new(),
                },
            ],
        );
        assert_eq!(w.len(), 2);
        let y = KeyChord::parse("ctrl+y").unwrap();
        assert!(km.resolve(Context::Editor, &y).is_none());
        let e = KeyChord::parse("ctrl+shift+e").unwrap();
        assert_eq!(
            km.resolve(Context::Editor, &e).unwrap().command,
            "file.reopen_with_encoding"
        );
        assert_eq!(km.keys_for(Context::Editor, "edit.redo").len(), 1);
    }
}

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
    /// 引数のスキーマ (JSON Schema)。引数がなければ `None`
    pub args_schema: Option<String>,
    /// ヘルプとパレットに出すか (入力欄の中のカーソル移動などは出さない)
    pub listed: bool,
    /// フロントエンドが登録したコマンドか (実行は、効果で返してフロントエンドに任せる。ADR-0117)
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

/// (ID、引数のスキーマ、ヘルプとパレットに出すか)
type Builtin = (&'static str, Option<&'static str>, bool);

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

/// v0.1 のコマンド (05 §3.3)。並び順がヘルプの順になる (メニューの並びは menu.rs)。
const BUILTINS: &[Builtin] = &[
    // ファイル
    ("file.new", None, true),
    ("file.open", Some(OPEN_ARGS), true),
    ("file.find", None, true),
    ("file.recent", None, true),
    ("file.save", None, true),
    ("file.save_as", Some(PATH_ARGS), true),
    ("file.save_all", None, true),
    ("file.reload", None, true),
    ("file.history", None, true),
    ("file.convert_folder", Some(CONVERT_ARGS), true),
    ("file.reopen_with_encoding", Some(ENCODING_ARGS), true),
    ("file.set_save_encoding", Some(SAVE_ENCODING_ARGS), true),
    ("file.choose_encoding", None, true),
    ("file.set_eol", Some(EOL_ARGS), true),
    ("file.cancel_load", None, true),
    ("file.enable_editing", None, true),
    ("file.open_folder", Some(PATH_ARGS), true),
    ("settings.open", None, true),
    ("settings.open_keymap", None, true),
    ("settings.reload", None, true),
    ("workspace.trust", None, true),
    ("workspace.untrust", None, true),
    ("tab.close", None, true),
    ("tab.close_others", None, true),
    ("tab.reopen_closed", None, true),
    ("tab.activate", Some(TAB_ARGS), false),
    ("app.quit", None, true),
    // 編集
    ("edit.undo", None, true),
    ("edit.redo", None, true),
    ("edit.cut", None, true),
    ("edit.copy", None, true),
    ("edit.paste", None, true),
    ("edit.select_all", None, true),
    // 複数カーソル (v0.5。04 §2.2)
    ("selection.add_next_match", None, true),
    ("selection.select_all_matches", None, true),
    ("selection.toggle_column", None, true),
    ("cursor.add_above", None, true),
    ("cursor.add_below", None, true),
    ("edit.indent", None, true),
    ("edit.outdent", None, true),
    ("edit.toggle_comment", None, true),
    ("edit.duplicate_lines_down", None, true),
    ("edit.duplicate_lines_up", None, true),
    ("edit.move_lines_up", None, true),
    ("edit.move_lines_down", None, true),
    ("edit.delete_lines", None, true),
    ("edit.join_lines", None, true),
    ("edit.sort_lines_ascending", None, true),
    ("edit.sort_lines_descending", None, true),
    ("edit.remove_duplicate_lines", None, true),
    ("edit.to_uppercase", None, true),
    ("edit.to_lowercase", None, true),
    ("edit.to_halfwidth", None, true),
    ("edit.to_fullwidth", None, true),
    ("edit.to_fullwidth_katakana", None, true),
    ("edit.to_katakana", None, true),
    ("edit.to_hiragana", None, true),
    // v0.6.22 (04 §2.10)
    ("edit.to_unicode_escape", None, true),
    ("edit.from_unicode_escape", None, true),
    ("edit.filter_command", Some(COMMAND_ARGS), true),
    ("snippet.insert", Some(SNIPPET_ARGS), true),
    ("snippet.edit", None, true),
    // キー操作の記録と再生 (v0.6.21。04 §2.8)
    ("macro.toggle_record", None, true),
    ("macro.play", None, true),
    ("macro.play_times", Some(TIMES_ARGS), true),
    ("snippet.next", None, false),
    ("snippet.previous", None, false),
    ("snippet.end", None, false),
    ("edit.newline", None, true),
    ("edit.delete_backward", None, true),
    ("edit.delete_forward", None, true),
    ("edit.delete_word_backward", None, true),
    ("edit.delete_word_forward", None, true),
    ("edit.insert_text", Some(TEXT_ARGS), false),
    ("edit.apply", Some(APPLY_ARGS), false),
    // 検索
    ("search.find", Some(FIND_ARGS), true),
    ("search.replace", Some(FIND_ARGS), true),
    ("search.next", None, true),
    ("search.previous", None, true),
    ("search.replace_one", None, true),
    ("search.replace_all", None, true),
    ("search.toggle_case", None, true),
    ("search.toggle_word", None, true),
    ("search.toggle_width_insensitive", None, true),
    ("search.toggle_regex", None, true),
    ("search.toggle_in_selection", None, true),
    ("search.extract_lines", None, true),
    ("search.toggle_invert", None, true),
    ("search.in_project", Some(PROJECT_ARGS), true),
    ("cursor.goto_line", Some(GOTO_ARGS), true),
    ("cursor.matching_bracket", None, true),
    ("search.cancel_project", None, true),
    ("search.replace_in_project", None, true),
    ("search.replace_in_project_apply", None, true),
    ("search.toggle_replace_line", None, true),
    ("search.next_unencodable", None, true),
    ("search.open_result", None, false),
    ("search.toggle_include_ignored", None, true),
    // 表示
    // 見つけやすいように「表示」の最初に置く (ADR-0089)
    ("view.set_theme", Some(THEME_ARGS), true),
    ("diff.with_saved", None, true),
    ("diff.with_file", Some(PATH_ARGS), true),
    ("diff.next_hunk", None, true),
    ("diff.previous_hunk", None, true),
    ("diff.apply_hunk", None, true),
    ("diff.revert_hunk", None, true),
    ("diff.take_left", None, true),
    ("diff.take_right", None, true),
    ("diff.refresh", None, true),
    ("diff.toggle_ignore_whitespace", None, true),
    ("diff.with_document", Some(PATH_ARGS), true),
    ("diff.toggle_layout", None, true),
    ("diff.with_clipboard", None, true),
    ("view.char_info", None, true),
    ("view.check_characters", None, true),
    ("view.count_characters", None, true),
    ("view.notices", None, true),
    ("view.close_diff", None, true),
    ("tab.next", None, true),
    ("tab.previous", None, true),
    ("view.split_right", None, true),
    ("view.split_down", None, true),
    ("view.focus_next", None, true),
    ("view.focus_previous", None, true),
    ("view.close_pane", None, true),
    ("view.pane_wider", None, true),
    ("view.pane_narrower", None, true),
    ("view.pane_taller", None, true),
    ("view.pane_shorter", None, true),
    ("view.equalize_panes", None, true),
    ("view.set_split", Some(SPLIT_ARGS), false),
    ("view.toggle_table", Some(TABLE_ARGS), true),
    ("table.insert_row", None, true),
    ("table.insert_column_right", None, true),
    ("table.insert_column_left", None, true),
    ("table.delete_column", None, true),
    ("table.next_irregular", None, true),
    ("table.previous_irregular", None, true),
    ("table.next_cell", None, true),
    ("table.previous_cell", None, true),
    ("table.cell_below", None, true),
    ("chars.toggle", None, true),
    ("chars.open", None, true),
    ("chars.apply", None, true),
    ("view.toggle_wrap", None, true),
    ("view.toggle_fold", Some(FOLD_ARGS), true),
    ("view.fold_all", None, true),
    ("view.unfold_all", None, true),
    ("view.toggle_whitespace", None, true),
    ("view.toggle_follow", None, true),
    ("view.set_language", Some(LANGUAGE_ARGS), true),
    ("view.actions", None, true),
    ("list.refresh", None, false),
    ("list.close", None, false),
    // Git (v0.6 でメニュー「Git」に移す。ADR-0075)
    ("git.changes", None, true),
    ("git.commit", None, true),
    ("git.commit_amend", None, true),
    ("git.fetch", None, true),
    ("git.pull", None, true),
    ("git.push", None, true),
    ("git.log", None, true),
    ("git.branches", None, true),
    ("git.branch_create", None, true),
    ("git.switch", None, true),
    ("git.merge", None, true),
    ("git.stash", None, true),
    ("git.stashes", None, true),
    ("git.continue", None, true),
    ("git.abort", None, true),
    ("git.more", None, true),
    // メニューには出さず、パレットと `git.more` から使う (ADR-0077)
    ("git.stage", None, true),
    ("git.unstage", None, true),
    ("git.stage_all", None, true),
    ("git.unstage_all", None, true),
    ("git.stage_hunk", None, true),
    ("git.unstage_hunk", None, true),
    ("git.push_force", None, true),
    ("git.merge_no_ff", None, true),
    ("git.merge_squash", None, true),
    ("git.skip", None, true),
    ("git.stash_include_untracked", None, true),
    ("git.discard", None, true),
    ("git.discard_all", None, true),
    ("git.clean", None, true),
    ("git.ignore", None, true),
    ("git.take_ours_file", None, true),
    ("git.take_theirs_file", None, true),
    ("git.compare_conflict", None, true),
    ("git.merge_selected", None, false),
    ("git.commit_confirm", None, true),
    ("git.commit_no_verify", None, true),
    ("git.cancel", None, true),
    ("git.branch_rename", None, true),
    ("git.branch_delete", None, true),
    ("git.stash_apply", None, true),
    ("git.stash_pop", None, true),
    ("git.stash_drop", None, true),
    ("git.open_change", None, false),
    ("git.stash_show", None, false),
    // v0.6.1 (05 §2.8.1)
    ("git.log_file", None, true),
    ("git.log_filter", None, true),
    ("git.log_open", None, false),
    ("git.checkout_revision", None, true),
    ("git.diff_with_revision", None, true),
    ("git.compare_revisions", None, true),
    ("git.blame", None, true),
    ("git.blame_open_commit", None, true),
    ("git.stage_lines", None, true),
    ("git.unstage_lines", None, true),
    // v0.6.2 (05 §2.8.1)
    ("git.tags", None, true),
    ("git.tag_create", None, true),
    ("git.tag_delete", None, true),
    ("git.tag_push", None, true),
    ("git.tag_delete_remote", None, true),
    ("git.tag_show", None, false),
    ("git.remotes", None, true),
    ("git.remote_add", None, true),
    ("git.remote_remove", None, true),
    ("git.remote_rename", None, true),
    ("git.remote_set_url", None, true),
    ("git.fetch_all", None, true),
    ("git.clone", None, true),
    ("git.init", None, true),
    ("git.submodule_update", None, true),
    ("git.submodule_add", None, true),
    ("git.set_identity", None, true),
    ("git.rebase", None, true),
    ("git.rebase_interactive", None, true),
    ("git.rebase_todo_confirm", None, true),
    ("git.todo_pick", None, true),
    ("git.todo_reword", None, true),
    ("git.todo_edit", None, true),
    ("git.todo_squash", None, true),
    ("git.todo_fixup", None, true),
    ("git.todo_drop", None, true),
    ("git.todo_cycle", None, true),
    ("git.todo_move_up", None, true),
    ("git.todo_move_down", None, true),
    ("git.todo_undo", None, true),
    ("git.todo_show", None, true),
    ("git.todo_cancel", None, true),
    ("git.cherry_pick", None, true),
    ("git.revert", None, true),
    ("git.reset", None, true),
    ("git.undo_last_commit", None, true),
    // v0.6.7 (ADR-0086)
    ("git.clone_partial", None, true),
    ("git.reflog", None, true),
    ("git.worktrees", None, true),
    ("git.worktree_add", None, true),
    ("git.worktree_open", None, false),
    ("git.worktree_remove", None, true),
    ("git.worktree_lock", None, true),
    ("git.worktree_prune", None, true),
    ("git.bisect", None, true),
    ("git.bisect_start", None, true),
    ("git.bisect_good", None, true),
    ("git.bisect_bad", None, true),
    ("git.bisect_skip", None, true),
    ("git.bisect_reset", None, true),
    ("git.patch_create", None, true),
    ("git.patch_from_changes", None, true),
    ("git.patch_apply", None, true),
    ("git.sparse", None, true),
    ("git.sparse_toggle", None, false),
    ("git.sparse_expand", None, false),
    ("git.sparse_apply", None, true),
    ("git.sparse_disable", None, true),
    ("git.sparse_cancel", None, false),
    ("git.lfs", None, true),
    ("git.lfs_open", None, false),
    ("git.lfs_lock", None, true),
    ("git.lfs_unlock", None, true),
    ("git.lfs_locks", None, true),
    ("git.lfs_track", None, true),
    ("git.lfs_untrack", None, true),
    ("git.lfs_pull", None, true),
    ("git.lfs_install", None, true),
    ("git.lfs_prune", None, true),
    ("conflict.next", None, true),
    ("conflict.previous", None, true),
    ("conflict.take_ours", None, true),
    ("conflict.take_theirs", None, true),
    ("conflict.take_both", None, true),
    ("conflict.take_base", None, true),
    ("lsp.next_diagnostic", None, true),
    ("lsp.previous_diagnostic", None, true),
    ("lsp.diagnostics", None, true),
    ("lsp.status", None, true),
    ("lsp.restart", None, true),
    ("lsp.stop", None, true),
    ("lsp.complete", None, true),
    ("lsp.hover", None, true),
    ("lsp.goto_definition", None, true),
    ("lsp.goto_implementation", None, true),
    ("lsp.goto_type_definition", None, true),
    ("lsp.references", None, true),
    ("lsp.rename", None, true),
    // 整形、コードアクション、引数の案内、シンボル (v0.6.14。04 §11.3.1、ADR-0094)
    ("lsp.format", None, true),
    ("lsp.format_selection", None, true),
    ("lsp.code_action", None, true),
    ("lsp.organize_imports", None, true),
    ("lsp.signature_help", None, true),
    ("lsp.document_symbols", None, true),
    ("lsp.workspace_symbols", None, true),
    ("cursor.back", None, true),
    ("cursor.forward", None, true),
    // 補完の一覧とホバーの中の操作 (一覧には出さない)
    ("lsp.completion_next", None, false),
    ("lsp.completion_page_up", None, false),
    ("lsp.completion_page_down", None, false),
    ("lsp.completion_previous", None, false),
    ("lsp.completion_accept", None, false),
    ("lsp.popup_close", None, false),
    ("lsp.hover_page_down", None, false),
    ("lsp.hover_page_up", None, false),
    ("github.sign_in", None, true),
    ("github.sign_out", None, true),
    ("github.status", None, true),
    // ツリー (メニューの並びは TREE_MENU。v0.6.5 で見出し「ツリー」へ移した。ADR-0084)
    ("tree.toggle", None, true),
    ("tree.reveal_active", None, true),
    ("tree.refresh", None, true),
    ("tree.parent", None, true),
    ("tree.set_root", None, true),
    ("tree.new_file", None, true),
    ("tree.new_folder", None, true),
    ("tree.rename", None, true),
    ("tree.rename_many", None, true),
    ("tree.rename_apply", None, true),
    ("tree.delete", None, true),
    ("tree.cut", None, true),
    ("tree.copy", None, true),
    ("tree.paste", None, true),
    ("tree.move", Some(PATH_ARGS), true),
    ("tree.drives", None, true),
    ("tree.context_menu", None, true),
    ("tree.duplicate", None, true),
    ("tree.copy_path", None, true),
    ("tree.copy_path_full", None, true),
    ("tree.copy_path_relative", None, true),
    ("tree.copy_name", None, true),
    ("tree.toggle_ignored", None, true),
    ("tree.toggle_hidden", None, true),
    ("tree.collapse_all", None, true),
    ("tree.wider", None, true),
    ("tree.narrower", None, true),
    ("tree.set_width", Some(WIDTH_ARGS), false),
    ("tree.more", None, true),
    // v0.6.5 (05 §2.7.1)
    ("tree.mark", None, true),
    ("tree.mark_up", None, true),
    ("tree.mark_down", None, true),
    ("tree.mark_all", None, true),
    ("tree.unmark_all", None, true),
    ("tree.peek", None, true),
    ("tree.undo", None, true),
    ("tree.stop", None, true),
    // v0.6.5 (05 §2.7.1)
    ("tree.reveal_in_os", None, true),
    ("tree.open_with_default", None, true),
    ("tree.info", None, true),
    ("tree.sort", None, true),
    ("tree.sort_name", None, true),
    ("tree.sort_kind", None, true),
    ("tree.sort_modified", None, true),
    ("tree.sort_size", None, true),
    ("tree.sort_reverse", None, true),
    ("tree.back", None, true),
    ("tree.forward", None, true),
    ("tree.bookmarks", None, true),
    ("tree.add_bookmark", None, true),
    ("tree.remove_bookmark", None, true),
    // v0.6.5 (05 §2.7.1)
    ("tree.compare", None, true),
    ("tree.compare_open", None, false),
    ("tree.compare_toggle_same", None, false),
    ("tree.compare_refresh", None, false),
    ("tree.compare_stop", None, false),
    ("tree.git_stage", None, true),
    ("tree.git_unstage", None, true),
    ("tree.git_discard", None, true),
    ("tree.open", None, false),
    ("tree.expand", None, false),
    ("tree.collapse", None, false),
    ("tree.up", None, false),
    ("tree.down", None, false),
    ("tree.page_up", None, false),
    ("tree.page_down", None, false),
    ("tree.home", None, false),
    ("tree.end", None, false),
    ("tree.leave", None, false),
    // 実行 (v0.6.16。05 §7.1.1、ADR-0096)
    ("task.run", Some(TASK_ARGS), true),
    ("task.run_command", Some(COMMAND_ARGS), true),
    ("task.rerun", None, true),
    ("task.stop", None, true),
    ("task.show_output", None, true),
    ("task.next_result", None, true),
    ("task.previous_result", None, true),
    ("task.edit", None, true),
    ("task.open_result", None, true),
    ("palette.open", None, true),
    ("palette.accept", None, false),
    ("palette.cancel", None, false),
    ("palette.next", None, false),
    ("palette.page_up", None, false),
    ("palette.page_down", None, false),
    ("palette.previous", None, false),
    ("palette.delete_backward", None, false),
    ("palette.cursor_left", None, false),
    ("palette.back", None, false),
    ("palette.select", None, false),
    ("palette.cursor_right", None, false),
    ("palette.cursor_start", None, false),
    ("palette.cursor_end", None, false),
    ("palette.word_left", None, false),
    ("palette.word_right", None, false),
    ("palette.select_left", None, false),
    ("palette.select_right", None, false),
    ("palette.select_start", None, false),
    ("palette.select_end", None, false),
    ("palette.select_word_left", None, false),
    ("palette.select_word_right", None, false),
    ("palette.delete_forward", None, false),
    ("palette.delete_word_backward", None, false),
    ("palette.delete_word_forward", None, false),
    // ヘルプ
    ("help.show", None, true),
    ("help.keys", None, true),
    ("app.check_update", None, true),
    ("help.about", None, true),
    ("menu.open", None, true),
    ("menu.open_file", None, true),
    ("menu.open_edit", None, true),
    ("menu.open_search", None, true),
    ("menu.open_view", None, true),
    ("menu.open_git", None, true),
    ("menu.open_tree", None, true),
    ("menu.open_run", None, true),
    ("menu.open_help", None, true),
    // カーソルと選択
    ("cursor.left", None, true),
    ("cursor.right", None, true),
    ("cursor.up", None, true),
    ("cursor.down", None, true),
    ("cursor.line_start", None, true),
    ("cursor.line_end", None, true),
    ("cursor.page_up", None, true),
    ("cursor.page_down", None, true),
    ("cursor.word_left", None, true),
    ("cursor.word_right", None, true),
    ("cursor.doc_start", None, true),
    ("cursor.doc_end", None, true),
    ("select.left", None, true),
    ("select.right", None, true),
    ("select.up", None, true),
    ("select.down", None, true),
    ("select.line_start", None, true),
    ("select.line_end", None, true),
    ("select.page_up", None, true),
    ("select.page_down", None, true),
    ("select.word_left", None, true),
    ("select.word_right", None, true),
    ("select.doc_start", None, true),
    ("select.doc_end", None, true),
    ("view.cancel", None, false),
    // 入力欄、確認、メニューの中の操作 (一覧には出さない)
    ("input.accept", None, false),
    ("input.accept_previous", None, false),
    ("input.cancel", None, false),
    ("input.next_field", None, false),
    ("input.prev_field", None, false),
    ("input.cursor_left", None, false),
    ("input.cursor_right", None, false),
    ("input.cursor_start", None, false),
    ("input.cursor_end", None, false),
    ("input.delete_backward", None, false),
    ("input.delete_forward", None, false),
    ("input.word_left", None, false),
    ("input.word_right", None, false),
    ("input.select_left", None, false),
    ("input.select_right", None, false),
    ("input.select_start", None, false),
    ("input.select_end", None, false),
    ("input.select_word_left", None, false),
    ("input.select_word_right", None, false),
    ("input.delete_word_backward", None, false),
    ("input.delete_word_forward", None, false),
    ("input.candidate_prev", None, false),
    ("input.candidate_next", None, false),
    ("confirm.prev", None, false),
    ("confirm.next", None, false),
    ("confirm.first", None, false),
    ("confirm.last", None, false),
    ("confirm.accept", None, false),
    ("confirm.cancel", None, false),
    ("menu.left", None, false),
    ("menu.right", None, false),
    ("menu.up", None, false),
    ("menu.down", None, false),
    ("menu.page_up", None, false),
    ("menu.page_down", None, false),
    ("menu.first", None, false),
    ("menu.last", None, false),
    ("menu.accept", None, false),
    ("menu.close", None, false),
    ("menu.back", None, false),
    ("menu.select", None, false),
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
    (Context::Palette, "esc", "palette.back"),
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
    (Context::Input, "ctrl+f", "search.find"),
    (Context::Input, "ctrl+h", "search.replace"),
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
    (Context::Menu, "esc", "menu.back"),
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
            .map(|(id, schema, listed)| CommandSpec {
                id: (*id).to_owned(),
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

    /// フロントエンドのコマンドを登録する。同じ ID があれば断る。
    pub fn register(&mut self, mut spec: CommandSpec) -> Result<(), String> {
        let Err(at) = self.find(&spec.id) else {
            return Err(spec.id);
        };
        spec.extension = true;
        self.order.insert(at, self.specs.len());
        self.specs.push(spec);
        Ok(())
    }

    /// 画面の側の操作を登録する (05 §2.22)。同じ ID があれば、登録せずに偽を返す。
    pub fn add_front(&mut self, c: &crate::menu::FrontCommand) -> bool {
        let spec = CommandSpec {
            id: c.id.clone(),
            args_schema: None,
            listed: true,
            extension: true,
            when: Conditions::NONE,
        };
        self.register(spec).is_ok()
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

    /// フロントエンドの操作の既定のキーを足す。もう割り当てのあるキーは替えず、読めないキーと
    /// あわせて警告の文言として返す (05 §2.22)。
    pub fn add_front(&mut self, commands: &[crate::menu::FrontCommand]) -> Vec<String> {
        let mut warnings = Vec::new();
        for c in commands {
            for (key, ctx) in &c.keys {
                let chord = KeySeq::parse(key);
                match chord.filter(|k| !self.map.contains_key(&(*ctx, *k))) {
                    Some(k) => {
                        let command = c.id.clone();
                        let args = Value::Null;
                        self.map.insert((*ctx, k), Binding { command, args });
                    }
                    None => warnings.push(format!("key={key}")),
                }
            }
        }
        self.index();
        warnings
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

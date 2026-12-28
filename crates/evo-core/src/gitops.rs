//! v0.6.0 の Git の操作 (04 §10.7、05 §2.8.1、ADR-0074〜ADR-0076)。
//!
//! ブランチ、pull、マージ、競合、stash、変更を捨てる、amend、強制の push と、
//! ADR-0074 の追記の操作 (全部ステージ、clean、`.gitignore`、マージのやり方、remote のブランチの削除)。
//! git を動かすのは evo-app のジョブ (`JobKind::GitRun`) で、ここは確かめと結果の扱いを持つ。

use std::path::{Path, PathBuf};

use evo_text::{ChangeSet, Origin, Selection};
use evo_ui::{Message, Notice};

use crate::commands::Context;
use crate::conflict::{self, Take};
use crate::core::{Core, Env, JobPurpose};
use crate::document::{DocRole, ReadOnly};
use crate::git::GitJob;
use crate::gitcmd::GitTouches;
use crate::jobs::{
    DiffSource, DocId, GitBranch, GitChangeKind, GitCmd, GitCommitInfo, GitError, GitLogFilter,
    GitMergeMode, GitOperation, GitPullMode, GitReply, GitStash, JobId, JobKind,
};
use crate::paths::{relative, same, within};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState, Field, InputPurpose, InputState};

/// 一覧のタブの行 (05 §2.8.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitRow {
    /// ブランチ (名前、remote のブランチか、今のブランチか)
    Branch {
        name: String,
        remote: Option<String>,
        current: bool,
    },
    /// stash (`stash@{0}`)
    Stash(String),
    /// コミットの中身のファイル (パス、種類)
    File(PathBuf, char),
    /// 履歴のコミット (ハッシュ。v0.6.1)
    Commit(String),
    /// 履歴の続きを読む行 (v0.6.1)
    More,
    /// 2つの版で比べるファイル (範囲の比較。v0.6.1)
    RevFile {
        path: PathBuf,
        left: String,
        right: String,
    },
    /// タグ (名前。v0.6.2)
    Tag(String),
    /// remote (名前。v0.6.2)
    Remote(String),
    /// 作業ツリー (v0.6.7)
    Worktree(Box<crate::jobs::GitWorktree>),
    /// LFS のファイル (v0.6.7)
    LfsFile(PathBuf),
    /// LFS で扱う形 (v0.6.7)
    LfsPattern(String),
}

/// 一覧のタブの種類。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitListKind {
    /// ブランチの一覧
    Branches,
    /// stash の一覧
    Stashes,
    /// コミットの中身 (版、親)
    Commit { rev: String, parent: Option<String> },
    /// 履歴 (ファイル、絞り込み。v0.6.1)
    Log {
        file: Option<PathBuf>,
        filter: GitLogFilter,
    },
    /// 2つの版の間で変わったファイル (`three_dot` なら分かれた所から。v0.6.1)
    Compare {
        left: String,
        right: String,
        three_dot: bool,
    },
    /// タグの一覧 (v0.6.2)
    Tags,
    /// remote の一覧 (v0.6.2)
    Remotes,
    /// HEAD の動いた記録 (v0.6.7)
    Reflog,
    /// 作業ツリーの一覧 (v0.6.7)
    Worktrees,
    /// 二分探索 (v0.6.7)
    Bisect,
    /// Git LFS (v0.6.7)
    Lfs,
}

/// 一覧のタブ。
#[derive(Debug, Clone)]
pub(crate) struct GitList {
    pub kind: GitListKind,
    pub rows: Vec<Option<GitRow>>,
    /// 履歴で読んだ数 (v0.6.1)
    pub limit: usize,
}

/// 操作が終わった後の続き。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitAfter {
    /// 何もしない (状態を読み直す)
    None,
    /// `.gitignore` に足す行 (追跡しているかを調べた後)
    Ignore(String, PathBuf),
    /// init したフォルダ (v0.6.2)
    Init(PathBuf),
    /// push 済みかを確かめた後に行うこと (v0.6.3)
    Rewrite(crate::gitrewrite::Rewrite),
    /// コミットした (閉じるメッセージの文書)
    Commit(DocId),
    /// rebase が止まった所を確かめた (rebase を始めたところか。v0.6.3)
    RebaseStop(bool),
}

/// 確認の後に動かす Git の操作。
#[derive(Debug, Clone)]
pub(crate) enum GitConfirm {
    /// そのまま動かす
    Run(Box<GitCmd>),
    /// 未保存の文書を保存してから動かす
    SaveThen,
    /// `.gitignore` に足す形を選んだ (行、対象のパス)
    IgnoreForm(String, PathBuf),
    /// `.gitignore` に足して、追跡もやめるか
    IgnoreUntrack(String, PathBuf, bool),
    /// 競合を解決済みにする (印が残っていても)
    Resolve(PathBuf, bool),
    /// push 済みのコミットを直す (直す前のメッセージ)
    Amend(String),
    /// フォルダを新しいリポジトリにする (v0.6.2)
    Init(PathBuf),
    /// reset のやり方を選んだ (先。v0.6.3)
    Reset(crate::jobs::GitResetMode, String),
    /// フォルダをツリーの根にして開く (足した作業ツリー。v0.6.7)
    OpenFolder(PathBuf),
    /// パッチにする変更を選んだ (v0.6.7)
    PatchSource(crate::jobs::GitPatchSource),
    /// 部分的な clone のやり方を選んだ (置く場所。v0.6.7)
    Clone(PathBuf, Box<GitCmd>),
}

/// リポジトリの中のパスを `/` で区切った形にする (Windows では `\\` も区切り)。
fn slashed(rel: &Path) -> String {
    let s = rel.to_string_lossy();
    if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s.into_owned()
    }
}

/// 名前を、`.gitignore` でその名前だけに当たる形にする (04 §10.7)。
fn ignore_pattern(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '\\' | '*' | '?' | '[' => out.extend(['\\', c]),
            // 改行は書けないので、何か1文字に当てる
            '\n' | '\r' => out.push('?'),
            c => out.push(c),
        }
    }
    // 終わりの空白は、git が読み飛ばす
    let kept = out.trim_end_matches(' ').len();
    let spaces = out.split_off(kept);
    out.push_str(&spaces.replace(' ', "\\ "));
    out
}

/// `git.pull_divergent` の値 (06 §6.4)。
pub(crate) fn pull_divergent_mode(s: &str) -> Option<GitPullMode> {
    match s {
        "merge" => Some(GitPullMode::Merge),
        "rebase" => Some(GitPullMode::Rebase),
        _ => None,
    }
}

/// ツリーからまとめて行う Git の操作 (05 §2.7.1)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TreeGitOp {
    Stage,
    Unstage,
    Discard,
}

impl Core {
    /// 確認の枠を出す。既定は「やめる」(ADR-0075)。
    pub(crate) fn git_ask(
        &mut self,
        message: Message,
        details: Vec<String>,
        choices: Vec<(&str, ConfirmAction)>,
    ) {
        let mut c = ConfirmState::new(message, choices).details(details);
        c.selected = c.choices.len().saturating_sub(1);
        c.doc = None;
        self.push_confirm(c);
    }

    /// `.git` のフォルダと作業ツリー。
    fn git_dirs(&self) -> Option<(PathBuf, PathBuf)> {
        let r = self.git.repo.as_ref()?;
        Some((r.workdir.clone(), r.git_dir.clone()))
    }

    /// 操作を動かす (確かめは済んでいる)。
    pub(crate) fn git_run(&mut self, cmd: GitCmd, after: GitAfter) {
        let Some((workdir, git_dir)) = self.git_dirs() else {
            return;
        };
        self.git_start(workdir, git_dir, cmd, after);
    }

    /// 作業フォルダを渡して操作を動かす。Git の操作は、どれもここを通る (04 §10.6.1)。
    pub(crate) fn git_start(
        &mut self,
        workdir: PathBuf,
        git_dir: PathBuf,
        cmd: GitCmd,
        after: GitAfter,
    ) {
        let traits = cmd.traits();
        if traits.remote.is_some() && self.git.remote.is_some() {
            self.info("notice-git-remote-busy");
            return;
        }
        if traits.rewrites
            && self
                .jobs
                .values()
                .any(|p| matches!(p, JobPurpose::Git(GitJob::Run(c, _)) if c.traits().rewrites))
        {
            self.info("notice-git-busy");
            return;
        }
        let doc = self.main_id();
        let id = self.start_job(
            doc,
            JobKind::GitRun {
                workdir,
                git_dir,
                cmd: Box::new(cmd.clone()),
            },
            JobPurpose::Git(GitJob::Run(Box::new(cmd), after)),
        );
        if let Some(op) = traits.remote {
            self.git.remote = Some((id, op));
            self.git.progress = None;
        }
        self.redraw = true;
    }

    /// 未保存の文書がリポジトリの中にあれば尋ね、なければ動かす (ADR-0075)。
    pub(crate) fn git_guarded(&mut self, cmd: GitCmd) {
        let Some(repo) = self.git.repo.clone() else {
            return;
        };
        let unsaved: Vec<String> = self
            .docs
            .values()
            .filter(|d| d.is_modified())
            .filter_map(|d| d.path.as_ref())
            .filter(|p| within(p, &repo.workdir))
            .map(|p| {
                sanitize(
                    &relative(p, &repo.workdir)
                        .unwrap_or_else(|| p.clone())
                        .to_string_lossy(),
                )
            })
            .collect();
        if unsaved.is_empty() || !cmd.traits().rewrites {
            self.git_run(cmd, GitAfter::None);
            return;
        }
        self.git.pending = Some(Box::new(cmd));
        self.git_ask(
            Message::new("confirm-git-unsaved"),
            unsaved,
            vec![
                (
                    "choice-git-save-continue",
                    ConfirmAction::Git(Box::new(GitConfirm::SaveThen)),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    /// 確認で選んだ Git の操作。
    pub(crate) fn git_confirmed(&mut self, c: GitConfirm, env: &Env<'_>) {
        match c {
            GitConfirm::Run(cmd) => self.git_guarded(*cmd),
            GitConfirm::SaveThen => {
                let Some(repo) = self.git.repo.clone() else {
                    return;
                };
                let ids: Vec<DocId> = self
                    .docs
                    .values()
                    .filter(|d| {
                        d.is_modified() && d.path.as_ref().is_some_and(|p| within(p, &repo.workdir))
                    })
                    .map(|d| d.id)
                    .collect();
                for id in ids {
                    self.with_doc(id, |c| {
                        c.cmd_save(Some(crate::core::AfterSave::GitPending), env);
                    });
                }
                self.git_pending_check();
            }
            GitConfirm::IgnoreForm(line, path) => {
                self.git_run(
                    GitCmd::IsTracked(path.clone()),
                    GitAfter::Ignore(line, path),
                );
            }
            GitConfirm::IgnoreUntrack(line, path, untrack) => {
                self.git_ignore_write(line, untrack.then_some(path), env);
            }
            GitConfirm::Resolve(path, keep) => {
                self.git_run(GitCmd::Resolve { path, keep }, GitAfter::None);
            }
            GitConfirm::Amend(msg) => self.git_commit_doc(Some(msg), true),
            GitConfirm::Init(dir) => self.git_init_run(dir),
            GitConfirm::Reset(mode, rev) => self.git_reset_chosen(mode, rev),
            GitConfirm::OpenFolder(dir) => self.open_folder(dir),
            GitConfirm::PatchSource(s) => self.git_patch_changes_file(s),
            GitConfirm::Clone(parent, cmd) => self.git_run_in(parent, *cmd),
        }
    }

    /// 保存が終わった: 待っている操作があり、未保存の文書がなくなっていれば動かす。
    pub(crate) fn git_pending_check(&mut self) {
        let Some(repo) = self.git.repo.clone() else {
            self.git.pending = None;
            return;
        };
        if self.git.pending.is_none() {
            return;
        }
        let waiting = self.docs.values().any(|d| {
            (d.is_modified() || d.saving.is_some())
                && d.path.as_ref().is_some_and(|p| within(p, &repo.workdir))
        });
        if !waiting && let Some(cmd) = self.git.pending.take() {
            self.git_run(*cmd, GitAfter::None);
        }
    }

    /// 保存に失敗した: 待っている操作をやめる。
    pub(crate) fn git_pending_cancel(&mut self) {
        if self.git.pending.take().is_some() {
            self.info("notice-git-pending-cancelled");
        }
    }

    /// v0.6 のコマンド。扱ったら真。
    pub(crate) fn git_v6_command(&mut self, id: &str, env: &Env<'_>) -> bool {
        match id {
            "git.branches" => self.git_list_open(GitListKind::Branches),
            "git.stashes" => self.git_list_open(GitListKind::Stashes),
            "git.branch_create" => self.git_branch_create(),
            "git.switch" => self.git_switch(),
            "git.branch_rename" => self.git_branch_rename(),
            "git.branch_delete" => self.git_branch_delete(),
            "git.pull" => self.git_guarded(GitCmd::Pull(GitPullMode::Default)),
            "git.push_force" => self.git_push_force(),
            "git.merge" => self.git_merge(GitMergeMode::Default),
            "git.merge_selected" => self.git_merge_selected(),
            "git.more" => self.git_more(),
            "git.merge_no_ff" => self.git_merge(GitMergeMode::NoFf),
            "git.merge_squash" => self.git_merge(GitMergeMode::Squash),
            "git.continue" => self.git_continue(),
            "git.abort" => self.git_abort(),
            "git.skip" => self.git_skip(),
            "git.stash" => self.git_stash_ask(false),
            "git.stash_include_untracked" => self.git_stash_ask(true),
            "git.stash_apply" => self.git_stash_row(|name| GitCmd::StashApply { name, pop: false }),
            "git.stash_pop" => self.git_stash_row(|name| GitCmd::StashApply { name, pop: true }),
            "git.stash_drop" => self.git_stash_drop(),
            "git.stash_show" => self.git_stash_show(),
            "git.discard" => self.git_discard(),
            "git.discard_all" => self.git_discard_all(),
            "git.commit_amend" => self.git_run(GitCmd::HeadMessage, GitAfter::None),
            "git.stage_all" => self.git_run(GitCmd::StageAll, GitAfter::None),
            "git.unstage_all" => self.git_run(GitCmd::UnstageAll, GitAfter::None),
            "git.clean" => self.git_run(GitCmd::Untracked, GitAfter::None),
            "git.ignore" => self.git_ignore(),
            "git.take_ours_file" => self.git_take_side(true),
            "git.take_theirs_file" => self.git_take_side(false),
            "git.compare_conflict" => self.git_compare_conflict(),
            "git.log" => self.git_log_open(false, GitLogFilter::default()),
            "git.log_file" => self.git_log_open(true, GitLogFilter::default()),
            "git.log_filter" => self.git_log_filter(),
            "git.log_open" => self.git_log_enter(),
            "git.checkout_revision" => self.git_checkout_revision(),
            "git.diff_with_revision" => self.git_diff_with_revision(env),
            "git.compare_revisions" => self.git_compare_revisions(),
            "git.blame" => self.blame_toggle(env),
            "git.blame_open_commit" => self.blame_open_commit(),
            "git.stage_lines" => self.git_lines(true),
            "git.unstage_lines" => self.git_lines(false),
            _ => return self.git_repo_command(id, env),
        }
        true
    }

    // ---- 一覧のタブ ----

    /// 一覧のタブを開き、中身を求める。
    pub(crate) fn git_list_open(&mut self, kind: GitListKind) {
        let existing = self
            .docs
            .values()
            .find(|d| matches!(&d.role, DocRole::GitList(l) if l.kind == kind))
            .map(|d| d.id);
        let doc = self.git_tab(existing);
        if let Some(d) = self.docs.get_mut(&doc) {
            d.read_only = Some(ReadOnly::GitList);
            if !matches!(d.role, DocRole::GitList(_)) {
                d.role = DocRole::GitList(Box::new(GitList {
                    kind: kind.clone(),
                    rows: Vec::new(),
                    limit: crate::gitlog::LOG_PAGE,
                }));
            }
        }
        self.git_list_load(kind, crate::gitlog::LOG_PAGE);
    }

    /// 一覧のタブの中身を求める (`limit` は履歴で読む数)。
    pub(crate) fn git_list_load(&mut self, kind: GitListKind, limit: usize) {
        let cmd = match kind {
            GitListKind::Branches => GitCmd::Branches,
            GitListKind::Stashes => GitCmd::Stashes,
            GitListKind::Commit { rev, .. } => GitCmd::ShowCommit(rev),
            GitListKind::Log { file, filter } => GitCmd::Log {
                file,
                filter,
                limit,
            },
            GitListKind::Compare {
                left,
                right,
                three_dot,
            } => GitCmd::Compare {
                left,
                right,
                three_dot,
            },
            GitListKind::Tags => GitCmd::Tags,
            GitListKind::Remotes => GitCmd::Remotes,
            GitListKind::Reflog => GitCmd::Reflog(limit),
            GitListKind::Worktrees => GitCmd::Worktrees,
            GitListKind::Bisect => GitCmd::Bisect,
            GitListKind::Lfs => GitCmd::Lfs,
        };
        self.git_run(cmd, GitAfter::None);
    }

    /// 開いている一覧のタブを読み直す (状態が変わった)。
    pub(crate) fn git_lists_refresh(&mut self) {
        // コミットの中身と範囲の比較は変わらないので読み直さない
        let kinds: Vec<(GitListKind, usize)> = self
            .docs
            .values()
            .filter_map(|d| match &d.role {
                DocRole::GitList(l)
                    if !matches!(
                        l.kind,
                        GitListKind::Commit { .. } | GitListKind::Compare { .. }
                    ) =>
                {
                    Some((l.kind.clone(), l.limit))
                }
                _ => None,
            })
            .collect();
        for (k, limit) in kinds {
            self.git_list_load(k, limit);
        }
    }

    /// 一覧のタブの本文を入れる。
    pub(crate) fn git_list_fill(
        &mut self,
        kind: GitListKind,
        title: Message,
        out: String,
        rows: Vec<Option<GitRow>>,
    ) {
        let Some(doc) = self
            .docs
            .values()
            .find(|d| matches!(&d.role, DocRole::GitList(l) if l.kind == kind))
            .map(|d| d.id)
        else {
            return;
        };
        let old_lines = self.list_lines(doc);
        if let Some(d) = self.docs.get_mut(&doc) {
            let limit = match &d.role {
                DocRole::GitList(l) => l.limit,
                _ => crate::gitlog::LOG_PAGE,
            };
            d.set_text(evo_text::Text::from_str(&out));
            d.version += 1;
            d.read_only = Some(ReadOnly::GitList);
            d.title = Some(title);
            d.role = DocRole::GitList(Box::new(GitList { kind, rows, limit }));
        }
        self.keep_list_lines(doc, &old_lines);
        self.git_list_first_row(doc);
        self.redraw = true;
    }

    /// カーソルが1行目 (キーの案内) にあれば、最初の項目の行へ移す
    /// (開いてすぐ文字のキーがその行に効くように。v0.6.3)。
    fn git_list_first_row(&mut self, doc: DocId) {
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        let DocRole::GitList(l) = &d.role else {
            return;
        };
        let Some(line) = l.rows.iter().position(Option::is_some) else {
            return;
        };
        let p = d.text.line_start(line);
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            if d.text.line_of(v.selection.primary().head) == 0 {
                v.selection = Selection::point(p);
            }
        }
    }

    /// 一覧のタブの文脈ごとの、案内に出すコマンドと英語の言葉。
    pub(crate) fn list_hint_commands(ctx: Context) -> &'static [(&'static str, &'static str)] {
        match ctx {
            // よく使うものを先に (幅が足りないと右が切れるため)
            Context::Changes => &[
                ("git.stage", "Stage"),
                ("git.open_change", "Open"),
                ("git.commit", "Commit"),
                ("git.pull", "Pull"),
                ("git.push", "Push"),
                ("git.discard", "Discard"),
                ("git.stage_all", "Stage all"),
                ("git.unstage_all", "Unstage all"),
                ("git.fetch", "Fetch"),
                ("git.branches", "Branches"),
                ("git.stash", "Stash"),
                ("git.ignore", "Ignore"),
                ("git.take_ours_file", "Current side"),
                ("git.take_theirs_file", "Incoming side"),
            ],
            Context::Branches => &[
                ("git.switch", "Switch"),
                ("git.branch_create", "Create"),
                ("git.merge_selected", "Merge"),
                ("git.branch_rename", "Rename"),
                ("git.branch_delete", "Delete"),
                ("git.worktree_add", "Worktree"),
                ("git.fetch", "Fetch"),
                ("git.pull", "Pull"),
            ],
            Context::Log => &[
                ("git.log_open", "Open"),
                ("git.log_filter", "Filter"),
                ("git.branch_create", "Branch"),
                ("git.checkout_revision", "Checkout"),
                ("git.diff_with_revision", "Compare"),
                ("git.compare_revisions", "Compare range"),
                ("git.tag_create", "Tag"),
                ("git.cherry_pick", "Cherry-pick"),
                ("git.revert", "Revert"),
                ("git.reset", "Reset"),
                ("git.rebase_interactive", "Rebase"),
                ("git.patch_create", "Patch"),
                ("git.bisect_start", "Bisect"),
                ("git.worktree_add", "Worktree"),
            ],
            Context::Tags => &[
                ("git.tag_show", "Show"),
                ("git.tag_create", "Create"),
                ("git.tag_push", "Push"),
                ("git.tag_delete", "Delete"),
            ],
            Context::Remotes => &[
                ("git.remote_add", "Add"),
                ("git.remote_set_url", "Change URL"),
                ("git.remote_rename", "Rename"),
                ("git.remote_remove", "Delete"),
                ("git.fetch_all", "Fetch all"),
            ],
            Context::RebaseTodo => &[
                ("git.todo_pick", "Pick"),
                ("git.todo_reword", "Reword"),
                ("git.todo_edit", "Stop"),
                ("git.todo_squash", "Squash"),
                ("git.todo_fixup", "Fixup"),
                ("git.todo_drop", "Drop"),
                ("git.rebase_todo_confirm", "Start"),
                ("git.todo_cancel", "Cancel"),
                ("git.todo_move_up", "Up"),
                ("git.todo_move_down", "Down"),
                ("git.todo_undo", "Undo"),
            ],
            Context::Reflog => &[
                ("git.log_open", "Open"),
                ("git.branch_create", "Branch"),
                ("git.checkout_revision", "Checkout"),
                ("git.reset", "Reset"),
                ("git.tag_create", "Tag"),
            ],
            Context::Worktrees => &[
                ("git.worktree_open", "Open"),
                ("git.worktree_add", "Add"),
                ("git.worktree_remove", "Delete"),
                ("git.worktree_lock", "Lock/unlock"),
                ("git.worktree_prune", "Clean up"),
            ],
            Context::Bisect => &[
                ("git.bisect_good", "Good"),
                ("git.bisect_bad", "Bad"),
                ("git.bisect_skip", "Skip"),
                ("git.bisect_reset", "Finish"),
                ("git.bisect_start", "Start"),
                ("git.log_open", "Open"),
            ],
            Context::Lfs => &[
                ("git.lfs_open", "Open"),
                ("git.lfs_lock", "Lock"),
                ("git.lfs_unlock", "Unlock"),
                ("git.lfs_locks", "Ask server for locks"),
                ("git.lfs_track", "Add pattern"),
                ("git.lfs_untrack", "Remove pattern"),
                ("git.lfs_pull", "Download"),
                ("git.lfs_install", "Set up"),
            ],
            Context::Sparse => &[
                ("git.sparse_toggle", "Toggle"),
                ("git.sparse_expand", "Expand"),
                ("git.sparse_apply", "Apply"),
                ("git.sparse_disable", "Everything"),
                ("git.sparse_cancel", "Close"),
            ],
            Context::FolderCompare => &[
                ("tree.compare_open", "Open"),
                ("tree.compare_toggle_same", "Show same"),
            ],
            Context::CharCheck => &[
                ("chars.toggle", "Toggle"),
                ("chars.open", "Go to"),
                ("chars.apply", "Fix marked"),
            ],
            Context::TaskOutput => &[
                ("task.open_result", "Open"),
                ("task.next_result", "Next place"),
                ("task.previous_result", "Previous place"),
            ],
            Context::Table => &[
                ("table.next_cell", "Next cell"),
                ("table.previous_cell", "Previous cell"),
                ("table.cell_below", "Cell below"),
                ("table.insert_row", "Add row"),
                ("table.next_irregular", "Next uneven row"),
                ("table.previous_irregular", "Previous uneven row"),
            ],
            Context::Stashes => &[
                ("git.stash_show", "Show"),
                ("git.stash_apply", "Apply"),
                ("git.stash_pop", "Pop"),
                ("git.stash", "Stash"),
                ("git.stash_drop", "Delete"),
            ],
            // どの一覧にも共通 (05 §3.6)
            Context::List => &[("list.refresh", "Refresh"), ("list.close", "Close")],
            _ => &[],
        }
    }

    /// 一覧のタブの1行目に出すキーの案内 (今のキー割り当てから作る。ADR-0077)。
    /// 操作の一覧 (?) は、右が切れても見えるように先頭に置く (05 §3.6)。
    pub(crate) fn git_list_hint(&self, ctx: Context) -> String {
        let mut parts = Vec::new();
        if let Some(k) = self.keymap.keys_for(Context::List, "view.actions").first() {
            parts.push(format!(
                "{k} {}",
                self.label_or("hint-view-actions", "Actions")
            ));
        }
        let own = Self::list_hint_commands(ctx).iter().map(|c| (ctx, c));
        let common = Self::list_hint_commands(Context::List)
            .iter()
            .map(|c| (Context::List, c));
        for (ctx, (cmd, fallback)) in own.chain(common) {
            let Some(key) = self
                .keymap
                .keys_for(ctx, cmd)
                .first()
                .map(ToString::to_string)
            else {
                continue;
            };
            let id = format!("hint-{}", cmd.replace(['.', '_'], "-"));
            parts.push(format!("{key} {}", self.label_or(&id, fallback)));
        }
        let mut out = parts.join(" ");
        let tail = self.label_or("hint-git-ime", "(letter keys need Japanese input off)");
        out.push_str("  ");
        out.push_str(&tail);
        out
    }

    /// 一覧のタブの文脈ごとの案内の文言 ID (訳してもらう)。
    pub(crate) fn git_hint_label_ids() -> Vec<String> {
        let mut ids: Vec<String> = [
            "git.open_change",
            "git.stage",
            "git.stage_all",
            "git.unstage_all",
            "git.discard",
            "git.commit",
            "git.fetch",
            "git.pull",
            "git.push",
            "git.branches",
            "git.stash",
            "git.ignore",
            "git.take_ours_file",
            "git.take_theirs_file",
            "git.switch",
            "git.branch_create",
            "git.merge_selected",
            "git.branch_rename",
            "git.branch_delete",
            "git.stash_show",
            "git.stash_apply",
            "git.stash_pop",
            "git.stash_drop",
            "git.log_open",
            "git.log_filter",
            "git.checkout_revision",
            "git.diff_with_revision",
            "git.compare_revisions",
            "git.tag_show",
            "git.tag_create",
            "git.tag_push",
            "git.tag_delete",
            "git.remote_add",
            "git.remote_set_url",
            "git.remote_rename",
            "git.remote_remove",
            "git.fetch_all",
            "git.cherry_pick",
            "git.revert",
            "git.reset",
            "git.rebase_interactive",
            "git.todo_pick",
            "git.todo_reword",
            "git.todo_edit",
            "git.todo_squash",
            "git.todo_fixup",
            "git.todo_drop",
            "git.todo_move_up",
            "git.todo_move_down",
            "git.todo_undo",
            "git.rebase_todo_confirm",
            "git.todo_cancel",
            "git.worktree_open",
            "git.worktree_add",
            "git.worktree_remove",
            "git.worktree_lock",
            "git.worktree_prune",
            "git.bisect_good",
            "git.bisect_bad",
            "git.bisect_skip",
            "git.bisect_reset",
            "git.bisect_start",
            "git.lfs_open",
            "git.lfs_lock",
            "git.lfs_unlock",
            "git.lfs_locks",
            "git.lfs_track",
            "git.lfs_untrack",
            "git.lfs_pull",
            "git.lfs_install",
            "git.sparse_toggle",
            "git.sparse_expand",
            "git.sparse_apply",
            "git.sparse_disable",
            "git.sparse_cancel",
            "git.patch_create",
        ]
        .iter()
        .map(|c| format!("hint-{}", c.replace(['.', '_'], "-")))
        .collect();
        for c in [
            "tree.compare_open",
            "tree.compare_toggle_same",
            "chars.toggle",
            "chars.open",
            "chars.apply",
            "task.open_result",
            "task.next_result",
            "task.previous_result",
            "view.actions",
            "list.refresh",
            "list.close",
        ] {
            ids.push(format!("hint-{}", c.replace(['.', '_'], "-")));
        }
        ids.push("hint-git-ime".into());
        for id in [
            "char-check-found",
            "char-check-marked",
            "char-check-empty",
            "char-check-delete",
            "task-output-exit",
            "task-output-stopped",
            "task-output-failed",
        ] {
            ids.push(id.into());
        }
        ids.extend(crate::charcheck::CharKind::ALL.map(|k| k.label().0.to_owned()));
        ids
    }

    pub(crate) fn label_or(&self, id: &str, fallback: &str) -> String {
        self.labels
            .get(id)
            .cloned()
            .unwrap_or_else(|| fallback.to_string())
    }

    fn git_fill_branches(&mut self, list: Vec<GitBranch>) {
        let mut out = format!("{}\n", self.git_list_hint(Context::Branches));
        let mut rows = vec![None];
        for (remote, id, fallback) in [
            (false, "git-branches-local", "Local branches"),
            (true, "git-branches-remote", "Remote branches"),
        ] {
            let part: Vec<&GitBranch> = list
                .iter()
                .filter(|b| b.remote.is_some() == remote)
                .collect();
            out.push_str(&format!(
                "{} ({})\n",
                self.label_or(id, fallback),
                part.len()
            ));
            rows.push(None);
            for b in part {
                let mark = if b.current { '*' } else { ' ' };
                let ab = match b.ahead_behind {
                    Some((a, bh)) if a > 0 || bh > 0 => {
                        let mut s = String::new();
                        if a > 0 {
                            s.push_str(&format!("↑{a}"));
                        }
                        if bh > 0 {
                            if !s.is_empty() {
                                s.push(' ');
                            }
                            s.push_str(&format!("↓{bh}"));
                        }
                        format!("  {s}")
                    }
                    _ => String::new(),
                };
                out.push_str(&format!(
                    "{mark} {}{ab}  {}  {}\n",
                    sanitize(&b.name),
                    sanitize(&b.date),
                    sanitize(&b.subject)
                ));
                rows.push(Some(GitRow::Branch {
                    name: b.name.clone(),
                    remote: b.remote.clone(),
                    current: b.current,
                }));
            }
            out.push('\n');
            rows.push(None);
        }
        let title = Message::new("git-branches-title");
        self.git_list_fill(GitListKind::Branches, title, out, rows);
    }

    fn git_fill_stashes(&mut self, list: Vec<GitStash>) {
        let mut out = format!(
            "{}\n{} ({})\n",
            self.git_list_hint(Context::Stashes),
            self.label_or("git-stashes-heading", "Stashes"),
            list.len()
        );
        let mut rows = vec![None, None];
        for s in list {
            out.push_str(&format!(
                "  {}  {}  {}\n",
                sanitize(&s.name),
                sanitize(&s.date),
                sanitize(&s.message)
            ));
            rows.push(Some(GitRow::Stash(s.name)));
        }
        self.git_list_fill(
            GitListKind::Stashes,
            Message::new("git-stashes-title"),
            out,
            rows,
        );
    }

    fn git_fill_commit(&mut self, rev: String, info: GitCommitInfo) {
        let root = self
            .git
            .repo
            .as_ref()
            .map(|r| r.workdir.clone())
            .unwrap_or_default();
        let mut out = String::new();
        let mut rows = Vec::new();
        let line = |out: &mut String, rows: &mut Vec<Option<GitRow>>, s: String| {
            out.push_str(&s);
            out.push('\n');
            rows.push(None);
        };
        line(
            &mut out,
            &mut rows,
            format!("commit {}", sanitize(&info.hash)),
        );
        if info.parents.len() > 1 {
            let p: Vec<String> = info
                .parents
                .iter()
                .map(|p| p.chars().take(7).collect())
                .collect();
            line(&mut out, &mut rows, format!("Merge: {}", p.join(" ")));
        }
        line(
            &mut out,
            &mut rows,
            format!("Author: {}", sanitize(&info.author)),
        );
        line(
            &mut out,
            &mut rows,
            format!("Date:   {}", sanitize(&info.date)),
        );
        line(&mut out, &mut rows, String::new());
        for l in info.message.lines() {
            line(&mut out, &mut rows, format!("    {}", sanitize(l)));
        }
        line(&mut out, &mut rows, String::new());
        line(
            &mut out,
            &mut rows,
            format!(
                "{} ({})",
                self.label_or("git-commit-files", "Files"),
                info.files.len()
            ),
        );
        for (k, p) in &info.files {
            let rel = relative(p, &root).unwrap_or_else(|| p.clone());
            out.push_str(&format!("  {k}  {}\n", sanitize(&rel.to_string_lossy())));
            rows.push(Some(GitRow::File(p.clone(), *k)));
        }
        let short: String = info.hash.chars().take(7).collect();
        let kind = GitListKind::Commit {
            rev: rev.clone(),
            parent: info.parents.first().cloned(),
        };
        // 開いたときの種類 (親なし) のタブを、親の分かった種類に置き換える
        for d in self.docs.values_mut() {
            if let DocRole::GitList(l) = &mut d.role
                && matches!(&l.kind, GitListKind::Commit { rev: r, .. } if *r == rev)
            {
                l.kind = kind.clone();
            }
        }
        let title = Message::new("git-commit-view-title").arg("hash", short);
        self.git_list_fill(kind, title, out, rows);
    }

    /// 一覧のタブの、カーソルのある行。
    pub(crate) fn git_list_row(&self) -> Option<(GitListKind, GitRow)> {
        let doc = self.cur_doc();
        let DocRole::GitList(list) = &doc.role else {
            return None;
        };
        let line = doc.text.line_of(self.cur_view().selection.primary().head);
        let row = list.rows.get(line).cloned().flatten()?;
        Some((list.kind.clone(), row))
    }

    // ---- ブランチ ----

    /// ブランチの一覧の、選んだブランチ。
    fn git_branch_row(&self) -> Option<(String, Option<String>, bool)> {
        match self.git_list_row() {
            Some((
                _,
                GitRow::Branch {
                    name,
                    remote,
                    current,
                },
            )) => Some((name, remote, current)),
            _ => None,
        }
    }

    fn git_branch_create(&mut self) {
        let start = self
            .git_branch_row()
            .map(|(n, ..)| n)
            .or_else(|| self.git_log_row());
        self.open_input(InputState::new(
            evo_ui::InputKind::Name,
            InputPurpose::GitBranchCreate(start),
            vec![Field::new("input-branch-name", String::new())],
        ));
    }

    /// 入力欄で決めたブランチの名前。
    pub(crate) fn git_branch_create_accept(&mut self, start: Option<String>, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.input = None;
        self.git_guarded(GitCmd::BranchCreate {
            name: name.to_string(),
            start,
        });
    }

    fn git_switch(&mut self) {
        match self.git_branch_row() {
            Some((_, _, true)) => self.info("notice-git-already-current"),
            Some((name, remote, false)) => self.git_guarded(GitCmd::Switch {
                name,
                remote: remote.is_some(),
                stash: false,
            }),
            None => self.git_pick(GitPickPurpose::Switch),
        }
    }

    fn git_branch_rename(&mut self) {
        let Some((name, remote, _)) = self.git_branch_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        if remote.is_some() {
            self.info("notice-git-remote-branch");
            return;
        }
        self.open_input(InputState::new(
            evo_ui::InputKind::Name,
            InputPurpose::GitBranchRename(name.clone()),
            vec![Field::new("input-branch-name", name)],
        ));
    }

    /// 入力欄で決めた新しい名前。
    pub(crate) fn git_branch_rename_accept(&mut self, old: String, new: &str) {
        let new = new.trim();
        if new.is_empty() {
            return;
        }
        self.input = None;
        self.git_run(
            GitCmd::BranchRename {
                old,
                new: new.to_string(),
            },
            GitAfter::None,
        );
    }

    fn git_branch_delete(&mut self) {
        let Some((name, remote, current)) = self.git_branch_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        if current {
            self.info("notice-git-delete-current");
            return;
        }
        let shown = sanitize(&name);
        let (msg, cmd) = match remote {
            Some(r) => {
                let branch = name
                    .strip_prefix(&format!("{r}/"))
                    .unwrap_or(&name)
                    .to_string();
                (
                    Message::new("confirm-git-delete-remote-branch").arg("name", shown),
                    GitCmd::RemoteBranchDelete { remote: r, branch },
                )
            }
            None => (
                Message::new("confirm-git-delete-branch").arg("name", shown),
                GitCmd::BranchDelete { name, force: false },
            ),
        };
        self.git_ask(
            msg,
            Vec::new(),
            vec![
                (
                    "choice-delete",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    /// `git.merge` などは、どこから使っても枠でブランチを選ぶ (ADR-0077)。
    fn git_merge(&mut self, mode: GitMergeMode) {
        self.git_pick(GitPickPurpose::Merge(mode));
    }

    /// `git.more`: パレットを `git` で絞った状態で開く (メニューから外した操作を探す。ADR-0077)。
    fn git_more(&mut self) {
        self.close_palette();
        self.palette = Some(crate::palette::PaletteState {
            query: crate::field::Field::new("", "git".into()),
            ..Default::default()
        });
        self.menu = None;
        self.help = None;
        self.redraw = true;
    }

    /// ブランチの一覧の M: カーソルの行のブランチを、確かめてからマージする (ADR-0077)。
    fn git_merge_selected(&mut self) {
        match self.git_branch_row() {
            None => self.info("notice-git-pick-row"),
            Some((_, _, true)) => self.info("notice-git-merge-self"),
            Some((branch, ..)) => {
                let current = self.git_branch().unwrap_or_default();
                let msg = Message::new("confirm-git-merge-branch")
                    .arg("name", sanitize(&branch))
                    .arg("current", sanitize(&current));
                self.git_ask(
                    msg,
                    Vec::new(),
                    vec![
                        (
                            "choice-git-merge",
                            ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(
                                GitCmd::Merge {
                                    branch,
                                    mode: GitMergeMode::Default,
                                },
                            )))),
                        ),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                );
            }
        }
    }

    fn git_push_force(&mut self) {
        self.git_ask(
            Message::new("confirm-git-push-force"),
            Vec::new(),
            vec![
                (
                    "choice-git-push-force",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::PushForce)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    // ---- ブランチを枠で選ぶ ----

    /// パレットの枠でブランチを選ぶ (05 §2.8.1)。一覧はジョブで求める。
    fn git_pick(&mut self, purpose: GitPickPurpose) {
        self.git.pick = Some(purpose);
        self.git_run(GitCmd::Branches, GitAfter::None);
    }

    // ---- 進行中の操作 ----

    fn git_operation(&self) -> Option<GitOperation> {
        self.git.info.as_ref().and_then(|i| i.operation)
    }

    /// やめる、飛ばすは確認してから動かす (途中まで解いた競合が消えるため。ADR-0077)。
    fn git_ask_run(&mut self, message: &str, choice: &'static str, cmd: GitCmd) {
        self.git_ask(
            Message::new(message),
            Vec::new(),
            vec![
                (
                    choice,
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    fn git_abort(&mut self) {
        match self.git_operation() {
            Some(GitOperation::Bisect) => self.git_bisect_reset(),
            Some(op) => self.git_ask(
                Message::new("confirm-git-abort"),
                Vec::new(),
                vec![
                    (
                        "choice-git-abort",
                        ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::Abort(op))))),
                    ),
                    ("choice-git-abort-keep", ConfirmAction::Cancel),
                ],
            ),
            None => self.info("notice-git-no-operation"),
        }
    }

    fn git_skip(&mut self) {
        match self.git_operation() {
            Some(GitOperation::Bisect) => {
                self.git_bisect_mark(crate::jobs::GitBisectMark::Skip);
            }
            Some(
                op @ (GitOperation::Rebase(..) | GitOperation::CherryPick | GitOperation::Am(..)),
            ) => self.git_ask_run("confirm-git-skip", "choice-git-skip", GitCmd::Skip(op)),
            Some(_) => self.info("notice-git-skip-unavailable"),
            None => self.info("notice-git-no-operation"),
        }
    }

    fn git_continue(&mut self) {
        let Some(op) = self.git_operation() else {
            self.info("notice-git-no-operation");
            return;
        };
        if op == GitOperation::Bisect {
            // 二分探索は、印を付けると進む (v0.6.7)
            self.info("notice-git-bisect-continue");
            self.git_list_open(GitListKind::Bisect);
            return;
        }
        let conflicts = self.git.info.as_ref().is_some_and(|i| {
            i.unstaged
                .iter()
                .any(|c| c.kind == GitChangeKind::Conflicted)
        });
        if conflicts {
            self.info("notice-git-conflicts-left");
            return;
        }
        if op == GitOperation::Merge {
            // マージはコミットの文書でメッセージを確かめてからコミットする (ADR-0075)
            self.git_run(GitCmd::GitFileMessage("MERGE_MSG".into()), GitAfter::None);
        } else {
            self.git_guarded(GitCmd::Continue(op));
        }
    }

    // ---- stash ----

    fn git_stash_ask(&mut self, untracked: bool) {
        self.open_input(InputState::new(
            evo_ui::InputKind::Name,
            InputPurpose::GitStash(untracked),
            vec![Field::new("input-stash-message", String::new())],
        ));
    }

    /// 入力欄で決めた stash のメッセージ (空でよい)。
    pub(crate) fn git_stash_accept(&mut self, untracked: bool, message: &str) {
        self.input = None;
        self.git_guarded(GitCmd::StashPush {
            message: message.trim().to_string(),
            untracked,
        });
    }

    fn git_stash_name(&mut self) -> Option<String> {
        match self.git_list_row() {
            Some((_, GitRow::Stash(name))) => Some(name),
            _ => {
                // 一覧の外では一番新しいもの
                if matches!(self.cur_doc().role, DocRole::GitList(_)) {
                    self.info("notice-git-pick-row");
                    None
                } else {
                    Some("stash@{0}".into())
                }
            }
        }
    }

    fn git_stash_row(&mut self, f: impl FnOnce(String) -> GitCmd) {
        if let Some(name) = self.git_stash_name() {
            self.git_guarded(f(name));
        }
    }

    fn git_stash_drop(&mut self) {
        let Some(name) = self.git_stash_name() else {
            return;
        };
        self.git_ask(
            Message::new("confirm-git-stash-drop").arg("name", sanitize(&name)),
            Vec::new(),
            vec![
                (
                    "choice-delete",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::StashDrop(
                        name,
                    ))))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    fn git_stash_show(&mut self) {
        if let Some(name) = self.git_stash_name() {
            self.git_list_open(GitListKind::Commit {
                rev: name,
                parent: None,
            });
        }
    }

    // ---- 変更を捨てる ----

    /// 変更の一覧の今の行 (パス、ステージした変更か)。
    fn git_changes_row(&self) -> Option<(PathBuf, bool)> {
        self.git_row()
    }

    fn git_kind_of(&self, path: &Path, staged: bool) -> Option<GitChangeKind> {
        let info = self.git.info.as_ref()?;
        let list = if staged { &info.staged } else { &info.unstaged };
        list.iter().find(|c| c.path == path).map(|c| c.kind)
    }

    pub(crate) fn git_history_limits(&self) -> Option<crate::jobs::HistoryLimits> {
        self.settings
            .history_enabled
            .then_some(crate::jobs::HistoryLimits {
                max_versions: self.settings.history_max_versions,
                max_total: self.settings.history_max_total,
            })
    }

    fn git_discard(&mut self) {
        let in_list = matches!(self.cur_doc().role, DocRole::GitChanges(_));
        let (path, row_staged) = if in_list {
            match self.git_changes_row() {
                Some(r) => r,
                None => {
                    self.info("notice-git-pick-file");
                    return;
                }
            }
        } else {
            match self.main().path.clone() {
                Some(p) => (p, false),
                None => {
                    self.info("notice-no-file");
                    return;
                }
            }
        };
        let unstaged = self.git_kind_of(&path, false);
        let staged_kind = self.git_kind_of(&path, true);
        // 競合のファイルは捨てず、ファイル全体を片側にする操作を案内する (04 §10.7.2)
        if unstaged == Some(GitChangeKind::Conflicted) {
            self.info("notice-git-discard-conflict");
            return;
        }
        // 文書から使ったとき: 作業ツリーに変更がなく、ステージだけがあればステージも捨てる
        let staged = if in_list {
            row_staged
        } else if unstaged.is_none() {
            if staged_kind.is_none() {
                self.info("notice-git-nothing-to-discard");
                return;
            }
            true
        } else {
            false
        };
        // 新しく足したファイル (ステージした `A`、未追跡) は、ごみ箱へ送る (git に消させない)
        let trash = if staged {
            staged_kind == Some(GitChangeKind::Added)
        } else {
            unstaged == Some(GitChangeKind::Untracked)
        };
        let root = self.git_dirs().map(|(w, _)| w).unwrap_or_default();
        let name = sanitize(
            &relative(&path, &root)
                .unwrap_or_else(|| path.clone())
                .to_string_lossy(),
        );
        let history = self.git_history_limits();
        let cmd = if trash {
            GitCmd::Discard {
                paths: Vec::new(),
                staged,
                untracked: vec![path],
                history,
            }
        } else {
            GitCmd::Discard {
                paths: vec![path],
                staged,
                untracked: Vec::new(),
                history,
            }
        };
        let msg = if trash && staged {
            "confirm-git-discard-added"
        } else if trash {
            "confirm-git-discard-untracked"
        } else if staged {
            "confirm-git-discard-staged"
        } else {
            "confirm-git-discard"
        };
        self.git_ask(
            Message::new(msg).arg("name", name),
            Vec::new(),
            vec![
                (
                    "choice-git-discard",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    /// ツリーの印 (なければ選んでいる行) をまとめてステージする、外す、変更を捨てる (05 §2.7.1)。
    pub(crate) fn tree_git(&mut self, paths: Vec<PathBuf>, op: TreeGitOp) {
        let Some((workdir, _)) = self.git_dirs() else {
            return;
        };
        let paths: Vec<PathBuf> = paths.into_iter().filter(|p| within(p, &workdir)).collect();
        if paths.is_empty() {
            self.info("notice-git-outside");
            return;
        }
        match op {
            TreeGitOp::Stage => self.git_run(GitCmd::StagePaths(paths), GitAfter::None),
            TreeGitOp::Unstage => self.git_run(GitCmd::UnstagePaths(paths), GitAfter::None),
            TreeGitOp::Discard => self.tree_git_discard(&paths, &workdir),
        }
    }

    /// まとめて変更を捨てる。作業ツリーの変更だけを捨て、未追跡はごみ箱へ、競合は除く。
    fn tree_git_discard(&mut self, targets: &[PathBuf], root: &Path) {
        let Some(info) = self.git.info.clone() else {
            return;
        };
        let mut paths = Vec::new();
        let mut untracked = Vec::new();
        for c in &info.unstaged {
            if !targets.iter().any(|t| within(&c.path, t)) {
                continue;
            }
            match c.kind {
                GitChangeKind::Conflicted => {}
                GitChangeKind::Untracked => untracked.push(c.path.clone()),
                _ => paths.push(c.path.clone()),
            }
        }
        let count = paths.len() + untracked.len();
        if count == 0 {
            self.info("notice-git-nothing-to-discard");
            return;
        }
        let details: Vec<String> = paths
            .iter()
            .chain(untracked.iter())
            .take(10)
            .map(|p| {
                sanitize(
                    &relative(p, root)
                        .unwrap_or_else(|| p.clone())
                        .to_string_lossy(),
                )
            })
            .collect();
        let cmd = GitCmd::Discard {
            paths,
            staged: false,
            untracked,
            history: self.git_history_limits(),
        };
        self.git_ask(
            Message::new("confirm-tree-git-discard").arg("count", count as i64),
            details,
            vec![
                (
                    "choice-git-discard",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    fn git_discard_all(&mut self) {
        let Some(info) = self.git.info.clone() else {
            return;
        };
        let paths: Vec<PathBuf> = info
            .unstaged
            .iter()
            .filter(|c| !matches!(c.kind, GitChangeKind::Untracked | GitChangeKind::Conflicted))
            .map(|c| c.path.clone())
            .collect();
        if paths.is_empty() {
            self.info("notice-git-nothing-to-discard");
            return;
        }
        let root = self.git_dirs().map(|(w, _)| w).unwrap_or_default();
        let details: Vec<String> = paths
            .iter()
            .take(10)
            .map(|p| {
                sanitize(
                    &relative(p, &root)
                        .unwrap_or_else(|| p.clone())
                        .to_string_lossy(),
                )
            })
            .collect();
        let cmd = GitCmd::Discard {
            paths: paths.clone(),
            staged: false,
            untracked: Vec::new(),
            history: self.git_history_limits(),
        };
        self.git_ask(
            Message::new("confirm-git-discard-all").arg("count", paths.len() as i64),
            details,
            vec![
                (
                    "choice-git-discard",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    // ---- .gitignore ----

    /// `git.ignore` の対象 (変更の一覧の行、ツリーの行、今の文書)。
    fn git_ignore_target(&self) -> Option<(PathBuf, bool)> {
        if matches!(self.cur_doc().role, DocRole::GitChanges(_)) {
            return self.git_row().map(|(p, _)| (p, false));
        }
        if self.tree.as_ref().is_some_and(|t| t.focused) {
            return self.tree_selected();
        }
        self.main().path.clone().map(|p| (p, false))
    }

    fn git_ignore(&mut self) {
        let Some((path, is_dir)) = self.git_ignore_target() else {
            self.info("notice-git-pick-file");
            return;
        };
        let Some((root, _)) = self.git_dirs() else {
            return;
        };
        let Some(rel) = relative(&path, &root) else {
            self.info("notice-git-outside");
            return;
        };
        let rel = slashed(&rel);
        let mut choices: Vec<(&str, ConfirmAction)> = Vec::new();
        let run =
            |line: String| ConfirmAction::Git(Box::new(GitConfirm::IgnoreForm(line, path.clone())));
        if is_dir {
            choices.push((
                "choice-git-ignore-folder",
                run(format!("/{}/", ignore_pattern(&rel))),
            ));
        } else {
            choices.push((
                "choice-git-ignore-file",
                run(format!("/{}", ignore_pattern(&rel))),
            ));
            if let Some(ext) = path
                .extension()
                .and_then(|e| e.to_str())
                .filter(|e| !e.is_empty())
            {
                choices.push((
                    "choice-git-ignore-ext",
                    run(format!("*.{}", ignore_pattern(ext))),
                ));
            }
            if let Some(parent) = Path::new(&rel)
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
            {
                let p = ignore_pattern(&slashed(parent));
                choices.push(("choice-git-ignore-folder", run(format!("/{p}/"))));
            }
        }
        choices.push(("choice-cancel", ConfirmAction::Cancel));
        self.git_ask(
            Message::new("confirm-git-ignore").arg("name", sanitize(&rel)),
            Vec::new(),
            choices,
        );
    }

    /// `.gitignore` に書く。開いていれば文書を編集する (undo で戻せる)。
    fn git_ignore_write(&mut self, line: String, untrack: Option<PathBuf>, env: &Env<'_>) {
        let Some((root, _)) = self.git_dirs() else {
            return;
        };
        let file = root.join(".gitignore");
        let open = self
            .docs
            .values()
            .find(|d| d.path.as_deref().is_some_and(|p| same(p, &file)) && d.is_editable())
            .map(|d| d.id);
        if let Some(doc) = open {
            self.with_doc(doc, |c| {
                let text = c.main().text.clone();
                let eol = c.main().eol.as_str();
                let end = text.len_bytes();
                let needs_nl = end > 0 && !text.ends_with_eol();
                let ins = format!("{}{line}{eol}", if needs_nl { eol } else { "" });
                let cs = ChangeSet::from_edits(
                    &text,
                    Origin::User,
                    [evo_text::Edit::new(end..end, ins)],
                );
                let after = Selection::point(cs.map_pos(end, evo_text::Assoc::After));
                c.main_mut().history.seal();
                c.apply_change(cs, after, crate::history::GroupKind::Other, env);
            });
            self.notice_info(Message::new("notice-git-ignore-edited"));
            if let Some(p) = untrack {
                self.git_run(
                    GitCmd::Ignore {
                        line: String::new(),
                        untrack: Some(p),
                    },
                    GitAfter::None,
                );
            }
            return;
        }
        self.git_run(GitCmd::Ignore { line, untrack }, GitAfter::None);
    }

    // ---- 競合 (ADR-0076) ----

    /// 変更の一覧の、競合の行のファイル。
    fn git_conflict_row(&mut self) -> Option<PathBuf> {
        let path = match self.git_row() {
            Some((p, false)) => p,
            _ => self.main().path.clone()?,
        };
        if self.git_kind_of(&path, false) != Some(GitChangeKind::Conflicted) {
            self.info("notice-git-not-conflicted");
            return None;
        }
        Some(path)
    }

    fn git_take_side(&mut self, ours: bool) {
        let Some(path) = self.git_conflict_row() else {
            return;
        };
        let cmd = GitCmd::TakeSide {
            path: path.clone(),
            ours,
            history: self.git_history_limits(),
        };
        self.git_guarded(cmd);
    }

    fn git_compare_conflict(&mut self) {
        let Some(path) = self.git_conflict_row() else {
            return;
        };
        let encoding = self
            .docs
            .values()
            .find(|d| d.path.as_deref().is_some_and(|p| same(p, &path)))
            .map_or(crate::encoding::TextEncoding::Utf8, |d| d.encoding);
        self.git_run(
            GitCmd::Blobs {
                path,
                left: ":2".into(),
                right: ":3".into(),
                encoding,
            },
            GitAfter::None,
        );
    }

    /// 競合の行で Space: 解決済みにする。印が残っていれば確かめる (ADR-0076)。
    /// 扱ったら真。
    pub(crate) fn git_resolve_row(&mut self, path: &Path) -> bool {
        if self.git_kind_of(path, false) != Some(GitChangeKind::Conflicted) {
            return false;
        }
        let deleted = self
            .git
            .info
            .as_ref()
            .is_some_and(|i| i.conflict_deleted.iter().any(|p| p == path));
        let name = sanitize(&path.file_name().unwrap_or_default().to_string_lossy());
        if deleted {
            self.git_ask(
                Message::new("confirm-git-resolve-deleted").arg("name", name),
                Vec::new(),
                vec![
                    (
                        "choice-git-keep",
                        ConfirmAction::Git(Box::new(GitConfirm::Resolve(path.to_path_buf(), true))),
                    ),
                    (
                        "choice-delete",
                        ConfirmAction::Git(Box::new(GitConfirm::Resolve(
                            path.to_path_buf(),
                            false,
                        ))),
                    ),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            );
            return true;
        }
        let markers = self
            .docs
            .values()
            .find(|d| d.path.as_deref().is_some_and(|p| same(p, path)))
            .is_some_and(|d| {
                d.conflicts.as_ref().is_some_and(|c| !c.is_empty()) || d.is_modified()
            });
        if markers {
            self.git_ask(
                Message::new("confirm-git-resolve-markers").arg("name", name),
                Vec::new(),
                vec![
                    (
                        "choice-git-resolve",
                        ConfirmAction::Git(Box::new(GitConfirm::Resolve(path.to_path_buf(), true))),
                    ),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            );
            return true;
        }
        self.git_run(
            GitCmd::Resolve {
                path: path.to_path_buf(),
                keep: true,
            },
            GitAfter::None,
        );
        true
    }

    /// 文書の競合の塊を探し直す (読んだとき、編集したとき、Git の状態が変わったとき)。
    pub(crate) fn conflict_refresh(&mut self, doc: DocId) {
        let conflicted = {
            let Some(d) = self.docs.get(&doc) else {
                return;
            };
            d.path.as_ref().is_some_and(|p| {
                self.git.info.as_ref().is_some_and(|i| {
                    i.unstaged
                        .iter()
                        .any(|c| c.kind == GitChangeKind::Conflicted && same(&c.path, p))
                })
            }) && !d.is_loading()
        };
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let new = conflicted.then(|| conflict::find(&d.text, conflict::MARKER_SIZE));
        if d.conflicts != new {
            d.conflicts = new;
            self.redraw = true;
        }
    }

    /// すべての文書の競合の塊を探し直す。
    pub(crate) fn conflict_refresh_all(&mut self) {
        let ids: Vec<DocId> = self.docs.keys().copied().collect();
        for id in ids {
            self.conflict_refresh(id);
        }
    }

    /// 競合の塊がある文書の文脈 (F7、Shift+F7)。
    pub(crate) fn conflict_context(&self) -> Option<Context> {
        self.cur_doc()
            .conflicts
            .as_ref()
            .is_some_and(|c| !c.is_empty())
            .then_some(Context::Conflict)
    }

    /// `conflict.*` のコマンド。
    pub(crate) fn conflict_command(&mut self, id: &str, env: &Env<'_>) {
        let blocks = self.main().conflicts.clone().unwrap_or_default();
        if blocks.is_empty() {
            self.info("notice-conflict-none");
            return;
        }
        let text = self.main().text.clone();
        let line = text.line_of(self.cur_view().selection.primary().head);
        match id {
            "conflict.next" | "conflict.previous" => {
                let next = id == "conflict.next";
                let target = if next {
                    blocks
                        .iter()
                        .find(|b| b.start > line)
                        .or_else(|| blocks.first())
                } else {
                    blocks
                        .iter()
                        .rev()
                        .find(|b| b.end < line)
                        .or_else(|| blocks.last())
                };
                if let Some(b) = target {
                    let pos = text.line_start(b.start);
                    self.set_selection(Selection::point(pos), env);
                }
            }
            _ => {
                let take = match id {
                    "conflict.take_ours" => Take::Ours,
                    "conflict.take_theirs" => Take::Theirs,
                    "conflict.take_both" => Take::Both,
                    "conflict.take_base" => Take::Base,
                    _ => return,
                };
                if !self.main().is_editable() {
                    self.read_only_notice();
                    return;
                }
                let Some(i) = conflict::block_at(&blocks, line) else {
                    self.info("notice-conflict-not-here");
                    return;
                };
                let Some((range, new)) = conflict::resolve(&text, &blocks[i], take) else {
                    self.info("notice-conflict-no-base");
                    return;
                };
                let start = range.start;
                let cs =
                    ChangeSet::from_edits(&text, Origin::User, [evo_text::Edit::new(range, new)]);
                let after = Selection::point(cs.map_pos(start, evo_text::Assoc::Before));
                self.main_mut().history.seal();
                self.apply_change(cs, after, crate::history::GroupKind::Other, env);
            }
        }
    }

    // ---- 結果 ----

    /// v0.6 の操作の結果。
    pub(crate) fn git_ran(
        &mut self,
        id: JobId,
        cmd: GitCmd,
        after: GitAfter,
        r: Result<GitReply, GitError>,
        env: &Env<'_>,
    ) {
        if self.git.remote.is_some_and(|(j, _)| j == id) {
            self.git.remote = None;
            self.git.progress = None;
            self.redraw = true;
        }
        let touches = cmd.traits().touches;
        // 対話の rebase を始めたら (競合で止まっても)、予定の文書を閉じる
        if matches!(cmd, GitCmd::RebaseInteractive { .. })
            && matches!(r, Ok(_) | Err(GitError::Conflicts))
        {
            self.git_todo_close();
        }
        // rebase が止まった所を確かめる (`reword` でメッセージを直す。04 §10.7.6)
        let rebase_step = match (&cmd, &r) {
            (GitCmd::Rebase(_) | GitCmd::RebaseInteractive { .. }, Ok(_)) => Some(true),
            (GitCmd::RewordContinue(_), Ok(_)) => Some(false),
            (
                GitCmd::Continue(GitOperation::Rebase(..)) | GitCmd::Skip(GitOperation::Rebase(..)),
                Ok(_),
            ) if !self.git.reword.is_empty() || self.git.reword_done => Some(false),
            _ => None,
        };
        match r {
            Ok(reply) => self.git_reply(cmd, after, reply, env),
            Err(e) => self.git_failed(cmd, e),
        }
        // 失敗しても、途中まで変わったかもしれないので読み直す
        match touches {
            GitTouches::Nothing => {}
            GitTouches::Index => self.git_changed(),
            GitTouches::All => {
                // 作業ツリーを git が書き換えたかもしれない (ADR-0075)
                self.check_all_external();
                self.git_changed();
                self.git_lists_refresh();
            }
        }
        if let Some(started) = rebase_step {
            self.git_rebase_check(started);
        }
    }

    fn git_reply(&mut self, cmd: GitCmd, after: GitAfter, reply: GitReply, env: &Env<'_>) {
        match (cmd, reply) {
            (GitCmd::Branches, GitReply::Branches(list)) => {
                if let Some(p) = self.git.pick.take() {
                    self.git_pick_show(p, list);
                } else {
                    self.git_fill_branches(list);
                }
            }
            (GitCmd::Stashes, GitReply::Stashes(list)) => self.git_fill_stashes(list),
            (
                GitCmd::Log {
                    file,
                    filter,
                    limit,
                },
                GitReply::Log(lines),
            ) => {
                self.git_fill_log(file, filter, limit, lines);
            }
            (
                GitCmd::Compare {
                    left,
                    right,
                    three_dot,
                },
                GitReply::Files(files, base),
            ) => {
                self.git_fill_compare(left, right, three_dot, base, files);
            }
            (GitCmd::Tags, GitReply::Tags(list)) => self.git_fill_tags(list),
            (GitCmd::Remotes, GitReply::Remotes(list)) => self.git_fill_remotes(list),
            (GitCmd::Identity, GitReply::Identity(name, email)) => {
                self.git_identity_ask(name, email);
            }
            (GitCmd::Clone { mode, .. }, GitReply::Paths(mut p)) => {
                if let Some(dir) = p.pop() {
                    self.git_repo_made(dir, true);
                    if mode == crate::jobs::GitCloneMode::Sparse {
                        self.info("notice-git-cloned-sparse");
                    }
                }
            }
            (GitCmd::Blame { path, version, .. }, GitReply::Blame(lines)) => {
                self.blame_done(&path, version, lines);
            }
            (GitCmd::SwitchDetach(rev), _) => {
                self.notify(Notice::info(
                    Message::new("notice-git-detached").arg("rev", sanitize(&rev)),
                ));
            }
            (GitCmd::ShowCommit(rev), GitReply::Commit(info)) => self.git_fill_commit(rev, *info),
            (
                GitCmd::Blobs {
                    path, left, right, ..
                },
                GitReply::Texts(l, r),
            ) => {
                self.git_open_texts(&path, &left, &right, l, r);
            }
            (GitCmd::Pushed(_), GitReply::Pushed(pushed)) => {
                if let GitAfter::Rewrite(plan) = after {
                    self.git_rewrite_pushed(plan, pushed);
                }
            }
            (GitCmd::RebaseTodo(base), GitReply::Todo(list, pushed)) => {
                self.git_todo_open(base, list, pushed);
            }
            (GitCmd::RebaseStop, GitReply::RebaseStop(stop, _)) => {
                let started = matches!(after, GitAfter::RebaseStop(true));
                self.git_rebase_stopped(stop, started);
            }
            (
                GitCmd::Rebase(_) | GitCmd::RebaseInteractive { .. } | GitCmd::RewordContinue(_),
                _,
            ) => {
                // 知らせは止まった所を確かめてから (`git_rebase_stopped`)
            }
            (GitCmd::HeadMessage, GitReply::Message(msg, pushed)) => {
                if pushed {
                    // push 済みなら、直すと強制の push が要る (04 §10.7.2)
                    self.git_ask(
                        Message::new("confirm-git-amend-pushed"),
                        Vec::new(),
                        vec![
                            (
                                "choice-git-amend",
                                ConfirmAction::Git(Box::new(GitConfirm::Amend(msg))),
                            ),
                            ("choice-cancel", ConfirmAction::Cancel),
                        ],
                    );
                } else {
                    self.git_commit_doc(Some(msg), true);
                }
            }
            (GitCmd::GitFileMessage(_), GitReply::Message(msg, _)) => {
                self.git_commit_doc(Some(msg), false);
            }
            (GitCmd::Untracked, GitReply::Paths(paths)) => self.git_clean_ask(paths),
            (GitCmd::Clean { remove, .. }, GitReply::Paths(left)) => {
                if left.is_empty() {
                    self.info("notice-git-cleaned");
                } else if !remove {
                    self.git_clean_remove_ask(left);
                } else {
                    self.notify(Notice::error(
                        Message::new("notice-git-clean-failed").arg("count", left.len() as i64),
                    ));
                }
            }
            (GitCmd::IsTracked(_), GitReply::Bool(tracked)) => {
                if let GitAfter::Ignore(line, path) = after {
                    if tracked {
                        self.git_ask(
                            Message::new("confirm-git-untrack"),
                            Vec::new(),
                            vec![
                                (
                                    "choice-git-untrack",
                                    ConfirmAction::Git(Box::new(GitConfirm::IgnoreUntrack(
                                        line.clone(),
                                        path.clone(),
                                        true,
                                    ))),
                                ),
                                (
                                    "choice-git-keep-tracking",
                                    ConfirmAction::Git(Box::new(GitConfirm::IgnoreUntrack(
                                        line, path, false,
                                    ))),
                                ),
                                ("choice-cancel", ConfirmAction::Cancel),
                            ],
                        );
                    } else {
                        self.git_ignore_write(line, None, env);
                    }
                }
            }
            (GitCmd::StageFile(_) | GitCmd::UnstageFile(_) | GitCmd::StageText { .. }, _) => {
                // 一覧と差分に出るので、知らせない
            }
            (GitCmd::Commit { .. }, GitReply::Done(hash)) => {
                if let GitAfter::Commit(doc) = after {
                    self.close_doc_views(doc);
                }
                self.notice_info(Message::new("notice-git-committed").arg("hash", hash));
            }
            (GitCmd::Fetch { .. }, _) => self.info("notice-git-fetched"),
            (GitCmd::SetUpstream(_), _) => {
                // upstream を決めたので pull する
                self.git_guarded(GitCmd::Pull(GitPullMode::Default));
            }
            (
                GitCmd::Merge {
                    mode: GitMergeMode::Squash,
                    ..
                },
                _,
            ) => {
                self.info("notice-git-squashed");
                self.git_run(GitCmd::GitFileMessage("SQUASH_MSG".into()), GitAfter::None);
            }
            (
                cmd @ (GitCmd::Reflog(_)
                | GitCmd::Worktrees
                | GitCmd::WorktreeAdd { .. }
                | GitCmd::WorktreeChanges(_)
                | GitCmd::WorktreeRemove { .. }
                | GitCmd::WorktreePrune
                | GitCmd::WorktreeLock { .. }
                | GitCmd::Bisect
                | GitCmd::BisectStart { .. }
                | GitCmd::BisectMark(_)
                | GitCmd::FormatPatch { .. }
                | GitCmd::DiffPatch { .. }
                | GitCmd::PatchInfo(_)
                | GitCmd::PatchApply { .. }
                | GitCmd::PatchAm(_)
                | GitCmd::Sparse
                | GitCmd::SparseIgnored(_)
                | GitCmd::SparseSet(_)
                | GitCmd::SparseDisable
                | GitCmd::Lfs
                | GitCmd::LfsLocks
                | GitCmd::LfsLock { .. }
                | GitCmd::LfsTrack { .. }
                | GitCmd::LfsPull
                | GitCmd::LfsPrune
                | GitCmd::LfsInstall),
                reply,
            ) => self.git_more_reply(cmd, reply),
            (cmd, _) => {
                let id = match cmd {
                    GitCmd::BranchCreate { .. } | GitCmd::Switch { stash: false, .. } => {
                        "notice-git-switched"
                    }
                    GitCmd::Switch { stash: true, .. } => "notice-git-switched-stashed",
                    GitCmd::BranchRename { .. } => "notice-git-renamed",
                    GitCmd::BranchDelete { .. } | GitCmd::RemoteBranchDelete { .. } => {
                        "notice-git-deleted-branch"
                    }
                    GitCmd::Pull(_) => "notice-git-pulled",
                    GitCmd::Push { .. } | GitCmd::PushForce => "notice-git-pushed",
                    GitCmd::Merge { branch, .. } => {
                        self.notify(Notice::info(
                            Message::new("notice-git-merged-branch").arg("name", sanitize(&branch)),
                        ));
                        return;
                    }
                    GitCmd::Continue(_) => "notice-git-continued",
                    GitCmd::Abort(GitOperation::Bisect) => "notice-git-bisect-done",
                    GitCmd::Abort(_) => "notice-git-aborted",
                    GitCmd::Skip(_) => "notice-git-skipped",
                    GitCmd::StashPush { .. } => "notice-git-stashed",
                    GitCmd::StashApply { pop: false, .. } => "notice-git-stash-applied",
                    GitCmd::StashApply { pop: true, .. } => "notice-git-stash-popped",
                    GitCmd::StashDrop(_) => "notice-git-stash-dropped",
                    GitCmd::Discard { .. } => "notice-git-discarded",
                    GitCmd::StageAll => "notice-git-staged-all",
                    GitCmd::UnstageAll => "notice-git-unstaged-all",
                    GitCmd::StagePaths(_) => "notice-git-staged-paths",
                    GitCmd::UnstagePaths(_) => "notice-git-unstaged-paths",
                    GitCmd::TakeSide { .. } => "notice-git-took-side",
                    GitCmd::Resolve { .. } => "notice-git-resolved",
                    GitCmd::Ignore { .. } => "notice-git-ignored",
                    GitCmd::TagCreate { name, .. } => {
                        self.notify(Notice::info(
                            Message::new("notice-git-tag-created").arg("name", sanitize(&name)),
                        ));
                        return;
                    }
                    GitCmd::TagDelete(_) | GitCmd::TagDeleteRemote(_) => "notice-git-tag-deleted",
                    GitCmd::TagPush(_) => "notice-git-pushed",
                    GitCmd::RemoteAdd { .. } => "notice-git-remote-added",
                    GitCmd::RemoteRemove(_) => "notice-git-remote-removed",
                    GitCmd::RemoteRename { .. } => "notice-git-renamed",
                    GitCmd::RemoteSetUrl { .. } => "notice-git-remote-url-set",
                    GitCmd::FetchAll { .. } => "notice-git-fetched-all",
                    GitCmd::Init => {
                        if let GitAfter::Init(dir) = after {
                            self.git_repo_made(dir, false);
                        }
                        return;
                    }
                    GitCmd::SubmoduleUpdate => "notice-git-submodules-updated",
                    GitCmd::SubmoduleAdd { .. } => "notice-git-submodule-added",
                    GitCmd::SetIdentity { .. } => "notice-git-identity-set",
                    GitCmd::CherryPick(_) => "notice-git-cherry-picked",
                    GitCmd::Revert(_) => "notice-git-reverted",
                    GitCmd::Reset { rev, mode, .. } => {
                        let id = if rev == "HEAD~1" && mode == crate::jobs::GitResetMode::Soft {
                            "notice-git-undone"
                        } else {
                            "notice-git-reset"
                        };
                        self.info(id);
                        return;
                    }
                    _ => return,
                };
                self.info(id);
            }
        }
    }

    fn git_failed(&mut self, cmd: GitCmd, e: GitError) {
        // ブランチの一覧を読めなければ、選ぶ枠の目的を残さない (04 §10.7.2)
        if matches!(cmd, GitCmd::Branches) {
            self.git.pick = None;
        }
        if let GitCmd::Blame { path, .. } = &cmd {
            self.blame_failed(path);
        }
        if self.git_more_failed(&cmd, &e) {
            return;
        }
        match (cmd, e) {
            (_, GitError::Cancelled) => {}
            (GitCmd::Commit { .. }, GitError::Conflicts) => {
                // メッセージを書いている文書から動かさない
                self.notify(Notice::error(Message::new("notice-git-conflicts")));
            }
            (_, GitError::Conflicts) => {
                self.notify(Notice::warning(Message::new("notice-git-conflicts")));
                self.git_show_changes();
            }
            (GitCmd::Switch { name, remote, .. }, GitError::LocalChanges) => {
                self.git_ask(
                    Message::new("confirm-git-switch-local").arg("name", sanitize(&name)),
                    Vec::new(),
                    vec![
                        (
                            "choice-git-stash-switch",
                            ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(
                                GitCmd::Switch {
                                    name,
                                    remote,
                                    stash: true,
                                },
                            )))),
                        ),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                );
            }
            (GitCmd::Pull(GitPullMode::Default), GitError::Diverged) => {
                if let Some(mode) = pull_divergent_mode(&self.settings.git_pull_divergent) {
                    self.git_guarded(GitCmd::Pull(mode));
                    return;
                }
                let run =
                    |m| ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::Pull(m)))));
                self.git_ask(
                    Message::new("confirm-git-pull-diverged"),
                    Vec::new(),
                    vec![
                        ("choice-git-pull-merge", run(GitPullMode::Merge)),
                        ("choice-git-pull-rebase", run(GitPullMode::Rebase)),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                );
            }
            (GitCmd::BranchDelete { name, force: false }, GitError::NotMerged) => {
                self.git_ask(
                    Message::new("confirm-git-delete-unmerged").arg("name", sanitize(&name)),
                    Vec::new(),
                    vec![
                        (
                            "choice-delete",
                            ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(
                                GitCmd::BranchDelete { name, force: true },
                            )))),
                        ),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                );
            }
            (GitCmd::Pull(_), GitError::NoUpstream(b)) => {
                // remote のブランチの一覧から upstream を選ぶ (04 §10.7.2)
                self.notify(Notice::warning(
                    Message::new("notice-git-pull-no-upstream").arg("branch", sanitize(&b)),
                ));
                self.git_pick(GitPickPurpose::Upstream);
            }
            (GitCmd::Push { .. }, GitError::NoUpstream(b)) => {
                // 何も失わないので、既定は設定して push する方にする
                let mut c = ConfirmState::new(
                    Message::new("confirm-git-set-upstream").arg("branch", sanitize(&b)),
                    vec![
                        ("choice-git-set-upstream", ConfirmAction::GitPushUpstream),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                );
                c.doc = None;
                self.push_confirm(c);
            }
            (GitCmd::Fetch { .. }, GitError::Other(s)) => self.notify(Notice::error(
                Message::new("notice-git-fetch-failed").arg("reason", sanitize(&s)),
            )),
            (GitCmd::Push { .. }, GitError::Other(s)) => self.notify(Notice::error(
                Message::new("notice-git-push-failed").arg("reason", sanitize(&s)),
            )),
            (_, GitError::NoBranch) => self.info("notice-git-no-branch"),
            (_, GitError::NoRemote) => self.info("notice-git-no-remote"),
            (_, GitError::NoIdentity) => {
                self.notify(Notice::warning(Message::new("notice-git-no-identity")))
            }
            (_, GitError::LocalChanges) => {
                self.notify(Notice::error(Message::new("notice-git-local-changes")))
            }
            (_, GitError::NothingStaged) => {
                self.notify(Notice::error(Message::new("notice-git-nothing-staged")))
            }
            (_, GitError::Unencodable) => {
                self.notify(Notice::error(Message::new("notice-git-unencodable")))
            }
            (_, GitError::Diverged) => {
                self.notify(Notice::error(Message::new("notice-git-diverged")))
            }
            (_, GitError::NotMerged) => {
                self.notify(Notice::error(Message::new("notice-git-not-merged")))
            }
            (_, GitError::Locked) => self.notify(Notice::error(Message::new("notice-git-locked"))),
            (_, GitError::Other(s)) => self.notify(Notice::error(
                Message::new("notice-git-failed").arg("reason", sanitize(&s)),
            )),
            (_, e) => self.notify(Notice::error(
                Message::new("notice-git-failed").arg("reason", format!("{e:?}")),
            )),
        }
    }

    /// 変更の一覧を開く (競合のとき)。
    fn git_show_changes(&mut self) {
        let open = self
            .docs
            .values()
            .any(|d| matches!(d.role, DocRole::GitChanges(_)));
        if !open {
            self.cmd_git_changes();
        }
    }

    /// 2つの版を、読み取り専用の差分のビューで比べる。
    fn git_open_texts(
        &mut self,
        path: &Path,
        left: &str,
        right: &str,
        l: evo_text::Text,
        r: evo_text::Text,
    ) {
        let doc = self.new_document();
        if let Some(d) = self.docs.get_mut(&doc) {
            d.set_text(r);
            d.read_only = Some(ReadOnly::GitIndex);
            d.role = DocRole::GitIndex;
        }
        let name = sanitize(&path.file_name().unwrap_or_default().to_string_lossy());
        self.start_job(
            doc,
            JobKind::DiffTexts {
                left: l,
                right: self.docs[&doc].text.clone(),
                title: Message::new("diff-title-git-revs")
                    .arg("path", name)
                    .arg("left", sanitize(left))
                    .arg("right", sanitize(right)),
            },
            JobPurpose::Diff(DiffSource::Clipboard, None),
        );
    }

    /// コミットの中身のファイルの行で Enter: 親とそのコミットを比べる。
    pub(crate) fn git_commit_file_open(&mut self) -> bool {
        let (left, rev, path) = match self.git_list_row() {
            Some((GitListKind::Commit { rev, parent }, GitRow::File(path, _))) => {
                (parent.unwrap_or_else(|| format!("{rev}^")), rev, path)
            }
            Some((_, GitRow::RevFile { path, left, right })) => (left, right, path),
            _ => return false,
        };
        let encoding = crate::encoding::TextEncoding::Utf8;
        self.git_run(
            GitCmd::Blobs {
                path,
                left,
                right: rev,
                encoding,
            },
            GitAfter::None,
        );
        true
    }

    // ---- clean ----

    fn git_clean_ask(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            self.info("notice-git-nothing-to-clean");
            return;
        }
        let root = self.git_dirs().map(|(w, _)| w).unwrap_or_default();
        let details: Vec<String> = paths
            .iter()
            .take(10)
            .map(|p| {
                sanitize(
                    &relative(p, &root)
                        .unwrap_or_else(|| p.clone())
                        .to_string_lossy(),
                )
            })
            .collect();
        self.git_ask(
            Message::new("confirm-git-clean").arg("count", paths.len() as i64),
            details,
            vec![
                (
                    "choice-git-clean",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::Clean {
                        paths,
                        remove: false,
                    })))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    fn git_clean_remove_ask(&mut self, paths: Vec<PathBuf>) {
        let details: Vec<String> = paths
            .iter()
            .take(10)
            .map(|p| sanitize(&p.to_string_lossy()))
            .collect();
        self.git_ask(
            Message::new("confirm-git-clean-remove").arg("count", paths.len() as i64),
            details,
            vec![
                (
                    "choice-remove-permanently",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::Clean {
                        paths,
                        remove: true,
                    })))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }
}

/// 枠でブランチを選ぶ目的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GitPickPurpose {
    /// 切り替える
    Switch,
    /// マージする
    Merge(GitMergeMode),
    /// upstream にする remote のブランチ (pull で upstream がないとき。04 §10.7.2)
    Upstream,
    /// rebase の先 (v0.6.3)
    Rebase,
}

/// 枠で選んでいるブランチ。
#[derive(Debug, Clone)]
pub(crate) struct GitPick {
    pub purpose: GitPickPurpose,
    pub branches: Vec<(String, bool)>,
}

impl Core {
    /// ブランチの一覧を、パレットの枠に出す。
    fn git_pick_show(&mut self, purpose: GitPickPurpose, list: Vec<GitBranch>) {
        let upstream = purpose == GitPickPurpose::Upstream;
        let branches: Vec<(String, bool)> = list
            .into_iter()
            .filter(|b| !b.current && (!upstream || b.remote.is_some()))
            .map(|b| (b.name, b.remote.is_some()))
            .collect();
        if branches.is_empty() {
            self.info("notice-git-no-other-branch");
            return;
        }
        self.close_palette();
        self.menu = None;
        self.help = None;
        self.palette = Some(crate::palette::PaletteState {
            git_pick: Some(Box::new(GitPick { purpose, branches })),
            ..Default::default()
        });
        self.redraw = true;
    }

    /// 枠の候補 (入力で絞り込む)。
    pub(crate) fn git_pick_items(
        &self,
        p: &crate::palette::PaletteState,
    ) -> Vec<evo_ui::PaletteItem> {
        let Some(g) = &p.git_pick else {
            return Vec::new();
        };
        let q = p.query.text.trim().to_lowercase();
        g.branches
            .iter()
            .filter(|(n, _)| q.is_empty() || n.to_lowercase().contains(&q))
            .map(|(n, remote)| evo_ui::PaletteItem {
                command: n.clone(),
                label: Message::new("git-pick-branch").arg("name", sanitize(n)),
                category: Message::new(if *remote {
                    "git-pick-remote"
                } else {
                    "git-pick-local"
                }),
                key: None,
                matched: Vec::new(),
                enabled: true,
            })
            .collect()
    }

    /// 枠で選んだブランチ。
    pub(crate) fn git_pick_accept(&mut self, p: crate::palette::PaletteState) {
        let items = self.git_pick_items(&p);
        let Some(g) = p.git_pick else {
            return;
        };
        let Some(item) = items.get(p.selected) else {
            return;
        };
        let name = item.command.clone();
        let remote = g.branches.iter().any(|(n, r)| *n == name && *r);
        match g.purpose {
            GitPickPurpose::Switch => self.git_guarded(GitCmd::Switch {
                name,
                remote,
                stash: false,
            }),
            GitPickPurpose::Merge(mode) => self.git_guarded(GitCmd::Merge { branch: name, mode }),
            GitPickPurpose::Upstream => self.git_run(GitCmd::SetUpstream(name), GitAfter::None),
            GitPickPurpose::Rebase => self.git_rebase_onto(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_patterns_name_only_that_file() {
        assert_eq!(ignore_pattern("src/a.txt"), "src/a.txt");
        assert_eq!(ignore_pattern("[x] *?.txt"), r"\[x] \*\?.txt");
        assert_eq!(ignore_pattern(r"a\b  "), r"a\\b\ \ ");
        assert_eq!(ignore_pattern("#日本\n"), "#日本?");
    }
}

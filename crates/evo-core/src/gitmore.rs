//! v0.6.7 の Git の残りの操作 (04 §10.7.9、05 §2.8.1、ADR-0086)。
//!
//! reflog、作業ツリー (worktree)、二分探索 (bisect)、パッチ、部分的な clone、Git LFS。
//! sparse checkout の画面は `gitsparse.rs`。git を動かすのは evo-app のジョブ (`JobKind::GitRun`)。

use std::path::{Path, PathBuf};

use evo_ui::{InputKind, Message, Notice};

use crate::commands::Context;
use crate::core::{Core, Env};
use crate::document::DocRole;
use crate::gitlog::valid_rev;
use crate::gitops::{GitAfter, GitConfirm, GitListKind, GitRow};
use crate::jobs::{
    GitBisect, GitBisectMark, GitChangeKind, GitCloneMode, GitCmd, GitError, GitLfs, GitLfsLock,
    GitLogLine, GitOperation, GitPatchInfo, GitPatchSource, GitReply, GitWorktree,
};
use crate::paths::{relative, same, within};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, Field, InputPurpose, InputState};

/// 確認の枠に出すファイルの数。
const DETAILS: usize = 10;

/// 短いハッシュ。
fn short(hash: &str) -> String {
    hash.chars().take(7).collect()
}

fn show(p: &Path) -> String {
    sanitize(&p.to_string_lossy())
}

/// パッチのファイルに見えるか (拡張子で決める)。
fn is_patch(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["patch", "diff", "mbox", "eml"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

/// 作業ツリーのフォルダの既定の名前 (`<リポジトリ>-<ブランチ>`)。
fn worktree_name(repo: &str, branch: &str) -> String {
    let b: String = branch
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    format!("{repo}-{b}")
}

/// パッチにする版か範囲として受け付けるか (`A`、`A..B`、`A..`)。
fn valid_range(s: &str) -> bool {
    match s.split_once("..") {
        Some((a, b)) => valid_rev(a) && !b.starts_with('.') && (b.is_empty() || valid_rev(b)),
        None => valid_rev(s),
    }
}

fn run(cmd: GitCmd) -> ConfirmAction {
    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd))))
}

impl Core {
    /// v0.6.7 のコマンド。扱ったら真。
    pub(crate) fn git_more_command(&mut self, id: &str, env: &Env<'_>) -> bool {
        match id {
            "git.reflog" => self.git_list_open(GitListKind::Reflog),
            "git.worktrees" => self.git_list_open(GitListKind::Worktrees),
            "git.worktree_add" => self.git_worktree_add(),
            "git.worktree_open" => self.git_worktree_open(),
            "git.worktree_remove" => self.git_worktree_remove(),
            "git.worktree_lock" => match self.git_worktree_row() {
                Some(w) if w.main => self.info("notice-git-worktree-main"),
                Some(w) => self.git_run(
                    GitCmd::WorktreeLock {
                        path: w.path,
                        lock: !w.locked,
                    },
                    GitAfter::None,
                ),
                None => self.info("notice-git-pick-row"),
            },
            "git.worktree_prune" => self.git_run(GitCmd::WorktreePrune, GitAfter::None),
            "git.bisect" => self.git_list_open(GitListKind::Bisect),
            "git.bisect_start" => self.git_bisect_start(),
            "git.bisect_good" => self.git_bisect_mark(GitBisectMark::Good),
            "git.bisect_bad" => self.git_bisect_mark(GitBisectMark::Bad),
            "git.bisect_skip" => self.git_bisect_mark(GitBisectMark::Skip),
            "git.bisect_reset" => self.git_bisect_reset(),
            "git.patch_create" => self.git_patch_create(),
            "git.patch_from_changes" => self.git_patch_changes(),
            "git.patch_apply" => self.git_patch_apply(),
            "git.lfs" => self.git_list_open(GitListKind::Lfs),
            "git.lfs_open" => match self.git_list_row() {
                Some((_, GitRow::LfsFile(p))) => self.request_open(p, None, false, env),
                _ => self.info("notice-git-lfs-pick-file"),
            },
            "git.lfs_lock" => self.git_lfs_lock(true),
            "git.lfs_unlock" => self.git_lfs_lock(false),
            "git.lfs_locks" => self.git_run(GitCmd::LfsLocks, GitAfter::None),
            "git.lfs_track" => self.git_lfs_track(),
            "git.lfs_untrack" => self.git_lfs_untrack(),
            "git.lfs_pull" => self.git_guarded(GitCmd::LfsPull),
            "git.lfs_install" => self.git_run(GitCmd::LfsInstall, GitAfter::None),
            "git.lfs_prune" => self.git_ask(
                Message::new("confirm-git-lfs-prune"),
                Vec::new(),
                vec![
                    ("choice-delete", run(GitCmd::LfsPrune)),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            ),
            _ => return self.git_sparse_command(id),
        }
        true
    }

    /// v0.6.7 の入力欄で決めた。
    pub(crate) fn git_more_input_accept(&mut self, purpose: &InputPurpose, fields: &[String]) {
        let field = |i: usize| {
            fields
                .get(i)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        match purpose {
            InputPurpose::GitWorktreeAdd(start) => {
                let branch = field(0);
                if !branch.is_empty() && !valid_rev(&branch) {
                    self.git_input_error(0, &branch);
                    return;
                }
                let Some((parent, name)) = self.git_repo_place() else {
                    return;
                };
                let dir = field(1);
                let path = if dir.is_empty() {
                    let b = if branch.is_empty() {
                        start.as_deref().map_or("head".into(), short)
                    } else {
                        branch.clone()
                    };
                    parent.join(worktree_name(&name, &b))
                } else {
                    crate::paths::from_input(&dir, Some(&parent))
                };
                self.input = None;
                self.git_run(
                    GitCmd::WorktreeAdd {
                        path,
                        branch,
                        start: start.clone(),
                    },
                    GitAfter::None,
                );
            }
            InputPurpose::GitBisectStart => {
                let (bad, good) = (field(0), field(1));
                for (i, r) in [&bad, &good].into_iter().enumerate() {
                    if !valid_rev(r) {
                        self.git_input_error(i, r);
                        return;
                    }
                }
                self.input = None;
                self.git_bisect_tab();
                self.git_guarded(GitCmd::BisectStart { bad, good });
            }
            InputPurpose::GitPatchCreate => {
                let (range, dir) = (field(0), field(1));
                if !valid_range(&range) {
                    self.git_input_error(0, &range);
                    return;
                }
                if dir.is_empty() {
                    self.git_input_error(1, "");
                    return;
                }
                let dir = self.input_path(&dir);
                self.input = None;
                self.git_run(GitCmd::FormatPatch { range, dir }, GitAfter::None);
            }
            InputPurpose::GitPatchChanges(source) => {
                let file = field(0);
                if file.is_empty() {
                    self.git_input_error(0, "");
                    return;
                }
                let file = self.input_path(&file);
                self.input = None;
                self.git_run(
                    GitCmd::DiffPatch {
                        source: *source,
                        file,
                    },
                    GitAfter::None,
                );
            }
            InputPurpose::GitPatchApply => {
                let file = field(0);
                if file.is_empty() {
                    self.git_input_error(0, "");
                    return;
                }
                let file = self.input_path(&file);
                self.input = None;
                self.git_patch_check(file);
            }
            InputPurpose::GitLfsTrack => {
                let pattern = field(0);
                if pattern.is_empty() || pattern.starts_with('-') {
                    self.git_input_error(0, &pattern);
                    return;
                }
                self.input = None;
                self.git_guarded(GitCmd::LfsTrack { pattern, on: true });
            }
            _ => {}
        }
    }

    /// v0.6.7 の操作の結果。
    pub(crate) fn git_more_reply(&mut self, cmd: GitCmd, reply: GitReply) {
        match (cmd, reply) {
            (GitCmd::Reflog(limit), GitReply::Log(lines)) => self.git_fill_reflog(limit, lines),
            (GitCmd::Worktrees, GitReply::Worktrees(list)) => self.git_fill_worktrees(list),
            (GitCmd::WorktreeAdd { path, .. }, _) => self.git_ask(
                Message::new("confirm-git-worktree-open").arg("path", show(&path)),
                Vec::new(),
                vec![
                    (
                        "choice-git-worktree-open",
                        ConfirmAction::Git(Box::new(GitConfirm::OpenFolder(path))),
                    ),
                    ("choice-git-worktree-stay", ConfirmAction::Cancel),
                ],
            ),
            (GitCmd::WorktreeChanges(path), GitReply::Paths(changed)) => {
                self.git_worktree_remove_ask(path, changed);
            }
            (GitCmd::WorktreeRemove { path, .. }, GitReply::Bool(done)) => {
                if done {
                    self.info("notice-git-worktree-removed");
                } else {
                    self.git_ask(
                        Message::new("confirm-git-worktree-remove-permanently")
                            .arg("path", show(&path)),
                        Vec::new(),
                        vec![
                            (
                                "choice-remove-permanently",
                                run(GitCmd::WorktreeRemove { path, remove: true }),
                            ),
                            ("choice-cancel", ConfirmAction::Cancel),
                        ],
                    );
                }
            }
            (GitCmd::WorktreePrune, _) => self.info("notice-git-worktree-pruned"),
            (GitCmd::WorktreeLock { lock, .. }, _) => self.info(if lock {
                "notice-git-worktree-locked"
            } else {
                "notice-git-worktree-unlocked"
            }),
            (GitCmd::Bisect, GitReply::Bisect(b)) => self.git_fill_bisect(b.as_deref()),
            (GitCmd::BisectStart { .. } | GitCmd::BisectMark(_), GitReply::Bisect(b)) => {
                self.git_bisect_moved(b.as_deref());
            }
            (GitCmd::FormatPatch { dir, .. }, GitReply::Paths(files)) => {
                if files.is_empty() {
                    self.info("notice-git-patch-none");
                } else {
                    self.notify(Notice::info(
                        Message::new("notice-git-patch-created")
                            .arg("count", files.len() as i64)
                            .arg("path", show(&dir)),
                    ));
                }
            }
            (GitCmd::DiffPatch { file, .. }, GitReply::Bool(done)) => {
                if done {
                    self.notify(Notice::info(
                        Message::new("notice-git-patch-written").arg("path", show(&file)),
                    ));
                } else {
                    self.info("notice-git-patch-no-changes");
                }
            }
            (GitCmd::PatchInfo(file), GitReply::Patch(info)) => self.git_patch_ask(file, &info),
            (GitCmd::PatchApply { three_way, .. }, _) => self.info(if three_way {
                "notice-git-patch-applied-staged"
            } else {
                "notice-git-patch-applied"
            }),
            (GitCmd::PatchAm(_), _) => self.info("notice-git-patch-committed"),
            (GitCmd::Sparse, GitReply::Sparse(s)) => self.git_sparse_loaded(s),
            (GitCmd::SparseIgnored(chosen), GitReply::Paths(p)) => {
                self.git_sparse_ask(chosen, &p);
            }
            (GitCmd::SparseSet(_), _) => {
                self.git_sparse_close();
                self.info("notice-git-sparse-set");
            }
            (GitCmd::SparseDisable, _) => {
                self.git_sparse_close();
                self.info("notice-git-sparse-disabled");
            }
            (GitCmd::Lfs, GitReply::Lfs(l)) => self.git_fill_lfs(&l),
            (GitCmd::LfsLocks, GitReply::LfsLocks(locks)) => {
                self.notify(Notice::info(
                    Message::new("notice-git-lfs-locks").arg("count", locks.len() as i64),
                ));
                self.git.lfs_locks = locks;
                self.git_list_open(GitListKind::Lfs);
            }
            (GitCmd::LfsLock { path, lock, .. }, _) => {
                self.git.lfs_locks.retain(|l| !same(&l.path, &path));
                self.info(if lock {
                    "notice-git-lfs-locked"
                } else {
                    "notice-git-lfs-unlocked"
                });
            }
            (GitCmd::LfsTrack { pattern, on }, _) => self.notify(Notice::info(
                Message::new(if on {
                    "notice-git-lfs-tracked"
                } else {
                    "notice-git-lfs-untracked"
                })
                .arg("pattern", sanitize(&pattern)),
            )),
            (GitCmd::LfsPull, _) => self.info("notice-git-lfs-pulled"),
            (GitCmd::LfsPrune, _) => self.info("notice-git-lfs-pruned"),
            (GitCmd::LfsInstall, _) => self.info("notice-git-lfs-installed"),
            _ => {}
        }
    }

    /// v0.6.7 の操作の失敗。扱ったら真。
    pub(crate) fn git_more_failed(&mut self, cmd: &GitCmd, e: &GitError) -> bool {
        let warn = |c: &mut Self, m: Message| c.notify(Notice::warning(m));
        match (cmd, e) {
            (GitCmd::PatchApply { file, .. }, GitError::PatchFailed(s)) => self.git_ask(
                Message::new("confirm-git-patch-three-way"),
                s.lines().take(DETAILS).map(sanitize).collect(),
                vec![
                    (
                        "choice-git-patch-three-way",
                        run(GitCmd::PatchApply {
                            file: file.clone(),
                            three_way: true,
                        }),
                    ),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            ),
            (GitCmd::Lfs, GitError::NoLfs) => {
                self.git_list_close(&GitListKind::Lfs);
                warn(self, Message::new("notice-git-no-lfs"));
            }
            (_, GitError::NoLfs) => warn(self, Message::new("notice-git-no-lfs")),
            (GitCmd::PatchInfo(_), GitError::Other(s)) => warn(
                self,
                Message::new("notice-git-patch-unreadable").arg("reason", sanitize(s)),
            ),
            (_, GitError::WorktreeDirty) => {
                warn(self, Message::new("notice-git-worktree-dirty"));
            }
            (_, GitError::NoRevision(r)) => warn(
                self,
                Message::new("notice-git-no-revision").arg("rev", sanitize(r)),
            ),
            (_, GitError::BisectOrder) => warn(self, Message::new("notice-git-bisect-order")),
            (_, GitError::Exists(p)) => warn(
                self,
                Message::new("notice-git-file-exists").arg("path", sanitize(p)),
            ),
            (_, GitError::PatchFailed(s)) => warn(
                self,
                Message::new("notice-git-patch-failed").arg("reason", sanitize(s)),
            ),
            (_, GitError::PatchStopped(s)) => warn(
                self,
                Message::new("notice-git-patch-stopped").arg("reason", sanitize(s)),
            ),
            (_, GitError::HasStaged) => warn(self, Message::new("notice-git-has-staged")),
            _ => return false,
        }
        true
    }

    /// 一覧のタブを閉じる。
    fn git_list_close(&mut self, kind: &GitListKind) {
        let doc = self
            .docs
            .values()
            .find(|d| matches!(&d.role, DocRole::GitList(l) if l.kind == *kind))
            .map(|d| d.id);
        if let Some(doc) = doc {
            self.close_doc_views(doc);
        }
    }

    /// リポジトリのフォルダの、親と名前。
    fn git_repo_place(&self) -> Option<(PathBuf, String)> {
        let w = &self.git.repo.as_ref()?.workdir;
        let name = w
            .file_name()
            .map_or_else(|| "repo".into(), |n| n.to_string_lossy().into_owned());
        Some((w.parent().unwrap_or(w).to_path_buf(), name))
    }

    // ---- reflog ----

    fn git_fill_reflog(&mut self, limit: usize, lines: Vec<GitLogLine>) {
        let commits: Vec<_> = lines.into_iter().filter_map(|l| l.commit).collect();
        let mut out = format!(
            "{}\n{} ({})\n",
            self.git_list_hint(Context::Reflog),
            self.label_or("git-reflog-heading", "Reflog"),
            commits.len()
        );
        let mut rows = vec![None, None];
        let more = commits.len() >= limit;
        for c in commits {
            out.push_str(&format!(
                "  {}  {}  {}  {}\n",
                short(&c.hash),
                sanitize(&c.date),
                sanitize(&c.refs),
                sanitize(&c.subject)
            ));
            rows.push(Some(GitRow::Commit(c.hash)));
        }
        if more {
            out.push_str(&format!(
                "  {}\n",
                self.label_or("git-log-more", "... (Enter: read more)")
            ));
            rows.push(Some(GitRow::More));
        }
        self.git_list_fill(
            GitListKind::Reflog,
            Message::new("git-reflog-title"),
            out,
            rows,
        );
    }

    // ---- 作業ツリー ----

    fn git_worktree_row(&self) -> Option<GitWorktree> {
        match self.git_list_row() {
            Some((GitListKind::Worktrees, GitRow::Worktree(w))) => Some(*w),
            _ => None,
        }
    }

    /// `git.worktree_add`。ブランチの行ならそのブランチ、履歴の行ならそのコミットを取り出す。
    fn git_worktree_add(&mut self) {
        let (branch, start) = match self.git_list_row() {
            Some((
                _,
                GitRow::Branch {
                    name,
                    remote,
                    current: false,
                },
            )) => {
                let local = remote
                    .and_then(|r| name.strip_prefix(&format!("{r}/")).map(str::to_string))
                    .unwrap_or(name);
                (local, None)
            }
            _ => (String::new(), self.git_log_row()),
        };
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitWorktreeAdd(start),
            vec![
                Field::new("input-worktree-branch", branch),
                Field::new("input-worktree-dir", String::new()),
            ],
        ));
    }

    fn git_worktree_open(&mut self) {
        let Some(w) = self.git_worktree_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        if w.missing {
            self.info("notice-git-worktree-missing");
        } else if w.current {
            self.info("notice-git-worktree-current");
        } else {
            self.open_folder(w.path);
        }
    }

    fn git_worktree_remove(&mut self) {
        let Some(w) = self.git_worktree_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        let unsaved = self
            .docs
            .values()
            .any(|d| d.is_modified() && d.path.as_ref().is_some_and(|p| within(p, &w.path)));
        if w.main {
            self.info("notice-git-worktree-main");
        } else if w.current {
            self.info("notice-git-worktree-remove-current");
        } else if w.locked {
            self.info("notice-git-worktree-is-locked");
        } else if w.missing {
            self.info("notice-git-worktree-missing");
        } else if unsaved {
            self.info("notice-git-worktree-unsaved");
        } else {
            self.git_run(GitCmd::WorktreeChanges(w.path), GitAfter::None);
        }
    }

    fn git_worktree_remove_ask(&mut self, path: PathBuf, changed: Vec<PathBuf>) {
        let details = changed
            .iter()
            .take(DETAILS)
            .map(|p| show(&relative(p, &path).unwrap_or_else(|| p.clone())))
            .collect();
        let msg = if changed.is_empty() {
            Message::new("confirm-git-worktree-remove")
        } else {
            Message::new("confirm-git-worktree-remove-dirty").arg("count", changed.len() as i64)
        };
        self.git_ask(
            msg.arg("path", show(&path)),
            details,
            vec![
                (
                    "choice-delete",
                    run(GitCmd::WorktreeRemove {
                        path,
                        remove: false,
                    }),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    fn git_fill_worktrees(&mut self, list: Vec<GitWorktree>) {
        let mut out = format!(
            "{}\n{} ({})\n",
            self.git_list_hint(Context::Worktrees),
            self.label_or("git-worktrees-heading", "Worktrees"),
            list.len()
        );
        let mut rows = vec![None, None];
        for w in list {
            let mark = if w.current { '*' } else { ' ' };
            let branch = match &w.branch {
                Some(b) => sanitize(b),
                None => self.label_or("git-worktree-detached", "(detached)"),
            };
            out.push_str(&format!(
                "{mark} {}  {branch}  {}",
                show(&w.path),
                sanitize(&w.hash)
            ));
            for (on, id, fallback) in [
                (w.locked, "git-worktree-locked", "[locked]"),
                (w.missing, "git-worktree-missing", "[missing]"),
            ] {
                if on {
                    out.push_str(&format!("  {}", self.label_or(id, fallback)));
                }
            }
            out.push('\n');
            rows.push(Some(GitRow::Worktree(Box::new(w))));
        }
        self.git_list_fill(
            GitListKind::Worktrees,
            Message::new("git-worktrees-title"),
            out,
            rows,
        );
    }

    // ---- 二分探索 ----

    fn git_bisecting(&self) -> bool {
        self.git
            .info
            .as_ref()
            .is_some_and(|i| i.operation == Some(GitOperation::Bisect))
    }

    /// `git.bisect_start`。履歴の行ならそのコミットを良い版にする。
    fn git_bisect_start(&mut self) {
        if self.git_bisecting() {
            self.info("notice-git-bisect-running");
            self.git_list_open(GitListKind::Bisect);
            return;
        }
        let good = self.git_log_row().map(|h| short(&h)).unwrap_or_default();
        let mut input = InputState::new(
            InputKind::Name,
            InputPurpose::GitBisectStart,
            vec![
                Field::new("input-bisect-bad", "HEAD".into()),
                Field::new("input-bisect-good", good),
            ],
        );
        input.active = 1;
        self.open_input(input);
    }

    /// 二分探索のタブを前に出す (中身は続く操作の結果で入れる)。
    fn git_bisect_tab(&mut self) {
        self.git_list_open(GitListKind::Bisect);
    }

    pub(crate) fn git_bisect_mark(&mut self, mark: GitBisectMark) {
        if self.git_bisecting() {
            self.git_guarded(GitCmd::BisectMark(mark));
        } else {
            self.info("notice-git-bisect-none");
        }
    }

    /// 二分探索を終えるか尋ねる。
    pub(crate) fn git_bisect_reset(&mut self) {
        if !self.git_bisecting() {
            self.info("notice-git-bisect-none");
            return;
        }
        self.git_ask(
            Message::new("confirm-git-bisect-reset"),
            Vec::new(),
            vec![
                (
                    "choice-git-bisect-reset",
                    run(GitCmd::Abort(GitOperation::Bisect)),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    /// 二分探索が進んだ: 一覧を作り直し、見つかったら知らせる。
    fn git_bisect_moved(&mut self, b: Option<&GitBisect>) {
        self.git_fill_bisect(b);
        let Some(b) = b else {
            return;
        };
        // 状態を読み直す前でも、すぐ次の印を付けられるように
        if let Some(i) = self.git.info.as_mut() {
            i.operation.get_or_insert(GitOperation::Bisect);
        }
        if let Some(c) = &b.found {
            self.git_ask(
                Message::new("confirm-git-bisect-found").arg("hash", short(&c.hash)),
                vec![format!(
                    "{}  {}  {}",
                    sanitize(&c.date),
                    sanitize(&c.author),
                    sanitize(&c.subject)
                )],
                vec![
                    (
                        "choice-git-bisect-reset",
                        run(GitCmd::Abort(GitOperation::Bisect)),
                    ),
                    ("choice-git-bisect-stay", ConfirmAction::Cancel),
                ],
            );
        } else if b.only_skipped {
            self.info("notice-git-bisect-only-skipped");
        } else if b.ready {
            self.notify(Notice::info(
                Message::new("notice-git-bisect-next")
                    .arg("count", b.total as i64)
                    .arg("steps", i64::from(b.steps)),
            ));
        }
    }

    fn git_fill_bisect(&mut self, b: Option<&GitBisect>) {
        let mut out = format!("{}\n", self.git_list_hint(Context::Bisect));
        let mut rows = vec![None, None];
        match b {
            None => out.push_str(&self.label_or("git-bisect-none", "Not bisecting")),
            Some(b) if !b.ready => {
                out.push_str(&self.label_or("git-bisect-waiting", "Mark a good and a bad revision"))
            }
            Some(b) => {
                if b.found.is_some() {
                    out.push_str(&self.label_or("git-bisect-found", "First bad commit"));
                } else {
                    out.push_str(&format!(
                        "{} ({})  {}: {}",
                        self.label_or("git-bisect-heading", "Suspects"),
                        b.total,
                        self.label_or("git-bisect-steps", "Steps left (about)"),
                        b.steps
                    ));
                }
            }
        }
        out.push('\n');
        for c in b.map(|b| b.commits.as_slice()).unwrap_or_default() {
            let cur = if c.current { '>' } else { ' ' };
            let mark = match c.mark {
                Some(GitBisectMark::Bad) => 'x',
                Some(GitBisectMark::Skip) => '?',
                _ => ' ',
            };
            out.push_str(&format!(
                "{cur}{mark} {}  {}  {}  {}\n",
                short(&c.commit.hash),
                sanitize(&c.commit.date),
                sanitize(&c.commit.author),
                sanitize(&c.commit.subject)
            ));
            rows.push(Some(GitRow::Commit(c.commit.hash.clone())));
        }
        if let Some(b) = b
            && b.total > b.commits.len()
        {
            out.push_str(&format!("   … (+{})\n", b.total - b.commits.len()));
            rows.push(None);
        }
        self.git_list_fill(
            GitListKind::Bisect,
            Message::new("git-bisect-title"),
            out,
            rows,
        );
    }

    // ---- パッチ ----

    /// `git.patch_create`。履歴の行ならそのコミット、範囲の比較のタブならその範囲。
    fn git_patch_create(&mut self) {
        let range = self
            .git_log_row()
            .map(|h| short(&h))
            .or_else(|| match &self.cur_doc().role {
                DocRole::GitList(l) => match &l.kind {
                    GitListKind::Compare { left, right, .. } => Some(format!("{left}..{right}")),
                    GitListKind::Commit { rev, .. } if !rev.starts_with("stash@") => {
                        Some(rev.clone())
                    }
                    _ => None,
                },
                _ => None,
            })
            .unwrap_or_else(|| "HEAD".into());
        let dir = self
            .git_repo_place()
            .map(|(p, _)| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitPatchCreate,
            vec![
                Field::new("input-patch-range", range),
                Field::new("input-patch-dir", dir),
            ],
        ));
    }

    /// `git.patch_from_changes`。ステージの内と外の両方に変更があれば、どれにするかを尋ねる。
    fn git_patch_changes(&mut self) {
        let Some(info) = self.git.info.as_ref() else {
            return;
        };
        let staged = !info.staged.is_empty();
        let unstaged = info
            .unstaged
            .iter()
            .any(|c| !matches!(c.kind, GitChangeKind::Untracked | GitChangeKind::Conflicted));
        match (staged, unstaged) {
            (false, false) => self.info("notice-git-patch-no-changes"),
            (true, false) => self.git_patch_changes_file(GitPatchSource::Staged),
            (false, true) => self.git_patch_changes_file(GitPatchSource::Unstaged),
            (true, true) => {
                let pick = |s| ConfirmAction::Git(Box::new(GitConfirm::PatchSource(s)));
                self.git_ask(
                    Message::new("confirm-git-patch-source"),
                    Vec::new(),
                    vec![
                        ("choice-git-patch-staged", pick(GitPatchSource::Staged)),
                        ("choice-git-patch-unstaged", pick(GitPatchSource::Unstaged)),
                        ("choice-git-patch-both", pick(GitPatchSource::Both)),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                );
            }
        }
    }

    /// 作るパッチのファイルの名前を尋ねる。
    pub(crate) fn git_patch_changes_file(&mut self, source: GitPatchSource) {
        let Some((parent, name)) = self.git_repo_place() else {
            return;
        };
        let unsaved = self.git.repo.as_ref().is_some_and(|r| {
            self.docs
                .values()
                .any(|d| d.is_modified() && d.path.as_ref().is_some_and(|p| within(p, &r.workdir)))
        });
        if unsaved {
            self.info("notice-git-patch-unsaved");
        }
        let file = parent.join(format!("{name}-changes.patch"));
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitPatchChanges(source),
            vec![Field::new(
                "input-patch-file",
                file.to_string_lossy().into_owned(),
            )],
        ));
    }

    /// `git.patch_apply`。ツリーの行か今の文書がパッチならそれ、ほかは入力欄で尋ねる。
    fn git_patch_apply(&mut self) {
        let picked = if self.tree.as_ref().is_some_and(|t| t.focused) {
            self.tree_selected()
                .filter(|(_, folder)| !folder)
                .map(|(p, _)| p)
        } else {
            self.cur_doc().path.clone()
        };
        match picked.filter(|p| is_patch(p)) {
            Some(p) => self.git_patch_check(p),
            None => self.open_input(InputState::new(
                InputKind::Name,
                InputPurpose::GitPatchApply,
                vec![Field::new("input-patch-file", String::new())],
            )),
        }
    }

    /// パッチの中身を調べる (当てるかは結果を見せて尋ねる)。
    fn git_patch_check(&mut self, file: PathBuf) {
        let unsaved = self
            .docs
            .values()
            .any(|d| d.is_modified() && d.path.as_deref().is_some_and(|p| same(p, &file)));
        if unsaved {
            self.info("notice-git-patch-save-first");
            return;
        }
        self.git_run(GitCmd::PatchInfo(file), GitAfter::None);
    }

    fn git_patch_ask(&mut self, file: PathBuf, info: &GitPatchInfo) {
        let mut details: Vec<String> = info
            .files
            .iter()
            .take(DETAILS)
            .map(|f| sanitize(f))
            .collect();
        if info.files.len() > DETAILS {
            details.push(format!("… (+{})", info.files.len() - DETAILS));
        }
        let name = sanitize(&file.file_name().unwrap_or_default().to_string_lossy());
        let only = run(GitCmd::PatchApply {
            file: file.clone(),
            three_way: false,
        });
        let (msg, choices) = if info.mail {
            (
                Message::new("confirm-git-patch-mail").arg("commits", info.commits as i64),
                vec![
                    ("choice-git-patch-am", run(GitCmd::PatchAm(file))),
                    ("choice-git-patch-only", only),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            )
        } else {
            (
                Message::new("confirm-git-patch-apply"),
                vec![
                    ("choice-git-patch-apply", only),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            )
        };
        self.git_ask(
            msg.arg("name", name).arg("count", info.files.len() as i64),
            details,
            choices,
        );
    }

    // ---- 部分的な clone ----

    /// 部分的な clone で、どこまで取るかを尋ねる。
    pub(crate) fn git_clone_mode_ask(&mut self, parent: PathBuf, url: String, name: String) {
        let pick = |mode| {
            ConfirmAction::Git(Box::new(GitConfirm::Clone(
                parent.clone(),
                Box::new(GitCmd::Clone {
                    url: url.clone(),
                    name: name.clone(),
                    mode,
                }),
            )))
        };
        self.git_ask(
            Message::new("confirm-git-clone-mode"),
            Vec::new(),
            vec![
                ("choice-git-clone-blobless", pick(GitCloneMode::Blobless)),
                ("choice-git-clone-sparse", pick(GitCloneMode::Sparse)),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    // ---- Git LFS ----

    /// ロックの対象 (一覧の行のファイル、ほかは今の文書)。
    fn git_lfs_target(&self) -> Option<PathBuf> {
        match (&self.cur_doc().role, self.git_list_row()) {
            (_, Some((_, GitRow::LfsFile(p)))) => Some(p),
            (DocRole::GitList(_), _) => None,
            _ => self.main().path.clone(),
        }
    }

    fn git_lfs_lock(&mut self, lock: bool) {
        let Some(path) = self.git_lfs_target() else {
            self.info("notice-git-lfs-pick-file");
            return;
        };
        let other = self
            .git
            .lfs_locks
            .iter()
            .find(|l| !l.ours && same(&l.path, &path))
            .map(|l| l.owner.clone());
        match other {
            Some(owner) if !lock => self.git_ask(
                Message::new("confirm-git-lfs-unlock-force")
                    .arg(
                        "name",
                        sanitize(&path.file_name().unwrap_or_default().to_string_lossy()),
                    )
                    .arg("owner", sanitize(&owner)),
                Vec::new(),
                vec![
                    (
                        "choice-git-lfs-unlock",
                        run(GitCmd::LfsLock {
                            path,
                            lock,
                            force: true,
                        }),
                    ),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            ),
            _ => self.git_run(
                GitCmd::LfsLock {
                    path,
                    lock,
                    force: false,
                },
                GitAfter::None,
            ),
        }
    }

    /// `git.lfs_track`。ツリーの行か今の文書の拡張子を、形の最初の値にする。
    fn git_lfs_track(&mut self) {
        let picked = if self.tree.as_ref().is_some_and(|t| t.focused) {
            self.tree_selected()
                .filter(|(_, folder)| !folder)
                .map(|(p, _)| p)
        } else {
            self.cur_doc().path.clone()
        };
        let pattern = picked
            .as_deref()
            .and_then(Path::extension)
            .and_then(|e| e.to_str())
            .map(|e| format!("*.{e}"))
            .unwrap_or_default();
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitLfsTrack,
            vec![Field::new("input-lfs-pattern", pattern)],
        ));
    }

    fn git_lfs_untrack(&mut self) {
        let Some((_, GitRow::LfsPattern(pattern))) = self.git_list_row() else {
            self.info("notice-git-lfs-pick-pattern");
            return;
        };
        self.git_ask(
            Message::new("confirm-git-lfs-untrack").arg("pattern", sanitize(&pattern)),
            Vec::new(),
            vec![
                (
                    "choice-git-lfs-untrack",
                    run(GitCmd::LfsTrack { pattern, on: false }),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    fn git_fill_lfs(&mut self, l: &GitLfs) {
        let root = self
            .git
            .repo
            .as_ref()
            .map(|r| r.workdir.clone())
            .unwrap_or_default();
        let mut out = format!("{}\n", self.git_list_hint(Context::Lfs));
        let mut rows = vec![None];
        if !l.installed {
            out.push_str(&self.label_or("git-lfs-not-installed", "LFS is not set up here"));
            out.push('\n');
            rows.push(None);
        }
        out.push_str(&format!(
            "{} ({})\n",
            self.label_or("git-lfs-patterns", "Patterns"),
            l.patterns.len()
        ));
        rows.push(None);
        for p in &l.patterns {
            out.push_str(&format!("  {}\n", sanitize(p)));
            rows.push(Some(GitRow::LfsPattern(p.clone())));
        }
        out.push_str(&format!(
            "\n{} ({})\n",
            self.label_or("git-lfs-files", "Files"),
            l.files.len()
        ));
        rows.extend([None, None]);
        let lock_label = self.label_or("git-lfs-lock", "locked");
        let row = |p: &Path, mark: char, size: &str, lock: Option<&GitLfsLock>| {
            let rel = relative(p, &root).unwrap_or_else(|| p.to_path_buf());
            let lock = lock.map_or(String::new(), |k| {
                format!("  [{lock_label}: {}]", sanitize(&k.owner))
            });
            format!("{mark} {}  {}{lock}\n", show(&rel), sanitize(size))
        };
        // 送り先に問い合わせた結果 (新しい) を先に見る
        let locks: Vec<&GitLfsLock> = self.git.lfs_locks.iter().chain(&l.locks).collect();
        let lock_of = |p: &Path| locks.iter().find(|k| same(&k.path, p)).copied();
        for f in &l.files {
            let mark = if f.downloaded { ' ' } else { '-' };
            out.push_str(&row(&f.path, mark, &f.size, lock_of(&f.path)));
            rows.push(Some(GitRow::LfsFile(f.path.clone())));
        }
        // 今の版にないファイルのロックも、外せるように出す
        let mut shown: Vec<&Path> = l.files.iter().map(|f| f.path.as_path()).collect();
        for k in &locks {
            if shown.iter().any(|p| same(p, &k.path)) {
                continue;
            }
            shown.push(&k.path);
            out.push_str(&row(&k.path, '?', "", Some(k)));
            rows.push(Some(GitRow::LfsFile(k.path.clone())));
        }
        self.git_list_fill(GitListKind::Lfs, Message::new("git-lfs-title"), out, rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_ranges() {
        assert_eq!(worktree_name("repo", "feat/日本語"), "repo-feat-日本語");
        assert!(is_patch(Path::new("a/0001-x.PATCH")));
        assert!(!is_patch(Path::new("a/patch")));
        for ok in ["HEAD", "v1..v2", "main..", "a/b..HEAD~2"] {
            assert!(valid_range(ok), "{ok}");
        }
        for ng in ["", "-x", "..HEAD", "a..-b", "a...b", "a b"] {
            assert!(!valid_range(ng), "{ng}");
        }
    }
}

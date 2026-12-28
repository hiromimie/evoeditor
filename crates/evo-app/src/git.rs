//! Git のジョブ (04 §10、§10.6)。evo-vcs (PC の git) の結果を Core の型にする。

use std::path::Path;
use std::sync::atomic::AtomicBool;

use evo_core::encoding::{TextEncoding, encode_all};
use evo_core::jobs::{
    DiffResult, GitBisect, GitBisectCommit, GitBisectMark, GitBlameLine, GitBranch, GitChange,
    GitChangeKind, GitCloneMode, GitCmd, GitCommitInfo, GitError, GitHead, GitInfo, GitLfs,
    GitLfsFile, GitLfsLock, GitLogCommit, GitLogLine, GitMergeMode, GitMissing, GitOperation,
    GitPatchInfo, GitPatchSource, GitPullMode, GitRemote, GitReply, GitRepo, GitResetMode,
    GitSparse, GitStash, GitTag, GitTodo, GitWorktree, HistoryLimits, JobOutcome,
};
use evo_text::Text;
use evo_ui::Message;
use evo_vcs::Git;

/// git の場所を探した結果を Core の型にする。
pub fn missing(m: &evo_vcs::Missing) -> GitMissing {
    match m {
        evo_vcs::Missing::NotFound => GitMissing::NotFound,
        evo_vcs::Missing::TooOld(v) => GitMissing::TooOld(v.clone()),
        evo_vcs::Missing::Broken(r) => GitMissing::Broken(r.clone()),
    }
}

/// フォルダから上へたどってリポジトリを探す。
pub fn discover(git: &Git, dir: &Path) -> Option<GitRepo> {
    git.discover(dir).map(|r| GitRepo {
        workdir: r.workdir,
        git_dir: r.git_dir,
        common_dir: r.common_dir,
    })
}

/// この作業ツリーで使う git。部分的な clone なら、普通の操作でも足りない中身を remote から
/// 取ることがあるので、GitHub の資格情報を渡す (v0.6.7。04 §10.7.9)。
pub fn for_repo(git: &Git, workdir: &Path, auth: impl FnOnce() -> evo_vcs::RemoteAuth) -> Git {
    if Git::is_partial(&evo_vcs::common_dir(&git_dir_of(workdir))) {
        git.clone().with_lazy_fetch(workdir, auth())
    } else {
        git.clone()
    }
}

fn changes(v: Vec<evo_vcs::Change>) -> Vec<GitChange> {
    v.into_iter()
        .map(|c| GitChange {
            path: c.path,
            kind: match c.kind {
                evo_vcs::ChangeKind::Added => GitChangeKind::Added,
                evo_vcs::ChangeKind::Modified => GitChangeKind::Modified,
                evo_vcs::ChangeKind::Deleted => GitChangeKind::Deleted,
                evo_vcs::ChangeKind::Untracked => GitChangeKind::Untracked,
                evo_vcs::ChangeKind::Conflicted => GitChangeKind::Conflicted,
            },
        })
        .collect()
}

/// ブランチと変更の一覧。
pub fn status(git: &Git, workdir: &Path) -> Result<GitInfo, String> {
    let st = git.status(workdir).map_err(|e| e.to_string())?;
    let head = match st.head {
        evo_vcs::Head::Branch(b) => GitHead::Branch(b),
        evo_vcs::Head::Detached(h) => GitHead::Detached(h),
        evo_vcs::Head::Unborn(b) => GitHead::Unborn(b),
    };
    Ok(GitInfo {
        head,
        ahead_behind: st.ahead_behind,
        staged: changes(st.staged),
        unstaged: changes(st.unstaged),
        operation: Git::operation(&git_dir_of(workdir)).map(operation),
        conflict_deleted: st.conflict_deleted,
        submodules: git.submodules(workdir).unwrap_or_default(),
    })
}

/// Git にある内容を読む (BOM は除く)。返すのは、本文と、読んだ文字コードと BOM の有無。
///
/// `hint` は文書の文字コード。開いていないファイルや、コミットの後で文字コードを変えた
/// ファイルでは違うことがあるので、内容から確かめる (04 §4.2)。
fn decode(bytes: &[u8], hint: TextEncoding) -> (Text, (TextEncoding, bool)) {
    // 全体の文字列を作らずに、少しずつ本文に入れる
    const PART: usize = 1 << 20;
    let (encoding, bom) = evo_core::encoding::detect_with_hint(bytes, true, hint);
    let body = if bom {
        &bytes[encoding.bom_bytes().len()..]
    } else {
        bytes
    };
    let mut decoder = evo_core::encoding::StreamDecoder::new(encoding);
    let mut text = evo_text::TextBuilder::new();
    let mut part = String::new();
    let mut chunks = body.chunks(PART).peekable();
    while let Some(chunk) = chunks.next() {
        part.clear();
        decoder.feed(chunk, chunks.peek().is_none(), &mut part);
        text.append(&part);
    }
    (text.finish(), (decoder.encoding(), bom))
}

/// 読んだ本文だけが要るとき。内容がなければ空。
fn decoded(bytes: Option<Vec<u8>>, hint: TextEncoding) -> Text {
    bytes.map(|b| decode(&b, hint).0).unwrap_or_default()
}

/// git の出力の文を読む。古いコミットのメッセージやフックの出力は、UTF-8 とは限らない。
pub fn output_text(bytes: &[u8]) -> String {
    evo_core::encoding::decode_lines(bytes)
}

/// index にある内容を読む。`encoding` は文書の文字コード。
pub fn base(
    git: &Git,
    workdir: &Path,
    path: &Path,
    encoding: TextEncoding,
) -> Result<Option<Text>, String> {
    let Some(bytes) = git.index_blob(workdir, path).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    if bytes.len() > evo_core::git::MARKS_MAX {
        return Err("too large".into());
    }
    Ok(Some(decode(&bytes, encoding).0))
}

fn error(e: evo_vcs::Error) -> GitError {
    match e {
        evo_vcs::Error::Locked => GitError::Locked,
        evo_vcs::Error::NoIdentity => GitError::NoIdentity,
        evo_vcs::Error::NothingStaged => GitError::NothingStaged,
        evo_vcs::Error::NoUpstream(b) => GitError::NoUpstream(b),
        evo_vcs::Error::NoBranch => GitError::NoBranch,
        evo_vcs::Error::Cancelled => GitError::Cancelled,
        evo_vcs::Error::LocalChanges => GitError::LocalChanges,
        evo_vcs::Error::Conflicts => GitError::Conflicts,
        evo_vcs::Error::Diverged => GitError::Diverged,
        evo_vcs::Error::NotMerged => GitError::NotMerged,
        evo_vcs::Error::WorktreeDirty => GitError::WorktreeDirty,
        evo_vcs::Error::NoRevision(r) => GitError::NoRevision(r),
        evo_vcs::Error::BisectOrder => GitError::BisectOrder,
        evo_vcs::Error::Exists(p) => GitError::Exists(p),
        evo_vcs::Error::PatchFailed(s) => GitError::PatchFailed(s),
        evo_vcs::Error::PatchStopped(s) => GitError::PatchStopped(s),
        evo_vcs::Error::HasStaged => GitError::HasStaged,
        evo_vcs::Error::NoLfs => GitError::NoLfs,
        other => GitError::Other(other.to_string()),
    }
}

/// 本文をファイルのバイト列にする。
fn encoded(text: &Text, encoding: TextEncoding, bom: bool) -> Result<Vec<u8>, GitError> {
    encode_all(text, encoding, bom).map_err(|_| GitError::Unencodable)
}

/// index の内容の改行を、本文の改行にそろえる。
///
/// index の内容は作業ツリーの形 (`core.autocrlf` などで変換した後) で読むので、
/// 設定と違う改行のまま置いたファイルでは、全部の行が変わって見える。変更行の印と
/// 同じく改行の違いは変更にしない (04 §10.4)。本文の改行が1種類のときだけそろえる。
fn match_eol(left: Text, text: &Text) -> Text {
    let c = text.count_eols();
    let crlf = match (c.crlf, c.lf, c.cr) {
        (n, 0, 0) if n > 0 => true,
        (0, n, 0) if n > 0 => false,
        _ => return left,
    };
    let l = left.count_eols();
    if (crlf && l.lf == 0 && l.cr == 0) || (!crlf && l.crlf == 0) {
        return left;
    }
    let lf = left.to_string_lossless().replace("\r\n", "\n");
    if crlf {
        Text::from_str(&lf.replace('\n', "\r\n"))
    } else {
        Text::from_str(&lf)
    }
}

/// Git の差分 (`staged` が偽なら index と本文、真なら HEAD と index)。
pub fn diff(
    git: &Git,
    workdir: &Path,
    path: &Path,
    encoding: TextEncoding,
    staged: bool,
    text: &Text,
) -> JobOutcome {
    let rel = evo_core::paths::relative(path, workdir).unwrap_or_else(|| path.to_path_buf());
    let show = evo_core::sanitize::sanitize(&rel.to_string_lossy());
    let fail = |e: evo_vcs::Error| {
        JobOutcome::DiffFailed(
            Message::new("diff-failed")
                .arg("path", show.clone())
                .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
        )
    };
    let (index, index_encoding) = match git.index_blob(workdir, path) {
        Ok(b) => decode(&b.unwrap_or_default(), encoding),
        Err(e) => return fail(e),
    };
    // index には両側の行が混ざるので、片側にしかない文字の番号はその側に合わせる (04 §4.1)
    let (left, right, title, write_encoding) = if staged {
        let (head, head_encoding) = match git.head_blob(workdir, path) {
            Ok(b) => decode(&b.unwrap_or_default(), index_encoding.0),
            Err(e) => return fail(e),
        };
        let enc = index_encoding.0.filled_from(&index, head_encoding.0);
        (head, Some(index), "diff-title-git-staged", enc)
    } else {
        let enc = encoding.filled_from(text, index_encoding.0);
        (match_eol(index, text), None, "diff-title-git-unstaged", enc)
    };
    let (view, left) = evo_core::diff::build_view_sharing(left, right.as_ref().unwrap_or(text));
    JobOutcome::Diff(Box::new(DiffResult {
        view,
        title: Message::new(title).arg("path", show),
        left,
        right_encoding: Some((write_encoding, index_encoding.1)),
        right,
    }))
}

/// 過去の版 (左) と文書 (右) の差分 (v0.6.1。05 §2.8.1)。版にファイルがなければ左は空。
pub fn diff_revision(
    git: &Git,
    workdir: &Path,
    path: &Path,
    rev: &str,
    encoding: TextEncoding,
    text: &Text,
) -> JobOutcome {
    let rel = evo_core::paths::relative(path, workdir).unwrap_or_else(|| path.to_path_buf());
    let show = evo_core::sanitize::sanitize(&rel.to_string_lossy());
    let left = match git.blob_at(workdir, rev, path) {
        Ok(b) => decoded(b, encoding),
        Err(e) => {
            return JobOutcome::DiffFailed(
                Message::new("diff-failed")
                    .arg("path", show)
                    .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
            );
        }
    };
    let left = match_eol(left, text);
    let (view, left) = evo_core::diff::build_view_sharing(left, text);
    JobOutcome::Diff(Box::new(DiffResult {
        view,
        title: Message::new("diff-title-git-revision")
            .arg("path", show)
            .arg("rev", evo_core::sanitize::sanitize(rev)),
        left,
        right: None,
        right_encoding: None,
    }))
}

/// `.git` のフォルダ (`.git` がファイルなら、その中の `gitdir:` の先)。
fn git_dir_of(workdir: &Path) -> std::path::PathBuf {
    let dot = workdir.join(".git");
    if let Ok(s) = std::fs::read_to_string(&dot)
        && let Some(rest) = s.trim().strip_prefix("gitdir:")
    {
        let p = std::path::PathBuf::from(rest.trim());
        return if p.is_absolute() { p } else { workdir.join(p) };
    }
    dot
}

fn operation(op: evo_vcs::Operation) -> GitOperation {
    match op {
        evo_vcs::Operation::Merge => GitOperation::Merge,
        evo_vcs::Operation::Rebase(a, b) => GitOperation::Rebase(a, b),
        evo_vcs::Operation::CherryPick => GitOperation::CherryPick,
        evo_vcs::Operation::Revert => GitOperation::Revert,
        evo_vcs::Operation::Am(a, b) => GitOperation::Am(a, b),
        evo_vcs::Operation::Bisect => GitOperation::Bisect,
    }
}

fn vcs_operation(op: GitOperation) -> evo_vcs::Operation {
    match op {
        GitOperation::Merge => evo_vcs::Operation::Merge,
        GitOperation::Rebase(a, b) => evo_vcs::Operation::Rebase(a, b),
        GitOperation::CherryPick => evo_vcs::Operation::CherryPick,
        GitOperation::Revert => evo_vcs::Operation::Revert,
        GitOperation::Am(a, b) => evo_vcs::Operation::Am(a, b),
        GitOperation::Bisect => evo_vcs::Operation::Bisect,
    }
}

/// ローカルの履歴に写す (捨てる前。ADR-0075)。写せなくても続ける。
fn keep_history(env: &crate::jobs::JobEnv, path: &Path, limits: Option<HistoryLimits>) {
    if let Some(l) = limits
        && env.fs.exists(path)
    {
        let _ = crate::history::keep(
            env.fs.as_ref(),
            &env.history,
            path,
            l,
            crate::history::now_ms(),
        );
    }
}

/// `.gitignore` の末尾に1行足す (改行は今のファイルに合わせる)。
fn append_ignore(
    fs: &dyn evo_platform::FileSystem,
    workdir: &Path,
    line: &str,
) -> Result<(), String> {
    // 終わりの空白は名前の一部のことがある (`\ ` と書く)
    let line = line.trim_matches(['\r', '\n']);
    if line.is_empty() {
        return Ok(());
    }
    let path = workdir.join(".gitignore");
    let old = if fs.exists(&path) {
        evo_platform::read_file(fs, &path, 4 * 1024 * 1024)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| ".gitignore is too large".to_string())?
    } else {
        Vec::new()
    };
    let eol: &[u8] = if old.windows(2).any(|w| w == b"\r\n") {
        b"\r\n"
    } else {
        b"\n"
    };
    // もう同じ行があれば足さない
    if String::from_utf8_lossy(&old)
        .lines()
        .any(|l| l.trim_end() == line.trim_end())
    {
        return Ok(());
    }
    let mut new = old;
    if !new.is_empty() && !new.ends_with(b"\n") {
        new.extend_from_slice(eol);
    }
    new.extend_from_slice(line.as_bytes());
    new.extend_from_slice(eol);
    crate::util::write_atomic(fs, &path, &new, false, false).map_err(|e| e.to_string())
}

/// v0.6 の Git の操作 (04 §10.7)。
pub fn run(
    env: &crate::jobs::JobEnv,
    git: &Git,
    workdir: &Path,
    git_dir: &Path,
    cmd: &GitCmd,
    progress: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<GitReply, GitError> {
    let done = |r: evo_vcs::Result<String>| r.map(GitReply::Done).map_err(error);
    match cmd {
        GitCmd::Branches => git
            .branches(workdir)
            .map(|v| {
                GitReply::Branches(
                    v.into_iter()
                        .map(|b| GitBranch {
                            name: b.name,
                            remote: b.remote,
                            current: b.current,
                            ahead_behind: b.ahead_behind,
                            date: b.date,
                            subject: b.subject,
                        })
                        .collect(),
                )
            })
            .map_err(error),
        GitCmd::BranchCreate { name, start } => {
            done(git.branch_create(workdir, name, start.as_deref(), true))
        }
        GitCmd::Switch {
            name,
            remote,
            stash,
        } => {
            if *stash {
                git.stash_push(workdir, &format!("evoeditor: switch to {name}"), false)
                    .map_err(error)?;
            }
            done(git.switch(workdir, name, *remote))
        }
        GitCmd::BranchRename { old, new } => done(git.branch_rename(workdir, old, new)),
        GitCmd::BranchDelete { name, force } => done(git.branch_delete(workdir, name, *force)),
        GitCmd::RemoteBranchDelete { remote, branch } => {
            done(git.remote_branch_delete(workdir, remote, branch, progress, cancel))
        }
        GitCmd::Pull(mode) => {
            let m = match mode {
                GitPullMode::Default => evo_vcs::PullMode::Default,
                GitPullMode::Merge => evo_vcs::PullMode::Merge,
                GitPullMode::Rebase => evo_vcs::PullMode::Rebase,
            };
            done(git.pull(workdir, m, progress, cancel))
        }
        GitCmd::PushForce => done(git.push_force(workdir, progress, cancel)),
        GitCmd::Merge { branch, mode } => {
            let m = match mode {
                GitMergeMode::Default => evo_vcs::MergeMode::Default,
                GitMergeMode::NoFf => evo_vcs::MergeMode::NoFf,
                GitMergeMode::Squash => evo_vcs::MergeMode::Squash,
            };
            done(git.merge(workdir, branch, m))
        }
        GitCmd::Continue(op) => done(git.op_continue(workdir, vcs_operation(*op))),
        GitCmd::Abort(op) => done(git.op_abort(workdir, vcs_operation(*op))),
        GitCmd::Skip(op) => done(git.op_skip(workdir, vcs_operation(*op))),
        GitCmd::StashPush { message, untracked } => {
            done(git.stash_push(workdir, message, *untracked))
        }
        GitCmd::Stashes => git
            .stashes(workdir)
            .map(|v| {
                GitReply::Stashes(
                    v.into_iter()
                        .map(|s| GitStash {
                            name: s.name,
                            date: s.date,
                            message: s.message,
                        })
                        .collect(),
                )
            })
            .map_err(error),
        GitCmd::StashApply { name, pop } => done(git.stash_apply(workdir, name, *pop)),
        GitCmd::StashDrop(name) => done(git.stash_drop(workdir, name)),
        GitCmd::Discard {
            paths,
            staged,
            untracked,
            history,
        } => {
            for p in paths.iter().chain(untracked) {
                keep_history(env, p, *history);
            }
            let out = git.discard(workdir, paths, *staged).map_err(error)?;
            // ステージした新しいファイルは、index から外してからごみ箱へ送る (04 §10.7.2)
            if *staged {
                for p in untracked {
                    git.unstage_path(workdir, p).map_err(error)?;
                }
            }
            let mut failed = Vec::new();
            for p in untracked {
                if env.fs.trash(p).is_err() {
                    failed.push(p.display().to_string());
                }
            }
            if failed.is_empty() {
                Ok(GitReply::Done(out))
            } else {
                Err(GitError::Other(format!(
                    "not moved to trash: {}",
                    failed.join(", ")
                )))
            }
        }
        GitCmd::Untracked => git.untracked(workdir).map(GitReply::Paths).map_err(error),
        GitCmd::Clean { paths, remove } => {
            let mut left = Vec::new();
            for p in paths {
                let r = if *remove {
                    env.fs.remove_all(p)
                } else if env.fs.can_trash(p) {
                    env.fs.trash(p)
                } else {
                    left.push(p.clone());
                    continue;
                };
                if r.is_err() {
                    left.push(p.clone());
                }
            }
            Ok(GitReply::Paths(left))
        }
        GitCmd::StageFile(p) => git
            .stage_path(workdir, p)
            .map(|()| GitReply::Done(String::new()))
            .map_err(error),
        GitCmd::UnstageFile(p) => git
            .unstage_path(workdir, p)
            .map(|()| GitReply::Done(String::new()))
            .map_err(error),
        GitCmd::StageText {
            path,
            text,
            encoding,
            bom,
        } => git
            .stage_content(workdir, path, &encoded(text, *encoding, *bom)?)
            .map(|()| GitReply::Done(String::new()))
            .map_err(error),
        GitCmd::Commit {
            message,
            verify,
            amend,
        } => done(git.commit_with(workdir, message, *verify, *amend)),
        GitCmd::Fetch { prune } => done(git.fetch_with(workdir, *prune, progress, cancel)),
        GitCmd::Push { set_upstream } => done(git.push(workdir, *set_upstream, progress, cancel)),
        GitCmd::StageAll => done(git.stage_all(workdir)),
        GitCmd::UnstageAll => done(git.unstage_all(workdir)),
        GitCmd::StagePaths(paths) => done(git.stage_paths(workdir, paths)),
        GitCmd::UnstagePaths(paths) => done(git.unstage_paths(workdir, paths)),
        GitCmd::HeadMessage => git
            .head_message(workdir)
            .map(|m| GitReply::Message(m, git.head_pushed(workdir)))
            .map_err(error),
        GitCmd::GitFileMessage(name) => Ok(GitReply::Message(
            Git::git_file_message(git_dir, name).unwrap_or_default(),
            false,
        )),
        GitCmd::ShowCommit(rev) => git
            .show_commit(workdir, rev)
            .map(|c| {
                GitReply::Commit(Box::new(GitCommitInfo {
                    hash: c.hash,
                    author: c.author,
                    date: c.date,
                    parents: c.parents,
                    message: c.message,
                    files: c.files,
                }))
            })
            .map_err(error),
        GitCmd::Blobs {
            path,
            left,
            right,
            encoding,
        } => {
            let read = |rev: &str| -> Result<Text, GitError> {
                let b = git.blob_at(workdir, rev, path).map_err(error)?;
                Ok(decoded(b, *encoding))
            };
            Ok(GitReply::Texts(read(left)?, read(right)?))
        }
        GitCmd::TakeSide {
            path,
            ours,
            history,
        } => {
            keep_history(env, path, *history);
            done(git.checkout_side(workdir, path, *ours))
        }
        GitCmd::Resolve { path, keep } => done(git.resolve(workdir, path, *keep)),
        GitCmd::SetUpstream(upstream) => done(git.set_upstream(workdir, upstream)),
        GitCmd::Ignore { line, untrack } => {
            append_ignore(env.fs.as_ref(), workdir, line).map_err(GitError::Other)?;
            if let Some(p) = untrack {
                git.untrack(workdir, p).map_err(error)?;
            }
            Ok(GitReply::Done(String::new()))
        }
        GitCmd::IsTracked(p) => Ok(GitReply::Bool(git.is_tracked(workdir, p))),
        GitCmd::Log {
            file,
            filter,
            limit,
        } => {
            let f = evo_vcs::LogFilter {
                message: filter.message.clone(),
                author: filter.author.clone(),
                path: filter.path.clone(),
            };
            git.log(workdir, file.as_deref(), &f, *limit)
                .map(|v| GitReply::Log(log_lines(v)))
                .map_err(error)
        }
        GitCmd::SwitchDetach(rev) => done(git.switch_detach(workdir, rev)),
        GitCmd::Compare {
            left,
            right,
            three_dot,
        } => {
            if *three_dot {
                let base = git.merge_base(workdir, left, right).map_err(error)?;
                let files = git
                    .name_status(workdir, &[&format!("{left}...{right}")])
                    .map_err(error)?;
                Ok(GitReply::Files(files, Some(base)))
            } else {
                git.name_status(workdir, &[left.as_str(), right.as_str()])
                    .map(|f| GitReply::Files(f, None))
                    .map_err(error)
            }
        }
        GitCmd::Blame {
            path,
            text,
            encoding,
            bom,
            ..
        } => {
            let content = encoded(text, *encoding, *bom)?;
            git.blame(workdir, path, &content)
                .map(|v| {
                    GitReply::Blame(
                        v.into_iter()
                            .map(|b| GitBlameLine {
                                hash: b.hash,
                                author: b.author,
                                date: b.date,
                                summary: b.summary,
                            })
                            .collect(),
                    )
                })
                .map_err(error)
        }
        GitCmd::Tags => git
            .tags(workdir)
            .map(|v| {
                GitReply::Tags(
                    v.into_iter()
                        .map(|t| GitTag {
                            name: t.name,
                            hash: t.hash,
                            date: t.date,
                            annotated: t.annotated,
                            subject: t.subject,
                        })
                        .collect(),
                )
            })
            .map_err(error),
        GitCmd::TagCreate {
            name,
            message,
            target,
        } => done(git.tag_create(workdir, name, message.as_deref(), target.as_deref())),
        GitCmd::TagDelete(name) => done(git.tag_delete(workdir, name)),
        GitCmd::TagPush(name) | GitCmd::TagDeleteRemote(name) => {
            let Some(remote) = git.default_remote(workdir).map_err(error)? else {
                return Err(GitError::NoRemote);
            };
            if matches!(cmd, GitCmd::TagPush(_)) {
                done(git.tag_push(workdir, &remote, name, progress, cancel))
            } else {
                done(git.tag_delete_remote(workdir, &remote, name, progress, cancel))
            }
        }
        GitCmd::Remotes => git
            .remotes(workdir)
            .map(|v| {
                GitReply::Remotes(
                    v.into_iter()
                        .map(|r| GitRemote {
                            name: r.name,
                            fetch_url: evo_vcs::url_for_display(&r.fetch_url),
                            push_url: r.push_url.as_deref().map(evo_vcs::url_for_display),
                        })
                        .collect(),
                )
            })
            .map_err(error),
        GitCmd::RemoteAdd { name, url } => done(git.remote_add(workdir, name, url)),
        GitCmd::RemoteRemove(name) => done(git.remote_remove(workdir, name)),
        GitCmd::RemoteRename { old, new } => done(git.remote_rename(workdir, old, new)),
        GitCmd::RemoteSetUrl { name, url } => done(git.remote_set_url(workdir, name, url)),
        GitCmd::FetchAll { prune } => done(git.fetch_all(workdir, *prune, progress, cancel)),
        GitCmd::Clone { url, name, mode } => {
            let m = match mode {
                GitCloneMode::Full => evo_vcs::CloneMode::Full,
                GitCloneMode::Blobless => evo_vcs::CloneMode::Blobless,
                GitCloneMode::Sparse => evo_vcs::CloneMode::Sparse,
            };
            git.clone_with(workdir, url, name, m, progress, cancel)
                .map(|p| GitReply::Paths(vec![p]))
                .map_err(error)
        }
        GitCmd::Init => done(git.init(workdir)),
        GitCmd::SubmoduleUpdate => done(git.submodule_update(workdir, progress, cancel)),
        GitCmd::SubmoduleAdd { url, path } => {
            done(git.submodule_add(workdir, url, path, progress, cancel))
        }
        GitCmd::Identity => {
            let (n, e) = git.identity(workdir);
            Ok(GitReply::Identity(n, e))
        }
        GitCmd::SetIdentity {
            name,
            email,
            global,
        } => done(git.set_identity(workdir, name, email, *global)),
        GitCmd::Pushed(base) => Ok(GitReply::Pushed(git.range_pushed(workdir, base))),
        GitCmd::Rebase(onto) => done(git.rebase(workdir, onto)),
        GitCmd::RebaseTodo(base) => {
            let list = git.rebase_todo(workdir, base).map_err(error)?;
            let pushed = git.range_pushed(workdir, base);
            Ok(GitReply::Todo(
                list.into_iter()
                    .map(|t| GitTodo {
                        hash: t.hash,
                        subject: t.subject,
                    })
                    .collect(),
                pushed,
            ))
        }
        GitCmd::RebaseInteractive { base, todo } => {
            let exe = env
                .self_exe
                .clone()
                .ok_or_else(|| GitError::Other("evoeditor executable not found".into()))?;
            // 直した予定を .git の中に書き、git から evoeditor 自身に写させる (04 §10.7.6)
            let file = git_dir.join("evoeditor-rebase-todo");
            std::fs::write(&file, todo).map_err(|e| GitError::Other(e.to_string()))?;
            let r = git.rebase_interactive(workdir, base, &file, &exe);
            let _ = std::fs::remove_file(&file);
            done(r)
        }
        GitCmd::RebaseStop => {
            let stop = Git::rebase_stop(git_dir).map(|s| (s.word, s.hash));
            let msg = git.head_message(workdir).unwrap_or_default();
            Ok(GitReply::RebaseStop(stop, msg))
        }
        GitCmd::RewordContinue(subject) => done(git.reword_continue(workdir, subject)),
        GitCmd::CherryPick(rev) => done(git.cherry_pick(workdir, rev)),
        GitCmd::Revert(rev) => done(git.revert(workdir, rev)),
        GitCmd::Reset { mode, rev, history } => {
            let m = match mode {
                GitResetMode::Soft => evo_vcs::ResetMode::Soft,
                GitResetMode::Mixed => evo_vcs::ResetMode::Mixed,
                GitResetMode::Hard => evo_vcs::ResetMode::Hard,
            };
            if *mode == GitResetMode::Hard {
                // 捨てる前にローカルの履歴に写す (ADR-0075)
                for p in git.reset_touched(workdir, rev).map_err(error)? {
                    keep_history(env, &p, *history);
                }
            }
            done(git.reset(workdir, m, rev))
        }
        GitCmd::Reflog(limit) => git
            .reflog(workdir, *limit)
            .map(|v| GitReply::Log(log_lines(v)))
            .map_err(error),
        GitCmd::Worktrees => git
            .worktrees(workdir)
            .map(|v| {
                GitReply::Worktrees(
                    v.into_iter()
                        .map(|w| GitWorktree {
                            path: w.path,
                            branch: w.branch,
                            hash: w.hash,
                            main: w.main,
                            current: w.current,
                            locked: w.locked,
                            missing: w.missing,
                        })
                        .collect(),
                )
            })
            .map_err(error),
        GitCmd::WorktreeAdd {
            path,
            branch,
            start,
        } => done(git.worktree_add(workdir, path, branch, start.as_deref())),
        GitCmd::WorktreeChanges(path) => {
            let st = git.status(path).map_err(error)?;
            let mut v: Vec<_> = st
                .staged
                .into_iter()
                .chain(st.unstaged)
                .map(|c| c.path)
                .collect();
            v.sort();
            v.dedup();
            Ok(GitReply::Paths(v))
        }
        GitCmd::WorktreeRemove { path, remove } => {
            if *remove {
                git.worktree_remove(workdir, path).map_err(error)?;
                return Ok(GitReply::Bool(true));
            }
            if !env.fs.can_trash(path) {
                return Ok(GitReply::Bool(false));
            }
            // フォルダをごみ箱へ送ってから、git の記録を片付ける (ADR-0075)
            env.fs
                .trash(path)
                .map_err(|e| GitError::Other(e.to_string()))?;
            git.worktree_prune(workdir).map_err(error)?;
            Ok(GitReply::Bool(true))
        }
        GitCmd::WorktreePrune => done(git.worktree_prune(workdir)),
        GitCmd::WorktreeLock { path, lock } => done(git.worktree_lock(workdir, path, *lock)),
        GitCmd::Bisect => git.bisect(workdir, git_dir).map(bisect).map_err(error),
        GitCmd::BisectStart { bad, good } => git
            .bisect_start(workdir, git_dir, bad, good)
            .map(bisect)
            .map_err(error),
        GitCmd::BisectMark(mark) => {
            let m = match mark {
                GitBisectMark::Good => evo_vcs::BisectMark::Good,
                GitBisectMark::Bad => evo_vcs::BisectMark::Bad,
                GitBisectMark::Skip => evo_vcs::BisectMark::Skip,
            };
            git.bisect_mark(workdir, git_dir, m)
                .map(bisect)
                .map_err(error)
        }
        GitCmd::FormatPatch { range, dir } => git
            .format_patch(workdir, git_dir, range, dir)
            .map(GitReply::Paths)
            .map_err(error),
        GitCmd::DiffPatch { source, file } => {
            let s = match source {
                GitPatchSource::Staged => evo_vcs::PatchSource::Staged,
                GitPatchSource::Unstaged => evo_vcs::PatchSource::Unstaged,
                GitPatchSource::Both => evo_vcs::PatchSource::Both,
            };
            git.diff_patch(workdir, s, file)
                .map(GitReply::Bool)
                .map_err(error)
        }
        GitCmd::PatchInfo(file) => git
            .patch_info(workdir, file)
            .map(|i| {
                GitReply::Patch(GitPatchInfo {
                    mail: i.mail,
                    commits: i.commits,
                    files: i.files,
                })
            })
            .map_err(error),
        GitCmd::PatchApply { file, three_way } => done(git.patch_apply(workdir, file, *three_way)),
        GitCmd::PatchAm(file) => done(git.patch_am(workdir, git_dir, file)),
        GitCmd::Sparse => git
            .sparse(workdir)
            .map(|s| {
                GitReply::Sparse(GitSparse {
                    dirs: s.dirs,
                    chosen: s.chosen,
                    patterns: s.patterns,
                })
            })
            .map_err(error),
        GitCmd::SparseIgnored(chosen) => git
            .sparse_ignored(workdir, chosen)
            .map(GitReply::Paths)
            .map_err(error),
        GitCmd::SparseSet(chosen) => done(git.sparse_set(workdir, chosen)),
        GitCmd::SparseDisable => done(git.sparse_disable(workdir)),
        GitCmd::Lfs => git
            .lfs(workdir)
            .map(|l| {
                GitReply::Lfs(Box::new(GitLfs {
                    patterns: l.patterns,
                    files: l
                        .files
                        .into_iter()
                        .map(|f| GitLfsFile {
                            path: f.path,
                            downloaded: f.downloaded,
                            size: f.size,
                        })
                        .collect(),
                    locks: lfs_locks(l.locks),
                    installed: l.installed,
                }))
            })
            .map_err(error),
        GitCmd::LfsLocks => git
            .lfs_locks(workdir, progress, cancel)
            .map(|v| GitReply::LfsLocks(lfs_locks(v)))
            .map_err(error),
        GitCmd::LfsLock { path, lock, force } => {
            done(git.lfs_lock(workdir, path, *lock, *force, progress, cancel))
        }
        GitCmd::LfsTrack { pattern, on } => done(git.lfs_track(workdir, pattern, *on)),
        GitCmd::LfsPull => done(git.lfs_pull(workdir, progress, cancel)),
        GitCmd::LfsPrune => done(git.lfs_prune(workdir, progress, cancel)),
        GitCmd::LfsInstall => done(git.lfs_install(workdir)),
    }
}

fn log_commit(c: evo_vcs::LogCommit) -> GitLogCommit {
    GitLogCommit {
        hash: c.hash,
        author: c.author,
        date: c.date,
        refs: c.refs,
        subject: c.subject,
    }
}

fn log_lines(v: Vec<evo_vcs::LogLine>) -> Vec<GitLogLine> {
    v.into_iter()
        .map(|l| GitLogLine {
            graph: l.graph,
            commit: l.commit.map(log_commit),
        })
        .collect()
}

fn bisect(b: Option<evo_vcs::Bisect>) -> GitReply {
    let mark = |m| match m {
        evo_vcs::BisectMark::Good => GitBisectMark::Good,
        evo_vcs::BisectMark::Bad => GitBisectMark::Bad,
        evo_vcs::BisectMark::Skip => GitBisectMark::Skip,
    };
    GitReply::Bisect(b.map(|b| {
        Box::new(GitBisect {
            ready: b.ready,
            commits: b
                .commits
                .into_iter()
                .map(|c| GitBisectCommit {
                    commit: log_commit(c.commit),
                    mark: c.mark.map(mark),
                    current: c.current,
                })
                .collect(),
            total: b.total,
            steps: b.steps,
            found: b.found.map(log_commit),
            only_skipped: b.only_skipped,
        })
    }))
}

fn lfs_locks(v: Vec<evo_vcs::LfsLock>) -> Vec<GitLfsLock> {
    v.into_iter()
        .map(|l| GitLfsLock {
            path: l.path,
            owner: l.owner,
            ours: l.ours,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_eol_follows_the_text() {
        let crlf = Text::from_str("a\r\nb\r\n");
        let lf = Text::from_str("a\nb\n");
        let s = |t: Text| t.to_string_lossless();
        assert_eq!(s(match_eol(crlf.clone(), &lf)), "a\nb\n");
        assert_eq!(s(match_eol(lf.clone(), &crlf)), "a\r\nb\r\n");
        assert_eq!(s(match_eol(crlf.clone(), &crlf)), "a\r\nb\r\n");
        // 本文の改行が混ざっているとき、改行がないときはそのまま
        let mixed = Text::from_str("a\r\nb\n");
        assert_eq!(s(match_eol(crlf.clone(), &mixed)), "a\r\nb\r\n");
        assert_eq!(s(match_eol(crlf, &Text::from_str("a"))), "a\r\nb\r\n");
    }

    #[test]
    fn ignore_lines_keep_escaped_spaces() {
        let fs = evo_testkit::FakeFs::new();
        let dir = std::path::PathBuf::from(if cfg!(windows) { r"C:\w" } else { "/w" });
        fs.mkdir(&dir);
        for line in ["a\\ ", "a\\ \n", "b"] {
            append_ignore(&fs, &dir, line).unwrap();
        }
        let got = fs.get(dir.join(".gitignore")).unwrap();
        assert_eq!(String::from_utf8(got).unwrap(), "a\\ \nb\n");
    }
}

//! Git の操作の流れ (04 §10.6.1、ADR-0092)。git の結果は試験が手で返す。

mod common;

use common::{H, git_repo as repo, job_of, loaded, path};
use evo_core::CoreEffect;
use evo_core::jobs::{
    GitChange, GitChangeKind, GitCmd, GitError, GitHead, GitInfo, GitLogFilter, GitReply, JobKind,
    JobOutcome, JobRequest,
};
use evo_ui::{StatusItem, Value};

/// 出た Git の操作。
fn ran(out: &[CoreEffect], f: impl Fn(&GitCmd) -> bool) -> Option<JobRequest> {
    job_of(
        out,
        |k| matches!(k, JobKind::GitRun { cmd, .. } if f(cmd.as_ref())),
    )
}

fn answer(h: &mut H, job: &JobRequest, r: Result<GitReply, GitError>) -> Vec<CoreEffect> {
    h.done(job, JobOutcome::GitRan(r))
}

fn notice(h: &H) -> String {
    h.notice().map(|m| m.id).unwrap_or_default()
}

/// コミットすると、メッセージの文書を閉じ、開いている履歴の一覧を読み直す。
#[test]
fn commit_closes_the_message_and_reloads_the_log() {
    let mut h = repo();
    let out = h.cmd("git.log");
    let log = ran(&out, |c| matches!(c, GitCmd::Log { .. })).expect("履歴");
    answer(&mut h, &log, Ok(GitReply::Log(Vec::new())));
    h.cmd("git.commit");
    h.typ("second");
    let tabs = h.core.shell().panes[0].tabs.len();
    let out = h.cmd("git.commit_confirm");
    let c = ran(&out, |c| {
        matches!(c, GitCmd::Commit { message, verify: true, amend: false } if message == "second\n")
    })
    .expect("コミット");
    let out = answer(&mut h, &c, Ok(GitReply::Done("abc1234".into())));
    assert_eq!(notice(&h), "notice-git-committed");
    assert_eq!(h.core.shell().panes[0].tabs.len(), tabs - 1);
    assert!(
        ran(&out, |c| matches!(
            c,
            GitCmd::Log { filter, .. } if *filter == GitLogFilter::default()
        ))
        .is_some(),
        "履歴を読み直す"
    );
}

/// コミットできなかったら、メッセージの文書は残す。
#[test]
fn failed_commit_keeps_the_message() {
    for (e, id) in [
        (GitError::NothingStaged, "notice-git-nothing-staged"),
        (GitError::NoIdentity, "notice-git-no-identity"),
        (GitError::Locked, "notice-git-locked"),
        (GitError::Conflicts, "notice-git-conflicts"),
        (GitError::Other("hook".into()), "notice-git-failed"),
    ] {
        let mut h = repo();
        h.cmd("git.commit");
        h.typ("m");
        let out = h.cmd("git.commit_confirm");
        let c = ran(&out, |c| matches!(c, GitCmd::Commit { .. })).unwrap();
        answer(&mut h, &c, Err(e));
        assert_eq!(notice(&h), id);
        assert!(h.text().starts_with('m'), "{id}: {:?}", h.text());
    }
}

/// ファイルのステージは、状態だけを読み直し、開いている履歴は読み直さない。
#[test]
fn stage_rereads_only_the_status() {
    let mut h = repo();
    let out = h.cmd("git.log");
    let log = ran(&out, |c| matches!(c, GitCmd::Log { .. })).unwrap();
    answer(&mut h, &log, Ok(GitReply::Log(Vec::new())));
    h.cmd("tab.previous");
    let out = h.cmd("git.stage");
    let s = ran(
        &out,
        |c| matches!(c, GitCmd::StageFile(p) if *p == path("a.txt")),
    )
    .expect("ステージ");
    let out = answer(&mut h, &s, Ok(GitReply::Done(String::new())));
    assert!(job_of(&out, |k| matches!(k, JobKind::GitStatus(_))).is_some());
    assert!(ran(&out, |_| true).is_none(), "一覧は読み直さない");
}

/// fetch と push は1つずつで、進み具合を状態表示に出す。upstream がなければ尋ねる。
#[test]
fn fetch_and_push_run_one_at_a_time() {
    let mut h = repo();
    let out = h.cmd("git.fetch");
    let fetch = ran(&out, |c| matches!(c, GitCmd::Fetch { .. })).expect("fetch");
    assert!(
        h.core
            .shell()
            .status
            .iter()
            .any(|s| matches!(s, StatusItem::Job(m) if m.id == "status-git-fetching"))
    );
    let out = h.cmd("git.push");
    assert!(ran(&out, |_| true).is_none());
    assert_eq!(notice(&h), "notice-git-remote-busy");
    answer(&mut h, &fetch, Ok(GitReply::Done(String::new())));
    assert_eq!(notice(&h), "notice-git-fetched");

    let out = h.cmd("git.push");
    let push = ran(&out, |c| {
        matches!(
            c,
            GitCmd::Push {
                set_upstream: false
            }
        )
    })
    .expect("push");
    answer(&mut h, &push, Err(GitError::NoUpstream("main".into())));
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-git-set-upstream")
    );
    let out = h.choose(0);
    let push = ran(&out, |c| matches!(c, GitCmd::Push { set_upstream: true })).expect("push");
    answer(&mut h, &push, Err(GitError::Other("denied".into())));
    assert_eq!(notice(&h), "notice-git-push-failed");
}

/// 日本語の行がある競合のファイルを開き、選び、書き足せる (v0.6.24、ADR-0106)。
#[test]
fn a_conflicted_file_with_japanese_lines_opens() {
    let mut h = repo();
    let out = h.cmd("git.stage");
    let s = ran(&out, |c| matches!(c, GitCmd::StageFile(_))).expect("ステージ");
    let out = answer(&mut h, &s, Ok(GitReply::Done(String::new())));
    let st = job_of(&out, |k| matches!(k, JobKind::GitStatus(_))).expect("状態を求める");
    h.done(
        &st,
        JobOutcome::GitStatus(Ok(GitInfo {
            head: GitHead::Branch("main".into()),
            ahead_behind: None,
            staged: Vec::new(),
            unstaged: vec![GitChange {
                path: path("b.txt"),
                kind: GitChangeKind::Conflicted,
            }],
            operation: None,
            conflict_deleted: Default::default(),
            submodules: Vec::new(),
        })),
    );
    let arg = Value::object([(
        "path",
        Value::from(path("b.txt").to_string_lossy().as_ref()),
    )]);
    let out = h.cmd_args("file.open", arg);
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("読み込み");
    h.done(
        &load,
        loaded("はじめの行\n<<<<<<< HEAD\n今の側の行\n=======\n取り込む側の行\n>>>>>>> 枝\n終わりの行\n"),
    );
    // フォルダを開いた後なので、ツリーから本文へ移る
    h.cmd("view.focus_next");
    h.typ("追記");
    h.cmd("conflict.next");
    h.cmd("conflict.take_theirs");
    assert_eq!(h.text(), "追記はじめの行\n取り込む側の行\n終わりの行\n");
}

//! タスク、外部コマンド、末尾を追う、標準入力 (v0.6.16。ADR-0096) の Core の試験。
//!
//! 子プロセスとファイルの代わりに、ジョブの結果を手で返す。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use evo_core::encoding::TextEncoding;
use evo_core::filter::{FilterFailure, FilterRequest};
use evo_core::follow::{FollowStep, FollowText};
use evo_core::jobs::{
    FileRecord, JobKind, JobOutcome, JobRequest, LoadError, Saved, ServiceEffect, ServiceEvent,
    StdinRead,
};
use evo_core::locate::Target;
use evo_core::settings::Settings;
use evo_core::tasks::{TaskChunk, TaskEnd, TaskItem, TaskSpec};
use evo_core::{CoreEffect, CoreEvent, ReadOnly};
use evo_ui::{Event, KeyCode, Modifiers, Value};

const NONE: Modifiers = Modifiers::NONE;

fn s(v: &str) -> Value {
    Value::String(v.to_owned())
}

/// `a.txt` を開き、フォルダ `/w` も開いて信頼した状態。
fn trusted(text: &str) -> H {
    let mut h = H::opened(Settings::default(), "a.txt", text);
    h.core.set_trust_list(vec![path("")]);
    let root = path("").to_string_lossy().into_owned();
    h.cmd_args("file.open_folder", Value::object([("path", s(&root))]));
    if h.core.shell().tree.is_some_and(|t| t.focused) {
        h.key(KeyCode::Esc, NONE);
    }
    h
}

fn partial(h: &mut H, j: &JobRequest, outcome: JobOutcome) {
    h.send(CoreEvent::Service(ServiceEvent::Partial {
        id: j.id,
        outcome,
    }));
}

fn cancels(out: &[CoreEffect], j: &JobRequest) -> bool {
    out.iter()
        .any(|e| matches!(e, CoreEffect::Service(ServiceEffect::CancelJob(id)) if *id == j.id))
}

// ---- 外部コマンド ----

fn filter(h: &mut H, command: &str) -> (JobRequest, FilterRequest) {
    let out = h.cmd_args(
        "edit.filter_command",
        Value::object([("command", s(command))]),
    );
    filter_job(&out).expect("外部コマンドに通す")
}

fn filter_job(out: &[CoreEffect]) -> Option<(JobRequest, FilterRequest)> {
    let j = job_of(out, |k| matches!(k, JobKind::Filter(_)))?;
    let JobKind::Filter(r) = j.kind.clone() else {
        unreachable!()
    };
    Some((j, *r))
}

fn filtered(texts: &[&str]) -> JobOutcome {
    JobOutcome::Filtered(Ok(texts.iter().map(|t| (*t).to_owned()).collect()))
}

#[test]
fn a_filter_replaces_the_selections_in_one_undo_step() {
    let mut h = trusted("b a\nd c\n");
    h.select(&[(0, 3), (4, 7)]);
    let (j, r) = filter(&mut h, " sort ");
    assert_eq!(r.shell.command, "sort");
    assert_eq!(r.shell.dir, path(""));
    assert_eq!(r.shell.file, Some(path("a.txt")));
    assert_eq!(r.parts, [0..3, 4..7]);
    h.done(&j, filtered(&["a", "ccc c"]));
    // 置き換えた所を選んだままにする
    assert_eq!(h.marked(), "<a>\n<ccc c>\n");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "b a\nd c\n");
    assert!(!h.modified());
}

#[test]
fn without_a_selection_the_whole_text_is_filtered() {
    let mut h = trusted("b\na\nc\n");
    h.select(&[(4, 4)]);
    let (j, r) = filter(&mut h, "sort");
    assert_eq!(r.parts, vec![0..6]);
    h.done(&j, filtered(&["a\nb\nc\n"]));
    // 同じ行に残る
    assert_eq!(h.marked(), "a\nb\n|c\n");
}

#[test]
fn a_failed_or_late_filter_leaves_the_text_alone() {
    let mut h = trusted("b\na\n");
    for (r, id) in [
        (
            Err(FilterFailure::Exit {
                code: Some(2),
                stderr: "bad".into(),
            }),
            "notice-filter-exit-reason",
        ),
        (Err(FilterFailure::TooLarge), "notice-filter-too-large"),
        (
            Err(FilterFailure::Start("x".into())),
            "notice-command-start-failed",
        ),
        (Ok(vec!["b\na\n".to_owned()]), "notice-filter-same"),
    ] {
        h.key(KeyCode::Esc, NONE);
        let (j, _) = filter(&mut h, "x");
        h.done(&j, JobOutcome::Filtered(r));
        assert_eq!(h.notice().expect(id).id, id);
        assert_eq!(h.text(), "b\na\n");
        assert!(!h.modified());
    }
    // 待っている間に編集したら、置き換えない
    let (j, _) = filter(&mut h, "sort");
    h.typ("x");
    h.done(&j, filtered(&["a\nb\n"]));
    assert_eq!(h.notice().unwrap().id, "notice-filter-changed");
    assert_eq!(h.text(), "xb\na\n");
}

#[test]
fn only_one_filter_runs_and_it_can_be_stopped() {
    let mut h = trusted("b\na\n");
    let (j, _) = filter(&mut h, "sort");
    let out = h.cmd_args("edit.filter_command", Value::object([("command", s("x"))]));
    assert!(filter_job(&out).is_none());
    assert_eq!(h.notice().unwrap().id, "notice-filter-busy");
    h.key(KeyCode::Esc, NONE);
    let out = h.cmd("task.stop");
    assert!(cancels(&out, &j));
    h.done(&j, JobOutcome::Cancelled);
    assert_eq!(h.notice().unwrap().id, "notice-filter-stopped");
    h.cmd("task.stop");
    assert_eq!(h.notice().unwrap().id, "notice-task-not-running");
}

#[test]
fn the_command_field_remembers_and_asks_for_trust() {
    let mut h = H::opened(Settings::default(), "a.txt", "b\na\n");
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('|'), NONE);
    if h.core.shell().input.is_none() {
        h.cmd("edit.filter_command");
    }
    h.typ("sort");
    let out = h.key(KeyCode::Enter, NONE);
    // 信頼していないフォルダでは、先に尋ねる
    assert!(filter_job(&out).is_none());
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-trust"));
    let out = h.choose(0);
    let (j, _) = filter_job(&out).expect("信頼したら動かす");
    h.done(&j, filtered(&["a\nb\n"]));
    assert_eq!(h.text(), "a\nb\n");
    // ↑ で前のコマンド
    h.cmd("edit.filter_command");
    h.key(KeyCode::Up, NONE);
    let out = h.key(KeyCode::Enter, NONE);
    assert_eq!(filter_job(&out).expect("動かす").1.shell.command, "sort");
}

// ---- タスク ----

fn task_job(out: &[CoreEffect]) -> Option<(JobRequest, TaskSpec)> {
    let j = job_of(out, |k| matches!(k, JobKind::RunTask(_)))?;
    let JobKind::RunTask(spec) = j.kind.clone() else {
        unreachable!()
    };
    Some((j, *spec))
}

fn run(h: &mut H, command: &str) -> JobRequest {
    let out = h.cmd_args("task.run_command", Value::object([("command", s(command))]));
    task_job(&out).expect("動かす").0
}

fn chunk(text: &str, tail: &str, targets: &[(usize, &str, usize)]) -> JobOutcome {
    JobOutcome::TaskOutput(TaskChunk {
        text: text.into(),
        tail: tail.into(),
        targets: targets
            .iter()
            .map(|(row, file, line)| {
                let t = Target {
                    path: path(file),
                    line: *line,
                    column: Some(2),
                };
                (*row, t)
            })
            .collect(),
        ticket: Arc::new(()),
    })
}

fn ended(code: i32) -> JobOutcome {
    JobOutcome::TaskEnded(TaskEnd {
        code: Some(code),
        stopped: false,
        error: None,
        elapsed: Duration::from_millis(1500),
    })
}

fn stopped() -> JobOutcome {
    JobOutcome::TaskEnded(TaskEnd {
        code: None,
        stopped: true,
        error: None,
        elapsed: Duration::ZERO,
    })
}

/// 出力のタブの、頭の2行を除いた本文。
fn output(h: &H) -> String {
    h.text().splitn(3, '\n').nth(2).unwrap_or("").to_owned()
}

fn item(name: &str, command: &str) -> TaskItem {
    TaskItem {
        name: name.into(),
        command: command.into(),
        dir: path(""),
        source: "tasks.toml".into(),
    }
}

#[test]
fn a_task_is_picked_from_the_list_and_the_last_one_comes_first() {
    let mut h = trusted("x\n");
    let list = |h: &mut H| {
        let out = h.cmd("task.run");
        let j = job_of(&out, |k| matches!(k, JobKind::ListTasks { .. })).expect("集める");
        let items = vec![item("build", "make"), item("test", "make test")];
        h.done(&j, JobOutcome::TaskList(items, Vec::new()));
    };
    let labels = |h: &H| -> Vec<String> {
        let p = h.core.shell().palette.expect("枠");
        p.items
            .iter()
            .map(|i| match i.label.args.first() {
                Some((_, evo_ui::MessageArg::Str(v))) => v.clone(),
                _ => i.label.id.clone(),
            })
            .collect()
    };
    list(&mut h);
    assert_eq!(labels(&h), ["build", "test", "task-type-command"]);
    h.typ("tes");
    let out = h.key(KeyCode::Enter, NONE);
    let (j, spec) = task_job(&out).expect("動かす");
    assert_eq!((spec.name.as_str(), spec.root), ("test", path("")));
    h.done(&j, ended(0));
    list(&mut h);
    assert_eq!(labels(&h), ["test", "build", "task-type-command"]);
    h.key(KeyCode::Esc, NONE);
    // 名前で動かす (キーに割り当てられる)
    let out = h.cmd_args("task.run", Value::object([("name", s("build"))]));
    let j = job_of(&out, |k| matches!(k, JobKind::ListTasks { .. })).expect("集める");
    let out = h.done(
        &j,
        JobOutcome::TaskList(vec![item("build", "make")], Vec::new()),
    );
    let (j, _) = task_job(&out).expect("動かす");
    h.done(&j, ended(0));
    let (_, spec) = task_job(&h.cmd("task.rerun")).expect("もう一度");
    assert_eq!(spec.shell.command, "make");
}

#[test]
fn output_is_appended_and_the_unfinished_line_is_replaced() {
    let mut h = trusted("x\n");
    let j = run(&mut h, "make");
    assert_eq!(h.doc().read_only, Some(ReadOnly::TaskOutput));
    assert_eq!(h.text().lines().nth(1), Some("> make"));
    partial(&mut h, &j, chunk("one\n", "50%", &[]));
    assert_eq!(output(&h), "one\n50%");
    partial(&mut h, &j, chunk("", "100%", &[]));
    partial(&mut h, &j, chunk("100%\ntwo\n", "", &[]));
    assert_eq!(output(&h), "one\n100%\ntwo\n");
    // 末尾に付いていく
    assert_eq!(h.sel().primary().head, h.text().len());
    h.done(&j, ended(2));
    assert!(output(&h).starts_with("one\n100%\ntwo\n[Exit code 2 · 1.5s]"));
    // 見ているので、知らせは出さない
    assert!(h.notice().is_none());
    // 閉じるときに保存を尋ねない
    h.cmd("tab.close");
    assert!(h.confirm_message().is_none());
    assert_eq!(h.text(), "x\n");
}

#[test]
fn f4_walks_the_places_in_the_output() {
    let mut h = trusted("1\n2\n3\n");
    let j = run(&mut h, "make");
    partial(
        &mut h,
        &j,
        chunk(
            "a.txt:2\nsame\nagain\nb.txt:3\n",
            "",
            &[(0, "a.txt", 2), (2, "a.txt", 2), (3, "b.txt", 3)],
        ),
    );
    h.done(&j, ended(1));
    let before = h.core.main_document();
    h.key(KeyCode::F(4), NONE);
    assert_eq!(h.doc().path, Some(path("a.txt")));
    assert_eq!(h.sel().primary().head, 3);
    // 同じ場所は飛ばす
    let out = h.key(KeyCode::F(4), NONE);
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("b.txt を開く");
    h.done(&load, loaded("1\n2\n3\n"));
    assert_eq!(h.doc().path, Some(path("b.txt")));
    assert_eq!(h.sel().primary().head, 5);
    h.key(KeyCode::F(4), NONE);
    assert_eq!(h.notice().unwrap().id, "notice-task-last-place");
    h.key(KeyCode::F(4), Modifiers::SHIFT);
    assert_eq!(h.doc().path, Some(path("a.txt")));
    // 出力のタブで Enter
    h.cmd("task.show_output");
    assert_eq!(h.core.main_document(), before);
    // カーソルは、最後に移った行 (3行目) にある
    h.key(KeyCode::Down, NONE);
    h.key(KeyCode::Enter, NONE);
    assert_eq!(h.doc().path, Some(path("b.txt")));
    h.cmd("task.show_output");
    h.key(KeyCode::Up, NONE);
    h.key(KeyCode::Up, NONE);
    h.key(KeyCode::Enter, NONE);
    assert_eq!(h.notice().unwrap().id, "notice-task-no-place");
}

/// 上限を超えたら古い行を捨てるが、頭の2行と、残った行の場所は合ったまま。
#[test]
fn old_output_is_dropped_and_places_still_match() {
    let mut h = trusted("1\n2\n3\n");
    let j = run(&mut h, "make");
    let head: String = h.text().lines().take(2).collect();
    let line = "x".repeat(1023) + "\n";
    for i in 0..12 {
        let mut text = line.repeat(1023);
        text += "a.txt:3\n";
        let at = [(1023, if i == 11 { "a.txt" } else { "old.txt" }, 3)];
        partial(&mut h, &j, chunk(&text, "", &at));
    }
    let t = h.text();
    assert!(t.len() <= evo_core::LARGE_FILE_BYTES, "{}", t.len());
    assert_eq!(t.lines().take(2).collect::<String>(), head);
    assert!(t.ends_with("a.txt:3\n"));
    h.done(&j, ended(0));
    // 最後の場所 (終わりの行の1つ上)
    h.key(KeyCode::Up, NONE);
    h.key(KeyCode::Enter, NONE);
    assert_eq!(h.doc().path, Some(path("a.txt")));
    assert_eq!(h.sel().primary().head, 5);
}

#[test]
fn a_second_task_waits_until_the_first_has_stopped() {
    let mut h = trusted("x\n");
    let first = run(&mut h, "watch");
    let out = h.cmd_args("task.run_command", Value::object([("command", s("make"))]));
    assert!(task_job(&out).is_none());
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-task-running"));
    let out = h.choose(0);
    assert!(cancels(&out, &first));
    assert!(task_job(&out).is_none(), "止まるまで待つ");
    let out = h.done(&first, stopped());
    assert_eq!(task_job(&out).expect("次を動かす").1.name, "make");
}

/// 出力のタブの Esc は、動いていれば止め、終わっていれば閉じる。F5 はもう一度動かす。
#[test]
fn escape_and_f5_work_in_the_output() {
    let mut h = trusted("x\n");
    let j = run(&mut h, "make");
    let out = h.key(KeyCode::Esc, NONE);
    assert!(cancels(&out, &j));
    h.done(&j, stopped());
    assert_eq!(h.doc().read_only, Some(ReadOnly::TaskOutput));
    let out = h.key(KeyCode::F(5), NONE);
    let (j, _) = task_job(&out).expect("もう一度");
    h.done(&j, ended(0));
    h.key(KeyCode::Esc, NONE);
    assert_eq!(h.text(), "x\n");
}

#[test]
fn unsaved_files_are_saved_before_running() {
    let mut h = trusted("x\n");
    h.typ("y");
    let make = || Value::object([("command", s("make"))]);
    let out = h.cmd_args("task.run_command", make());
    assert!(task_job(&out).is_none());
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-task-unsaved"));
    let out = h.choose(0);
    assert!(task_job(&out).is_none(), "保存を待つ");
    let save = job_of(&out, |k| matches!(k, JobKind::Save(_))).expect("保存");
    let saved = Saved {
        record: FileRecord::default(),
        notes: vec![],
    };
    let out = h.done(&save, JobOutcome::Saved(saved));
    let (j, _) = task_job(&out).expect("保存したら動かす");
    h.done(&j, ended(0));
    // 保存せずに動かす
    h.cmd("tab.close");
    h.typ("z");
    h.cmd_args("task.run_command", make());
    assert!(task_job(&h.choose(1)).is_some());
}

#[test]
fn quitting_stops_the_task_first() {
    let mut h = trusted("x\n");
    let j = run(&mut h, "watch");
    let out = h.cmd("app.quit");
    assert!(!has_quit(&out));
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-task-quit"));
    let out = h.choose(0);
    assert!(cancels(&out, &j) && !has_quit(&out));
    let out = h.done(&j, stopped());
    assert!(has_quit(&out));
}

#[test]
fn closing_the_output_stops_the_task_and_tells_nothing_to_a_closed_tab() {
    let mut h = trusted("x\n");
    let j = run(&mut h, "watch");
    let out = h.cmd("tab.close");
    assert!(cancels(&out, &j));
    partial(&mut h, &j, chunk("late\n", "", &[]));
    h.done(&j, stopped());
    assert_eq!(h.text(), "x\n");
    h.cmd("task.show_output");
    assert_eq!(h.notice().unwrap().id, "notice-task-no-output");
}

#[test]
fn an_unseen_task_tells_how_it_ended() {
    let mut h = trusted("x\n");
    for (code, id) in [(0, "notice-task-done"), (1, "notice-task-failed")] {
        let j = run(&mut h, "make");
        h.cmd("tab.previous");
        h.done(&j, ended(code));
        assert_eq!(h.notice().unwrap().id, id);
    }
}

#[test]
fn an_untrusted_folder_is_asked_and_nothing_runs_when_declined() {
    let mut h = H::opened(Settings::default(), "a.txt", "x\n");
    let make = || Value::object([("command", s("make"))]);
    let out = h.cmd_args("task.run_command", make());
    assert!(task_job(&out).is_none());
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-trust"));
    let last = h.core.shell().confirm.unwrap().choices.len() as i64 - 1;
    assert!(task_job(&h.choose(last)).is_none());
    // 自分で動かすたびに、もう一度尋ねる
    h.cmd_args("task.run_command", make());
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-trust"));
    assert!(task_job(&h.choose(0)).is_some());
}

#[test]
fn a_missing_task_file_opens_with_an_example() {
    let mut h = trusted("x\n");
    let out = h.cmd("task.edit");
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("開く");
    h.done(&load, JobOutcome::LoadFailed(LoadError::NotFound));
    assert_eq!(h.doc().path, Some(path(".evoeditor").join("tasks.toml")));
    assert!(h.text().contains("[[task]]"));
    assert!(h.modified());
}

// ---- 末尾を追う ----

fn follow_job(out: &[CoreEffect]) -> Option<JobRequest> {
    job_of(out, |k| matches!(k, JobKind::Follow { .. }))
}

fn added(text: &str) -> FollowText {
    FollowText {
        text: text.into(),
        restarted: false,
        partial: false,
        more: false,
        encoding: TextEncoding::Utf8,
        bom: false,
    }
}

/// 次の確かめの時刻まで進めて、出たジョブに答える。
fn tick(h: &mut H, step: FollowStep) {
    let (id, at) = h
        .effects
        .iter()
        .rev()
        .find_map(|e| match e {
            CoreEffect::Service(ServiceEffect::Timer { id, at }) => Some((*id, *at)),
            _ => None,
        })
        .expect("次の確かめ");
    h.now = at;
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(id)));
    let j = follow_job(&out).expect("確かめる");
    h.done(&j, JobOutcome::Follow(step));
}

#[test]
fn following_appends_and_keeps_the_cursor_where_it_was_put() {
    let mut h = H::opened(Settings::default(), "a.log", "1\n2\n");
    let out = h.cmd("view.toggle_follow");
    let j = follow_job(&out).expect("追い始める");
    h.done(
        &j,
        JobOutcome::Follow(FollowStep::Appended(added("1\n2\n"))),
    );
    assert_eq!(
        h.doc().read_only,
        Some(ReadOnly::Following { partial: false })
    );
    assert_eq!(h.marked(), "1\n2\n|");
    tick(&mut h, FollowStep::Appended(added("3\n")));
    assert_eq!(h.marked(), "1\n2\n3\n|");
    assert!(!h.modified());
    // 文字は入らない
    h.typ("x");
    assert_eq!(h.text(), "1\n2\n3\n");
    // 上へ動かしたら、そこに留まる
    h.select(&[(2, 2)]);
    tick(&mut h, FollowStep::Nothing);
    tick(&mut h, FollowStep::Appended(added("4\n")));
    assert_eq!(h.marked(), "1\n|2\n3\n4\n");
    // なくなったことは、1度だけ知らせる
    tick(&mut h, FollowStep::Missing);
    assert_eq!(h.notice().unwrap().id, "notice-follow-missing");
    let new = FollowText {
        restarted: true,
        ..added("new\n")
    };
    tick(&mut h, FollowStep::Appended(new));
    assert_eq!(h.marked(), "new\n|");
    assert_eq!(h.notice().unwrap().id, "notice-follow-restarted");
}

#[test]
fn stopping_the_follow_reads_the_file_again_and_allows_editing() {
    let mut h = H::opened(Settings::default(), "a.log", "1\n2\n3\n");
    let j = follow_job(&h.cmd("view.toggle_follow")).expect("追い始める");
    h.done(
        &j,
        JobOutcome::Follow(FollowStep::Appended(added("1\n2\n3\n"))),
    );
    h.select(&[(2, 2)]);
    let out = h.cmd("view.toggle_follow");
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("読み直す");
    h.done(&load, loaded("1\n2\n3\n4\n"));
    assert_eq!(h.marked(), "1\n|2\n3\n4\n");
    h.typ("x");
    assert_eq!(h.text(), "1\nx2\n3\n4\n");
    // 未保存なら追わない
    assert!(follow_job(&h.cmd("view.toggle_follow")).is_none());
    assert_eq!(h.notice().unwrap().id, "notice-follow-modified");
}

// ---- 標準入力 ----

fn stdin(text: &str, stopped: bool) -> JobOutcome {
    let JobOutcome::Loaded(l) = loaded(text) else {
        unreachable!()
    };
    JobOutcome::Stdin(Box::new(StdinRead {
        loaded: *l,
        binary: false,
        stopped,
        too_large: false,
        error: None,
    }))
}

fn open_stdin(h: &mut H) -> JobRequest {
    h.ui(Event::Resize {
        pane: None,
        rows: 10,
        width: 40,
    });
    let out = h.cmd_args("file.open", Value::object([("stdin", Value::Bool(true))]));
    job_of(&out, |k| matches!(k, JobKind::ReadStdin { .. })).expect("標準入力を読む")
}

#[test]
fn stdin_becomes_an_unsaved_document_without_a_name() {
    let mut h = H::new();
    let j = open_stdin(&mut h);
    assert!(h.doc().is_loading());
    h.done(&j, stdin("piped\n", false));
    assert_eq!(h.text(), "piped\n");
    assert_eq!(h.doc().path, None);
    assert!(h.modified(), "閉じるときに尋ねる");
    h.typ("x");
    assert_eq!(h.text(), "xpiped\n");
    h.cmd("app.quit");
    assert!(h.confirm_message().is_some());
}

#[test]
fn reading_stdin_can_be_stopped_and_empty_input_is_not_unsaved() {
    let mut h = H::new();
    let j = open_stdin(&mut h);
    assert!(cancels(&h.cmd("task.stop"), &j));
    h.done(&j, stdin("half\n", true));
    assert_eq!(h.text(), "half\n");
    assert_eq!(h.notice().unwrap().id, "notice-stdin-stopped");
    let mut h = H::new();
    let j = open_stdin(&mut h);
    h.done(&j, stdin("", false));
    assert_eq!(h.notice().unwrap().id, "notice-stdin-empty");
    assert!(!h.modified());
}

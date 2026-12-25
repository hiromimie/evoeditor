//! 手元の補完、スニペット、色付けの言語、Ctrl+P の並び (v0.6.17。ADR-0097) の Core の試験。

mod common;

use common::*;
use evo_core::jobs::ServiceEffect;
use evo_core::jobs::{JobKind, JobOutcome, JobRequest, ServiceEvent, SyntaxRequest};
use evo_core::settings::Settings;
use evo_core::{CoreEffect, CoreEvent};
use evo_ui::{KeyCode, Modifiers, StatusItem, Value};

const NONE: Modifiers = Modifiers::NONE;

fn s(v: &str) -> Value {
    Value::String(v.to_owned())
}

/// 文言の引数 (絞り込みの枠の、名前の文字列)。
fn label(m: &evo_ui::Message) -> String {
    match m.args.first() {
        Some((_, evo_ui::MessageArg::Str(v))) => v.clone(),
        _ => m.id.clone(),
    }
}

// ---- Ctrl+P の並び ----

fn finder_rows(h: &H) -> Vec<String> {
    let p = h.core.shell().palette.expect("枠");
    p.items.iter().map(|i| label(&i.label)).collect()
}

fn list_files(h: &mut H, out: &[CoreEffect], names: &[&str]) {
    let j: JobRequest = job_of(out, |k| matches!(k, JobKind::ListFiles(_))).expect("集める");
    h.send(CoreEvent::Service(ServiceEvent::Partial {
        id: j.id,
        outcome: JobOutcome::FileList(names.iter().map(std::path::PathBuf::from).collect()),
    }));
    h.done(&j, JobOutcome::FileListDone(false));
}

#[test]
fn recent_files_of_the_last_run_come_first() {
    let mut h = H::opened(Settings::default(), "open.txt", "x");
    // 前の起動の分 (新しい順)。フォルダの外のものは出ない
    let outside = path("").parent().expect("親").join("z.txt");
    h.core
        .set_recent_files(vec![path("m.txt"), outside, path("k.txt")]);
    let root = path("").to_string_lossy().into_owned();
    h.cmd_args("file.open_folder", Value::object([("path", s(&root))]));
    let names = ["a.txt", "k.txt", "m.txt", "open.txt"];
    let out = h.cmd("file.find");
    list_files(&mut h, &out, &names);
    assert_eq!(finder_rows(&h), ["m.txt", "k.txt", "open.txt", "a.txt"]);
    // この起動で開いたものが、前の起動の分より先
    h.typ("a.t");
    h.key(KeyCode::Enter, NONE);
    let out = h.cmd("file.find");
    list_files(&mut h, &out, &names);
    assert_eq!(finder_rows(&h), ["a.txt", "m.txt", "k.txt", "open.txt"]);
}

// ---- 簡易だけの言語 ----

#[test]
fn small_files_of_lite_only_languages_use_the_lite_colouring() {
    let mut h = H::new();
    let arg = Value::object([("path", s(&path("q.sql").to_string_lossy()))]);
    let out = h.cmd_args("file.open", arg);
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("読み込み");
    let mut out = h.done(&load, loaded("select 1;\n"));
    out.extend(h.ui(evo_ui::Event::Resize {
        pane: None,
        rows: 10,
        width: 40,
    }));
    let asked = out.iter().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Syntax(SyntaxRequest::Update {
            language,
            lite,
            ..
        })) => Some((*language, *lite)),
        _ => None,
    });
    assert_eq!(asked, Some(("sql", true)));
    // 「(簡易)」は付けない
    let status = h.core.shell().status;
    assert!(
        status
            .iter()
            .any(|i| matches!(i, StatusItem::Language { name, .. } if name == "SQL")),
        "{status:?}"
    );
}

#[test]
fn comments_toggle_in_the_new_languages() {
    for (name, text, on) in [
        ("a.sql", "select 1", "-- select 1"),
        ("a.ini", "k=v", "; k=v"),
        ("a.vb", "Dim x", "' Dim x"),
        ("a.bat", "remove x", "REM remove x"),
        ("Makefile", "a: b", "# a: b"),
        ("Dockerfile", "RUN x", "# RUN x"),
        (".env", "A=1", "# A=1"),
    ] {
        let mut h = H::opened(Settings::default(), name, text);
        h.cmd("edit.toggle_comment");
        assert_eq!(h.text(), on, "{name}");
        h.cmd("edit.toggle_comment");
        assert_eq!(h.text(), text, "{name}");
    }
    // 小文字の `rem` も外す
    let mut h = H::opened(Settings::default(), "a.cmd", "rem old");
    h.cmd("edit.toggle_comment");
    assert_eq!(h.text(), "old");
}

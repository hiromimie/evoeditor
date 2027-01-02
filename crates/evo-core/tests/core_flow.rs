//! Core の流れの試験 (09 §2)。サービスの結果は試験が手で返す。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use evo_core::jobs::{
    ExternalState, FileChange, FileHits, FileRecord, FileStamp, Hit, JobKind, JobOutcome,
    JobRequest, LoadError, SaveFailKind, SaveFailure, Saved, ServiceEffect, ServiceEvent,
    SwapRequest,
};
use evo_core::settings::Settings;
use evo_core::{CoreEffect, CoreEvent, Env};
use evo_text::{Eol, Range, Text};
use evo_ui::{
    ClipboardRequest, Decoration, Effect, Event, ImeEvent, KeyCode, KeyEvent, Message, Modifiers,
    PasteSource, StatusItem, Value, ViewRequest,
};

mod common;
use common::{H, has_quit, job_of, loaded};

#[test]
fn typing_undo_redo_groups() {
    let mut h = H::new();
    h.typ("abc");
    assert_eq!(h.text(), "abc");
    assert!(h.modified());
    // 空白はまとまりを切る
    h.typ(" de");
    h.key(KeyCode::Char('z'), Modifiers::CTRL);
    assert_eq!(h.text(), "abc ");
    h.key(KeyCode::Char('z'), Modifiers::CTRL);
    assert_eq!(h.text(), "abc");
    h.key(KeyCode::Char('z'), Modifiers::CTRL);
    assert_eq!(h.text(), "");
    assert!(!h.modified());
    h.key(KeyCode::Char('y'), Modifiers::CTRL);
    assert_eq!(h.text(), "abc");
    // 1秒あくと別のまとまり
    h.now += Duration::from_secs(2);
    h.key(KeyCode::Char('z'), Modifiers::CTRL_SHIFT);
    assert_eq!(h.text(), "abc ");
}

#[test]
fn newline_uses_document_eol_and_paste_normalizes() {
    // 新しい文書の改行は設定に従う (既定は Windows が CRLF、ほかは LF。ADR-0066)
    assert_eq!(
        Settings::default().eol_default,
        if cfg!(windows) { Eol::CrLf } else { Eol::Lf }
    );
    let mut h = H::with(Settings {
        eol_default: Eol::CrLf,
        ..Settings::default()
    });
    h.typ("a");
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert_eq!(h.text(), "a\r\n");
    h.ui(Event::Paste {
        text: "x\ny\rz".into(),
        source: PasteSource::Bracketed,
    });
    assert_eq!(h.text(), "a\r\nx\r\ny\r\nz");
    // 貼り付けは1回で戻る
    h.cmd("edit.undo");
    assert_eq!(h.text(), "a\r\n");
}

/// 未確定の文字列を入れる。
fn compose(h: &mut H, text: &str) {
    h.ui(Event::Ime(ImeEvent::Preedit {
        text: text.into(),
        cursor: None,
        target: None,
    }));
}

/// 未確定の文字列は、受けた欄にだけ出て、欄や画面が変わったら消える (05 §2.19)。
#[test]
fn preedit_belongs_to_the_place_that_received_it() {
    let mut h = H::new();
    let shown = |h: &H| {
        let s = h.core.shell();
        (
            s.input.and_then(|i| i.fields[0].preedit.clone()).is_some(),
            s.palette.and_then(|p| p.preedit).is_some(),
        )
    };
    h.cmd("search.find");
    compose(&mut h, "けん");
    assert_eq!(shown(&h), (true, false));
    assert_eq!(h.core.shell().input.unwrap().fields[0].text, "");
    h.cmd("palette.open");
    assert_eq!(shown(&h), (false, false));
    compose(&mut h, "ほ");
    assert!(shown(&h).1);
    h.ui(Event::Ime(ImeEvent::Commit { text: "保".into() }));
    let p = h.core.shell().palette.unwrap();
    assert_eq!((p.query.as_str(), p.preedit), ("保", None));
    // 確認やメニューの間は受けない
    h.cmd("menu.open");
    compose(&mut h, "x");
    let s = h.core.shell();
    assert!(!s.text_input);
    assert_eq!(s.key_target, evo_ui::KeyTarget::Menu);
    h.key(KeyCode::Esc, Modifiers::NONE);
    assert_eq!(h.core.shell().key_target, evo_ui::KeyTarget::Palette);
    h.key(KeyCode::Esc, Modifiers::NONE);
    h.cmd("search.find");
    assert_eq!(h.core.shell().key_target, evo_ui::KeyTarget::Input);
}

/// キーの届く所、前置きのキー、外からの選択と本文の読み取り (05 §2.19)。
#[test]
fn select_text_and_key_prefix_for_a_gui() {
    let mut h = H::new();
    h.ui(Event::Paste {
        text: "日本語\r\nabc".into(),
        source: PasteSource::Bracketed,
    });
    let view = h.core.active_view();
    let len = h.text().len();
    // 文字の途中は、書記素の始まりに寄せる
    h.ui(Event::Select {
        view,
        anchor: 99,
        head: 4,
    });
    let env = Env {
        layout: &h.layout,
        now: h.now,
    };
    let vm = h.core.view(&ViewRequest { view, rows: 5 }, &env);
    assert_eq!((vm.cursors[0].anchor, vm.cursors[0].pos), (len, 3));
    assert!(vm.scroll.at_start && !vm.scroll.at_end);
    // 読む範囲は、文字の境目へ縮める
    let t = h.core.text(view, 1..7).unwrap();
    assert_eq!((t.range, t.text.as_str(), t.len), (3..6, "本", len));
    assert_eq!(h.core.text(view, 20..30).unwrap().range, len..len);
    assert!(h.core.text(evo_ui::ViewId(999), 0..1).is_none());
    // 前置きのキーの間は、文字の入力を受けない
    assert!(h.core.shell().text_input);
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    let s = h.core.shell();
    assert_eq!(
        (s.key_prefix.as_deref(), s.text_input),
        (Some("Ctrl+K"), false)
    );
    h.key(KeyCode::Esc, Modifiers::NONE);
    assert!(h.core.shell().key_prefix.is_none());
}

/// 送れる端は、折り返していても分かる (05 §2.19)。
#[test]
fn scroll_ends_are_reported() {
    let mut h = H::new();
    h.ui(Event::Paste {
        text: format!("{}\r\nb", "a".repeat(200)),
        source: PasteSource::Bracketed,
    });
    let view = h.core.active_view();
    for wrap in [false, true] {
        if wrap {
            h.cmd("view.toggle_wrap");
        }
        let ends = |h: &H| {
            let env = Env {
                layout: &h.layout,
                now: h.now,
            };
            let s = h.core.view(&ViewRequest { view, rows: 5 }, &env).scroll;
            (s.at_start, s.at_end)
        };
        let to = |h: &mut H, n| {
            h.ui(Event::Scroll {
                view,
                amount: evo_ui::ScrollAmount::Lines(n),
            });
        };
        to(&mut h, -100);
        assert_eq!(ends(&h), (true, false), "{wrap}");
        if wrap {
            to(&mut h, 1);
            assert_eq!(ends(&h), (false, false));
        }
        to(&mut h, 100);
        assert_eq!(ends(&h), (false, true), "{wrap}");
    }
}

#[test]
fn ime_commit_is_one_edit_and_preedit_is_virtual() {
    let mut h = H::new();
    h.ui(Event::Ime(ImeEvent::Preedit {
        text: "にほん".into(),
        cursor: Some(3),
        target: Some(3..6),
    }));
    assert_eq!(h.text(), "");
    let env = Env {
        layout: &h.layout,
        now: h.now,
    };
    let vm = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows: 5,
        },
        &env,
    );
    // 変換している文節で、区間が分かれる
    let segs: Vec<_> = vm.lines[0]
        .segments
        .iter()
        .map(|s| (s.text.as_str(), s.is_virtual, s.decorations[0].clone()))
        .collect();
    assert_eq!(
        segs,
        [
            ("に", true, Decoration::Preedit),
            ("ほ", true, Decoration::PreeditTarget),
            ("ん", true, Decoration::Preedit),
        ]
    );
    let p = vm.preedit.unwrap();
    assert_eq!(
        (p.text.as_str(), p.cursor, p.target),
        ("にほん", 3, Some(3..6))
    );
    h.ui(Event::Ime(ImeEvent::Commit {
        text: "日本".into(),
    }));
    assert_eq!(h.text(), "日本");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "");
}

#[test]
fn control_chars_are_virtual() {
    let mut h = H::new();
    h.ui(Event::Paste {
        text: "a\u{1b}b\u{202e}c".into(),
        source: PasteSource::Clipboard,
    });
    let env = Env {
        layout: &h.layout,
        now: h.now,
    };
    let vm = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows: 5,
        },
        &env,
    );
    let texts: Vec<&str> = vm.lines[0]
        .segments
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, ["a", "^[", "b", "<U+202E>", "c"]);
    for s in &vm.lines[0].segments {
        assert!(!evo_core::sanitize::has_control(&s.text));
    }
}

#[test]
fn save_flow_records_history_position() {
    let mut h = H::new();
    h.typ("hello");
    let out = h.cmd("file.save");
    // 名前がないので、名前を付けて保存の欄が出る
    assert!(H::jobs(&out).is_empty());
    assert!(h.core.shell().input.is_some());
    h.typ(&wp("C:\\x\\a.txt"));
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    let jobs = H::jobs(&out);
    assert_eq!(jobs.len(), 1);
    let JobKind::Save(req) = &jobs[0].kind else {
        panic!("保存のジョブ");
    };
    assert_eq!(req.path, PathBuf::from(wp("C:\\x\\a.txt")));
    assert_eq!(req.text.to_string_lossless(), "hello");
    // 保存中に編集を続ける
    h.now += Duration::from_secs(2);
    h.typ("!");
    h.done(
        &jobs[0],
        JobOutcome::Saved(Saved {
            record: FileRecord::default(),
            notes: vec![],
        }),
    );
    // 保存した版より後の編集があるので、変更ありのまま
    assert!(h.modified());
    h.cmd("edit.undo");
    assert!(!h.modified());
    let shell = h.core.shell();
    assert!(shell.status.contains(&StatusItem::FileName("a.txt".into())));
}

#[test]
fn second_save_waits_for_first() {
    let mut h = H::new();
    h.cmd_args(
        "file.save_as",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    let first = H::jobs(&h.effects.clone()).pop().unwrap();
    h.effects.clear();
    h.typ("x");
    let out = h.cmd("file.save");
    assert!(H::jobs(&out).is_empty(), "前の保存が終わるまで待つ");
    let out = h.done(
        &first,
        JobOutcome::Saved(Saved {
            record: FileRecord::default(),
            notes: vec![],
        }),
    );
    assert_eq!(H::jobs(&out).len(), 1, "待たせた保存を出す");
}

#[test]
fn quit_asks_and_failed_save_keeps_running() {
    let mut h = H::new();
    let out = h.cmd("app.quit");
    assert!(has_quit(&out), "未保存の文書がなければそのまま終わる");

    let mut h = H::new();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    let load = H::jobs(&h.effects).pop().unwrap();
    h.done(&load, loaded("abc"));
    h.typ("x");
    let out = h.cmd("app.quit");
    assert!(!has_quit(&out));
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-unsaved"));
    // 保存する → 失敗 → 終了しない
    let out = h.choose(0);
    let save = H::jobs(&out).pop().unwrap();
    let out = h.done(
        &save,
        JobOutcome::SaveFailed(SaveFailure {
            kind: SaveFailKind::Plain {
                suggest_save_as: true,
            },
            message: Message::new("save-failed-access-denied"),
        }),
    );
    assert!(!has_quit(&out));
    // 保存しない → スワップを消して終わる
    h.cmd("app.quit");
    let out = h.choose(1);
    assert!(has_quit(&out));
}

#[test]
fn open_missing_file_is_new_and_binary_asks() {
    let mut h = H::new();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\new.txt")))]),
    );
    let load = H::jobs(&h.effects).pop().unwrap();
    h.done(&load, JobOutcome::LoadFailed(LoadError::NotFound));
    let d = h.core.document(h.core.main_document()).unwrap();
    assert_eq!(d.path, Some(PathBuf::from(wp("C:\\new.txt"))));
    assert!(!d.is_loading());

    let mut h = H::new();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\b.bin")))]),
    );
    let load = H::jobs(&h.effects).pop().unwrap();
    h.done(&load, JobOutcome::LoadFailed(LoadError::Binary));
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-binary"));
    let out = h.choose(0);
    let again = H::jobs(&out).pop().unwrap();
    let JobKind::Load(req) = again.kind else {
        panic!()
    };
    assert!(req.allow_binary);
}

#[test]
fn loading_is_read_only_and_save_is_refused() {
    let mut h = H::new();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    let load = H::jobs(&h.effects).pop().unwrap();
    h.send(CoreEvent::Service(ServiceEvent::Progress {
        id: load.id,
        doc: load.doc,
        done: 10,
        total: 100,
        preview: Some(Text::from_str("first chunk")),
    }));
    h.typ("x");
    assert_eq!(h.text(), "first chunk");
    h.effects.clear();
    let out = h.cmd("file.save");
    assert!(H::jobs(&out).is_empty());
    h.done(&load, loaded("first chunk and more"));
    h.typ("x");
    assert_eq!(h.text(), "xfirst chunk and more");
}

/// 改行の種類は、尋ねずにファイル全体に当てる (ADR-0100)。
#[test]
fn set_eol_changes_the_whole_file_in_one_undo() {
    let mut h = H::new();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    let load = H::jobs(&h.effects).pop().unwrap();
    h.done(&load, loaded("a\r\nb\nc\rd"));
    h.cmd_args("file.set_eol", Value::object([("eol", Value::from("lf"))]));
    assert_eq!(h.confirm_message(), None);
    assert_eq!(h.text(), "a\nb\nc\nd");
    let notice = h.notice().unwrap();
    assert_eq!(notice.id, "notice-eol-aligned");
    assert_eq!(notice.args, evo_ui::Message::new("x").arg("eol", "LF").args);
    // undo と redo で、文書の改行の種類と「混在」の表示も戻る
    let eol = |h: &H| (h.doc().eol, h.doc().eol_mixed);
    assert_eq!(eol(&h), (evo_text::Eol::Lf, false));
    h.cmd("edit.undo");
    assert_eq!(h.text(), "a\r\nb\nc\rd");
    assert_eq!(eol(&h), (evo_text::Eol::CrLf, true));
    h.cmd("edit.redo");
    assert_eq!(h.text(), "a\nb\nc\nd");
    assert_eq!(eol(&h), (evo_text::Eol::Lf, false));
    // ほかの編集を挟んだ後の undo では、その編集だけが戻る
    h.typ("x");
    h.cmd("edit.undo");
    assert_eq!(eol(&h), (evo_text::Eol::Lf, false));
}

/// 種類を渡さなければ選んでもらう。新しい改行だけを変えるのは、その先で選ぶ。
#[test]
fn set_eol_for_new_lines_only_is_a_separate_choice() {
    let open = |h: &mut H| {
        let path = Value::object([("path", Value::from(&*wp("C:\\a.txt")))]);
        h.cmd_args("file.open", path);
        let load = H::jobs(&h.effects).pop().unwrap();
        h.done(&load, loaded("a\r\nb\r\n"));
    };
    let mut h = H::new();
    open(&mut h);
    h.cmd("file.set_eol");
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-choose-eol"));
    h.choose(1);
    assert_eq!(h.text(), "a\nb\n");

    let mut h = H::new();
    open(&mut h);
    h.cmd("file.set_eol");
    h.choose(3);
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-choose-new-eol")
    );
    h.choose(1);
    assert_eq!(h.text(), "a\r\nb\r\n");
    assert_eq!(h.doc().eol, evo_text::Eol::Lf);
    assert_eq!(h.notice().unwrap().id, "notice-eol-set");
}

#[test]
fn reload_applies_minimal_changes_and_is_undoable() {
    let mut h = H::new();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    let load = H::jobs(&h.effects).pop().unwrap();
    h.done(&load, loaded("a\nb\nc\n"));
    h.effects.clear();
    let out = h.cmd("file.reload");
    let job = H::jobs(&out).pop().unwrap();
    let JobKind::Load(req) = &job.kind else {
        panic!()
    };
    let before = req.reload_from.clone().unwrap();
    let after = Text::from_str("a\nB\nc\n");
    let hunks = evo_core::diff::diff_lines(&before, &after);
    let cs =
        evo_core::diff::changeset_from_hunks(&before, &after, &hunks, evo_text::Origin::External);
    let JobOutcome::Loaded(mut l) = loaded("a\nB\nc\n") else {
        panic!()
    };
    l.reload_changes = Some(cs);
    h.done(&job, JobOutcome::Loaded(l));
    assert_eq!(h.text(), "a\nB\nc\n");
    assert!(!h.modified());
    h.cmd("edit.undo");
    assert_eq!(h.text(), "a\nb\nc\n");
    assert!(h.modified());
}

#[test]
fn search_counts_and_replace_all_cap() {
    let mut h = H::new();
    h.ui(Event::Paste {
        text: "foo bar foo".into(),
        source: PasteSource::Clipboard,
    });
    let out = h.cmd_args(
        "search.find",
        Value::object([("query", Value::from("foo"))]),
    );
    let job = H::jobs(&out).pop().unwrap();
    let JobKind::Search { text, query, .. } = &job.kind else {
        panic!()
    };
    let m = query
        .compile(1 << 20)
        .unwrap()
        .find_all(text, evo_core::search::MATCH_CAP);
    h.done(&job, JobOutcome::Matches(m));
    let shell = h.core.shell();
    assert!(shell.status.iter().any(|s| matches!(
        s,
        StatusItem::Search {
            total: 2,
            capped: false,
            ..
        }
    )));
    // 上限を超えたら一つも置換しない
    let out = h.cmd("search.replace_all");
    let job = H::jobs(&out).pop().unwrap();
    let out = h.done(
        &job,
        JobOutcome::ReplaceAll(Err(evo_core::jobs::ReplaceAllError::TooMany(100_000))),
    );
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Ui(Effect::Notice(n)) if n.message.id == "notice-replace-all-too-many"
    )));
    assert_eq!(h.text(), "foo bar foo");
}

#[test]
fn replace_all_stale_is_discarded() {
    let mut h = H::new();
    h.ui(Event::Paste {
        text: "aaa".into(),
        source: PasteSource::Clipboard,
    });
    h.cmd_args(
        "search.replace",
        Value::object([
            ("query", Value::from("a")),
            ("replacement", Value::from("b")),
        ]),
    );
    h.cmd("input.cancel");
    let out = h.cmd("search.replace_all");
    let job = H::jobs(&out).pop().unwrap();
    let JobKind::ReplaceAll {
        text,
        query,
        replacement,
        eol,
        ..
    } = &job.kind
    else {
        panic!()
    };
    let r = query
        .compile(1 << 20)
        .unwrap()
        .replace_all(text, replacement, *eol, 100)
        .unwrap();
    h.cmd("cursor.doc_end");
    h.typ("x"); // 置換の途中で編集
    h.done(&job, JobOutcome::ReplaceAll(Ok(r.clone())));
    assert_eq!(h.text(), "aaax");
    // 版が同じなら1回で当て、undo 1回で戻る
    let out = h.cmd("search.replace_all");
    let job = H::jobs(&out).pop().unwrap();
    let JobKind::ReplaceAll { text, .. } = &job.kind else {
        panic!()
    };
    let r = query
        .compile(1 << 20)
        .unwrap()
        .replace_all(text, "b", evo_text::Eol::CrLf, 100)
        .unwrap();
    h.done(&job, JobOutcome::ReplaceAll(Ok(r)));
    assert_eq!(h.text(), "bbbx");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "aaax");
}

#[test]
fn swap_timer_writes_after_idle_and_save_deletes() {
    let mut h = H::new();
    h.cmd_args(
        "file.save_as",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    let save = H::jobs(&h.effects).pop().unwrap();
    h.done(
        &save,
        JobOutcome::Saved(Saved {
            record: FileRecord::default(),
            notes: vec![],
        }),
    );
    h.effects.clear();
    let out = h.ui(Event::Paste {
        text: "x".into(),
        source: PasteSource::Clipboard,
    });
    let timer = out
        .iter()
        .find_map(|e| match e {
            CoreEffect::Service(ServiceEffect::Timer { id, at }) => Some((*id, *at)),
            _ => None,
        })
        .expect("スワップのタイマー");
    h.now = timer.1;
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(timer.0)));
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::Swap(SwapRequest::Write { .. }))
    )));
    let out = h.cmd("file.save");
    let save = H::jobs(&out).pop().unwrap();
    let out = h.done(
        &save,
        JobOutcome::Saved(Saved {
            record: FileRecord::default(),
            notes: vec![],
        }),
    );
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::Swap(SwapRequest::Delete { .. }))
    )));
}

#[test]
fn excluded_files_get_no_swap() {
    let mut h = H::new();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\p\\.env")))]),
    );
    let load = H::jobs(&h.effects).pop().unwrap();
    h.done(&load, loaded("KEY=1"));
    h.effects.clear();
    let out = h.ui(Event::Paste {
        text: "x".into(),
        source: PasteSource::Clipboard,
    });
    assert!(
        !out.iter()
            .any(|e| matches!(e, CoreEffect::Service(ServiceEffect::Timer { .. })))
    );
}

#[test]
fn edit_apply_rejects_stale_version() {
    let mut h = H::new();
    h.typ("abc");
    let v = h.core.document(h.core.main_document()).unwrap().version as i64;
    let edits = Value::Array(vec![Value::object([
        ("start", Value::Int(1)),
        ("end", Value::Int(2)),
        ("text", Value::from("X")),
    ])]);
    h.cmd_args(
        "edit.apply",
        Value::object([("version", Value::Int(v - 1)), ("edits", edits.clone())]),
    );
    assert_eq!(h.text(), "abc");
    h.cmd_args(
        "edit.apply",
        Value::object([("version", Value::Int(v)), ("edits", edits)]),
    );
    assert_eq!(h.text(), "aXc");
}

/// バージョン情報のタブ (v0.6.6。ADR-0085)。
#[test]
fn about_opens_one_read_only_tab() {
    let mut h = H::new();
    h.core
        .set_about("evoeditor 9.8.7\n\nOS: Windows 11\n".into());
    h.typ("abc");
    let tabs = |h: &H| h.core.shell().panes[0].tabs.len();
    assert_eq!(tabs(&h), 1);
    // メニューの「ヘルプ」の最後にある
    h.key(KeyCode::F(10), Modifiers::NONE);
    let menu = h.core.shell().menu.expect("メニュー");
    let last = menu.groups.last().unwrap().items.last().unwrap();
    assert_eq!(last.command, "help.about");
    h.key(KeyCode::Char('h'), Modifiers::NONE);
    h.key(KeyCode::Up, Modifiers::NONE);
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert!(h.core.shell().menu.is_none());
    assert_eq!(tabs(&h), 2);
    assert_eq!(h.text(), "evoeditor 9.8.7\n\nOS: Windows 11\n");
    // 書き換えられない
    h.typ("x");
    assert_eq!(h.text(), "evoeditor 9.8.7\n\nOS: Windows 11\n");
    // 選んでコピーできる
    h.key(KeyCode::Char('a'), Modifiers::CTRL);
    let out = h.key(KeyCode::Char('c'), Modifiers::CTRL);
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Ui(Effect::Clipboard(evo_ui::ClipboardRequest::Write(t))) if t.contains("OS:")
    )));
    // もう一度選んでも、タブは増えない
    h.cmd("help.about");
    assert_eq!(tabs(&h), 2);
    // 閉じるときに保存を尋ねない
    h.key(KeyCode::Char('w'), Modifiers::CTRL);
    assert!(h.core.shell().confirm.is_none());
    assert_eq!(tabs(&h), 1);
    assert_eq!(h.text(), "abc");
}

#[test]
fn menu_and_help_are_generated_from_registry() {
    let mut h = H::new();
    h.key(KeyCode::F(10), Modifiers::NONE);
    let shell = h.core.shell();
    let menu = shell.menu.expect("メニュー");
    assert_eq!(menu.groups.len(), 8);
    let save = menu.groups[0]
        .items
        .iter()
        .find(|i| i.command == "file.save")
        .unwrap();
    assert_eq!(save.key.as_deref(), Some("Ctrl+S"));
    h.key(KeyCode::Esc, Modifiers::NONE);
    assert!(h.core.shell().menu.is_none());
    // ヘルプは Ctrl+K H で開き閉じる (ADR-0078)
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('h'), Modifiers::NONE);
    let help = h.core.shell().help.expect("ヘルプ");
    assert!(
        help.rows
            .iter()
            .any(|r| r.command == "file.reopen_with_encoding" && r.keys.is_empty())
    );
    // どこでも届くキーを先に出す
    let palette = help
        .rows
        .iter()
        .find(|r| r.command == "palette.open")
        .unwrap();
    assert_eq!(palette.keys[0], "F1");
    assert_eq!(palette.keys[1], "Ctrl+K P");
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('h'), Modifiers::NONE);
    assert!(h.core.shell().help.is_none());
}

#[test]
fn key_prefix_and_portable_keys() {
    let mut h = H::new();
    // F1 はパレット
    h.key(KeyCode::F(1), Modifiers::NONE);
    assert!(h.core.shell().palette.is_some());
    h.key(KeyCode::F(1), Modifiers::NONE);
    assert!(h.core.shell().palette.is_none());
    // Ctrl+K の後は、続けて押すキーを待っていることを状態表示に出す
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    assert!(h.core.shell().status.iter().any(|s| matches!(
        s,
        evo_ui::StatusItem::Job(m) if m.id == "status-key-prefix"
    )));
    // Esc でやめる (何も起きない)
    h.key(KeyCode::Esc, Modifiers::NONE);
    assert!(!h.core.shell().status.iter().any(|s| matches!(
        s,
        evo_ui::StatusItem::Job(m) if m.id == "status-key-prefix"
    )));
    // Ctrl を押したままでも同じ (Ctrl+K Ctrl+P でパレット)
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('p'), Modifiers::CTRL);
    assert!(h.core.shell().palette.is_some());
    h.key(KeyCode::Esc, Modifiers::NONE);
    // 割り当てのないキーは知らせるだけ
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    let out = h.key(KeyCode::Char('5'), Modifiers::NONE);
    assert!(format!("{out:?}").contains("notice-key-unbound"));
    // 文字は入らない
    assert_eq!(h.text(), "");
    // 日本語入力で確定した文字が届いたら、日本語入力の案内を出す
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    let out = h.key(KeyCode::Char('が'), Modifiers::NONE);
    assert!(format!("{out:?}").contains("notice-key-prefix-ime"));
    assert_eq!(h.text(), "");
    // Ctrl+K M でメニュー、頭文字 G で Git の見出しへ
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('m'), Modifiers::NONE);
    let menu = h.core.shell().menu.expect("メニュー");
    assert_eq!(menu.open, 0);
    h.key(KeyCode::Char('g'), Modifiers::NONE);
    assert_eq!(h.core.shell().menu.unwrap().open, 6);
    // 頭文字 T でツリーの見出しへ (v0.6.5)
    h.key(KeyCode::Char('t'), Modifiers::NONE);
    assert_eq!(h.core.shell().menu.unwrap().open, 4);
    h.key(KeyCode::Esc, Modifiers::NONE);
    // 文字を入れて、Ctrl+K D で行を複製、Ctrl+K Z で折り返し
    h.key(KeyCode::Char('a'), Modifiers::NONE);
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('d'), Modifiers::NONE);
    assert_eq!(h.text().replace("\r\n", "\n"), "a\na");
    // Ctrl+K K で今のキーの一覧を新しいタブに出す
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('k'), Modifiers::NONE);
    let t = h.text();
    assert!(t.contains("key = \"ctrl+k g\", command = \"git.changes\""));
    assert!(t.contains("# (*)"));
}

#[test]
fn diff_view_is_read_only_and_closes() {
    let mut h = H::new();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    let load = H::jobs(&h.effects).pop().unwrap();
    h.done(&load, loaded("a\nb\n"));
    h.typ("x");
    let out = h.cmd("diff.with_saved");
    let job = H::jobs(&out).pop().unwrap();
    let view = evo_core::diff::build_view(&Text::from_str("a\nb\n"), &Text::from_str("xa\nb\n"));
    h.done(
        &job,
        JobOutcome::Diff(Box::new(evo_core::jobs::DiffResult {
            view,
            title: Message::new("diff-title-saved"),
            left: Text::from_str("a\nb\n"),
            right: None,
            right_encoding: None,
        })),
    );
    let shell = h.core.shell();
    std::assert_matches!(shell.status[0], StatusItem::DiffTitle(_));
    h.typ("y");
    assert_eq!(h.text(), "xa\nb\n");
    h.key(KeyCode::Esc, Modifiers::NONE);
    h.typ("y");
    assert_eq!(h.text(), "xya\nb\n");
}

fn open(h: &mut H, path: &str, background: bool) -> JobRequest {
    h.cmd_args(
        "file.open",
        Value::object([
            ("path", Value::from(path)),
            ("background", Value::Bool(background)),
        ]),
    );
    H::jobs(&h.effects).pop().unwrap()
}

fn tab_count(h: &H) -> usize {
    let s = h.core.shell();
    s.panes.iter().find(|p| p.id == s.focus).unwrap().tabs.len()
}

#[test]
fn tabs_open_switch_and_close() {
    let mut h = H::new();
    let a = open(&mut h, &wp("C:\\a.txt"), false);
    h.done(&a, loaded("aaa"));
    // 手つかずの空の文書は使い回す
    assert_eq!(tab_count(&h), 1);
    let b = open(&mut h, &wp("C:\\b.txt"), false);
    h.done(&b, loaded("bbb"));
    assert_eq!(tab_count(&h), 2);
    assert_eq!(h.text(), "bbb");
    // 開いているファイルは、そのタブへ移るだけ
    let jobs = H::jobs(&h.effects).len();
    h.cmd_args(
        "file.open",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    assert_eq!(H::jobs(&h.effects).len(), jobs);
    assert_eq!(h.text(), "aaa");
    h.cmd("tab.next");
    assert_eq!(h.text(), "bbb");
    // 変更のあるタブを閉じるときは確かめる
    h.typ("x");
    h.cmd("tab.close");
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-unsaved"));
    h.choose(1);
    assert_eq!(tab_count(&h), 1);
    assert_eq!(h.text(), "aaa");
    // 最後のタブを閉じると空の文書が残る
    h.cmd("tab.close");
    assert_eq!(tab_count(&h), 1);
    assert_eq!(h.text(), "");
}

#[test]
fn background_load_goes_to_its_document() {
    let mut h = H::new();
    let a = open(&mut h, &wp("C:\\a.txt"), false);
    let b = open(&mut h, &wp("C:\\b.txt"), true);
    assert_ne!(a.doc, b.doc);
    // 後ろのタブの結果が先に届いても、前のタブには入らない
    h.done(&b, loaded("bbb"));
    assert_eq!(h.text(), "");
    h.done(&a, loaded("aaa"));
    assert_eq!(h.text(), "aaa");
    h.cmd("tab.next");
    assert_eq!(h.text(), "bbb");
    assert!(!h.modified());
}

#[test]
fn split_shares_document_and_close_pane() {
    let mut h = H::new();
    let a = open(&mut h, &wp("C:\\a.txt"), false);
    h.done(&a, loaded("aaa"));
    let first = h.core.focused_pane();
    h.cmd("view.split_right");
    let s = h.core.shell();
    assert_eq!(s.panes.len(), 2);
    assert_ne!(s.focus, first);
    h.typ("x");
    assert!(h.text().contains('x'));
    h.cmd("view.focus_next");
    assert_eq!(h.core.focused_pane(), first);
    // 同じ文書が別の区画に残るので、閉じても確かめない
    h.cmd("view.close_pane");
    assert!(h.confirm_message().is_none());
    assert_eq!(h.core.shell().panes.len(), 1);
    assert!(h.text().contains('x'));
    // 1つしかない区画は閉じられない
    h.cmd("view.close_pane");
    assert_eq!(h.core.shell().panes.len(), 1);
}

#[test]
fn quit_asks_for_each_modified_document() {
    let mut h = H::new();
    let a = open(&mut h, &wp("C:\\a.txt"), false);
    h.done(&a, loaded("aaa"));
    h.typ("x");
    h.cmd("file.new");
    h.typ("y");
    assert_eq!(tab_count(&h), 2);
    let out = h.cmd("app.quit");
    assert!(!has_quit(&out));
    assert!(h.confirm_message().unwrap().starts_with("confirm-unsaved"));
    let out = h.choose(1);
    assert!(!has_quit(&out));
    assert!(h.confirm_message().unwrap().starts_with("confirm-unsaved"));
    let out = h.choose(1);
    assert!(has_quit(&out));
}

fn rows_of(h: &H, rows: u32) -> Vec<(String, Option<u64>)> {
    let env = Env {
        layout: &h.layout,
        now: h.now,
    };
    let vm = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows,
        },
        &env,
    );
    vm.lines
        .iter()
        .map(|l| {
            (
                l.segments.iter().map(|s| s.text.as_str()).collect(),
                l.gutter.number,
            )
        })
        .collect()
}

#[test]
fn wrap_rows_cursor_and_scroll() {
    let mut h = H::with(Settings {
        wrap: true,
        ..Settings::default()
    });
    h.ui(Event::Resize {
        pane: None,
        rows: 2,
        width: 8,
    });
    h.typ("hello world foo bar");
    // 3 つ目の表示行にカーソルがあり、2 行の画面の下に来る
    assert_eq!(
        rows_of(&h, 2),
        vec![("world ".into(), None), ("foo bar".into(), None)]
    );
    // 上へは表示行で動き、表示桁を保つ
    h.key(KeyCode::Up, Modifiers::NONE);
    h.key(KeyCode::Up, Modifiers::NONE);
    let sel = h.core.query(&evo_core::Query::Selection {
        view: h.core.active_view(),
    });
    let evo_core::QueryResult::Selection { ranges, .. } = sel else {
        panic!();
    };
    assert_eq!(ranges[0].1, 5, "1 行目の最後の文字の前 (境目は次の表示行)");
    assert_eq!(
        rows_of(&h, 2),
        vec![("hello ".into(), Some(1)), ("world ".into(), None)]
    );
    // 折り返しを切ると、論理行1つに戻る
    h.cmd("view.toggle_wrap");
    assert_eq!(rows_of(&h, 2).len(), 1);
    // ホイールは表示行で動く
    h.cmd("view.toggle_wrap");
    h.ui(Event::Scroll {
        view: h.core.active_view(),
        amount: evo_ui::ScrollAmount::Lines(2),
    });
    assert_eq!(rows_of(&h, 2)[0].0, "foo bar");
}

#[test]
fn palette_filters_by_label_and_runs() {
    let mut h = H::new();
    h.core.set_labels(vec![
        (
            "cmd-view-split-right".to_string(),
            "Split Right".to_string(),
        ),
        ("category-view".to_string(), "View".to_string()),
    ]);
    h.key(
        KeyCode::Char('p'),
        Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        },
    );
    assert!(h.core.shell().palette.is_some());
    h.typ("splr");
    let p = h.core.shell().palette.unwrap();
    assert_eq!(p.query, "splr");
    assert_eq!(p.items[0].command, "view.split_right");
    assert_eq!(p.items[0].matched, vec![0, 1, 2, 6]);
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert!(h.core.shell().palette.is_none());
    assert_eq!(h.core.shell().panes.len(), 2);
}

fn diff_of(h: &mut H, before: &str) {
    let out = h.cmd("diff.with_saved");
    let job = H::jobs(&out).pop().unwrap();
    let view = evo_core::diff::build_view(&Text::from_str(before), &Text::from_str(&h.text()));
    h.done(
        &job,
        JobOutcome::Diff(Box::new(evo_core::jobs::DiffResult {
            view,
            title: Message::new("diff-title-saved"),
            left: Text::from_str(before),
            right: None,
            right_encoding: None,
        })),
    );
}

#[test]
fn diff_side_by_side_hunks_and_revert() {
    let mut h = H::new();
    let a = open(&mut h, &wp("C:\\a.txt"), false);
    let saved = "one\ntwo\nthree\nfour\n";
    h.done(&a, loaded(saved));
    // 2行目を変え、4行目の後ろに足す
    h.key(KeyCode::Down, Modifiers::NONE);
    h.typ("2");
    h.cmd("cursor.doc_end");
    h.typ("five\n");
    assert_eq!(h.text(), "one\n2two\nthree\nfour\nfive\n");
    diff_of(&mut h, saved);
    let env = Env {
        layout: &h.layout,
        now: h.now,
    };
    let vm = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows: 10,
        },
        &env,
    );
    // 左右並び: 位置合わせした行は 5 行 (one, two|2two, three, four, -|five)
    assert_eq!(vm.columns.len(), 2);
    assert_eq!(vm.columns[0].len(), 5);
    assert_eq!(vm.columns[0][4].line, u64::MAX);
    // 行内の差分は、変わった単語の全体 (英数字は単語単位)
    let inline: Vec<String> = vm.columns[1][1]
        .segments
        .iter()
        .filter(|s| {
            s.decorations
                .iter()
                .any(|d| matches!(d, Decoration::DiffInline(_)))
        })
        .map(|s| s.text.clone())
        .collect();
    assert_eq!(inline, vec!["2two"]);
    // F7 で次の差分へ移り、元に戻すと元の文書が変わって比べ直す
    h.key(KeyCode::F(7), Modifiers::NONE);
    h.key(KeyCode::F(7), Modifiers::NONE);
    let before = H::jobs(&h.effects).len();
    h.cmd("diff.revert_hunk");
    let jobs = H::jobs(&h.effects);
    assert_eq!(jobs.len(), before + 1, "比べ直すジョブ");
    let source = h.core.document(jobs.last().unwrap().doc).unwrap();
    assert_eq!(source.text.to_string_lossless(), "one\n2two\nthree\nfour\n");
    std::assert_matches!(jobs.last().unwrap().kind, JobKind::DiffTexts { .. });
}

/// 試験の OS に合うパス。
fn wpath(name: &str) -> String {
    if cfg!(windows) {
        format!("C:\\w\\{name}")
    } else {
        format!("/w/{name}")
    }
}

fn timers(out: &[CoreEffect]) -> Vec<evo_core::jobs::TimerId> {
    out.iter()
        .filter_map(|e| match e {
            CoreEffect::Service(ServiceEffect::Timer { id, .. }) => Some(*id),
            _ => None,
        })
        .collect()
}

fn watched(out: &[CoreEffect]) -> Option<Vec<PathBuf>> {
    out.iter().rev().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Watch(d)) => Some(d.clone()),
        _ => None,
    })
}

/// 監視の通知を送り、まとめのタイマーを鳴らして、出た確かめのジョブを返す。
fn changed(h: &mut H, name: &str) -> Option<JobRequest> {
    let out = h.send(CoreEvent::Service(ServiceEvent::FileChanged {
        path: Some(PathBuf::from(wpath(name))),
        kind: FileChange::Changed,
    }));
    let t = *timers(&out).last()?;
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(t)));
    H::jobs(&out)
        .into_iter()
        .find(|j| matches!(j.kind, JobKind::CheckExternal { .. }))
}

fn stamp(size: u64) -> ExternalState {
    ExternalState::Changed(FileStamp {
        size,
        ..Default::default()
    })
}

#[test]
fn watch_follows_open_documents() {
    let mut h = H::new();
    let a = open(&mut h, &wpath("a.txt"), false);
    h.done(&a, loaded("a"));
    let dir = PathBuf::from(wpath("a.txt"))
        .parent()
        .unwrap()
        .to_path_buf();
    assert_eq!(watched(&h.effects), Some(vec![dir]));
    // 同じフォルダの2つ目では頼み直さない
    h.effects.clear();
    let b = open(&mut h, &wpath("b.txt"), true);
    h.done(&b, loaded("b"));
    assert_eq!(watched(&h.effects), None);
    // すべて閉じたら外す
    h.cmd("tab.close");
    h.cmd("tab.close");
    assert_eq!(watched(&h.effects), Some(vec![]));
}

#[test]
fn watch_debounces_and_auto_reloads() {
    let mut h = H::new();
    let a = open(&mut h, &wpath("a.txt"), false);
    h.done(&a, loaded("a\nb\n"));
    // 続けて来た通知は、最後のタイマーだけが確かめる
    let o1 = h.send(CoreEvent::Service(ServiceEvent::FileChanged {
        path: Some(PathBuf::from(wpath("a.txt"))),
        kind: FileChange::Changed,
    }));
    let o2 = h.send(CoreEvent::Service(ServiceEvent::FileChanged {
        path: Some(PathBuf::from(wpath("a.txt"))),
        kind: FileChange::Changed,
    }));
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(timers(&o1)[0])));
    assert!(H::jobs(&out).is_empty());
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(timers(&o2)[0])));
    let check = H::jobs(&out).pop().unwrap();
    std::assert_matches!(check.kind, JobKind::CheckExternal { .. });
    // ほかのファイルの通知では何もしない
    let other = h.send(CoreEvent::Service(ServiceEvent::FileChanged {
        path: Some(PathBuf::from(wpath("z.txt"))),
        kind: FileChange::Changed,
    }));
    assert!(timers(&other).is_empty());
    // 未保存の変更がないので、尋ねずに読み直す
    let out = h.done(&check, JobOutcome::External(stamp(9)));
    assert!(h.confirm_message().is_none());
    let reload = H::jobs(&out).pop().unwrap();
    let JobKind::Load(req) = &reload.kind else {
        panic!()
    };
    let before = req.reload_from.clone().unwrap();
    let after = Text::from_str("a\nB\n");
    let hunks = evo_core::diff::diff_lines(&before, &after);
    let cs =
        evo_core::diff::changeset_from_hunks(&before, &after, &hunks, evo_text::Origin::External);
    let JobOutcome::Loaded(mut l) = loaded("a\nB\n") else {
        panic!()
    };
    l.reload_changes = Some(cs);
    let out = h.done(&reload, JobOutcome::Loaded(l));
    assert_eq!(h.text(), "a\nB\n");
    assert!(!h.modified());
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Ui(Effect::Notice(n)) if n.message.id == "notice-auto-reloaded"
    )));
    h.cmd("edit.undo");
    assert_eq!(h.text(), "a\nb\n");
    // 未保存の変更があれば確認を出す
    let check = changed(&mut h, "a.txt").unwrap();
    h.done(&check, JobOutcome::External(stamp(10)));
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-external-changed")
    );
}

#[test]
fn auto_reload_can_be_turned_off() {
    let mut h = H::with(Settings {
        auto_reload: false,
        ..Settings::default()
    });
    let a = open(&mut h, &wpath("a.txt"), false);
    h.done(&a, loaded("a"));
    let check = changed(&mut h, "a.txt").unwrap();
    h.done(&check, JobOutcome::External(stamp(9)));
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-external-changed")
    );
}

#[test]
fn background_tab_asks_when_shown() {
    let mut h = H::new();
    let a = open(&mut h, &wpath("a.txt"), false);
    h.done(&a, loaded("a"));
    let b = open(&mut h, &wpath("b.txt"), true);
    h.done(&b, loaded("b"));
    h.cmd("tab.next");
    h.typ("x");
    h.cmd("tab.next");
    assert_eq!(h.text(), "a");
    let check = changed(&mut h, "b.txt").unwrap();
    h.done(&check, JobOutcome::External(stamp(9)));
    // 後ろのタブなので、まだ尋ねずにタブに印を付ける
    assert!(h.confirm_message().is_none());
    let s = h.core.shell();
    let tabs = &s.panes[0].tabs;
    assert!(tabs.iter().any(|t| t.external_changed));
    h.cmd("tab.next");
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-external-changed")
    );
    assert!(
        !h.core.shell().panes[0]
            .tabs
            .iter()
            .any(|t| t.external_changed)
    );
}

#[test]
fn change_during_save_is_checked_after_save() {
    let mut h = H::new();
    let a = open(&mut h, &wpath("a.txt"), false);
    h.done(&a, loaded("a"));
    h.typ("x");
    h.effects.clear();
    h.cmd("file.save");
    let save = H::jobs(&h.effects)
        .into_iter()
        .find(|j| matches!(j.kind, JobKind::Save(_)))
        .unwrap();
    // 保存の最中は確かめない
    assert!(changed(&mut h, "a.txt").is_none());
    let out = h.done(
        &save,
        JobOutcome::Saved(Saved {
            record: FileRecord::default(),
            notes: vec![],
        }),
    );
    assert!(
        H::jobs(&out)
            .iter()
            .any(|j| matches!(j.kind, JobKind::CheckExternal { .. }))
    );
}

#[test]
fn long_line_marks_are_built_after_load() {
    let mut h = H::new();
    let a = open(&mut h, &wpath("long.txt"), false);
    let body = "abcdefghi ".repeat(30_000);
    let JobOutcome::Loaded(mut l) = loaded(&body) else {
        panic!()
    };
    l.max_line_len = body.len();
    let out = h.done(&a, JobOutcome::Loaded(l));
    let job = H::jobs(&out)
        .into_iter()
        .find(|j| matches!(j.kind, JobKind::Marks { .. }))
        .expect("目印を作るジョブが出る");
    let JobKind::Marks {
        text,
        opts,
        measure,
    } = &job.kind
    else {
        panic!()
    };
    let marks = evo_core::jobs::build_marks(text, opts, measure, &|| false);
    assert_eq!(marks.len(), 1);
    h.done(&job, JobOutcome::Marks(marks));
    // 入れた後も列は正しい
    h.cmd("cursor.doc_end");
    let s = h.core.shell();
    assert!(
        s.status.contains(&StatusItem::Position {
            line: 1,
            column: body.len() as u64 + 1
        }),
        "{:?}",
        s.status
    );
}

#[test]
fn ctrl_shift_tab_goes_to_previous_tab() {
    let mut h = H::new();
    let a = open(&mut h, &wpath("a.txt"), false);
    h.done(&a, loaded("aaa"));
    let b = open(&mut h, &wpath("b.txt"), true);
    h.done(&b, loaded("bbb"));
    h.cmd("tab.next");
    h.cmd("tab.next");
    let c = open(&mut h, &wpath("c.txt"), true);
    h.done(&c, loaded("ccc"));
    assert_eq!(h.text(), "aaa");
    let cs = Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::NONE
    };
    h.key(KeyCode::Tab, cs);
    assert_eq!(h.text(), "ccc");
    h.key(KeyCode::Tab, cs);
    assert_eq!(h.text(), "bbb");
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    };
    h.key(KeyCode::Tab, ctrl);
    assert_eq!(h.text(), "ccc");
}

#[test]
fn ctrl_pageup_after_new_tab() {
    let mut h = H::new();
    h.typ("one");
    h.key(
        KeyCode::Char('n'),
        Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        },
    );
    assert_eq!(tab_count(&h), 2);
    h.typ("two");
    assert_eq!(h.text(), "two");
    h.key(
        KeyCode::PageUp,
        Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        },
    );
    assert_eq!(h.text(), "one");
    h.key(
        KeyCode::PageDown,
        Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        },
    );
    assert_eq!(h.text(), "two");
    // 端末に取られにくい Ctrl+F6 / Ctrl+Shift+F6
    h.key(
        KeyCode::F(6),
        Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        },
    );
    assert_eq!(h.text(), "one");
    h.key(
        KeyCode::F(6),
        Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        },
    );
    assert_eq!(h.text(), "two");
}

/// 試験のパスを OS の書き方にする (`C:\x\a.txt` は Linux では `/x/a.txt`)。
fn wp(s: &str) -> String {
    if cfg!(windows) {
        s.to_string()
    } else {
        s.replacen("C:\\", "/", 1).replace('\\', "/")
    }
}

#[test]
fn language_settings_apply_to_the_document() {
    // 06 §6.5: 言語ごとの設定がユーザーの設定に勝つ
    let mut s = Settings::default();
    s.languages.insert(
        "rust".into(),
        evo_core::settings::LanguageSettings {
            insert_spaces: Some(true),
            wrap: Some(true),
            eol_default: Some(evo_text::Eol::Lf),
            ..Default::default()
        },
    );
    let mut h = H::with(s);
    let load = open(&mut h, &wp("C:\\src\\main.rs"), false);
    h.done(&load, loaded("fn main() {}"));
    let d = h.core.document(h.core.main_document()).unwrap();
    assert_eq!(d.language.map(|l| l.id), Some("rust"));
    h.cmd("cursor.doc_end");
    h.key(KeyCode::Tab, Modifiers::NONE);
    let d = h.core.document(h.core.main_document()).unwrap();
    assert!(
        d.text.to_string_lossless().ends_with("}    "),
        "空白を入れる"
    );
    // 改行のない文書の改行は言語ごとの既定
    assert_eq!(d.eol, evo_text::Eol::Lf);

    // 言語の決まらない文書はユーザーの設定 (タブ)
    let load = open(&mut h, &wp("C:\\src\\notes.txt"), false);
    h.done(&load, loaded("x"));
    let d = h.core.document(h.core.main_document()).unwrap();
    assert_eq!(d.language, None);
    h.cmd("cursor.doc_end");
    h.key(KeyCode::Tab, Modifiers::NONE);
    let d = h.core.document(h.core.main_document()).unwrap();
    assert_eq!(d.text.to_string_lossless(), "x\t");

    // 1行目の #! で決まる
    let load = open(&mut h, &wp("C:\\src\\run"), false);
    h.done(&load, loaded("#!/usr/bin/env python3\nprint(1)\n"));
    let d = h.core.document(h.core.main_document()).unwrap();
    assert_eq!(d.language.map(|l| l.id), Some("python"));
}

#[test]
fn settings_open_loads_config_file() {
    let mut h = H::new();
    h.core
        .set_config_dir(PathBuf::from(wp("C:\\app\\evoeditor-config")));
    let out = h.cmd("settings.open");
    let jobs = H::jobs(&out);
    let JobKind::Load(req) = &jobs[0].kind else {
        panic!("読み込みのジョブ");
    };
    assert_eq!(
        req.path,
        PathBuf::from(wp("C:\\app\\evoeditor-config\\config.toml"))
    );
}

/// 差分のビューの本文 (左右の行を並べた写し)。
fn diff_text(h: &H) -> String {
    let v = h.core.view_state(h.core.active_view()).unwrap();
    h.core.document(v.doc).unwrap().text.to_string_lossless()
}

#[test]
fn diff_view_edits_go_to_the_document() {
    let mut h = H::new();
    let a = open(&mut h, &wp("C:\\a.txt"), false);
    let saved = "one\ntwo\n";
    h.done(&a, loaded(saved));
    h.typ("x");
    diff_of(&mut h, saved);
    assert_eq!(diff_text(&h), "one\nxone\ntwo\n");
    // 削除の行 (左、保存済みの内容) には入れられない
    h.typ("q");
    assert_eq!(h.text(), "xone\ntwo\n");
    // 追加の行で入れると、元の文書に入り、写しにもすぐ出る
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::End, Modifiers::NONE);
    h.effects.clear();
    h.typ("!");
    assert_eq!(h.text(), "xone!\ntwo\n");
    assert_eq!(diff_text(&h), "one\nxone!\ntwo\n");
    // 止まって 300ms 後に、裏で比べ直す
    let mut out = Vec::new();
    for t in timers(&h.effects) {
        out.extend(h.send(CoreEvent::Service(ServiceEvent::Timer(t))));
    }
    let job = H::jobs(&out)
        .into_iter()
        .find(|j| matches!(j.kind, JobKind::DiffTexts { .. }))
        .expect("比べ直すジョブ");
    let JobKind::DiffTexts { left, right, title } = job.kind.clone() else {
        panic!("{:?}", job.kind);
    };
    let view = evo_core::diff::build_view(&left, &right);
    h.done(
        &job,
        JobOutcome::Diff(Box::new(evo_core::jobs::DiffResult {
            view,
            title,
            left,
            right: None,
            right_encoding: None,
        })),
    );
    // カーソルは同じ位置のまま。続けて入れられる
    h.typ("?");
    assert_eq!(h.text(), "xone!?\ntwo\n");
    // 行の数が変わる編集は、その場で比べ直す
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Home, Modifiers::NONE);
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert_eq!(h.text(), "xone!?\n\ntwo\n");
    assert_eq!(diff_text(&h), "one\nxone!?\n\ntwo\n");
    h.typ("z");
    assert_eq!(h.text(), "xone!?\n\nztwo\n");
    // undo は元の文書の履歴で戻す
    h.cmd("edit.undo");
    assert_eq!(h.text(), "xone!?\n\ntwo\n");
}

#[test]
fn diff_with_open_document_takes_both_ways() {
    let mut h = H::new();
    let a = open(&mut h, &wp("C:\\a.txt"), false);
    h.done(&a, loaded("same\nleft\n"));
    let b = open(&mut h, &wp("C:\\b.txt"), false);
    h.done(&b, loaded("same\nright\n"));
    let out = h.cmd_args(
        "diff.with_document",
        Value::object([("path", Value::from(&*wp("C:\\a.txt")))]),
    );
    let job = H::jobs(&out).pop().unwrap();
    let JobKind::DiffTexts { left, right, title } = job.kind.clone() else {
        panic!("{:?}", job.kind);
    };
    assert_eq!(left.to_string_lossless(), "same\nleft\n");
    let view = evo_core::diff::build_view(&left, &right);
    h.done(
        &job,
        JobOutcome::Diff(Box::new(evo_core::jobs::DiffResult {
            view,
            title,
            left,
            right: None,
            right_encoding: None,
        })),
    );
    assert_eq!(diff_text(&h), "same\nleft\nright\n");
    // 削除の行 (左の文書) にも入れられる
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Home, Modifiers::NONE);
    h.typ("L");
    let left_doc = |h: &H| {
        let d = (0..100)
            .filter_map(|i| h.core.document(evo_core::jobs::DocId(i)))
            .find(|d| d.path.as_deref() == Some(std::path::Path::new(&wp("C:\\a.txt"))))
            .unwrap();
        d.text.to_string_lossless()
    };
    assert_eq!(left_doc(&h), "same\nLleft\n");
    // 右を左へ取り込む
    h.cmd("diff.take_right");
    assert_eq!(left_doc(&h), "same\nright\n");
}

/// 表示行の変更行の印。
fn gutter_marks(h: &H) -> Vec<Option<evo_ui::DiffKind>> {
    let env = Env {
        layout: &h.layout,
        now: h.now,
    };
    let vm = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows: 20,
        },
        &env,
    );
    vm.lines.iter().map(|l| l.gutter.diff).collect()
}

/// 変更行のジョブを、本当に比べて返す。
fn finish_marks(h: &mut H, out: &[CoreEffect]) {
    let job = job_of(out, |k| matches!(k, JobKind::GitMarks { .. })).expect("変更行のジョブ");
    let JobKind::GitMarks { base, text } = &job.kind else {
        unreachable!()
    };
    let marks = evo_core::git::line_marks(base.as_ref(), text);
    h.done(&job, JobOutcome::GitMarks(marks));
}

#[test]
fn git_marks_branch_and_watch() {
    use evo_core::jobs::{GitHead, GitInfo, GitRepo};
    use evo_ui::DiffKind;
    let mut h = H::new();
    let root = PathBuf::from(wpath(""));
    h.core.set_trust_list(vec![root.clone()]);
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("")))]),
    );
    let probe = job_of(&out, |k| matches!(k, JobKind::GitProbe(_))).expect("`.git` を見る");
    let out = h.done(&probe, JobOutcome::GitProbe(true));
    let disc = job_of(&out, |k| matches!(k, JobKind::GitDiscover(_))).expect("リポジトリを探す");
    let repo = GitRepo {
        workdir: root.clone(),
        git_dir: root.join(".git"),
        common_dir: root.join(".git"),
    };
    let out = h.done(&disc, JobOutcome::GitRepo(Ok(Some(repo.clone()))));
    let st = job_of(&out, |k| matches!(k, JobKind::GitStatus(_))).expect("状態を求める");
    h.done(
        &st,
        JobOutcome::GitStatus(Ok(GitInfo {
            head: GitHead::Branch("main".into()),
            ahead_behind: Some((2, 0)),
            staged: vec![],
            unstaged: vec![],
            operation: None,
            conflict_deleted: vec![],
            submodules: vec![],
        })),
    );
    let status = h.core.shell().status;
    assert!(
        status.contains(&StatusItem::Branch("main".into())),
        "{status:?}"
    );
    assert!(
        status.contains(&StatusItem::GitAheadBehind {
            ahead: 2,
            behind: 0
        }),
        "{status:?}"
    );
    // .git の中も監視する
    let a = open(&mut h, &wpath("a.txt"), false);
    let out = h.done(&a, loaded("one\ntwo\nthree\n"));
    let w = watched(&h.effects).unwrap();
    assert!(w.contains(&repo.git_dir), "{w:?}");
    // 開いたら index の内容を読み、比べる
    let base = job_of(&out, |k| matches!(k, JobKind::GitBase { .. })).expect("index の内容");
    let out = h.done(
        &base,
        JobOutcome::GitBase(Ok(Some(Text::from_str("one\nTWO\nthree\nfour\n")))),
    );
    finish_marks(&mut h, &out);
    assert_eq!(
        gutter_marks(&h)[..4],
        [
            None,
            Some(DiffKind::Modified),
            None,
            Some(DiffKind::Removed)
        ]
    );
    // 行を足すと、比べ直すまでは印を写す
    h.cmd("tree.leave");
    h.effects.clear();
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert_eq!(h.text(), "\none\ntwo\nthree\n");
    assert_eq!(gutter_marks(&h)[1..3], [None, Some(DiffKind::Modified)]);
    let mut out = Vec::new();
    for t in timers(&h.effects) {
        out.extend(h.send(CoreEvent::Service(ServiceEvent::Timer(t))));
    }
    finish_marks(&mut h, &out);
    assert_eq!(
        gutter_marks(&h)[..3],
        [Some(DiffKind::Added), None, Some(DiffKind::Modified)]
    );
    // index が変わった通知で、状態と index の内容を読み直す
    let out = h.send(CoreEvent::Service(ServiceEvent::FileChanged {
        path: Some(repo.git_dir.join("index")),
        kind: FileChange::Changed,
    }));
    let t = *timers(&out).last().unwrap();
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(t)));
    assert!(job_of(&out, |k| matches!(k, JobKind::GitStatus(_))).is_some());
    let base = job_of(&out, |k| matches!(k, JobKind::GitBase { .. })).expect("index の内容");
    // ステージした: 本文と同じ内容なら印は消える
    let out = h.done(
        &base,
        JobOutcome::GitBase(Ok(Some(Text::from_str("\none\ntwo\nthree\n")))),
    );
    finish_marks(&mut h, &out);
    assert!(gutter_marks(&h).iter().all(Option::is_none));
    // リポジトリの外のファイルには出さない
    let b = open(&mut h, &wp("C:\\elsewhere\\b.txt"), false);
    let out = h.done(&b, loaded("x\n"));
    assert!(job_of(&out, |k| matches!(k, JobKind::GitBase { .. })).is_none());
}

/// 色付けの依頼のうち、最後のものの (簡易か、言語)。
fn last_syntax(out: &[CoreEffect]) -> Option<(bool, &'static str)> {
    out.iter().rev().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Syntax(evo_core::jobs::SyntaxRequest::Update {
            lite,
            language,
            ..
        })) => Some((*lite, *language)),
        _ => None,
    })
}

fn language_status(h: &H) -> Option<String> {
    h.core.shell().status.iter().find_map(|s| match s {
        StatusItem::Language { name, .. } => Some(name.clone()),
        _ => None,
    })
}

#[test]
fn large_files_switch_to_lite_highlighting() {
    // 04 §9.5、ADR-0058: 2MB を超えたら簡易の色付け、10MB を超えたら色を付けない
    let mut h = H::new();
    let line = "{\"key\": [1, 2, 3], \"name\": \"value\"},\n";
    let big = line.repeat(2 * 1024 * 1024 / line.len() + 10);
    let load = open(&mut h, &wp("C:\\data\\big.json"), false);
    let out = h.done(&load, loaded(&big));
    assert_eq!(last_syntax(&out), Some((true, "json")));
    assert_eq!(language_status(&h).as_deref(), Some("JSON (簡易)"));

    // 2MB 以下に減らしても、開き直すまで簡易のまま
    h.cmd("edit.select_all");
    let out = h.key(KeyCode::Char('1'), Modifiers::NONE);
    assert_eq!(h.text(), "1");
    assert_eq!(last_syntax(&out), Some((true, "json")));
    assert_eq!(language_status(&h).as_deref(), Some("JSON (簡易)"));

    // 言語を選び直すと、そのときの大きさで決め直す
    let out = h.cmd_args(
        "view.set_language",
        Value::object([("language", Value::from("json"))]),
    );
    assert_eq!(last_syntax(&out), Some((false, "json")));
    assert_eq!(language_status(&h).as_deref(), Some("JSON"));

    // 2MB 以下の文書は構文の木
    let load = open(&mut h, &wp("C:\\data\\small.json"), false);
    let out = h.done(&load, loaded("{\"a\": 1}\n"));
    assert_eq!(last_syntax(&out), Some((false, "json")));

    // 10MB を超えると色を付けない
    let huge = line.repeat(10 * 1024 * 1024 / line.len() + 10);
    let load = open(&mut h, &wp("C:\\data\\huge.json"), false);
    let out = h.done(&load, loaded(&huge));
    assert_eq!(last_syntax(&out), None);
    assert_eq!(language_status(&h), None);
}

#[test]
fn long_lines_block_tree_but_not_lite() {
    // ADR-0033、04 §9.5: 長い行のある文書は、木では色を付けず、簡易ではその行だけ付けない
    let mut h = H::new();
    let load = open(&mut h, &wp("C:\\data\\long.json"), false);
    let JobOutcome::Loaded(mut l) = loaded("{\"a\": 1}\n") else {
        panic!()
    };
    l.max_line_len = 200_000;
    let out = h.done(&load, JobOutcome::Loaded(l));
    assert_eq!(last_syntax(&out), None);
    assert_eq!(language_status(&h), None);

    let line = "{\"key\": [1, 2, 3], \"name\": \"value\"},\n";
    let big = line.repeat(2 * 1024 * 1024 / line.len() + 10);
    let load = open(&mut h, &wp("C:\\data\\long-big.json"), false);
    let JobOutcome::Loaded(mut l) = loaded(&big) else {
        panic!()
    };
    l.max_line_len = 200_000;
    let out = h.done(&load, JobOutcome::Loaded(l));
    assert_eq!(last_syntax(&out), Some((true, "json")));
}

#[test]
fn lite_label_follows_ui_language() {
    let mut h = H::with(Settings {
        ui_language: evo_core::settings::UiLanguage::En,
        ..Settings::default()
    });
    let line = "{\"key\": [1, 2, 3], \"name\": \"value\"},\n";
    let big = line.repeat(2 * 1024 * 1024 / line.len() + 10);
    let load = open(&mut h, &wp("C:\\data\\big.json"), false);
    h.done(&load, loaded(&big));
    assert_eq!(language_status(&h).as_deref(), Some("JSON (basic)"));
}

/// 信頼していないフォルダでは git を動かさず、確認画面で信頼したら始める (v0.5。ADR-0068、ADR-0069)。
#[test]
fn git_waits_for_trust_and_asks_once() {
    use evo_core::jobs::GitMissing;
    let mut h = H::new();
    let root = PathBuf::from(wpath("w"));
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("w")))]),
    );
    // `.git` がなければ尋ねない
    let probe = job_of(&out, |k| matches!(k, JobKind::GitProbe(_))).expect("`.git` を見る");
    let out2 = h.done(&probe, JobOutcome::GitProbe(false));
    assert_eq!(h.confirm_message(), None);
    assert!(job_of(&out2, |k| matches!(k, JobKind::GitDiscover(_))).is_none());
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("w")))]),
    );
    let probe = job_of(&out, |k| matches!(k, JobKind::GitProbe(_))).expect("`.git` を見る");
    let out = h.done(&probe, JobOutcome::GitProbe(true));
    assert!(
        job_of(&out, |k| matches!(k, JobKind::GitDiscover(_))).is_none(),
        "信頼する前に git を動かした"
    );
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-trust"));
    assert!(
        h.core.shell().status.contains(&StatusItem::Restricted),
        "{:?}",
        h.core.shell().status
    );
    let c = h.core.shell().confirm.expect("確認");
    let ids: Vec<String> = c.choices.iter().map(|(m, _)| m.id.clone()).collect();
    assert_eq!(
        ids,
        [
            "choice-trust-folder",
            "choice-trust-parent",
            "choice-trust-once",
            "choice-trust-no"
        ]
    );
    // 「信頼しない」: その起動の間は尋ねない
    let out = h.choose(3);
    assert!(job_of(&out, |k| matches!(k, JobKind::GitDiscover(_))).is_none());
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("w")))]),
    );
    let probe = job_of(&out, |k| matches!(k, JobKind::GitProbe(_))).expect("`.git` を見る");
    h.done(&probe, JobOutcome::GitProbe(true));
    assert_eq!(h.confirm_message(), None);
    // コマンドを選ぶと尋ね直す。「今回だけ」で始まり、trust.toml には書かない
    h.cmd("git.changes");
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-trust"));
    let out = h.choose(2);
    assert!(job_of(&out, |k| matches!(k, JobKind::UpdateTrust { .. })).is_none());
    let disc = job_of(&out, |k| matches!(k, JobKind::GitDiscover(_))).expect("探す");
    assert_eq!(h.core.workspace_trusted(), Some(true));
    // git がないときは「未対応」
    h.done(&disc, JobOutcome::GitRepo(Err(GitMissing::NotFound)));
    assert!(
        h.core.shell().status.contains(&StatusItem::GitUnavailable),
        "{:?}",
        h.core.shell().status
    );
    assert!(h.core.trust_list().is_empty());
    let _ = root;
}

#[test]
fn update_check_asks_and_installs() {
    use evo_core::jobs::UpdateFound;
    let mut h = H::new();
    // 最新のとき
    let out = h.cmd("app.check_update");
    let j = job_of(&out, |k| matches!(k, JobKind::UpdateCheck { auto: false })).expect("調べる");
    assert!(
        h.core
            .shell()
            .status
            .iter()
            .any(|s| matches!(s, StatusItem::Job(m) if m.id == "status-update-checking"))
    );
    h.done(&j, JobOutcome::UpdateChecked(Ok(None)));
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-update-latest")
    );
    // 新しい版があるとき: 確認の枠にノートの最初の 10 行
    let out = h.cmd("app.check_update");
    let j = job_of(&out, |k| matches!(k, JobKind::UpdateCheck { .. })).expect("調べる");
    let notes: String = (1..=12).map(|i| format!("line {i}\n")).collect();
    h.done(
        &j,
        JobOutcome::UpdateChecked(Ok(Some(UpdateFound {
            tag: "v9.0.0".into(),
            notes: format!("\n{notes}"),
            page: "https://github.com/hiromimie/evoeditor/releases/tag/v9.0.0".into(),
            package_command: None,
        }))),
    );
    let c = h.core.shell().confirm.expect("確認");
    assert_eq!(c.message.id, "confirm-update");
    assert_eq!(c.details.len(), 10);
    assert_eq!(c.details[0], "line 1");
    // リリースのページを開く
    let out = h.choose(1);
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::OpenUrl(u)) if u.ends_with("/v9.0.0")
    )));
    // もう一度調べて「更新する」
    let out = h.cmd("app.check_update");
    let j = job_of(&out, |k| matches!(k, JobKind::UpdateCheck { .. })).expect("調べる");
    h.done(
        &j,
        JobOutcome::UpdateChecked(Ok(Some(UpdateFound {
            tag: "v9.0.0".into(),
            notes: String::new(),
            page: "https://github.com/hiromimie/evoeditor/releases/tag/v9.0.0".into(),
            package_command: None,
        }))),
    );
    let out = h.choose(0);
    let inst = job_of(
        &out,
        |k| matches!(k, JobKind::UpdateInstall { tag } if tag == "v9.0.0"),
    )
    .expect("更新する");
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-update-downloading")
    );
    h.send(CoreEvent::Service(ServiceEvent::Partial {
        id: inst.id,
        outcome: JobOutcome::UpdateProgress(1_048_576, Some(2_097_152)),
    }));
    let c = h.core.shell().confirm.expect("進み具合");
    assert_eq!(
        c.message.get("progress"),
        Some(&evo_ui::MessageArg::from("1.0 / 2.0 MB".to_string()))
    );
    h.done(&inst, JobOutcome::UpdateInstalled(Ok("v9.0.0".into())));
    assert_eq!(h.confirm_message(), None);
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-update-done")
    );
    // 落としている途中で Esc: 止める
    let out = h.cmd("app.check_update");
    let j = job_of(&out, |k| matches!(k, JobKind::UpdateCheck { .. })).expect("調べる");
    h.done(
        &j,
        JobOutcome::UpdateChecked(Ok(Some(UpdateFound {
            tag: "v9.0.0".into(),
            notes: String::new(),
            page: "https://github.com/hiromimie/evoeditor/releases".into(),
            package_command: None,
        }))),
    );
    h.choose(0);
    let out = h.key(KeyCode::Esc, Modifiers::NONE);
    assert!(
        out.iter()
            .any(|e| matches!(e, CoreEffect::Service(ServiceEffect::CancelJob(_))))
    );
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-update-cancelled")
    );
}

#[test]
fn github_sign_in_shows_the_code_and_reports_the_account() {
    use evo_core::jobs::{GithubAccount, GithubCode};
    let mut h = H::new();
    let out = h.cmd("github.sign_in");
    let j = job_of(&out, |k| matches!(k, JobKind::GithubSignIn)).expect("サインイン");
    // 動いている間は重ねない
    h.cmd("github.status");
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-github-busy")
    );
    let out = h.send(CoreEvent::Service(ServiceEvent::Partial {
        id: j.id,
        outcome: JobOutcome::GithubCode(GithubCode {
            user_code: "ABCD-1234".into(),
            uri: "https://github.com/login/device".into(),
        }),
    }));
    // コードはクリップボードにも写す
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Ui(Effect::Clipboard(evo_ui::ClipboardRequest::Write(t))) if t == "ABCD-1234"
    )));
    let c = h.core.shell().confirm.expect("コード");
    assert_eq!(c.message.id, "confirm-github-code");
    // ブラウザーで開いても待ち続ける
    let out = h.choose(0);
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::OpenUrl(u)) if u == "https://github.com/login/device"
    )));
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-github-code"));
    h.done(
        &j,
        JobOutcome::GithubAccount(Ok(Some(GithubAccount {
            login: "octo".into(),
            stored: true,
        }))),
    );
    assert_eq!(h.confirm_message(), None);
    let n = h.core.shell().notice.expect("知らせ");
    assert_eq!(n.message.id, "notice-github-signed-in");
    // Esc でやめる
    let out = h.cmd("github.sign_in");
    let j = job_of(&out, |k| matches!(k, JobKind::GithubSignIn)).expect("サインイン");
    h.send(CoreEvent::Service(ServiceEvent::Partial {
        id: j.id,
        outcome: JobOutcome::GithubCode(GithubCode {
            user_code: "WXYZ-0000".into(),
            uri: "https://github.com/login/device".into(),
        }),
    }));
    let out = h.key(KeyCode::Esc, Modifiers::NONE);
    assert!(
        out.iter()
            .any(|e| matches!(e, CoreEffect::Service(ServiceEffect::CancelJob(_))))
    );
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-github-cancelled")
    );
    // 状態とサインアウト
    let out = h.cmd("github.status");
    let j = job_of(&out, |k| matches!(k, JobKind::GithubStatus)).expect("状態");
    h.done(&j, JobOutcome::GithubAccount(Ok(None)));
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-github-not-signed-in")
    );
    let out = h.cmd("github.sign_out");
    let j = job_of(&out, |k| matches!(k, JobKind::GithubSignOut)).expect("サインアウト");
    h.done(&j, JobOutcome::GithubAccount(Ok(None)));
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-github-signed-out")
    );
}

#[test]
fn update_of_a_package_shows_the_command_and_does_not_install() {
    use evo_core::jobs::UpdateFound;
    let mut h = H::new();
    let out = h.cmd("app.check_update");
    let j = job_of(&out, |k| matches!(k, JobKind::UpdateCheck { .. })).expect("調べる");
    let command = "sudo apt install ./evoeditor_9.0.0-1_amd64.deb";
    h.done(
        &j,
        JobOutcome::UpdateChecked(Ok(Some(UpdateFound {
            tag: "v9.0.0".into(),
            notes: "line 1\n".into(),
            page: "https://github.com/hiromimie/evoeditor/releases/tag/v9.0.0".into(),
            package_command: Some(command.into()),
        }))),
    );
    let c = h.core.shell().confirm.expect("確認");
    assert_eq!(c.message.id, "confirm-update-package");
    assert_eq!(c.details, [command, "", "line 1"]);
    // 「更新する」はなく、最初の選択はリリースのページを開く
    let out = h.choose(0);
    assert!(job_of(&out, |k| matches!(k, JobKind::UpdateInstall { .. })).is_none());
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::OpenUrl(u)) if u.ends_with("/v9.0.0")
    )));
}

#[test]
fn update_check_on_start_only_shows_status() {
    use evo_core::jobs::UpdateFound;
    let mut h = H::with(Settings {
        update_check_on_start: true,
        ..Default::default()
    });
    let now = h.now;
    h.core.schedule_update_check(now);
    let out = h.cmd("app.no_such_command_to_flush");
    let timer = out
        .iter()
        .find_map(|e| match e {
            CoreEffect::Service(ServiceEffect::Timer { id, at }) => Some((*id, *at)),
            _ => None,
        })
        .expect("タイマー");
    assert_eq!(timer.1, now + Duration::from_secs(5));
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(timer.0)));
    let j = job_of(&out, |k| matches!(k, JobKind::UpdateCheck { auto: true })).expect("調べる");
    h.done(
        &j,
        JobOutcome::UpdateChecked(Ok(Some(UpdateFound {
            tag: "v9.0.0".into(),
            notes: String::new(),
            page: "https://github.com/hiromimie/evoeditor/releases".into(),
            package_command: None,
        }))),
    );
    assert_eq!(h.confirm_message(), None, "起動のときは確認の枠を出さない");
    assert!(
        h.core
            .shell()
            .status
            .iter()
            .any(|s| matches!(s, StatusItem::Job(m) if m.id == "status-update-available"))
    );
}

#[test]
fn multi_cursor_add_type_paste_and_escape() {
    let mut h = H::with(Settings {
        eol_default: Eol::Lf,
        ..Default::default()
    });
    h.ui(Event::Paste {
        text: "foo x foo\nfoo y\nbar\n".into(),
        source: evo_ui::PasteSource::Bracketed,
    });
    h.key(KeyCode::Home, Modifiers::CTRL);
    // Ctrl+D: 空ならカーソルの単語を選び、次からは同じ文字列の次の一致を足す
    h.key(KeyCode::Char('d'), Modifiers::CTRL);
    h.key(KeyCode::Char('d'), Modifiers::CTRL);
    h.key(KeyCode::Char('d'), Modifiers::CTRL);
    let sel = h
        .core
        .view_state(h.core.active_view())
        .unwrap()
        .selection
        .clone();
    assert_eq!(sel.ranges().len(), 3);
    assert!(h.core.shell().status.contains(&StatusItem::Cursors(3)));
    // 入力はすべての選択に効き、undo 1回で戻る
    h.typ("Q");
    assert_eq!(h.text(), "Q x Q\nQ y\nbar\n");
    h.key(KeyCode::Char('z'), Modifiers::CTRL);
    assert_eq!(h.text(), "foo x foo\nfoo y\nbar\n");
    // Esc で主のカーソルだけ
    h.key(KeyCode::Esc, Modifiers::NONE);
    let sel = h
        .core
        .view_state(h.core.active_view())
        .unwrap()
        .selection
        .clone();
    assert_eq!(sel.ranges().len(), 1);
    // Ctrl+Shift+L: 一致をすべて選ぶ
    h.key(KeyCode::Home, Modifiers::CTRL);
    h.key(KeyCode::Char('l'), Modifiers::CTRL_SHIFT);
    let sel = h
        .core
        .view_state(h.core.active_view())
        .unwrap()
        .selection
        .clone();
    assert_eq!(sel.ranges().len(), 3);
    // 行の数とカーソルの数が同じなら、1行ずつ配る
    h.ui(Event::Paste {
        text: "1\n2\n3\n".into(),
        source: evo_ui::PasteSource::Clipboard,
    });
    assert_eq!(h.text(), "1 x 2\n3 y\nbar\n");
    // Ctrl+K Shift+↓: 下の行の同じ桁にカーソルを足す (Alt のキーは既定にない。ADR-0080)
    h.key(KeyCode::Esc, Modifiers::NONE);
    h.key(KeyCode::Esc, Modifiers::NONE);
    h.key(KeyCode::Home, Modifiers::CTRL);
    for _ in 0..2 {
        h.key(KeyCode::Char('k'), Modifiers::CTRL);
        h.key(KeyCode::Down, Modifiers::SHIFT);
    }
    h.typ("> ");
    assert_eq!(h.text(), "> 1 x 2\n> 3 y\n> bar\n");
    // 行の操作は、まとめた行に1回だけ
    h.cmd("edit.duplicate_lines_down");
    assert_eq!(h.text(), "> 1 x 2\n> 3 y\n> bar\n> 1 x 2\n> 3 y\n> bar\n");
}

fn lsp_reqs(out: &[CoreEffect]) -> Vec<evo_core::jobs::LspRequest> {
    out.iter()
        .filter_map(|e| match e {
            CoreEffect::Service(ServiceEffect::Lsp(r)) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn language_server_gets_documents_and_shows_diagnostics() {
    use evo_core::jobs::{Diag, LspEvent, LspRequest, LspServerState};
    use evo_ui::{DiagSeverity, ViewRequest};
    let mut h = H::new();
    // 信頼していないフォルダでは渡さない
    let a = open(&mut h, &wpath("a.rs"), false);
    let out = h.done(&a, loaded("fn main() {\n    let x = 1;\n}\n"));
    assert!(lsp_reqs(&out).is_empty());
    // 信頼したら、開いている文書を渡す
    let root = PathBuf::from(wpath(""));
    h.core.set_trust_list(vec![root.clone()]);
    let b = open(&mut h, &wpath("b.rs"), false);
    let out = h.done(&b, loaded("fn b() {}\n"));
    let reqs = lsp_reqs(&out);
    let [LspRequest::Open(o)] = &reqs[..] else {
        panic!("{reqs:?}")
    };
    assert_eq!(o.language, "rust");
    assert_eq!(o.version, h.core.document(o.doc).unwrap().version);
    let doc = o.doc;
    // 起動中は印を出す
    let status = h.core.shell().status;
    assert!(status.contains(&StatusItem::LanguageServer { starting: true }));
    h.send(CoreEvent::Service(ServiceEvent::Lsp(LspEvent::State {
        docs: vec![doc],
        state: LspServerState::Running,
    })));
    // 入力は変更として送る
    h.key(KeyCode::End, Modifiers::NONE);
    let out = h.ui(Event::Key(KeyEvent::new(
        KeyCode::Char('x'),
        Modifiers::NONE,
    )));
    let reqs = lsp_reqs(&out);
    std::assert_matches!(&reqs[..], [LspRequest::Change { doc: d, .. }, LspRequest::Query { .. }] if *d == doc, "{reqs:?}");
    let version = h.core.document(doc).unwrap().version;
    h.send(CoreEvent::Service(ServiceEvent::Lsp(
        LspEvent::Diagnostics {
            doc,
            version,
            items: vec![
                Diag {
                    range: 3..4,
                    severity: DiagSeverity::Error,
                    message: "rustc: expected item\nmore".into(),
                },
                Diag {
                    range: 0..2,
                    severity: DiagSeverity::Warning,
                    message: "unused".into(),
                },
            ],
        },
    )));
    let status = h.core.shell().status;
    assert!(status.contains(&StatusItem::Diagnostics {
        errors: 1,
        warnings: 1
    }));
    // 行番号の左に印、範囲に下線
    let vm = h.core.view(
        &ViewRequest {
            view: h.core.shell().editor,
            rows: 5,
        },
        &Env {
            layout: &h.layout,
            now: h.now,
        },
    );
    assert!(vm.diag_column);
    assert_eq!(vm.lines[0].gutter.diag, Some(DiagSeverity::Error));
    assert!(vm.lines[0].segments.iter().any(|s| {
        s.decorations
            .contains(&evo_ui::Decoration::Diagnostic("error".into()))
    }));
    // F8 で次の診断へ。カーソルの診断を状態表示に出す
    h.key(KeyCode::Home, Modifiers::CTRL);
    h.cmd("lsp.next_diagnostic");
    let status = h.core.shell().status;
    assert!(
        status.contains(&StatusItem::DiagnosticHere(
            DiagSeverity::Error,
            "rustc: expected item".into()
        )),
        "{status:?}"
    );
    // 診断は編集に合わせて動く
    h.key(KeyCode::Home, Modifiers::CTRL);
    h.typ("//");
    let d = h.core.document(doc).unwrap();
    let diags = &d.text.to_string_lossless();
    assert!(diags.starts_with("//fn"));
    // 開いていないファイルの診断は係に尋ねる。答えの中の、開いている文書の分は使わない
    let out = h.cmd("lsp.diagnostics");
    let [LspRequest::Published] = &lsp_reqs(&out)[..] else {
        panic!("{:?}", lsp_reqs(&out))
    };
    let at = |name: &str, line: usize, preview: &str| FileHits {
        path: PathBuf::from(wpath(name)),
        hits: vec![Hit {
            line,
            column: 2,
            preview: preview.into(),
        }],
    };
    let answer = |files: Vec<FileHits>| {
        CoreEvent::Service(ServiceEvent::Lsp(LspEvent::Published {
            files,
            capped: false,
        }))
    };
    h.send(answer(vec![
        at("a.rs", 6, "E rustc: closed"),
        at("b.rs", 0, "E stale"),
    ]));
    let list = h.text();
    assert!(list.contains("a.rs (1)\n"), "{list}");
    assert!(list.contains("E rustc: closed"), "{list}");
    assert!(list.contains("b.rs (2)"), "{list}");
    assert!(!list.contains("stale"), "{list}");
    // F5 で求め直す。尋ねていない答えは使わない
    let out = h.key(KeyCode::F(5), Modifiers::NONE);
    assert_eq!(lsp_reqs(&out).len(), 1);
    h.send(answer(Vec::new()));
    assert!(!h.text().contains("closed"), "{}", h.text());
    h.send(answer(vec![at("a.rs", 6, "E late")]));
    assert!(!h.text().contains("late"));
    // 閉じたら渡すのをやめる (未保存なので捨てる)
    for _ in 0..4 {
        if h.core.document(doc).is_none() {
            break;
        }
        h.cmd("tab.close");
        if h.confirm_message().as_deref() == Some("confirm-unsaved") {
            h.choose(1);
        }
    }
    assert!(h.core.document(doc).is_none());
    let all = lsp_reqs(&h.effects);
    assert!(
        all.iter()
            .any(|r| matches!(r, LspRequest::Close(d) if *d == doc)),
        "{all:?}"
    );
    let _ = root;
}

/// 言語サーバーにつないだ Rust の文書を開く (動いている状態)。
fn lsp_doc(h: &mut H, name: &str, text: &str) -> evo_core::jobs::DocId {
    use evo_core::jobs::{LspEvent, LspRequest, LspServerState};
    h.core.set_trust_list(vec![PathBuf::from(wpath(""))]);
    let j = open(h, &wpath(name), false);
    let out = h.done(&j, loaded(text));
    let reqs = lsp_reqs(&out);
    let [LspRequest::Open(o)] = &reqs[..] else {
        panic!("{reqs:?}")
    };
    let doc = o.doc;
    h.send(CoreEvent::Service(ServiceEvent::Lsp(LspEvent::Triggers {
        docs: vec![doc],
        chars: vec!['.'],
        signature: Vec::new(),
    })));
    h.send(CoreEvent::Service(ServiceEvent::Lsp(LspEvent::State {
        docs: vec![doc],
        state: LspServerState::Running,
    })));
    doc
}

/// 最後に送った問い合わせ (番号、位置、種類)。
fn last_query(out: &[CoreEffect]) -> Option<(u64, usize, evo_core::jobs::LspQuery)> {
    use evo_core::jobs::LspRequest;
    lsp_reqs(out).into_iter().rev().find_map(|r| match r {
        LspRequest::Query { id, pos, kind, .. } => Some((id, pos, kind)),
        _ => None,
    })
}

fn lsp_answer(h: &mut H, id: u64, answer: evo_core::jobs::LspAnswer) -> Vec<CoreEffect> {
    h.send(CoreEvent::Service(ServiceEvent::Lsp(
        evo_core::jobs::LspEvent::Answer { id, answer },
    )))
}

/// 表示行の装飾は、表示行の範囲に絞って求めても、選択、診断、一致の印が今までと同じに付く
/// (ADR-0072)。行をまたぐ診断と、たくさんの選択で確かめる。
#[test]
fn decorations_follow_ranges_across_rows() {
    use evo_core::jobs::{Diag, LspEvent, LspServerState};
    use evo_ui::{DiagSeverity, ViewModel};
    let mut h = H::new();
    let root = PathBuf::from(wpath(""));
    h.core.set_trust_list(vec![root]);
    let a = open(&mut h, &wpath("c.rs"), false);
    let src = "ab x ab\nzz\nab ab\nq ab\n";
    let out = h.done(&a, loaded(src));
    let doc = lsp_reqs(&out)
        .iter()
        .find_map(|r| match r {
            evo_core::jobs::LspRequest::Open(o) => Some(o.doc),
            _ => None,
        })
        .expect("言語サーバーに渡す");
    h.send(CoreEvent::Service(ServiceEvent::Lsp(LspEvent::State {
        docs: vec![doc],
        state: LspServerState::Running,
    })));
    let version = h.core.document(doc).unwrap().version;
    // 1行目の x から3行目の先頭までの診断 (行をまたぐ) と、4行目の q
    h.send(CoreEvent::Service(ServiceEvent::Lsp(
        LspEvent::Diagnostics {
            doc,
            version,
            items: vec![
                Diag {
                    range: 3..12,
                    severity: DiagSeverity::Warning,
                    message: "long".into(),
                },
                Diag {
                    range: 17..18,
                    severity: DiagSeverity::Error,
                    message: "q".into(),
                },
            ],
        },
    )));
    // ab をすべて選ぶ
    h.key(KeyCode::Home, Modifiers::CTRL);
    h.key(KeyCode::Right, Modifiers::SHIFT);
    h.key(KeyCode::Right, Modifiers::SHIFT);
    h.cmd("selection.select_all_matches");
    let vm: ViewModel = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows: 10,
        },
        &Env {
            layout: &h.layout,
            now: h.now,
        },
    );
    // 書記素ごとに (文字, 選択か, 診断の名前) を並べる
    let marks = |line: usize| -> Vec<(String, bool, Option<String>)> {
        vm.lines[line]
            .segments
            .iter()
            .flat_map(|s| {
                let sel = s.decorations.contains(&Decoration::Selection);
                let diag = s.decorations.iter().find_map(|d| match d {
                    Decoration::Diagnostic(n) => Some(n.to_string()),
                    _ => None,
                });
                s.text
                    .chars()
                    .map(move |c| (c.to_string(), sel, diag.clone()))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let w = Some("warning".to_string());
    let sel_of = |line: usize| -> String {
        marks(line)
            .iter()
            .map(|(c, s, _)| if *s { c.to_uppercase() } else { c.clone() })
            .collect()
    };
    assert_eq!(sel_of(0), "AB x AB");
    assert_eq!(sel_of(1), "zz");
    assert_eq!(sel_of(2), "AB AB");
    assert_eq!(sel_of(3), "q AB");
    // 行をまたぐ診断は、2行目の全部と1行目の x から後ろに付く
    let l0 = marks(0);
    assert_eq!(l0[2].2, None);
    assert_eq!(l0[3].2, w);
    assert!(marks(1).iter().all(|m| m.2 == w));
    assert_eq!(marks(3)[0].2, Some("error".to_string()));
    assert_eq!(marks(3)[2].2, None);
    // 下へスクロールして、診断の始まりが画面の外でも、続きの行に印が付く
    h.ui(Event::Scroll {
        view: h.core.active_view(),
        amount: evo_ui::ScrollAmount::Lines(1),
    });
    let vm2 = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows: 2,
        },
        &Env {
            layout: &h.layout,
            now: h.now,
        },
    );
    assert_eq!(vm2.lines[0].line, 1);
    assert!(vm2.lines[0].segments.iter().all(|s| {
        s.decorations
            .contains(&Decoration::Diagnostic("warning".into()))
    }));
}

#[test]
fn completion_popup_filters_and_inserts_with_extra_edits() {
    use evo_core::jobs::{CompletionItem, LspAnswer, LspQuery};
    use evo_ui::PopupKind;
    let mut h = H::new();
    let _doc = lsp_doc(&mut h, "c.rs", "fn main() {\n    s.\n}\n");
    // 区切りの文字で求める
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::End, Modifiers::NONE);
    h.key(KeyCode::Backspace, Modifiers::NONE);
    let out = h.ui(Event::Key(KeyEvent::new(
        KeyCode::Char('.'),
        Modifiers::NONE,
    )));
    let (id, pos, kind) = last_query(&out).expect("補完を求める");
    assert_eq!(kind, LspQuery::Completion { trigger: Some('.') });
    assert_eq!(pos, 18);
    let item = |label: &str, extra: Vec<(std::ops::Range<usize>, String)>| CompletionItem {
        label: label.into(),
        detail: Some("fn()".into()),
        filter: label.into(),
        range: 18..18,
        insert: format!("{label}()"),
        extra,
        ..Default::default()
    };
    lsp_answer(
        &mut h,
        id,
        LspAnswer::Completion {
            items: vec![
                item("len", Vec::new()),
                item("lines", vec![(0..0, "use x;\n".into())]),
                item("push", Vec::new()),
            ],
            incomplete: false,
        },
    );
    let Some(PopupKind::List { items, total, .. }) = h.core.shell().popup.map(|p| p.kind) else {
        panic!("一覧が出る")
    };
    assert_eq!(total, 3);
    assert_eq!(items[0].label, "len");
    // 入力を続けると手元で絞り込む (尋ね直さない)
    let out = h.ui(Event::Key(KeyEvent::new(
        KeyCode::Char('l'),
        Modifiers::NONE,
    )));
    assert!(last_query(&out).is_none());
    let Some(PopupKind::List { total, .. }) = h.core.shell().popup.map(|p| p.kind) else {
        panic!("一覧が出る")
    };
    assert_eq!(total, 2);
    // ↓ で選び、Enter で入れる。ほかの所の編集も同じ1回の undo
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert_eq!(h.text(), "use x;\nfn main() {\n    s.lines()\n}\n");
    assert!(h.core.shell().popup.is_none());
    h.cmd("edit.undo");
    assert_eq!(h.text(), "fn main() {\n    s.l\n}\n");
    // Ctrl+Space で求め、候補がなければ知らせる
    let out = h.key(KeyCode::Char(' '), Modifiers::CTRL);
    let (id, _, kind) = last_query(&out).expect("補完を求める");
    assert_eq!(kind, LspQuery::Completion { trigger: None });
    lsp_answer(
        &mut h,
        id,
        LspAnswer::Completion {
            items: Vec::new(),
            incomplete: false,
        },
    );
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-lsp-no-completion")
    );
    // 名前の途中の入力では、待たずに求める (ADR-0093)。Esc で閉じる
    let out = h.ui(Event::Key(KeyEvent::new(
        KeyCode::Char('i'),
        Modifiers::NONE,
    )));
    let (id, _, _) = last_query(&out).expect("補完を求める");
    lsp_answer(
        &mut h,
        id,
        LspAnswer::Completion {
            items: vec![item("lines", Vec::new())],
            incomplete: false,
        },
    );
    assert!(h.core.shell().popup.is_some());
    h.key(KeyCode::Esc, Modifiers::NONE);
    assert!(h.core.shell().popup.is_none());
}

/// 補完の候補 (範囲は `range`、入れる文字列は見出しと同じ)。
fn comp(label: &str, range: std::ops::Range<usize>) -> evo_core::jobs::CompletionItem {
    evo_core::jobs::CompletionItem {
        label: label.into(),
        detail: None,
        filter: label.into(),
        range,
        insert: label.into(),
        extra: Vec::new(),
        ..Default::default()
    }
}

/// 出ている一覧の見出し (出ていなければ空)。
fn comp_labels(h: &H) -> Vec<String> {
    match h.core.shell().popup.map(|p| p.kind) {
        Some(evo_ui::PopupKind::List { items, .. }) => items.into_iter().map(|i| i.label).collect(),
        _ => Vec::new(),
    }
}

fn comp_answer(
    h: &mut H,
    id: u64,
    items: Vec<evo_core::jobs::CompletionItem>,
    incomplete: bool,
) -> Vec<CoreEffect> {
    use evo_core::jobs::LspAnswer;
    lsp_answer(h, id, LspAnswer::Completion { items, incomplete })
}

fn char_key(h: &mut H, c: char) -> Vec<CoreEffect> {
    h.ui(Event::Key(KeyEvent::new(KeyCode::Char(c), Modifiers::NONE)))
}

/// 答えを待つ間に続けて打っても取り消さず、届いた答えを今の本文に写して使う (ADR-0093)。
#[test]
fn completion_survives_typing_while_waiting() {
    use evo_core::jobs::LspRequest;
    let mut h = H::new();
    let _doc = lsp_doc(&mut h, "w.rs", "\n");
    let out = char_key(&mut h, 'l');
    let (id, pos, _) = last_query(&out).expect("1文字目で求める");
    assert_eq!(pos, 1);
    for c in ['i', 'n'] {
        let out = char_key(&mut h, c);
        assert!(
            lsp_reqs(&out)
                .iter()
                .all(|r| matches!(r, LspRequest::Change { .. })),
            "取り消しも尋ね直しもしない"
        );
    }
    let out = comp_answer(
        &mut h,
        id,
        vec![comp("len", 0..1), comp("lines", 0..1), comp("link", 0..1)],
        false,
    );
    assert!(last_query(&out).is_none(), "一覧が全部なら尋ね直さない");
    assert_eq!(comp_labels(&h), ["lines", "link"]);
    // 打った分も置き換える
    h.key(KeyCode::Tab, Modifiers::NONE);
    assert_eq!(h.text(), "lines\n");
}

/// 途中の一覧の古い答えは、すぐ出したうえで尋ね直す。選んだ候補は新しい答えでも選んだまま。
#[test]
fn incomplete_completion_is_shown_and_asked_again() {
    let mut h = H::new();
    let _doc = lsp_doc(&mut h, "i.rs", "\n");
    let (id, ..) = last_query(&char_key(&mut h, 'l')).expect("求める");
    char_key(&mut h, 'i');
    let out = comp_answer(
        &mut h,
        id,
        vec![comp("lines", 0..1), comp("link", 0..1)],
        true,
    );
    assert_eq!(comp_labels(&h), ["lines", "link"]);
    let (id, pos, _) = last_query(&out).expect("尋ね直す");
    assert_eq!(pos, 2);
    h.key(KeyCode::Down, Modifiers::NONE);
    let out = comp_answer(
        &mut h,
        id,
        vec![comp("lima", 0..2), comp("lines", 0..2), comp("link", 0..2)],
        true,
    );
    assert!(last_query(&out).is_none(), "本文が同じなら尋ね直さない");
    let Some(evo_ui::PopupKind::List { selected, .. }) = h.core.shell().popup.map(|p| p.kind)
    else {
        panic!("一覧が出る")
    };
    assert_eq!(selected, 2);
    // 途中の一覧は、続けて打つと尋ね直す
    assert!(last_query(&char_key(&mut h, 'n')).is_some());
}

/// 言語サーバーが途中でやめたら、本文が変わっているときだけ尋ね直す。名前の外に出たら取り消す。
#[test]
fn dropped_completion_is_asked_again_only_after_a_change() {
    use evo_core::jobs::{LspAnswer, LspRequest};
    let mut h = H::new();
    let _doc = lsp_doc(&mut h, "d.rs", "\n");
    let (id, ..) = last_query(&char_key(&mut h, 'l')).expect("求める");
    char_key(&mut h, 'i');
    let out = lsp_answer(&mut h, id, LspAnswer::Dropped);
    let (id, pos, _) = last_query(&out).expect("尋ね直す");
    assert_eq!(pos, 2);
    let out = lsp_answer(&mut h, id, LspAnswer::Dropped);
    assert!(last_query(&out).is_none(), "同じ本文では繰り返さない");
    let (id, ..) = last_query(&char_key(&mut h, 'n')).expect("次の文字で求める");
    let out = char_key(&mut h, ' ');
    assert!(
        lsp_reqs(&out)
            .iter()
            .any(|r| matches!(r, LspRequest::Cancel(i) if *i == id))
    );
    // 自動で求めた分の失敗は知らせない
    let (id, ..) = last_query(&char_key(&mut h, 'x')).expect("求める");
    lsp_answer(&mut h, id, LspAnswer::Failed("no".into()));
    assert!(h.core.shell().notice.is_none());
}

/// Esc で閉じたら、その名前の続きでは自動で出さない。次の名前では出す。
#[test]
fn escape_keeps_completion_closed_for_the_word() {
    let mut h = H::new();
    let _doc = lsp_doc(&mut h, "e.rs", "\n");
    let (id, ..) = last_query(&char_key(&mut h, 'l')).expect("求める");
    comp_answer(&mut h, id, vec![comp("lines", 0..1)], false);
    assert_eq!(comp_labels(&h), ["lines"]);
    h.key(KeyCode::Esc, Modifiers::NONE);
    assert!(last_query(&char_key(&mut h, 'i')).is_none());
    // Ctrl+Space では出す
    let out = h.key(KeyCode::Char(' '), Modifiers::CTRL);
    assert!(last_query(&out).is_some());
    h.key(KeyCode::Esc, Modifiers::NONE);
    char_key(&mut h, ' ');
    assert!(last_query(&char_key(&mut h, 'a')).is_some());
}

/// 打った文字と同じ候補は先頭に置き、それを選んでいる間の Enter は改行にする。
#[test]
fn enter_is_a_newline_when_the_word_is_already_typed() {
    let mut h = H::new();
    let _doc = lsp_doc(&mut h, "n.rs", "\n");
    let (id, ..) = last_query(&char_key(&mut h, 'l')).expect("求める");
    char_key(&mut h, 'e');
    char_key(&mut h, 'n');
    comp_answer(
        &mut h,
        id,
        vec![comp("len_utf8", 0..1), comp("len", 0..1)],
        false,
    );
    assert_eq!(comp_labels(&h), ["len", "len_utf8"]);
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert!(h.text().starts_with("len\n") || h.text().starts_with("len\r\n"));
    assert!(h.core.shell().popup.is_none());
    // 選び直した候補は Enter で入る
    let (id, ..) = last_query(&char_key(&mut h, 'l')).expect("求める");
    let at = h.text().rfind('l').expect("打った文字");
    comp_answer(
        &mut h,
        id,
        vec![comp("l", at..at + 1), comp("len_utf8", at..at + 1)],
        false,
    );
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert!(h.text().contains("len_utf8"));
}

#[test]
fn hover_definition_references_and_back() {
    use evo_core::jobs::{LspAnswer, LspLocation, LspQuery};
    use evo_ui::PopupKind;
    let mut h = H::new();
    let doc = lsp_doc(&mut h, "h.rs", "fn a() {}\nfn b() { a(); }\n");
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Right, Modifiers::CTRL);
    h.key(KeyCode::Right, Modifiers::CTRL);
    h.key(KeyCode::Right, Modifiers::CTRL);
    // ホバー (Ctrl+K I。ADR-0078)
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    let out = h.key(KeyCode::Char('i'), Modifiers::NONE);
    let (id, pos, kind) = last_query(&out).expect("ホバー");
    assert_eq!(kind, LspQuery::Hover);
    lsp_answer(
        &mut h,
        id,
        LspAnswer::Hover(Some("```rust\nfn a()\n```\n\nDoc".into())),
    );
    let Some(PopupKind::Text { lines, total, .. }) = h.core.shell().popup.map(|p| p.kind) else {
        panic!("ホバーが出る")
    };
    assert_eq!(total, 3);
    assert!(lines[0].code);
    // カーソルを動かすと閉じる
    h.key(KeyCode::Right, Modifiers::NONE);
    assert!(h.core.shell().popup.is_none());
    h.key(KeyCode::Left, Modifiers::NONE);
    // 定義 (F12)。1つなら開いて移り、Alt+← で戻る
    let out = h.key(KeyCode::F(12), Modifiers::NONE);
    let (id, _, kind) = last_query(&out).expect("定義");
    assert_eq!(kind, LspQuery::Definition);
    let other = wpath("lib.rs");
    let out = lsp_answer(
        &mut h,
        id,
        LspAnswer::Locations(vec![LspLocation {
            path: PathBuf::from(&other),
            line: 1,
            column: 3,
            preview: "fn x() {}".into(),
        }]),
    );
    let j = H::jobs(&out).pop().expect("開く");
    h.done(&j, loaded("a\nfn x() {}\n"));
    assert_eq!(h.text(), "a\nfn x() {}\n");
    // Ctrl+K B で戻る (ADR-0078)
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('b'), Modifiers::NONE);
    assert_eq!(h.core.main_document(), doc);
    let head = h
        .core
        .view_state(h.core.active_view())
        .unwrap()
        .selection
        .primary()
        .head;
    assert_eq!(head, pos);
    // 定義がなければ知らせる
    let out = h.key(KeyCode::F(12), Modifiers::NONE);
    let (id, _, _) = last_query(&out).expect("定義");
    lsp_answer(&mut h, id, LspAnswer::Locations(Vec::new()));
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-lsp-no-definition")
    );
    // 実装 (Ctrl+F12) と型の定義 (Ctrl+K Shift+Y)
    let out = h.key(KeyCode::F(12), Modifiers::CTRL);
    let (id, _, kind) = last_query(&out).expect("実装");
    assert_eq!(kind, LspQuery::Implementation);
    lsp_answer(&mut h, id, LspAnswer::Locations(Vec::new()));
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-lsp-no-implementation")
    );
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    let out = h.key(KeyCode::Char('Y'), Modifiers::SHIFT);
    let (id, _, kind) = last_query(&out).expect("型の定義");
    assert_eq!(kind, LspQuery::TypeDefinition);
    lsp_answer(
        &mut h,
        id,
        LspAnswer::Locations(vec![LspLocation {
            path: PathBuf::from(wpath("h.rs")),
            line: 0,
            column: 3,
            preview: "fn a() {}".into(),
        }]),
    );
    assert_eq!(h.core.main_document(), doc);
    let v = h.core.view_state(h.core.active_view()).unwrap();
    assert_eq!(v.selection.primary().head, 3);
    h.cmd("cursor.back");
    // 参照 (Shift+F12) は結果のタブに並べる
    let out = h.key(KeyCode::F(12), Modifiers::SHIFT);
    let (id, _, kind) = last_query(&out).expect("参照");
    assert_eq!(kind, LspQuery::References);
    lsp_answer(
        &mut h,
        id,
        LspAnswer::Locations(vec![
            LspLocation {
                path: PathBuf::from(wpath("h.rs")),
                line: 0,
                column: 3,
                preview: "fn a() {}".into(),
            },
            LspLocation {
                path: PathBuf::from(wpath("h.rs")),
                line: 1,
                column: 9,
                preview: "fn b() { a(); }".into(),
            },
        ]),
    );
    assert!(h.text().contains("h.rs (2)"), "{}", h.text());
}

#[test]
fn rename_reviews_then_applies_to_open_and_closed_files() {
    use evo_core::jobs::{LspAnswer, LspFileEdit, LspQuery, LspTextEdit, ReplaceSummary};
    let mut h = H::new();
    let doc = lsp_doc(&mut h, "r.rs", "fn old() {}\nfn b() { old(); }\n");
    h.key(KeyCode::Right, Modifiers::CTRL);
    h.key(KeyCode::Right, Modifiers::NONE);
    // F2 で新しい名前を尋ねる (今の名前を入れておく)
    h.key(KeyCode::F(2), Modifiers::NONE);
    let input = h.core.shell().input.expect("入力欄");
    assert_eq!(input.fields[0].text, "old");
    for _ in 0..3 {
        h.key(KeyCode::Backspace, Modifiers::NONE);
    }
    h.typ("new");
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    let (id, _, kind) = last_query(&out).expect("名前の変更");
    assert_eq!(kind, LspQuery::Rename("new".into()));
    let version = h.core.document(doc).unwrap().version;
    let te =
        |range: std::ops::Range<usize>, line: usize, column: usize, before: &str, after: &str| {
            LspTextEdit {
                range,
                text: "new".into(),
                line,
                column,
                old: "old".into(),
                before: before.into(),
                after: after.into(),
            }
        };
    lsp_answer(
        &mut h,
        id,
        LspAnswer::Rename(vec![
            LspFileEdit {
                path: PathBuf::from(wpath("r.rs")),
                doc: Some((doc, version)),
                edits: vec![
                    te(3..6, 0, 3, "fn old() {}", "fn new() {}"),
                    te(21..24, 1, 9, "fn b() { old(); }", "fn b() { new(); }"),
                ],
            },
            LspFileEdit {
                path: PathBuf::from(wpath("s.rs")),
                doc: None,
                edits: vec![te(0..3, 0, 0, "old();", "new();")],
            },
        ]),
    );
    // 置換の確認と同じ形
    let t = h.text();
    assert!(t.contains("[x]     1: fn old() {}"), "{t}");
    assert!(t.contains("-> fn new() {}"), "{t}");
    // Space で2行目を外す
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Char(' '), Modifiers::NONE);
    assert!(h.text().contains("[ ]     2:"), "{}", h.text());
    let out = h.key(KeyCode::Char('d'), Modifiers::CTRL);
    // 開いている文書は本文を変える (保存しない)。開いていないファイルは保存の手順のジョブで書く
    assert_eq!(
        h.core.document(doc).unwrap().text.to_string_lossless(),
        "fn new() {}\nfn b() { old(); }\n"
    );
    let j = job_of(&out, |k| matches!(k, JobKind::ReplaceInFiles(_))).expect("書くジョブ");
    let JobKind::ReplaceInFiles(p) = &j.kind else {
        unreachable!()
    };
    assert!(p.files.is_empty());
    assert_eq!(p.exact.len(), 1);
    assert_eq!(p.exact[0].edits, vec![(0..3, "old".into(), "new".into())]);
    h.done(
        &j,
        JobOutcome::Replaced(ReplaceSummary {
            files: 1,
            replaced: 1,
            skipped: Vec::new(),
        }),
    );
    let n = h.core.shell().notice.expect("知らせ").message;
    assert_eq!(n.id, "notice-lsp-renamed");
}

/// 信頼していないフォルダで、言語サーバーのある文書を開いたら、信頼するかを1回だけ尋ねる
/// (06 §6.6)。言語サーバーが PC になければ尋ねない。
#[test]
fn opening_a_document_with_a_server_asks_for_trust() {
    use evo_core::jobs::{LspEvent, LspRequest};
    let mut h = H::new();
    h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("w")))]),
    );
    let a = open(&mut h, &wpath("w/a.php"), false);
    let out = h.done(&a, loaded("<?php\n"));
    let reqs = lsp_reqs(&out);
    let [
        LspRequest::Find {
            doc,
            language: "php",
            command: None,
        },
    ] = &reqs[..]
    else {
        panic!("{reqs:?}")
    };
    let doc = *doc;
    assert_eq!(h.confirm_message(), None, "あると分かるまで尋ねない");
    h.send(CoreEvent::Service(ServiceEvent::Lsp(LspEvent::Found(doc))));
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-trust"));
    // 尋ねている間は、重ねて調べない
    let b = open(&mut h, &wpath("w/b.php"), false);
    let out = h.done(&b, loaded("<?php\n"));
    assert!(lsp_reqs(&out).is_empty());
    // 信頼したら、開いている文書をすべて渡す
    let out = h.choose(0);
    let opened = lsp_reqs(&out)
        .iter()
        .filter(|r| matches!(r, LspRequest::Open(_)))
        .count();
    assert_eq!(opened, 2);

    // 「信頼しない」を選んだら、その起動の間は尋ねない
    let mut h = H::new();
    h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("w")))]),
    );
    let a = open(&mut h, &wpath("w/a.php"), false);
    let out = h.done(&a, loaded("<?php\n"));
    let Some(LspRequest::Find { doc, .. }) = lsp_reqs(&out).first().cloned() else {
        panic!("調べる")
    };
    h.send(CoreEvent::Service(ServiceEvent::Lsp(LspEvent::Found(doc))));
    let out = h.choose(3);
    assert!(lsp_reqs(&out).is_empty());
    let b = open(&mut h, &wpath("w/b.php"), false);
    let out = h.done(&b, loaded("<?php\n"));
    assert!(lsp_reqs(&out).is_empty());
    assert_eq!(h.confirm_message(), None);
}

#[test]
fn language_server_commands_say_why_not_attached() {
    use evo_core::jobs::{LspEvent, LspRequest};
    let mut h = H::new();
    // 信頼していないフォルダ: わけを知らせ、信頼するかを尋ねる
    let a = open(&mut h, &wpath("a.rs"), false);
    h.done(&a, loaded("fn a() {}\n"));
    h.cmd("lsp.hover");
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-lsp-off-untrusted")
    );
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-trust"));
    // 信頼したら渡す
    let out = h.choose(0);
    let reqs = lsp_reqs(&out);
    let Some(LspRequest::Open(o)) = reqs.first() else {
        panic!("{reqs:?}")
    };
    let doc = o.doc;
    // 言語サーバーが見つからない
    h.send(CoreEvent::Service(ServiceEvent::Lsp(LspEvent::Missing {
        language: "rust".into(),
        program: "rust-analyzer".into(),
    })));
    h.send(CoreEvent::Service(ServiceEvent::Lsp(LspEvent::Detached(
        doc,
    ))));
    h.key(KeyCode::Char(' '), Modifiers::CTRL);
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-lsp-missing")
    );
    // 言語が分からない文書
    let b = open(&mut h, &wpath("b.unknownext"), false);
    h.done(&b, loaded("x\n"));
    h.key(KeyCode::F(12), Modifiers::NONE);
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-lsp-off-language")
    );
}

#[test]
fn lsp_that_cannot_start_reports_why() {
    let mut h = H::new();
    let mut told = |code, reason: Option<&str>, fix: Option<&str>| {
        h.send(CoreEvent::Service(ServiceEvent::Lsp(
            evo_core::jobs::LspEvent::NotStarted {
                language: "rust".into(),
                code,
                reason: reason.map(Into::into),
                fix: fix.map(Into::into),
            },
        )));
        h.core.shell().notice.map(|n| n.message.id.to_string())
    };
    // 直し方が分かれば、それを出す
    assert_eq!(
        told(Some(1), Some("error: x"), Some("rustup component add")).as_deref(),
        Some("notice-lsp-not-in-toolchain")
    );
    assert_eq!(
        told(Some(1), Some("error: x"), None).as_deref(),
        Some("notice-lsp-failed")
    );
    assert_eq!(told(None, None, None).as_deref(), Some("notice-lsp-quit"));
}

/// 出たファイルの操作のジョブと、その中身。
fn file_ops(out: &[CoreEffect]) -> Option<(JobRequest, Vec<evo_core::jobs::FileOp>)> {
    let j = job_of(out, |k| matches!(k, JobKind::FileOps(_)))?;
    let JobKind::FileOps(ops) = &j.kind else {
        unreachable!()
    };
    let ops = ops.clone();
    Some((j, ops))
}

/// ツリーのファイラーとしての操作 (v0.6.5。05 §2.7.1、ADR-0084)。
#[test]
fn tree_filer_basics() {
    use evo_core::jobs::{DirListing, FileOp, TreeEntry};
    let entry = |name: &str, is_dir: bool| TreeEntry {
        name: name.into(),
        is_dir,
        link: None,
        offline: false,
        ignored: false,
        hidden: name.starts_with('.'),
        size: None,
        modified: None,
    };
    let mut h = H::new();
    let root = PathBuf::from(wpath(""));
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("")))]),
    );
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読む");
    let JobKind::ListDir { show_hidden, .. } = &list.kind else {
        unreachable!()
    };
    assert!(*show_hidden);
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing {
            entries: vec![entry("sub", true), entry("a.txt", false)],
            more: 0,
        })),
    );
    // 2行目 (a.txt) を選ぶ
    h.cmd("tree.down");
    // 複製は「a (2).txt」へのコピー
    let out = h.cmd("tree.duplicate");
    let (j, ops) = file_ops(&out).expect("複製");
    let [FileOp::Copy { from, to }] = &ops[..] else {
        panic!("{ops:?}")
    };
    assert_eq!(from, &root.join("a.txt"));
    assert_eq!(to, &root.join("a (2).txt"));
    let out = h.done(&j, JobOutcome::FileOpsDone(vec![Ok(())]));
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読み直す");
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing {
            entries: vec![
                entry("sub", true),
                entry("a.txt", false),
                entry("a (2).txt", false),
            ],
            more: 0,
        })),
    );
    // 写したものを選んでいるので、元のファイルへ戻る
    h.cmd("tree.down");
    // 文脈メニュー: ファイルの行の操作を決まった並びで出す
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('.'), Modifiers::NONE);
    let p = h.core.shell().palette.expect("文脈メニュー");
    let subs = p.items.iter().flat_map(|i| &i.items);
    let all = p.items.iter().chain(subs);
    let ids: Vec<&str> = all.map(|i| i.command.as_str()).collect();
    assert_eq!(ids[0], "tree.open");
    assert!(ids.contains(&"tree.duplicate"), "{ids:?}");
    assert!(ids.contains(&"tree.copy_path"), "{ids:?}");
    h.cmd("palette.cancel");
    // パスのコピー: 名前だけと、根からの相対
    let out = h.cmd("tree.copy_name");
    assert!(
        out.iter().any(|e| matches!(
            e,
            CoreEffect::Ui(Effect::Clipboard(evo_ui::ClipboardRequest::Write(t))) if t == "a.txt"
        )),
        "{out:?}"
    );
    // 隠しファイルを隠すと、読み直しのジョブに印が付く
    let out = h.cmd("tree.toggle_hidden");
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読み直す");
    let JobKind::ListDir { show_hidden, .. } = &list.kind else {
        unreachable!()
    };
    assert!(!*show_hidden);
    // 幅を広げる
    let w0 = h.core.shell().tree.unwrap().width;
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Right, Modifiers::SHIFT);
    assert_eq!(h.core.shell().tree.unwrap().width, w0 + 4);
    assert_eq!(h.core.session_snapshot().tree_width, Some(w0 + 4));
    // キーの案内を出す
    assert!(!h.core.shell().tree.unwrap().hint.is_empty());
    // Ctrl+N で新しいファイル。途中のフォルダも書ける
    h.key(KeyCode::Char('n'), Modifiers::CTRL);
    h.typ("x/y.txt");
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    let (_, ops) = file_ops(&out).expect("作る");
    let [FileOp::CreateFile(p)] = &ops[..] else {
        panic!("{ops:?}")
    };
    assert_eq!(p, &root.join("x").join("y.txt"));
    // `..` は断る
    h.key(KeyCode::Char('n'), Modifiers::CTRL);
    h.typ("../z.txt");
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    assert!(file_ops(&out).is_none());
}

/// 印と一括の操作、頭の文字で飛ぶ、同じ名前の選択、戻す、マウス (v0.6.5。05 §2.7.1)。
#[test]
fn tree_filer_marks_and_undo() {
    use evo_core::jobs::{DirListing, FileOp, TreeEntry};
    let entry = |name: &str, is_dir: bool| TreeEntry {
        name: name.into(),
        is_dir,
        link: None,
        offline: false,
        ignored: false,
        hidden: false,
        size: None,
        modified: None,
    };
    let mut h = H::new();
    let root = PathBuf::from(wpath(""));
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("")))]),
    );
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読む");
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing {
            entries: vec![
                entry("dst", true),
                entry("alpha.txt", false),
                entry("beta.txt", false),
                entry("bravo.txt", false),
            ],
            more: 0,
        })),
    );
    // 頭の文字で飛ぶ: b → beta、続けて r → bravo
    h.key(KeyCode::Char('b'), Modifiers::NONE);
    h.key(KeyCode::Char('r'), Modifiers::NONE);
    let sel = |h: &H| {
        h.core
            .shell()
            .tree
            .unwrap()
            .rows
            .iter()
            .find(|r| r.selected)
            .map(|r| r.name.clone())
    };
    assert_eq!(sel(&h).as_deref(), Some("bravo.txt"));
    // 時間をおいて a → alpha
    h.now += Duration::from_secs(2);
    h.key(KeyCode::Char('a'), Modifiers::NONE);
    assert_eq!(sel(&h).as_deref(), Some("alpha.txt"));
    // Space で印を付けても行は動かない。下へ移ってもう一度で beta にも
    h.key(KeyCode::Char(' '), Modifiers::NONE);
    assert_eq!(sel(&h).as_deref(), Some("alpha.txt"));
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Char(' '), Modifiers::NONE);
    let marked: Vec<String> = h
        .core
        .shell()
        .tree
        .unwrap()
        .rows
        .iter()
        .filter(|r| r.marked)
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(marked, ["alpha.txt", "beta.txt"]);
    // まとめて削除は件数を出して確かめる
    h.key(KeyCode::Delete, Modifiers::NONE);
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-tree-trash-many")
    );
    h.choose(1);
    // 切り取って dst へ貼り付ける: 2つの移動を1つのジョブで
    h.key(KeyCode::Char('x'), Modifiers::CTRL);
    h.key(KeyCode::Home, Modifiers::NONE);
    let out = h.key(KeyCode::Char('v'), Modifiers::CTRL);
    let (moves, ops) = file_ops(&out).expect("動かす");
    std::assert_matches!(&ops[..], [FileOp::Move { .. }, FileOp::Move { .. }]);
    // 印は切り取りで消えている
    assert!(h.core.shell().tree.unwrap().rows.iter().all(|r| !r.marked));
    // 移動が終わったら、1回で全部戻せる。1つだけ失敗したら、終わった分だけ
    h.done(
        &moves,
        JobOutcome::FileOpsDone(vec![Ok(()), Err(evo_core::jobs::FileOpError::Exists)]),
    );
    assert_eq!(
        h.core.shell().notice.map(|n| n.message.id).as_deref(),
        Some("notice-tree-many-failed")
    );
    let out = h.key(KeyCode::Char('z'), Modifiers::CTRL);
    let (undo, ops) = file_ops(&out).expect("戻す");
    let [FileOp::Move { from, to }] = &ops[..] else {
        panic!("{ops:?}")
    };
    assert_eq!(from, &root.join("dst").join("alpha.txt"));
    assert_eq!(to, &root.join("alpha.txt"));
    h.done(&undo, JobOutcome::FileOpsDone(vec![Ok(())]));
    // 同じ名前があるとき: コピーで beta を同じフォルダへ貼ると「名前を変えて残す」
    h.key(KeyCode::End, Modifiers::NONE);
    h.key(KeyCode::Up, Modifiers::NONE);
    h.key(KeyCode::Char('c'), Modifiers::CTRL);
    let out = h.key(KeyCode::Char('v'), Modifiers::CTRL);
    let (j, ops) = file_ops(&out).expect("写す");
    let [FileOp::Copy { to, .. }] = &ops[..] else {
        panic!("{ops:?}")
    };
    assert_eq!(to, &root.join("beta (2).txt"));
    h.done(&j, JobOutcome::FileOpsDone(vec![Ok(())]));
    // dst を選んで、別の場所の beta.txt を貼ると、同じ名前は無いので尋ねない。
    // 先のフォルダの中身が読めていて同じ名前があれば尋ねる
    h.key(KeyCode::Home, Modifiers::NONE);
    h.key(KeyCode::Right, Modifiers::NONE);
    let dst = root.join("dst");
    let all = h.effects.clone();
    let list = job_of(
        &all,
        |k| matches!(k, JobKind::ListDir { path, .. } if *path == dst),
    )
    .expect("dst を読む");
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing {
            entries: vec![entry("beta.txt", false)],
            more: 0,
        })),
    );
    h.key(KeyCode::Char('v'), Modifiers::CTRL);
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-tree-exists"));
    let out = h.choose(1);
    let (_, ops) = file_ops(&out).expect("上書き");
    std::assert_matches!(&ops[..], [FileOp::Overwrite(_)], "{ops:?}");
    // マウス: 右クリックで文脈メニュー
    h.ui(Event::TreePointer {
        kind: evo_ui::PointerKind::Press,
        button: evo_ui::PointerButton::Right,
        row: Some(0),
        on_marker: false,
    });
    assert!(h.core.shell().palette.is_some());
}

#[test]
fn tree_filer_git_bulk() {
    use evo_core::jobs::{
        DirListing, GitChange, GitChangeKind, GitCmd, GitHead, GitInfo, GitRepo, TreeEntry,
    };
    let entry = |name: &str| TreeEntry {
        name: name.into(),
        is_dir: false,
        link: None,
        offline: false,
        ignored: false,
        hidden: false,
        size: None,
        modified: None,
    };
    let mut h = H::new();
    let root = PathBuf::from(wpath(""));
    h.core.set_trust_list(vec![root.clone()]);
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("")))]),
    );
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読む");
    let probe = job_of(&out, |k| matches!(k, JobKind::GitProbe(_))).expect("`.git` を見る");
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing {
            entries: vec![entry("a.txt"), entry("b.txt"), entry("c.txt")],
            more: 0,
        })),
    );
    let out = h.done(&probe, JobOutcome::GitProbe(true));
    let disc = job_of(&out, |k| matches!(k, JobKind::GitDiscover(_))).expect("探す");
    let out = h.done(
        &disc,
        JobOutcome::GitRepo(Ok(Some(GitRepo {
            workdir: root.clone(),
            git_dir: root.join(".git"),
            common_dir: root.join(".git"),
        }))),
    );
    let st = job_of(&out, |k| matches!(k, JobKind::GitStatus(_))).expect("状態");
    h.done(
        &st,
        JobOutcome::GitStatus(Ok(GitInfo {
            head: GitHead::Branch("main".into()),
            ahead_behind: None,
            staged: vec![],
            unstaged: vec![
                GitChange {
                    path: root.join("a.txt"),
                    kind: GitChangeKind::Modified,
                },
                GitChange {
                    path: root.join("b.txt"),
                    kind: GitChangeKind::Untracked,
                },
            ],
            operation: None,
            conflict_deleted: vec![],
            submodules: vec![],
        })),
    );
    // a と b に印を付けてまとめてステージ
    h.cmd("tree.mark");
    h.cmd("tree.down");
    h.cmd("tree.mark");
    let out = h.cmd("tree.git_stage");
    let run = job_of(&out, |k| matches!(k, JobKind::GitRun { .. })).expect("ステージ");
    let JobKind::GitRun { cmd, .. } = &run.kind else {
        unreachable!()
    };
    assert_eq!(
        **cmd,
        GitCmd::StagePaths(vec![root.join("a.txt"), root.join("b.txt")])
    );
    // 捨てるのは確かめてから。未追跡はごみ箱へ
    h.cmd("tree.git_discard");
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-tree-git-discard")
    );
    let out = h.choose(0);
    let JobKind::GitRun { cmd, .. } = &job_of(&out, |k| matches!(k, JobKind::GitRun { .. }))
        .expect("捨てる")
        .kind
    else {
        unreachable!()
    };
    let GitCmd::Discard {
        paths, untracked, ..
    } = &**cmd
    else {
        panic!("{cmd:?}")
    };
    assert_eq!(paths, &vec![root.join("a.txt")]);
    assert_eq!(untracked, &vec![root.join("b.txt")]);
}

#[test]
fn tree_filer_info_sort_history_places() {
    use evo_core::jobs::{DirListing, FileInfo, TreeEntry};
    let entry = |name: &str, is_dir: bool, size: Option<u64>| TreeEntry {
        name: name.into(),
        is_dir,
        link: None,
        offline: false,
        ignored: false,
        hidden: false,
        size,
        modified: size,
    };
    let mut h = H::new();
    let root = PathBuf::from(wpath(""));
    let sub = root.join("sub");
    h.core.set_places(vec![sub.clone()], vec![]);
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("")))]),
    );
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読む");
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing {
            entries: vec![
                entry("sub", true, None),
                entry("a.txt", false, None),
                entry("b.txt", false, None),
            ],
            more: 0,
        })),
    );
    let names = |h: &H| -> Vec<String> {
        h.core
            .shell()
            .tree
            .unwrap()
            .rows
            .iter()
            .map(|r| r.name.clone())
            .collect()
    };
    // 画面がなければ OS 連携は断る (わけを知らせる)
    h.cmd("tree.down");
    h.cmd("tree.reveal_in_os");
    assert!(
        !h.effects
            .iter()
            .any(|e| matches!(e, CoreEffect::Service(ServiceEffect::OpenPath { .. })))
    );
    h.core.set_desktop(true);
    h.effects.clear();
    h.cmd("tree.reveal_in_os");
    assert!(h.effects.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::OpenPath { reveal: true, .. })
    )));
    // 大きさで並べるときは、大きさを読み直す
    let out = h.cmd("tree.sort_size");
    let list = job_of(&out, |k| {
        matches!(
            k,
            JobKind::ListDir {
                with_meta: true,
                ..
            }
        )
    })
    .expect("大きさも読む");
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing {
            entries: vec![
                entry("sub", true, None),
                entry("a.txt", false, Some(30)),
                entry("b.txt", false, Some(10)),
            ],
            more: 0,
        })),
    );
    assert_eq!(names(&h), ["sub", "b.txt", "a.txt"]);
    h.cmd("tree.sort_reverse");
    assert_eq!(names(&h), ["sub", "a.txt", "b.txt"]);
    // 情報: ファイルはそのまま枠に出す
    h.cmd("tree.home");
    h.cmd("tree.down");
    let out = h.cmd("tree.info");
    let job = job_of(&out, |k| matches!(k, JobKind::FileInfo(_))).expect("情報");
    h.done(
        &job,
        JobOutcome::FileInfo(Ok(Box::new(FileInfo {
            size: 1234,
            text: Some(("UTF-8".into(), "CRLF".into())),
            ..Default::default()
        }))),
    );
    let c = h.core.shell().confirm.expect("情報の枠");
    assert_eq!(c.message.id, "confirm-tree-info");
    assert!(
        c.details.iter().any(|d| d.contains("1,234")),
        "{:?}",
        c.details
    );
    assert!(c.details.iter().any(|d| d.contains("UTF-8  CRLF")));
    h.choose(0);
    // フォルダは数えている間「やめる」を出し、Esc でやめる
    h.cmd("tree.home");
    let out = h.cmd("tree.info");
    assert!(job_of(&out, |k| matches!(k, JobKind::FileInfo(_))).is_some());
    assert_eq!(
        h.confirm_message().as_deref(),
        Some("confirm-tree-info-counting")
    );
    h.key(KeyCode::Esc, Modifiers::NONE);
    assert_eq!(h.confirm_message(), None);
    // 根を変えて戻る・進む
    h.cmd("tree.set_root");
    assert_eq!(h.core.shell().tree.unwrap().root, "sub");
    h.cmd("tree.back");
    assert_eq!(
        h.core.shell().tree.unwrap().root,
        root.file_name().unwrap().to_string_lossy()
    );
    h.cmd("tree.forward");
    assert_eq!(h.core.shell().tree.unwrap().root, "sub");
    // よく使うフォルダはドライブの一覧の下に出る
    h.cmd("tree.bookmarks");
    let out = h.effects.clone();
    let vols = job_of(&out, |k| matches!(k, JobKind::Volumes)).expect("ドライブ");
    h.done(&vols, JobOutcome::Volumes(vec![]));
    let rows = h.core.shell().tree.unwrap().rows;
    assert!(
        rows.iter()
            .any(|r| matches!(r.kind, evo_ui::TreeRowKind::Place { recent: false })),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| matches!(r.kind, evo_ui::TreeRowKind::Place { recent: true }))
    );
}

#[test]
fn tree_filer_compare_files_and_folders() {
    use evo_core::jobs::{DiffSource, DirListing, FolderComparison, FolderDiff, TreeEntry};
    let entry = |name: &str, is_dir: bool| TreeEntry {
        name: name.into(),
        is_dir,
        link: None,
        offline: false,
        ignored: false,
        hidden: false,
        size: None,
        modified: None,
    };
    let mut h = H::new();
    let root = PathBuf::from(wpath(""));
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("")))]),
    );
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読む");
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing {
            entries: vec![
                entry("d1", true),
                entry("d2", true),
                entry("a.txt", false),
                entry("b.txt", false),
            ],
            more: 0,
        })),
    );
    // 印が1つでは比べない
    h.cmd("tree.mark");
    h.cmd("tree.compare");
    assert!(h.effects.iter().all(|e| !matches!(
        e,
        CoreEffect::Service(ServiceEffect::Job(j)) if matches!(j.kind, JobKind::CompareFolders { .. })
    )));
    // フォルダ2つ: 一覧のタブで比べる
    h.cmd("tree.down");
    h.cmd("tree.mark");
    let out = h.cmd("tree.compare");
    let job = job_of(&out, |k| matches!(k, JobKind::CompareFolders { .. })).expect("比べる");
    let JobKind::CompareFolders { left, right, .. } = &job.kind else {
        unreachable!()
    };
    assert_eq!((left, right), (&root.join("d1"), &root.join("d2")));
    h.done(
        &job,
        JobOutcome::FoldersCompared(Ok(Box::new(FolderComparison {
            items: vec![
                ("x.txt".into(), FolderDiff::Differ),
                ("y.txt".into(), FolderDiff::Same),
                ("z.txt".into(), FolderDiff::LeftOnly),
            ],
            stopped: false,
        }))),
    );
    let text = h.text();
    assert!(text.contains("x.txt") && text.contains("z.txt"), "{text}");
    assert!(!text.contains("y.txt"), "同じものは既定で隠す: {text}");
    h.key(KeyCode::Char('h'), Modifiers::NONE);
    assert!(h.text().contains("y.txt"));
    // Enter: 違うものは右を開いて、読めたら左と比べる
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("右を開く");
    let JobKind::Load(r) = &load.kind else {
        unreachable!()
    };
    assert_eq!(r.path, root.join("d2").join("x.txt"));
    let out = h.done(&load, loaded("new\n"));
    let diff = job_of(&out, |k| matches!(k, JobKind::Diff { .. })).expect("比べる");
    let JobKind::Diff { other, .. } = &diff.kind else {
        unreachable!()
    };
    std::assert_matches!(other, DiffSource::File(p) if *p == root.join("d1").join("x.txt"), "{other:?}");
    // ファイル2つ: 印を付け直して比べる
    h.cmd("tree.toggle");
    h.cmd("tree.unmark_all");
    h.cmd("tree.end");
    h.cmd("tree.mark");
    h.cmd("tree.up");
    h.cmd("tree.mark");
    let out = h.cmd("tree.compare");
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("右を開く");
    let JobKind::Load(r) = &load.kind else {
        unreachable!()
    };
    // 見えている順の上が左 (古い側)、下が右
    assert_eq!(r.path, root.join("b.txt"));
}

/// `names` のファイルがあるツリーを開く。
fn open_tree(h: &mut H, names: &[&str]) -> PathBuf {
    use evo_core::jobs::{DirListing, TreeEntry};
    let out = h.cmd_args(
        "file.open_folder",
        Value::object([("path", Value::from(&*wpath("")))]),
    );
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読む");
    let entries = names
        .iter()
        .map(|n| TreeEntry {
            name: (*n).into(),
            is_dir: false,
            link: None,
            offline: false,
            ignored: false,
            hidden: false,
            size: None,
            modified: None,
        })
        .collect();
    h.done(
        &list,
        JobOutcome::Listed(Ok(DirListing { entries, more: 0 })),
    );
    PathBuf::from(wpath(""))
}

fn notice_id(h: &H) -> Option<String> {
    h.core.shell().notice.map(|n| n.message.id)
}

fn job_status(h: &H, id: &str) -> Option<evo_ui::Message> {
    h.core.shell().status.iter().find_map(|s| match s {
        evo_ui::StatusItem::Job(m) if m.id == id => Some(m.clone()),
        _ => None,
    })
}

/// ファイルの操作は1つずつ行い、進み具合を出し、やめられる (ADR-0090)。
#[test]
fn tree_ops_run_one_at_a_time_and_stop() {
    use evo_core::jobs::{FileOp, FileOpError, FileOpsProgress};
    let mut h = H::new();
    let root = open_tree(&mut h, &["a.txt", "b.txt", "c.txt"]);
    // 3つをまとめてごみ箱へ: ジョブは1つ
    h.cmd("tree.mark_all");
    h.key(KeyCode::Delete, Modifiers::NONE);
    let out = h.choose(0);
    let (trash, ops) = file_ops(&out).expect("ごみ箱");
    assert_eq!(ops.len(), 3);
    // 途中経過が届くまでは何も出さない
    assert!(job_status(&h, "status-tree-trashing").is_none());
    // 次の操作は、前の操作が終わるまで待つ
    let out = h.cmd("tree.duplicate");
    assert!(file_ops(&out).is_none());
    h.send(CoreEvent::Service(ServiceEvent::Partial {
        id: trash.id,
        outcome: JobOutcome::FileOpsProgress(FileOpsProgress {
            done: 1,
            files: 0,
            name: "b.txt".into(),
            percent: None,
        }),
    }));
    let m = job_status(&h, "status-tree-trashing").expect("進み具合");
    assert_eq!(m.get("what"), Some(&"1/3 b.txt".into()));
    assert!(job_status(&h, "status-tree-waiting").is_some());
    // 終わったら、読み直しと知らせは1回。続きが動く
    let before = h.effects.len();
    let out = h.done(
        &trash,
        JobOutcome::FileOpsDone(vec![Ok(()), Err(FileOpError::NoTrash), Ok(())]),
    );
    assert_eq!(
        H::jobs(&h.effects[before..])
            .iter()
            .filter(|j| matches!(j.kind, JobKind::ListDir { .. }))
            .count(),
        1
    );
    assert_eq!(notice_id(&h).as_deref(), Some("notice-tree-many-trashed"));
    // ごみ箱へ送れなかったものは、最後にまとめて尋ねる
    assert_eq!(h.confirm_message().as_deref(), Some("confirm-tree-remove"));
    let (copy, ops) = file_ops(&out).expect("次の操作");
    std::assert_matches!(&ops[..], [FileOp::Copy { .. }]);
    h.choose(0);
    // Ctrl+K Q: 今の操作を止め、後ろに並んだもの (完全に消す) を捨てる
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    let out = h.key(KeyCode::Char('q'), Modifiers::NONE);
    assert!(
        out.iter().any(
            |e| matches!(e, CoreEffect::Service(ServiceEffect::CancelJob(id)) if *id == copy.id)
        )
    );
    assert!(job_status(&h, "status-tree-stopping").is_some());
    let out = h.done(
        &copy,
        JobOutcome::FileOpsDone(vec![Err(FileOpError::Cancelled)]),
    );
    assert!(file_ops(&out).is_none());
    assert_eq!(notice_id(&h).as_deref(), Some("notice-tree-stopped"));
    h.cmd("tree.stop");
    assert_eq!(
        notice_id(&h).as_deref(),
        Some("notice-tree-nothing-to-stop")
    );
    assert!(root.is_absolute());
}

/// 操作の途中で終了しようとしたら、どうするかを尋ねる (04 §8.6、ADR-0090)。
#[test]
fn quitting_during_tree_ops_asks_first() {
    use evo_core::jobs::FileOpError;
    let quits = |out: &[CoreEffect]| {
        out.iter()
            .any(|e| matches!(e, CoreEffect::Ui(Effect::Quit)))
    };
    let start = || {
        let mut h = H::new();
        open_tree(&mut h, &["a.txt"]);
        let out = h.cmd("tree.duplicate");
        let (j, _) = file_ops(&out).expect("写す");
        let out = h.cmd("app.quit");
        assert!(!quits(&out));
        assert_eq!(h.confirm_message().as_deref(), Some("confirm-tree-quit"));
        (h, j)
    };
    // 終わるまで待つ
    let (mut h, j) = start();
    assert!(!quits(&h.choose(0)));
    assert!(quits(&h.done(&j, JobOutcome::FileOpsDone(vec![Ok(())]))));
    // 待つと答えても、失敗したら終わらずに知らせる
    let (mut h, j) = start();
    h.choose(0);
    let out = h.done(&j, JobOutcome::FileOpsDone(vec![Err(FileOpError::Exists)]));
    assert!(!quits(&out));
    assert_eq!(notice_id(&h).as_deref(), Some("notice-tree-exists"));
    // やめて終わる
    let (mut h, j) = start();
    let out = h.choose(1);
    assert!(
        out.iter()
            .any(|e| matches!(e, CoreEffect::Service(ServiceEffect::CancelJob(_))))
    );
    let stopped = JobOutcome::FileOpsDone(vec![Err(FileOpError::Cancelled)]);
    assert!(quits(&h.done(&j, stopped)));
    // 戻る
    let (mut h, j) = start();
    h.choose(2);
    assert!(!quits(&h.done(&j, JobOutcome::FileOpsDone(vec![Ok(())]))));
}

/// まとめて名前の変更 (05 §2.7.1、ADR-0090)。
#[test]
fn terminal_paste_in_the_tree_pastes_files() {
    let clip = |out: &[CoreEffect]| {
        out.iter().find_map(|e| match e {
            CoreEffect::Ui(Effect::Clipboard(ClipboardRequest::Write(s))) => Some(s.clone()),
            _ => None,
        })
    };
    let paste = |h: &mut H, text: &str| {
        h.ui(Event::Paste {
            text: text.into(),
            source: PasteSource::Bracketed,
        })
    };
    let mut h = H::new();
    let root = open_tree(&mut h, &["a.txt", "b.txt"]);
    // コピーするとクリップボードにも書き、Ctrl+V を端末が受け取って届けた文字で貼り付く
    let out = h.key(KeyCode::Char('c'), Modifiers::CTRL);
    let text = clip(&out).expect("クリップボードへ書く");
    assert_eq!(text, root.join("a.txt").to_string_lossy());
    let out = paste(&mut h, &text);
    let (j, ops) = file_ops(&out).expect("貼り付け");
    assert_eq!(ops.len(), 1);
    h.done(&j, JobOutcome::FileOpsDone(vec![Ok(())]));
    // ほかで写した文字や、端末へ落としたファイルのパスでは動かさない
    let out = paste(&mut h, "ほかの文字");
    assert!(file_ops(&out).is_none());
    assert_eq!(notice_id(&h).as_deref(), Some("notice-tree-clip-changed"));
    // 2つ以上は、引用符で囲んで1行にする
    h.cmd("tree.mark_all");
    let out = h.key(KeyCode::Char('c'), Modifiers::CTRL);
    let text = clip(&out).expect("クリップボードへ書く");
    assert!(text.starts_with('"') && text.ends_with('"') && !text.contains('\n'));
    assert!(file_ops(&paste(&mut h, &text)).is_some());
}

#[test]
fn rename_many_in_an_editor_tab() {
    use evo_core::jobs::{FileOp, FileOpError};
    let mut h = H::new();
    let a = open(&mut h, &wpath("a.txt"), false);
    h.done(&a, loaded("x\n"));
    let doc = h.core.main_document();
    let root = open_tree(&mut h, &["a.txt", "b.txt", "c.txt"]);
    h.key(KeyCode::Char(' '), Modifiers::NONE);
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Char(' '), Modifiers::NONE);
    h.key(KeyCode::F(2), Modifiers::NONE);
    assert_eq!(h.text(), "a.txt\nb.txt");
    assert!(!h.modified());
    let hint = job_status(&h, "status-tree-rename-list").expect("案内");
    assert_eq!(hint.get("key"), Some(&"Ctrl+D / Ctrl+Enter".into()));
    // ぶつかる名前は、その行へ移って知らせる
    let set = |h: &mut H, s: &str| {
        h.key(KeyCode::Char('a'), Modifiers::CTRL);
        h.ui(Event::Paste {
            text: s.into(),
            source: PasteSource::Bracketed,
        });
        assert!(!h.modified());
    };
    set(&mut h, "a.txt\nc.txt");
    let out = h.key(KeyCode::Char('d'), Modifiers::CTRL);
    assert!(file_ops(&out).is_none());
    assert_eq!(notice_id(&h).as_deref(), Some("notice-tree-rename-taken"));
    let pos = h.core.shell().status.iter().find_map(|s| match s {
        evo_ui::StatusItem::Position { line, .. } => Some(*line),
        _ => None,
    });
    assert_eq!(pos, Some(2));
    // 入れ替え
    set(&mut h, "b.txt\na.txt\n");
    let out = h.key(KeyCode::Char('d'), Modifiers::CTRL);
    let (j, ops) = file_ops(&out).expect("変える");
    let (pa, pb) = (root.join("a.txt"), root.join("b.txt"));
    assert_eq!(
        ops,
        [FileOp::RenameMany(vec![
            (pa.clone(), pb.clone()),
            (pb.clone(), pa.clone())
        ])]
    );
    // もう一度押しても、二重には頼まない
    assert!(file_ops(&h.key(KeyCode::Char('d'), Modifiers::CTRL)).is_none());
    // 失敗したら一覧を残す
    let e = FileOpError::At(pa.clone(), Box::new(FileOpError::Other("x".into())));
    h.done(&j, JobOutcome::FileOpsDone(vec![Err(e)]));
    assert_eq!(notice_id(&h).as_deref(), Some("notice-tree-rename-failed"));
    assert_eq!(h.text(), "b.txt\na.txt\n");
    let out = h.key(KeyCode::Enter, Modifiers::CTRL);
    let (j, _) = file_ops(&out).expect("もう一度");
    h.done(&j, JobOutcome::FileOpsDone(vec![Ok(())]));
    // 一覧を閉じ、開いている文書のパスも入れ替わる
    assert_eq!(notice_id(&h).as_deref(), Some("notice-tree-many-renamed"));
    assert!(h.core.shell().tree.unwrap().focused);
    assert_eq!(h.text(), "x\n");
    assert_eq!(h.core.document(doc).unwrap().path.as_ref(), Some(&pb));
    // 1回で戻る
    let out = h.key(KeyCode::Char('z'), Modifiers::CTRL);
    let (j, ops) = file_ops(&out).expect("戻す");
    std::assert_matches!(&ops[..], [FileOp::RenameMany(l)] if l.len() == 2);
    h.done(&j, JobOutcome::FileOpsDone(vec![Ok(())]));
    assert_eq!(h.core.document(doc).unwrap().path.as_ref(), Some(&pa));
}

/// 監視の通知が続いても、ツリーの読み直しは間をあけて行う (04 §5.6、ADR-0090)。
#[test]
fn tree_rereads_are_batched() {
    use evo_core::jobs::{DirListing, FileChange};
    let mut h = H::new();
    let root = open_tree(&mut h, &["a.txt"]);
    let timers = |out: &[CoreEffect]| -> Vec<(evo_core::jobs::TimerId, Instant)> {
        out.iter()
            .filter_map(|e| match e {
                CoreEffect::Service(ServiceEffect::Timer { id, at }) => Some((*id, *at)),
                _ => None,
            })
            .collect()
    };
    let changed = |h: &mut H, n: &str| {
        h.send(CoreEvent::Service(ServiceEvent::FileChanged {
            path: Some(root.join(n)),
            kind: FileChange::Changed,
        }))
    };
    let start = h.now;
    let t = timers(&changed(&mut h, "x"));
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].1, start + Duration::from_millis(100));
    // 続く通知は、同じタイマーに入る
    h.now += Duration::from_millis(50);
    let out = changed(&mut h, "y");
    assert!(timers(&out).is_empty() && job_of(&out, |_| true).is_none());
    h.now = t[0].1;
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(t[0].0)));
    let list = job_of(&out, |k| matches!(k, JobKind::ListDir { .. })).expect("読み直す");
    h.done(&list, JobOutcome::Listed(Ok(DirListing::default())));
    // 次の読み直しは、前から 500ms あける
    let t2 = timers(&changed(&mut h, "z"));
    assert_eq!(t2[0].1, t[0].1 + Duration::from_millis(500));
}

/// カーソルの数だけ増えて大きくなりすぎる貼り付けは断り、本文を変えない。カーソルが1つなら入れる。
#[test]
fn a_paste_that_would_explode_over_many_cursors_is_refused() {
    let mut h = H::opened(Settings::default(), "a.txt", &"x\n".repeat(300));
    let before = h.text();
    let at: Vec<(usize, usize)> = (0..300).map(|i| (i * 2, i * 2)).collect();
    h.select(&at);
    let body = "a".repeat(1 << 20);
    let paste = |h: &mut H| {
        h.ui(Event::Paste {
            text: body.clone(),
            source: PasteSource::Clipboard,
        })
    };
    paste(&mut h);
    assert_eq!(h.notice().unwrap().id, "notice-paste-too-big");
    assert_eq!(h.text(), before);
    h.select(&[(0, 0)]);
    paste(&mut h);
    assert_eq!(h.text().len(), before.len() + body.len());
}

/// 大きな文書で、近くに一致がなければ、数え終わったときに起点の次の一致へ移る。
#[test]
fn a_far_match_is_selected_when_counting_ends() {
    let far = 6 << 20;
    let body = format!("{}needle\nneedle\n", "abcdefg\n".repeat(far / 8));
    let mut h = H::opened(Settings::default(), "a.txt", &body);
    let find = |h: &mut H| {
        h.cmd_args(
            "search.find",
            Value::object([("query", Value::from("needle"))]),
        )
    };
    let count = |out: &[CoreEffect]| {
        let job = H::jobs(out).pop().unwrap();
        let JobKind::Search { text, query, .. } = &job.kind else {
            panic!()
        };
        let m = query.compile(1 << 20).unwrap().find_all(text, 100);
        (job, m)
    };
    let out = find(&mut h);
    let (job, m) = count(&out);
    assert_eq!(h.sel().primary(), Range::point(0));
    h.done(&job, JobOutcome::Matches(m.clone()));
    assert_eq!(h.sel().primary(), Range::new(far, far + 6));
    // 数えた一致の中を進む。端では回り込む
    h.cmd("search.next");
    assert_eq!(h.sel().primary(), Range::new(far + 7, far + 13));
    h.cmd("search.next");
    assert_eq!(h.sel().primary(), Range::new(far, far + 6));
    h.cmd("search.previous");
    assert_eq!(h.sel().primary(), Range::new(far + 7, far + 13));

    // 待つ間に先へ進んだら、届いた結果で戻さない
    let mut h = H::opened(Settings::default(), "a.txt", &body);
    let out = find(&mut h);
    let (job, m) = count(&out);
    h.cmd("search.next");
    h.cmd("search.next");
    h.done(&job, JobOutcome::Matches(m));
    assert_eq!(h.sel().primary(), Range::new(far + 7, far + 13));
}

/// 編集で写しただけの一致と、一致の途中からの移動では、数えた並びを使わずに探し直す。
#[test]
fn counted_matches_are_not_used_after_an_edit_or_inside_a_match() {
    let open = |body: &str, word: &str| {
        let mut h = H::opened(Settings::default(), "a.txt", body);
        let out = h.cmd_args("search.find", Value::object([("query", Value::from(word))]));
        let job = H::jobs(&out).pop().unwrap();
        let JobKind::Search { text, query, .. } = &job.kind else {
            panic!()
        };
        let m = query.compile(1 << 20).unwrap().find_all(text, 100);
        h.done(&job, JobOutcome::Matches(m));
        h.key(KeyCode::Esc, Modifiers::default());
        h
    };
    let mut h = open("foo foo foo", "foo");
    h.select(&[(5, 5)]);
    h.typ("x");
    // 強調を消すと、もう数え直さない
    h.key(KeyCode::Esc, Modifiers::default());
    h.select(&[(0, 0)]);
    h.cmd("search.next");
    h.cmd("search.next");
    assert_eq!(h.sel().primary(), Range::new(9, 12));

    let mut h = open("aaaa", "aa");
    h.select(&[(1, 1)]);
    h.cmd("search.next");
    assert_eq!(h.sel().primary(), Range::new(1, 3));
}

// ---- v0.6.23 で直したもの (ADR-0105) ----

fn swap_item(name: Option<&str>, text: &str) -> evo_core::jobs::RecoveryItem {
    let path = name.map(|n| PathBuf::from(wpath(n)));
    evo_core::jobs::RecoveryItem::Swap {
        swap: PathBuf::from(wpath("x.swp")),
        original: path.clone(),
        text: Text::from_str(text),
        meta: evo_core::jobs::SwapMeta {
            path,
            encoding: evo_core::encoding::TextEncoding::Utf8,
            bom: false,
            original_hash: None,
        },
        original_text: None,
        original_record: None,
    }
}

/// 続けて復元しても、先に復元した未保存の内容を捨てない。
#[test]
fn restoring_two_swaps_keeps_both() {
    let mut h = H::new();
    h.send(CoreEvent::Service(ServiceEvent::Recovery(vec![
        swap_item(Some("a.txt"), "one"),
        swap_item(None, "two"),
    ])));
    h.choose(0);
    assert_eq!((h.text().as_str(), tab_count(&h)), ("one", 1));
    let first = h.core.main_document();
    h.choose(0);
    assert!(h.confirm_message().is_none());
    assert_eq!(tab_count(&h), 2);
    let kept = h.core.document(first).expect("残っている");
    assert_eq!(kept.text.to_string_lossless(), "one");
    assert!(kept.is_modified());
    assert_eq!(h.text(), "two");
    assert!(h.modified());
}

/// 読み直しの結果 (`other` はほかのプロセスが開いているか)。
fn reloaded(before: &str, after: &str, other: bool) -> JobOutcome {
    let (b, a) = (Text::from_str(before), Text::from_str(after));
    let hunks = evo_core::diff::diff_lines(&b, &a);
    let JobOutcome::Loaded(mut l) = loaded(after) else {
        unreachable!()
    };
    l.reload_changes = Some(evo_core::diff::changeset_from_hunks(
        &b,
        &a,
        &hunks,
        evo_text::Origin::External,
    ));
    l.other_process = other;
    JobOutcome::Loaded(l)
}

/// ほかのプロセスが開いている間は、読み直しても読み取り専用のまま。
#[test]
fn reload_keeps_the_lock_of_another_process() {
    use evo_core::ReadOnly;
    let mut h = H::new();
    let a = open(&mut h, &wpath("a.txt"), false);
    let JobOutcome::Loaded(mut l) = loaded("a\n") else {
        unreachable!()
    };
    l.other_process = true;
    h.done(&a, JobOutcome::Loaded(l));
    assert_eq!(h.doc().read_only, Some(ReadOnly::OtherProcess));
    let reload = |h: &mut H, size: u64, from: &str, to: &str, other: bool| {
        let check = changed(h, "a.txt").unwrap();
        let out = h.done(&check, JobOutcome::External(stamp(size)));
        let job = H::jobs(&out).pop().unwrap();
        h.done(&job, reloaded(from, to, other));
        assert_eq!(h.text(), to);
        h.doc().read_only.clone()
    };
    let locked = Some(ReadOnly::OtherProcess);
    assert_eq!(reload(&mut h, 2, "a\n", "b\n", true), locked);
    // 相手が閉じていれば編集できる
    assert_eq!(reload(&mut h, 3, "b\n", "c\n", false), None);
    // 自分で編集できるようにした後は、戻さない
    assert_eq!(reload(&mut h, 4, "c\n", "d\n", true), None);
}

/// ツリーで名前を変えたら、言語サーバー、スワップ、「開いている」印を新しいパスに合わせる。
#[test]
fn renaming_in_the_tree_moves_what_follows_the_path() {
    use evo_core::jobs::LspRequest;
    let mut h = H::new();
    open_tree(&mut h, &["a.rs"]);
    let doc = lsp_doc(&mut h, "a.rs", "fn a() {}\n");
    // ツリーから本文へ戻る
    h.key(KeyCode::Esc, Modifiers::NONE);
    h.effects.clear();
    h.typ("x");
    let out = h.effects.clone();
    h.now += Duration::from_secs(60);
    for t in timers(&out) {
        h.send(CoreEvent::Service(ServiceEvent::Timer(t)));
    }
    h.cmd("tree.focus");
    h.cmd("tree.rename");
    for _ in 0..4 {
        h.key(KeyCode::Backspace, Modifiers::NONE);
        h.key(KeyCode::Delete, Modifiers::NONE);
    }
    h.typ("b.py");
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    let (j, _) = file_ops(&out).expect("名前を変えるジョブ");
    let out = h.done(&j, JobOutcome::FileOpsDone(vec![Ok(())]));
    let to = h.core.document(doc).unwrap().path.clone().unwrap();
    assert!(to.ends_with("b.py"), "{to:?}");
    let reqs = lsp_reqs(&out);
    std::assert_matches!(&reqs[0], LspRequest::Close(d) if *d == doc);
    std::assert_matches!(&reqs[1], LspRequest::Open(o) if o.path == to && o.language == "python", "{reqs:?}");
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::DocMoved { doc: d, path }) if *d == doc && *path == to
    )));
    assert!(out.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::Swap(SwapRequest::Write { meta, .. }))
            if meta.path.as_ref() == Some(&to)
    )));
}

/// 言語を選び直したら、その言語の言語サーバーへ渡し直す。
#[test]
fn choosing_a_language_moves_the_document_to_its_server() {
    use evo_core::jobs::LspRequest;
    let mut h = H::new();
    lsp_doc(&mut h, "a.rs", "fn a() {}\n");
    let set = |h: &mut H, l: &str| {
        let out = h.cmd_args(
            "view.set_language",
            Value::object([("language", Value::from(l))]),
        );
        lsp_reqs(&out)
            .iter()
            .map(|r| match r {
                LspRequest::Close(_) => "close",
                LspRequest::Open(o) => o.language,
                _ => "?",
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(set(&mut h, "python"), ["close", "python"]);
    assert_eq!(set(&mut h, "python"), [""; 0]);
    assert_eq!(set(&mut h, "none"), ["close"]);
    assert_eq!(set(&mut h, "auto"), ["rust"]);
}

/// 名前の変更で入る改行は、文書の改行にそろえる。
#[test]
fn rename_edits_use_the_line_ends_of_the_document() {
    use evo_core::jobs::{LspAnswer, LspFileEdit, LspTextEdit};
    let mut h = H::new();
    let doc = lsp_doc(&mut h, "r.rs", "fn old() {}\r\n");
    h.key(KeyCode::Right, Modifiers::CTRL);
    h.key(KeyCode::Right, Modifiers::NONE);
    h.key(KeyCode::F(2), Modifiers::NONE);
    h.typ("x");
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    let (id, _, _) = last_query(&out).unwrap();
    let version = h.core.document(doc).unwrap().version;
    let edit = LspTextEdit {
        range: 3..6,
        text: "a\nb".into(),
        line: 0,
        column: 3,
        old: "old".into(),
        before: String::new(),
        after: String::new(),
    };
    let file = LspFileEdit {
        path: PathBuf::from(wpath("r.rs")),
        doc: Some((doc, version)),
        edits: vec![edit],
    };
    lsp_answer(&mut h, id, LspAnswer::Rename(vec![file]));
    h.key(KeyCode::Char('d'), Modifiers::CTRL);
    let text = h.core.document(doc).unwrap().text.to_string_lossless();
    assert_eq!(text, "fn a\r\nb() {}\r\n");
}

/// 差分のビューで行を動かしたら、入れ替わった隣の行も合わせる。
#[test]
fn moving_lines_in_a_diff_updates_both_lines() {
    let mut h = H::new();
    let a = open(&mut h, &wpath("a.txt"), false);
    let saved = "one\ntwo\nthree\n";
    h.done(&a, loaded(saved));
    h.typ("x");
    diff_of(&mut h, saved);
    h.key(KeyCode::Down, Modifiers::NONE);
    assert_eq!(diff_text(&h), "one\nxone\ntwo\nthree\n");
    h.cmd("edit.move_lines_down");
    let shown = diff_text(&h);
    // 右の文書の行が、すべて1回ずつ見えている
    for l in ["xone", "two", "three"] {
        assert_eq!(
            shown.lines().filter(|s| *s == l).count(),
            1,
            "{l} {shown:?}"
        );
    }
}

/// `diff.ignore_whitespace` が入なら、差分を空白を無視して開く。
#[test]
fn diffs_can_ignore_whitespace_by_default() {
    for on in [false, true] {
        let settings = Settings {
            diff_ignore_whitespace: on,
            ..Settings::default()
        };
        // 空白の数の違いと、字下げのない行に足した字下げ (ADR-0105)
        let mut h = H::opened(settings, "a.txt", "a  b\n  c\nd\n");
        diff_of(&mut h, "a b\nc\nd\n");
        let lines = diff_text(&h).lines().count();
        assert_eq!(lines, if on { 3 } else { 5 }, "{}", diff_text(&h));
    }
}

/// クリップボードを読めなかった「クリップボードと比べる」が、次の貼り付けに残らない。
#[test]
fn a_failed_clipboard_diff_does_not_take_the_next_paste() {
    let mut h = H::opened(Settings::default(), "x.txt", "abc\n");
    h.cmd("diff.with_clipboard");
    h.cmd("edit.paste");
    h.ui(Event::Paste {
        text: "ZZ".into(),
        source: PasteSource::Clipboard,
    });
    assert_eq!((h.text().as_str(), tab_count(&h)), ("ZZabc\n", 1));
}

//! キー操作の記録と再生の試験 (v0.6.21。04 §2.8、ADR-0103)。

use std::time::Duration;

use evo_core::jobs::{JobKind, ServiceEffect, ServiceEvent, TimerId};
use evo_core::settings::Settings;
use evo_core::{CoreEffect, CoreEvent};
use evo_ui::{
    ClipboardRequest, Effect, Event, ImeEvent, KeyCode, Modifiers, PasteSource, PointerButton,
    PointerEvent, PointerKind, StatusItem, Value, ViewRequest,
};

mod common;
use common::H;

const NO: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CTRL;
const SHIFT: Modifiers = Modifiers::SHIFT;

fn open(text: &str) -> H {
    H::opened(Settings::default(), "a.txt", text)
}

/// 記録の始めか終わり。
fn record(h: &mut H) {
    h.key(KeyCode::F(9), SHIFT);
}

/// クリップボードへ書いた文字。
fn written(out: &[CoreEffect]) -> Vec<String> {
    out.iter()
        .filter_map(|e| match e {
            CoreEffect::Ui(Effect::Clipboard(ClipboardRequest::Write(s))) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn reads(out: &[CoreEffect]) -> bool {
    out.iter()
        .any(|e| matches!(e, CoreEffect::Ui(Effect::Clipboard(ClipboardRequest::Read))))
}

fn last_timer(out: &[CoreEffect]) -> Option<(TimerId, std::time::Instant)> {
    out.iter().rev().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Timer { id, at }) => Some((*id, *at)),
        _ => None,
    })
}

/// 状態表示の、進みの文言の ID。
fn status(h: &H) -> Vec<String> {
    h.core
        .shell()
        .status
        .iter()
        .filter_map(|s| match s {
            StatusItem::Job(m) => Some(m.id.clone()),
            _ => None,
        })
        .collect()
}

/// 終わるまで時機を進める。出た効果をすべて返す。
fn finish(h: &mut H, mut out: Vec<CoreEffect>) -> Vec<CoreEffect> {
    let mut all = out.clone();
    while status(h).iter().any(|s| s == "status-macro-playing") {
        let (id, at) = last_timer(&out).expect("続きの時機");
        h.now = h.now.max(at);
        out = h.send(CoreEvent::Service(ServiceEvent::Timer(id)));
        all.extend(out.clone());
    }
    all
}

/// 1回再生する。
fn play(h: &mut H) -> Vec<CoreEffect> {
    let out = h.key(KeyCode::F(9), NO);
    finish(h, out)
}

fn play_times(h: &mut H, n: i64) -> Vec<CoreEffect> {
    let out = h.cmd_args(
        "macro.play_times",
        Value::object([("times", Value::Int(n))]),
    );
    finish(h, out)
}

fn notice(h: &H) -> String {
    h.notice().map(|m| m.id).unwrap_or_default()
}

/// 止まったわけ。
fn reason(h: &H) -> String {
    let m = h.notice().expect("知らせ");
    assert!(m.id.starts_with("notice-macro-stopped"), "{m:?}");
    let evo_ui::MessageArg::Message(r) = &m.args.iter().find(|a| a.0 == "reason").unwrap().1 else {
        panic!("{m:?}");
    };
    r.id.clone()
}

/// 各行の頭に `- ` を付けて、次の行へ。
fn bullets(h: &mut H) {
    record(h);
    h.key(KeyCode::Home, NO);
    h.typ("- ");
    h.key(KeyCode::Down, NO);
    record(h);
}

#[test]
fn recorded_keys_are_played() {
    let mut h = open("a\nb\nc\nd\n");
    record(&mut h);
    assert_eq!(notice(&h), "notice-macro-started");
    assert_eq!(status(&h), ["status-macro-recording"]);
    h.key(KeyCode::Home, NO);
    h.typ("- ");
    h.key(KeyCode::Down, NO);
    record(&mut h);
    assert_eq!(notice(&h), "notice-macro-recorded");
    assert!(status(&h).is_empty());
    play(&mut h);
    assert_eq!(h.text(), "- a\n- b\nc\nd\n");
    play(&mut h);
    assert_eq!(h.text(), "- a\n- b\n- c\nd\n");
    // 1回の再生は、undo 1回で戻る
    h.cmd("edit.undo");
    assert_eq!(h.text(), "- a\n- b\nc\nd\n");
    h.cmd("edit.redo");
    assert_eq!(h.text(), "- a\n- b\n- c\nd\n");
}

#[test]
fn repeats_stop_at_the_end_and_undo_at_once() {
    for text in ["a\nb\nc\nd\n", "a\nb\nc\nd"] {
        let mut h = open(text);
        bullets(&mut h);
        play_times(&mut h, 1000);
        let end = if text.ends_with('\n') { "\n" } else { "" };
        assert_eq!(h.text(), format!("- a\n- b\n- c\n- d{end}"));
        assert_eq!(reason(&h), "notice-macro-edge");
        let count = h.notice().unwrap().args[0].1.clone();
        assert_eq!(count, evo_ui::MessageArg::from(3u64));
        h.cmd("edit.undo");
        assert_eq!(h.text(), format!("- a\nb\nc\nd{end}"));
    }
    // ちょうどの回数なら、止まったとは言わない
    let mut h = open("a\nb\nc\nd");
    bullets(&mut h);
    play_times(&mut h, 3);
    assert_eq!(h.text(), "- a\n- b\n- c\n- d");
    assert_eq!(notice(&h), "notice-macro-done");
}

#[test]
fn many_repeats_are_split_and_can_be_stopped() {
    let mut h = open(&"x\n".repeat(3000));
    bullets(&mut h);
    let out = h.cmd_args(
        "macro.play_times",
        Value::object([("times", Value::Int(5000))]),
    );
    assert_eq!(status(&h), ["status-macro-playing"]);
    // 押したキーは、止めるだけで、文字としては入らない
    let before = h.text();
    h.typ("z");
    assert_eq!(h.text(), before);
    assert_eq!(reason(&h), "notice-macro-interrupted");
    // 止めた後に届いた時機では、続けない
    let (id, _) = last_timer(&out).unwrap();
    h.send(CoreEvent::Service(ServiceEvent::Timer(id)));
    assert_eq!(h.text(), before);
    // 途中までの分も1回で戻る
    h.cmd("edit.undo");
    assert_eq!(h.text(), format!("- x\n{}", "x\n".repeat(2999)));
    play_times(&mut h, 5000);
    assert_eq!(h.text(), "- x\n".repeat(3000));
    h.cmd("edit.undo");
    assert_eq!(h.text(), format!("- x\n{}", "x\n".repeat(2999)));
}

#[test]
fn history_limits_do_not_split_the_run() {
    let settings = Settings {
        undo_max_entries: 5,
        ..Settings::default()
    };
    let mut h = H::opened(settings, "a.txt", &"x\n".repeat(500));
    bullets(&mut h);
    play_times(&mut h, 1000);
    assert_eq!(h.text(), "- x\n".repeat(500));
    h.cmd("edit.undo");
    assert_eq!(h.text(), format!("- x\n{}", "x\n".repeat(499)));
    // 記録のときに打った分 (空白で2つに分かれる) も残っている
    h.cmd("edit.undo");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "x\n".repeat(500));
}

#[test]
fn searching_steps_stop_when_nothing_is_left() {
    let mut h = open("one foo\ntwo foo\nthree foo\nfour\n");
    record(&mut h);
    h.key(KeyCode::Char('f'), CTRL);
    h.typ("foo");
    h.key(KeyCode::Esc, NO);
    h.typ("bar");
    record(&mut h);
    assert_eq!(h.text(), "one bar\ntwo foo\nthree foo\nfour\n");
    play_times(&mut h, 100);
    assert_eq!(h.text(), "one bar\ntwo bar\nthree bar\nfour\n");
    assert_eq!(reason(&h), "notice-search-not-found");
    assert!(h.core.shell().input.is_none());
    // F3 で探すものは、端を越えたら止まる
    let mut h = open("foo\nfoo\nfoo\n");
    h.cmd_args(
        "search.find",
        Value::object([("query", Value::from("foo"))]),
    );
    h.key(KeyCode::Esc, NO);
    h.select(&[(0, 0)]);
    record(&mut h);
    h.key(KeyCode::F(3), NO);
    h.key(KeyCode::Right, NO);
    h.typ("!");
    record(&mut h);
    play_times(&mut h, 100);
    assert_eq!(h.text(), "foo!\nfoo!\nfoo!\n");
    assert_eq!(reason(&h), "notice-search-wrapped-top");
}

#[test]
fn search_flags_are_set_not_flipped() {
    let mut h = open("Foo foo\nFoo foo\n");
    record(&mut h);
    h.key(KeyCode::Char('f'), CTRL);
    h.typ("foo");
    h.cmd("search.toggle_case");
    h.key(KeyCode::Esc, NO);
    h.typ("x");
    record(&mut h);
    assert_eq!(h.text(), "Foo x\nFoo foo\n");
    play(&mut h);
    assert_eq!(h.text(), "Foo x\nFoo x\n");
}

#[test]
fn copy_and_paste_use_what_the_run_copied() {
    let mut h = open("a=1\nb=2\nc=3\n");
    record(&mut h);
    // 行の頭の文字を、行の終わりへ写す
    h.key(KeyCode::Home, NO);
    h.key(KeyCode::Right, SHIFT);
    let out = h.key(KeyCode::Char('c'), CTRL);
    assert_eq!(written(&out), ["a"]);
    h.key(KeyCode::End, NO);
    let out = h.key(KeyCode::Char('v'), CTRL);
    assert!(reads(&out));
    h.ui(Event::Paste {
        text: "a".into(),
        source: PasteSource::Clipboard,
    });
    h.key(KeyCode::Down, NO);
    record(&mut h);
    assert_eq!(h.text(), "a=1a\nb=2\nc=3\n");
    let out = play_times(&mut h, 10);
    assert_eq!(h.text(), "a=1a\nb=2b\nc=3c\n");
    // クリップボードには、終わりに最後のものだけを書く
    assert!(!reads(&out));
    assert_eq!(written(&out), ["c"]);
}

#[test]
fn terminal_paste_of_a_copied_text_is_a_paste() {
    let mut h = open("a\nb\n");
    record(&mut h);
    h.key(KeyCode::Home, NO);
    h.key(KeyCode::Right, SHIFT);
    h.key(KeyCode::Char('c'), CTRL);
    h.key(KeyCode::End, NO);
    for s in ["a", "-X-"] {
        h.ui(Event::Paste {
            text: s.into(),
            source: PasteSource::Bracketed,
        });
    }
    h.key(KeyCode::Down, NO);
    record(&mut h);
    play(&mut h);
    assert_eq!(h.text(), "aa-X-\nbb-X-\n");
}

#[test]
fn paste_from_before_the_run_waits_for_the_clipboard() {
    let mut h = open("\n\n");
    record(&mut h);
    h.key(KeyCode::Char('v'), CTRL);
    h.ui(Event::Paste {
        text: "old".into(),
        source: PasteSource::Clipboard,
    });
    h.typ("!");
    record(&mut h);
    assert_eq!(h.text(), "old!\n\n");
    let out = h.key(KeyCode::F(9), NO);
    assert!(reads(&out));
    assert_eq!(h.text(), "old!\n\n");
    let out = h.ui(Event::Paste {
        text: "new".into(),
        source: PasteSource::Clipboard,
    });
    assert_eq!(h.text(), "old!new!\n\n");
    assert!(written(&out).is_empty());
    assert!(status(&h).is_empty());
    // 届かなければ、あきらめる
    let out = h.key(KeyCode::F(9), NO);
    let (id, _) = last_timer(&out).unwrap();
    h.now += Duration::from_secs(4);
    h.send(CoreEvent::Service(ServiceEvent::Timer(id)));
    assert_eq!(reason(&h), "notice-macro-no-clipboard");
    assert_eq!(h.text(), "old!new!\n\n");
}

#[test]
fn undo_takes_back_the_recorded_steps() {
    let mut h = open("a\nb\n");
    h.typ("0");
    record(&mut h);
    h.key(KeyCode::Home, NO);
    h.typ("x");
    h.key(KeyCode::Right, NO);
    h.typ("yy");
    h.key(KeyCode::Char('z'), CTRL);
    h.typ("z");
    record(&mut h);
    assert_eq!(h.text(), "x0za\nb\n");
    h.select(&[(5, 5)]);
    play(&mut h);
    assert_eq!(h.text(), "x0za\nxbz\n");
    // 記録の前までは戻さない
    record(&mut h);
    h.key(KeyCode::Char('z'), CTRL);
    assert_eq!(notice(&h), "notice-macro-undo-start");
    assert_eq!(h.text(), "x0za\nxbz\n");
}

#[test]
fn japanese_input_and_columns_of_a_table() {
    let mut h = H::opened(Settings::default(), "a.csv", "a,b\nc,d\ne,f\n");
    record(&mut h);
    h.ui(Event::Ime(ImeEvent::Commit {
        text: "漢字".into(),
    }));
    h.cmd("table.cell_below");
    record(&mut h);
    play_times(&mut h, 10);
    assert_eq!(h.text(), "漢字a,b\n漢字,d\n漢字,f\n");
}

#[test]
fn quotes_do_not_depend_on_colors() {
    let mut h = H::opened(Settings::default(), "a.rs", "let a = ;\nlet b = ;\n");
    h.select(&[(8, 8)]);
    record(&mut h);
    h.typ("\"x\"");
    h.key(KeyCode::Down, NO);
    h.key(KeyCode::End, NO);
    h.key(KeyCode::Left, NO);
    record(&mut h);
    play(&mut h);
    assert_eq!(h.text(), "let a = \"x\";\nlet b = \"x\";\n");
}

#[test]
fn what_cannot_be_repeated_is_not_recorded() {
    let mut h = open("a\n");
    record(&mut h);
    h.cmd("edit.filter_command");
    assert_eq!(notice(&h), "notice-macro-refused");
    assert!(h.core.shell().input.is_none());
    h.cmd("view.toggle_wrap");
    assert_eq!(notice(&h), "notice-macro-skipped");
    h.ui(Event::Pointer(PointerEvent {
        kind: PointerKind::Press,
        button: PointerButton::Left,
        mods: NO,
        view: h.core.active_view(),
        pos: 0,
        overflow: 0,
        col: None,
    }));
    assert_eq!(notice(&h), "notice-macro-pointer");
    h.cmd("macro.play");
    assert_eq!(notice(&h), "notice-macro-recording");
    record(&mut h);
    assert_eq!(notice(&h), "notice-macro-empty");
    play(&mut h);
    assert_eq!(notice(&h), "notice-macro-none");
}

#[test]
fn a_command_from_the_palette_is_recorded() {
    let mut h = open("a\nb\n");
    record(&mut h);
    h.key(KeyCode::F(1), NO);
    assert!(h.core.shell().palette.is_some());
    h.typ("duplicate");
    h.key(KeyCode::Esc, NO);
    h.cmd("edit.duplicate_lines_down");
    record(&mut h);
    let count = h.notice().unwrap().args[0].1.clone();
    assert_eq!(count, evo_ui::MessageArg::from(1u64));
}

#[test]
fn times_are_asked_for() {
    let mut h = open("");
    record(&mut h);
    h.typ("ab");
    record(&mut h);
    h.key(KeyCode::Char('k'), CTRL);
    h.key(KeyCode::Char('H'), SHIFT);
    assert!(h.core.shell().input.is_some());
    h.typ("0");
    h.key(KeyCode::Enter, NO);
    assert_eq!(notice(&h), "notice-macro-bad-times");
    h.key(KeyCode::Backspace, NO);
    h.typ("３");
    let out = h.key(KeyCode::Enter, NO);
    finish(&mut h, out);
    assert_eq!(h.text(), "abababab");
    assert_eq!(notice(&h), "notice-macro-done");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "ab");
}

#[test]
fn nothing_changing_stops_the_run() {
    let mut h = open("abc");
    record(&mut h);
    h.key(KeyCode::Home, NO);
    record(&mut h);
    play_times(&mut h, 100);
    assert_eq!(reason(&h), "notice-macro-no-change");
}

#[test]
fn a_large_document_is_searched_at_once() {
    // 1つだけ、終わりにある。数えるジョブを待たずに見つける
    let mut h = open(&format!("{}needle\n", "x\n".repeat(1 << 20)));
    record(&mut h);
    h.key(KeyCode::Char('f'), CTRL);
    h.typ("needle");
    h.key(KeyCode::Esc, NO);
    h.key(KeyCode::Delete, NO);
    record(&mut h);
    h.cmd("edit.undo");
    h.select(&[(0, 0)]);
    let out = play(&mut h);
    assert!(!h.text().contains("needle"));
    let searches = H::all_jobs(&out)
        .iter()
        .filter(|j| matches!(j.kind, JobKind::Search { .. }))
        .count();
    assert!(searches <= 1, "{searches}");
    let _ = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows: 5,
        },
        &evo_core::Env {
            layout: &h.layout,
            now: h.now,
        },
    );
}

/// 手順をでたらめに選んでも、同じ所から再生すれば、記録したときと同じになり、undo 1回で戻る。
#[test]
fn playing_from_the_same_place_gives_the_same_text() {
    const COMMANDS: &[&str] = &[
        "cursor.left",
        "cursor.right",
        "cursor.up",
        "cursor.down",
        "cursor.word_right",
        "cursor.line_start",
        "cursor.line_end",
        "cursor.add_below",
        "select.right",
        "select.down",
        "select.word_left",
        "select.line_end",
        "selection.add_next_match",
        "selection.toggle_column",
        "edit.cut",
        "edit.copy",
        "edit.newline",
        "edit.delete_backward",
        "edit.delete_forward",
        "edit.delete_lines",
        "edit.duplicate_lines_down",
        "edit.move_lines_down",
        "edit.indent",
        "edit.outdent",
        "edit.toggle_comment",
        "edit.to_uppercase",
        "edit.to_fullwidth",
        "edit.to_unicode_escape",
        "edit.from_unicode_escape",
        "edit.join_lines",
        "edit.undo",
        "view.toggle_fold",
        "view.unfold_all",
        "view.cancel",
        "table.next_cell",
        "table.insert_column_right",
        "search.next",
        "search.toggle_case",
    ];
    const TEXT: &str = "fn a(x) {\n    b, \"c\", d\n\n    'e', f\n}\nfn a(y) {\n    g\n}\n";
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut whole = 0;
    for round in 0..600 {
        let name = ["a.rs", "a.csv", "a.txt"][round % 3];
        let mut h = H::opened(Settings::default(), name, TEXT);
        h.cmd_args("search.find", Value::object([("query", Value::from("a"))]));
        h.key(KeyCode::Esc, NO);
        let at = next(TEXT.len());
        h.select(&[(at, at)]);
        let start = h.doc().history.state_id();
        record(&mut h);
        let mut log = Vec::new();
        for _ in 0..next(14) + 1 {
            h.now += Duration::from_millis(next(3) as u64 * 700);
            match next(8) {
                0..=4 => {
                    let id = COMMANDS[next(COMMANDS.len())];
                    log.push(id.to_owned());
                    h.cmd(id);
                }
                5 => {
                    let c = ['(', ')', '"', '\'', 'x', ' ', '}', ','][next(8)];
                    log.push(format!("{c:?}"));
                    h.key(KeyCode::Char(c), NO);
                }
                6 => {
                    log.push("検索".into());
                    h.key(KeyCode::Char('f'), CTRL);
                    h.typ(["a", "fn", "g"][next(3)]);
                    h.key([KeyCode::Enter, KeyCode::Esc][next(2)], NO);
                    h.key(KeyCode::Esc, NO);
                }
                _ => {
                    log.push("貼り付け".into());
                    h.ui(Event::Paste {
                        text: ["p", "q,r", "s\nt\n"][next(3)].into(),
                        source: PasteSource::Bracketed,
                    });
                }
            }
        }
        record(&mut h);
        let want = h.text();
        for _ in 0..100 {
            if h.doc().history.state_id() == start {
                break;
            }
            h.cmd("edit.undo");
        }
        assert_eq!(h.text(), TEXT, "{log:?}");
        h.cmd("view.unfold_all");
        h.cmd_args(
            "search.find",
            Value::object([("query", Value::from("a")), ("case", Value::from(false))]),
        );
        h.key(KeyCode::Esc, NO);
        h.select(&[(at, at)]);
        h.now += Duration::from_secs(5);
        play(&mut h);
        if !notice(&h).starts_with("notice-macro-stopped") {
            whole += 1;
            assert_eq!(h.text(), want, "{name} {at} {log:?} {:?}", h.notice());
        }
        if h.text() != TEXT {
            h.cmd("edit.undo");
        }
        assert_eq!(h.text(), TEXT, "{log:?}");
        play_times(&mut h, 3);
    }
    assert!(whole > 200, "{whole}");
}

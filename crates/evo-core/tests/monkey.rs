//! 乱数の試験 (09 §2)。どのコマンドとキーの並びでも落ちず、選択が本文の中にあること。
//!
//! `MONKEY_ITERS`、`MONKEY_SEED`、`MONKEY_FROM` で回数と種を、`MONKEY_FOCUS` で編集のコマンドに
//! 絞るかを変える。`MONKEY_FULL` で、落ちたときの手順をすべて出す。

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use evo_core::Env;
use evo_core::settings::Settings;
use evo_ui::{
    Event, ImeEvent, KeyCode, Modifiers, PasteSource, PointerButton, PointerEvent, PointerKind,
    ScrollAmount, Value, ViewRequest,
};

mod common;
use common::H;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

const ATOMS: &[&str] = &[
    "a",
    "b",
    "fn",
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "あ",
    "ｱ",
    "ﾞ",
    "漢",
    "e\u{301}",
    "\u{200b}",
    "\u{200d}",
    "👨\u{200d}👩\u{200d}👧",
    "🇯🇵",
    "\u{feff}",
    "\u{202e}",
    "\"",
    "'",
    ",",
    ";",
    "|",
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    "<",
    ">",
    "#",
    "//",
    "/*",
    "*/",
    "$1",
    "${1:x}",
    "\\",
    "\u{1b}[31m",
    "\u{0}",
    "\u{7f}",
    "𠮷",
    "-",
    "- ",
    "1. ",
    "```",
    "=======",
    "<<<<<<< a",
    ">>>>>>> b",
    "0",
    "9999999999999999999999",
    "\u{3000}",
    "\u{a0}",
    "A",
    "Ａ",
    "\u{85}",
    "\u{2028}",
    ":",
    "x.rs:1:1",
];

fn text(r: &mut Rng, max: usize) -> String {
    let n = r.below(max);
    (0..n).map(|_| *r.pick(ATOMS)).collect()
}

fn mods(r: &mut Rng) -> Modifiers {
    let mut m = Modifiers::NONE;
    m.ctrl = r.below(4) == 0;
    m.shift = r.below(4) == 0;
    m.alt = r.below(8) == 0;
    m
}

fn key(r: &mut Rng) -> KeyCode {
    match r.below(18) {
        0 => KeyCode::Enter,
        1 => KeyCode::Tab,
        2 => KeyCode::Backspace,
        3 => KeyCode::Delete,
        4 => KeyCode::Esc,
        5 => KeyCode::Left,
        6 => KeyCode::Right,
        7 => KeyCode::Up,
        8 => KeyCode::Down,
        9 => KeyCode::Home,
        10 => KeyCode::End,
        11 => KeyCode::PageUp,
        12 => KeyCode::PageDown,
        13 => KeyCode::F(1 + r.below(12) as u8),
        14 => KeyCode::Insert,
        _ => KeyCode::Char(r.pick(ATOMS).chars().next().unwrap()),
    }
}

fn render(h: &H, rows: u32) {
    let env = Env {
        layout: &h.layout,
        now: h.now,
    };
    let shell = h.core.shell();
    let _ = format!("{shell:?}").len();
    let v = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows,
        },
        &env,
    );
    let _ = v.lines.len();
}

fn step(h: &mut H, r: &mut Rng, ids: &[String], log: &mut Vec<String>) {
    let view = h.core.active_view();
    match r.below(20) {
        0..=7 => {
            let id = r.pick(ids).clone();
            log.push(format!("cmd {id}"));
            h.cmd(&id);
        }
        8..=10 => {
            let (k, m) = (key(r), mods(r));
            log.push(format!("key {k:?} {m:?}"));
            h.key(k, m);
        }
        11 => {
            let t = text(r, 12);
            log.push(format!("paste {t:?}"));
            let source = if r.below(2) == 0 {
                PasteSource::Clipboard
            } else {
                PasteSource::Bracketed
            };
            h.ui(Event::Paste { text: t, source });
        }
        12 => {
            let t = text(r, 4);
            log.push(format!("insert {t:?}"));
            h.cmd_args(
                "edit.insert_text",
                Value::object([("text", Value::from(t.as_str()))]),
            );
        }
        13 => {
            let len = h.doc().text.len_bytes();
            let n = 1 + r.below(4);
            let ranges: Vec<(usize, usize)> = (0..n)
                .map(|_| (r.below(len + 2), r.below(len + 2)))
                .collect();
            log.push(format!("select {ranges:?}"));
            let mut rs: Vec<_> = ranges
                .iter()
                .map(|&(a, b)| evo_text::Range::new(a, b))
                .collect();
            rs.sort_by_key(|x| x.start());
            let mut ok: Vec<evo_text::Range> = Vec::new();
            for x in rs {
                if ok.last().is_none_or(|l| l.end() < x.start()) {
                    ok.push(x);
                }
            }
            h.core
                .set_selection_for_test(evo_text::Selection::new(ok, 0));
        }
        14 => {
            let (rows, width) = (r.below(6) as u32, r.below(12) as u32);
            log.push(format!("resize {rows} {width}"));
            h.ui(Event::Resize {
                pane: None,
                rows,
                width,
            });
        }
        15 => {
            let len = h.doc().text.len_bytes();
            let e = PointerEvent {
                kind: *r.pick(&[PointerKind::Press, PointerKind::Drag, PointerKind::Release]),
                button: *r.pick(&[
                    PointerButton::Left,
                    PointerButton::Right,
                    PointerButton::Middle,
                ]),
                mods: mods(r),
                view,
                pos: r.below(len + 3),
                overflow: r.below(7) as i32 - 3,
                col: (r.below(2) == 0).then(|| r.below(50) as u32),
            };
            log.push(format!("pointer {e:?}"));
            h.ui(Event::Pointer(e));
        }
        16 => {
            let amount = match r.below(3) {
                0 => ScrollAmount::Lines(r.below(41) as i32 - 20),
                1 => ScrollAmount::Columns(r.below(41) as i32 - 20),
                _ => ScrollAmount::ToLine(r.below(50) as u32),
            };
            log.push(format!("scroll {amount:?}"));
            h.ui(Event::Scroll { view, amount });
        }
        17 => {
            let t = text(r, 3);
            let e = if r.below(2) == 0 {
                ImeEvent::Preedit {
                    cursor: (r.below(2) == 0).then(|| r.below(t.len() + 2)),
                    target: (r.below(2) == 0).then(|| {
                        let a = r.below(t.len() + 2);
                        a..a + r.below(4)
                    }),
                    text: t,
                }
            } else {
                ImeEvent::Commit { text: t }
            };
            log.push(format!("ime {e:?}"));
            h.ui(Event::Ime(e));
        }
        _ => {
            let c = r.pick(ATOMS).chars().next().unwrap();
            log.push(format!("type {c:?}"));
            h.key(KeyCode::Char(c), Modifiers::NONE);
        }
    }
    let rows = r.below(12) as u32;
    render(h, rows);
    // 選択は本文の中の文字の境目にあること
    let d = h
        .core
        .document(h.core.view_state(h.core.active_view()).unwrap().doc);
    if let Some(d) = d {
        let len = d.text.len_bytes();
        let sel = &h.core.view_state(h.core.active_view()).unwrap().selection;
        for x in sel.ranges() {
            assert!(x.anchor <= len && x.head <= len, "selection outside text");
            assert!(
                d.text.is_char_boundary(x.anchor) && d.text.is_char_boundary(x.head),
                "selection inside a character"
            );
        }
    }
}

/// 見えている行を、幅を端末の桁に直して文字にしたもの。
fn seen(h: &H) -> String {
    let env = Env {
        layout: &h.layout,
        now: h.now,
    };
    let view = h.core.active_view();
    let v = h.core.view(&ViewRequest { view, rows: 8 }, &env);
    let unit = h.layout.0;
    let mut out = String::new();
    for l in v.lines.iter().chain(v.columns.iter().flatten()) {
        out += &format!("{:?}@{}:", l.range, l.start_col / unit);
        for s in &l.segments {
            out += &format!("[{}|{}]", s.text, s.width / unit);
        }
        out.push('\n');
    }
    out
}

/// 幅を10倍に数える計測でも、本文、選択、見える行が同じになること (05 §2.2)。
/// GUI のように、桁でない単位で測るときのため。
#[test]
fn unit_of_measure_does_not_matter() {
    for i in 0..60u64 {
        let seed = (i + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let run = |scale: u32| {
            let mut r = Rng(seed);
            let name = *r.pick(&["a.rs", "a.csv", "a.tsv", "a.txt"]);
            let body = text(&mut r, 200);
            let mut h = H::with(Settings::default());
            h.layout = common::Scaled(scale);
            h.open_first(name, &body);
            let ids: Vec<String> = h
                .core
                .registry()
                .all()
                .iter()
                .map(|s| s.id.clone())
                .filter(|i| {
                    [
                        "edit.",
                        "table.",
                        "cursor.",
                        "select.",
                        "selection.",
                        "view.",
                    ]
                    .iter()
                    .any(|k| i.starts_with(k))
                })
                .collect();
            let mut log = vec![format!("open {name} {body:?}")];
            let mut out = Vec::new();
            for _ in 0..40 {
                step(&mut h, &mut r, &ids, &mut log);
                out.push((h.marked(), seen(&h)));
            }
            (log, out)
        };
        let ((log, a), (_, b)) = (run(1), run(10));
        for (n, (x, y)) in a.iter().zip(&b).enumerate() {
            assert_eq!(x, y, "seed {i}: {:?}", &log[..n + 2]);
        }
    }
}

#[test]
fn monkey() {
    let iters: u64 = std::env::var("MONKEY_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let seed0: u64 = std::env::var("MONKEY_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let names = [
        "a.rs",
        "a.csv",
        "a.tsv",
        "a.md",
        "a.txt",
        "a.py",
        "a.json",
        "a.toml",
        "a.go",
        "a.php",
        "a.html",
        "a.sh",
        "Makefile",
        ".editorconfig",
    ];
    let mut seen = std::collections::BTreeMap::<String, String>::new();
    let from: u64 = std::env::var("MONKEY_FROM")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    for i in from..from + iters {
        let seed = seed0
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(i + 1);
        let mut r = Rng(seed | 1);
        let name = *r.pick(&names);
        let body = text(&mut r, 60);
        let mut log = vec![format!("open {name} {body:?}")];
        let focus = std::env::var_os("MONKEY_FOCUS").is_some();
        let body = if focus {
            format!("{body}\n{}", text(&mut r, 200))
        } else {
            body
        };
        let res = catch_unwind(AssertUnwindSafe(|| {
            let mut settings = Settings::default();
            let snips: Vec<evo_core::snippet::Snippet> = (0..6)
                .map(|i| evo_core::snippet::Snippet {
                    prefix: format!("s{i}"),
                    name: String::new(),
                    languages: Vec::new(),
                    body: text(&mut r, 12),
                })
                .collect();
            settings.snippets = std::sync::Arc::new(snips);
            let mut h = H::opened(settings, name, &body);
            h.step = Duration::from_millis(*r.pick(&[0u64, 50, 5000]));
            let mut ids: Vec<String> = h
                .core
                .registry()
                .all()
                .iter()
                .map(|s| s.id.clone())
                .collect();
            if focus {
                let keep = [
                    "edit.",
                    "table.",
                    "cursor.",
                    "select.",
                    "selection.",
                    "snippet.",
                    "chars.",
                    "view.toggle_",
                    "view.fold",
                    "view.unfold",
                    "view.check",
                    "view.count",
                    "view.char_info",
                    "view.split",
                    "view.cancel",
                    "search.toggle",
                    "search.next",
                    "search.previous",
                    "search.find",
                    "search.replace",
                    "search.extract",
                    "tab.",
                    "diff.",
                    "input.",
                    "palette.",
                    "list.",
                    "confirm.",
                    "file.set_eol",
                    "file.new",
                ];
                ids.retain(|i| keep.iter().any(|k| i.starts_with(k)));
            }
            for _ in 0..80 {
                if focus && r.below(12) == 0 {
                    let p = format!("s{}", r.below(6));
                    log.push(format!("snippet {p}"));
                    h.cmd_args(
                        "snippet.insert",
                        Value::object([("prefix", Value::from(p.as_str()))]),
                    );
                }
                if focus && r.below(8) == 0 {
                    // 外で変わったファイルを読み直す (本文が丸ごと入れ替わる)
                    let out = h.cmd("file.reload");
                    let job =
                        common::job_of(&out, |k| matches!(k, evo_core::jobs::JobKind::Load(_)));
                    if let Some(j) = job {
                        let t = text(&mut r, 40);
                        log.push(format!("reload {t:?}"));
                        h.done(&j, common::loaded(&t));
                    }
                }
                step(&mut h, &mut r, &ids, &mut log);
            }
        }));
        if let Err(e) = res {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default();
            let take = if std::env::var_os("MONKEY_FULL").is_some() {
                1000
            } else {
                6
            };
            let tail: Vec<String> = log.iter().rev().take(take).rev().cloned().collect();
            seen.entry(msg)
                .or_insert_with(|| format!("seed {i}: {} ... {}", log[0], tail.join(" | ")));
        }
    }
    for (m, s) in &seen {
        eprintln!("PANIC: {m}\n   {s}\n");
    }
    assert!(seen.is_empty(), "{} distinct panics", seen.len());
}

fn pointer(h: &mut H, kind: PointerKind, pos: usize, overflow: i32) -> Vec<evo_core::CoreEffect> {
    let view = h.core.active_view();
    h.ui(Event::Pointer(PointerEvent {
        kind,
        button: PointerButton::Left,
        mods: Modifiers::NONE,
        view,
        pos,
        overflow,
        col: None,
    }))
}

/// 押したまま本文が縮むと、古い位置で選択を作る。
#[test]
fn drag_after_text_shrinks_keeps_selection_inside() {
    let body = "あいうえお\n".repeat(8);
    let mut h = H::opened(Settings::default(), "a.txt", &body);
    let len = h.text().len();
    pointer(&mut h, PointerKind::Press, len - 1, 0);
    // 押している間に本文が変わる (ここでは undo できる編集。実際には再読み込みや出力の切り詰め)
    h.cmd("edit.select_all");
    h.cmd_args(
        "edit.insert_text",
        Value::object([("text", Value::from("あ"))]),
    );
    pointer(&mut h, PointerKind::Drag, 0, 0);
    let sel = h.sel().primary();
    let len = h.text().len();
    let bad = sel.anchor > len || sel.head > len;
    // 範囲の外の選択のまま、描く、写す、消す (ここで落ちる)
    render(&h, 10);
    h.cmd("edit.copy");
    h.cmd("edit.delete_backward");
    assert!(!bad, "selection {sel:?} outside text of {len} bytes");
}

mod task_output {
    use super::*;
    use common::{job_of, path};
    use evo_core::CoreEvent;
    use evo_core::jobs::{JobKind, JobOutcome, JobRequest, ServiceEvent};
    use evo_core::locate::Target;
    use evo_core::tasks::TaskChunk;

    fn started() -> (H, JobRequest) {
        let mut h = H::opened(Settings::default(), "a.txt", "x\n");
        h.core.set_trust_list(vec![path("")]);
        let root = path("").to_string_lossy().into_owned();
        h.cmd_args(
            "file.open_folder",
            Value::object([("path", Value::from(root.as_str()))]),
        );
        if h.core.shell().tree.is_some_and(|t| t.focused) {
            h.key(KeyCode::Esc, Modifiers::NONE);
        }
        let out = h.cmd_args(
            "task.run_command",
            Value::object([("command", Value::from("x"))]),
        );
        let j = job_of(&out, |k| matches!(k, JobKind::RunTask(_))).expect("task job");
        (h, j)
    }

    /// 出力が届き、古い行が捨てられる間に、選ぶ、移る、引く。落ちないこと。
    #[test]
    fn output_arrives_and_is_trimmed_while_the_user_acts() {
        let mut seen = std::collections::BTreeMap::<String, String>::new();
        for seed in 1..=6u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut log = Vec::new();
            let res = catch_unwind(AssertUnwindSafe(|| {
                let (mut h, j) = started();
                let ids: Vec<String> = [
                    "task.next_result",
                    "task.previous_result",
                    "task.open_result",
                    "cursor.doc_start",
                    "cursor.doc_end",
                    "cursor.up",
                    "cursor.down",
                    "select.page_up",
                    "select.page_down",
                    "edit.select_all",
                    "edit.copy",
                    "view.toggle_wrap",
                    "view.toggle_follow",
                    "view.fold_all",
                    "view.toggle_fold",
                    "view.unfold_all",
                    "selection.toggle_column",
                    "search.next",
                    "view.toggle_table",
                    "cursor.add_below",
                    "selection.add_next_match",
                    "view.split_right",
                    "view.focus_next",
                ]
                .iter()
                .map(|s| (*s).to_owned())
                .collect();
                for n in 0..40 {
                    // 1回に 0.6MB ほど。17回ほどで上限の 10MB を超える
                    let line = format!(
                        "{}src/a.rs:{n}:1 あいう\n",
                        text(&mut r, 6).replace(['\n', '\r'], "")
                    );
                    let lines = (600 << 10) / line.len().max(1);
                    let body = line.repeat(lines);
                    let targets = (0..lines.min(50))
                        .map(|i| {
                            (
                                i * (lines / 50).max(1),
                                Target {
                                    path: path("a.txt"),
                                    line: 1 + r.below(5),
                                    column: Some(r.below(9)),
                                },
                            )
                        })
                        .filter(|(i, _)| *i < lines)
                        .collect();
                    let c = TaskChunk {
                        text: body,
                        tail: text(&mut r, 3).replace(['\n', '\r'], ""),
                        targets,
                        ..TaskChunk::default()
                    };
                    log.push(format!("chunk {n}"));
                    h.send(CoreEvent::Service(ServiceEvent::Partial {
                        id: j.id,
                        outcome: JobOutcome::TaskOutput(c),
                    }));
                    for _ in 0..6 {
                        step(&mut h, &mut r, &ids, &mut log);
                    }
                }
            }));
            if let Err(e) = res {
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                let tail: Vec<String> = log.iter().rev().take(8).rev().cloned().collect();
                seen.entry(msg)
                    .or_insert_with(|| format!("seed {seed}: {}", tail.join(" | ")));
            }
        }
        for (m, s) in &seen {
            eprintln!("PANIC: {m}\n   {s}\n");
        }
        assert!(seen.is_empty(), "{} distinct panics", seen.len());
    }

    /// 出力のタブで引いて選んでいる間に、古い行が捨てられる。
    #[test]
    fn dragging_while_old_output_is_dropped() {
        let (mut h, j) = started();
        let send = |h: &mut H, body: String| {
            h.send(CoreEvent::Service(ServiceEvent::Partial {
                id: j.id,
                outcome: JobOutcome::TaskOutput(TaskChunk {
                    text: body,
                    ..TaskChunk::default()
                }),
            }));
        };
        let line = "あいうえお かきくけこ 0123456789\n";
        send(&mut h, line.repeat((9 << 20) / line.len()));
        let view = h.core.active_view();
        let doc = h.core.view_state(view).unwrap().doc;
        let len = h.core.document(doc).unwrap().text.len_bytes();
        assert!(len > 8 << 20, "the task tab is in front");
        // 終わりの近くを押す
        pointer(&mut h, PointerKind::Press, len - 40, 0);
        // 押している間に出力が届き、上限 (10MB) を超えて古い行が捨てられる
        send(&mut h, line.repeat((2 << 20) / line.len()));
        let now = h.core.document(doc).unwrap().text.len_bytes();
        assert!(now < len, "old lines were dropped: {len} -> {now}");
        // 少し引く
        pointer(&mut h, PointerKind::Drag, now - 10, 0);
        let sel = h.core.view_state(view).unwrap().selection.primary();
        let text = &h.core.document(doc).unwrap().text;
        assert!(
            sel.anchor <= now && sel.head <= now && text.is_char_boundary(sel.anchor),
            "selection {sel:?} is not a place in the text of {now} bytes"
        );
        render(&h, 10);
        h.cmd("edit.copy");
    }
}

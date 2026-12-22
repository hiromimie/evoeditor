//! v0.6.8 の編集の改善の試験 (ADR-0087。04 §2.1.1、05 §2.12)。サービスの結果は試験が手で返す。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use evo_core::commands::Keymap;
use evo_core::editorconfig::IndentRules;
use evo_core::encoding::TextEncoding;
use evo_core::jobs::{
    FileRecord, JobKind, JobOutcome, JobRequest, Loaded, ServiceEffect, ServiceEvent, TimerId,
};
use evo_core::settings::Settings;
use evo_core::{CellLayout, Core, CoreEffect, CoreEvent, Env};
use evo_text::{EolCounts, Range, Selection, Text};
use evo_ui::{
    Capabilities, ClipboardRequest, CommandRequest, Effect, Event, Invoker, KeyCode, KeyEvent,
    Modifiers, PasteSource, PointerButton, PointerEvent, PointerKind, Value,
};

struct H {
    core: Core,
    now: Instant,
    layout: CellLayout,
}

impl H {
    fn new(text: &str) -> Self {
        let mut h = Self::with(Settings::default());
        h.open("a.txt", text);
        h
    }

    fn with(settings: Settings) -> Self {
        let mut h = Self {
            core: Core::new(settings, Keymap::defaults(), Capabilities::default()),
            now: Instant::now(),
            layout: CellLayout::default(),
        };
        h.ui(Event::Resize {
            pane: None,
            rows: 5,
            width: 40,
        });
        h
    }

    fn send(&mut self, e: CoreEvent) -> Vec<CoreEffect> {
        let env = Env {
            layout: &self.layout,
            now: self.now,
        };
        self.core.handle(e, &env)
    }

    fn ui(&mut self, e: Event) -> Vec<CoreEffect> {
        self.send(CoreEvent::Ui(e))
    }

    fn key(&mut self, code: KeyCode, mods: Modifiers) -> Vec<CoreEffect> {
        self.ui(Event::Key(KeyEvent::new(code, mods)))
    }

    fn typ(&mut self, s: &str) {
        for c in s.chars() {
            self.key(KeyCode::Char(c), Modifiers::NONE);
        }
    }

    fn cmd(&mut self, id: &str) -> Vec<CoreEffect> {
        self.cmd_args(id, Value::Null)
    }

    fn cmd_args(&mut self, id: &str, args: Value) -> Vec<CoreEffect> {
        self.ui(Event::Command(
            CommandRequest::user(id, Invoker::External).with_args(args),
        ))
    }

    fn done(&mut self, j: &JobRequest, outcome: JobOutcome) -> Vec<CoreEffect> {
        self.send(CoreEvent::Service(ServiceEvent::JobDone {
            id: j.id,
            doc: j.doc,
            version: j.version,
            outcome,
        }))
    }

    /// ファイルを開き、読み込みを終える。返すのは `.editorconfig` を読むジョブ。
    fn open(&mut self, name: &str, text: &str) -> Option<JobRequest> {
        let out = self.cmd_args(
            "file.open",
            Value::object([("path", Value::from(path(name).to_string_lossy().as_ref()))]),
        );
        self.finish(&out, text)
    }

    fn finish(&mut self, out: &[CoreEffect], text: &str) -> Option<JobRequest> {
        if let Some(j) = job(out, |k| matches!(k, JobKind::Load(_))) {
            self.done(&j, loaded(text));
        }
        job(out, |k| matches!(k, JobKind::EditorConfig(_)))
    }

    fn text(&self) -> String {
        self.doc().text.to_string_lossless()
    }

    fn doc(&self) -> &evo_core::Document {
        self.core.document(self.core.main_document()).unwrap()
    }

    fn name(&self) -> String {
        self.doc()
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn sel(&self) -> &Selection {
        &self
            .core
            .view_state(self.core.active_view())
            .unwrap()
            .selection
    }

    fn select(&mut self, ranges: &[(usize, usize)]) {
        let r = ranges.iter().map(|&(a, b)| Range::new(a, b)).collect();
        self.core.set_selection_for_test(Selection::new(r, 0));
    }

    /// 選択の頭のある行 (1から) と、選んだ文字列。
    fn at(&self) -> (usize, String) {
        let p = self.sel().primary();
        let t = &self.doc().text;
        (t.line_of(p.head) + 1, t.slice_to_string(p.as_std()))
    }

    fn mouse(&mut self, kind: PointerKind, pos: usize, overflow: i32) -> Vec<CoreEffect> {
        let view = self.core.active_view();
        self.ui(Event::Pointer(PointerEvent {
            kind,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
            view,
            pos,
            overflow,
        }))
    }

    fn click(&mut self, pos: usize) {
        self.mouse(PointerKind::Press, pos, 0);
        self.mouse(PointerKind::Release, pos, 0);
    }

    fn notice(&self) -> Option<evo_ui::Message> {
        self.core.shell().notice.map(|n| n.message)
    }
}

fn path(name: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { "C:\\w" } else { "/w" }).join(name)
}

fn job(out: &[CoreEffect], f: impl Fn(&JobKind) -> bool) -> Option<JobRequest> {
    out.iter().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Job(j)) if f(&j.kind) => Some(j.clone()),
        _ => None,
    })
}

fn timer(out: &[CoreEffect]) -> Option<(TimerId, Instant)> {
    out.iter().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Timer { id, at }) => Some((*id, *at)),
        _ => None,
    })
}

fn loaded(text: &str) -> JobOutcome {
    let mut eols = EolCounts::default();
    let mut cr = false;
    eols.scan(text.as_bytes(), &mut cr);
    JobOutcome::Loaded(Box::new(Loaded {
        text: Text::from_str(text),
        encoding: TextEncoding::Utf8,
        bom: false,
        eols,
        record: FileRecord::default(),
        low_confidence: false,
        roundtrip_error: None,
        other_process: false,
        max_line_len: 10,
        reload_changes: None,
    }))
}

const ENTER: (KeyCode, Modifiers) = (KeyCode::Enter, Modifiers::NONE);
const TAB: (KeyCode, Modifiers) = (KeyCode::Tab, Modifiers::NONE);

// ---- 字下げ (B1、B2) ----

#[test]
fn newline_keeps_the_indentation() {
    // (本文、カーソル、結果、結果のカーソル)
    for (src, at, want, cur) in [
        ("    a\r\n", 5, "    a\r\n    \r\n", 11),
        ("\t  ab\n", 4, "\t  a\n\t  b\n", 8),
        // 字下げの途中では、カーソルの前の分だけ
        ("    a\n", 2, "  \n    a\n", 5),
        ("    a\n", 0, "\n    a\n", 1),
        // 空白だけの行は、空白を次の行へ移す
        ("a\n    \n", 6, "a\n\n    \n", 7),
        // 全角空白は字下げとして扱わない
        ("\u{3000}a\n", 4, "\u{3000}a\n\n", 5),
    ] {
        let mut h = H::new(src);
        h.select(&[(at, at)]);
        h.key(ENTER.0, ENTER.1);
        assert_eq!(h.text(), want, "{src:?} {at}");
        assert_eq!(h.sel().primary().head, cur, "{src:?} {at}");
        h.cmd("edit.undo");
        assert_eq!(h.text(), src);
    }
    // 選択と複数のカーソル。同じ空白だけの行に2つあっても重ならない
    let mut h = H::new("  ab\n    \n");
    h.select(&[(3, 4), (7, 7), (9, 9)]);
    h.key(ENTER.0, ENTER.1);
    assert_eq!(h.text(), "  a\n  \n  \n    \n    \n");
    // 貼り付けには効かない (改行は文書に合わせるので、本文に改行を入れて OS の既定によらなくする)
    let mut h = H::new("  a\n");
    h.select(&[(3, 3)]);
    h.ui(Event::Paste {
        text: "\nb".into(),
        source: PasteSource::Clipboard,
    });
    assert_eq!(h.text(), "  a\nb\n");
    // 設定で切る
    let mut h = H::with(Settings {
        auto_indent: false,
        ..Settings::default()
    });
    h.typ("  a");
    h.key(ENTER.0, ENTER.1);
    h.typ("b");
    assert!(h.text().ends_with("\nb"), "{:?}", h.text());
}

#[test]
fn tab_follows_the_file_then_editorconfig() {
    let two = "a:\n  b:\n    c\n";
    let mut h = H::with(Settings::default());
    let j = h.open("a.yaml", two).expect("パスが決まれば読む");
    assert!(matches!(&j.kind, JobKind::EditorConfig(p) if *p == path("a.yaml")));
    h.key(TAB.0, TAB.1);
    assert_eq!(h.text(), format!("  {two}"));
    h.cmd("edit.outdent");
    assert_eq!(h.text(), two);
    // `.editorconfig` が勝つ
    h.done(
        &j,
        JobOutcome::EditorConfig(IndentRules {
            spaces: Some(true),
            size: Some(3),
            tab_width: Some(8),
        }),
    );
    h.key(TAB.0, TAB.1);
    assert_eq!(h.text(), format!("   {two}"));
    h.cmd("edit.undo");
    h.done(&j, JobOutcome::EditorConfig(IndentRules::default()));

    // タブの文書では、空白を入れる設定でもタブを入れる
    let mut h = H::with(Settings {
        insert_spaces: true,
        ..Settings::default()
    });
    h.open("a.c", "x\n\ty\n");
    h.key(TAB.0, TAB.1);
    assert_eq!(h.text(), "\tx\n\ty\n");

    // どちらも設定で切れる
    let mut h = H::with(Settings {
        detect_indent: false,
        editorconfig: false,
        ..Settings::default()
    });
    assert!(h.open("a.yaml", two).is_none());
    h.key(TAB.0, TAB.1);
    assert_eq!(h.text(), format!("\t{two}"));
}

#[test]
fn editorconfig_for_an_old_path_is_dropped() {
    let mut h = H::with(Settings::default());
    let j = h.open("a.txt", "x\n").unwrap();
    let out = h.cmd_args(
        "file.save_as",
        Value::object([(
            "path",
            Value::from(path("b.txt").to_string_lossy().as_ref()),
        )]),
    );
    let save = job(&out, |k| matches!(k, JobKind::Save(_))).unwrap();
    let out = h.done(
        &save,
        JobOutcome::Saved(evo_core::jobs::Saved {
            record: FileRecord::default(),
            notes: vec![],
        }),
    );
    let j2 = job(&out, |k| matches!(k, JobKind::EditorConfig(_))).expect("新しいパスで読み直す");
    let rules = |n| {
        JobOutcome::EditorConfig(IndentRules {
            spaces: Some(true),
            size: Some(n),
            tab_width: Some(n),
        })
    };
    h.done(&j2, rules(2));
    h.done(&j, rules(8));
    h.key(TAB.0, TAB.1);
    assert_eq!(h.text(), "  x\n");
}

// ---- 行の操作 (B3) ----

#[test]
fn delete_lines_keeps_the_column() {
    // (本文、選択、結果、結果のカーソル)
    for (src, sel, want, cur) in [
        ("ab\ncde\nfgh\n", (4, 4), "ab\nfgh\n", 4),
        ("ab\r\ncde\r\nf\r\n", (6, 6), "ab\r\nf\r\n", 5),
        // 最後の行 (改行なし): 前の行の改行も消す
        ("ab\ncd", (4, 4), "ab", 1),
        ("ab", (1, 1), "", 0),
        // 選んだ行。次の行の頭で終わる選択は、その行を含めない
        ("a\nb\nc\n", (0, 4), "c\n", 0),
        // 文書の末尾の空の行
        ("a\n", (2, 2), "a", 0),
    ] {
        let mut h = H::new(src);
        h.select(&[sel]);
        h.cmd("edit.delete_lines");
        assert_eq!(h.text(), want, "{src:?} {sel:?}");
        assert_eq!(h.sel().primary().head, cur, "{src:?} {sel:?}");
        h.cmd("edit.undo");
        assert_eq!(h.text(), src);
    }
    let mut h = H::new("1\n2\n3\n4\n5");
    h.select(&[(2, 2), (8, 8)]);
    h.cmd("edit.delete_lines");
    assert_eq!(h.text(), "1\n3\n4");
    assert_eq!(h.sel().ranges().len(), 2);
}

#[test]
fn join_lines_puts_one_space() {
    for (src, sel, want) in [
        ("a  \n   b\nc\n", (0, 0), "a b\nc\n"),
        ("a\r\nb\r\nc\r\n", (0, 5), "a b\r\nc\r\n"),
        ("a\nb\nc\n", (0, 6), "a b c\n"),
        // 全角同士と、空の行との間には入れない
        ("日本\n語\n", (0, 0), "日本語\n"),
        ("日本\nabc\n", (0, 0), "日本 abc\n"),
        ("a\n\nb\n", (0, 0), "a\nb\n"),
        ("a\n\n  \nb\n", (0, 7), "a b\n"),
        ("\n  b\n", (0, 0), "b\n"),
        // 次の行がなければ何もしない
        ("a\n", (0, 0), "a\n"),
        ("a", (0, 0), "a"),
    ] {
        let mut h = H::new(src);
        h.select(&[sel]);
        h.cmd("edit.join_lines");
        assert_eq!(h.text(), want, "{src:?} {sel:?}");
    }
}

#[test]
fn sort_lines_leaves_line_ends_in_place() {
    let mut h = H::new("b\r\n日\na\nB");
    h.cmd("edit.select_all");
    h.cmd("edit.sort_lines_ascending");
    assert_eq!(h.text(), "B\r\na\nb\n日");
    h.cmd("edit.sort_lines_descending");
    assert_eq!(h.text(), "日\r\nb\na\nB");
    h.cmd("edit.undo");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "b\r\n日\na\nB");
    // 1行だけなら知らせる
    h.select(&[(0, 0)]);
    h.cmd("edit.sort_lines_ascending");
    assert_eq!(h.text(), "b\r\n日\na\nB");
    assert_eq!(h.notice().unwrap().id, "notice-sort-one-line");
}

#[test]
fn case_changes_only_the_selection() {
    let mut h = H::new("abc ａß xyz");
    h.select(&[(0, 9)]);
    h.cmd("edit.to_uppercase");
    assert_eq!(h.text(), "ABC ＡSS xyz");
    assert_eq!(h.at().1, "ABC ＡSS");
    h.cmd("edit.to_lowercase");
    assert_eq!(h.text(), "abc ａss xyz");
    h.select(&[(0, 0)]);
    h.cmd("edit.to_uppercase");
    assert_eq!(h.notice().unwrap().id, "notice-convert-no-selection");
}

// ---- マウス (B4) ----

#[test]
fn clicks_select_word_then_line() {
    let src = "let 漢字かな = 1;\nnext\n";
    let mut h = H::new(src);
    h.click(4);
    assert_eq!(h.at().1, "");
    h.click(4);
    assert_eq!(h.at().1, "漢字");
    h.click(4);
    assert_eq!(h.at().1, "let 漢字かな = 1;\n");
    h.click(4);
    assert_eq!(h.at().1, "");
    // 間があくか、別の場所なら数え直す
    h.now += Duration::from_millis(600);
    h.click(4);
    assert_eq!(h.at().1, "");
    h.click(0);
    assert_eq!(h.at().1, "");
    // 単語を選んで引くと、単語ごとに広がる。戻っても押した単語は残る
    h.mouse(PointerKind::Press, 0, 0);
    assert_eq!(h.at().1, "let");
    h.mouse(PointerKind::Drag, 5, 0);
    assert_eq!(h.at().1, "let 漢字");
    h.mouse(PointerKind::Drag, 1, 0);
    assert_eq!(h.at().1, "let");
    h.mouse(PointerKind::Release, 1, 0);
    h.now += Duration::from_secs(1);
    let next = src.find("next").unwrap();
    h.click(next);
    h.mouse(PointerKind::Press, next, 0);
    h.mouse(PointerKind::Drag, 17, 0);
    assert_eq!(h.at().1, "= 1;\nnext");
}

#[test]
fn dragging_past_the_edge_keeps_scrolling() {
    let text: String = (1..=30).map(|i| format!("line {i}\n")).collect();
    let mut h = H::new(&text);
    h.mouse(PointerKind::Press, 2, 0);
    // 区画 (5行) の2行下
    let row5 = h.doc().text.line_start(4) + 2;
    let out = h.mouse(PointerKind::Drag, row5, 2);
    let (mut id, mut at) = timer(&out).expect("送り始める");
    assert_eq!(h.at().0, 5);
    // 動かし続けても、タイマーは1つ
    assert!(timer(&h.mouse(PointerKind::Drag, row5, 2)).is_none());
    for want in [7, 9, 11] {
        h.now = at;
        let out = h.send(CoreEvent::Service(ServiceEvent::Timer(id)));
        assert_eq!(h.at().0, want);
        (id, at) = timer(&out).expect("続ける");
    }
    assert_eq!(h.sel().primary().anchor, 2);
    // 桁を保つ
    let head = h.sel().primary().head;
    assert_eq!(head - h.doc().text.line_start(10), 2);
    // 離したら止まる
    h.mouse(PointerKind::Release, head, 0);
    h.now = at;
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(id)));
    assert!(timer(&out).is_none());
    assert_eq!(h.at().0, 11);

    // 文書の端に着いたら止まる
    let end = h.doc().text.len_bytes();
    h.select(&[(end, end)]);
    h.now += Duration::from_secs(1);
    h.mouse(PointerKind::Press, end - 1, 0);
    let out = h.mouse(PointerKind::Drag, end, 9);
    let (id, at) = timer(&out).unwrap();
    h.now = at;
    let out = h.send(CoreEvent::Service(ServiceEvent::Timer(id)));
    assert!(timer(&out).is_none());
}

// ---- 戻る・進む (C1) ----

#[test]
fn back_and_forward_walk_the_jumps() {
    let text: String = (1..=100).map(|i| format!("line {i}\n")).collect();
    let mut h = H::new(&text);
    let line = |n: i64| Value::object([("line", Value::Int(n))]);
    h.cmd("cursor.back");
    assert_eq!(h.notice().unwrap().id, "notice-cursor-no-back");
    h.cmd_args("cursor.goto_line", line(50));
    h.cmd_args("cursor.goto_line", line(80));
    h.cmd("cursor.back");
    assert_eq!(h.at().0, 50);
    h.cmd("cursor.back");
    assert_eq!(h.at().0, 1);
    h.cmd("cursor.forward");
    assert_eq!(h.at().0, 50);
    h.cmd("cursor.forward");
    assert_eq!(h.at().0, 80);
    h.cmd("cursor.forward");
    assert_eq!(h.notice().unwrap().id, "notice-cursor-no-forward");
    // 新しく移ると、進む先は捨てる
    h.cmd("cursor.back");
    h.cmd_args("cursor.goto_line", line(20));
    h.cmd("cursor.forward");
    assert_eq!(h.at().0, 20);
    h.cmd("cursor.back");
    assert_eq!(h.at().0, 50);
}

#[test]
fn repeated_search_keeps_only_the_start() {
    let text: String = (1..=40)
        .map(|i| if i % 10 == 0 { "hit\n" } else { "x\n" })
        .collect();
    let mut h = H::new(&text);
    h.cmd_args("cursor.goto_line", Value::object([("line", Value::Int(3))]));
    h.key(KeyCode::Char('f'), Modifiers::CTRL);
    h.typ("hit");
    assert_eq!(h.at(), (10, "hit".into()));
    h.key(ENTER.0, ENTER.1);
    assert_eq!(h.at().0, 20);
    h.key(KeyCode::Esc, Modifiers::NONE);
    h.key(KeyCode::F(3), Modifiers::NONE);
    assert_eq!(h.at().0, 30);
    h.cmd("cursor.back");
    assert_eq!(h.at().0, 3);
    h.cmd("cursor.forward");
    assert_eq!(h.at().0, 30);
}

#[test]
fn back_returns_to_an_unnamed_document_while_open() {
    let mut h = H::with(Settings::default());
    h.typ("memo");
    h.open("b.txt", "1\n2\n3\n");
    h.cmd_args("cursor.goto_line", Value::object([("line", Value::Int(3))]));
    h.cmd("tab.previous");
    assert_eq!(h.text(), "memo");
    h.cmd_args("cursor.goto_line", Value::object([("line", Value::Int(1))]));
    h.cmd("tab.next");
    h.cmd("cursor.back");
    assert_eq!(h.text(), "memo");
    // 名前のある文書へは、パスで戻る
    h.cmd("cursor.back");
    assert_eq!(h.name(), "b.txt");
    assert_eq!(h.at().0, 1);
}

// ---- 行の指定で開く (C2)、文字数 (E1)、言語 (E3)、知らせと入力欄 (A) ----

#[test]
fn open_with_a_line_moves_after_loading() {
    let mut h = H::with(Settings::default());
    let args = |name: &str, line: i64, column: Option<i64>, background: bool| {
        let mut v = vec![
            ("path", Value::from(path(name).to_string_lossy().as_ref())),
            ("line", Value::Int(line)),
            ("background", Value::Bool(background)),
        ];
        v.extend(column.map(|c| ("column", Value::Int(c))));
        Value::object(v)
    };
    let out = h.cmd_args("file.open", args("a.txt", 2, Some(3), false));
    h.finish(&out, "ab\n日本語\n");
    assert_eq!(h.sel().primary().head, 3 + 6);
    // 後ろのタブで開いたときも、そのタブの位置だけを動かす
    let out = h.cmd_args("file.open", args("b.txt", 3, None, true));
    h.finish(&out, "1\n2\n3\n");
    assert_eq!((h.name().as_str(), h.at().0), ("a.txt", 2));
    h.cmd("tab.next");
    assert_eq!((h.name().as_str(), h.at().0), ("b.txt", 3));
    // もう開いているファイル。範囲の外は最後の行
    h.cmd_args("file.open", args("a.txt", 99, None, false));
    assert_eq!((h.name().as_str(), h.at().0), ("a.txt", 3));
}

#[test]
fn characters_are_counted_for_all_and_selection() {
    let mut h = H::new("a b\u{3000}か\u{3099}\r\n👨‍👩‍👧\n");
    h.select(&[(0, 3)]);
    let out = h.cmd("view.count_characters");
    let j = job(&out, |k| matches!(k, JobKind::CountChars { .. })).unwrap();
    let JobKind::CountChars { text, ranges } = &j.kind else {
        unreachable!()
    };
    let r = evo_core::chars::count_chars(text, ranges, &|| false);
    assert_eq!((r.total.chars, r.total.solid, r.total.lines), (6, 4, 3));
    let s = r.selected.unwrap();
    assert_eq!((s.chars, s.solid, s.lines), (3, 2, 1));
    h.done(&j, JobOutcome::CharCounts(Box::new(r)));
    let m = h.notice().unwrap();
    assert_eq!(m.id, "notice-char-count-selection");
    assert_eq!(m.args.len(), 6);
    // とても長い行も、分けて数えて同じ数になる
    let long = "あe\u{301} ".repeat(60_000);
    let r = evo_core::chars::count_chars(&Text::from_str(&long), &[], &|| false);
    assert_eq!((r.total.chars, r.total.solid), (180_000, 120_000));
}

#[test]
fn language_is_picked_by_hand_and_returns_to_auto() {
    let mut h = H::new("x\n");
    let lang = |h: &H| h.doc().language.map(|l| l.id);
    assert_eq!(lang(&h), None);
    h.cmd("view.set_language");
    let p = h.core.shell().palette.expect("選ぶ枠");
    assert!(p.items.len() > 10);
    h.typ("rust");
    h.key(ENTER.0, ENTER.1);
    assert!(h.core.shell().palette.is_none());
    assert_eq!(lang(&h), Some("rust"));
    h.cmd_args(
        "view.set_language",
        Value::object([("language", Value::from("auto"))]),
    );
    assert_eq!(lang(&h), None);
}

#[test]
fn overlapping_notices_keep_the_heavier_and_the_list() {
    let warn = |id: &str| {
        CoreEvent::Service(ServiceEvent::Notice(evo_ui::Notice::warning(
            evo_ui::Message::new(id),
        )))
    };
    let mut h = H::with(Settings::default());
    h.cmd("view.notices");
    assert_eq!(h.notice().unwrap().id, "notice-no-notices");
    h.typ("x");
    h.send(warn("w1"));
    h.send(warn("w2"));
    let info = evo_ui::Notice::info(evo_ui::Message::new("i1"));
    h.send(CoreEvent::Service(ServiceEvent::Notice(info)));
    // 警告が残り、隠れた数を添える
    let shell = h.core.shell();
    assert_ne!(shell.notice.unwrap().message.id, "i1");
    let more = shell.notice_more.expect("ほか N 件");
    assert_eq!(more.id, "notice-more");
    // 一覧は新しい順。選ぶと、もう一度出す
    h.cmd("view.notices");
    let items = h.core.shell().palette.unwrap().items;
    let ids: Vec<&str> = items.iter().map(|i| i.label.id.as_str()).collect();
    assert_eq!(ids[..3], ["i1", "w2", "w1"]);
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(KeyCode::Down, Modifiers::NONE);
    h.key(ENTER.0, ENTER.1);
    assert_eq!(h.notice().unwrap().id, "w1");
    // 入力の後の知らせは、重なりとみなさない
    h.typ("y");
    h.send(warn("w3"));
    assert_eq!(h.notice().unwrap().id, "w3");
    assert!(h.core.shell().notice_more.is_none());
}

#[test]
fn input_field_replaces_its_selection() {
    let text = "x\n".repeat(200);
    let mut h = H::new(&text);
    h.select(&[(20, 20)]);
    let field = |h: &H| h.core.shell().input.unwrap().fields[0].clone();
    // 11 が入って全体を選んでいる。打つと置き換わる
    h.key(KeyCode::Char('g'), Modifiers::CTRL);
    assert_eq!(field(&h).text, "11");
    assert_eq!(field(&h).selection, Some(0..2));
    h.typ("50");
    assert_eq!(field(&h).text, "50");
    h.key(ENTER.0, ENTER.1);
    assert_eq!(h.at().0, 50);
    // 矢印で解くと、続きを打てる
    h.key(KeyCode::Char('g'), Modifiers::CTRL);
    h.key(KeyCode::Right, Modifiers::NONE);
    assert_eq!(field(&h).selection, None);
    h.typ("1");
    assert_eq!(field(&h).text, "501");
    h.key(KeyCode::Char('a'), Modifiers::CTRL);
    let out = h.key(KeyCode::Char('x'), Modifiers::CTRL);
    assert!(
        out.iter()
            .any(|e| matches!(e, CoreEffect::Ui(Effect::Clipboard(ClipboardRequest::Write(s))) if s == "501")),
        "{out:?}"
    );
    assert_eq!(field(&h).text, "");
    h.key(KeyCode::Esc, Modifiers::NONE);
    // 開く: フォルダで終わる欄は、続きを書けるように選ばない
    h.key(KeyCode::Char('o'), Modifiers::CTRL);
    assert_eq!(field(&h).selection, None);
    assert!(field(&h).text.ends_with(std::path::MAIN_SEPARATOR));
}

//! 矩形選択と折りたたみの試験 (v0.6.14。04 §2.3、§2.4、ADR-0094)。

use std::time::Duration;

use evo_core::settings::Settings;
use evo_core::{CoreEffect, Env};
use evo_ui::{
    ClipboardRequest, Effect, Event, FoldMark, KeyCode, Modifiers, PasteSource, PointerButton,
    PointerEvent, PointerKind, ScrollAmount, Value, ViewId, ViewModel, ViewRequest,
};

mod common;
use common::H;

fn open(name: &str, text: &str) -> H {
    H::opened(Settings::default(), name, text)
}

fn press(h: &mut H, codes: &[KeyCode]) {
    for c in codes {
        h.key(*c, Modifiers::NONE);
    }
}

fn view(h: &H, rows: u32) -> ViewModel {
    h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows,
        },
        &Env {
            layout: &h.layout,
            now: h.now,
        },
    )
}

/// 画面の行 (折りたたみの印と、本文)。
fn shown(h: &H) -> Vec<String> {
    view(h, 10)
        .lines
        .iter()
        .map(|l| {
            let mark = match l.gutter.fold {
                Some(FoldMark::Closed) => "▸",
                Some(FoldMark::Open) => "▾",
                None => "",
            };
            let text: String = l.segments.iter().map(|s| s.text.as_str()).collect();
            format!("{mark}{text}")
        })
        .collect()
}

fn copied(out: &[CoreEffect]) -> Option<String> {
    out.iter().rev().find_map(|e| match e {
        CoreEffect::Ui(Effect::Clipboard(ClipboardRequest::Write(s))) => Some(s.clone()),
        _ => None,
    })
}

fn paste(h: &mut H, s: &str) {
    h.ui(Event::Paste {
        text: s.into(),
        source: PasteSource::Clipboard,
    });
}

fn notice(h: &H) -> String {
    h.notice().map(|m| m.id).unwrap_or_default()
}

use KeyCode::{Down, End, Esc, Home, Left, PageDown, Right, Up};

// ---- 矩形選択 (04 §2.3) ----

#[test]
fn column_selection_grows_and_ends() {
    let mut h = open("a.txt", "abcd\nefgh\nijkl\n");
    h.select(&[(1, 1)]);
    h.cmd("selection.toggle_column");
    assert_eq!(notice(&h), "notice-column-started");
    press(&mut h, &[Right, Right, Down]);
    assert_eq!(h.marked(), "a<bc>d\ne<fg>h\nijkl\n");
    // 左へ戻って、起点の反対側へ
    press(&mut h, &[Left, Left, Left]);
    assert_eq!(h.marked(), "<a>bcd\n<e>fgh\nijkl\n");
    // Shift を付けても同じ
    h.key(Down, Modifiers::SHIFT);
    assert_eq!(h.marked(), "<a>bcd\n<e>fgh\n<i>jkl\n");
    press(&mut h, &[End]);
    assert_eq!(h.marked(), "a<bcd>\ne<fgh>\ni<jkl>\n");
    press(&mut h, &[Up, Up, Home]);
    assert_eq!(h.marked(), "<a>bcd\nefgh\nijkl\n");
    // Esc で終わり、カーソルは1つ
    press(&mut h, &[Esc]);
    assert_eq!(h.marked(), "|abcd\nefgh\nijkl\n");
    press(&mut h, &[Right]);
    assert_eq!(h.marked(), "a|bcd\nefgh\nijkl\n");
    // もう一度押すと、選択を残してモードだけを終える
    h.cmd("selection.toggle_column");
    press(&mut h, &[Down]);
    h.cmd("selection.toggle_column");
    assert_eq!(h.marked(), "a|bcd\ne|fgh\nijkl\n");
    press(&mut h, &[Right]);
    assert_eq!(h.marked(), "ab|cd\nef|gh\nijkl\n");
    // 編集したら、複数カーソルとして残る
    h.cmd("selection.toggle_column");
    press(&mut h, &[Down, Right]);
    h.typ("X");
    let after = h.marked();
    assert_eq!(after, "abcd\nefX|h\nijX|l\n");
    press(&mut h, &[Left]);
    assert_eq!(h.marked(), "abcd\nef|Xh\nij|Xl\n");
}

#[test]
fn column_selection_uses_display_columns() {
    // 「あ」は2桁、タブは4桁の倍数まで
    let src = "abcdef\nあいう\n\tz\nab\nxyzw\n";
    let mut h = open("a.txt", src);
    h.select(&[(2, 2)]);
    h.cmd("selection.toggle_column");
    press(&mut h, &[Right, Right, Down, Down, Down, Down]);
    // 桁 2〜4。タブは左の境目にかかるので入る。「ab」はちょうど届く
    assert_eq!(h.marked(), "ab<cd>ef\nあ<い>う\n<\t>z\nab|\nxy<zw>\n");
    // 桁 3〜4 では、「い」の頭と「ab」には届かない
    let mut h = open("a.txt", src);
    h.select(&[(3, 3)]);
    h.cmd("selection.toggle_column");
    press(&mut h, &[Right, Down, Down, Down, Down]);
    assert_eq!(h.marked(), "abc<d>ef\nあ<い>う\n<\t>z\nab\nxyz<w>\n");
    // 隣り合う四角 (桁 4〜5) は、重ならない
    let mut h = open("a.txt", src);
    h.select(&[(4, 4)]);
    h.cmd("selection.toggle_column");
    press(&mut h, &[Right, Down]);
    assert_eq!(h.marked(), "abcd<e>f\nあい|う\n\tz\nab\nxyzw\n");
    // 右の角は、一番長い行までしか広がらない
    press(&mut h, &[Down, Down, Down]);
    press(&mut h, &[Right; 9]);
    press(&mut h, &[Up, Up, Up, Up]);
    assert_eq!(h.marked(), "abcd<ef>\nあいう\n\tz\nab\nxyzw\n");
}

#[test]
fn column_copy_pastes_as_a_block() {
    let mut h = open("a.txt", "abcd\nx\nefgh\n");
    h.select(&[(1, 1)]);
    h.cmd("selection.toggle_column");
    press(&mut h, &[Right, Right, Down, Down]);
    assert_eq!(h.marked(), "a<bc>d\nx|\ne<fg>h\n");
    let clip = copied(&h.cmd("edit.copy")).expect("コピー");
    assert_eq!(clip, "bc\n\nfg");
    press(&mut h, &[Esc]);
    // 桁をそろえて入れる。届かない行には空白を足し、後ろに文字があれば幅まで埋める
    h.select(&[(4, 4)]);
    paste(&mut h, &clip);
    assert_eq!(h.text(), "abcdbc\nx\nefghfg\n");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "abcd\nx\nefgh\n");
    h.select(&[(3, 3)]);
    paste(&mut h, &clip);
    assert_eq!(h.text(), "abcbcd\nx\nefgfgh\n");
    h.cmd("edit.undo");
    // 行が足りなければ足す
    h.select(&[(9, 9)]);
    paste(&mut h, &clip);
    assert_eq!(h.text(), "abcd\nx\nefbcgh\n\n  fg");
    h.cmd("edit.undo");
    h.select(&[(6, 6)]);
    paste(&mut h, &clip);
    assert_eq!(h.text(), "abcd\nxbc\ne  fgh\n fg");
    h.cmd("edit.undo");
    // ほかからコピーしたものは、今までどおり
    paste(&mut h, "bc\n\nfgx");
    assert_eq!(h.text(), "abcd\nxbc\n\nfgx\nefgh\n");
    h.cmd("edit.undo");
    // 普通のコピーをしたら、矩形の中身は忘れる
    h.select(&[(0, 1)]);
    h.cmd("edit.copy");
    h.select(&[(3, 3)]);
    paste(&mut h, &clip);
    assert_eq!(h.text(), "abcbc\n\nfgd\nx\nefgh\n");
}

#[test]
fn column_cut_and_crlf() {
    let mut h = open("a.txt", "あいx\r\nかきy\r\n");
    h.cmd("selection.toggle_column");
    press(&mut h, &[Right, Down]);
    let clip = copied(&h.cmd("edit.cut")).expect("切り取り");
    assert_eq!(clip, "あ\r\nか");
    assert_eq!(h.text(), "いx\r\nきy\r\n");
    h.cmd("view.cancel");
    h.select(&[(4, 4)]);
    // 端末の貼り付けは LF で届く
    paste(&mut h, "あ\nか");
    assert_eq!(h.text(), "いxあ\r\nきyか\r\n");
}

/// 端末を通る貼り付けは、改行が CR になり、終わりの空白が削られる (Windows Terminal の既定)。
#[test]
fn column_paste_through_the_terminal() {
    let src = "りんご  120円  青森\r\nみかん   80円  愛媛\r\nぶどう  450円  山梨\r\n\r\nかご|\r\n";
    let mut h = open("a.md", &src.replace('|', ""));
    h.select(&[(0, 0)]);
    h.cmd("selection.toggle_column");
    press(&mut h, &[Down, Down, Right, Right, Right, Right, Right]);
    let clip = copied(&h.cmd("edit.copy")).expect("コピー");
    assert_eq!(clip, "りんご  \r\nみかん  \r\nぶどう  ");
    press(&mut h, &[Esc]);
    let at = src.find('|').unwrap();
    h.select(&[(at, at)]);
    h.ui(Event::Paste {
        text: "りんご  \rみかん  \rぶどう".into(),
        source: PasteSource::Bracketed,
    });
    assert!(
        h.text()
            .ends_with("かごりんご  \r\n    みかん  \r\n    ぶどう  "),
        "{}",
        h.text()
    );
}

fn pointer(h: &mut H, kind: PointerKind, pos: usize, col: u32, overflow: i32) -> Vec<CoreEffect> {
    let view = h.core.active_view();
    h.ui(Event::Pointer(PointerEvent {
        kind,
        button: PointerButton::Left,
        mods: Modifiers::ALT,
        view,
        pos,
        overflow,
        col: Some(col),
    }))
}

#[test]
fn alt_drag_selects_a_block() {
    let mut h = open("a.txt", "abcd\nx\nefgh\nijkl\n");
    // 押しただけなら、カーソルを足す
    pointer(&mut h, PointerKind::Press, 1, 1, 0);
    pointer(&mut h, PointerKind::Release, 1, 1, 0);
    assert_eq!(h.marked(), "|a|bcd\nx\nefgh\nijkl\n");
    // 引いたら四角になる。短い行の右の外でも、桁はポインタの所
    pointer(&mut h, PointerKind::Press, 1, 1, 0);
    pointer(&mut h, PointerKind::Drag, 6, 3, 0);
    assert_eq!(h.marked(), "a<bc>d\nx|\nefgh\nijkl\n");
    pointer(&mut h, PointerKind::Drag, 10, 3, 0);
    assert_eq!(h.marked(), "a<bc>d\nx|\ne<fg>h\nijkl\n");
    // 区画の下へ出たら送る
    let out = pointer(&mut h, PointerKind::Drag, 10, 3, 1);
    let (t, at) = common::timer(&out).expect("送り");
    h.now = at.max(h.now + Duration::from_millis(1));
    h.send(evo_core::CoreEvent::Service(
        evo_core::jobs::ServiceEvent::Timer(t),
    ));
    assert_eq!(h.marked(), "a<bc>d\nx|\ne<fg>h\ni<jk>l\n");
    pointer(&mut h, PointerKind::Release, 10, 3, 0);
    press(&mut h, &[Up]);
    assert_eq!(h.marked(), "a<bc>d\nx|\ne<fg>h\nijkl\n");
}

// ---- 折りたたみ (04 §2.4) ----

const CODE: &str = "fn a() {\n    x;\n    if b {\n        y;\n    }\n}\nend\n";

#[test]
fn folding_hides_lines_and_the_cursor_skips_them() {
    let mut h = open("a.rs", CODE);
    assert_eq!(shown(&h)[0], "▾fn a() {");
    // 見出しでない行では、含む一番内側を閉じる
    h.select(&[(30, 30)]);
    h.cmd("view.toggle_fold");
    assert_eq!(
        shown(&h),
        [
            "fn a() {",
            "    x;",
            "▸    if b { ⋯ +1",
            "    }",
            "}",
            "end",
            ""
        ]
    );
    // 中にあったカーソルは、見出しの行の終わりへ
    assert_eq!(h.sel().primary().head, 26);
    press(&mut h, &[Down]);
    assert_eq!(h.sel().primary().head, 43);
    press(&mut h, &[Up]);
    // 右へ動くと範囲の向こうへ、左へ動くと戻る
    press(&mut h, &[End, Right]);
    assert_eq!(h.sel().primary().head, 38);
    press(&mut h, &[Left]);
    assert_eq!(h.sel().primary().head, 26);
    h.cmd("cursor.word_right");
    assert_eq!(h.sel().primary().head, 38);
    h.cmd("select.word_left");
    let p = h.sel().primary();
    assert_eq!((p.anchor, p.head), (38, 26));
    // 外側も閉じて、外側だけ開く
    h.select(&[(0, 0)]);
    h.cmd("view.toggle_fold");
    assert_eq!(shown(&h), ["▸fn a() { ⋯ +4", "}", "end", ""]);
    let s = view(&h, 10).scroll;
    assert_eq!((s.total_lines, s.first_line), (4, 0));
    h.cmd("view.toggle_fold");
    assert_eq!(shown(&h)[2], "▸    if b { ⋯ +1");
    h.cmd("view.unfold_all");
    assert_eq!(shown(&h).len(), 8);
    h.cmd("view.fold_all");
    assert_eq!(shown(&h), ["▸fn a() { ⋯ +4", "}", "end", ""]);
    h.select(&[(47, 47)]);
    h.cmd("view.toggle_fold");
    assert_eq!(notice(&h), "notice-fold-nothing");
}

#[test]
fn moving_or_editing_inside_opens_the_fold() {
    let folded = || {
        let mut h = open("a.rs", CODE);
        h.cmd("view.fold_all");
        assert_eq!(shown(&h).len(), 4);
        h
    };
    // 行番号で移動すると、外側も内側も開く
    let mut h = folded();
    h.cmd_args(
        "cursor.goto_line",
        Value::object([("line", Value::from(4i64))]),
    );
    assert_eq!(shown(&h).len(), 8);
    // 内側の見出しなら、外側だけを開く
    let mut h = folded();
    h.cmd_args(
        "cursor.goto_line",
        Value::object([("line", Value::from(3i64))]),
    );
    assert_eq!(shown(&h).len(), 7);
    // 見出しの行に打っても閉じたまま。改行と、次の行をつなぐ削除では開く
    let mut h = folded();
    press(&mut h, &[End]);
    h.typ("z");
    assert_eq!(shown(&h)[0], "▸fn a() {z ⋯ +4");
    h.cmd("edit.undo");
    assert_eq!(shown(&h).len(), 4);
    press(&mut h, &[End, KeyCode::Delete]);
    assert!(h.text().starts_with("fn a() {    x;"));
    assert_eq!(shown(&h)[0], "▾fn a() {    x;");
    // 取り消すと、中が変わるので開いたまま
    h.cmd("edit.undo");
    assert_eq!(h.text(), CODE);
    // 行の操作は、開いてから行う
    let mut h = folded();
    h.cmd("edit.toggle_comment");
    assert_eq!(shown(&h).len(), 7);
    assert!(h.text().starts_with("// fn a() {\n    x;\n"));
}

#[test]
fn markdown_folds_by_heading() {
    let mut h = open(
        "a.md",
        "# A\ntext\n\n## B\n- x\n  y\n```\n# no\n```\n\n# C\nz\n",
    );
    h.cmd("view.fold_all");
    assert_eq!(shown(&h), ["▸# A ⋯ +8", "", "▸# C ⋯ +1", ""]);
    h.cmd("view.toggle_fold");
    assert_eq!(shown(&h)[..4], ["▾# A", "text", "", "▸## B ⋯ +5"]);
}

#[test]
fn folds_and_scrolling() {
    for wrap in [false, true] {
        let mut src = String::new();
        for i in 0..40 {
            src.push_str(&format!("h{i}\n  a\n  {}\n", "b ".repeat(30)));
        }
        let mut h = H::opened(
            Settings {
                wrap,
                ..Settings::default()
            },
            "a.txt",
            &src,
        );
        h.cmd("view.fold_all");
        press(&mut h, &[PageDown]);
        let vm = view(&h, 10);
        assert_eq!(vm.scroll.total_lines, 41);
        assert_eq!(vm.scroll.first_line, 9, "{wrap}");
        assert_eq!(vm.lines[0].line, 27);
        assert_eq!(vm.lines.len(), 10);
        assert_eq!(h.sel().primary().head, h.doc().text.line_start(27));
        let view_id = h.core.active_view();
        h.ui(Event::Scroll {
            view: view_id,
            amount: ScrollAmount::Lines(-2),
        });
        assert_eq!(view(&h, 10).lines[0].line, 21);
        h.ui(Event::Scroll {
            view: view_id,
            amount: ScrollAmount::ToLine(20),
        });
        assert_eq!(view(&h, 10).lines[0].line, 60);
        // カーソルの行まで戻る
        press(&mut h, &[Down]);
        assert_eq!(h.sel().primary().head, h.doc().text.line_start(30));
        assert_eq!(view(&h, 10).lines[0].line, 30);
        // 下へ動くと、見えている行の数だけ送る
        for _ in 0..12 {
            press(&mut h, &[Down]);
        }
        let vm = view(&h, 10);
        assert_eq!(vm.lines[9].line, 66, "{wrap}");
        // 文書の終わりまで隠れていても、最後の見えている行で止まる
        press(&mut h, &[Up; 3]);
    }
    let mut h = open("a.txt", "a\nb\n  c");
    h.cmd("view.fold_all");
    press(&mut h, &[Down, Down, Down, Right, Right]);
    assert_eq!(h.sel().primary().head, 3);
    assert_eq!(shown(&h), ["a", "▸b ⋯ +1"]);
    h.cmd("cursor.doc_end");
    assert_eq!(shown(&h).len(), 3);
}

#[test]
fn folds_are_kept_per_view_and_skipped_by_columns() {
    let mut h = open("a.txt", "ab\n  x\ncd\nef\n");
    h.cmd("view.fold_all");
    h.cmd("view.split_right");
    assert_eq!(shown(&h).len(), 4);
    h.cmd("view.unfold_all");
    assert_eq!(shown(&h).len(), 5);
    h.cmd("view.focus_next");
    assert_eq!(shown(&h).len(), 4);
    h.cmd("selection.toggle_column");
    press(&mut h, &[Right, Down]);
    assert_eq!(h.marked(), "<a>b\n  x\n<c>d\nef\n");
    assert_eq!(copied(&h.cmd("edit.copy")).as_deref(), Some("a\nc"));
    // 印を押したときは、そのビューのその行
    let id = h.core.active_view();
    h.cmd("view.focus_next");
    h.cmd_args(
        "view.toggle_fold",
        Value::object([
            ("line", Value::from(0i64)),
            ("view", Value::from(id.0 as i64)),
        ]),
    );
    assert_eq!(h.core.active_view(), id);
    assert_eq!(shown(&h).len(), 5);
    assert_ne!(id, ViewId(0));
}

/// でたらめに操作しても、カーソルが隠れた行に残らず、本文と範囲がずれない。
#[test]
fn random_operations_keep_the_cursor_visible() {
    let ops = [
        "view.toggle_fold",
        "view.fold_all",
        "view.unfold_all",
        "selection.toggle_column",
        "cursor.up",
        "cursor.down",
        "cursor.left",
        "cursor.right",
        "cursor.word_right",
        "cursor.word_left",
        "cursor.page_down",
        "cursor.page_up",
        "select.down",
        "select.right",
        "cursor.doc_end",
        "cursor.line_end",
        "cursor.add_below",
        "edit.newline",
        "edit.delete_backward",
        "edit.delete_forward",
        "edit.undo",
        "edit.redo",
        "edit.move_lines_down",
        "edit.duplicate_lines_up",
        "edit.delete_lines",
        "edit.indent",
        "edit.outdent",
        "edit.copy",
        "view.toggle_wrap",
        "view.cancel",
    ];
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rand = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for round in 0..9 {
        let mut src = String::new();
        for _ in 0..30 {
            let indent = "  ".repeat(rand(4));
            src.push_str(&format!(
                "{indent}{}\r\n",
                ["x", "", "あい う", "\ty"][rand(4)]
            ));
        }
        let mut h = open(["a.txt", "a.md", "a.rs"][round % 3], &src);
        for _ in 0..120 {
            let op = ops[rand(ops.len())];
            let out = h.cmd(op);
            if let Some(s) = copied(&out).filter(|_| rand(2) == 0) {
                h.cmd("view.cancel");
                paste(&mut h, &s);
            }
            let vm = view(&h, 10);
            let head = h.sel().primary().head;
            assert!(
                vm.lines
                    .iter()
                    .any(|l| l.range.start <= head && head <= l.range.end),
                "{op}: {head} が画面にない\n{}",
                h.marked()
            );
            assert!(vm.scroll.first_line < vm.scroll.total_lines);
        }
    }
}

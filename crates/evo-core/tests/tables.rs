//! CSV と TSV の表の表示の試験 (v0.6.15。04 §2.5、ADR-0095)。

use evo_core::jobs::{JobKind, JobOutcome, ServiceEvent};
use evo_core::settings::Settings;
use evo_core::{CoreEffect, CoreEvent, Env};
use evo_ui::{
    ClipboardRequest, Effect, Event, KeyCode, Modifiers, PasteSource, Value, ViewRequest,
};

use proptest::prelude::*;

mod common;
use common::H;

const NO: Modifiers = Modifiers::NONE;

fn open(name: &str, text: &str) -> H {
    H::opened(Settings::default(), name, text)
}

/// 画面の行の本文。
fn shown(h: &H) -> Vec<String> {
    let view = h.core.view(
        &ViewRequest {
            view: h.core.active_view(),
            rows: 10,
        },
        &Env {
            layout: &h.layout,
            now: h.now,
        },
    );
    view.lines
        .iter()
        .map(|l| l.segments.iter().map(|s| s.text.as_str()).collect())
        .collect()
}

/// `|` の所にカーソルを置く。
fn put(h: &mut H, marked: &str) {
    let at = marked.find('|').unwrap();
    assert_eq!(h.text(), marked.replacen('|', "", 1));
    h.select(&[(at, at)]);
}

fn undo_all(h: &mut H) {
    for _ in 0..20 {
        h.cmd("edit.undo");
    }
}

fn paste(h: &mut H, s: &str) {
    h.ui(Event::Paste {
        text: s.to_owned(),
        source: PasteSource::Clipboard,
    });
}

#[test]
fn table_starts_by_name_and_is_toggled() {
    assert_eq!(
        shown(&open("a.csv", "あ,b\nc,d\n"))[..2],
        ["あ │b", "c  │d"]
    );
    assert_eq!(shown(&open("a.TSV", "a,b\tc\nd\te\n"))[1], "d   │e");
    // ほかの拡張子は、切り替えるまで普通に見せる
    let mut h = open("a.txt", "a;b,\ncc;d\n");
    assert_eq!(shown(&h)[0], "a;b,");
    h.cmd("view.toggle_table");
    assert_eq!(h.notice().unwrap().id, "notice-table-on");
    assert_eq!(shown(&h)[0], "a  │b,");
    h.cmd("view.toggle_table");
    assert_eq!(shown(&h)[0], "a;b,");
    // 区切りを決めて表にする
    let arg = Value::object([("delimiter", Value::from(","))]);
    h.cmd_args("view.toggle_table", arg);
    assert_eq!(shown(&h)[0], "a;b  │");
    let arg = Value::object([("delimiter", Value::from("、"))]);
    h.cmd_args("view.toggle_table", arg);
    assert_eq!(h.notice().unwrap().id, "notice-table-bad-delimiter");
    // 区切りがない文章は表にしない
    let mut h = open("b.txt", "ただの文章\n");
    h.cmd("view.toggle_table");
    assert_eq!(h.notice().unwrap().id, "notice-table-no-delimiter");
    // 設定で切る
    let s = Settings {
        table_auto: false,
        ..Settings::default()
    };
    assert_eq!(shown(&H::opened(s, "a.csv", "あ,b\n"))[0], "あ,b");
    // 空の CSV は、打ち始めるまで普通の文書
    let mut h = open("c.csv", "");
    h.typ("a,b");
    assert_eq!(h.text(), "a,b");
}

#[test]
fn cells_are_walked_and_picked() {
    let src = "a,\"b\"\"\"\n\nc,d";
    let mut h = open("a.csv", src);
    h.key(KeyCode::Tab, NO);
    assert_eq!(h.marked(), "a,\"<b\"\">\"\n\nc,d");
    // 空の行は飛ばす
    h.key(KeyCode::Tab, NO);
    assert_eq!(h.marked(), "a,\"b\"\"\"\n\n<c>,d");
    h.key(KeyCode::Tab, NO);
    let last = h.marked();
    assert_eq!(last, "a,\"b\"\"\"\n\nc,<d>");
    // 端では動かない。本文も変えない
    h.key(KeyCode::Tab, NO);
    h.key(KeyCode::Enter, NO);
    assert_eq!(h.marked(), last);
    for _ in 0..9 {
        h.key(KeyCode::Tab, Modifiers::SHIFT);
    }
    assert_eq!(h.marked(), "<a>,\"b\"\"\"\n\nc,d");
    assert_eq!(h.text(), src);
    assert!(!h.modified());
}

#[test]
fn separators_and_quotes_become_part_of_the_value() {
    let mut h = open("a.csv", "a,b\r\nc,d\r\n");
    put(&mut h, "a,b|\r\nc,d\r\n");
    h.typ(",\"x");
    assert_eq!(h.marked(), "a,\"b,\"\"x|\"\r\nc,d\r\n");
    // 消すのも値として。囲みと行の境目は残す
    for _ in 0..9 {
        h.key(KeyCode::Backspace, NO);
    }
    assert_eq!(h.marked(), "a,\"|\"\r\nc,d\r\n");
    h.key(KeyCode::Delete, NO);
    assert_eq!(h.marked(), "a,\"|\"\r\nc,d\r\n");
    undo_all(&mut h);
    assert_eq!(h.text(), "a,b\r\nc,d\r\n");
    assert!(!h.modified());
    // 囲みのない行の境目と区切りも消さない
    put(&mut h, "a,b\r\n|c,d\r\n");
    h.key(KeyCode::Backspace, NO);
    put(&mut h, "a,|b\r\nc,d\r\n");
    h.key(KeyCode::Backspace, NO);
    put(&mut h, "a,b|\r\nc,d\r\n");
    h.key(KeyCode::Delete, NO);
    assert!(!h.modified());
    // 選んで消せば、本文のまま消える
    h.select(&[(1, 5)]);
    h.key(KeyCode::Delete, NO);
    assert_eq!(h.text(), "ac,d\r\n");
}

#[test]
fn rows_and_values_are_pasted() {
    // 行の頭なら行として
    let mut h = open("a.csv", "a,b\r\nc,d\r\n");
    put(&mut h, "a,b\r\n|c,d\r\n");
    paste(&mut h, "1,2\n");
    assert_eq!(h.marked(), "a,b\r\n1,2\r\n|c,d\r\n");
    // セルの途中なら値として
    put(&mut h, "a,b|\r\n1,2\r\nc,d\r\n");
    paste(&mut h, "x\ny");
    assert_eq!(h.text(), "a,\"bx\r\ny\"\r\n1,2\r\nc,d\r\n");
    // コピーは値で (`""` を `"` に戻す)
    let mut h = open("a.csv", "\"a\"\"b\",c\n");
    h.select(&[(1, 5)]);
    let out = h.cmd("edit.copy");
    let copied = out.iter().find_map(|e| match e {
        CoreEffect::Ui(Effect::Clipboard(ClipboardRequest::Write(s))) => Some(s.clone()),
        _ => None,
    });
    assert_eq!(copied.as_deref(), Some("a\"b"));
}

#[test]
fn rows_are_added_and_irregular_rows_are_found() {
    let mut h = open("a.csv", "a,b,c\r\n\"1\r\n2\",x,y\r\nz");
    put(&mut h, "a,b,c\r\n\"1|\r\n2\",x,y\r\nz");
    h.cmd("table.insert_row");
    assert_eq!(h.marked(), "a,b,c\r\n\"1\r\n2\",x,y\r\n|,,\r\nz");
    h.key(KeyCode::F(7), NO);
    assert_eq!(h.notice().unwrap().id, "notice-table-irregular");
    assert_eq!(h.marked(), "a,b,c\r\n\"1\r\n2\",x,y\r\n,,\r\n|z");
    // 1つしかなければ、そこに残る
    h.key(KeyCode::F(7), Modifiers::SHIFT);
    assert_eq!(h.marked(), "a,b,c\r\n\"1\r\n2\",x,y\r\n,,\r\n|z");
    // 最後の行の下に足す
    h.cmd("table.insert_row");
    assert_eq!(h.marked(), "a,b,c\r\n\"1\r\n2\",x,y\r\n,,\r\nz\r\n|,,");
    // 表でなければ知らせるだけ
    h.cmd("view.toggle_table");
    h.cmd("table.insert_row");
    assert_eq!(h.notice().unwrap().id, "notice-table-needed");
}

/// 大きな文書は、頭の分の幅で先に見せ、裏で全体を求める。
#[test]
fn large_tables_are_measured_in_the_background() {
    let body = "123,あいう\n".repeat(60_000);
    let src = format!("a,b\n{body}1234567,長い行\n");
    let mut h = H::with(Settings::default());
    h.ui(Event::Resize {
        pane: None,
        rows: 10,
        width: 40,
    });
    let path = common::path("big.csv");
    let arg = Value::object([("path", Value::from(path.to_string_lossy().as_ref()))]);
    let out = h.cmd_args("file.open", arg);
    let load = common::job_of(&out, |k| matches!(k, JobKind::Load(_))).unwrap();
    let mut out = h.done(&load, common::loaded(&src));
    let start = shown(&h);
    assert_eq!(start[1], "123 │あいう");
    // 打っても、前の幅のまますぐ見える
    h.select(&[(0, 0)]);
    let run = |h: &mut H, out: &[CoreEffect]| {
        let mut out = out.to_vec();
        if let Some((id, at)) = common::timer(&out) {
            h.now = at;
            out.extend(h.send(CoreEvent::Service(ServiceEvent::Timer(id))));
        }
        let of = |k: &JobKind| matches!(k, JobKind::Table { .. });
        let j = common::job_of(&out, of).expect("表のジョブ");
        let JobKind::Table {
            text,
            table,
            opts,
            measure,
        } = &j.kind
        else {
            unreachable!()
        };
        let t = evo_text::table::build(text, table, opts, measure, &|| false).unwrap();
        h.done(&j, JobOutcome::Table(Box::new(t)));
    };
    run(&mut h, &out);
    assert_eq!(shown(&h)[1], "123     │あいう");
    h.key(KeyCode::Delete, NO);
    out = h.key(KeyCode::Char('x'), NO);
    assert_eq!(shown(&h)[0], "x       │b");
    run(&mut h, &out);
    assert_eq!(shown(&h)[0], "x       │b");
}

/// 文書のセルの値 (空の行は除く)。
fn values(s: &str) -> Vec<Vec<String>> {
    let text = evo_text::Text::from_str(s);
    let grid = evo_text::table::split(&text, b',', &|| false).unwrap();
    let mut out = Vec::new();
    let mut at = 0;
    while at <= s.len() {
        let rec = grid.record(&text, at);
        let cell = |c: &evo_text::table::Cell| {
            let v = text.slice_to_string(c.inner.clone());
            if c.quoted { v.replace("\"\"", "\"") } else { v }
        };
        let row: Vec<String> = rec.cells.iter().map(cell).collect();
        if row != [""] {
            out.push(row);
        }
        if rec.end >= s.len() {
            break;
        }
        at = rec.next;
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// 何を打っても、入れたセルの値だけが変わり、列も行もずれない。戻せば元のバイト列になる。
    /// (閉じない `"` で始まるセルがある文書は、後ろに `"` が増えると読み方が変わるので除く)
    #[test]
    fn typing_changes_only_one_value(
        src in "(\"([a,\n]|\"\"){0,4}\"|([aあ][aあ\"]{0,3})?)(,(\"([a,\r\n]|\"\"){0,4}\"|aあ|)){1,3}(\r\n(b|\"b\"),\"x\r\n\",[a ]){0,2}",
        at in any::<prop::sample::Index>(),
        keys in prop::collection::vec(prop::sample::select(vec![",", "\"", "a", "あ", "\u{8}", "\u{7f}"]), 1..8),
    ) {
        let mut h = open("a.csv", &src);
        let mut p = at.index(src.len() + 1);
        while !src.is_char_boundary(p) {
            p -= 1;
        }
        h.select(&[(p, p)]);
        let before = values(&src);
        for k in keys {
            match k {
                "\u{8}" => h.key(KeyCode::Backspace, NO),
                "\u{7f}" => h.key(KeyCode::Delete, NO),
                k => h.key(KeyCode::Char(k.chars().next().unwrap()), NO),
            };
        }
        let after = values(&h.text());
        let shape = |v: &[Vec<String>]| v.iter().map(Vec::len).collect::<Vec<_>>();
        prop_assert_eq!(shape(&before), shape(&after), "{:?} → {:?}", src, h.text());
        let changed = before.iter().flatten().zip(after.iter().flatten()).filter(|(a, b)| a != b);
        prop_assert!(changed.count() <= 1, "{:?} → {:?}", src, h.text());
        undo_all(&mut h);
        prop_assert_eq!(h.text(), src);
    }
}

/// 列の追加と削除 (04 §2.5、ADR-0103)。`|` はカーソル、`[` と `]` は選択。
#[test]
fn columns_are_added_and_deleted() {
    let run = |marked: &str, cmd: &str| {
        let raw: String = marked.chars().filter(|c| !"|[]".contains(*c)).collect();
        let mut h = open("a.csv", &raw);
        match (marked.find('['), marked.find(']')) {
            (Some(a), Some(b)) => h.select(&[(a, b - 1)]),
            _ => {
                let at = marked.find('|').unwrap();
                h.select(&[(at, at)]);
            }
        }
        h.cmd(cmd);
        let mut s = h.text();
        let v = h.core.view_state(h.core.active_view()).unwrap();
        s.insert(v.selection.primary().head, '|');
        h.cmd("edit.undo");
        assert_eq!(h.text(), raw, "undo 1回で戻る");
        s
    };
    let right = "table.insert_column_right";
    let left = "table.insert_column_left";
    let del = "table.delete_column";
    assert_eq!(run("a,b|\nc,d\n", right), "a,b,|\nc,d,\n");
    assert_eq!(run("a,b\n|c,d\n", right), "a,,b\nc,|,d\n");
    assert_eq!(run("a,b\nc,|d\n", left), "a,,b\nc,|,d\n");
    assert_eq!(run("a,b\n|c,d\n", left), ",a,b\n|,c,d\n");
    // 囲みの中の改行と区切り、空の行、列の足りない行、終わりの改行がないもの
    assert_eq!(
        run("a,b|,c\r\n\"x\n,\",\"y,\",z\r\n\r\nq\r\n1,2", right),
        "a,b,|,c\r\n\"x\n,\",\"y,\",,z\r\n\r\nq\r\n1,2,"
    );
    assert_eq!(run("a,|b,c\n1,2,3\n", del), "a,|c\n1,3\n");
    assert_eq!(run("|a,b\n1,2\n", del), "|b\n2\n");
    assert_eq!(run("a,b\n1,|2\n", del), "a\n1|\n");
    assert_eq!(run("a,b,c\n1,\"2\n\"|,3\nx\n", del), "a,c\n1,|3\nx\n");
    // 空の行にならないように、囲みを残す
    assert_eq!(run("a,|b\n,2\n", del), "a|\n\"\"\n");
    assert_eq!(run("|a,b\n1\n", del), "|b\n\"\"\n");
    // 1つの行の中で2つ以上の列を選んだとき
    assert_eq!(run("a,[b,c],d\n1,2,3,4\n5,6\n", del), "a,|d\n1,4\n5\n");
    // 列をすべて消すことはできない
    assert_eq!(run("[a,b]\n1,2\n", del), "a,b|\n1,2\n");
}

#[test]
fn column_commands_tell_what_was_left() {
    let mut h = open("a.csv", "a,b,c\n1\n\n2,3\n");
    h.select(&[(4, 4)]);
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('+'), Modifiers::SHIFT);
    assert_eq!(h.text(), "a,b,c,\n1\n\n2,3\n");
    let n = h.notice().unwrap();
    assert_eq!(n.id, "notice-table-column-added-short");
    h.key(KeyCode::Char('k'), Modifiers::CTRL);
    h.key(KeyCode::Char('-'), NO);
    assert_eq!(h.text(), "a,b,c\n1\n\n2,3\n");
    assert_eq!(h.notice().unwrap().id, "notice-table-column-deleted-short");
    // 表でなければ使えない
    h.cmd("view.toggle_table");
    h.cmd("table.delete_column");
    assert_eq!(h.notice().unwrap().id, "notice-table-needed");
}

proptest! {
    /// 足した列を消すと元に戻り、足す前と後で、ほかのセルの値は変わらない。
    #[test]
    fn an_added_column_can_be_deleted(s in "[a,\"\n]{1,40}", at in 0usize..40) {
        let mut h = open("a.csv", &s);
        let at = at.min(s.len());
        h.select(&[(at, at)]);
        let before = h.text();
        h.cmd("table.insert_column_right");
        if h.text() != before {
            let v = h.core.view_state(h.core.active_view()).unwrap();
            let line_blank = before[..at].ends_with('\n') || at == 0;
            // 空の行では、カーソルが列に残らない
            if !(line_blank && (at == s.len() || before[at..].starts_with('\n'))) {
                prop_assert!(v.selection.primary().head > 0);
                h.cmd("table.delete_column");
                prop_assert_eq!(h.text(), before);
            }
        }
    }
}

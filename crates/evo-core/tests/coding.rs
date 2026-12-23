//! コードを書く基本の試験 (v0.6.14。ADR-0094)。サービスの結果は試験が手で返す。

use evo_core::settings::Settings;
use evo_ui::{Event, KeyCode, Modifiers, PasteSource};

mod common;
use common::H;

fn rust(text: &str) -> H {
    H::opened(Settings::default(), "a.rs", text)
}

fn press(h: &mut H, code: KeyCode) {
    h.key(code, Modifiers::NONE);
}

// ---- 括弧と引用符の自動閉じ (04 §2.1.3) ----

#[test]
fn brackets_and_quotes_close_themselves() {
    // (ファイル名、本文、カーソル、打つ文字、結果)
    for (name, src, at, typed, want) in [
        ("a.rs", "\n", 0, "(", "(|)\n"),
        ("a.rs", "\n", 0, "([{\"", "([{\"|\"}])\n"),
        // 自動で入れた閉じる側は、同じ文字で通り過ぎる
        ("a.rs", "\n", 0, "f(a)", "f(a)|\n"),
        ("a.rs", "\n", 0, "\"a\";", "\"a\";|\n"),
        // 右に文字があるときは入れない
        ("a.rs", "ab\n", 1, "(", "a(|b\n"),
        ("a.rs", "a;\n", 1, "(", "a(|);\n"),
        // もともとある閉じる側は通り過ぎない
        ("a.rs", "f()\n", 2, ")", "f()|)\n"),
        // 名前の後ろの引用符と、逆スラッシュの後ろは1つだけ
        ("a.py", "don\n", 3, "'", "don'|\n"),
        ("a.py", "\\\n", 1, "'", "\\'|\n"),
        // 言語ごとの違い
        ("a.rs", "\n", 0, "'", "'|\n"),
        ("a.md", "\n", 0, "'\"", "'\"|\n"),
        ("a.md", "\n", 0, "`", "`|`\n"),
        ("a.py", "\n", 0, "`", "`|\n"),
        ("a.js", "\n", 0, "`", "`|`\n"),
        // 言語のない文書では働かない
        ("a.txt", "\n", 0, "(", "(|\n"),
    ] {
        let mut h = H::opened(Settings::default(), name, src);
        h.select(&[(at, at)]);
        h.typ(typed);
        assert_eq!(h.marked(), want, "{name} {src:?} {typed:?}");
    }
    let mut h = H::opened(
        Settings {
            auto_close: false,
            ..Settings::default()
        },
        "a.rs",
        "\n",
    );
    h.typ("(");
    assert_eq!(h.marked(), "(|\n");
}

#[test]
fn auto_closed_pairs_are_deleted_and_opened_together() {
    let mut h = rust("\n");
    h.typ("(");
    press(&mut h, KeyCode::Backspace);
    assert_eq!(h.marked(), "|\n");
    // 自分で入れた組は、開く側だけを消す
    let mut h = rust("()\n");
    h.select(&[(1, 1)]);
    press(&mut h, KeyCode::Backspace);
    assert_eq!(h.marked(), "|)\n");
    // 行を離れたら忘れる
    let mut h = rust("\n\n");
    h.typ("(");
    press(&mut h, KeyCode::Down);
    press(&mut h, KeyCode::Up);
    h.select(&[(1, 1)]);
    h.typ(")");
    assert_eq!(h.marked(), "()|)\n\n");
    // Enter は間の行を深くし、閉じる側を次の行へ送る
    let mut h = rust("    f\n    x\n");
    h.select(&[(5, 5)]);
    h.typ("{");
    press(&mut h, KeyCode::Enter);
    assert_eq!(h.marked(), "    f{\n        |\n    }\n    x\n");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "    f{}\n    x\n");
}

#[test]
fn auto_close_surrounds_and_works_for_each_cursor() {
    let mut h = rust("ab cd\n");
    h.select(&[(0, 2), (5, 3)]);
    h.typ("(");
    assert_eq!(h.marked(), "(<ab>) (<cd>)\n");
    let two = h.sel().ranges()[1];
    assert!(two.head < two.anchor, "選択の向きを保つ");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "ab cd\n");
    let mut h = rust("a\nb\n");
    h.select(&[(1, 1), (3, 3)]);
    h.typ("(x)");
    assert_eq!(h.marked(), "a(x)|\nb(x)|\n");
    press(&mut h, KeyCode::Backspace);
    h.typ("[");
    press(&mut h, KeyCode::Backspace);
    assert_eq!(h.marked(), "a(x|\nb(x|\n");
    // 貼り付けでは働かない
    let mut h = rust("\n");
    h.ui(Event::Paste {
        text: "(".into(),
        source: PasteSource::Clipboard,
    });
    assert_eq!(h.marked(), "(|\n");
}

//! Core の編集の性質試験 (v0.5。04 §2.2)。
//!
//! 任意の本文、任意の選択の列、任意の編集で、次が成り立つことを確かめる。
//! - 編集の後の選択の範囲は重ならず、並んでいて、本文の中の文字の境目にある。主選択は列の中にある。
//! - undo すると、元の本文と選択に戻る。redo すると、編集の後の本文と選択に戻る。

use std::time::Duration;

use evo_text::{Range, Selection};
use evo_ui::{CommandRequest, Event, Invoker, PasteSource, Value};
use proptest::prelude::*;

mod common;
use common::H;

/// 本文を貼り付けた Core。入力のまとまりが続かないよう、毎回時刻を進める。
fn pasted(text: &str) -> H {
    let mut h = H::new();
    h.step = Duration::from_secs(5);
    if !text.is_empty() {
        h.ui(Event::Paste {
            text: text.to_string(),
            source: PasteSource::Bracketed,
        });
    }
    h
}

#[derive(Debug, Clone)]
enum Op {
    Type(String),
    Newline,
    Backspace,
    Delete,
    WordBackspace,
    Paste(String),
    Indent,
    Outdent,
    Comment,
    DuplicateDown,
    DuplicateUp,
    MoveUp,
    MoveDown,
    ToFullwidth,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        "[a-zあ ]{1,3}".prop_map(Op::Type),
        Just(Op::Newline),
        Just(Op::Backspace),
        Just(Op::Delete),
        Just(Op::WordBackspace),
        "[a-z\n]{0,6}".prop_map(Op::Paste),
        Just(Op::Indent),
        Just(Op::Outdent),
        Just(Op::Comment),
        Just(Op::DuplicateDown),
        Just(Op::DuplicateUp),
        Just(Op::MoveUp),
        Just(Op::MoveDown),
        Just(Op::ToFullwidth),
    ]
}

fn apply(h: &mut H, op: &Op) {
    match op {
        Op::Type(s) => h.ui(Event::Command(
            CommandRequest::user("edit.insert_text", Invoker::Palette)
                .with_args(Value::object([("text", Value::from(s.as_str()))])),
        )),
        Op::Newline => h.cmd("edit.newline"),
        Op::Backspace => h.cmd("edit.delete_backward"),
        Op::Delete => h.cmd("edit.delete_forward"),
        Op::WordBackspace => h.cmd("edit.delete_word_backward"),
        Op::Paste(s) => h.ui(Event::Paste {
            text: s.clone(),
            source: PasteSource::Clipboard,
        }),
        Op::Indent => h.cmd("edit.indent"),
        Op::Outdent => h.cmd("edit.outdent"),
        Op::Comment => h.cmd("edit.toggle_comment"),
        Op::DuplicateDown => h.cmd("edit.duplicate_lines_down"),
        Op::DuplicateUp => h.cmd("edit.duplicate_lines_up"),
        Op::MoveUp => h.cmd("edit.move_lines_up"),
        Op::MoveDown => h.cmd("edit.move_lines_down"),
        Op::ToFullwidth => h.cmd("edit.to_fullwidth"),
    };
}

fn check_selection(h: &H) -> Result<(), TestCaseError> {
    let sel = h.sel().clone();
    let doc = h.core.document(h.core.main_document()).unwrap();
    let len = doc.text.len_bytes();
    prop_assert!(sel.primary_index() < sel.ranges().len());
    for r in sel.ranges() {
        prop_assert!(
            r.anchor <= len && r.head <= len,
            "範囲が本文の外 {r:?} {len}"
        );
        prop_assert!(doc.text.is_char_boundary(r.anchor) && doc.text.is_char_boundary(r.head));
    }
    for w in sel.ranges().windows(2) {
        prop_assert!(
            w[0].end() <= w[1].start(),
            "範囲が重なる {:?}",
            sel.ranges()
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 512,
        // 失敗の記録をリポジトリの中に書かない (ADR-0042)
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn edits_keep_selection_valid_and_undo_restores(
        text in "([a-z ]{0,6}\n){0,5}[a-z あい]{0,6}",
        points in prop::collection::vec((0usize..60, 0usize..4), 1..6),
        primary in 0usize..6,
        op in op(),
    ) {
        let mut h = pasted(&text);
        // Settings の既定は Windows で CRLF のことがあるので、貼った後の本文を元にする
        let original = h.text();
        let ranges: Vec<Range> = points
            .iter()
            .map(|&(a, w)| Range::new(a, a + w))
            .collect();
        h.core.set_selection_for_test(Selection::new(ranges, primary));
        let before_sel = h.sel().clone();
        check_selection(&h)?;
        apply(&mut h, &op);
        check_selection(&h)?;
        let after_text = h.text();
        let after_sel = h.sel().clone();
        if after_text != original {
            h.cmd("edit.undo");
            prop_assert_eq!(h.text(), original.clone(), "undo で本文が戻らない ({:?})", op);
            prop_assert_eq!(h.sel().clone(), before_sel, "undo で選択が戻らない ({:?})", op);
            h.cmd("edit.redo");
            prop_assert_eq!(h.text(), after_text, "redo で本文が戻らない ({:?})", op);
            prop_assert_eq!(h.sel().clone(), after_sel, "redo で選択が戻らない ({:?})", op);
        }
    }
}

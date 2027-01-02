//! コードを書く基本の試験 (v0.6.14。ADR-0094)。サービスの結果は試験が手で返す。

use std::ops::Range;
use std::time::Duration;

use evo_core::encoding::TextEncoding;
use evo_core::jobs::{
    DocId, FileHits, Hit, JobKind, JobOutcome, JobRequest, LspAnswer, LspCodeAction, LspEvent,
    LspFileEdit, LspLocation, LspQuery, LspRequest, LspServerState, LspSignature, LspTextEdit,
    NameHits, NameSearch, Saved, ServiceEffect, ServiceEvent, Symbol, SymbolKind, SyntaxRequest,
    WorkspaceSymbol,
};
use evo_core::settings::Settings;
use evo_core::{CoreEffect, CoreEvent};
use evo_ui::{
    Event, KeyCode, Modifiers, PasteSource, PointerButton, PointerEvent, PointerKind,
    SignatureModel,
};

mod common;
use common::{H, job_of, path, timer};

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

// ---- 言語サーバー (04 §11.3.1) ----

/// 言語サーバーの動いている文書を1つ開く。
fn served(settings: Settings, name: &str, text: &str) -> (H, DocId) {
    served_as(settings, name, common::loaded(text))
}

fn served_as(settings: Settings, name: &str, loaded: JobOutcome) -> (H, DocId) {
    let mut h = H::with(settings);
    h.core.set_trust_list(vec![path("")]);
    let arg = evo_ui::Value::object([(
        "path",
        evo_ui::Value::from(path(name).to_string_lossy().as_ref()),
    )]);
    let out = h.cmd_args("file.open", arg);
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("読み込み");
    h.done(&load, loaded);
    let doc = h.core.main_document();
    lsp(
        &mut h,
        LspEvent::Triggers {
            docs: vec![doc],
            chars: vec!['.'],
            signature: vec!['(', ','],
        },
    );
    lsp(
        &mut h,
        LspEvent::State {
            docs: vec![doc],
            state: LspServerState::Running,
        },
    );
    (h, doc)
}

fn lsp(h: &mut H, e: LspEvent) -> Vec<CoreEffect> {
    h.send(CoreEvent::Service(ServiceEvent::Lsp(e)))
}

fn answer(h: &mut H, id: u64, answer: LspAnswer) -> Vec<CoreEffect> {
    lsp(h, LspEvent::Answer { id, answer })
}

fn requests(out: &[CoreEffect]) -> Vec<LspRequest> {
    out.iter()
        .filter_map(|e| match e {
            CoreEffect::Service(ServiceEffect::Lsp(r)) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

/// 最後に送った問い合わせ。
fn query(out: &[CoreEffect]) -> Option<(u64, LspQuery)> {
    requests(out).into_iter().rev().find_map(|r| match r {
        LspRequest::Query { id, kind, .. } => Some((id, kind)),
        _ => None,
    })
}

fn notice(h: &H) -> String {
    h.notice().map_or_default(|m| m.id)
}

fn save_job(out: &[CoreEffect]) -> Option<String> {
    job_of(out, |k| matches!(k, JobKind::Save(_))).map(|j| match j.kind {
        JobKind::Save(r) => r.text.to_string_lossless(),
        _ => unreachable!(),
    })
}

#[test]
fn format_applies_only_the_changes_in_one_undo() {
    let src = "fn a() {\r\nx;\r\n}\r\nfn b() {}\r\n";
    let (mut h, doc) = served(Settings::default(), "a.rs", src);
    h.select(&[(10, 10), (17, 17)]);
    let v0 = h.doc().version;
    let out = h.cmd("lsp.format");
    let (id, kind) = query(&out).expect("整形を求める");
    assert_eq!(
        kind,
        LspQuery::Format {
            range: None,
            width: 4,
            spaces: false
        }
    );
    // 言語サーバーは文書全体を LF で返してもよい
    let len = src.len();
    let new = "fn a() {\n    x;\n}\nfn b() {}\n";
    answer(&mut h, id, LspAnswer::Format(vec![(0..len, new.into())]));
    assert_eq!(h.text(), new.replace('\n', "\r\n"));
    assert_eq!(notice(&h), "notice-formatted");
    // カーソルは同じ文字のところに残る
    let heads: Vec<usize> = h.sel().ranges().iter().map(|r| r.head).collect();
    assert_eq!(heads, [14, 21]);
    h.cmd("edit.undo");
    assert_eq!(h.text(), src);
    // 変える所がない
    let (id, _) = query(&h.cmd("lsp.format")).unwrap();
    answer(&mut h, id, LspAnswer::Format(vec![(0..len, src.into())]));
    assert_eq!(notice(&h), "notice-format-nothing");
    // 待つ間に本文が変わったら捨てる
    let (id, _) = query(&h.cmd("lsp.format")).unwrap();
    h.typ("z");
    let now = h.text();
    answer(&mut h, id, LspAnswer::Format(vec![(0..1, "Q".into())]));
    assert_eq!(h.text(), now);
    assert_eq!(notice(&h), "notice-lsp-stale");
    assert!(h.core.document(doc).unwrap().version > v0);
    // 選んだ範囲
    h.select(&[(0, 4)]);
    let (_, kind) = query(&h.cmd("lsp.format_selection")).unwrap();
    std::assert_matches!(kind, LspQuery::Format { range: Some(r), .. } if r == (0..4));
}

fn saving() -> (H, DocId) {
    served(
        Settings {
            format_on_save: true,
            trim_trailing_whitespace: true,
            ..Settings::default()
        },
        "a.rs",
        "a;  \n",
    )
}

#[test]
fn format_keeps_the_encoding_and_line_endings() {
    let mut loaded = common::loaded("// 表示\r\na;\r\n");
    let JobOutcome::Loaded(l) = &mut loaded else {
        unreachable!()
    };
    l.encoding = TextEncoding::Legacy(encoding_rs::SHIFT_JIS);
    let (mut h, _) = served_as(Settings::default(), "a.rs", loaded);
    let (id, _) = query(&h.cmd("lsp.format")).unwrap();
    let all = 0..h.text().len();
    answer(
        &mut h,
        id,
        LspAnswer::Format(vec![(all, "// 表示\n    a;\n".into())]),
    );
    let out = h.cmd("file.save");
    let save = job_of(&out, |k| matches!(k, JobKind::Save(_))).expect("保存");
    let JobKind::Save(r) = save.kind else {
        unreachable!()
    };
    assert_eq!(r.text.to_string_lossless(), "// 表示\r\n    a;\r\n");
    assert_eq!(r.encoding, TextEncoding::Legacy(encoding_rs::SHIFT_JIS));
}

#[test]
fn format_on_save_waits_then_saves() {
    let (mut h, _) = saving();
    h.typ("b");
    let out = h.cmd("file.save");
    assert!(save_job(&out).is_none(), "答えを待つ");
    let (id, _) = query(&out).expect("整形を求める");
    // もう一度押しても、保存は1回
    assert!(query(&h.cmd("file.save")).is_none());
    let out = answer(&mut h, id, LspAnswer::Format(vec![(0..0, "  ".into())]));
    // 整形の後に、保存のときの整え
    assert_eq!(save_job(&out).as_deref(), Some("  ba;\n"));
}

#[test]
fn format_on_save_gives_up_without_losing_the_save() {
    for (reply, want) in [
        (
            Some(LspAnswer::Failed("x".into())),
            "notice-format-save-failed",
        ),
        (Some(LspAnswer::Unsupported), ""),
        (
            Some(LspAnswer::Format(vec![(90..99, "x".into())])),
            "notice-format-save-failed",
        ),
        (None, "notice-format-save-timeout"),
    ] {
        let (mut h, _) = saving();
        let out = h.cmd("file.save");
        let (id, _) = query(&out).expect("整形を求める");
        let out = match reply {
            Some(a) => answer(&mut h, id, a),
            None => {
                let (t, at) = timer(&out).expect("待つ時間");
                assert_eq!(at - h.now, Duration::from_secs(2));
                h.now = at;
                h.send(CoreEvent::Service(ServiceEvent::Timer(t)))
            }
        };
        assert_eq!(save_job(&out).as_deref(), Some("a;\n"));
        assert_eq!(notice(&h), want);
    }
    // 待つ間に打ったら、整形せずに今の本文を保存する
    let (mut h, _) = saving();
    let (id, _) = query(&h.cmd("file.save")).unwrap();
    h.typ("z");
    let out = answer(&mut h, id, LspAnswer::Format(vec![(0..0, "Q".into())]));
    assert_eq!(save_job(&out).as_deref(), Some("za;\n"));
    assert_eq!(notice(&h), "notice-format-save-skipped");
}

#[test]
fn quitting_after_format_on_save_still_quits() {
    let (mut h, _) = saving();
    h.typ("b");
    h.cmd("app.quit");
    // 保存して終える
    let out = h.choose(0);
    let (id, _) = query(&out).expect("整形を求める");
    let out = answer(&mut h, id, LspAnswer::Format(Vec::new()));
    let j = job_of(&out, |k| matches!(k, JobKind::Save(_))).expect("保存");
    let out = h.done(
        &j,
        JobOutcome::Saved(Saved {
            record: Default::default(),
            notes: Vec::new(),
        }),
    );
    assert!(common::has_quit(&out));
}

fn edit(range: Range<usize>, old: &str, text: &str) -> LspTextEdit {
    LspTextEdit {
        range,
        text: text.into(),
        line: 0,
        column: 0,
        old: old.into(),
        before: old.into(),
        after: text.into(),
    }
}

fn action(title: &str, kind: &str) -> LspCodeAction {
    LspCodeAction {
        title: title.into(),
        kind: kind.into(),
        raw: format!("raw {title}"),
    }
}

#[test]
fn code_actions_are_picked_and_applied() {
    let (mut h, doc) = served(Settings::default(), "a.rs", "let x = 1;\n");
    let out = h.cmd("lsp.code_action");
    let (id, kind) = query(&out).unwrap();
    assert_eq!(
        kind,
        LspQuery::CodeActions {
            range: 0..0,
            only: None
        }
    );
    answer(
        &mut h,
        id,
        LspAnswer::CodeActions(vec![action("a", "quickfix"), action("rename", "refactor")]),
    );
    let p = h.core.shell().palette.expect("選ぶ枠");
    assert_eq!(p.items.len(), 2);
    h.typ("ren");
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    let (id, kind) = query(&out).unwrap();
    assert_eq!(kind, LspQuery::Action("raw rename".into()));
    // 今の文書だけなら、すぐ当てて、コマンドを動かす
    let version = h.doc().version;
    let here = |edits| LspFileEdit {
        path: path("a.rs"),
        doc: Some((doc, version)),
        edits,
    };
    let out = answer(
        &mut h,
        id,
        LspAnswer::Action {
            files: vec![here(vec![edit(4..5, "x", "_x")])],
            command: Some("cmd".into()),
        },
    );
    assert_eq!(h.text(), "let _x = 1;\n");
    let (run, kind) = query(&out).unwrap();
    assert_eq!(kind, LspQuery::Execute("cmd".into()));
    // コマンドの間は、言語サーバーの求めた編集を受ける
    let version = h.doc().version;
    let ask = |token, query, version| LspEvent::ApplyEdit {
        token,
        query,
        files: vec![LspFileEdit {
            path: path("a.rs"),
            doc: Some((doc, version)),
            edits: vec![edit(0..3, "let", "var")],
        }],
    };
    let out = lsp(&mut h, ask(1, run, version));
    std::assert_matches!(
        requests(&out).last(),
        Some(LspRequest::EditApplied {
            token: 1,
            applied: true
        })
    );
    assert_eq!(h.text(), "var _x = 1;\n");
    // 終わった後と、古い版の編集は断る
    answer(&mut h, run, LspAnswer::Executed);
    let version = h.doc().version;
    let out = lsp(&mut h, ask(2, run, version));
    std::assert_matches!(
        requests(&out).last(),
        Some(LspRequest::EditApplied { applied: false, .. })
    );
    h.cmd("edit.undo");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "let x = 1;\n");
}

#[test]
fn code_actions_for_other_files_are_reviewed() {
    let (mut h, doc) = served(Settings::default(), "a.rs", "a\n");
    let (id, _) = query(&h.cmd("lsp.code_action")).unwrap();
    answer(&mut h, id, LspAnswer::CodeActions(vec![action("a", "")]));
    let (id, _) = query(&h.key(KeyCode::Enter, Modifiers::NONE)).unwrap();
    let version = h.doc().version;
    let out = answer(
        &mut h,
        id,
        LspAnswer::Action {
            files: vec![
                LspFileEdit {
                    path: path("a.rs"),
                    doc: Some((doc, version)),
                    edits: vec![edit(0..1, "a", "b")],
                },
                LspFileEdit {
                    path: path("b.rs"),
                    doc: None,
                    edits: vec![edit(0..1, "a", "b")],
                },
            ],
            command: Some("after".into()),
        },
    );
    // 当てるまで、コマンドは動かさない
    assert!(query(&out).is_none());
    assert_eq!(
        h.core.document(doc).unwrap().text.to_string_lossless(),
        "a\n"
    );
    let out = h.key(KeyCode::Char('d'), Modifiers::CTRL);
    assert_eq!(
        h.core.document(doc).unwrap().text.to_string_lossless(),
        "b\n"
    );
    let j = job_of(&out, |k| matches!(k, JobKind::ReplaceInFiles(_))).expect("書く");
    let out = h.done(&j, JobOutcome::Replaced(Default::default()));
    assert_eq!(query(&out).unwrap().1, LspQuery::Execute("after".into()));
}

#[test]
fn organize_imports_takes_the_first_action() {
    let (mut h, _) = served(Settings::default(), "a.rs", "a\n");
    let (id, kind) = query(&h.cmd("lsp.organize_imports")).unwrap();
    assert_eq!(
        kind,
        LspQuery::CodeActions {
            range: 0..2,
            only: Some("source.organizeImports")
        }
    );
    let list = vec![action("x", "source.organizeImports")];
    let out = answer(&mut h, id, LspAnswer::CodeActions(list));
    assert!(h.core.shell().palette.is_none());
    assert_eq!(query(&out).unwrap().1, LspQuery::Action("raw x".into()));
    let (id, _) = query(&h.cmd("lsp.organize_imports")).unwrap();
    answer(&mut h, id, LspAnswer::CodeActions(Vec::new()));
    assert_eq!(notice(&h), "notice-organize-nothing");
}

fn signature(h: &H) -> Option<SignatureModel> {
    h.core.shell().signature
}

fn sigs(active: Range<usize>, labels: &[&str]) -> LspAnswer {
    LspAnswer::Signature {
        list: labels
            .iter()
            .map(|l| LspSignature {
                label: (*l).into(),
                active: Some(active.clone()),
            })
            .collect(),
        index: 0,
    }
}

#[test]
fn signature_help_follows_the_cursor() {
    let (mut h, _) = served(Settings::default(), "a.rs", "\n");
    h.typ("f");
    let out = h.key(KeyCode::Char('('), Modifiers::NONE);
    let (id, kind) = query(&out).unwrap();
    assert_eq!(
        kind,
        LspQuery::Signature {
            trigger: Some('('),
            again: false
        }
    );
    // 待つ間に打っても、問い合わせは増やさない
    assert_eq!(query(&h.key(KeyCode::Char(' '), Modifiers::NONE)), None);
    let out = answer(&mut h, id, sigs(2..8, &["f(a: i32, b\u{7}\n)", "f(x)"]));
    let s = signature(&h).expect("案内");
    assert_eq!(&s.label[s.active.clone().unwrap()], "a: i32");
    assert_eq!((s.index, s.count), (0, 2));
    assert!(!s.label.contains(['\n', '\u{7}']), "{:?}", s.label);
    // 届いた答えが古いので、もう一度だけ求める
    let (id, kind) = query(&out).expect("求め直す");
    assert_eq!(
        kind,
        LspQuery::Signature {
            trigger: None,
            again: true
        }
    );
    // もう一度押すと次の形。求め直しても、選んだ形を保つ
    h.cmd("lsp.signature_help");
    assert_eq!(signature(&h).unwrap().label, "f(x)");
    let out = answer(&mut h, id, sigs(2..8, &["f(a: i32, b\u{7}\n)", "f(x)"]));
    assert_eq!(signature(&h).unwrap().index, 1);
    assert!(query(&out).is_none());
    // 関数の外に出たら消える
    let (id, _) = query(&h.key(KeyCode::End, Modifiers::NONE)).unwrap();
    answer(
        &mut h,
        id,
        LspAnswer::Signature {
            list: Vec::new(),
            index: 0,
        },
    );
    assert!(signature(&h).is_none());
    assert_eq!(notice(&h), "");
}

#[test]
fn signature_help_closes_with_esc_and_can_be_off() {
    let (mut h, _) = served(Settings::default(), "a.rs", "f(1)\n");
    h.select(&[(2, 2)]);
    let (id, _) = query(&h.cmd("lsp.signature_help")).unwrap();
    answer(&mut h, id, sigs(2..3, &["f(a)"]));
    assert!(signature(&h).is_some());
    h.key(KeyCode::Esc, Modifiers::NONE);
    assert!(signature(&h).is_none());
    // 手で求めて、なければ知らせる
    let (id, _) = query(&h.cmd("lsp.signature_help")).unwrap();
    answer(
        &mut h,
        id,
        LspAnswer::Signature {
            list: Vec::new(),
            index: 0,
        },
    );
    assert_eq!(notice(&h), "notice-lsp-no-signature");
    let off = Settings {
        lsp_signature_help: false,
        ..Settings::default()
    };
    let (mut h, _) = served(off, "a.rs", "\n");
    assert!(query(&h.key(KeyCode::Char('('), Modifiers::NONE)).is_none());
}

// ---- シンボル (04 §11.3.1) ----

fn names(h: &H) -> Vec<String> {
    let p = h.core.shell().palette.expect("選ぶ枠");
    p.items
        .iter()
        .map(|i| match i.label.args.first() {
            Some((_, evo_ui::MessageArg::Str(t))) => t.clone(),
            a => panic!("{a:?}"),
        })
        .collect()
}

fn symbol(name: &str, depth: usize, range: Range<usize>) -> Symbol {
    Symbol {
        name: name.into(),
        kind: SymbolKind::Function,
        depth,
        pos: range.start,
        range,
    }
}

#[test]
fn markdown_headings_are_symbols() {
    let mut h = H::opened(Settings::default(), "a.md", "# A\n\n## Bc\ntext\n# D\n");
    h.select(&[(13, 13)]);
    h.cmd("lsp.document_symbols");
    assert_eq!(names(&h), ["A", "  Bc", "D"]);
    // カーソルを含む一番内側を選んでおく
    assert_eq!(h.core.shell().palette.unwrap().selected, 1);
    h.typ("d");
    assert_eq!(names(&h), ["D"]);
    h.key(KeyCode::Enter, Modifiers::NONE);
    assert_eq!(h.sel().primary().head, 16);
    h.cmd("cursor.back");
    assert_eq!(h.sel().primary().head, 13);
}

#[test]
fn symbols_come_from_the_tree_without_a_server() {
    let tree = |out: &[CoreEffect]| {
        out.iter().find_map(|e| match e {
            CoreEffect::Service(ServiceEffect::Syntax(SyntaxRequest::Symbols {
                doc,
                version,
                language,
                ..
            })) => Some((*doc, *version, *language)),
            _ => None,
        })
    };
    let mut h = rust("fn a() {}\nfn b() {}\n");
    let (doc, version, language) = tree(&h.cmd("lsp.document_symbols")).expect("構文の木");
    assert_eq!(language, "rust");
    let reply = |list| CoreEvent::Service(ServiceEvent::Symbols { doc, version, list });
    h.send(reply(Some(vec![
        symbol("a", 0, 0..9),
        symbol("b", 0, 10..19),
    ])));
    assert_eq!(names(&h), ["a", "b"]);
    h.key(KeyCode::Esc, Modifiers::NONE);
    h.cmd("lsp.document_symbols");
    h.send(reply(None));
    assert_eq!(notice(&h), "notice-no-symbol-rules");
    // 言語サーバーが対応していなければ、構文の木から作る
    let (mut h, _) = served(Settings::default(), "a.rs", "fn a() {}\n");
    let (id, kind) = query(&h.cmd("lsp.document_symbols")).unwrap();
    assert_eq!(kind, LspQuery::DocumentSymbols);
    assert!(tree(&answer(&mut h, id, LspAnswer::Unsupported)).is_some());
    // 対応していれば、その答えを出す
    let (id, _) = query(&h.cmd("lsp.document_symbols")).unwrap();
    let list = vec![symbol("a", 0, 0..9)];
    answer(&mut h, id, LspAnswer::DocumentSymbols(list));
    assert_eq!(names(&h), ["a"]);
}

#[test]
fn workspace_symbols_ask_as_you_type() {
    let (mut h, _) = served(Settings::default(), "a.rs", "a\n");
    assert!(query(&h.cmd("lsp.workspace_symbols")).is_none());
    let (id, kind) = query(&h.key(KeyCode::Char('f'), Modifiers::NONE)).unwrap();
    assert_eq!(kind, LspQuery::WorkspaceSymbols("f".into()));
    // 待つ間の入力は、答えが届いてからまとめて求める
    assert!(query(&h.key(KeyCode::Char('o'), Modifiers::NONE)).is_none());
    assert!(query(&h.key(KeyCode::Char('o'), Modifiers::NONE)).is_none());
    let found = |name: &str| {
        LspAnswer::WorkspaceSymbols(vec![WorkspaceSymbol {
            name: name.into(),
            kind: SymbolKind::Struct,
            container: "m".into(),
            path: path("b.rs"),
            line: 1,
            character: 3,
        }])
    };
    let out = answer(&mut h, id, found("fx"));
    let (id, kind) = query(&out).unwrap();
    assert_eq!(kind, LspQuery::WorkspaceSymbols("foo".into()));
    assert!(query(&answer(&mut h, id, found("foo"))).is_none());
    assert_eq!(names(&h), ["foo"]);
    let out = h.key(KeyCode::Enter, Modifiers::NONE);
    let (id, kind) = query(&out).unwrap();
    assert_eq!(
        kind,
        LspQuery::SymbolLocation {
            path: path("b.rs"),
            line: 1,
            character: 3
        }
    );
    let out = answer(
        &mut h,
        id,
        LspAnswer::Locations(vec![LspLocation {
            path: path("b.rs"),
            line: 1,
            column: 3,
            preview: String::new(),
        }]),
    );
    assert!(job_of(&out, |k| matches!(k, JobKind::Load(_))).is_some());
}

/// カーソルのある名前と同じ名前を示す (04 §2.9、ADR-0103)。
#[test]
fn the_same_name_is_marked() {
    let marked = |h: &H| -> Vec<(u64, String)> {
        let view = h.core.view(
            &evo_ui::ViewRequest {
                view: h.core.active_view(),
                rows: 10,
            },
            &evo_core::Env {
                layout: &h.layout,
                now: h.now,
            },
        );
        let named = evo_ui::Decoration::Named("word.match".into());
        let mut out = Vec::new();
        for l in &view.lines {
            for s in l.segments.iter().filter(|s| s.decorations.contains(&named)) {
                out.push((l.line, s.text.clone()));
            }
        }
        out
    };
    let mut h = H::opened(
        Settings::default(),
        "a.txt",
        "count = 1\ncounter\nx(count)\n",
    );
    let both = [(0, "count".to_owned()), (2, "count".to_owned())];
    assert_eq!(marked(&h), both);
    // 記号の間、選択、検索の一致があるときは示さない
    h.select(&[(6, 6)]);
    assert_eq!(marked(&h), []);
    h.select(&[(0, 5)]);
    assert_eq!(marked(&h), []);
    h.select(&[(5, 5)]);
    assert_eq!(marked(&h), both);
    // 切ったとき
    let off = Settings {
        highlight_word: false,
        ..Settings::default()
    };
    let h = H::opened(off, "a.txt", "count count\n");
    assert_eq!(marked(&h), []);
}

// ---- 言語サーバーがない文書で、名前で探す (04 §11.3.4) ----

fn name_job(out: &[CoreEffect]) -> Option<(JobRequest, NameSearch)> {
    let j = job_of(out, |k| matches!(k, JobKind::FindName(_)))?;
    let JobKind::FindName(n) = &j.kind else {
        unreachable!()
    };
    let n = (**n).clone();
    Some((j, n))
}

fn hits(list: &[(&str, usize, usize)]) -> JobOutcome {
    let mut files: Vec<FileHits> = Vec::new();
    for (name, line, column) in list {
        let hit = Hit {
            line: *line,
            column: *column,
            preview: "x".into(),
        };
        match files.iter_mut().find(|f| f.path == path(name)) {
            Some(f) => f.hits.push(hit),
            None => files.push(FileHits {
                path: path(name),
                hits: vec![hit],
            }),
        }
    }
    JobOutcome::Names(NameHits {
        root: path(""),
        files,
        capped: false,
    })
}

fn searching(h: &H) -> bool {
    h.core
        .shell()
        .status
        .iter()
        .any(|s| matches!(s, evo_ui::StatusItem::Job(m) if m.id == "status-name-searching"))
}

#[test]
fn definitions_are_found_by_name_without_a_server() {
    let src = "fn go() {}\nfn b() { go(); }\n";
    let mut h = rust(src);
    h.select(&[(22, 22)]);
    let (j, n) = name_job(&h.key(KeyCode::F(12), Modifiers::NONE)).expect("探す");
    assert_eq!(
        (n.name.as_str(), n.language, n.definitions),
        ("go", "rust", true)
    );
    assert_eq!(n.path, path("a.rs"));
    assert_eq!(n.open.len(), 1);
    assert!(searching(&h));
    // 1つなら移り、戻れる
    h.done(&j, hits(&[("a.rs", 0, 3)]));
    assert!(!searching(&h));
    assert_eq!(h.sel().primary().head, 3);
    assert_eq!(notice(&h), "notice-name-searched");
    h.cmd("cursor.back");
    assert_eq!(h.sel().primary().head, 22);
    // 定義の上なら移らない
    h.select(&[(4, 4)]);
    let (j, _) = name_job(&h.cmd("lsp.goto_definition")).unwrap();
    h.done(&j, hits(&[("a.rs", 0, 3)]));
    assert_eq!(h.sel().primary().head, 4);
    assert_eq!(notice(&h), "notice-name-here");
    // 見つからない
    let (j, _) = name_job(&h.cmd("lsp.goto_definition")).unwrap();
    h.done(&j, hits(&[]));
    assert_eq!(notice(&h), "notice-name-no-definition");
    // 探し直すと、前の分をやめる
    let (old, _) = name_job(&h.cmd("lsp.goto_definition")).unwrap();
    let out = h.cmd("lsp.references");
    assert!(
        out.iter()
            .any(|e| matches!(e, CoreEffect::Service(ServiceEffect::CancelJob(i)) if *i == old.id))
    );
    let (j, n) = name_job(&out).unwrap();
    assert!(!n.definitions);
    h.done(&old, hits(&[("a.rs", 0, 0)]));
    assert_eq!(h.sel().primary().head, 4);
    // 使っている所は、1つでも一覧に出す
    h.done(&j, hits(&[("a.rs", 0, 3), ("a.rs", 1, 9), ("b.rs", 2, 0)]));
    assert!(h.text().contains("a.rs") && h.text().contains("b.rs"));
    assert_eq!(notice(&h), "notice-name-searched");
}

#[test]
fn name_search_is_dropped_or_refused_when_it_does_not_fit() {
    let mut h = rust("fn go() {}\n1 + 2\n");
    // 名前のない所
    h.select(&[(11, 11)]);
    assert!(name_job(&h.cmd("lsp.goto_definition")).is_none());
    assert_eq!(notice(&h), "notice-name-none-here");
    // 待つ間に本文が変わった
    h.select(&[(3, 3)]);
    let (j, _) = name_job(&h.cmd("lsp.references")).unwrap();
    h.typ("z");
    h.done(&j, hits(&[("a.rs", 0, 0)]));
    assert_eq!(notice(&h), "notice-name-stale");
    // 止める
    let (_, _) = name_job(&h.cmd("lsp.references")).unwrap();
    h.cmd("search.cancel_project");
    assert_eq!(notice(&h), "notice-name-stopped");
    assert!(!searching(&h));
    // 言語サーバーがあれば、そちらに尋ねる。止まったら名前で探す
    let (mut h, doc) = served(Settings::default(), "a.rs", "fn go() {}\n");
    h.select(&[(3, 3)]);
    let out = h.cmd("lsp.goto_definition");
    assert!(name_job(&out).is_none() && query(&out).is_some());
    for (state, by_name) in [
        (LspServerState::Starting, false),
        (LspServerState::Stopped, true),
    ] {
        let docs = vec![doc];
        lsp(&mut h, LspEvent::State { docs, state });
        assert_eq!(name_job(&h.cmd("lsp.goto_definition")).is_some(), by_name);
    }
    // 規則のない言語では、今までどおりわけを知らせる
    let mut h = H::opened(Settings::default(), "a.md", "abc\n");
    assert!(name_job(&h.cmd("lsp.goto_definition")).is_none());
}

// ---- 整形や読み直しの後のカーソル (04 §11.3.1) ----

#[test]
fn format_keeps_the_cursor_at_its_word() {
    let src = "f() { call(first, second, third); }\n";
    let (mut h, _) = served(Settings::default(), "a.rs", src);
    h.select(&[(26, 26)]);
    let (id, _) = query(&h.cmd("lsp.format")).unwrap();
    let new = "f() {\n    call(\n        first,\n        second,\n        third,\n    );\n}\n";
    answer(
        &mut h,
        id,
        LspAnswer::Format(vec![(0..src.len(), new.into())]),
    );
    assert_eq!(h.marked(), new.replace("third", "|third"));
    h.cmd("edit.undo");
    assert_eq!(h.marked(), src.replace("third", "|third"));
}

// ---- \uXXXX の変換 (04 §2.10) ----

#[test]
fn unicode_escapes_are_converted_in_the_selection() {
    let mut h = H::opened(Settings::default(), "a.properties", "a=表示 b=表示\n");
    assert!(H::jobs(&h.cmd("edit.to_unicode_escape")).is_empty());
    assert_eq!(notice(&h), "notice-convert-no-selection");
    h.select(&[(2, 8)]);
    h.cmd("edit.to_unicode_escape");
    assert_eq!(h.marked(), "a=<\\u8868\\u793a> b=表示\n");
    h.cmd("edit.from_unicode_escape");
    assert_eq!(h.marked(), "a=<表示> b=表示\n");
    h.cmd("edit.undo");
    h.cmd("edit.undo");
    assert_eq!(h.text(), "a=表示 b=表示\n");
}

// ---- 折り返しの続きの行の字下げ (05 §4.5) ----

#[test]
fn wrapped_lines_are_drawn_with_the_indent() {
    let shown = |on: bool| {
        let s = Settings {
            wrap: true,
            wrap_indent: on,
            ..Settings::default()
        };
        // 幅は 40 から行番号などの欄を引いたもの
        let mut h = H::opened(s, "a.rs", &format!("    {}\n", "word ".repeat(12)));
        let env = evo_core::Env {
            layout: &h.layout,
            now: h.now,
        };
        let vm = h.core.view(
            &evo_ui::ViewRequest {
                view: h.core.active_view(),
                rows: 5,
            },
            &env,
        );
        let rows: Vec<String> = vm
            .lines
            .iter()
            .map(|l| l.segments.iter().map(|s| s.text.as_str()).collect())
            .collect();
        // 上下の移動は、見た目の桁を保つ
        h.select(&[(9, 9)]);
        press(&mut h, KeyCode::Down);
        let start = vm.lines[1].range.start;
        (rows, h.sel().primary().head - start)
    };
    let (rows, moved) = shown(true);
    assert!(
        rows[0].starts_with("    word") && rows[1].starts_with("    word"),
        "{rows:?}"
    );
    assert_eq!(moved, 5);
    let (rows, moved) = shown(false);
    assert!(rows[1].starts_with("word"), "{rows:?}");
    assert_eq!(moved, 9);
}

// ---- 本文の右クリックと、この場所の操作の一覧 (05 §2.21、ADR-0116) ----

fn pointer(h: &mut H, view: evo_ui::ViewId, kind: PointerKind, button: PointerButton, pos: usize) {
    h.ui(Event::Pointer(PointerEvent {
        kind,
        button,
        mods: Modifiers::NONE,
        view,
        pos,
        overflow: 0,
        col: None,
    }));
}

fn right_click(h: &mut H, pos: usize) {
    let view = h.core.active_view();
    pointer(h, view, PointerKind::Press, PointerButton::Right, pos);
    pointer(h, view, PointerKind::Release, PointerButton::Right, pos);
}

/// 出ている操作。どれも使えるものであること。
fn actions(h: &H) -> Vec<String> {
    let items = h.core.shell().palette.expect("一覧が出る").items;
    assert!(items.iter().all(|i| i.enabled), "{items:?}");
    (items.into_iter())
        .flat_map(|i| if i.items.is_empty() { vec![i] } else { i.items })
        .map(|i| i.command)
        .collect()
}

fn has(list: &[String], id: &str) -> bool {
    list.iter().any(|c| c == id)
}

#[test]
fn a_right_click_moves_the_cursor_unless_it_is_in_the_selection() {
    for (ranges, at, want) in [
        (&[(1, 1)][..], 4, "abcd|ef\n"),
        // 選んだ範囲の中なら、そのまま (向きも)
        (&[(1, 4)][..], 2, "a<bcd>ef\n"),
        (&[(4, 1)][..], 1, "a<bcd>ef\n"),
        // 終わりの端は外
        (&[(1, 4)][..], 4, "abcd|ef\n"),
        (&[(0, 1), (3, 5)][..], 4, "<a>bc<de>f\n"),
        (&[(0, 1), (3, 5)][..], 2, "ab|cdef\n"),
        // 本文の外は、終わりに収める
        (&[(1, 1)][..], 99, "abcdef\n|"),
    ] {
        let mut h = rust("abcdef\n");
        h.select(ranges);
        right_click(&mut h, at);
        assert_eq!(h.marked(), want, "{ranges:?} {at}");
        assert!(h.core.shell().palette.is_some());
    }
}

#[test]
fn a_right_click_lists_only_what_works_here() {
    const NAMED: [&str; 2] = ["lsp.goto_definition", "lsp.references"];
    const SERVED: [&str; 4] = [
        "lsp.goto_implementation",
        "lsp.goto_type_definition",
        "lsp.rename",
        "lsp.hover",
    ];
    let src = "fn go() {}\n\n";
    // 言語サーバーがない: 名前の上なら、名前で探せる
    let mut h = rust(src);
    right_click(&mut h, 4);
    let got = actions(&h);
    assert!(NAMED.iter().all(|c| has(&got, c)), "{got:?}");
    assert!(!SERVED.iter().any(|c| has(&got, c)), "{got:?}");
    for id in ["edit.cut", "edit.copy", "lsp.format", "lsp.code_action"] {
        assert!(!has(&got, id), "{id}: {got:?}");
    }
    for id in [
        "edit.paste",
        "search.find",
        "search.replace",
        "edit.select_all",
    ] {
        assert!(has(&got, id), "{id}: {got:?}");
    }
    assert!(has(&got, "file.history"));
    // 名前のない所
    press(&mut h, KeyCode::Esc);
    right_click(&mut h, 11);
    assert!(!NAMED.iter().any(|c| has(&actions(&h), c)));
    // 選んだ範囲の中
    press(&mut h, KeyCode::Esc);
    h.select(&[(0, 2)]);
    right_click(&mut h, 1);
    let got = actions(&h);
    assert_eq!(got[..3], ["edit.cut", "edit.copy", "edit.paste"]);
    assert!(!has(&got, "lsp.format_selection"));
    // 言語サーバーがある。キーで出したときも同じ
    let (mut h, _) = served(Settings::default(), "a.rs", src);
    h.select(&[(5, 3)]);
    right_click(&mut h, 4);
    let got = actions(&h);
    for id in NAMED.iter().chain(&SERVED) {
        assert!(has(&got, id), "{id}: {got:?}");
    }
    for id in ["lsp.format_selection", "lsp.format", "lsp.code_action"] {
        assert!(has(&got, id), "{id}: {got:?}");
    }
    press(&mut h, KeyCode::Esc);
    h.key(KeyCode::F(10), Modifiers::SHIFT);
    assert_eq!(actions(&h), got);
}

#[test]
fn a_right_click_picks_the_pane_and_leaves_other_buttons_alone() {
    let mut h = rust("abc\n");
    let first = h.core.active_view();
    h.cmd("view.split_right");
    let second = h.core.active_view();
    assert_ne!(first, second);
    pointer(&mut h, first, PointerKind::Press, PointerButton::Right, 2);
    assert_eq!(h.core.active_view(), first);
    assert_eq!(h.marked(), "ab|c\n");
    assert!(h.core.shell().palette.is_some());
    // 一覧を出している間の右クリックは、本文に届かない
    pointer(&mut h, second, PointerKind::Press, PointerButton::Right, 0);
    assert_eq!(h.core.active_view(), first);
    press(&mut h, KeyCode::Esc);
    // 中のボタンと、右のボタンを引く動きは何もしない
    pointer(&mut h, first, PointerKind::Press, PointerButton::Middle, 0);
    pointer(&mut h, first, PointerKind::Drag, PointerButton::Right, 0);
    assert!(h.core.shell().palette.is_none());
    assert_eq!(h.marked(), "ab|c\n");
}

/// 定型文の例には、渡された製品の名前だけを書く (ADR-0116)。
#[test]
fn the_snippet_example_names_the_product() {
    for name in ["evoeditor", "my-editor"] {
        let mut h = H::new();
        h.core.set_product(name, "1.0.0");
        h.core.set_config_dir(path("conf"));
        let out = h.cmd("snippet.edit");
        let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("読み込み");
        h.done(
            &load,
            JobOutcome::LoadFailed(evo_core::jobs::LoadError::NotFound),
        );
        // 新しいファイルの改行は OS ごとに違う (Windows は CRLF)
        let text = h.text().replace("\r\n", "\n");
        let first = format!("# 定型文 ({name} の中で保存すると、すぐ使える)。\n");
        assert!(text.starts_with(&first), "{text}");
        assert!(name == "evoeditor" || !text.contains("evoeditor"), "{text}");
    }
}

#[test]
fn a_right_click_in_lists_read_only_tabs_and_inputs() {
    let mut h = rust("fn go() {}\nfn b() { go(); }\n");
    h.select(&[(4, 4)]);
    let (j, _) = name_job(&h.cmd("lsp.references")).unwrap();
    h.done(&j, hits(&[("a.rs", 0, 3), ("a.rs", 1, 9), ("b.rs", 2, 0)]));
    // 一覧では、押した行へ移り、一覧の操作を出す
    let at = h.text().find("b.rs").expect("b.rs の行");
    right_click(&mut h, at);
    assert_eq!(h.sel().primary().head, at);
    let got = actions(&h);
    assert!(
        has(&got, "search.open_result") && !has(&got, "edit.paste"),
        "{got:?}"
    );
    press(&mut h, KeyCode::Esc);
    // 読み取り専用のタブでは、変える操作を出さない
    h.core.set_about("evoeditor 1.0.0\nabc".into());
    h.cmd("help.about");
    right_click(&mut h, 1);
    let got = actions(&h);
    for id in ["edit.cut", "edit.paste", "search.replace", "lsp.rename"] {
        assert!(!has(&got, id), "{id}: {got:?}");
    }
    assert!(has(&got, "search.find") && has(&got, "edit.select_all"));
    press(&mut h, KeyCode::Esc);
    // 入力欄を出している間は、本文のカーソルを動かさない
    h.cmd("search.find");
    let before = h.sel().primary().head;
    right_click(&mut h, 8);
    assert_eq!(h.sel().primary().head, before);
    assert!(h.core.shell().palette.is_none());
}

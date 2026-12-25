//! 手元の補完、スニペット、色付けの言語、Ctrl+P の並び (v0.6.17。ADR-0097) の Core の試験。

mod common;

use common::*;
use evo_core::jobs::{
    CompletionItem, DocId, JobKind, JobOutcome, JobRequest, LspAnswer, LspEvent, LspRequest,
    LspServerState, ServiceEffect, ServiceEvent, SyntaxRequest,
};
use evo_core::settings::Settings;
use evo_core::snippet::Snippet;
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

// ---- 言語サーバーのない文書の補完 ----

/// 一覧に出ている候補 (見出しと補足)。
fn listed(h: &H) -> Vec<(String, String)> {
    let shell = h.core.shell();
    match shell.popup.map(|p| p.kind) {
        Some(evo_ui::PopupKind::List { items, .. }) => items
            .into_iter()
            .map(|i| (i.label, i.detail.unwrap_or_default()))
            .collect(),
        _ => Vec::new(),
    }
}

fn labels(h: &H) -> Vec<String> {
    listed(h).into_iter().map(|x| x.0).collect()
}

fn end(h: &mut H) {
    h.key(KeyCode::End, Modifiers::CTRL);
}

#[test]
fn words_of_the_document_complete_without_a_server() {
    let mut h = H::opened(
        Settings::default(),
        "a.sql",
        "select customer_id, custom_name from customers\nwhere 顧客customer = cust",
    );
    end(&mut h);
    // 1文字では出さない。近い順で、打っている単語は出さない
    h.typ(" c");
    assert!(labels(&h).is_empty());
    h.typ("u");
    assert_eq!(
        labels(&h),
        [
            "cust",
            "customer",
            "customers",
            "custom_name",
            "customer_id"
        ]
    );
    // 続けて打つと絞り込む。打ち終わった単語そのものは出さない
    h.typ("stomer");
    assert_eq!(labels(&h), ["customers", "customer_id"]);
    // 自動で出た一覧の Enter は、選ぶまでは改行
    h.key(KeyCode::Enter, NONE);
    assert!(h.text().ends_with("cust customer\n"), "{}", h.text());
    assert!(labels(&h).is_empty());
    h.typ("cu");
    h.key(KeyCode::Down, NONE);
    h.key(KeyCode::Up, NONE);
    h.key(KeyCode::Enter, NONE);
    assert!(h.text().ends_with("\ncustomer"), "{}", h.text());
    // Tab はそのまま確定。undo は1回
    h.typ(" wh");
    assert_eq!(labels(&h), ["where"]);
    h.key(KeyCode::Tab, NONE);
    assert!(h.text().ends_with(" where"), "{}", h.text());
    h.cmd("edit.undo");
    assert!(h.text().ends_with(" wh"), "{}", h.text());
}

#[test]
fn words_come_from_open_documents_of_the_same_language() {
    let mut h = H::opened(Settings::default(), "one.sql", "orders_total");
    for (name, text) in [("two.ini", "orders_ini=1"), ("three.sql", "ord")] {
        let arg = Value::object([("path", s(&path(name).to_string_lossy()))]);
        let out = h.cmd_args("file.open", arg);
        let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("読み込み");
        h.done(&load, loaded(text));
    }
    end(&mut h);
    h.typ("e");
    assert_eq!(listed(&h), [("orders_total".into(), "one.sql".into())]);
}

#[test]
fn prose_and_japanese_do_not_open_the_list_but_ctrl_space_does() {
    for name in ["a.md", "a.txt"] {
        let mut h = H::opened(Settings::default(), name, "completion ");
        end(&mut h);
        h.typ("com");
        assert!(labels(&h).is_empty(), "{name}");
        h.cmd("lsp.complete");
        assert_eq!(labels(&h), ["completion"], "{name}");
        // 手で出した一覧は Enter で確定する
        h.key(KeyCode::Enter, NONE);
        assert_eq!(h.text(), "completion completion");
        h.typ(" zz");
        h.cmd("lsp.complete");
        assert_eq!(h.notice().unwrap().id, "notice-lsp-no-completion");
    }
    let mut h = H::opened(Settings::default(), "a.py", "# 補完の一覧\n");
    end(&mut h);
    h.typ("# 補完の");
    assert!(labels(&h).is_empty());
    // 設定で切れる
    let off = Settings {
        completion_words: false,
        ..Settings::default()
    };
    let mut h = H::opened(off, "a.sql", "customers ");
    end(&mut h);
    h.typ("cus");
    assert!(labels(&h).is_empty());
    h.cmd("lsp.complete");
    assert_ne!(h.notice().unwrap().id, "notice-lsp-no-completion");
}

#[test]
fn esc_closes_the_word_list_until_the_next_word() {
    let mut h = H::opened(Settings::default(), "a.sql", "customers ");
    end(&mut h);
    h.typ("cu");
    assert_eq!(labels(&h).len(), 1);
    h.key(KeyCode::Esc, NONE);
    h.typ("s");
    assert!(labels(&h).is_empty());
    h.typ(" cu");
    assert_eq!(labels(&h), ["cus", "customers"]);
    // 合うものがなくなった後も、消して打ち直せば出る
    h.typ("x");
    assert!(labels(&h).is_empty());
    h.key(KeyCode::Backspace, NONE);
    h.typ("st");
    assert_eq!(labels(&h), ["customers"]);
}

/// 言語サーバーにつながっている Rust の文書。
fn served(settings: Settings, text: &str) -> (H, DocId) {
    let mut h = H::with(settings);
    h.ui(evo_ui::Event::Resize {
        pane: None,
        rows: 10,
        width: 40,
    });
    h.core.set_trust_list(vec![path("")]);
    let arg = Value::object([("path", s(&path("a.rs").to_string_lossy()))]);
    let out = h.cmd_args("file.open", arg);
    let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("読み込み");
    h.done(&load, loaded(text));
    let doc = h.core.main_document();
    lsp(
        &mut h,
        LspEvent::State {
            docs: vec![doc],
            state: LspServerState::Running,
        },
    );
    end(&mut h);
    (h, doc)
}

fn lsp(h: &mut H, e: LspEvent) -> Vec<CoreEffect> {
    h.send(CoreEvent::Service(ServiceEvent::Lsp(e)))
}

/// 最後に送った問い合わせに答える。
fn answer(h: &mut H, answer: LspAnswer) -> Vec<CoreEffect> {
    let id = h.effects.iter().rev().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Lsp(LspRequest::Query { id, .. })) => Some(*id),
        _ => None,
    });
    lsp(
        h,
        LspEvent::Answer {
            id: id.expect("問い合わせ"),
            answer,
        },
    )
}

fn snippet_item(label: &str, range: std::ops::Range<usize>, insert: &str) -> CompletionItem {
    CompletionItem {
        label: label.into(),
        filter: label.into(),
        range,
        insert: insert.into(),
        snippet: true,
        ..Default::default()
    }
}

#[test]
fn words_are_used_when_the_server_cannot_complete() {
    let (mut h, _) = served(Settings::default(), "let customers = 1;\n");
    h.typ("cu");
    answer(&mut h, LspAnswer::Unsupported);
    assert!(labels(&h).is_empty());
    h.effects.clear();
    h.typ("s");
    assert_eq!(labels(&h), ["customers"]);
    // もう尋ねない
    assert!(!h.effects.iter().any(|e| matches!(
        e,
        CoreEffect::Service(ServiceEffect::Lsp(LspRequest::Query { .. }))
    )));
}

// ---- スニペット ----

#[test]
fn server_snippets_have_stops() {
    let (mut h, _) = served(Settings::default(), "");
    h.typ("fo");
    answer(
        &mut h,
        LspAnswer::Completion {
            items: vec![snippet_item("foo", 0..1, "foo(${1:a}, ${2:b})$0")],
            incomplete: false,
        },
    );
    h.key(KeyCode::Tab, NONE);
    assert_eq!(h.marked(), "foo(<a>, b)");
    let status = h.core.shell().status;
    let at = |n: u64| {
        StatusItem::Job(
            evo_ui::Message::new("status-snippet")
                .arg("key", "Tab")
                .arg("at", n)
                .arg("count", 3u64),
        )
    };
    assert!(status.contains(&at(1)), "{status:?}");
    // 打った文字は今の所に入り、次の所は後ろへ動く
    h.typ("xy");
    assert_eq!(h.marked(), "foo(xy|, b)");
    h.key(KeyCode::Tab, NONE);
    assert_eq!(h.marked(), "foo(xy, <b>)");
    h.key(KeyCode::Tab, Modifiers::SHIFT);
    assert_eq!(h.marked(), "foo(<xy>, b)");
    h.key(KeyCode::Tab, NONE);
    h.key(KeyCode::Tab, NONE);
    assert_eq!(h.marked(), "foo(xy, b)|");
    // 終わったので、Tab はいつもの働き
    h.key(KeyCode::Tab, NONE);
    assert!(h.text().len() > "foo(xy, b)".len());
}

#[test]
fn the_rest_of_the_stops_is_underlined() {
    let (mut h, _) = served(Settings::default(), "");
    h.typ("f");
    answer(
        &mut h,
        LspAnswer::Completion {
            items: vec![snippet_item("foo", 0..1, "f(${1:aa}, ${2:bb})")],
            incomplete: false,
        },
    );
    h.key(KeyCode::Tab, NONE);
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
    let marked: Vec<String> = vm.lines[0]
        .segments
        .iter()
        .filter(|s| {
            s.decorations
                .contains(&evo_ui::Decoration::Named("snippet.stop".into()))
        })
        .map(|s| s.text.to_string())
        .collect();
    assert_eq!(marked.concat(), "bb");
}

fn own(list: &[(&str, &str, &str)]) -> Settings {
    let one = |&(prefix, language, body): &(&str, &str, &str)| Snippet {
        prefix: prefix.into(),
        name: format!("{prefix} name"),
        languages: (!language.is_empty())
            .then(|| language.into())
            .into_iter()
            .collect(),
        body: body.into(),
    };
    Settings {
        snippets: std::sync::Arc::new(list.iter().map(one).collect()),
        ..Settings::default()
    }
}

#[test]
fn own_snippets_are_offered_and_follow_the_indent() {
    let set = own(&[
        ("sel", "sql", "select $1\nfrom ${2:t}\n\twhere $0"),
        ("selx", "rust", "no"),
        ("any", "", "any"),
    ]);
    let mut h = H::opened(set, "a.sql", "selected\n  ");
    end(&mut h);
    h.typ("se");
    assert_eq!(
        listed(&h),
        [
            ("selected".into(), String::new()),
            ("sel".into(), "snippet-item sel name".into())
        ]
    );
    // 打った文字と同じ `prefix` は一番上
    h.typ("l");
    assert_eq!(labels(&h), ["sel", "selected"]);
    h.key(KeyCode::Tab, NONE);
    assert_eq!(h.marked(), "selected\n  select |\n  from t\n  \twhere ");
    // 中で補完を確定した後も、Tab で次へ移る
    h.typ("sele");
    assert_eq!(labels(&h), ["select", "selected"]);
    h.key(KeyCode::Down, NONE);
    h.key(KeyCode::Tab, NONE);
    h.key(KeyCode::Tab, NONE);
    assert_eq!(
        h.marked(),
        "selected\n  select selected\n  from <t>\n  \twhere "
    );
    // Esc でやめる
    h.key(KeyCode::Esc, NONE);
    h.key(KeyCode::Tab, NONE);
    assert_ne!(
        h.marked(),
        "selected\n  select selected\n  from t\n  \twhere |"
    );
}

#[test]
fn mirrored_stops_are_typed_together() {
    let mut h = H::opened(own(&[("for", "", "for $1 in $2 { $1; }")]), "a.txt", "");
    h.cmd_args("snippet.insert", Value::object([("prefix", s("for"))]));
    h.typ("i");
    assert_eq!(h.marked(), "for i| in  { i|; }");
    h.key(KeyCode::Tab, NONE);
    h.typ("xs");
    assert_eq!(h.marked(), "for i in xs| { i; }");
    h.key(KeyCode::Tab, NONE);
    assert_eq!(h.marked(), "for i in xs { i; }|");
}

#[test]
fn adjacent_and_nested_stops_keep_their_places() {
    let mut h = H::opened(
        own(&[("a", "", "$2$1$3."), ("n", "", "<${1:x ${2:y} z}|${3:w}>")]),
        "a.txt",
        "",
    );
    let put = |h: &mut H, p: &str| h.cmd_args("snippet.insert", Value::object([("prefix", s(p))]));
    put(&mut h, "a");
    h.typ("one");
    h.key(KeyCode::Tab, NONE);
    h.typ("two");
    h.key(KeyCode::Tab, NONE);
    h.typ("three");
    assert_eq!(h.text(), "twoonethree.");
    // 囲む所を打ち直すと、中の所は飛ばす
    let mut h2 = H::opened(own(&[("n", "", "<${1:x ${2:y} z}|${3:w}>")]), "a.txt", "");
    put(&mut h2, "n");
    assert_eq!(h2.text(), "<x y z|w>");
    h2.typ("q");
    h2.key(KeyCode::Tab, NONE);
    h2.typ("r");
    assert_eq!(h2.text(), "<q|r>");
    // 打ち直さなければ、中へ移る
    h2.cmd("edit.select_all");
    put(&mut h2, "n");
    h2.key(KeyCode::Tab, NONE);
    h2.typ("Y");
    assert_eq!(h2.text(), "<x Y z|w>");
}

#[test]
fn a_snippet_inside_a_stop_returns_to_the_outer_one() {
    let mut h = H::opened(own(&[("o", "", "[$1|$2]"), ("i", "", "($1)")]), "a.txt", "");
    let put = |h: &mut H, p: &str| h.cmd_args("snippet.insert", Value::object([("prefix", s(p))]));
    put(&mut h, "o");
    put(&mut h, "i");
    h.typ("x");
    h.key(KeyCode::Tab, NONE);
    assert_eq!(h.marked(), "[(x)||]");
    h.key(KeyCode::Tab, NONE);
    h.typ("y");
    assert_eq!(h.text(), "[(x)|y]");
}

#[test]
fn a_snippet_ends_when_the_cursor_leaves_or_it_is_undone() {
    let set = own(&[("a", "", "a($1, $2)")]);
    let put = |h: &mut H| h.cmd_args("snippet.insert", Value::object([("prefix", s("a"))]));
    let in_snippet = |h: &H| {
        h.core
            .shell()
            .status
            .iter()
            .any(|i| matches!(i, StatusItem::Job(m) if m.id == "status-snippet"))
    };
    let mut h = H::opened(set, "a.txt", "one\ntwo\n");
    put(&mut h);
    assert!(in_snippet(&h));
    h.key(KeyCode::Down, NONE);
    assert!(!in_snippet(&h));
    h.key(KeyCode::Up, NONE);
    assert!(!in_snippet(&h));
    put(&mut h);
    h.cmd("edit.undo");
    assert!(!in_snippet(&h));
    // ほかのタブに移る
    put(&mut h);
    h.cmd("file.new");
    assert!(!in_snippet(&h));
}

#[test]
fn the_picker_wraps_the_selection() {
    let set = own(&[
        ("if", "", "if ($1) {\n\t$TM_SELECTED_TEXT\n}"),
        ("for", "sql", "x"),
        ("b", "", "$TM_FILENAME_BASE"),
    ]);
    let mut h = H::opened(set, "main.c", "  a;\n  b;\n");
    h.select(&[(2, 9)]);
    h.cmd("snippet.insert");
    assert_eq!(finder_rows(&h), ["if", "b"]);
    h.typ("if");
    h.key(KeyCode::Enter, NONE);
    assert_eq!(h.marked(), "  if (|) {\n    a;\n    b;\n  }\n");
    // 使えるものがなければ、書き方を案内する
    let mut h = H::opened(Settings::default(), "main.c", "");
    h.cmd("snippet.insert");
    assert_eq!(h.notice().unwrap().id, "notice-snippet-none");
    let arg = Value::object([("prefix", s("zz"))]);
    h.cmd_args("snippet.insert", arg);
    assert_eq!(h.notice().unwrap().id, "notice-snippet-unknown");
}

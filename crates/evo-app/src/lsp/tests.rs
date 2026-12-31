use std::sync::mpsc::Receiver;

use evo_testkit::{FakeFs, FakeLanguageServer};
use evo_text::{ChangeSet, Edit, Origin};

use super::*;

fn root() -> PathBuf {
    PathBuf::from(if cfg!(windows) { r"C:\w" } else { "/w" })
}

struct Rig {
    h: LspHandle,
    rx: Receiver<ServiceEvent>,
    server: FakeLanguageServer,
    fs: FakeFs,
}

fn rig(server: FakeLanguageServer, found: bool) -> Rig {
    let fs = FakeFs::new();
    fs.mkdir(root().join("src"));
    fs.put(root().join("Cargo.toml"), b"");
    let (tx, rx) = channel();
    let resolve: Resolver = Arc::new(move |name: &str| {
        found.then(|| PathBuf::from(if cfg!(windows) { r"C:\bin" } else { "/bin" }).join(name))
    });
    let h = LspHandle::spawn(
        Product::for_test(),
        Arc::new(server.clone()),
        resolve,
        Arc::new(fs.clone()),
        tx,
        Arc::new(|| {}),
    );
    Rig { h, rx, server, fs }
}

fn next(rx: &Receiver<ServiceEvent>, f: impl Fn(&LspEvent) -> bool) -> LspEvent {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(ServiceEvent::Lsp(e)) if f(&e) => return e,
            Ok(_) => {}
            Err(_) => panic!("届かない"),
        }
    }
}

fn open(text: &str) -> LspOpen {
    LspOpen {
        doc: DocId(1),
        path: root().join("src").join("main.rs"),
        language: "rust",
        folder: None,
        version: 1,
        text: Text::from_str(text),
        command: None,
        init_options: None,
        snippets: true,
    }
}

#[test]
fn opens_syncs_and_reports_diagnostics() {
    let server = FakeLanguageServer::standard(|m| {
        if m.get("method").and_then(Value::as_str) == Some("textDocument/didChange") {
            let uri = m["params"]["textDocument"]["uri"].clone();
            // UTF-16 の位置: 「あ」の後ろの x (2 文字目)
            return Some(vec![json!({"jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {"uri": uri, "version": 2, "diagnostics": [
                    {"range": {"start": {"line": 1, "character": 1},
                               "end": {"line": 1, "character": 2}},
                     "severity": 2, "source": "rustc", "message": "unused\nmore"},
                    {"range": {"start": {"line": 0, "character": 0},
                               "end": {"line": 0, "character": 2}},
                     "message": "boom"}]}})]);
        }
        Some(Vec::new())
    });
    let r = rig(server, true);
    r.h.send(LspRequest::Open(Box::new(open("fn\nあy\n"))));
    next(
        &r.rx,
        |e| matches!(e, LspEvent::State { state: LspServerState::Running, docs } if docs == &[DocId(1)]),
    );
    // 渡した製品の名前と版で名乗る (ADR-0109)
    let product = Product::for_test();
    assert_eq!(
        r.server.received_method("initialize")[0]["params"]["clientInfo"],
        json!({"name": product.name, "version": product.version})
    );
    // 根の印 (Cargo.toml) のあるフォルダで起こす
    let spawned = r.server.spawned();
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].cwd.as_deref(), Some(root().as_path()));
    assert!(spawned[0].program.ends_with("rust-analyzer"));
    assert!(
        r.server
            .wait_for(|v| v.iter().any(|m| m["method"] == "textDocument/didOpen"))
    );
    let open_msg = &r.server.received_method("textDocument/didOpen")[0];
    assert_eq!(open_msg["params"]["textDocument"]["languageId"], "rust");
    assert_eq!(open_msg["params"]["textDocument"]["text"], "fn\nあy\n");
    // 増分で送る (y を x に)
    let old = Text::from_str("fn\nあy\n");
    let cs = ChangeSet::from_edits(&old, Origin::User, [Edit::new(6..7, "x")]);
    let mut new = old.clone();
    cs.apply(&mut new);
    r.h.send(LspRequest::Change {
        doc: DocId(1),
        version: 2,
        text: new,
        changes: cs,
    });
    let LspEvent::Diagnostics {
        doc,
        version,
        items,
    } = next(&r.rx, |e| matches!(e, LspEvent::Diagnostics { .. }))
    else {
        unreachable!()
    };
    assert_eq!((doc, version), (DocId(1), 2));
    let ch = &r.server.received_method("textDocument/didChange")[0]["params"];
    assert_eq!(ch["textDocument"]["version"], 2);
    assert_eq!(ch["contentChanges"][0]["text"], "x");
    assert_eq!(ch["contentChanges"][0]["range"]["start"]["character"], 1);
    // 位置の順に、バイトの範囲で
    assert_eq!(items[0].range, 0..2);
    assert_eq!(items[0].severity, DiagSeverity::Error);
    assert_eq!(items[1].range, 6..7);
    assert_eq!(items[1].severity, DiagSeverity::Warning);
    assert_eq!(items[1].message, "rustc: unused\nmore");
    // 保存と閉じる。最後の文書を閉じたら終える
    r.h.send(LspRequest::Save(DocId(1)));
    r.h.send(LspRequest::Close(DocId(1)));
    assert!(
        r.server
            .wait_for(|v| v.iter().any(|m| m["method"] == "exit"))
    );
    let methods: Vec<String> = r
        .server
        .received()
        .iter()
        .filter_map(|m| m["method"].as_str().map(str::to_string))
        .collect();
    let pos = |name: &str| methods.iter().position(|m| m == name).unwrap();
    assert!(pos("initialize") < pos("initialized"));
    assert!(pos("textDocument/didSave") < pos("textDocument/didClose"));
    assert!(pos("textDocument/didClose") < pos("shutdown"));
}

#[test]
fn diagnostics_of_closed_files_are_kept_and_listed() {
    let uri = |name: &str| evo_lsp::uri::path_to_uri(&root().join("src").join(name));
    let publish = move |name: &str, list: Value| {
        json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
               "params": {"uri": uri(name), "diagnostics": list}})
    };
    let at = |line: u32, ch: u32, message: &str| {
        json!({"range": {"start": {"line": line, "character": ch},
                         "end": {"line": line, "character": ch + 1}},
               "source": "rustc", "message": message})
    };
    let server = FakeLanguageServer::standard(move |m| {
        Some(match m.get("method").and_then(Value::as_str) {
            // `gone.rs` は読めない。`main.rs` は開いている
            Some("textDocument/didOpen") => vec![
                publish("lib.rs", json!([at(1, 1, "boom\nmore"), at(0, 0, "first")])),
                publish("gone.rs", json!([at(3, 2, "lost")])),
                publish("fixed.rs", json!([at(0, 0, "old")])),
                publish("fixed.rs", json!([])),
                publish("main.rs", json!([at(0, 0, "open")])),
            ],
            Some("textDocument/didSave") => return None,
            _ => Vec::new(),
        })
    });
    let r = rig(server, true);
    r.fs.put(root().join("src").join("lib.rs"), "fn\nあx\n".as_bytes());
    r.h.send(LspRequest::Open(Box::new(open("fn\n"))));
    next(&r.rx, |e| matches!(e, LspEvent::Diagnostics { .. }));
    let ask = || {
        r.h.send(LspRequest::Published);
        match next(&r.rx, |e| matches!(e, LspEvent::Published { .. })) {
            LspEvent::Published { files, capped } => {
                assert!(!capped);
                files
            }
            _ => unreachable!(),
        }
    };
    let hit = |line: usize, column: usize, preview: &str| Hit {
        line,
        column,
        preview: preview.into(),
    };
    let expected = [
        FileHits {
            path: root().join("src").join("gone.rs"),
            hits: vec![hit(3, 0, "E rustc: lost")],
        },
        // 桁はバイトで返す
        FileHits {
            path: root().join("src").join("lib.rs"),
            hits: vec![hit(0, 0, "E rustc: first"), hit(1, 3, "E rustc: boom")],
        },
    ];
    assert_eq!(ask(), expected);
    // 落ちたら、古い診断は残さない (起こし直した後の didOpen で届くまでの間)
    r.h.send(LspRequest::Save(DocId(1)));
    next(&r.rx, |e| matches!(e, LspEvent::Crashed { .. }));
    r.h.send(LspRequest::Stop(Some(DocId(1))));
    next(&r.rx, |e| {
        matches!(
            e,
            LspEvent::State {
                state: LspServerState::Stopped,
                ..
            }
        )
    });
    assert_eq!(ask(), []);
}

#[test]
fn published_diagnostics_are_capped() {
    let d = |n: usize| {
        let at = evo_lsp::Position {
            line: 0,
            character: 0,
        };
        let one = protocol::Diagnostic {
            range: evo_lsp::Range { start: at, end: at },
            severity: Severity::Error,
            message: "x".into(),
            source: None,
        };
        vec![one; n]
    };
    let mut p = Published::default();
    for i in 0..MAX_PUBLISHED_FILES {
        p.put(PathBuf::from(format!("{i}")), &d(1));
    }
    assert!(!p.dropped);
    p.put(PathBuf::from("more"), &d(1));
    assert!(p.dropped && !p.files.contains_key(Path::new("more")));
    // 入れ替えと、空にすることはできる
    p.put(PathBuf::from("0"), &d(3));
    p.put(PathBuf::from("1"), &[]);
    assert_eq!(
        (p.files.len(), p.count),
        (MAX_PUBLISHED_FILES - 1, MAX_PUBLISHED_FILES + 1)
    );
}

#[test]
fn missing_server_is_reported_and_detached() {
    let r = rig(FakeLanguageServer::standard(|_| Some(Vec::new())), false);
    r.h.send(LspRequest::Open(Box::new(open("fn main() {}\n"))));
    let e = next(&r.rx, |e| matches!(e, LspEvent::Missing { .. }));
    assert_eq!(
        e,
        LspEvent::Missing {
            language: "rust".into(),
            program: "rust-analyzer".into()
        }
    );
    next(&r.rx, |e| *e == LspEvent::Detached(DocId(1)));
    // 組み込みの表にない言語は、知らせずに外す
    let mut o = open("x");
    o.language = "ini";
    r.h.send(LspRequest::Open(Box::new(o)));
    next(&r.rx, |e| *e == LspEvent::Detached(DocId(1)));
    assert!(r.server.spawned().is_empty());
}

#[test]
fn server_that_quits_before_initialize_is_not_restarted() {
    let quits = || FakeLanguageServer::new(Arc::new(|_: &Value| None));
    let run = |stderr: &str, code: i32| {
        let server = quits();
        server.set_exit(stderr, code);
        let r = rig(server, true);
        r.h.send(LspRequest::Open(Box::new(open("a\n"))));
        let e = next(&r.rx, |e| {
            matches!(e, LspEvent::NotStarted { .. } | LspEvent::Crashed { .. })
        });
        next(&r.rx, |e| {
            matches!(
                e,
                LspEvent::State {
                    state: LspServerState::Stopped,
                    ..
                }
            )
        });
        assert_eq!(r.server.spawned().len(), 1);
        e
    };
    // rustup の中継用だけがあり、本体がない
    let e = run(
        "error: Unknown binary 'rust-analyzer.exe' in official toolchain 'stable-x86_64-pc-windows-msvc'.\n",
        1,
    );
    let LspEvent::NotStarted { code, fix, .. } = e else {
        panic!("{e:?}")
    };
    assert_eq!(code, Some(1));
    assert_eq!(
        fix.as_deref(),
        Some("rustup component add rust-analyzer --toolchain stable-x86_64-pc-windows-msvc")
    );
    // ほかのわけ
    assert_eq!(
        run("\nstarting\nError: no config\n", 3),
        LspEvent::NotStarted {
            language: "rust".into(),
            code: Some(3),
            reason: Some("Error: no config".into()),
            fix: None,
        }
    );
    assert_eq!(
        run("", 0),
        LspEvent::NotStarted {
            language: "rust".into(),
            code: Some(0),
            reason: None,
            fix: None,
        }
    );
}

#[test]
fn crashed_server_is_restarted_up_to_the_limit() {
    // 本文の変更を受けたら落ちる
    let server = FakeLanguageServer::standard(|m| {
        if m.get("method").and_then(Value::as_str) == Some("textDocument/didChange") {
            return None;
        }
        Some(Vec::new())
    });
    let r = rig(server, true);
    r.h.send(LspRequest::Open(Box::new(open("a\n"))));
    // 落ちるたびに起こし直す。3分に3回を超えたらやめる
    for round in 1..=4u64 {
        next(&r.rx, |e| {
            matches!(
                e,
                LspEvent::State {
                    state: LspServerState::Running,
                    ..
                }
            )
        });
        let old = Text::from_str("a\n");
        let cs = ChangeSet::from_edits(&old, Origin::User, [Edit::new(0..0, "b")]);
        r.h.send(LspRequest::Change {
            doc: DocId(1),
            version: round + 1,
            text: Text::from_str("ba\n"),
            changes: cs,
        });
        let e = next(&r.rx, |e| matches!(e, LspEvent::Crashed { .. }));
        assert_eq!(
            e,
            LspEvent::Crashed {
                language: "rust".into(),
                gave_up: round == 4
            }
        );
    }
    next(&r.rx, |e| {
        matches!(
            e,
            LspEvent::State {
                state: LspServerState::Stopped,
                ..
            }
        )
    });
    assert_eq!(r.server.spawned().len(), 4);
    // 手で起こし直せる
    r.h.send(LspRequest::Restart {
        doc: Some(DocId(1)),
        snippets: false,
    });
    next(&r.rx, |e| {
        matches!(
            e,
            LspEvent::State {
                state: LspServerState::Running,
                ..
            }
        )
    });
    assert_eq!(r.server.spawned().len(), 5);
    // スニペットを使えると伝えるかは、起こし直したときの設定に従う
    let told: Vec<bool> = r
        .server
        .received_method("initialize")
        .iter()
        .filter_map(|m| {
            let item = &m["params"]["capabilities"]["textDocument"]["completion"]["completionItem"];
            item["snippetSupport"].as_bool()
        })
        .collect();
    assert_eq!(told, [true, true, true, true, false]);
    r.h.send(LspRequest::Status);
    let LspEvent::Status(list) = next(&r.rx, |e| matches!(e, LspEvent::Status(_))) else {
        unreachable!()
    };
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].crashes, 4);
    assert_eq!(list[0].state, LspServerState::Running);
}

fn answer(rx: &Receiver<ServiceEvent>, id: u64) -> LspAnswer {
    match next(
        rx,
        |e| matches!(e, LspEvent::Answer { id: i, .. } if *i == id),
    ) {
        LspEvent::Answer { answer, .. } => answer,
        _ => unreachable!(),
    }
}

#[test]
fn queries_are_answered_in_byte_positions() {
    let other = root().join("src").join("lib.rs");
    let other_uri = evo_lsp::uri::path_to_uri(&other);
    let server = FakeLanguageServer::standard(move |m| {
        let id = m["id"].clone();
        let uri = m["params"]["textDocument"]["uri"].clone();
        let r = |l: u32, a: u32, b: u32| json!({"start": {"line": l, "character": a}, "end": {"line": l, "character": b}});
        let result = match m.get("method").and_then(Value::as_str) {
            Some("textDocument/completion") => json!({"isIncomplete": true, "items": [
                {"label": "foo_bar", "detail": "fn()", "insertTextFormat": 2,
                 "textEdit": {"range": r(1, 1, 3), "newText": "foo_bar($1)"},
                 "additionalTextEdits": [{"range": r(0, 0, 0), "newText": "use x;\n"}]},
                {"label": "fob"}]}),
            Some("textDocument/hover") => {
                json!({"contents": {"kind": "markdown", "value": "```rust\nfn a()\n```"}})
            }
            Some("textDocument/definition") => {
                json!([{"uri": other_uri.clone(), "range": r(1, 3, 4)}])
            }
            Some("textDocument/implementation") => {
                json!([{"uri": uri.clone(), "range": r(1, 1, 3)}])
            }
            Some("textDocument/typeDefinition") => {
                json!({"uri": other_uri.clone(), "range": r(0, 0, 1)})
            }
            Some("textDocument/references") => json!([
                {"uri": uri.clone(), "range": r(1, 1, 3)},
                {"uri": other_uri.clone(), "range": r(0, 0, 1)}]),
            Some("textDocument/rename") => json!({"changes": {
                uri.as_str().unwrap_or_default(): [{"range": r(1, 1, 3), "newText": "zz"}],
                other_uri.as_str(): [{"range": r(1, 3, 4), "newText": "zz"},
                                     {"range": r(0, 0, 1), "newText": "zz"}]}}),
            _ => return Some(Vec::new()),
        };
        Some(vec![json!({"jsonrpc": "2.0", "id": id, "result": result})])
    });
    let r = rig(server, true);
    r.fs.put(&other, "a\nfn x() {}\n".as_bytes());
    // 「あ」は UTF-16 で1文字、UTF-8 で3バイト
    r.h.send(LspRequest::Open(Box::new(open("fn\nあfo\n"))));
    let e = next(&r.rx, |e| matches!(e, LspEvent::Triggers { .. }));
    assert_eq!(
        e,
        LspEvent::Triggers {
            docs: vec![DocId(1)],
            chars: vec!['.'],
            signature: Vec::new(),
        }
    );
    let ask = |id: u64, kind: LspQuery| {
        r.h.send(LspRequest::Query {
            id,
            doc: DocId(1),
            version: 1,
            pos: 8,
            kind,
        });
    };
    ask(1, LspQuery::Completion { trigger: None });
    let LspAnswer::Completion { items, incomplete } = answer(&r.rx, 1) else {
        panic!("補完の答え");
    };
    assert!(incomplete);
    // 並びは sortText (なければ見出し) の順
    assert_eq!(items[0].label, "fob");
    let items = [items[1].clone(), items[0].clone()];
    assert_eq!(items[0].range, 6..8);
    // スニペットは、印の付いたまま Core に渡す
    assert_eq!(items[0].insert, "foo_bar($1)");
    assert!(items[0].snippet && !items[1].snippet);
    assert_eq!(items[0].extra, vec![(0..0, "use x;\n".to_string())]);
    // 範囲のない候補は、カーソルの前の名前を置き換える (「あ」も名前の文字)
    assert_eq!(items[1].range, 3..8);
    let ctx = &r.server.received_method("textDocument/completion")[0]["params"]["context"];
    assert_eq!(ctx["triggerKind"], 1);
    ask(2, LspQuery::Hover);
    assert_eq!(
        answer(&r.rx, 2),
        LspAnswer::Hover(Some("```rust\nfn a()\n```".into()))
    );
    ask(3, LspQuery::Definition);
    assert_eq!(
        answer(&r.rx, 3),
        LspAnswer::Locations(vec![LspLocation {
            path: other.clone(),
            line: 1,
            column: 3,
            preview: "fn x() {}".into(),
        }])
    );
    ask(4, LspQuery::References);
    let LspAnswer::Locations(list) = answer(&r.rx, 4) else {
        panic!("参照の答え");
    };
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].line, list[0].column), (1, 3));
    assert_eq!(list[0].preview, "あfo");
    for (id, kind, path, at) in [
        (
            6,
            LspQuery::Implementation,
            root().join("src").join("main.rs"),
            (1, 3),
        ),
        (7, LspQuery::TypeDefinition, other.clone(), (0, 0)),
    ] {
        ask(id, kind);
        let LspAnswer::Locations(list) = answer(&r.rx, id) else {
            panic!("場所の答え");
        };
        assert_eq!((list[0].line, list[0].column), at);
        assert!(evo_core::paths::same(&list[0].path, &path), "{list:?}");
    }
    ask(5, LspQuery::Rename("zz".into()));
    let LspAnswer::Rename(mut files) = answer(&r.rx, 5) else {
        panic!("名前の変更の答え");
    };
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let lib = &files[0];
    assert_eq!(lib.path, other);
    assert_eq!(lib.doc, None);
    assert_eq!(lib.edits.len(), 2);
    assert_eq!(lib.edits[0].range, 0..1);
    assert_eq!(lib.edits[0].old, "a");
    assert_eq!(lib.edits[1].range, 5..6);
    assert_eq!(lib.edits[1].before, "fn x() {}");
    assert_eq!(lib.edits[1].after, "fn zz() {}");
    let main = &files[1];
    assert_eq!(main.doc, Some((DocId(1), 1)));
    assert_eq!(main.edits[0].range, 6..8);
    assert_eq!(main.edits[0].after, "あzz");
    // 取り消し
    r.h.send(LspRequest::Cancel(9));
}

/// 言語サーバーがあるかは、起動せずに調べる (06 §6.6)。
#[test]
fn finding_a_server_does_not_start_it() {
    for found in [true, false] {
        let r = rig(FakeLanguageServer::standard(|_| Some(Vec::new())), found);
        for (doc, language, command) in [
            (1, "powershell", None),
            (2, "php", None),
            (3, "powershell", Some("pwsh-ls".to_string())),
        ] {
            r.h.send(LspRequest::Find {
                doc: DocId(doc),
                language,
                command,
            });
        }
        r.h.send(LspRequest::Status);
        let mut got = Vec::new();
        loop {
            match next(&r.rx, |_| true) {
                LspEvent::Found(d) => got.push(d.0),
                LspEvent::Status(list) => {
                    assert!(list.is_empty(), "起動した");
                    break;
                }
                e => panic!("{e:?}"),
            }
        }
        assert_eq!(got, if found { vec![2, 3] } else { vec![] });
    }
}

/// 候補が多すぎるときは、打った文字に合うものを残す。言語サーバーがやめた答えは `Dropped` にする
/// (ADR-0093)。
#[test]
fn many_completions_keep_the_matching_ones() {
    let server = FakeLanguageServer::standard(|m| {
        if m["method"] != "textDocument/completion" {
            return Some(Vec::new());
        }
        let id = m["id"].clone();
        if m["params"]["position"]["character"] == 0 {
            return Some(vec![json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32801, "message": "content modified"}})]);
        }
        let mut items: Vec<Value> = (0..1500)
            .map(|i| json!({"label": format!("a{i}")}))
            .collect();
        items.push(json!({"label": "xfo", "documentation": {"kind": "markdown", "value": "x"}}));
        items.push(json!({"label": "zfoo"}));
        items.push(json!({"label": "zz"}));
        items.push(json!({"label": "Foo", "textEdit": {"newText": "Foo",
            "insert": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 2}},
            "replace": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 3}}}}));
        Some(vec![
            json!({"jsonrpc": "2.0", "id": id, "result": {"items": items, "isIncomplete": false}}),
        ])
    });
    let r = rig(server, true);
    r.h.send(LspRequest::Open(Box::new(open("fn\nfo\n"))));
    next(&r.rx, |e| matches!(e, LspEvent::Triggers { .. }));
    let ask = |id: u64, pos: usize| {
        r.h.send(LspRequest::Query {
            id,
            doc: DocId(1),
            version: 1,
            pos,
            kind: LspQuery::Completion { trigger: None },
        });
    };
    ask(1, 5);
    let LspAnswer::Completion { items, incomplete } = answer(&r.rx, 1) else {
        panic!("補完の答え");
    };
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["Foo", "xfo", "zfoo"]);
    assert_eq!(items[0].range, 3..5);
    assert!(incomplete, "減らしたら、続けて打ったときに尋ね直す");
    ask(2, 3);
    assert_eq!(answer(&r.rx, 2), LspAnswer::Dropped);
}

/// 言語サーバーが「中身が変わった」と断ったら、本文が同じなら送り直す (04 §11.2)。
#[test]
fn content_modified_is_asked_again() {
    let hovers = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = hovers.clone();
    let server = FakeLanguageServer::standard(move |m| {
        if m["method"] != "textDocument/hover" {
            return Some(Vec::new());
        }
        let id = m["id"].clone();
        let refuse = m["params"]["position"]["line"] == 1
            || n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 2;
        Some(vec![if refuse {
            json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32801, "message": "content modified"}})
        } else {
            json!({"jsonrpc": "2.0", "id": id, "result": {"contents": "ok"}})
        }])
    });
    let r = rig(server, true);
    r.h.send(LspRequest::Open(Box::new(open("fn\nfo\n"))));
    next(&r.rx, |e| matches!(e, LspEvent::Triggers { .. }));
    let ask = |id: u64, pos: usize| {
        r.h.send(LspRequest::Query {
            id,
            doc: DocId(1),
            version: 1,
            pos,
            kind: LspQuery::Hover,
        });
        answer(&r.rx, id)
    };
    std::assert_matches!(ask(1, 0), LspAnswer::Hover(Some(t)) if t.contains("ok"));
    // 断られ続けたら、知らせる
    std::assert_matches!(ask(2, 4), LspAnswer::Failed(_));
}

/// 本物の rust-analyzer (09 §4、04 §11.4)。入っていなければ飛ばす。
/// リポジトリの rust-toolchain.toml の版のものを使う (`rustup which`)。
fn real_rust_analyzer() -> Option<PathBuf> {
    let dir = env!("CARGO_MANIFEST_DIR");
    let out = std::process::Command::new("rustup")
        .args(["which", "rust-analyzer"])
        .current_dir(dir)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .or_else(|| {
            evo_platform::find_program(
                std::ffi::OsStr::new("rust-analyzer"),
                std::env::var_os("PATH").as_deref(),
            )
        })?;
    std::process::Command::new(&out)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|_| out)
}

/// 本物の rust-analyzer で開いた、小さなクレート。
struct Real {
    h: LspHandle,
    rx: Receiver<ServiceEvent>,
    base: PathBuf,
    main: PathBuf,
}

impl Real {
    /// `text` を main.rs にして開く。rust-analyzer がなければ `None`。
    fn open(name: &str, text: &str) -> Option<Self> {
        let Some(ra) = real_rust_analyzer() else {
            eprintln!("rust-analyzer がないので飛ばす");
            return None;
        };
        let base = std::env::var_os("EVO_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("evo-real-ra-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("src")).unwrap();
        let base = std::path::absolute(&base).unwrap();
        std::fs::write(
            base.join("Cargo.toml"),
            "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        let main = base.join("src").join("main.rs");
        std::fs::write(&main, text).unwrap();
        let (tx, rx) = channel();
        let resolve: Resolver = Arc::new(move |_: &str| Some(ra.clone()));
        let h = LspHandle::spawn(
            Product::for_test(),
            Arc::new(evo_platform::OsProcessSpawner::new()),
            resolve,
            Arc::new(evo_platform::OsFs::new()),
            tx,
            Arc::new(|| {}),
        );
        h.send(LspRequest::Open(Box::new(LspOpen {
            doc: DocId(1),
            path: main.clone(),
            language: "rust",
            folder: Some(base.clone()),
            version: 1,
            text: Text::from_str(text),
            command: None,
            init_options: Some(
                json!({"checkOnSave": false, "cachePriming": {"enable": false}}).to_string(),
            ),
            snippets: false,
        })));
        Some(Self { h, rx, base, main })
    }

    fn wait(&self, f: &dyn Fn(&LspEvent) -> bool) -> Option<LspEvent> {
        let end = Instant::now() + Duration::from_secs(120);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match self.rx.recv_timeout(left) {
                Ok(ServiceEvent::Lsp(e)) if f(&e) => return Some(e),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        None
    }

    fn ask(&self, id: u64, pos: usize, kind: LspQuery) -> LspAnswer {
        self.h.send(LspRequest::Query {
            id,
            doc: DocId(1),
            version: 1,
            pos,
            kind,
        });
        match self.wait(&|e| matches!(e, LspEvent::Answer { id: i, .. } if *i == id)) {
            Some(LspEvent::Answer { answer, .. }) => answer,
            _ => panic!("答えが届かない"),
        }
    }

    /// 読み込みが済むまで尋ね直す。
    fn ask_until(
        &self,
        id: &mut u64,
        pos: usize,
        kind: LspQuery,
        ready: impl Fn(&LspAnswer) -> bool,
    ) -> LspAnswer {
        for _ in 0..60 {
            *id += 1;
            let a = self.ask(*id, pos, kind.clone());
            if ready(&a) {
                return a;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        panic!("読み込みが済まない: {kind:?}");
    }

    fn close(self) {
        drop(self.h);
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn real_rust_analyzer_diagnoses_finds_and_renames() {
    let text = "fn helper() -> i32 {\n    1\n}\n\nfn main() {\n    let v = helper();\n    let _ = v;\n}\n\nfn broken() {\n    let = 1;\n}\n";
    let Some(r) = Real::open("main", text) else {
        return;
    };
    // 構文の誤りの診断
    let d = r.wait(&|e| matches!(e, LspEvent::Diagnostics { items, .. } if !items.is_empty()));
    let Some(LspEvent::Diagnostics { items, .. }) = d else {
        panic!("診断が届かない");
    };
    let line_of = |b: usize| text[..b].matches('\n').count();
    assert!(
        items.iter().any(|x| line_of(x.range.start) == 10),
        "{items:?}"
    );
    // 定義へ移動
    let call = text.rfind("helper()").unwrap() + 2;
    let mut id = 0;
    let found = r.ask_until(
        &mut id,
        call,
        LspQuery::Definition,
        |a| matches!(a, LspAnswer::Locations(l) if !l.is_empty()),
    );
    let LspAnswer::Locations(list) = found else {
        unreachable!()
    };
    assert_eq!((list[0].line, list[0].column), (0, 3));
    assert!(evo_core::paths::same(&list[0].path, &r.main), "{list:?}");
    // 名前の変更
    let LspAnswer::Rename(files) = r.ask(id + 1, call, LspQuery::Rename("helper2".into())) else {
        panic!("名前の変更の答え");
    };
    let edits: usize = files.iter().map(|f| f.edits.len()).sum();
    assert_eq!(edits, 2, "{files:?}");
    assert!(files[0].edits.iter().all(|e| e.old == "helper"));
    r.close();
}

/// 実装と型の定義 (04 §11.3、ADR-0103)。
#[test]
fn real_rust_analyzer_goes_to_implementations_and_types() {
    let text = "trait Shape {\n    fn area(&self) -> i32;\n}\n\nstruct Square;\n\nimpl Shape for Square {\n    fn area(&self) -> i32 {\n        1\n    }\n}\n\nfn main() {\n    let s = Square;\n    s.area();\n}\n";
    let Some(r) = Real::open("goto", text) else {
        return;
    };
    let mut id = 0;
    let mut first = |pos: usize, kind: LspQuery| {
        let found = r.ask_until(
            &mut id,
            pos,
            kind,
            |a| matches!(a, LspAnswer::Locations(l) if !l.is_empty()),
        );
        match found {
            LspAnswer::Locations(l) => (l.len(), l[0].line, l[0].column),
            _ => unreachable!(),
        }
    };
    let method = text.find("area").unwrap();
    assert_eq!(first(method, LspQuery::Implementation), (1, 7, 7));
    let var = text.find("s.area").unwrap();
    assert_eq!(first(var, LspQuery::TypeDefinition), (1, 4, 7));
    r.close();
}

/// 整形、コードアクション、引数の案内、シンボル (04 §11.3.1、ADR-0094)。
#[test]
fn real_rust_analyzer_formats_fixes_and_lists_symbols() {
    let text = "fn add(left: i32, right: i32) -> i32 {\n  left+right\n}\n\nstruct Point {\n    x: i32,\n}\n\nfn main() {\n    let p = add(1, 2);\n    let q = std::collections::HashMap::<i32, i32>::new();\n}\n";
    let Some(r) = Real::open("coding", text) else {
        return;
    };
    let mut id = 0;
    let call = text.find("(1, 2)").unwrap();
    let sig = LspQuery::Signature {
        trigger: None,
        again: false,
    };
    let LspAnswer::Signature { list, index } = r.ask_until(
        &mut id,
        call + 4,
        sig,
        |a| matches!(a, LspAnswer::Signature { list, .. } if !list.is_empty()),
    ) else {
        unreachable!()
    };
    let s = &list[index];
    assert_eq!(&s.label[s.active.clone().unwrap()], "right: i32");
    id += 1;
    let whole = LspQuery::Format {
        range: None,
        width: 4,
        spaces: true,
    };
    let LspAnswer::Format(edits) = r.ask(id, 0, whole) else {
        panic!("整形の答え");
    };
    let mut new = text.to_string();
    for (range, t) in edits.iter().rev() {
        new.replace_range(range.clone(), t);
    }
    assert!(new.contains("\n    left + right\n"), "{new}");
    // `HashMap` を use にまとめる提案
    id += 1;
    let at = text.find("HashMap").unwrap() + 2;
    let kind = LspQuery::CodeActions {
        range: at..at,
        only: None,
    };
    // 標準ライブラリの読み込みが済むまでは、提案が空のことがある
    let title = |a: &LspCodeAction| a.title.to_lowercase().contains("qualified path");
    let LspAnswer::CodeActions(actions) = r.ask_until(
        &mut id,
        at,
        kind,
        |a| matches!(a, LspAnswer::CodeActions(l) if l.iter().any(title)),
    ) else {
        unreachable!()
    };
    let a = actions.iter().find(|a| title(a)).unwrap();
    id += 1;
    let LspAnswer::Action { files, .. } = r.ask(id, at, LspQuery::Action(a.raw.clone())) else {
        panic!("提案の中身");
    };
    assert_eq!(files.len(), 1);
    assert!(
        files[0].edits.iter().any(|e| e.text.contains("use std::")),
        "{files:?}"
    );
    id += 1;
    let LspAnswer::DocumentSymbols(list) = r.ask(id, 0, LspQuery::DocumentSymbols) else {
        panic!("シンボルの答え");
    };
    let names: Vec<_> = list.iter().map(|s| (s.name.as_str(), s.depth)).collect();
    assert_eq!(names, [("add", 0), ("Point", 0), ("x", 1), ("main", 0)]);
    // プロジェクトのシンボル。関数も見つかる
    for name in ["Point", "add"] {
        r.ask_until(
            &mut id,
            0,
            LspQuery::WorkspaceSymbols(name.into()),
            |a| matches!(a, LspAnswer::WorkspaceSymbols(l) if l.iter().any(|s| s.name == name)),
        );
    }
    r.close();
}

/// 整形、コードアクション、引数の案内、シンボルの送りと読み取り (04 §11.3.1、ADR-0094)。
#[test]
fn coding_queries_round_trip() {
    let other = root().join("src").join("lib.rs");
    let other_uri = evo_lsp::uri::path_to_uri(&other);
    let main_uri = evo_lsp::uri::path_to_uri(&root().join("src").join("main.rs"));
    let r = |l: u32, a: u32, b: u32| json!({"start": {"line": l, "character": a}, "end": {"line": l, "character": b}});
    let server = FakeLanguageServer::new(Arc::new(move |m: &Value| {
        let edit = |t: &str| json!({"changes": {main_uri.as_str(): [{"range": r(1, 1, 2), "newText": t}]}});
        let result = match m.get("method").and_then(Value::as_str) {
            Some("initialize") => json!({"capabilities": {
                "textDocumentSync": 2,
                "documentFormattingProvider": true,
                "documentRangeFormattingProvider": {},
                "codeActionProvider": {"resolveProvider": true},
                "signatureHelpProvider": {"triggerCharacters": ["("], "retriggerCharacters": [","]},
                "documentSymbolProvider": true,
                "workspaceSymbolProvider": true}}),
            Some("textDocument/formatting" | "textDocument/rangeFormatting") => {
                json!([{"range": r(1, 0, 1), "newText": "  あ"}])
            }
            Some("textDocument/codeAction") => json!([
                {"title": "fix", "kind": "quickfix", "data": 7},
                {"title": "sort", "kind": "source.organizeImports", "edit": edit("s")},
                {"title": "run", "command": "do.it", "arguments": [1]}]),
            Some("codeAction/resolve") => {
                let mut a = m["params"].clone();
                a["edit"] = edit("z");
                a
            }
            Some("workspace/executeCommand") => {
                // 答える前に、2つの編集を求める (2つ目はファイルの作成なので受けない)
                return Some(vec![
                    json!({"jsonrpc": "2.0", "id": "e1", "method": "workspace/applyEdit",
                        "params": {"edit": edit("w")}}),
                    json!({"jsonrpc": "2.0", "id": "e2", "method": "workspace/applyEdit",
                        "params": {"edit": {"documentChanges": [{"kind": "create", "uri": other_uri.clone()}]}}}),
                ]);
            }
            Some("textDocument/signatureHelp") => json!({"signatures": [
                {"label": "f(あ, b)", "parameters": [{"label": [2, 3]}, {"label": "b"}]}],
                "activeParameter": 0}),
            Some("textDocument/documentSymbol") => json!([
                {"name": "a", "kind": 12, "range": r(0, 0, 2), "selectionRange": r(0, 1, 2)}]),
            Some("workspace/symbol") => json!([
                {"name": "b", "kind": 23, "location": {"uri": other_uri.clone(), "range": r(1, 1, 2)}}]),
            _ => return Some(Vec::new()),
        };
        Some(vec![
            json!({"jsonrpc": "2.0", "id": m["id"], "result": result}),
        ])
    }));
    let g = rig(server, true);
    g.fs.put(&other, "a\nあb\n".as_bytes());
    g.h.send(LspRequest::Open(Box::new(open("fn\nあfo\n"))));
    let LspEvent::Triggers { signature, .. } =
        next(&g.rx, |e| matches!(e, LspEvent::Triggers { .. }))
    else {
        unreachable!()
    };
    assert_eq!(signature, ['(', ',']);
    let send = |id: u64, kind: LspQuery| {
        g.h.send(LspRequest::Query {
            id,
            doc: DocId(1),
            version: 1,
            pos: 6,
            kind,
        });
    };
    let ask = |id: u64, kind: LspQuery| {
        send(id, kind);
        answer(&g.rx, id)
    };
    let format = |range| LspQuery::Format {
        range,
        width: 2,
        spaces: true,
    };
    let want = LspAnswer::Format(vec![(3..6, "  あ".into())]);
    assert_eq!(ask(1, format(None)), want);
    assert_eq!(ask(2, format(Some(3..7))), want);
    let sent = &g.server.received_method("textDocument/rangeFormatting")[0]["params"];
    assert_eq!(
        sent["range"],
        json!({"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 2}})
    );
    assert_eq!(sent["options"]["tabSize"], 2);
    assert_eq!(sent["options"]["insertSpaces"], true);
    let actions = |only| LspQuery::CodeActions { range: 6..7, only };
    let LspAnswer::CodeActions(list) = ask(3, actions(Some("source.organizeImports"))) else {
        panic!("提案の答え");
    };
    assert_eq!(list.len(), 1);
    let LspAnswer::CodeActions(list) = ask(4, actions(None)) else {
        panic!("提案の答え");
    };
    let texts = |a: LspAnswer| match a {
        LspAnswer::Action { files, command } => (
            files
                .iter()
                .flat_map(|f| f.edits.iter().map(|e| e.text.clone()))
                .collect::<Vec<_>>(),
            command,
        ),
        a => panic!("{a:?}"),
    };
    // 中身のないものだけ、言語サーバーに尋ねる
    let (edits, _) = texts(ask(5, LspQuery::Action(list[0].raw.clone())));
    assert_eq!(edits, ["z"]);
    let (edits, _) = texts(ask(6, LspQuery::Action(list[1].raw.clone())));
    assert_eq!(edits, ["s"]);
    let resolves = g.server.received_method("codeAction/resolve");
    assert_eq!(resolves.len(), 1);
    assert_eq!(resolves[0]["params"]["data"], 7);
    let (edits, command) = texts(ask(7, LspQuery::Action(list[2].raw.clone())));
    assert!(edits.is_empty());
    send(8, LspQuery::Execute(command.expect("コマンド")));
    let LspEvent::ApplyEdit {
        token,
        query,
        files,
    } = next(&g.rx, |e| matches!(e, LspEvent::ApplyEdit { .. }))
    else {
        unreachable!()
    };
    assert_eq!(query, 8);
    assert_eq!(files[0].edits[0].range, 6..7);
    g.h.send(LspRequest::EditApplied {
        token,
        applied: true,
    });
    let reply = |v: &[Value], id: &str| {
        v.iter()
            .find(|m| m["id"] == id && m.get("result").is_some())
            .map(|m| m["result"]["applied"].clone())
    };
    assert!(
        g.server
            .wait_for(|v| reply(v, "e1").is_some() && reply(v, "e2").is_some())
    );
    let got = g.server.received();
    assert_eq!(reply(&got, "e1"), Some(json!(true)));
    assert_eq!(reply(&got, "e2"), Some(json!(false)));
    let run = &g.server.received_method("workspace/executeCommand")[0]["params"];
    assert_eq!(run["command"], "do.it");
    assert_eq!(run["arguments"], json!([1]));
    let sig = LspQuery::Signature {
        trigger: Some('('),
        again: false,
    };
    let LspAnswer::Signature { list, .. } = ask(9, sig) else {
        panic!("引数の案内の答え");
    };
    assert_eq!(list[0].active, Some(2..5));
    let LspAnswer::DocumentSymbols(list) = ask(10, LspQuery::DocumentSymbols) else {
        panic!("シンボルの答え");
    };
    assert_eq!((list[0].pos, list[0].range.clone()), (1, 0..2));
    let LspAnswer::WorkspaceSymbols(list) = ask(11, LspQuery::WorkspaceSymbols("b".into())) else {
        panic!("シンボルの答え");
    };
    let s = &list[0];
    let at = LspQuery::SymbolLocation {
        path: s.path.clone(),
        line: s.line,
        character: s.character,
    };
    let LspAnswer::Locations(list) = ask(12, at) else {
        panic!("位置の答え");
    };
    assert_eq!((list[0].line, list[0].column), (1, 3));
}

/// 言語サーバーが入力を読まなくなっても、係は依頼を受け続け、エディタの終了を待たせない (ADR-0092)。
#[test]
fn a_stuck_server_does_not_hold_the_exit() {
    let (release, wait) = channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let server = FakeLanguageServer::standard(move |m| {
        if m.get("method").and_then(Value::as_str) == Some("textDocument/didOpen") {
            let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(30));
            return None;
        }
        Some(Vec::new())
    });
    let r = rig(server, true);
    // 管に入りきらない大きさ
    let mut o = open(&"fn a() {}\n".repeat(100_000));
    r.h.send(LspRequest::Open(Box::new(o.clone())));
    assert!(r.server.wait_for(|m| {
        m.iter()
            .any(|v| v["method"] == json!("textDocument/didOpen"))
    }));
    o.doc = DocId(2);
    o.path = root().join("src").join("b.rs");
    r.h.send(LspRequest::Open(Box::new(o)));
    r.h.send(LspRequest::Status);
    next(&r.rx, |e| matches!(e, LspEvent::Status(_)));
    let begin = Instant::now();
    drop(r.h);
    assert!(begin.elapsed() < HANDLE_WAIT + Duration::from_secs(1));
    let _ = release.send(());
}

/// 起こし直すと要求の番号が 1 に戻るので、前の問い合わせは終えて、答えを取り違えない。
#[test]
fn restart_ends_waiting_queries() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let n = AtomicUsize::new(0);
    // 1回目の hover には答えない
    let server = FakeLanguageServer::standard(move |m| {
        if m.get("method").and_then(Value::as_str) == Some("textDocument/hover")
            && n.fetch_add(1, Ordering::SeqCst) > 0
        {
            return Some(vec![json!({"jsonrpc": "2.0", "id": m["id"].clone(),
                "result": {"contents": "hi"}})]);
        }
        Some(Vec::new())
    });
    let r = rig(server, true);
    r.h.send(LspRequest::Open(Box::new(open("fn\n"))));
    let running = || {
        next(&r.rx, |e| {
            matches!(
                e,
                LspEvent::State {
                    state: LspServerState::Running,
                    ..
                }
            )
        })
    };
    running();
    let ask = |id| {
        r.h.send(LspRequest::Query {
            id,
            doc: DocId(1),
            version: 1,
            pos: 0,
            kind: LspQuery::Hover,
        });
    };
    let any = || match next(&r.rx, |e| matches!(e, LspEvent::Answer { .. })) {
        LspEvent::Answer { id, answer } => (id, answer),
        _ => unreachable!(),
    };
    ask(1);
    assert!(
        r.server
            .wait_for(|v| v.iter().any(|m| m["method"] == "textDocument/hover"))
    );
    r.h.send(LspRequest::Restart {
        doc: None,
        snippets: true,
    });
    let (id, a) = any();
    assert!(id == 1 && matches!(a, LspAnswer::Failed(_)), "{id} {a:?}");
    running();
    ask(2);
    let (id, a) = any();
    assert!(id == 2 && matches!(a, LspAnswer::Hover(_)), "{id} {a:?}");
}

/// 前の本文についての診断は、新しい本文に当てない。
#[test]
fn diagnostics_for_an_older_text_are_skipped() {
    let server = FakeLanguageServer::standard(|m| {
        if m.get("method").and_then(Value::as_str) != Some("textDocument/didChange") {
            return Some(Vec::new());
        }
        let uri = m["params"]["textDocument"]["uri"].clone();
        let at = json!({"line": 0, "character": 0});
        let note = |version: i64, message: &str| {
            json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
                "params": {"uri": uri, "version": version, "diagnostics": [
                    {"range": {"start": at, "end": at}, "message": message}]}})
        };
        Some(vec![note(1, "old"), note(2, "new")])
    });
    let r = rig(server, true);
    r.h.send(LspRequest::Open(Box::new(open("a\n"))));
    next(&r.rx, |e| {
        matches!(
            e,
            LspEvent::State {
                state: LspServerState::Running,
                ..
            }
        )
    });
    let old = Text::from_str("a\n");
    r.h.send(LspRequest::Change {
        doc: DocId(1),
        version: 2,
        text: Text::from_str("ba\n"),
        changes: ChangeSet::from_edits(&old, Origin::User, [Edit::new(0..0, "b")]),
    });
    let LspEvent::Diagnostics { items, .. } =
        next(&r.rx, |e| matches!(e, LspEvent::Diagnostics { .. }))
    else {
        unreachable!()
    };
    assert_eq!(items[0].message, "new");
}

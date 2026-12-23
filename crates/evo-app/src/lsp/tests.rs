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
    r.h.send(LspRequest::Restart(Some(DocId(1))));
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
            chars: vec!['.']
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
    // スニペットの印は除く
    assert_eq!(items[0].insert, "foo_bar()");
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

#[test]
fn real_rust_analyzer_diagnoses_finds_and_renames() {
    let Some(ra) = real_rust_analyzer() else {
        eprintln!("rust-analyzer がないので飛ばす");
        return;
    };
    let base = std::env::var_os("EVO_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-real-ra-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("src")).unwrap();
    let base = std::path::absolute(&base).unwrap();
    std::fs::write(
        base.join("Cargo.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let text = "fn helper() -> i32 {\n    1\n}\n\nfn main() {\n    let v = helper();\n    let _ = v;\n}\n\nfn broken() {\n    let = 1;\n}\n";
    let main = base.join("src").join("main.rs");
    std::fs::write(&main, text).unwrap();
    let (tx, rx) = channel();
    let resolve: Resolver = Arc::new(move |_: &str| Some(ra.clone()));
    let h = LspHandle::spawn(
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
    })));
    let wait = |f: &dyn Fn(&LspEvent) -> bool| -> Option<LspEvent> {
        let end = Instant::now() + Duration::from_secs(120);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(ServiceEvent::Lsp(e)) if f(&e) => return Some(e),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        None
    };
    // 構文の誤りの診断
    let d = wait(&|e| matches!(e, LspEvent::Diagnostics { items, .. } if !items.is_empty()));
    let Some(LspEvent::Diagnostics { items, .. }) = d else {
        panic!("診断が届かない");
    };
    let line_of = |b: usize| text[..b].matches('\n').count();
    assert!(
        items.iter().any(|x| line_of(x.range.start) == 10),
        "{items:?}"
    );
    // 定義へ移動 (読み込みが済むまで尋ね直す)
    let call = text.find("helper()").unwrap();
    let call = text[call + 1..].find("helper()").unwrap() + call + 1;
    let mut id = 0;
    let mut found = None;
    for _ in 0..60 {
        id += 1;
        h.send(LspRequest::Query {
            id,
            doc: DocId(1),
            version: 1,
            pos: call + 2,
            kind: LspQuery::Definition,
        });
        let a = wait(&|e| matches!(e, LspEvent::Answer { id: i, .. } if *i == id));
        if let Some(LspEvent::Answer {
            answer: LspAnswer::Locations(list),
            ..
        }) = a
            && !list.is_empty()
        {
            found = Some(list);
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let list = found.expect("定義が見つかる");
    assert_eq!((list[0].line, list[0].column), (0, 3));
    assert!(evo_core::paths::same(&list[0].path, &main), "{list:?}");
    // 名前の変更
    id += 1;
    h.send(LspRequest::Query {
        id,
        doc: DocId(1),
        version: 1,
        pos: call + 2,
        kind: LspQuery::Rename("helper2".into()),
    });
    let Some(LspEvent::Answer {
        answer: LspAnswer::Rename(files),
        ..
    }) = wait(&|e| matches!(e, LspEvent::Answer { id: i, .. } if *i == id))
    else {
        panic!("名前の変更の答え");
    };
    let edits: usize = files.iter().map(|f| f.edits.len()).sum();
    assert_eq!(edits, 2, "{files:?}");
    assert!(files[0].edits.iter().all(|e| e.old == "helper"));
    drop(h);
    let _ = std::fs::remove_dir_all(&base);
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

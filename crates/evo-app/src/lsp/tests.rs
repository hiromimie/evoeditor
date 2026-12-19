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
        Arc::new(fs),
        tx,
        Arc::new(|| {}),
    );
    Rig { h, rx, server }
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

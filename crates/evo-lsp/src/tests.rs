//! つながりの試験。偽の言語サーバー (evo-testkit) と管で行う (04 §11.4)。

use std::sync::mpsc;
use std::time::Duration;

use evo_platform::ProcessCommand;
use evo_testkit::FakeLanguageServer;
use serde_json::{Value, json};

use crate::{Connection, Incoming};

fn start(server: &FakeLanguageServer) -> (Connection, mpsc::Receiver<Incoming>) {
    let (tx, rx) = mpsc::channel();
    let c = Connection::start(
        server,
        &ProcessCommand::new("/fake/server"),
        Box::new(move |m| {
            let _ = tx.send(m);
        }),
    )
    .unwrap();
    (c, rx)
}

fn next(rx: &mpsc::Receiver<Incoming>) -> Incoming {
    rx.recv_timeout(Duration::from_secs(5)).expect("届く")
}

#[test]
fn requests_notifications_and_server_requests() {
    let server = FakeLanguageServer::standard(|m| {
        match m.get("method").and_then(Value::as_str) {
            Some("textDocument/hover") => Some(vec![
                // 先にサーバーからの要求を送り、それから答える
                json!({"jsonrpc": "2.0", "id": "c1", "method": "workspace/configuration",
                       "params": {"items": [{}, {}]}}),
                json!({"jsonrpc": "2.0", "method": "window/logMessage",
                       "params": {"type": 3, "message": "hi"}}),
                json!({"jsonrpc": "2.0", "id": m["id"].clone(),
                       "error": {"code": -32800, "message": "cancelled"}}),
            ]),
            _ => Some(Vec::new()),
        }
    });
    let (c, rx) = start(&server);
    let id = c
        .request(
            "initialize",
            crate::protocol::initialize_params(("t", "1"), std::path::Path::new("/w"), None, true),
        )
        .unwrap();
    match next(&rx) {
        Incoming::Response { id: got, result } => {
            assert_eq!(got, id);
            let caps = crate::protocol::parse_capabilities(&result.unwrap());
            assert!(caps.hover && caps.rename);
        }
        other => panic!("{other:?}"),
    }
    c.notify("initialized", json!({})).unwrap();
    let h = c.request("textDocument/hover", json!({})).unwrap();
    match next(&rx) {
        Incoming::Notification { method, .. } => assert_eq!(method, "window/logMessage"),
        other => panic!("{other:?}"),
    }
    match next(&rx) {
        Incoming::Response { id, result } => {
            assert_eq!(id, h);
            assert_eq!(result.unwrap_err().code, -32800);
        }
        other => panic!("{other:?}"),
    }
    // サーバーからの要求には、項目の数だけ null を返している
    assert!(server.wait_for(|r| {
        r.iter()
            .any(|m| m["id"] == "c1" && m["result"] == json!([null, null]))
    }));
    c.cancel(h);
    assert!(server.wait_for(|r| {
        r.iter()
            .any(|m| m["method"] == "$/cancelRequest" && m["params"]["id"] == h)
    }));
}

#[test]
fn crash_is_reported() {
    let server = FakeLanguageServer::standard(|m| {
        if m.get("method").and_then(Value::as_str) == Some("crash") {
            None
        } else {
            Some(Vec::new())
        }
    });
    let (c, rx) = start(&server);
    c.notify("crash", json!({})).unwrap();
    assert_eq!(next(&rx), Incoming::Exited);
    assert!(c.exited());
}

#[test]
fn spawn_failure_is_an_error() {
    let server = FakeLanguageServer::standard(|_| Some(Vec::new()));
    server.set_fail(true);
    let (tx, _rx) = mpsc::channel();
    let r = Connection::start(
        &server,
        &ProcessCommand::new("/fake/server"),
        Box::new(move |m| {
            let _ = tx.send(m);
        }),
    );
    assert!(r.is_err());
}

/// 入力を読まなくなったサーバーに送っても待たず、溜まりすぎたら断る (ADR-0092)。
#[test]
fn sending_to_a_stuck_server_does_not_wait() {
    // 送る側が待ってしまうと、この時間がかかる。大きな本文を作る時間 (遅い機械で10秒を超える) と
    // 見分けられるように長くする
    const STUCK: Duration = Duration::from_secs(120);
    let (release, wait) = mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let server = FakeLanguageServer::standard(move |_| {
        let _ = wait.lock().unwrap().recv_timeout(STUCK);
        None
    });
    let (c, _rx) = start(&server);
    let begin = std::time::Instant::now();
    let part = "x".repeat(8 * 1024 * 1024);
    let sent = (0..20)
        .map(|_| c.notify("textDocument/didChange", json!({ "text": part })))
        .take_while(Result::is_ok)
        .count();
    assert!((7..=9).contains(&sent), "{sent}");
    drop(c);
    assert!(begin.elapsed() < STUCK / 2);
    let _ = release.send(());
}

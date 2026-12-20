//! 言語サーバーとのつながり (04 §11.2)。
//!
//! 子プロセスの標準入出力で JSON-RPC を行う。読むのは裏のスレッドで、届いたものは
//! 渡された関数に渡す。サーバーからの要求 (設定の問い合わせなど) には、ここで決まった答えを返す。

use std::io::{self, BufReader, Write};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use evo_platform::{ChildProcess, ProcessCommand, ProcessSpawner};
use serde_json::{Value, json};

use crate::rpc::{read_message, write_message};

/// 応答の誤り。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseError {
    /// コード (`-32800` は取り消し)
    pub code: i64,
    /// 文
    pub message: String,
}

/// サーバーから届いたもの。
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// 要求への応答
    Response {
        /// 要求の番号
        id: i64,
        /// 結果
        result: Result<Value, ResponseError>,
    },
    /// 通知 (`textDocument/publishDiagnostics` など)
    Notification {
        /// メソッド
        method: String,
        /// 中身
        params: Value,
    },
    /// 出力が終わった (落ちたか、終えた)
    Exited,
}

type Writer = Arc<Mutex<Box<dyn Write + Send>>>;

fn send(w: &Writer, v: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(v).map_err(io::Error::other)?;
    let mut g = w.lock().unwrap_or_else(|e| e.into_inner());
    write_message(&mut **g, &body)
}

/// 言語サーバーとのつながり。捨てるとプロセスを止める。
pub struct Connection {
    stdin: Writer,
    child: Mutex<Box<dyn ChildProcess>>,
    next_id: AtomicI64,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection").finish_non_exhaustive()
    }
}

impl Connection {
    /// 起動する。届いたものは `on_message` に渡す (裏のスレッドから呼ぶ)。
    pub fn start(
        spawner: &dyn ProcessSpawner,
        cmd: &ProcessCommand,
        on_message: Box<dyn Fn(Incoming) + Send>,
    ) -> io::Result<Connection> {
        let mut child = spawner.spawn(cmd)?;
        let stdin = child
            .take_stdin()
            .ok_or_else(|| io::Error::other("no stdin"))?;
        let stdout = child
            .take_stdout()
            .ok_or_else(|| io::Error::other("no stdout"))?;
        let stdin: Writer = Arc::new(Mutex::new(stdin));
        if let Some(mut err) = child.take_stderr() {
            // 標準エラー出力は読み捨てる (詰まらないように)。ログには最初の部分だけ
            let name = cmd.program.display().to_string();
            std::thread::Builder::new()
                .name("evo-lsp-stderr".into())
                .spawn(move || {
                    let mut buf = [0u8; 4096];
                    let mut logged = 0usize;
                    while let Ok(n) = io::Read::read(&mut err, &mut buf) {
                        if n == 0 {
                            break;
                        }
                        if logged < 16 * 1024 {
                            logged += n;
                            log::debug!(
                                "{name}: {}",
                                String::from_utf8_lossy(&buf[..n]).trim_end()
                            );
                        }
                    }
                })?;
        }
        let w = stdin.clone();
        std::thread::Builder::new()
            .name("evo-lsp-read".into())
            .spawn(move || {
                let mut r = BufReader::new(stdout);
                loop {
                    match read_message(&mut r) {
                        Ok(Some(body)) => {
                            let Ok(v) = serde_json::from_slice::<Value>(&body) else {
                                log::warn!("言語サーバーの JSON が読めない");
                                continue;
                            };
                            if let Some(m) = classify(&w, v) {
                                on_message(m);
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            log::warn!("言語サーバーの出力が読めない: {e}");
                            break;
                        }
                    }
                }
                on_message(Incoming::Exited);
            })?;
        Ok(Connection {
            stdin,
            child: Mutex::new(child),
            next_id: AtomicI64::new(1),
        })
    }

    /// 要求を送る。返すのは要求の番号。
    pub fn request(&self, method: &str, params: Value) -> io::Result<i64> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        send(
            &self.stdin,
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        )?;
        Ok(id)
    }

    /// 通知を送る。
    pub fn notify(&self, method: &str, params: Value) -> io::Result<()> {
        send(
            &self.stdin,
            &json!({"jsonrpc": "2.0", "method": method, "params": params}),
        )
    }

    /// 要求を取り消す (`$/cancelRequest`)。
    pub fn cancel(&self, id: i64) {
        let _ = self.notify("$/cancelRequest", json!({ "id": id }));
    }

    /// 終わっているか。
    pub fn exited(&self) -> bool {
        let mut c = self.child.lock().unwrap_or_else(|e| e.into_inner());
        !matches!(c.try_wait(), Ok(None))
    }

    /// 止める。
    pub fn kill(&self) {
        let mut c = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = c.kill();
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.kill();
    }
}

/// 届いたものを分ける。サーバーからの要求にはここで答え、`None` を返す。
fn classify(w: &Writer, v: Value) -> Option<Incoming> {
    let method = v.get("method").and_then(Value::as_str).map(str::to_string);
    let id = v.get("id").cloned();
    match (method, id) {
        (Some(method), Some(id)) => {
            let reply = answer(&method, v.get("params").unwrap_or(&Value::Null));
            let msg = match reply {
                Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                Err(code) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {"code": code, "message": format!("{method} is not supported")},
                }),
            };
            let _ = send(w, &msg);
            None
        }
        (Some(method), None) => Some(Incoming::Notification {
            method,
            params: v.get("params").cloned().unwrap_or(Value::Null),
        }),
        (None, Some(id)) => {
            let id = id.as_i64()?;
            let result = match v.get("error") {
                Some(e) => Err(ResponseError {
                    code: e.get("code").and_then(Value::as_i64).unwrap_or(0),
                    message: e
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                }),
                None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
            };
            Some(Incoming::Response { id, result })
        }
        (None, None) => None,
    }
}

/// サーバーからの要求への答え。知らない要求は `MethodNotFound`。
fn answer(method: &str, params: &Value) -> Result<Value, i64> {
    match method {
        // 設定は渡さない (項目の数だけ null)
        "workspace/configuration" => {
            let n = params
                .get("items")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            Ok(Value::Array(vec![Value::Null; n]))
        }
        "window/workDoneProgress/create"
        | "client/registerCapability"
        | "client/unregisterCapability"
        | "window/showMessageRequest"
        | "workspace/semanticTokens/refresh"
        | "workspace/inlayHint/refresh"
        | "workspace/codeLens/refresh"
        | "workspace/diagnostic/refresh" => Ok(Value::Null),
        // 本文の書き換えは、利用者の操作なしには受けない
        "workspace/applyEdit" => Ok(json!({"applied": false})),
        "workspace/workspaceFolders" => Ok(Value::Null),
        _ => Err(-32601),
    }
}

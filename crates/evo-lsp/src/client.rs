//! 言語サーバーとのつながり (04 §11.2)。
//!
//! 子プロセスの標準入出力で JSON-RPC を行う。読むのも書くのも裏のスレッドで、届いたものは
//! 渡された関数に渡す。サーバーからの要求 (設定の問い合わせなど) には、ここで決まった答えを返す
//! (本文の書き換えの求めだけは渡す。ADR-0094)。
//! サーバーが入力を読まなくなっても、送る側は待たない (ADR-0092)。

use std::io::{self, BufReader, Write};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
    /// 本文の書き換えの求め (`workspace/applyEdit`)。`Connection::respond` で答える
    ApplyEdit {
        /// 要求の番号 (届いた形のまま返す)
        id: Value,
        /// 編集 (`WorkspaceEdit`)
        edit: Value,
    },
    /// 出力が終わった (落ちたか、終えた)
    Exited,
}

/// サーバーが読まないまま溜めておける大きさ。超えたら応答しないものとみなす。
pub const MAX_QUEUED: usize = 64 * 1024 * 1024;

/// 覚えておく標準エラー出力の大きさ (最初の部分だけ)。
const MAX_STDERR: usize = 4 * 1024;
/// 終わったわけを調べるときに待つ時間 (標準出力が閉じてから、終わるまでに少し間がある)。
const EXIT_WAIT: Duration = Duration::from_millis(500);

/// 言語サーバーが終わったわけ。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExitReport {
    /// 終了コード (分からなければ `None`)
    pub code: Option<i32>,
    /// 標準エラー出力の最初の部分
    pub stderr: String,
}

/// 標準エラー出力の、覚えておく部分。
#[derive(Default)]
struct Stderr {
    head: Vec<u8>,
    closed: bool,
}

/// 書くスレッドへの窓口。
#[derive(Clone)]
struct Outbox {
    tx: Sender<Vec<u8>>,
    /// 渡したがまだ書き終えていない大きさ
    queued: Arc<AtomicUsize>,
}

impl Outbox {
    /// 書くスレッドを起こす。
    fn start(stdin: Box<dyn Write + Send>) -> io::Result<Self> {
        let (tx, rx) = channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let left = queued.clone();
        std::thread::Builder::new()
            .name("evo-lsp-write".into())
            .spawn(move || write_all(stdin, &rx, &left))?;
        Ok(Self { tx, queued })
    }

    /// 渡す。待たない。
    fn send(&self, v: &Value) -> io::Result<()> {
        let body = serde_json::to_vec(v).map_err(io::Error::other)?;
        let n = body.len();
        if self.queued.fetch_add(n, Ordering::Relaxed) + n > MAX_QUEUED {
            self.queued.fetch_sub(n, Ordering::Relaxed);
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "the language server is not reading",
            ));
        }
        self.tx
            .send(body)
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))
    }
}

/// 渡されたものを順に書く。サーバーが終わるか、送る側がなくなると終わる。
fn write_all(mut w: Box<dyn Write + Send>, rx: &Receiver<Vec<u8>>, left: &AtomicUsize) {
    while let Ok(body) = rx.recv() {
        let r = write_message(w.as_mut(), &body);
        left.fetch_sub(body.len(), Ordering::Relaxed);
        if let Err(e) = r {
            log::debug!("言語サーバーに書けない: {e}");
            break;
        }
    }
}

/// 言語サーバーとのつながり。捨てるとプロセスを止める。
pub struct Connection {
    outbox: Outbox,
    child: Mutex<Box<dyn ChildProcess>>,
    next_id: AtomicI64,
    stderr: Arc<Mutex<Stderr>>,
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
        let outbox = Outbox::start(stdin)?;
        let stderr = Arc::new(Mutex::new(Stderr::default()));
        if let Some(mut err) = child.take_stderr() {
            // 標準エラー出力は読み捨てる (詰まらないように)。ログには最初の部分だけ。
            // 起こせなかったわけを知らせるために、最初の少しだけ覚える (ADR-0111)
            let kept = stderr.clone();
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
                        {
                            let mut k = kept.lock().unwrap_or_else(|e| e.into_inner());
                            let room = MAX_STDERR.saturating_sub(k.head.len());
                            k.head.extend_from_slice(&buf[..n.min(room)]);
                        }
                        if logged < 16 * 1024 {
                            logged += n;
                            log::debug!(
                                "{name}: {}",
                                String::from_utf8_lossy(&buf[..n]).trim_end()
                            );
                        }
                    }
                    kept.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
                })?;
        } else {
            stderr.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        }
        let w = outbox.clone();
        std::thread::Builder::new()
            .name("evo-lsp-read".into())
            .spawn(move || {
                // 途中で落ちても、終わったことは必ず知らせる
                let read = std::panic::AssertUnwindSafe(|| {
                    read_all(BufReader::new(stdout), &w, on_message.as_ref());
                });
                if std::panic::catch_unwind(read).is_err() {
                    log::error!("言語サーバーを読むスレッドが落ちた");
                }
                on_message(Incoming::Exited);
            })?;
        Ok(Connection {
            outbox,
            child: Mutex::new(child),
            next_id: AtomicI64::new(1),
            stderr,
        })
    }

    /// 要求を送る。返すのは要求の番号。
    pub fn request(&self, method: &str, params: Value) -> io::Result<i64> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        Ok(id)
    }

    /// 通知を送る。
    pub fn notify(&self, method: &str, params: Value) -> io::Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    /// サーバーからの要求に答える。
    pub fn respond(&self, id: Value, result: Value) -> io::Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn send(&self, v: &Value) -> io::Result<()> {
        let r = self.outbox.send(v);
        if matches!(&r, Err(e) if e.kind() == io::ErrorKind::WouldBlock) {
            // 応答しないサーバーを止める。読むスレッドが終わりを知らせ、落ちたときと同じ扱いになる
            log::warn!("応答しない言語サーバーを止める");
            self.kill();
        }
        r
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

    /// 終わったわけ。終了コードと標準エラー出力がそろうのを、少しだけ待つ。
    pub fn exit_report(&self) -> ExitReport {
        let deadline = Instant::now() + EXIT_WAIT;
        loop {
            let code = {
                let mut c = self.child.lock().unwrap_or_else(|e| e.into_inner());
                c.try_wait()
            };
            let e = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
            let ended = !matches!(code, Ok(None));
            if (ended && e.closed) || Instant::now() >= deadline {
                return ExitReport {
                    code: code.ok().flatten().flatten(),
                    stderr: String::from_utf8_lossy(&e.head).into_owned(),
                };
            }
            drop(e);
            std::thread::sleep(Duration::from_millis(10));
        }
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

/// 出力が終わるまで読み、届いたものを渡す。
fn read_all(mut r: impl io::BufRead, w: &Outbox, on_message: &dyn Fn(Incoming)) {
    loop {
        match read_message(&mut r) {
            Ok(Some(body)) => {
                let Ok(v) = serde_json::from_slice::<Value>(&body) else {
                    log::warn!("言語サーバーの JSON が読めない");
                    continue;
                };
                if let Some(m) = classify(w, v) {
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
}

/// 届いたものを分ける。サーバーからの要求にはここで答え、`None` を返す。
fn classify(w: &Outbox, v: Value) -> Option<Incoming> {
    let method = v.get("method").and_then(Value::as_str).map(str::to_string);
    let id = v.get("id").cloned();
    match (method, id) {
        // 本文の書き換えは、受けてよい場面かを持ち主が決める (04 §11.3.1)
        (Some(method), Some(id)) if method == "workspace/applyEdit" => Some(Incoming::ApplyEdit {
            id,
            edit: v.pointer("/params/edit").cloned().unwrap_or(Value::Null),
        }),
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
            let _ = w.send(&msg);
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
        "workspace/workspaceFolders" => Ok(Value::Null),
        _ => Err(-32601),
    }
}

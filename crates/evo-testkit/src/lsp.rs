//! 偽の言語サーバー (04 §11.4)。
//!
//! 起動すると、管の向こうで JSON-RPC を読み、決めた関数で答える。届いたものはすべて記録する。
//! 関数が `None` を返したら、出力を閉じて「落ちた」ことにする。

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use evo_platform::{ChildProcess, ProcessCommand, ProcessSpawner};
use serde_json::Value;

/// 届いたものに答える関数。返すのは送るものの列 (応答と通知)。`None` で落ちる。
pub type LspHandler = Arc<dyn Fn(&Value) -> Option<Vec<Value>> + Send + Sync>;

#[derive(Default)]
struct State {
    received: Vec<Value>,
    spawned: Vec<ProcessCommand>,
    fail: bool,
    stderr: Vec<u8>,
    code: i32,
}

/// 偽の言語サーバー。`ProcessSpawner` として渡す。
#[derive(Clone)]
pub struct FakeLanguageServer {
    handler: LspHandler,
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for FakeLanguageServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeLanguageServer").finish_non_exhaustive()
    }
}

impl FakeLanguageServer {
    /// 作る。
    pub fn new(handler: LspHandler) -> Self {
        Self {
            handler,
            state: Arc::default(),
        }
    }

    /// `initialize` には決まった能力 (UTF-16、増分、補完、ホバー、定義、実装、型の定義、参照、名前の変更) で答え、
    /// ほかは `more` に任せる偽物。
    pub fn standard(more: impl Fn(&Value) -> Option<Vec<Value>> + Send + Sync + 'static) -> Self {
        Self::new(Arc::new(move |m: &Value| {
            if m.get("method").and_then(Value::as_str) == Some("initialize") {
                return Some(vec![serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": m["id"].clone(),
                    "result": {"capabilities": {
                        "textDocumentSync": {"openClose": true, "change": 2, "save": {}},
                        "completionProvider": {"triggerCharacters": ["."]},
                        "hoverProvider": true,
                        "definitionProvider": true,
                        "implementationProvider": true,
                        "typeDefinitionProvider": true,
                        "referencesProvider": true,
                        "renameProvider": true,
                    }},
                })]);
            }
            if m.get("method").and_then(Value::as_str) == Some("shutdown") {
                return Some(vec![serde_json::json!({
                    "jsonrpc": "2.0", "id": m["id"].clone(), "result": null})]);
            }
            more(m)
        }))
    }

    fn st(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 届いたもの (届いた順)。
    pub fn received(&self) -> Vec<Value> {
        self.st().received.clone()
    }

    /// 届いたもののうち、そのメソッドのもの。
    pub fn received_method(&self, method: &str) -> Vec<Value> {
        self.received()
            .into_iter()
            .filter(|m| m.get("method").and_then(Value::as_str) == Some(method))
            .collect()
    }

    /// 起動したコマンド。
    pub fn spawned(&self) -> Vec<ProcessCommand> {
        self.st().spawned.clone()
    }

    /// 起動を失敗させる。
    pub fn set_fail(&self, fail: bool) {
        self.st().fail = fail;
    }

    /// 標準エラー出力に出すものと、終わったときの終了コードを決める (次の起動から)。
    pub fn set_exit(&self, stderr: &str, code: i32) {
        let mut st = self.st();
        st.stderr = stderr.as_bytes().to_vec();
        st.code = code;
    }

    /// 届いたものが条件を満たすまで待つ (最大 5 秒)。
    pub fn wait_for(&self, f: impl Fn(&[Value]) -> bool) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < end {
            if f(&self.st().received) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }
}

fn read_one(r: &mut dyn BufRead) -> Option<Vec<u8>> {
    let mut len = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some(v) = l.strip_prefix("Content-Length:") {
            len = v.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; len?];
    r.read_exact(&mut body).ok()?;
    Some(body)
}

fn write_one(w: &mut dyn Write, v: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(v)?;
    write!(w, "Content-Length: {}\r\n\r\n", body.len())?;
    w.write_all(&body)?;
    w.flush()
}

impl ProcessSpawner for FakeLanguageServer {
    fn spawn(&self, cmd: &ProcessCommand) -> std::io::Result<Box<dyn ChildProcess>> {
        let (stderr, code) = {
            let mut st = self.st();
            st.spawned.push(cmd.clone());
            if st.fail {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "fake"));
            }
            (st.stderr.clone(), st.code)
        };
        let (in_r, in_w) = std::io::pipe()?;
        let (out_r, mut out_w) = std::io::pipe()?;
        let handler = self.handler.clone();
        let state = self.state.clone();
        let done = Arc::new(Mutex::new(false));
        let done2 = done.clone();
        let worker = std::thread::Builder::new().name("fake-lsp".into());
        worker.spawn(move || {
            let mut r = BufReader::new(in_r);
            while let Some(body) = read_one(&mut r) {
                let Ok(v) = serde_json::from_slice::<Value>(&body) else {
                    continue;
                };
                state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .received
                    .push(v.clone());
                let exit = v.get("method").and_then(Value::as_str) == Some("exit");
                match handler(&v) {
                    Some(out) => {
                        for o in out {
                            if write_one(&mut out_w, &o).is_err() {
                                break;
                            }
                        }
                    }
                    None => break,
                }
                if exit {
                    break;
                }
            }
            *done2.lock().unwrap_or_else(|e| e.into_inner()) = true;
            // out_w を捨てて、出力を閉じる
        })?;
        Ok(Box::new(FakeChild {
            stdin: Some(Box::new(in_w)),
            stdout: Some(Box::new(out_r)),
            stderr: Some(Box::new(std::io::Cursor::new(stderr))),
            done,
            code,
        }))
    }
}

struct FakeChild {
    stdin: Option<Box<dyn Write + Send>>,
    stdout: Option<Box<dyn Read + Send>>,
    stderr: Option<Box<dyn Read + Send>>,
    done: Arc<Mutex<bool>>,
    code: i32,
}

impl std::fmt::Debug for FakeChild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeChild").finish_non_exhaustive()
    }
}

impl ChildProcess for FakeChild {
    fn take_stdin(&mut self) -> Option<Box<dyn Write + Send>> {
        self.stdin.take()
    }
    fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
        self.stdout.take()
    }
    fn take_stderr(&mut self) -> Option<Box<dyn Read + Send>> {
        self.stderr.take()
    }
    fn id(&self) -> u32 {
        0
    }
    fn try_wait(&mut self) -> std::io::Result<Option<Option<i32>>> {
        Ok((*self.done.lock().unwrap_or_else(|e| e.into_inner())).then_some(Some(self.code)))
    }
    fn wait(&mut self) -> std::io::Result<Option<i32>> {
        while !*self.done.lock().unwrap_or_else(|e| e.into_inner()) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Ok(Some(self.code))
    }
    fn kill(&mut self) -> std::io::Result<()> {
        // 入力を閉じれば、偽物の読み取りが終わる
        self.stdin = None;
        Ok(())
    }
}

//! 言語サーバーの係 (v0.5。04 §11、ADR-0068)。
//!
//! 1本のスレッドが、Core からの依頼と言語サーバーから届いたものを順に処理する。
//! 言語サーバーは、1つの言語と1つの根ごとに1つ起こす。結果は `ServiceEvent::Lsp` で返す。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use evo_core::jobs::{
    CompletionItem, Diag, DocId, FileHits, Hit, LspAnswer, LspCodeAction, LspEvent, LspFileEdit,
    LspLocation, LspOpen, LspQuery, LspRequest, LspServerInfo, LspServerState, LspSignature,
    LspTextEdit, MAX_LISTED_DIAGNOSTICS, MAX_SYMBOLS, ServiceEvent, Symbol, SymbolKind,
    WorkspaceSymbol, diagnostic_line,
};
use evo_core::paths;
use evo_lsp::coding;
use evo_lsp::protocol::{self, ServerCaps, Severity, SyncKind};
use evo_lsp::{Connection, Incoming, servers, uri};
use evo_platform::{FileSystem, ProcessCommand, ProcessSpawner};
use evo_text::Text;
use evo_ui::DiagSeverity;
use serde_json::{Value, json};

use crate::Product;

/// 起こし直す上限 (この間にこの回数まで。04 §11.1)。
const CRASH_WINDOW: Duration = Duration::from_secs(180);
const CRASH_LIMIT: usize = 3;
/// 起こせなかったわけの、知らせに出す長さ (文字)。
const MAX_REASON: usize = 200;
/// 終えるときに待つ時間。
const SHUTDOWN_WAIT: Duration = Duration::from_secs(1);
/// エディタを終えるときに、係が終わるのを待つ時間。
const HANDLE_WAIT: Duration = Duration::from_secs(2);
/// 補完の候補を Core に渡す数の上限。超えたら、打った文字に合うものだけを渡す (04 §11.3)。
const MAX_COMPLETIONS: usize = 1_000;
/// プロジェクトのシンボルを渡す数の上限 (04 §11.3.1)。
const MAX_WORKSPACE_SYMBOLS: usize = 200;

/// 1つの言語サーバーの、診断を持つファイルの数と、全部の件数の上限 (04 §11.3.3)。
const MAX_PUBLISHED_FILES: usize = 5_000;
const MAX_PUBLISHED: usize = 50_000;

/// 実行ファイルを探す関数 (名前か絶対パスから)。試験では差し替える。
pub type Resolver = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// PATH から探す。
pub fn path_resolver() -> Resolver {
    Arc::new(|name: &str| {
        evo_platform::find_program(
            std::ffi::OsStr::new(name),
            std::env::var_os("PATH").as_deref(),
        )
    })
}

enum Msg {
    Req(LspRequest),
    /// 言語サーバーの番号、起こした回の番号、届いたもの
    Incoming(u64, u64, Incoming),
}

/// 係への窓口。捨てると言語サーバーを終える。
pub struct LspHandle {
    tx: Sender<Msg>,
    /// 係が終わると切れる
    done: Receiver<()>,
}

impl std::fmt::Debug for LspHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LspHandle").finish_non_exhaustive()
    }
}

impl LspHandle {
    /// 係のスレッドを起こす。
    pub fn spawn(
        product: Product,
        spawner: Arc<dyn ProcessSpawner>,
        resolve: Resolver,
        fs: Arc<dyn FileSystem>,
        out: Sender<ServiceEvent>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (tx, rx) = channel();
        let tx2 = tx.clone();
        let (alive, done) = channel::<()>();
        let r = std::thread::Builder::new()
            .name("evo-lsp".into())
            .spawn(move || {
                let _alive = alive;
                let mut m = Manager {
                    product,
                    spawner,
                    resolve,
                    fs,
                    out,
                    wake,
                    me: tx2,
                    servers: HashMap::new(),
                    docs: HashMap::new(),
                    next_server: 1,
                    pending: Vec::new(),
                    applying: HashMap::new(),
                    next_apply: 1,
                };
                m.run(&rx);
            });
        if let Err(e) = r {
            log::error!("言語サーバーの係を起こせない: {e}");
        }
        Self { tx, done }
    }

    /// 依頼を渡す。
    pub fn send(&self, req: LspRequest) {
        let _ = self.tx.send(Msg::Req(req));
    }
}

impl Drop for LspHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Req(LspRequest::Shutdown));
        // 係が止まっていても、エディタの終了は待たせない (04 §11.1)
        if self.done.recv_timeout(HANDLE_WAIT) == Err(RecvTimeoutError::Timeout) {
            log::warn!("言語サーバーの係が終わらない");
        }
    }
}

struct Server {
    language: String,
    root: PathBuf,
    program: PathBuf,
    args: Vec<String>,
    init_options: Option<Value>,
    /// スニペットを使えると伝える
    snippets: bool,
    conn: Option<Connection>,
    init_id: Option<i64>,
    caps: Option<ServerCaps>,
    state: LspServerState,
    crashes: Vec<Instant>,
    crash_count: u32,
    /// 止めている (落ちたと数えない)
    stopping: bool,
    /// 起こした回の番号
    generation: u64,
    /// ファイルごとの、最後に届いた診断
    published: Published,
}

/// 言語サーバーがファイルごとに知らせてきた診断 (開いていないファイルも。v0.6.17。04 §11.3.3)。
#[derive(Default)]
struct Published {
    files: HashMap<PathBuf, Vec<PublishedDiag>>,
    count: usize,
    /// 上限を超えたので捨てたものがある
    dropped: bool,
}

struct PublishedDiag {
    at: evo_lsp::Position,
    /// 一覧の行
    line: String,
}

impl Published {
    /// 前に届いた分と入れ替える (空なら消す)。
    fn put(&mut self, path: PathBuf, items: &[protocol::Diagnostic]) {
        if let Some(old) = self.files.remove(&path) {
            self.count -= old.len();
        }
        if items.is_empty() {
            return;
        }
        if self.files.len() >= MAX_PUBLISHED_FILES || self.count + items.len() > MAX_PUBLISHED {
            self.dropped = true;
            return;
        }
        let list: Vec<PublishedDiag> = items
            .iter()
            .map(|d| PublishedDiag {
                at: d.range.start,
                line: diagnostic_line(severity(d.severity), &diag_message(d)),
            })
            .collect();
        self.count += list.len();
        self.files.insert(path, list);
    }
}

struct DocEntry {
    server: u64,
    uri: String,
    language: &'static str,
    version: u64,
    text: Text,
    opened: bool,
    /// 届いた形のままの診断 (コードアクションを求めるときに渡す。v0.6.14)
    raw_diags: Vec<Value>,
}

/// 言語サーバーの側の中身が変わって答えられないという誤り (LSP の `ContentModified`)。
/// rust-analyzer はプロジェクトの読み込みの間によく返す。
const CONTENT_MODIFIED: i64 = -32801;

/// `ContentModified` のときに送り直す回数。
const CONTENT_MODIFIED_TRIES: u8 = 5;

/// 入力が続けば Core が求め直す問い合わせ。言語サーバーがやめても知らせない。
fn asked_again(kind: &LspQuery) -> bool {
    matches!(
        kind,
        LspQuery::Completion { .. } | LspQuery::Signature { .. } | LspQuery::WorkspaceSymbols(_)
    )
}

/// 答えを待っている問い合わせ。
struct Pending {
    server: u64,
    rpc: i64,
    query: u64,
    doc: DocId,
    /// 尋ねたときの本文の版
    version: u64,
    tries: u8,
    kind: LspQuery,
    /// 尋ねた位置
    pos: usize,
    /// 尋ねたときの本文
    text: Text,
}

struct Manager {
    product: Product,
    spawner: Arc<dyn ProcessSpawner>,
    resolve: Resolver,
    fs: Arc<dyn FileSystem>,
    out: Sender<ServiceEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    me: Sender<Msg>,
    servers: HashMap<u64, Server>,
    docs: HashMap<DocId, DocEntry>,
    next_server: u64,
    pending: Vec<Pending>,
    /// Core の答えを待っている `workspace/applyEdit` (言語サーバーと、要求の番号)
    applying: HashMap<u64, (u64, Value)>,
    next_apply: u64,
}

fn severity(s: Severity) -> DiagSeverity {
    match s {
        Severity::Error => DiagSeverity::Error,
        Severity::Warning => DiagSeverity::Warning,
        Severity::Info | Severity::Hint => DiagSeverity::Info,
    }
}

/// 出どころ (`rustc` など) を前に付けた文。
fn diag_message(d: &protocol::Diagnostic) -> String {
    match &d.source {
        Some(src) if !src.is_empty() => format!("{src}: {}", d.message),
        _ => d.message.clone(),
    }
}

/// 候補が多すぎるときは、打った文字 (`head` の範囲) に合うものを、頭から合うものを先にして
/// 上限まで残す。減らしたら `true` (続けて打ったら尋ね直す)。
fn limit_completions(
    entries: Vec<protocol::CompletionEntry>,
    text: &Text,
    head: &std::ops::Range<usize>,
) -> (Vec<protocol::CompletionEntry>, bool) {
    if entries.len() <= MAX_COMPLETIONS {
        return (entries, false);
    }
    let m = evo_core::PrefixMatcher::new(&text.slice_to_string(head.clone()));
    let mut first = Vec::new();
    let mut rest = Vec::new();
    for e in entries {
        match m.rank(&e.filter) {
            Some(true) => first.push(e),
            Some(false) => rest.push(e),
            None => {}
        }
    }
    first.append(&mut rest);
    first.truncate(MAX_COMPLETIONS);
    (first, true)
}

impl Manager {
    fn run(&mut self, rx: &Receiver<Msg>) {
        while let Ok(m) = rx.recv() {
            if matches!(m, Msg::Req(LspRequest::Shutdown)) {
                break;
            }
            crate::util::guarded("言語サーバーの係", || self.message(m));
        }
        self.shutdown_all();
    }

    fn message(&mut self, m: Msg) {
        match m {
            Msg::Req(r) => self.request(r),
            Msg::Incoming(id, generation, i) => {
                // 前に起こした回の知らせは捨てる (起こし直した後に届く `Exited` など)
                if self
                    .servers
                    .get(&id)
                    .is_some_and(|s| s.generation == generation)
                {
                    self.incoming(id, i);
                }
            }
        }
    }

    fn emit(&self, e: LspEvent) {
        let _ = self.out.send(ServiceEvent::Lsp(e));
        (self.wake)();
    }

    fn request(&mut self, r: LspRequest) {
        match r {
            LspRequest::Open(o) => self.open(*o),
            LspRequest::Find {
                doc,
                language,
                command,
            } => {
                let found = match command {
                    Some(c) => (self.resolve)(&c).is_some(),
                    None => servers::builtin(language)
                        .iter()
                        .any(|c| (self.resolve)(&c.program).is_some()),
                };
                if found {
                    self.emit(LspEvent::Found(doc));
                }
            }
            LspRequest::Change {
                doc,
                version,
                text,
                changes,
            } => {
                let Some(e) = self.docs.get_mut(&doc) else {
                    return;
                };
                let old = std::mem::replace(&mut e.text, text);
                e.version = version;
                if !e.opened {
                    return;
                }
                let Some(s) = self.servers.get(&e.server) else {
                    return;
                };
                let (Some(conn), Some(caps)) = (&s.conn, &s.caps) else {
                    return;
                };
                let v = i64::try_from(version).unwrap_or(i64::MAX);
                let params = match caps.sync {
                    SyncKind::None => return,
                    SyncKind::Full => protocol::did_change_full(&e.uri, v, &e.text),
                    SyncKind::Incremental => {
                        protocol::did_change(&e.uri, v, &old, &changes.edits(), caps.encoding)
                    }
                };
                let _ = conn.notify("textDocument/didChange", params);
            }
            LspRequest::Save(doc) => {
                let Some(e) = self.docs.get(&doc).filter(|e| e.opened) else {
                    return;
                };
                if let Some(s) = self.servers.get(&e.server)
                    && let (Some(conn), Some(caps)) = (&s.conn, &s.caps)
                    && caps.save
                {
                    let _ = conn.notify("textDocument/didSave", protocol::doc_only(&e.uri));
                }
            }
            LspRequest::Close(doc) => {
                let Some(e) = self.docs.remove(&doc) else {
                    return;
                };
                if e.opened
                    && let Some(s) = self.servers.get(&e.server)
                    && let Some(conn) = &s.conn
                {
                    let _ = conn.notify("textDocument/didClose", protocol::doc_only(&e.uri));
                }
                // 文書がなくなった言語サーバーは終える
                if !self.docs.values().any(|d| d.server == e.server)
                    && let Some(mut s) = self.servers.remove(&e.server)
                {
                    stop_server(&mut s);
                    self.forget_requests(e.server);
                }
            }
            LspRequest::Status => {
                let mut list: Vec<LspServerInfo> = self
                    .servers
                    .values()
                    .map(|s| LspServerInfo {
                        language: s.language.clone(),
                        program: s.program.to_string_lossy().into_owned(),
                        root: s.root.clone(),
                        state: s.state,
                        crashes: s.crash_count,
                    })
                    .collect();
                list.sort_by(|a, b| (&a.language, &a.root).cmp(&(&b.language, &b.root)));
                self.emit(LspEvent::Status(list));
            }
            LspRequest::Published => self.published(),
            LspRequest::Restart { doc, snippets } => {
                let ids = self.server_ids(doc);
                for id in ids {
                    if let Some(s) = self.servers.get_mut(&id) {
                        stop_server(s);
                        s.crashes.clear();
                        s.snippets = snippets;
                    }
                    self.forget_requests(id);
                    self.start(id);
                }
            }
            LspRequest::Stop(doc) => {
                let ids = self.server_ids(doc);
                for id in ids {
                    if let Some(s) = self.servers.get_mut(&id) {
                        stop_server(s);
                        s.state = LspServerState::Stopped;
                    }
                    self.forget_requests(id);
                    for e in self.docs.values_mut().filter(|e| e.server == id) {
                        e.opened = false;
                    }
                    self.emit_state(id);
                }
            }
            LspRequest::Shutdown => self.shutdown_all(),
            LspRequest::Query {
                id,
                doc,
                version: _,
                pos,
                kind,
            } => self.query(id, doc, pos, kind, 0),
            LspRequest::EditApplied { token, applied } => {
                if let Some((server, rid)) = self.applying.remove(&token) {
                    self.respond_apply(server, rid, applied);
                }
            }
            LspRequest::Cancel(id) => {
                if let Some(i) = self.pending.iter().position(|p| p.query == id) {
                    let p = self.pending.remove(i);
                    if let Some(c) = self.servers.get(&p.server).and_then(|s| s.conn.as_ref()) {
                        c.cancel(p.rpc);
                    }
                }
            }
            _ => {}
        }
    }

    /// 開いていないファイルの診断を返す (`LspRequest::Published`)。
    fn published(&self) {
        let open: HashSet<PathBuf> = self
            .docs
            .values()
            .filter(|e| e.opened)
            .filter_map(|e| uri::uri_to_path(&e.uri))
            .map(|p| paths::key(&p))
            .collect();
        let mut capped = false;
        // 同じファイルを、2つの言語サーバーが知らせることがある
        let mut found: BTreeMap<&PathBuf, Vec<(&Server, &PublishedDiag)>> = BTreeMap::new();
        for s in self.servers.values() {
            capped |= s.published.dropped;
            for (path, list) in &s.published.files {
                if !open.contains(&paths::key(path)) {
                    found
                        .entry(path)
                        .or_default()
                        .extend(list.iter().map(|d| (s, d)));
                }
            }
        }
        let mut left = MAX_LISTED_DIAGNOSTICS;
        let mut files = Vec::new();
        for (path, mut list) in found {
            if left == 0 {
                capped = true;
                break;
            }
            list.sort_by(|a, b| (a.1.at, &a.1.line).cmp(&(b.1.at, &b.1.line)));
            list.dedup_by(|a, b| (a.1.at, &a.1.line) == (b.1.at, &b.1.line));
            capped |= list.len() > left;
            list.truncate(left);
            left -= list.len();
            // 行の頭でなければ、桁をバイトにするために本文が要る。読めなければ行の頭にする
            let text = list
                .iter()
                .any(|(_, d)| d.at.character > 0)
                .then(|| self.text_of(path))
                .flatten()
                .map(|(t, _)| t);
            let hits = list
                .into_iter()
                .map(|(s, d)| {
                    let mut hit = Hit {
                        line: d.at.line as usize,
                        column: 0,
                        preview: d.line.clone(),
                    };
                    if let (Some(t), Some(caps)) = (&text, &s.caps) {
                        let b = evo_lsp::pos::from_lsp(t, d.at, caps.encoding);
                        hit.line = t.line_of(b);
                        hit.column = b - t.line_start(hit.line);
                    }
                    hit
                })
                .collect();
            files.push(FileHits {
                path: path.clone(),
                hits,
            });
        }
        self.emit(LspEvent::Published { files, capped });
    }

    /// 言語サーバーのつながりが切れたので、待っている問い合わせを終える。つながり直すと要求の番号が
    /// 1 から始まるので、残すと別の答えと取り違える (ADR-0105)。
    fn forget_requests(&mut self, server: u64) {
        self.applying.retain(|_, (s, _)| *s != server);
        let (gone, kept) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|p| p.server == server);
        self.pending = kept;
        let gone: Vec<Pending> = gone;
        for p in gone {
            let answer = if asked_again(&p.kind) {
                LspAnswer::Dropped
            } else {
                LspAnswer::Failed("language server stopped".into())
            };
            self.answer(p.query, answer);
        }
    }

    fn answer(&self, id: u64, answer: LspAnswer) {
        self.emit(LspEvent::Answer { id, answer });
    }

    /// 位置について尋ねる。
    /// `tries` は、言語サーバーに断られて送り直した回数。
    fn query(&mut self, id: u64, doc: DocId, pos: usize, kind: LspQuery, tries: u8) {
        let Some(e) = self.docs.get(&doc).filter(|e| e.opened) else {
            self.answer(id, LspAnswer::Unsupported);
            return;
        };
        let Some(s) = self.servers.get(&e.server) else {
            self.answer(id, LspAnswer::Unsupported);
            return;
        };
        let (Some(conn), Some(caps)) = (&s.conn, &s.caps) else {
            self.answer(id, LspAnswer::Unsupported);
            return;
        };
        let supported = match &kind {
            LspQuery::Completion { .. } => caps.completion,
            LspQuery::Hover => caps.hover,
            LspQuery::Definition => caps.definition,
            LspQuery::Implementation => caps.implementation,
            LspQuery::TypeDefinition => caps.type_definition,
            LspQuery::References => caps.references,
            LspQuery::Rename(_) => caps.rename,
            LspQuery::Format { range: None, .. } => caps.format,
            LspQuery::Format { range: Some(_), .. } => caps.format_range,
            LspQuery::CodeActions { .. } => caps.code_action,
            LspQuery::Action(_) | LspQuery::Execute(_) | LspQuery::SymbolLocation { .. } => true,
            LspQuery::Signature { .. } => caps.signature,
            LspQuery::DocumentSymbols => caps.document_symbols,
            LspQuery::WorkspaceSymbols(_) => caps.workspace_symbols,
        };
        if !supported {
            self.answer(id, LspAnswer::Unsupported);
            return;
        }
        let enc = caps.encoding;
        let p = evo_lsp::pos::to_lsp(&e.text, pos, enc);
        let span = |r: &std::ops::Range<usize>| evo_lsp::Range {
            start: evo_lsp::pos::to_lsp(&e.text, r.start, enc),
            end: evo_lsp::pos::to_lsp(&e.text, r.end, enc),
        };
        let mut params = protocol::position_params(&e.uri, p);
        let method = match &kind {
            LspQuery::Completion { trigger } => {
                params["context"] = match trigger {
                    Some(c) => json!({"triggerKind": 2, "triggerCharacter": c.to_string()}),
                    None => json!({"triggerKind": 1}),
                };
                "textDocument/completion"
            }
            LspQuery::Hover => "textDocument/hover",
            LspQuery::Definition => "textDocument/definition",
            LspQuery::Implementation => "textDocument/implementation",
            LspQuery::TypeDefinition => "textDocument/typeDefinition",
            LspQuery::References => {
                params["context"] = json!({"includeDeclaration": true});
                "textDocument/references"
            }
            LspQuery::Rename(name) => {
                params["newName"] = json!(name);
                "textDocument/rename"
            }
            LspQuery::Format {
                range,
                width,
                spaces,
            } => {
                params = protocol::doc_only(&e.uri);
                params["options"] = json!({"tabSize": width, "insertSpaces": spaces});
                match range {
                    None => "textDocument/formatting",
                    Some(r) => {
                        params["range"] = json!(span(r));
                        "textDocument/rangeFormatting"
                    }
                }
            }
            LspQuery::CodeActions { range, only } => {
                let r = span(range);
                let near: Vec<&Value> = e
                    .raw_diags
                    .iter()
                    .filter(|d| {
                        d.get("range")
                            .and_then(|v| serde_json::from_value::<evo_lsp::Range>(v.clone()).ok())
                            .is_some_and(|d| d.start <= r.end && r.start <= d.end)
                    })
                    .collect();
                params = protocol::doc_only(&e.uri);
                params["range"] = json!(r);
                params["context"] = json!({"diagnostics": near, "triggerKind": 1});
                if let Some(o) = only {
                    params["context"]["only"] = json!([o]);
                }
                "textDocument/codeAction"
            }
            LspQuery::Action(raw) => {
                let action: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
                let whole = action.get("command").is_some_and(Value::is_string);
                if !caps.code_action_resolve || whole || coding::action_parts(&action).0.is_some() {
                    let answer = self.action_answer(&action, enc);
                    self.answer(id, answer);
                    return;
                }
                params = action;
                "codeAction/resolve"
            }
            LspQuery::Execute(command) => {
                params = serde_json::from_str(command).unwrap_or(Value::Null);
                "workspace/executeCommand"
            }
            LspQuery::Signature { trigger, again } => {
                params["context"] = json!({
                    "triggerKind": match trigger {
                        Some(_) => 2,
                        None if *again => 3,
                        None => 1,
                    },
                    "isRetrigger": again,
                });
                if let Some(c) = trigger {
                    params["context"]["triggerCharacter"] = json!(c.to_string());
                }
                "textDocument/signatureHelp"
            }
            LspQuery::DocumentSymbols => {
                params = protocol::doc_only(&e.uri);
                "textDocument/documentSymbol"
            }
            LspQuery::WorkspaceSymbols(q) => {
                params = json!({ "query": q });
                "workspace/symbol"
            }
            LspQuery::SymbolLocation {
                path,
                line,
                character,
            } => {
                let at = evo_lsp::Position {
                    line: *line,
                    character: *character,
                };
                let answer = match self.text_of(path) {
                    Some((t, _)) => {
                        let b = evo_lsp::pos::from_lsp(&t, at, enc);
                        let line = t.line_of(b);
                        LspAnswer::Locations(vec![LspLocation {
                            path: path.clone(),
                            line,
                            column: b - t.line_start(line),
                            preview: String::new(),
                        }])
                    }
                    None => LspAnswer::Failed(format!("cannot read {}", path.display())),
                };
                self.answer(id, answer);
                return;
            }
        };
        match conn.request(method, params) {
            Ok(rpc) => self.pending.push(Pending {
                server: e.server,
                rpc,
                query: id,
                doc,
                version: e.version,
                tries,
                kind,
                pos,
                text: e.text.clone(),
            }),
            Err(err) => self.answer(id, LspAnswer::Failed(err.to_string())),
        }
    }

    /// ファイルの本文 (開いている文書なら係が持つもの、なければファイルを読む)。
    fn text_of(&self, path: &Path) -> Option<(Text, Option<(DocId, u64)>)> {
        let u = uri::path_to_uri(path);
        if let Some((d, e)) = self.docs.iter().find(|(_, e)| e.uri == u) {
            return Some((e.text.clone(), Some((*d, e.version))));
        }
        crate::load::load_simple(self.fs.as_ref(), path, None)
            .ok()
            .filter(|l| l.roundtrip_error.is_none())
            .map(|l| (l.text, None))
    }

    /// 答えを Core の形にする。
    fn convert(&self, p: &Pending, result: &Value) -> LspAnswer {
        let enc = self
            .servers
            .get(&p.server)
            .and_then(|s| s.caps.as_ref())
            .map_or(evo_lsp::PosEncoding::Utf16, |c| c.encoding);
        let byte = |t: &Text, r: &evo_lsp::Range| {
            let s = evo_lsp::pos::from_lsp(t, r.start, enc);
            let e = evo_lsp::pos::from_lsp(t, r.end, enc).max(s);
            s..e
        };
        let line_text =
            |t: &Text, line: usize| t.slice_to_string(t.line_start(line)..t.line_end(line));
        match &p.kind {
            LspQuery::Completion { .. } => {
                let (entries, incomplete) = protocol::parse_completion(result);
                let head = word_start(&p.text, p.pos);
                let (entries, cut) = limit_completions(entries, &p.text, &head);
                let items = entries
                    .into_iter()
                    .map(|c| CompletionItem {
                        range: match &c.edit.0 {
                            Some(r) => byte(&p.text, r),
                            None => head.clone(),
                        },
                        insert: c.edit.1,
                        extra: c
                            .additional
                            .iter()
                            .map(|(r, s)| (byte(&p.text, r), s.clone()))
                            .collect(),
                        label: c.label,
                        detail: c.detail,
                        filter: c.filter,
                        snippet: c.snippet,
                        as_is: c.as_is,
                    })
                    .collect();
                LspAnswer::Completion {
                    items,
                    incomplete: incomplete || cut,
                }
            }
            LspQuery::Hover => LspAnswer::Hover(protocol::parse_hover(result)),
            LspQuery::Definition
            | LspQuery::Implementation
            | LspQuery::TypeDefinition
            | LspQuery::References => {
                let mut out = Vec::new();
                let mut cache: HashMap<PathBuf, Option<Text>> = HashMap::new();
                for (u, r) in protocol::parse_locations(result) {
                    let Some(path) = uri::uri_to_path(&u) else {
                        continue;
                    };
                    let t = cache
                        .entry(path.clone())
                        .or_insert_with(|| self.text_of(&path).map(|x| x.0))
                        .clone();
                    let (line, column, preview) = match &t {
                        Some(t) => {
                            let b = evo_lsp::pos::from_lsp(t, r.start, enc);
                            let line = t.line_of(b);
                            (line, b - t.line_start(line), line_text(t, line))
                        }
                        None => (r.start.line as usize, 0, String::new()),
                    };
                    out.push(LspLocation {
                        path,
                        line,
                        column,
                        preview,
                    });
                }
                LspAnswer::Locations(out)
            }
            LspQuery::Rename(_) => match self.file_edits(result, enc) {
                Ok(files) => LspAnswer::Rename(files),
                Err(e) => LspAnswer::Failed(e),
            },
            LspQuery::Format { .. } => match coding::parse_text_edits(result) {
                Some(list) => LspAnswer::Format(
                    list.into_iter()
                        .map(|(r, s)| (byte(&p.text, &r), s))
                        .collect(),
                ),
                None => LspAnswer::Failed("invalid text edits".into()),
            },
            LspQuery::CodeActions { only, .. } => LspAnswer::CodeActions(
                coding::parse_code_actions(result)
                    .into_iter()
                    // 種類を絞ったのに、ほかの種類も返す言語サーバーがある
                    .filter(|a| {
                        only.is_none_or(|o| {
                            a.kind
                                .strip_prefix(o)
                                .is_some_and(|r| r.is_empty() || r.starts_with('.'))
                        })
                    })
                    .map(|a| LspCodeAction {
                        title: a.title,
                        kind: a.kind,
                        raw: a.raw.to_string(),
                    })
                    .collect(),
            ),
            LspQuery::Action(_) => self.action_answer(result, enc),
            LspQuery::Execute(_) => LspAnswer::Executed,
            LspQuery::Signature { .. } => match coding::parse_signatures(result) {
                Some((list, index)) => LspAnswer::Signature {
                    list: list
                        .into_iter()
                        .map(|s| LspSignature {
                            label: s.label,
                            active: s.active,
                        })
                        .collect(),
                    index,
                },
                None => LspAnswer::Signature {
                    list: Vec::new(),
                    index: 0,
                },
            },
            LspQuery::DocumentSymbols => {
                let mut list: Vec<Symbol> = coding::parse_document_symbols(result, MAX_SYMBOLS)
                    .into_iter()
                    .map(|s| Symbol {
                        name: s.name,
                        kind: SymbolKind::from_lsp(s.kind),
                        depth: s.depth,
                        pos: evo_lsp::pos::from_lsp(&p.text, s.at, enc),
                        range: byte(&p.text, &s.range),
                    })
                    .collect();
                list.sort_by_key(|s| (s.range.start, s.depth));
                LspAnswer::DocumentSymbols(list)
            }
            LspQuery::WorkspaceSymbols(_) => LspAnswer::WorkspaceSymbols(
                coding::parse_workspace_symbols(result, MAX_WORKSPACE_SYMBOLS)
                    .into_iter()
                    .filter_map(|s| {
                        Some(WorkspaceSymbol {
                            path: uri::uri_to_path(&s.uri)?,
                            name: s.name,
                            kind: SymbolKind::from_lsp(s.kind),
                            container: s.container,
                            line: s.at.line,
                            character: s.at.character,
                        })
                    })
                    .collect(),
            ),
            // `query` で答えている
            LspQuery::SymbolLocation { .. } => LspAnswer::Unsupported,
        }
    }

    /// コードアクションの編集とコマンド。
    fn action_answer(&self, action: &Value, enc: evo_lsp::PosEncoding) -> LspAnswer {
        let (edit, command) = coding::action_parts(action);
        let files = match edit.map(|e| self.file_edits(e, enc)) {
            Some(Err(e)) => return LspAnswer::Failed(e),
            Some(Ok(files)) => files,
            None => Vec::new(),
        };
        LspAnswer::Action {
            files,
            command: command.map(|c| c.to_string()),
        }
    }

    /// `WorkspaceEdit` を、ファイルごとの本文の位置の編集にする。
    fn file_edits(
        &self,
        edit: &Value,
        enc: evo_lsp::PosEncoding,
    ) -> Result<Vec<LspFileEdit>, String> {
        let files = protocol::parse_workspace_edit(edit).map_err(|e| match e {
            protocol::EditError::FileOperation => "file operations are not supported".to_string(),
            protocol::EditError::Invalid => "invalid workspace edit".to_string(),
        })?;
        let line_text =
            |t: &Text, line: usize| t.slice_to_string(t.line_start(line)..t.line_end(line));
        let mut out: Vec<LspFileEdit> = Vec::new();
        for (u, edits) in files {
            let Some(path) = uri::uri_to_path(&u) else {
                continue;
            };
            let Some((t, doc)) = self.text_of(&path) else {
                return Err(format!("cannot read {}", path.display()));
            };
            let mut list: Vec<LspTextEdit> = edits
                .iter()
                .map(|(r, s)| {
                    let start = evo_lsp::pos::from_lsp(&t, r.start, enc);
                    let range = start..evo_lsp::pos::from_lsp(&t, r.end, enc).max(start);
                    let line = t.line_of(range.start);
                    LspTextEdit {
                        column: range.start - t.line_start(line),
                        old: t.slice_to_string(range.clone()),
                        range,
                        text: s.clone(),
                        line,
                        before: line_text(&t, line),
                        after: String::new(),
                    }
                })
                .collect();
            // 同じファイルが2回に分かれて届くことがある
            let known = out.iter().position(|f| f.path == path);
            if let Some(i) = known {
                list.splice(0..0, std::mem::take(&mut out[i].edits));
            }
            list.sort_by_key(|e| e.range.start);
            if list.windows(2).any(|w| w[0].range.end > w[1].range.start) {
                return Err("overlapping edits".into());
            }
            fill_after(&t, &mut list);
            match known {
                Some(i) => out[i].edits = list,
                None => out.push(LspFileEdit {
                    path,
                    doc,
                    edits: list,
                }),
            }
        }
        Ok(out)
    }

    /// 言語サーバーからの本文の書き換えの求め。利用者が選んだコマンドの答えを待っている間だけ
    /// 受ける (04 §11.3.1)。
    fn apply_edit(&mut self, server: u64, rid: Value, edit: &Value) {
        let waiting = self
            .pending
            .iter()
            .rev()
            .find(|p| p.server == server && matches!(p.kind, LspQuery::Execute(_)))
            .map(|p| p.query);
        let enc = self
            .servers
            .get(&server)
            .and_then(|s| s.caps.as_ref())
            .map(|c| c.encoding);
        if let (Some(query), Some(enc)) = (waiting, enc) {
            match self.file_edits(edit, enc) {
                Ok(files) => {
                    let token = self.next_apply;
                    self.next_apply += 1;
                    self.applying.insert(token, (server, rid));
                    self.emit(LspEvent::ApplyEdit {
                        token,
                        query,
                        files,
                    });
                    return;
                }
                Err(e) => log::warn!("言語サーバーの求めた編集を当てられない: {e}"),
            }
        }
        self.respond_apply(server, rid, false);
    }

    fn respond_apply(&self, server: u64, rid: Value, applied: bool) {
        if let Some(c) = self.servers.get(&server).and_then(|s| s.conn.as_ref()) {
            let _ = c.respond(rid, json!({ "applied": applied }));
        }
    }

    fn server_ids(&self, doc: Option<DocId>) -> Vec<u64> {
        match doc {
            Some(d) => self.docs.get(&d).map(|e| e.server).into_iter().collect(),
            None => self.servers.keys().copied().collect(),
        }
    }

    /// 根を決める (開いたフォルダ、なければファイルから上へ根の印を探す。04 §11.1)。
    fn root_of(&self, o: &LspOpen) -> PathBuf {
        if let Some(f) = &o.folder {
            return f.clone();
        }
        let start = o.path.parent().unwrap_or(Path::new(""));
        let mut dir = Some(start);
        while let Some(d) = dir {
            if servers::ROOT_MARKERS
                .iter()
                .any(|m| self.fs.exists(&d.join(m)))
            {
                return d.to_path_buf();
            }
            dir = d.parent();
        }
        start.to_path_buf()
    }

    fn open(&mut self, o: LspOpen) {
        // 起動のしかた: 設定があればそれ、なければ組み込みの表の前から
        let candidates: Vec<(String, Vec<String>)> = match &o.command {
            Some((c, a)) => vec![(c.clone(), a.clone())],
            None => servers::builtin(o.language)
                .into_iter()
                .map(|c| (c.program, c.args))
                .collect(),
        };
        if candidates.is_empty() {
            self.emit(LspEvent::Detached(o.doc));
            return;
        }
        let found = candidates
            .iter()
            .find_map(|(p, a)| (self.resolve)(p).map(|path| (path, a.clone())));
        let Some((program, args)) = found else {
            self.emit(LspEvent::Missing {
                language: o.language.to_string(),
                program: candidates[0].0.clone(),
            });
            self.emit(LspEvent::Detached(o.doc));
            return;
        };
        let root = self.root_of(&o);
        let init_options = o
            .init_options
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let existing = self
            .servers
            .iter()
            .find(|(_, s)| s.language == o.language && s.root == root)
            .map(|(id, _)| *id);
        let id = match existing {
            Some(id) => id,
            None => {
                let id = self.next_server;
                self.next_server += 1;
                self.servers.insert(
                    id,
                    Server {
                        language: o.language.to_string(),
                        root,
                        program,
                        args,
                        init_options,
                        snippets: o.snippets,
                        conn: None,
                        init_id: None,
                        caps: None,
                        state: LspServerState::Starting,
                        crashes: Vec::new(),
                        crash_count: 0,
                        stopping: false,
                        generation: 0,
                        published: Published::default(),
                    },
                );
                id
            }
        };
        self.docs.insert(
            o.doc,
            DocEntry {
                server: id,
                uri: uri::path_to_uri(&o.path),
                language: o.language,
                version: o.version,
                text: o.text,
                opened: false,
                raw_diags: Vec::new(),
            },
        );
        match self.servers.get(&id).map(|s| (s.conn.is_some(), s.state)) {
            Some((false, LspServerState::Starting)) => self.start(id),
            Some((true, LspServerState::Running)) => {
                self.did_open(o.doc);
                self.emit_state(id);
            }
            Some((_, state)) => self.emit(LspEvent::State {
                docs: vec![o.doc],
                state,
            }),
            None => {}
        }
    }

    /// 言語サーバーを起こして `initialize` を送る。
    fn start(&mut self, id: u64) {
        let me = self.me.clone();
        let Some(s) = self.servers.get_mut(&id) else {
            return;
        };
        s.generation += 1;
        let generation = s.generation;
        let mut cmd = ProcessCommand::new(&s.program).cwd(&s.root);
        for a in &s.args {
            cmd = cmd.arg(a);
        }
        s.state = LspServerState::Starting;
        s.caps = None;
        s.published = Published::default();
        s.stopping = false;
        let on_message = Box::new(move |m: Incoming| {
            let _ = me.send(Msg::Incoming(id, generation, m));
        });
        match Connection::start(self.spawner.as_ref(), &cmd, on_message) {
            Ok(conn) => {
                let params = protocol::initialize_params(
                    (self.product.name, self.product.version),
                    &s.root,
                    s.init_options.clone(),
                    s.snippets,
                );
                s.init_id = conn.request("initialize", params).ok();
                s.conn = Some(conn);
            }
            Err(e) => {
                s.state = LspServerState::Stopped;
                let language = s.language.clone();
                self.emit(LspEvent::Failed {
                    language,
                    reason: e.to_string(),
                });
            }
        }
        for e in self.docs.values_mut().filter(|e| e.server == id) {
            e.opened = false;
        }
        self.emit_state(id);
    }

    fn emit_state(&self, id: u64) {
        let Some(s) = self.servers.get(&id) else {
            return;
        };
        let docs: Vec<DocId> = self
            .docs
            .iter()
            .filter(|(_, e)| e.server == id)
            .map(|(d, _)| *d)
            .collect();
        if docs.is_empty() {
            return;
        }
        if s.state == LspServerState::Running
            && let Some(c) = &s.caps
        {
            self.emit(LspEvent::Triggers {
                docs: docs.clone(),
                chars: single_chars(&c.triggers),
                signature: single_chars(&c.signature_triggers),
            });
        }
        self.emit(LspEvent::State {
            docs,
            state: s.state,
        });
    }

    fn did_open(&mut self, doc: DocId) {
        let Some(e) = self.docs.get_mut(&doc) else {
            return;
        };
        let Some(conn) = self.servers.get(&e.server).and_then(|s| s.conn.as_ref()) else {
            return;
        };
        let v = i64::try_from(e.version).unwrap_or(i64::MAX);
        let params = protocol::did_open(&e.uri, servers::language_id(e.language), v, &e.text);
        if conn.notify("textDocument/didOpen", params).is_ok() {
            e.opened = true;
        }
    }

    fn incoming(&mut self, id: u64, m: Incoming) {
        match m {
            Incoming::Response { id: rid, result } => {
                if let Some(i) = self
                    .pending
                    .iter()
                    .position(|p| p.server == id && p.rpc == rid)
                {
                    let p = self.pending.remove(i);
                    if matches!(&result, Err(e) if e.code == CONTENT_MODIFIED)
                        && p.tries < CONTENT_MODIFIED_TRIES
                        && !asked_again(&p.kind)
                        && !matches!(p.kind, LspQuery::Execute(_))
                        && self
                            .docs
                            .get(&p.doc)
                            .is_some_and(|e| e.version == p.version)
                    {
                        self.query(p.query, p.doc, p.pos, p.kind, p.tries + 1);
                        return;
                    }
                    let answer = match &result {
                        Ok(v) => self.convert(&p, v),
                        // 言語サーバーの側でやめた (取り消し、本文が変わった。ADR-0093)
                        Err(e) if asked_again(&p.kind) && (-32802..=-32800).contains(&e.code) => {
                            LspAnswer::Dropped
                        }
                        // 取り消した問い合わせ
                        Err(e) if e.code == -32800 => return,
                        Err(e) => {
                            log::warn!("言語サーバーが問い合わせに答えられなかった ({})", e.code);
                            LspAnswer::Failed(e.message.clone())
                        }
                    };
                    self.answer(p.query, answer);
                    return;
                }
                let Some(s) = self.servers.get_mut(&id) else {
                    return;
                };
                if s.init_id == Some(rid) {
                    s.init_id = None;
                    match result {
                        Ok(r) => {
                            s.caps = Some(protocol::parse_capabilities(&r));
                            s.state = LspServerState::Running;
                            if let Some(c) = &s.conn {
                                let _ = c.notify("initialized", json!({}));
                            }
                            let docs: Vec<DocId> = self
                                .docs
                                .iter()
                                .filter(|(_, e)| e.server == id)
                                .map(|(d, _)| *d)
                                .collect();
                            for d in docs {
                                self.did_open(d);
                            }
                            self.emit_state(id);
                        }
                        Err(e) => {
                            let language = s.language.clone();
                            stop_server(s);
                            s.state = LspServerState::Stopped;
                            self.emit(LspEvent::Failed {
                                language,
                                reason: e.message,
                            });
                            self.emit_state(id);
                        }
                    }
                }
            }
            Incoming::Notification { method, params } => {
                if method == "textDocument/publishDiagnostics" {
                    self.diagnostics(id, &params);
                }
            }
            Incoming::ApplyEdit { id: rid, edit } => self.apply_edit(id, rid, &edit),
            Incoming::Exited => self.exited(id),
        }
    }

    fn diagnostics(&mut self, id: u64, params: &Value) {
        let Some((u, version, items)) = protocol::parse_diagnostics(params) else {
            return;
        };
        let Some(enc) = self
            .servers
            .get(&id)
            .and_then(|s| s.caps.as_ref())
            .map(|c| c.encoding)
        else {
            return;
        };
        let target = uri::uri_to_path(&u);
        if let (Some(path), Some(s)) = (&target, self.servers.get_mut(&id)) {
            s.published.put(path.clone(), &items);
        }
        let raw = params.get("diagnostics").and_then(Value::as_array);
        let mut found = Vec::new();
        for (doc, e) in &mut self.docs {
            if e.server != id {
                continue;
            }
            let same = e.uri == u
                || target
                    .as_deref()
                    .zip(uri::uri_to_path(&e.uri))
                    .is_some_and(|(a, b)| a == b);
            if !same {
                continue;
            }
            // 前の本文についての診断は、位置が合わない (新しい本文の分が後から届く)
            if version.is_some_and(|v| u64::try_from(v).is_ok_and(|v| v < e.version)) {
                continue;
            }
            let mut out: Vec<Diag> = items
                .iter()
                .map(|d| {
                    let s = evo_lsp::pos::from_lsp(&e.text, d.range.start, enc);
                    let t = evo_lsp::pos::from_lsp(&e.text, d.range.end, enc).max(s);
                    Diag {
                        range: s..t,
                        severity: severity(d.severity),
                        message: diag_message(d),
                    }
                })
                .collect();
            out.sort_by_key(|d| d.range.start);
            e.raw_diags = raw
                .into_iter()
                .flatten()
                .take(protocol::MAX_DIAGNOSTICS)
                .cloned()
                .collect();
            found.push(LspEvent::Diagnostics {
                doc: *doc,
                version: e.version,
                items: out,
            });
        }
        for e in found {
            self.emit(e);
        }
    }

    fn exited(&mut self, id: u64) {
        let Some(s) = self.servers.get_mut(&id) else {
            return;
        };
        if s.stopping || s.conn.is_none() {
            return;
        }
        let conn = s.conn.take();
        s.caps = None;
        s.published = Published::default();
        s.crash_count += 1;
        // 初期化が済む前に終わったら、起こし直しても同じなので、わけを知らせて止める (ADR-0111)
        if s.init_id.take().is_some() {
            s.state = LspServerState::Stopped;
            let language = s.language.clone();
            let report = conn.map(|c| c.exit_report()).unwrap_or_default();
            log::warn!(
                "言語サーバー ({language}) が初期化の前に終わった (終了コード {:?})",
                report.code
            );
            self.forget_requests(id);
            self.emit(LspEvent::NotStarted {
                language,
                code: report.code,
                reason: servers::error_line(&report.stderr).map(|l| clip(l, MAX_REASON)),
                fix: servers::rustup_fix(&report.stderr),
            });
            for e in self.docs.values_mut().filter(|e| e.server == id) {
                e.opened = false;
            }
            self.emit_state(id);
            return;
        }
        drop(conn);
        let now = Instant::now();
        s.crashes.retain(|t| now.duration_since(*t) < CRASH_WINDOW);
        s.crashes.push(now);
        let language = s.language.clone();
        let gave_up = s.crashes.len() > CRASH_LIMIT;
        if gave_up {
            s.state = LspServerState::Stopped;
        }
        self.forget_requests(id);
        if gave_up {
            self.emit(LspEvent::Crashed {
                language,
                gave_up: true,
            });
            for e in self.docs.values_mut().filter(|e| e.server == id) {
                e.opened = false;
            }
            self.emit_state(id);
            return;
        }
        self.emit(LspEvent::Crashed {
            language,
            gave_up: false,
        });
        self.start(id);
    }

    /// すべての言語サーバーを終える (`shutdown` と `exit`、1秒で終わらなければ止める)。
    fn shutdown_all(&mut self) {
        let deadline = Instant::now() + SHUTDOWN_WAIT;
        let mut conns = Vec::new();
        for s in self.servers.values_mut() {
            s.stopping = true;
            if let Some(c) = s.conn.take() {
                let _ = c.request("shutdown", Value::Null);
                let _ = c.notify("exit", Value::Null);
                conns.push(c);
            }
        }
        while Instant::now() < deadline && conns.iter().any(|c| !c.exited()) {
            std::thread::sleep(Duration::from_millis(20));
        }
        // 残っているものは Connection を捨てるときに止まる
        drop(conns);
        self.servers.clear();
    }
}

/// カーソルの前の単語の範囲 (補完の候補に範囲がないとき)。
fn word_start(t: &Text, pos: usize) -> std::ops::Range<usize> {
    let pos = pos.min(t.len_bytes());
    evo_core::words::name_start(t, pos)..pos
}

/// 1文字の文字列だけを文字にする。
fn single_chars(list: &[String]) -> Vec<char> {
    list.iter()
        .filter_map(|t| {
            let mut it = t.chars();
            let c = it.next()?;
            it.next().is_none().then_some(c)
        })
        .collect()
}

/// 置き換えた後の行の中身を求める (同じ行の編集はまとめて当てる)。
fn fill_after(t: &Text, list: &mut [LspTextEdit]) {
    let mut i = 0;
    while i < list.len() {
        let line = list[i].line;
        let start = t.line_start(line);
        let end = t.line_end(line);
        let mut j = i;
        while j < list.len() && list[j].line == line {
            j += 1;
        }
        let mut after = String::new();
        let mut at = start;
        for e in &list[i..j] {
            let s = e.range.start.max(at);
            after.push_str(&t.slice_to_string(at..s));
            after.push_str(&e.text);
            at = e.range.end.max(s);
        }
        if at < end {
            after.push_str(&t.slice_to_string(at..end));
        }
        // 改行を含む置き換えは1行目だけ見せる
        let after = after.lines().next().unwrap_or_default().to_string();
        for e in &mut list[i..j] {
            e.after = after.clone();
        }
        i = j;
    }
}

/// 1つの言語サーバーを終える (待たずに `exit` まで送り、つながりを捨てる)。
/// 長すぎる行を切る。
fn clip(line: &str, max: usize) -> String {
    match line.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_string(),
    }
}

fn stop_server(s: &mut Server) {
    s.stopping = true;
    s.caps = None;
    s.init_id = None;
    s.published = Published::default();
    if let Some(c) = s.conn.take() {
        let _ = c.request("shutdown", Value::Null);
        let _ = c.notify("exit", Value::Null);
        // 少しだけ待ち、終わらなければ止める
        let deadline = Instant::now() + Duration::from_millis(200);
        while Instant::now() < deadline && !c.exited() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests;

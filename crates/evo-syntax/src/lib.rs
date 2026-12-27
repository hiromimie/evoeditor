//! evo-syntax: 構文の色付け (04 §9、ADR-0018、ADR-0054)。
//!
//! tree-sitter はこのクレートの中だけで使う。文書ごとの木を [`Engine`] が持ち、
//! 依頼 ([`SyntaxRequest`]) を受けて、差分で解析し直し、範囲の色 ([`SyntaxResult`]) を返す。
//! [`spawn`] は [`Engine`] を専用のスレッドで回す。
//! 2MB を超える文書と、文法を持たない言語 ([`LITE_LANGUAGES`]) は、木を作らずに行ごとの字句解析で
//! 色を付ける (`lite`、04 §9.5、§9.6、ADR-0058)。

mod grammar;
mod lite;
mod named;
mod symbols;

use std::collections::HashMap;
use std::ops::{ControlFlow, Range};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use evo_core::jobs::{DocId, ServiceEvent, Symbol, SyntaxRequest, SyntaxResult, SyntaxSpan};
use evo_text::{ChangeSet, Text};
use streaming_iterator::StreamingIterator;
use tree_sitter::{InputEdit, ParseOptions, Parser, Point, QueryCursor, Tree};

pub use grammar::{LANGUAGES, LITE_LANGUAGES, STYLE_NAMES, has_language};

/// 1回の解析の時間の上限 (04 §9.2)。
pub const PARSE_TIMEOUT: Duration = Duration::from_millis(500);

/// 文書ごとの木。
struct DocTree {
    language: &'static str,
    text: Text,
    tree: Option<Tree>,
    /// 木が本文に追いついていない (変更を伝えたが、まだ解析していない)
    dirty: bool,
}

/// 文書ごとの木を持ち、依頼を処理する。
pub struct Engine {
    docs: HashMap<DocId, DocTree>,
    /// 簡易の色付けの文書 (04 §9.5)
    lites: HashMap<DocId, lite::LiteDoc>,
    parser: Parser,
    cursor: QueryCursor,
    timeout: Duration,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("docs", &self.docs.len())
            .finish()
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    /// 作る。
    pub fn new() -> Self {
        Self {
            docs: HashMap::new(),
            lites: HashMap::new(),
            parser: Parser::new(),
            cursor: QueryCursor::new(),
            timeout: PARSE_TIMEOUT,
        }
    }

    /// 解析の時間の上限を変える (試験用)。
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// 持っている文書の数 (木と簡易の色付け)。
    pub fn len(&self) -> usize {
        self.docs.len() + self.lites.len()
    }

    /// 文書を持っていないか。
    pub fn is_empty(&self) -> bool {
        self.docs.is_empty() && self.lites.is_empty()
    }

    /// 依頼を処理する。色を求めたら結果を返す。
    pub fn handle(&mut self, req: SyntaxRequest) -> Option<SyntaxResult> {
        self.process(req, true)
    }

    /// 文書のシンボル (04 §11.3.1)。規則のない言語と、時間切れでは `None`。
    /// 色付けの木とは別に、渡された本文を解析する。
    pub fn symbols(&mut self, language: &'static str, text: &Text) -> Option<Vec<Symbol>> {
        if !symbols::supported(language) {
            return None;
        }
        let cfg = grammar::config(language)?;
        let tree = parse(&mut self.parser, cfg, language, text, None, self.timeout)?;
        Some(symbols::collect(&mut self.cursor, language, &tree, text))
    }

    /// `name` の定義 (`definitions`) か、使っている所の位置 (04 §11.3.4)。使っている所は、
    /// 文字列とコメントの中を除く。規則のない言語と、定義を探すときの時間切れでは `None`。
    pub fn named(
        &mut self,
        language: &'static str,
        text: &Text,
        name: &str,
        definitions: bool,
    ) -> Option<Vec<usize>> {
        if !symbols::supported(language) {
            return None;
        }
        let cfg = grammar::config(language)?;
        let tree = parse(&mut self.parser, cfg, language, text, None, self.timeout);
        if definitions {
            let list = symbols::collect(&mut self.cursor, language, &tree?, text);
            return Some(named::definitions(language, text, &list, name));
        }
        // 時間切れなら、文字列とコメントも含めて出す
        Some(named::uses(language, text, tree.as_ref(), name))
    }

    /// 依頼を処理して、Core への知らせにする。
    pub fn answer(&mut self, req: SyntaxRequest) -> Option<ServiceEvent> {
        self.respond(req, true)
    }

    fn respond(&mut self, req: SyntaxRequest, compute: bool) -> Option<ServiceEvent> {
        match req {
            SyntaxRequest::Symbols {
                doc,
                version,
                language,
                text,
            } => Some(ServiceEvent::Symbols {
                doc,
                version,
                list: self.symbols(language, &text),
            }),
            req => self.process(req, compute).map(ServiceEvent::Syntax),
        }
    }

    /// 依頼を処理する。`compute` が偽なら、本文と変更を受け取るだけにして解析しない
    /// (後に同じ文書の依頼が控えているとき)。
    fn process(&mut self, req: SyntaxRequest, compute: bool) -> Option<SyntaxResult> {
        match req {
            SyntaxRequest::Close(doc) => {
                self.docs.remove(&doc);
                self.lites.remove(&doc);
                None
            }
            SyntaxRequest::Update {
                doc,
                version,
                language,
                text,
                changes,
                range,
                lite: true,
            } => {
                self.docs.remove(&doc);
                self.receive_lite(doc, language, text, changes);
                if !compute {
                    return None;
                }
                let spans = self
                    .lites
                    .get_mut(&doc)
                    .map(|d| d.highlight(range.clone()))
                    .unwrap_or_default();
                let len = self.lites.get(&doc).map_or(0, |d| d.text.len_bytes());
                Some(SyntaxResult {
                    doc,
                    version,
                    range: range.start.min(len)..range.end.min(len),
                    spans,
                    timed_out: false,
                })
            }
            SyntaxRequest::Update {
                doc,
                version,
                language,
                text,
                changes,
                range,
                lite: false,
            } => {
                self.lites.remove(&doc);
                self.receive(doc, language, text, changes);
                if !compute {
                    return None;
                }
                Some(self.compute(doc, version, range))
            }
            _ => None,
        }
    }

    /// 簡易の色付けの本文と変更を受け取る。
    fn receive_lite(
        &mut self,
        doc: DocId,
        language: &'static str,
        text: Text,
        changes: Option<ChangeSet>,
    ) {
        match (self.lites.get_mut(&doc), changes) {
            (Some(d), Some(cs)) if d.language == language => d.edit(text, &cs),
            (Some(d), None) if d.language == language => d.reset(text),
            _ => match lite::LiteDoc::new(language, text) {
                Some(d) => {
                    self.lites.insert(doc, d);
                }
                None => {
                    self.lites.remove(&doc);
                }
            },
        }
    }

    /// 本文と変更を受け取り、木に変更を伝える。
    fn receive(
        &mut self,
        doc: DocId,
        language: &'static str,
        text: Text,
        changes: Option<ChangeSet>,
    ) {
        match self.docs.get_mut(&doc) {
            Some(d) if d.language == language => {
                match (changes, d.tree.as_mut()) {
                    (Some(cs), Some(tree)) => {
                        if !cs.is_identity() {
                            for e in input_edits(&d.text, &cs) {
                                tree.edit(&e);
                            }
                            d.dirty = true;
                        }
                    }
                    _ => {
                        d.tree = None;
                        d.dirty = true;
                    }
                }
                d.text = text;
            }
            _ => {
                self.docs.insert(
                    doc,
                    DocTree {
                        language,
                        text,
                        tree: None,
                        dirty: true,
                    },
                );
            }
        }
    }

    /// 必要なら解析し直し、範囲の色を求める。
    fn compute(&mut self, doc: DocId, version: u64, range: Range<usize>) -> SyntaxResult {
        let mut out = SyntaxResult {
            doc,
            version,
            range: range.clone(),
            spans: Vec::new(),
            timed_out: false,
        };
        let Some(d) = self.docs.get_mut(&doc) else {
            return out;
        };
        let Some(cfg) = grammar::config(d.language) else {
            return out;
        };
        if d.dirty || d.tree.is_none() {
            let tree = parse(
                &mut self.parser,
                cfg,
                d.language,
                &d.text,
                d.tree.as_ref(),
                self.timeout,
            );
            match tree {
                Some(t) => {
                    d.tree = Some(t);
                    d.dirty = false;
                }
                None => {
                    d.tree = None;
                    out.timed_out = true;
                    return out;
                }
            }
        }
        let Some(tree) = d.tree.as_ref() else {
            return out;
        };
        let range = range.start.min(d.text.len_bytes())..range.end.min(d.text.len_bytes());
        out.range = range.clone();
        out.spans = highlight(&mut self.cursor, cfg, tree, &d.text, range);
        out
    }
}

/// 解析する。時間切れなら `None`。
fn parse(
    parser: &mut Parser,
    cfg: &grammar::Config,
    language: &str,
    text: &Text,
    old: Option<&Tree>,
    timeout: Duration,
) -> Option<Tree> {
    parser.set_language(&cfg.language).ok()?;
    let deadline = Instant::now() + timeout;
    let mut progress = |_: &tree_sitter::ParseState| {
        if Instant::now() > deadline {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    // Bash の文法の外部スキャナーは、ASCII でない文字で C の isdigit を呼び、表の外を
    // 読んで落ちることがある (「{」の直後など)。Bash だけ、ASCII でない文字の各バイトを
    // 同じ長さの `x` にして渡す (バイトの位置は変わらず、色付けにも影響しない)
    let mask = language == "bash";
    let mut input = |byte: usize, _: Point| -> std::borrow::Cow<'_, [u8]> {
        if byte >= text.len_bytes() {
            return std::borrow::Cow::Borrowed(&[]);
        }
        // Bash では ASCII でない文字を `x` に見せるので、文字の途中を求められることがある。
        // そのときは文字の頭から塊を取り、求められた位置から返す
        let start = floor_boundary(text, byte);
        let chunk = text
            .chunks(start..text.len_bytes())
            .next()
            .map_or(&[][..], str::as_bytes);
        let chunk = chunk.get(byte - start..).unwrap_or(&[]);
        if mask && !chunk.is_ascii() {
            let masked: Vec<u8> = chunk
                .iter()
                .map(|&b| if b.is_ascii() { b } else { b'x' })
                .collect();
            std::borrow::Cow::Owned(masked)
        } else {
            std::borrow::Cow::Borrowed(chunk)
        }
    };
    let tree = parser.parse_with_options(
        &mut input,
        old,
        Some(ParseOptions::new().progress_callback(&mut progress)),
    );
    parser.reset();
    tree
}

/// 変更セットを tree-sitter の変更の列にする。後ろの変更から伝えれば、前の位置は変わらない。
fn input_edits(old: &Text, cs: &ChangeSet) -> Vec<InputEdit> {
    let point = |byte: usize| {
        let row = old.line_of(byte);
        Point::new(row, byte - old.line_start(row))
    };
    cs.edits()
        .iter()
        .rev()
        .map(|e| {
            let start = point(e.range.start);
            let new_end = match e.text.rfind('\n') {
                Some(i) => Point::new(
                    start.row + e.text.matches('\n').count(),
                    e.text.len() - i - 1,
                ),
                None => Point::new(start.row, start.column + e.text.len()),
            };
            InputEdit {
                start_byte: e.range.start,
                old_end_byte: e.range.end,
                new_end_byte: e.range.start + e.text.len(),
                start_position: start,
                old_end_position: point(e.range.end),
                new_end_position: new_end,
            }
        })
        .collect()
}

/// `at` 以下で一番近い文字の境目。
fn floor_boundary(text: &Text, mut at: usize) -> usize {
    at = at.min(text.len_bytes());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// `at` 以上で一番近い文字の境目。
fn ceil_boundary(text: &Text, mut at: usize) -> usize {
    at = at.min(text.len_bytes());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// 範囲の色を求める。入れ子の内側と、同じ範囲なら先に書いた規則を優先する。
fn highlight(
    cursor: &mut QueryCursor,
    cfg: &grammar::Config,
    tree: &Tree,
    text: &Text,
    range: Range<usize>,
) -> Vec<SyntaxSpan> {
    if range.is_empty() {
        return Vec::new();
    }
    // (始まり, 終わり, 規則の番号, 名前の番号)
    let mut caps: Vec<(usize, usize, usize, u16)> = Vec::new();
    cursor.set_byte_range(range.clone());
    // Bash では ASCII でない文字を `x` に見せて解析するので (`compute`)、節の範囲が文字の
    // 途中で切れることがある。範囲は文字の境目まで広げて使う
    let provider = |node: tree_sitter::Node<'_>| {
        let r = node.byte_range();
        text.chunks(floor_boundary(text, r.start)..ceil_boundary(text, r.end))
            .map(str::as_bytes)
    };
    let mut matches = cursor.matches(&cfg.query, tree.root_node(), provider);
    while let Some(m) = matches.next() {
        for c in m.captures() {
            let Some(name) = cfg.names[c.index as usize] else {
                continue;
            };
            let r = c.node.byte_range();
            let r = floor_boundary(text, r.start)..ceil_boundary(text, r.end);
            let (s, e) = (r.start.max(range.start), r.end.min(range.end));
            if s < e {
                caps.push((s, e, m.pattern_index, name));
            }
        }
    }
    // 外側から内側へ、同じ範囲は後の規則から先の規則へ塗る (後から塗ったものが勝つ)
    caps.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then((b.1 - b.0).cmp(&(a.1 - a.0)))
            .then(b.2.cmp(&a.2))
    });
    let base = range.start;
    let mut paint = vec![u16::MAX; range.len()];
    for (s, e, _, n) in caps {
        paint[s - base..e - base].fill(n);
    }
    let mut out: Vec<SyntaxSpan> = Vec::new();
    let mut i = 0;
    while i < paint.len() {
        let n = paint[i];
        let mut j = i + 1;
        while j < paint.len() && paint[j] == n {
            j += 1;
        }
        if n != u16::MAX {
            out.push(SyntaxSpan {
                range: base + i..base + j,
                name: Arc::clone(&cfg.styles[n as usize]),
            });
        }
        i = j;
    }
    out
}

/// 色付けのスレッドへの窓口。
#[derive(Debug, Clone)]
pub struct SyntaxHandle {
    tx: Sender<SyntaxRequest>,
}

impl SyntaxHandle {
    /// 依頼を送る。
    pub fn send(&self, req: SyntaxRequest) {
        let _ = self.tx.send(req);
    }
}

/// 色付けのスレッドを起こす。結果は `deliver` で返す。窓口をすべて捨てるとスレッドは終わる。
pub fn spawn(deliver: Box<dyn Fn(ServiceEvent) + Send>) -> SyntaxHandle {
    let (tx, rx) = channel::<SyntaxRequest>();
    let r = std::thread::Builder::new()
        .name("evo-syntax".into())
        .spawn(move || run(&rx, deliver.as_ref()));
    if let Err(e) = r {
        log::warn!("構文の色付けのスレッドを起こせない: {e}");
    }
    SyntaxHandle { tx }
}

fn run(rx: &Receiver<SyntaxRequest>, deliver: &dyn Fn(ServiceEvent)) {
    let mut engine = Engine::new();
    while let Ok(first) = rx.recv() {
        // 溜まった依頼をまとめて受け、文書ごとに最後の依頼だけ色を求める
        let mut batch = vec![first];
        while let Ok(r) = rx.try_recv() {
            batch.push(r);
        }
        let last_of = |i: usize| {
            let doc = match &batch[i] {
                SyntaxRequest::Update { doc, .. } => *doc,
                _ => return true,
            };
            !batch[i + 1..].iter().any(|r| match r {
                SyntaxRequest::Update { doc: d, .. } | SyntaxRequest::Close(d) => *d == doc,
                _ => false,
            })
        };
        let flags: Vec<bool> = (0..batch.len()).map(last_of).collect();
        for (req, compute) in batch.into_iter().zip(flags) {
            let doc = match &req {
                SyntaxRequest::Update { doc, .. } | SyntaxRequest::Close(doc) => Some(*doc),
                _ => None,
            };
            // 1つの文書の色付けで落ちても、ほかの文書は続ける (06 §6.2、ADR-0092)
            let failed = match &req {
                SyntaxRequest::Symbols { doc, version, .. } => Some(ServiceEvent::Symbols {
                    doc: *doc,
                    version: *version,
                    list: None,
                }),
                _ => None,
            };
            let r = catch_unwind(AssertUnwindSafe(|| {
                if let Some(res) = engine.respond(req, compute) {
                    deliver(res);
                }
            }));
            if r.is_err() {
                log::error!("構文の色付けが途中で落ちた。その文書の木を作り直す");
                if let Some(doc) = doc {
                    engine.process(SyntaxRequest::Close(doc), false);
                }
                if let Some(e) = failed {
                    deliver(e);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

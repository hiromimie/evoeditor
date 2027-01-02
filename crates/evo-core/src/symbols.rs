//! シンボルの一覧と検索 (v0.6.14。04 §11.3.1、ADR-0094)。
//!
//! 文書のシンボルは、Markdown は見出し、ほかは言語サーバー、なければ構文の木から作る。
//! プロジェクトのシンボルは言語サーバーだけ。どちらも選ぶ枠 (05 §3.2.2) に出す。

use evo_text::Text;
use evo_ui::{Message, PaletteItem, ViewId};

use crate::core::{Core, Env};
use crate::document::Document;
use crate::fold::rank;
use crate::jobs::{
    DocId, LspAnswer, LspQuery, LspServerState, MAX_SYMBOLS, ServiceEffect, Symbol, SymbolKind,
    SyntaxRequest, WorkspaceSymbol,
};
use crate::lspquery::{Kind, Pending};
use crate::picks::Pick;
use crate::sanitize::sanitize;

/// シンボルの状態。
#[derive(Debug, Default)]
pub(crate) struct SymbolState {
    /// 出している文書のシンボル (文書、版、シンボル)
    list: Option<(DocId, u64, Vec<Symbol>)>,
    /// 構文の木から作るのを待っている (文書、版、ビュー)
    tree: Option<(DocId, u64, ViewId)>,
    /// プロジェクトのシンボル
    found: Vec<WorkspaceSymbol>,
    /// 最後に尋ねた文字
    asked: String,
    pending: Option<u64>,
}

/// 頭 (空白3つまでの後ろ) が `#`、`` ` ``、`~` の行 (行の番号、印の位置、印)。本文を頭から1回だけ
/// なぞる (行ごとに木をたどらない)。
fn marked_lines(text: &Text) -> Vec<(usize, usize, char)> {
    let mut out = Vec::new();
    let (mut line, mut base) = (0usize, 0usize);
    // 行の頭からの空白の数。頭の印を過ぎたら `None`
    let mut lead = Some(0usize);
    let mut cr = false;
    for s in text.chunks(0..text.len_bytes()) {
        for (i, &b) in s.as_bytes().iter().enumerate() {
            match b {
                b'\n' | b'\r' => {
                    if !(b == b'\n' && cr) {
                        line += 1;
                    }
                    lead = Some(0);
                }
                _ => {
                    if let Some(n) = lead {
                        lead = None;
                        match b {
                            b' ' if n < 3 => lead = Some(n + 1),
                            b'#' | b'`' | b'~' => out.push((line, base + i, char::from(b))),
                            _ => {}
                        }
                    }
                }
            }
            cr = b == b'\r';
        }
        base += s.len();
    }
    out
}

/// Markdown の見出し (行の番号、段、名前)。コードの囲みの中は除く。
pub(crate) fn headings(text: &Text) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    // 囲みの印と長さ
    let mut fence: Option<(char, usize)> = None;
    for (line, at, c) in marked_lines(text) {
        let s = text.slice_to_string(at..text.line_end(line));
        let n = s.chars().take_while(|x| *x == c).count();
        let rest = &s[n..];
        match fence {
            Some((f, len)) => {
                if c == f && n >= len && rest.trim().is_empty() {
                    fence = None;
                }
            }
            None if c != '#' => {
                if n >= 3 && !(c == '`' && rest.contains('`')) {
                    fence = Some((c, n));
                }
            }
            None => {
                if n <= 6 && (rest.is_empty() || rest.starts_with([' ', '\t'])) {
                    let name = rest.trim();
                    // 終わりの `#` は飾り
                    let bare = name.trim_end_matches('#');
                    let name = if bare.is_empty() || bare.ends_with([' ', '\t']) {
                        bare.trim_end()
                    } else {
                        name
                    };
                    out.push((line, n, name.to_string()));
                }
            }
        }
    }
    out
}

/// 見出しからシンボルを作る。
fn heading_symbols(text: &Text) -> Vec<Symbol> {
    let list = headings(text);
    let mut out: Vec<Symbol> = Vec::new();
    // 開いている見出し (段、`out` の番号)
    let mut open: Vec<(usize, usize)> = Vec::new();
    for (line, level, name) in list.into_iter().take(MAX_SYMBOLS) {
        let pos = text.line_start(line);
        while let Some((_, i)) = open.pop_if(|(l, _)| *l >= level) {
            out[i].range.end = pos;
        }
        open.push((level, out.len()));
        out.push(Symbol {
            name,
            kind: SymbolKind::Heading,
            depth: open.len() - 1,
            pos,
            range: pos..text.len_bytes(),
        });
    }
    out
}

impl Core {
    fn is_markdown(d: &Document) -> bool {
        d.language.is_some_and(|l| l.id == "markdown")
    }

    // ---- 文書のシンボル ----

    /// `lsp.document_symbols`。
    pub(crate) fn cmd_document_symbols(&mut self) {
        let v = self.cur_view();
        let (view, id, pos) = (v.id, v.doc, v.selection.primary().head);
        let d = self.cur_doc();
        if v.source.is_some() || !d.is_normal() || d.text.len_bytes() > crate::LARGE_FILE_BYTES {
            self.info("notice-no-symbol-rules");
            return;
        }
        if Self::is_markdown(d) {
            let (version, list) = (d.version, heading_symbols(&d.text));
            self.symbols_open(id, version, list);
            return;
        }
        let running = d
            .lsp
            .as_ref()
            .is_some_and(|l| l.state == LspServerState::Running);
        if running {
            let p = Pending {
                doc: id,
                view,
                version: d.version,
                pos,
                kind: Kind::DocumentSymbols,
            };
            self.lsp_send(p, LspQuery::DocumentSymbols);
        } else {
            self.symbols_from_tree(id, view);
        }
    }

    /// 構文の木から作る。
    fn symbols_from_tree(&mut self, id: DocId, view: ViewId) {
        let d = &self.docs[&id];
        let (Some(l), false) = (d.language, d.syntax.lite || d.syntax.too_large) else {
            self.info("notice-no-symbol-rules");
            return;
        };
        let req = SyntaxRequest::Symbols {
            doc: id,
            version: d.version,
            language: l.id,
            text: d.text.clone(),
        };
        self.q.symbols.tree = Some((id, d.version, view));
        self.emit(ServiceEffect::Syntax(req));
    }

    /// 構文の木から作った結果。
    pub(crate) fn tree_symbols(&mut self, doc: DocId, version: u64, list: Option<Vec<Symbol>>) {
        if self
            .q
            .symbols
            .tree
            .is_none_or(|(d, v, _)| (d, v) != (doc, version))
        {
            return;
        }
        let Some((_, _, view)) = self.q.symbols.tree.take() else {
            return;
        };
        let Some(list) = list else {
            self.info("notice-no-symbol-rules");
            return;
        };
        let p = Pending {
            doc,
            view,
            version,
            pos: 0,
            kind: Kind::DocumentSymbols,
        };
        self.symbols_answer(&p, list);
    }

    pub(crate) fn symbols_answer(&mut self, p: &Pending, list: Vec<Symbol>) {
        if self.lsp_answer_fits(p) {
            self.symbols_open(p.doc, p.version, list);
        }
    }

    /// 選ぶ枠に出す。カーソルを含む、一番内側のシンボルを選んでおく。
    fn symbols_open(&mut self, doc: DocId, version: u64, list: Vec<Symbol>) {
        if list.is_empty() {
            self.info("notice-no-symbols");
            return;
        }
        let head = self.cur_view().selection.primary().head;
        let at = list
            .iter()
            .rposition(|s| s.range.start.min(s.pos) <= head && head < s.range.end)
            .unwrap_or_else(|| {
                list.partition_point(|s| s.range.start <= head)
                    .saturating_sub(1)
            });
        self.q.symbols.list = Some((doc, version, list));
        self.open_pick(Pick::Symbols, at);
    }

    /// 答えが得られなかった。シンボルの問い合わせなら、扱って `true`。
    pub(crate) fn symbols_failed(&mut self, id: u64, p: &Pending, answer: &LspAnswer) -> bool {
        match p.kind {
            Kind::DocumentSymbols if self.docs.contains_key(&p.doc) => {
                self.symbols_from_tree(p.doc, p.view);
                true
            }
            Kind::WorkspaceSymbols => {
                if self.q.symbols.pending == Some(id) {
                    self.q.symbols.pending = None;
                    if matches!(answer, LspAnswer::Unsupported) {
                        self.close_palette();
                        self.info("notice-lsp-unsupported");
                    }
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn symbols_ranked(&self, query: &str) -> Vec<(usize, Vec<usize>)> {
        match &self.q.symbols.list {
            Some((_, _, list)) => rank(query, list.iter().map(|s| s.name.as_str())),
            None => Vec::new(),
        }
    }

    pub(crate) fn symbol_items(&self, query: &str) -> Vec<PaletteItem> {
        let Some((doc, _, list)) = &self.q.symbols.list else {
            return Vec::new();
        };
        let Some(d) = self.docs.get(doc) else {
            return Vec::new();
        };
        // 絞り込んだ後は、よい順に並ぶので字下げしない
        let indent = query.trim().is_empty();
        self.symbols_ranked(query)
            .into_iter()
            .map(|(i, matched)| {
                let s = &list[i];
                let pad = if indent { s.depth.min(20) * 2 } else { 0 };
                let line = d.text.line_of(s.pos.min(d.text.len_bytes())) + 1;
                PaletteItem {
                    command: "lsp.document_symbols".into(),
                    label: Message::new("finder-item")
                        .arg("name", format!("{}{}", " ".repeat(pad), sanitize(&s.name))),
                    category: Message::new("symbol-place")
                        .arg("kind", Message::new(kind_label(s.kind)))
                        .arg("line", line.to_string()),
                    key: None,
                    matched: matched.into_iter().map(|m| m + pad).collect(),
                    enabled: true,
                    ..Default::default()
                }
            })
            .collect()
    }

    pub(crate) fn symbol_accept(&mut self, query: &str, selected: usize, env: &Env<'_>) {
        let ranked = self.symbols_ranked(query);
        let Some((doc, version, list)) = self.q.symbols.list.take() else {
            return;
        };
        let at = selected.min(ranked.len().saturating_sub(1));
        let Some((i, _)) = ranked.get(at) else {
            return;
        };
        if self.cur_view().doc != doc || self.cur_doc().version != version {
            self.info("notice-lsp-stale");
            return;
        }
        let text = &self.cur_doc().text;
        let pos = list[*i].pos.min(text.len_bytes());
        let line = text.line_of(pos);
        let column = pos - text.line_start(line);
        self.nav_push();
        self.goto_line_column(line, column, env);
    }

    // ---- プロジェクトのシンボル ----

    /// `lsp.workspace_symbols`。
    pub(crate) fn cmd_workspace_symbols(&mut self) {
        if self.lsp_target().is_none() {
            self.lsp_not_ready();
            return;
        }
        self.q.symbols.found.clear();
        self.q.symbols.asked.clear();
        self.open_pick(Pick::WorkspaceSymbols, 0);
    }

    /// 入力が変わっていたら求める (入力を1つ処理した後に呼ぶ。待つ問い合わせは1つだけ)。
    pub(crate) fn workspace_symbols_sync(&mut self) {
        let query = match &self.palette {
            Some(p) if p.pick == Some(Pick::WorkspaceSymbols) => p.query.text.trim().to_string(),
            _ => {
                if let Some(id) = self.q.symbols.pending.take() {
                    self.lsp_cancel(id);
                }
                return;
            }
        };
        if self.q.symbols.pending.is_some() || query == self.q.symbols.asked {
            return;
        }
        self.q.symbols.asked.clone_from(&query);
        if query.is_empty() {
            self.q.symbols.found.clear();
            self.redraw = true;
            return;
        }
        let Some((doc, view, version, pos)) = self.lsp_target() else {
            return;
        };
        let p = Pending {
            doc,
            view,
            version,
            pos,
            kind: Kind::WorkspaceSymbols,
        };
        let id = self.lsp_send(p, LspQuery::WorkspaceSymbols(query));
        self.q.symbols.pending = Some(id);
    }

    pub(crate) fn workspace_symbols_answer(&mut self, id: u64, list: Vec<WorkspaceSymbol>) {
        if self.q.symbols.pending != Some(id) {
            return;
        }
        self.q.symbols.pending = None;
        self.q.symbols.found = list;
        self.redraw = true;
    }

    pub(crate) fn workspace_symbol_items(&self, query: &str) -> Vec<PaletteItem> {
        let root = self.tree_root();
        self.q
            .symbols
            .found
            .iter()
            .map(|s| {
                let path = root
                    .and_then(|r| crate::paths::relative(&s.path, r))
                    .unwrap_or_else(|| s.path.clone());
                let place = if s.container.is_empty() {
                    path.to_string_lossy().into_owned()
                } else {
                    format!("{} · {}", s.container, path.to_string_lossy())
                };
                PaletteItem {
                    command: "lsp.workspace_symbols".into(),
                    label: Message::new("finder-item").arg("name", sanitize(&s.name)),
                    category: Message::new("symbol-file")
                        .arg("kind", Message::new(kind_label(s.kind)))
                        .arg("place", sanitize(&place)),
                    key: None,
                    matched: rank(query, std::iter::once(s.name.as_str()))
                        .pop()
                        .map_or_default(|(_, m)| m),
                    enabled: true,
                    ..Default::default()
                }
            })
            .collect()
    }

    pub(crate) fn workspace_symbol_accept(&mut self, selected: usize) {
        let list = std::mem::take(&mut self.q.symbols.found);
        let at = selected.min(list.len().saturating_sub(1));
        let (Some(s), Some((doc, view, version, pos))) =
            (list.into_iter().nth(at), self.lsp_target())
        else {
            return;
        };
        self.lsp_send(
            Pending {
                doc,
                view,
                version,
                pos,
                kind: Kind::SymbolLocation,
            },
            LspQuery::SymbolLocation {
                path: s.path,
                line: s.line,
                character: s.character,
            },
        );
    }
}

/// 種類の文言 ID。
fn kind_label(k: SymbolKind) -> String {
    format!("symbol-kind-{}", k.name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_skip_code_blocks() {
        let t = Text::from_str(
            "# A\n## B ##\n```sh\n# no\n```\n  ### C#\n#no\n####### no\n~~~\n# no\n```\n~~~\n## D\n#\n",
        );
        let h = headings(&t);
        let got: Vec<(usize, usize, &str)> =
            h.iter().map(|(l, n, s)| (*l, *n, s.as_str())).collect();
        assert_eq!(
            got,
            [
                (0, 1, "A"),
                (1, 2, "B"),
                (5, 3, "C#"),
                (12, 2, "D"),
                (13, 1, "")
            ]
        );
    }

    #[test]
    fn heading_symbols_nest() {
        let t = Text::from_str("## a\n### b\n# c\n## d\n");
        let s = heading_symbols(&t);
        let got: Vec<(&str, usize, std::ops::Range<usize>)> = s
            .iter()
            .map(|s| (s.name.as_str(), s.depth, s.range.clone()))
            .collect();
        assert_eq!(
            got,
            [
                ("a", 0, 0..11),
                ("b", 1, 5..11),
                ("c", 0, 11..20),
                ("d", 1, 15..20)
            ]
        );
    }
}

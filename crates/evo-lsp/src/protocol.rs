//! 送る中身の組み立てと、届いた中身の読み取り (04 §11.2、§11.3)。
//!
//! 位置は LSP の形 (行と文字) のまま返す。バイトの位置への変換は、本文を持つ側で行う (`pos`)。

use std::path::Path;

use evo_text::{Edit, Text};
use lsp_types::{
    CodeActionProviderCapability, Documentation, GotoDefinitionResponse, Hover, HoverContents,
    InitializeResult, InsertTextFormat, Location, MarkedString, OneOf, Position,
    PublishDiagnosticsParams, Range, TextDocumentSyncCapability, TextDocumentSyncKind, TextEdit,
    WorkspaceEdit,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::pos::{PosEncoding, to_lsp};
use crate::uri::path_to_uri;

/// 本文の送り方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncKind {
    /// 送らない
    None,
    /// 毎回全体
    Full,
    /// 変わった所だけ
    #[default]
    Incremental,
}

/// サーバーができること (`initialize` の答えから)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerCaps {
    /// 位置の数え方
    pub encoding: PosEncoding,
    /// 本文の送り方
    pub sync: SyncKind,
    /// 保存を知らせるか
    pub save: bool,
    /// 補完
    pub completion: bool,
    /// 補完を求める区切りの文字
    pub triggers: Vec<String>,
    /// ホバー
    pub hover: bool,
    /// 定義へ移動
    pub definition: bool,
    /// 参照
    pub references: bool,
    /// 名前の変更
    pub rename: bool,
    /// 整形 (文書全体。v0.6.14)
    pub format: bool,
    /// 選んだ範囲の整形
    pub format_range: bool,
    /// コードアクション
    pub code_action: bool,
    /// コードアクションの中身を後から求められる
    pub code_action_resolve: bool,
    /// 引数の案内
    pub signature: bool,
    /// 引数の案内を求める文字 (出す文字と、出している間に求め直す文字)
    pub signature_triggers: Vec<String>,
    /// 文書のシンボル
    pub document_symbols: bool,
    /// プロジェクトのシンボル
    pub workspace_symbols: bool,
}

/// `initialize` の中身。
pub fn initialize_params(root: &Path, init_options: Option<Value>) -> Value {
    let uri = path_to_uri(root);
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut v = json!({
        "processId": std::process::id(),
        "clientInfo": {"name": "evoeditor", "version": env!("CARGO_PKG_VERSION")},
        "rootUri": uri,
        "workspaceFolders": [{"uri": uri, "name": name}],
        "capabilities": {
            "general": {"positionEncodings": ["utf-8", "utf-16"]},
            "textDocument": {
                "synchronization": {"didSave": true, "dynamicRegistration": false},
                "completion": {
                    "completionItem": {
                        "snippetSupport": false,
                        "documentationFormat": ["plaintext", "markdown"],
                        // 説明は一覧に出さないので、後から尋ねる形にして送らせない (ADR-0093)
                        "resolveSupport": {"properties": ["documentation"]},
                    },
                    "contextSupport": true,
                },
                "hover": {"contentFormat": ["plaintext", "markdown"]},
                "definition": {"linkSupport": false},
                "references": {},
                "rename": {"prepareSupport": false},
                "formatting": {},
                "rangeFormatting": {},
                "codeAction": {
                    "codeActionLiteralSupport": {"codeActionKind": {"valueSet": [
                        "", "quickfix", "refactor", "refactor.extract", "refactor.inline",
                        "refactor.rewrite", "source", "source.organizeImports", "source.fixAll",
                    ]}},
                    "isPreferredSupport": true,
                    "disabledSupport": true,
                    "dataSupport": true,
                    "resolveSupport": {"properties": ["edit", "command"]},
                },
                "signatureHelp": {
                    "signatureInformation": {
                        "documentationFormat": ["plaintext"],
                        "parameterInformation": {"labelOffsetSupport": true},
                        "activeParameterSupport": true,
                    },
                    "contextSupport": true,
                },
                "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
                "publishDiagnostics": {
                    "relatedInformation": false,
                    "versionSupport": true,
                    "codeDescriptionSupport": false,
                    "dataSupport": true,
                },
            },
            "workspace": {
                "workspaceFolders": true,
                "configuration": true,
                "workspaceEdit": {"documentChanges": true, "resourceOperations": []},
                "applyEdit": true,
                "executeCommand": {},
                "symbol": {},
            },
            "window": {"workDoneProgress": false},
        },
    });
    if let Some(o) = init_options {
        v["initializationOptions"] = o;
    }
    v
}

/// `initialize` の答えを読む。
pub fn parse_capabilities(result: &Value) -> ServerCaps {
    let Ok(r) = serde_json::from_value::<InitializeResult>(result.clone()) else {
        return ServerCaps::default();
    };
    let c = r.capabilities;
    let encoding = c
        .position_encoding
        .as_ref()
        .and_then(|e| PosEncoding::from_name(e.as_str()))
        .unwrap_or(PosEncoding::Utf16);
    let (sync, save) = match &c.text_document_sync {
        None => (SyncKind::Full, false),
        Some(TextDocumentSyncCapability::Kind(k)) => (kind(*k), false),
        Some(TextDocumentSyncCapability::Options(o)) => {
            (o.change.map_or(SyncKind::None, kind), o.save.is_some())
        }
    };
    ServerCaps {
        encoding,
        sync,
        save,
        completion: c.completion_provider.is_some(),
        triggers: c
            .completion_provider
            .and_then(|p| p.trigger_characters)
            .unwrap_or_default(),
        hover: match c.hover_provider {
            Some(lsp_types::HoverProviderCapability::Simple(b)) => b,
            Some(_) => true,
            None => false,
        },
        definition: on(&c.definition_provider),
        references: on(&c.references_provider),
        rename: on(&c.rename_provider),
        format: on(&c.document_formatting_provider),
        format_range: on(&c.document_range_formatting_provider),
        code_action: !matches!(
            c.code_action_provider,
            None | Some(CodeActionProviderCapability::Simple(false))
        ),
        code_action_resolve: matches!(
            &c.code_action_provider,
            Some(CodeActionProviderCapability::Options(o)) if o.resolve_provider == Some(true)
        ),
        signature: c.signature_help_provider.is_some(),
        signature_triggers: c
            .signature_help_provider
            .map(|p| {
                let mut v = p.trigger_characters.unwrap_or_default();
                v.extend(p.retrigger_characters.unwrap_or_default());
                v
            })
            .unwrap_or_default(),
        document_symbols: on(&c.document_symbol_provider),
        workspace_symbols: on(&c.workspace_symbol_provider),
    }
}

fn on<T>(o: &Option<OneOf<bool, T>>) -> bool {
    match o {
        Some(OneOf::Left(b)) => *b,
        Some(OneOf::Right(_)) => true,
        None => false,
    }
}

fn kind(k: TextDocumentSyncKind) -> SyncKind {
    if k == TextDocumentSyncKind::INCREMENTAL {
        SyncKind::Incremental
    } else if k == TextDocumentSyncKind::FULL {
        SyncKind::Full
    } else {
        SyncKind::None
    }
}

/// `textDocument/didOpen`。
pub fn did_open(uri: &str, language_id: &str, version: i64, text: &Text) -> Value {
    json!({"textDocument": {
        "uri": uri,
        "languageId": language_id,
        "version": version,
        "text": text.to_string_lossless(),
    }})
}

/// `textDocument/didChange` (変わった所だけ)。`old` は変更の前の本文、`edits` はその上の編集。
/// 後ろの編集から送るので、どの範囲も変更の前の本文の位置のまま正しい。
pub fn did_change(uri: &str, version: i64, old: &Text, edits: &[Edit], enc: PosEncoding) -> Value {
    let changes: Vec<Value> = edits
        .iter()
        .rev()
        .map(|e| {
            let s = to_lsp(old, e.range.start, enc);
            let t = to_lsp(old, e.range.end, enc);
            json!({
                "range": {"start": s, "end": t},
                "text": e.text,
            })
        })
        .collect();
    json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": changes})
}

/// `textDocument/didChange` (全体)。
pub fn did_change_full(uri: &str, version: i64, text: &Text) -> Value {
    json!({
        "textDocument": {"uri": uri, "version": version},
        "contentChanges": [{"text": text.to_string_lossless()}],
    })
}

/// 文書だけの中身 (`didClose`、`didSave`)。
pub fn doc_only(uri: &str) -> Value {
    json!({"textDocument": {"uri": uri}})
}

/// 位置の中身 (補完、ホバー、定義へ移動)。
pub fn position_params(uri: &str, pos: Position) -> Value {
    json!({"textDocument": {"uri": uri}, "position": pos})
}

/// 重さ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// ヒント
    Hint,
    /// 情報
    Info,
    /// 警告
    Warning,
    /// エラー
    Error,
}

/// 診断 (位置は LSP の形)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// 範囲
    pub range: Range,
    /// 重さ
    pub severity: Severity,
    /// 文
    pub message: String,
    /// 出どころ (`rustc` など)
    pub source: Option<String>,
}

/// 1文書の診断の上限 (04 §11.3)。
pub const MAX_DIAGNOSTICS: usize = 1_000;

/// `textDocument/publishDiagnostics` を読む (URI、版、診断)。
pub fn parse_diagnostics(params: &Value) -> Option<(String, Option<i32>, Vec<Diagnostic>)> {
    let p: PublishDiagnosticsParams = serde_json::from_value(params.clone()).ok()?;
    let mut items: Vec<Diagnostic> = p
        .diagnostics
        .into_iter()
        .map(|d| Diagnostic {
            range: d.range,
            severity: match d.severity {
                Some(s) if s == lsp_types::DiagnosticSeverity::ERROR => Severity::Error,
                Some(s) if s == lsp_types::DiagnosticSeverity::WARNING => Severity::Warning,
                Some(s) if s == lsp_types::DiagnosticSeverity::HINT => Severity::Hint,
                Some(_) => Severity::Info,
                // 重さがなければエラーとして扱う (LSP の決まりでは受け手が決める)
                None => Severity::Error,
            },
            message: d.message,
            source: d.source,
        })
        .collect();
    items.sort_by_key(|d| (d.range.start.line, d.range.start.character));
    items.truncate(MAX_DIAGNOSTICS);
    Some((p.uri.as_str().to_string(), p.version, items))
}

/// 補完の候補 (位置は LSP の形)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionEntry {
    /// 見出し
    pub label: String,
    /// 補足 (型など)
    pub detail: Option<String>,
    /// 絞り込みに使う文字列
    pub filter: String,
    /// 並べ順の鍵
    pub sort: String,
    /// 入れる範囲 (`None` ならカーソルの前の単語) と文字列
    pub edit: (Option<Range>, String),
    /// ほかの所の編集 (use 文の追加など)
    pub additional: Vec<(Range, String)>,
}

/// 補完の答えの1件。使う項目だけを読む (説明などは写さない。ADR-0093)。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    label: String,
    detail: Option<String>,
    filter_text: Option<String>,
    sort_text: Option<String>,
    insert_text: Option<String>,
    insert_text_format: Option<InsertTextFormat>,
    text_edit: Option<ItemEdit>,
    additional_text_edits: Option<Vec<TextEdit>>,
}

/// `TextEdit` か `InsertReplaceEdit`。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemEdit {
    range: Option<Range>,
    insert: Option<Range>,
    new_text: String,
}

/// 補完の答えを読む (候補、一覧が途中か)。候補は `sortText` の順で、数は減らさない。
pub fn parse_completion(result: &Value) -> (Vec<CompletionEntry>, bool) {
    let (items, incomplete) = match result.get("items") {
        Some(items) => {
            let inc = result.get("isIncomplete").and_then(Value::as_bool);
            (items, inc.unwrap_or(false))
        }
        None => (result, false),
    };
    let Ok(items) = Option::<Vec<Item>>::deserialize(items) else {
        log::warn!("補完の答えが読めない");
        return (Vec::new(), false);
    };
    let mut out: Vec<CompletionEntry> = items.unwrap_or_default().into_iter().map(entry).collect();
    out.sort_by(|a, b| a.sort.cmp(&b.sort).then_with(|| a.label.cmp(&b.label)));
    (out, incomplete)
}

fn entry(i: Item) -> CompletionEntry {
    let snippet = i.insert_text_format == Some(InsertTextFormat::SNIPPET);
    let fix = |s: String| if snippet { strip_snippet(&s) } else { s };
    let edit = match i.text_edit {
        Some(e) => (e.range.or(e.insert), fix(e.new_text)),
        None => (None, fix(i.insert_text.unwrap_or_else(|| i.label.clone()))),
    };
    CompletionEntry {
        filter: i.filter_text.unwrap_or_else(|| i.label.clone()),
        sort: i.sort_text.unwrap_or_else(|| i.label.clone()),
        detail: i.detail,
        additional: i
            .additional_text_edits
            .unwrap_or_default()
            .into_iter()
            .map(|e| (e.range, e.new_text))
            .collect(),
        label: i.label,
        edit,
    }
}

/// スニペットから置き場所の印を除く (`${1:name}` は `name`、`$1` と `$0` は空)。
pub fn strip_snippet(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                if let Some(n) = it.next() {
                    out.push(n);
                }
            }
            '$' => match it.peek() {
                Some(d) if d.is_ascii_digit() => {
                    while it.peek().is_some_and(char::is_ascii_digit) {
                        it.next();
                    }
                }
                Some('{') => {
                    it.next();
                    while it.peek().is_some_and(char::is_ascii_digit) {
                        it.next();
                    }
                    // `:既定の文字列` か `|選択肢,...|`
                    match it.peek() {
                        Some(':') => {
                            it.next();
                            let mut depth = 1;
                            let mut inner = String::new();
                            for c in it.by_ref() {
                                match c {
                                    '{' => depth += 1,
                                    '}' => {
                                        depth -= 1;
                                        if depth == 0 {
                                            break;
                                        }
                                    }
                                    _ => {}
                                }
                                inner.push(c);
                            }
                            // 中の入れ子の印も除く
                            out.push_str(&strip_snippet(&inner));
                        }
                        Some('|') => {
                            it.next();
                            let mut first = true;
                            for c in it.by_ref() {
                                if c == '|' {
                                    break;
                                }
                                if c == ',' {
                                    first = false;
                                }
                                if first {
                                    out.push(c);
                                }
                            }
                            for c in it.by_ref() {
                                if c == '}' {
                                    break;
                                }
                            }
                        }
                        _ => {
                            for c in it.by_ref() {
                                if c == '}' {
                                    break;
                                }
                            }
                        }
                    }
                }
                _ => out.push('$'),
            },
            _ => out.push(c),
        }
    }
    out
}

/// ホバーの答えを読む (文字のまま。Markdown の記号も残す)。
pub fn parse_hover(result: &Value) -> Option<String> {
    let h: Hover = serde_json::from_value::<Option<Hover>>(result.clone()).ok()??;
    let marked = |m: MarkedString| match m {
        MarkedString::String(s) => s,
        MarkedString::LanguageString(l) => format!("```{}\n{}\n```", l.language, l.value),
    };
    let s = match h.contents {
        HoverContents::Scalar(m) => marked(m),
        HoverContents::Array(a) => a.into_iter().map(marked).collect::<Vec<_>>().join("\n\n"),
        HoverContents::Markup(m) => m.value,
    };
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// 補完の候補の説明 (あれば)。
pub fn documentation(d: &Documentation) -> String {
    match d {
        Documentation::String(s) => s.clone(),
        Documentation::MarkupContent(m) => m.value.clone(),
    }
}

/// 定義へ移動と参照の答えを読む (URI、範囲)。
pub fn parse_locations(result: &Value) -> Vec<(String, Range)> {
    if let Ok(Some(r)) = serde_json::from_value::<Option<GotoDefinitionResponse>>(result.clone()) {
        return match r {
            GotoDefinitionResponse::Scalar(l) => vec![(l.uri.as_str().to_string(), l.range)],
            GotoDefinitionResponse::Array(a) => a
                .into_iter()
                .map(|l| (l.uri.as_str().to_string(), l.range))
                .collect(),
            GotoDefinitionResponse::Link(a) => a
                .into_iter()
                .map(|l| (l.target_uri.as_str().to_string(), l.target_selection_range))
                .collect(),
        };
    }
    serde_json::from_value::<Option<Vec<Location>>>(result.clone())
        .ok()
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .map(|l| (l.uri.as_str().to_string(), l.range))
        .collect()
}

/// 名前の変更の答えを読めなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// ファイルの作成、名前の変更、削除を含む (受けない)
    FileOperation,
    /// 読めない
    Invalid,
}

/// URI ごとの編集。
pub type FileEdits = Vec<(String, Vec<(Range, String)>)>;

/// 名前の変更の答え (`WorkspaceEdit`) を読む (URI ごとの編集)。
pub fn parse_workspace_edit(result: &Value) -> Result<FileEdits, EditError> {
    let e: WorkspaceEdit = serde_json::from_value::<Option<WorkspaceEdit>>(result.clone())
        .map_err(|_| EditError::Invalid)?
        .ok_or(EditError::Invalid)?;
    let mut out: FileEdits = Vec::new();
    if let Some(dc) = e.document_changes {
        let edits = match dc {
            lsp_types::DocumentChanges::Edits(v) => v,
            lsp_types::DocumentChanges::Operations(ops) => {
                let mut v = Vec::new();
                for op in ops {
                    match op {
                        lsp_types::DocumentChangeOperation::Edit(e) => v.push(e),
                        lsp_types::DocumentChangeOperation::Op(_) => {
                            return Err(EditError::FileOperation);
                        }
                    }
                }
                v
            }
        };
        for d in edits {
            let list = d
                .edits
                .into_iter()
                .map(|e| match e {
                    OneOf::Left(t) => (t.range, t.new_text),
                    OneOf::Right(a) => (a.text_edit.range, a.text_edit.new_text),
                })
                .collect();
            out.push((d.text_document.uri.as_str().to_string(), list));
        }
    } else if let Some(ch) = e.changes {
        for (uri, list) in ch {
            out.push((
                uri.as_str().to_string(),
                list.into_iter().map(|t| (t.range, t.new_text)).collect(),
            ));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_lose_their_marks() {
        assert_eq!(strip_snippet("foo(${1:a}, ${2:b})$0"), "foo(a, b)");
        assert_eq!(strip_snippet("vec![$1]"), "vec![]");
        assert_eq!(strip_snippet("${1|one,two|}"), "one");
        assert_eq!(strip_snippet("a\\$b ${1:x${2:y}}"), "a$b xy");
        assert_eq!(strip_snippet("cost $"), "cost $");
    }

    #[test]
    fn capabilities_are_read() {
        let caps = parse_capabilities(&json!({"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": {}},
            "completionProvider": {"triggerCharacters": [".", ":"]},
            "hoverProvider": true,
            "definitionProvider": {},
            "renameProvider": false,
        }}));
        assert_eq!(caps.encoding, PosEncoding::Utf8);
        assert_eq!(caps.sync, SyncKind::Incremental);
        assert!(caps.save && caps.completion && caps.hover && caps.definition);
        assert!(!caps.references && !caps.rename);
        assert_eq!(caps.triggers, vec![".", ":"]);
        let full = parse_capabilities(&json!({"capabilities": {"textDocumentSync": 1}}));
        assert_eq!(full.sync, SyncKind::Full);
        assert_eq!(full.encoding, PosEncoding::Utf16);
    }

    #[test]
    fn changes_are_sent_from_the_back() {
        let old = Text::from_str("ab\ncd\n");
        let edits = vec![Edit::new(0..1, "X"), Edit::new(4..4, "Y")];
        let v = did_change("file:///a", 2, &old, &edits, PosEncoding::Utf16);
        let ch = v["contentChanges"].as_array().unwrap();
        assert_eq!(ch[0]["range"]["start"], json!({"line": 1, "character": 1}));
        assert_eq!(ch[0]["text"], "Y");
        assert_eq!(ch[1]["range"]["end"], json!({"line": 0, "character": 1}));
    }

    #[test]
    fn results_are_read() {
        let (items, inc) = parse_completion(&json!({"isIncomplete": true, "items": [
            {"label": "b", "sortText": "2"},
            {"label": "a", "sortText": "1", "insertTextFormat": 2, "insertText": "a($1)",
             "additionalTextEdits": [{"range": {"start": {"line": 0, "character": 0},
               "end": {"line": 0, "character": 0}}, "newText": "use x;\n"}]},
        ]}));
        assert!(inc);
        assert_eq!(items[0].label, "a");
        assert_eq!(items[0].edit, (None, "a()".to_string()));
        assert_eq!(items[0].additional.len(), 1);
        let h = parse_hover(&json!({"contents": {"kind": "markdown", "value": " **x** "}}));
        assert_eq!(h.as_deref(), Some("**x**"));
        assert_eq!(parse_hover(&Value::Null), None);
        let r = json!({"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 3}});
        let locs = parse_locations(&json!([{"uri": "file:///a.rs", "range": r}]));
        assert_eq!(locs[0].0, "file:///a.rs");
        let locs = parse_locations(&json!({"uri": "file:///b.rs", "range": r}));
        assert_eq!(locs.len(), 1);
        let d = parse_diagnostics(&json!({"uri": "file:///a.rs", "version": 3, "diagnostics": [
            {"range": r, "severity": 2, "message": "w"},
            {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
             "message": "e"},
        ]}))
        .unwrap();
        assert_eq!(d.1, Some(3));
        assert_eq!(d.2[0].severity, Severity::Error);
        assert_eq!(d.2[1].severity, Severity::Warning);
        let we = parse_workspace_edit(&json!({"changes": {"file:///a.rs": [
            {"range": r, "newText": "y"}]}}))
        .unwrap();
        assert_eq!(we[0].1[0].1, "y");
        let bad = parse_workspace_edit(&json!({"documentChanges": [
            {"kind": "rename", "oldUri": "file:///a", "newUri": "file:///b"}]}));
        assert_eq!(bad, Err(EditError::FileOperation));
    }
}

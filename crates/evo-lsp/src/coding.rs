//! 整形、コードアクション、引数の案内、シンボルの答えの読み取り (v0.6.14。04 §11.3.1、ADR-0094)。
//!
//! 位置は LSP の形のまま返す。使う項目だけを読み、知らない項目は無視する。

use lsp_types::{Position, Range};
use serde::Deserialize;
use serde_json::Value;

/// 整形の答えの編集。`null` は変える所なし。
pub fn parse_text_edits(result: &Value) -> Option<Vec<(Range, String)>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct E {
        range: Range,
        new_text: String,
    }
    let list = Option::<Vec<E>>::deserialize(result).ok()?;
    Some(
        list.unwrap_or_default()
            .into_iter()
            .map(|e| (e.range, e.new_text))
            .collect(),
    )
}

/// 関数の形の1つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// 1行の文
    pub label: String,
    /// 今の引数 (文のバイトの範囲)
    pub active: Option<std::ops::Range<usize>>,
}

/// 引数の案内の答え。形がなければ `None`。
pub fn parse_signatures(result: &Value) -> Option<(Vec<Signature>, usize)> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Help {
        #[serde(default)]
        signatures: Vec<Sig>,
        active_signature: Option<usize>,
        active_parameter: Option<usize>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Sig {
        label: String,
        #[serde(default)]
        parameters: Option<Vec<Param>>,
        active_parameter: Option<usize>,
    }
    #[derive(Deserialize)]
    struct Param {
        label: Label,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Label {
        Text(String),
        /// UTF-16 の位置
        Span([u32; 2]),
    }
    let h = Option::<Help>::deserialize(result).ok()??;
    if h.signatures.is_empty() {
        return None;
    }
    let list: Vec<Signature> = h
        .signatures
        .into_iter()
        .map(|s| {
            let at = s.active_parameter.or(h.active_parameter).unwrap_or(0);
            let params = s.parameters.unwrap_or_default();
            // 文字列で届いた引数は、前の引数の後ろから順に探す
            let mut from = s.label.find('(').map_or(0, |i| i + 1);
            let mut active = None;
            for (i, p) in params.iter().enumerate() {
                let r = match &p.label {
                    Label::Text(t) => s.label[from..].find(t.as_str()).map(|k| {
                        let start = from + k;
                        from = start + t.len();
                        start..from
                    }),
                    Label::Span([a, b]) => {
                        let (a, b) = (utf16_to_byte(&s.label, *a), utf16_to_byte(&s.label, *b));
                        (a <= b).then_some(a..b)
                    }
                };
                if i == at {
                    active = r.filter(|r| !r.is_empty());
                    break;
                }
            }
            Signature {
                label: s.label,
                active,
            }
        })
        .collect();
    let index = h.active_signature.unwrap_or(0).min(list.len() - 1);
    Some((list, index))
}

/// 文の UTF-16 の位置をバイトの位置にする。
fn utf16_to_byte(s: &str, units: u32) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= units as usize {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

/// コードアクション。
#[derive(Debug, Clone, PartialEq)]
pub struct CodeAction {
    /// 見出し
    pub title: String,
    /// 種類 (`quickfix` など)
    pub kind: String,
    /// 勧めるもの
    pub preferred: bool,
    /// 届いた形のまま (`codeAction/resolve` に渡す)
    pub raw: Value,
}

/// コードアクションの答えを読む。使えないものは除き、勧めるものを先にする。
pub fn parse_code_actions(result: &Value) -> Vec<CodeAction> {
    let mut out: Vec<CodeAction> = result
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a.get("disabled").is_none_or(Value::is_null))
        .filter_map(|a| {
            Some(CodeAction {
                title: a.get("title")?.as_str()?.to_string(),
                kind: a
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                preferred: a.get("isPreferred").and_then(Value::as_bool) == Some(true),
                raw: a.clone(),
            })
        })
        .collect();
    out.sort_by_key(|a| !a.preferred);
    out
}

/// コードアクションの編集と、後に動かすコマンド (`workspace/executeCommand` の中身)。
/// `Command` だけの形 (`command` が文字列) も読む。
pub fn action_parts(action: &Value) -> (Option<&Value>, Option<Value>) {
    let edit = action.get("edit").filter(|e| !e.is_null());
    let command = match action.get("command") {
        Some(Value::String(_)) => Some(action),
        Some(c @ Value::Object(_)) => Some(c),
        _ => None,
    };
    let command = command.and_then(|c| {
        let name = c.get("command")?.as_str()?;
        let args = c.get("arguments").cloned().filter(|a| !a.is_null());
        Some(serde_json::json!({"command": name, "arguments": args.unwrap_or_else(|| Value::Array(Vec::new()))}))
    });
    (edit, command)
}

/// 文書のシンボル (深さの順に並べたもの)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSymbol {
    /// 名前
    pub name: String,
    /// 種類 (LSP の番号)
    pub kind: u8,
    /// 深さ
    pub depth: usize,
    /// 全体の範囲
    pub range: Range,
    /// 名前の位置
    pub at: Position,
}

/// 文書のシンボルの答えを読む。入れ子の形も、並べただけの形も読む。`max` を超えた分は捨てる。
pub fn parse_document_symbols(result: &Value, max: usize) -> Vec<DocumentSymbol> {
    fn walk(v: &Value, depth: usize, max: usize, out: &mut Vec<DocumentSymbol>) {
        for s in v.as_array().into_iter().flatten() {
            if out.len() >= max {
                return;
            }
            let range = |v: Option<&Value>| v.and_then(|r| Range::deserialize(r).ok());
            // `DocumentSymbol` は `range`、`SymbolInformation` は `location.range`
            let whole = range(s.get("range").or_else(|| s.pointer("/location/range")));
            let (Some(name), Some(whole)) = (s.get("name").and_then(Value::as_str), whole) else {
                continue;
            };
            out.push(DocumentSymbol {
                name: name.to_string(),
                kind: kind(s),
                depth,
                range: whole,
                at: range(s.get("selectionRange")).unwrap_or(whole).start,
            });
            if let Some(c) = s.get("children") {
                walk(c, depth + 1, max, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(result, 0, max, &mut out);
    out
}

fn kind(s: &Value) -> u8 {
    s.get("kind")
        .and_then(Value::as_u64)
        .and_then(|k| u8::try_from(k).ok())
        .unwrap_or(0)
}

/// プロジェクトのシンボル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSymbol {
    /// 名前
    pub name: String,
    /// 種類 (LSP の番号)
    pub kind: u8,
    /// 入っているもの (モジュールなど。なければ空)
    pub container: String,
    /// ファイルの URI
    pub uri: String,
    /// 位置 (なければファイルの頭)
    pub at: Position,
}

/// プロジェクトのシンボルの答えを読む。`max` を超えた分は捨てる。
pub fn parse_workspace_symbols(result: &Value, max: usize) -> Vec<WorkspaceSymbol> {
    result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(WorkspaceSymbol {
                name: s.get("name")?.as_str()?.to_string(),
                kind: kind(s),
                container: s
                    .get("containerName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                uri: s.pointer("/location/uri")?.as_str()?.to_string(),
                at: s
                    .pointer("/location/range/start")
                    .and_then(|p| Position::deserialize(p).ok())
                    .unwrap_or_default(),
            })
        })
        .take(max)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn signatures_find_the_active_parameter() {
        let v = json!({"signatures": [
            {"label": "f(a: i32, b: i32)", "parameters": [{"label": "a: i32"}, {"label": "b: i32"}]},
            {"label": "あ(x, y)", "parameters": [{"label": [2, 3]}, {"label": [5, 6]}], "activeParameter": 0},
        ], "activeSignature": 0, "activeParameter": 1});
        let (list, i) = parse_signatures(&v).unwrap();
        assert_eq!(i, 0);
        assert_eq!(&list[0].label[list[0].active.clone().unwrap()], "b: i32");
        assert_eq!(&list[1].label[list[1].active.clone().unwrap()], "x");
        // 同じ文字の引数も、順に探す
        let v = json!({"signatures": [{"label": "f(T, T)", "parameters": [{"label": "T"}, {"label": "T"}]}],
                       "activeParameter": 1});
        assert_eq!(parse_signatures(&v).unwrap().0[0].active, Some(5..6));
        // 引数の番号が外なら強調しない
        let v = json!({"signatures": [{"label": "f()"}], "activeParameter": 3});
        assert_eq!(parse_signatures(&v).unwrap().0[0].active, None);
        assert!(parse_signatures(&Value::Null).is_none());
        assert!(parse_signatures(&json!({"signatures": []})).is_none());
    }

    #[test]
    fn code_actions_skip_disabled_and_put_preferred_first() {
        let v = json!([
            {"title": "a", "kind": "refactor"},
            {"title": "b", "disabled": {"reason": "no"}},
            {"title": "c", "kind": "quickfix", "isPreferred": true, "edit": {"changes": {}},
             "command": {"title": "x", "command": "do", "arguments": [1]}},
            {"title": "d", "command": "run"},
        ]);
        let list = parse_code_actions(&v);
        let titles: Vec<&str> = list.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, ["c", "a", "d"]);
        let (edit, cmd) = action_parts(&list[0].raw);
        assert!(edit.is_some());
        assert_eq!(cmd, Some(json!({"command": "do", "arguments": [1]})));
        let (edit, cmd) = action_parts(&list[2].raw);
        assert!(edit.is_none());
        assert_eq!(cmd, Some(json!({"command": "run", "arguments": []})));
        assert!(parse_code_actions(&Value::Null).is_empty());
    }

    #[test]
    fn symbols_are_read_in_both_shapes() {
        let r = |l: u32| json!({"start": {"line": l, "character": 0}, "end": {"line": l + 1, "character": 0}});
        let v = json!([{"name": "A", "kind": 23, "range": r(0), "selectionRange": r(1),
                        "children": [{"name": "b", "kind": 6, "range": r(2), "selectionRange": r(2)}]}]);
        let s = parse_document_symbols(&v, 10);
        assert_eq!((s[0].depth, s[0].at.line, s[0].kind), (0, 1, 23));
        assert_eq!((s[1].depth, s[1].name.as_str()), (1, "b"));
        assert_eq!(parse_document_symbols(&v, 1).len(), 1);
        let v = json!([{"name": "A", "kind": 5, "location": {"uri": "file:///a", "range": r(3)}}]);
        assert_eq!(parse_document_symbols(&v, 10)[0].at.line, 3);
        let w = parse_workspace_symbols(&v, 10);
        assert_eq!((w[0].uri.as_str(), w[0].at.line), ("file:///a", 3));
        // 位置のない形
        let v = json!([{"name": "A", "kind": 5, "location": {"uri": "file:///a"}}]);
        assert_eq!(parse_workspace_symbols(&v, 10)[0].at.line, 0);
    }

    #[test]
    fn text_edits_accept_null() {
        assert_eq!(parse_text_edits(&Value::Null), Some(Vec::new()));
        assert_eq!(parse_text_edits(&json!({"x": 1})), None);
    }
}

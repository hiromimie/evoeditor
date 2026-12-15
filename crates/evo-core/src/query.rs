//! 意味の問い合わせ (05 §3.2.1。ADR-0043)。結果には版番号を付ける。

use std::ops::Range;
use std::path::PathBuf;

use evo_ui::ViewId;

use crate::core::Core;
use crate::jobs::DocId;

/// 問い合わせ。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Query {
    /// 本文の範囲
    Text {
        /// 文書
        doc: DocId,
        /// 範囲 (バイト)。`None` なら全体
        range: Option<Range<usize>>,
    },
    /// ビューの選択とカーソル
    Selection {
        /// ビュー
        view: ViewId,
    },
    /// 開いている文書
    Documents,
}

/// 開いている文書の情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentInfo {
    /// ID
    pub doc: DocId,
    /// パス
    pub path: Option<PathBuf>,
    /// 文字コードの名前
    pub encoding: String,
    /// 未保存の変更があるか
    pub modified: bool,
    /// 版番号
    pub version: u64,
}

/// 問い合わせの結果。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum QueryResult {
    /// 本文
    Text {
        /// 文字列
        text: String,
        /// 版番号
        version: u64,
    },
    /// 選択 (anchor, head) の列と主選択の番号
    Selection {
        /// 範囲
        ranges: Vec<(usize, usize)>,
        /// 主選択
        primary: usize,
        /// 文書の版番号
        version: u64,
    },
    /// 文書の一覧
    Documents(Vec<DocumentInfo>),
    /// 対象がない、範囲が正しくない
    NotFound,
}

impl Core {
    /// 読み取り専用の問い合わせ。
    pub fn query(&self, q: &Query) -> QueryResult {
        match q {
            Query::Text { doc, range } => {
                let Some(d) = self.docs.get(doc) else {
                    return QueryResult::NotFound;
                };
                let len = d.text.len_bytes();
                let r = range.clone().unwrap_or(0..len);
                if r.start > r.end
                    || r.end > len
                    || !d.text.is_char_boundary(r.start)
                    || !d.text.is_char_boundary(r.end)
                {
                    return QueryResult::NotFound;
                }
                QueryResult::Text {
                    text: d.text.slice_to_string(r),
                    version: d.version,
                }
            }
            Query::Selection { view } => {
                let Some(v) = self.views.get(view) else {
                    return QueryResult::NotFound;
                };
                QueryResult::Selection {
                    ranges: v
                        .selection
                        .ranges()
                        .iter()
                        .map(|r| (r.anchor, r.head))
                        .collect(),
                    primary: v.selection.primary_index(),
                    version: self.docs.get(&v.doc).map_or(0, |d| d.version),
                }
            }
            Query::Documents => QueryResult::Documents(
                self.docs
                    .values()
                    .filter(|d| d.diff_lines.is_none())
                    .map(|d| DocumentInfo {
                        doc: d.id,
                        path: d.path.clone(),
                        encoding: d.encoding.name().to_string(),
                        modified: d.is_modified(),
                        version: d.version,
                    })
                    .collect(),
            ),
        }
    }
}

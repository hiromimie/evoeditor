//! 括弧と引用符の自動閉じ (04 §2.1.3。ADR-0094)。
//!
//! 自動で入れた閉じる側の位置をビューが覚え、同じ文字を打ったら通り過ぎ、Backspace で組を消す。

use evo_text::{ChangeSet, Edit, Origin, Range, Selection, Text};

use crate::core::{Core, Env};
use crate::document::Document;
use crate::history::GroupKind;

/// 括弧の組。どの言語でも使う。
const BRACKETS: &[(char, char)] = &[('(', ')'), ('[', ']'), ('{', '}')];

/// 言語ごとの、組にする引用符。
fn quotes(language: &str) -> &'static [char] {
    match language {
        // `'` はライフタイムに使う
        "rust" | "json" => &['"'],
        // `'` はコメントか、値の中の普通の文字
        "vb" | "batch" | "ini" | "properties" => &['"'],
        // 文章の中の `'` と `"` は組にしない
        "markdown" => &['`'],
        "bash" | "go" | "javascript" | "typescript" | "tsx" => &['"', '\'', '`'],
        _ => &['"', '\''],
    }
}

/// `c` で始まる組の閉じる側。
fn close_of(language: &str, c: char) -> Option<char> {
    BRACKETS
        .iter()
        .find(|p| p.0 == c)
        .map(|p| p.1)
        .or_else(|| quotes(language).contains(&c).then_some(c))
}

/// `c` が閉じる側か。
fn is_close(language: &str, c: char) -> bool {
    BRACKETS.iter().any(|p| p.1 == c) || quotes(language).contains(&c)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// カーソルの右が、閉じる側を入れてよい文字か。
fn room_after(next: Option<char>) -> bool {
    next.is_none_or(|c| c.is_whitespace() || matches!(c, ')' | ']' | '}' | ',' | ';' | ':' | '.'))
}

/// 1つのカーソルでの打ち方。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Typed {
    /// そのまま入れる
    Plain,
    /// 閉じる側も入れる
    Pair(char),
    /// 自動で入れた閉じる側を通り過ぎる
    Over,
}

/// 覚えた閉じる側の位置を、変更で写す。消えたものは除く (`text` は変更の後)。
pub(crate) fn map_closers(list: &mut Vec<usize>, cs: &ChangeSet, text: &Text) {
    if list.is_empty() {
        return;
    }
    let edits = cs.edits();
    list.retain(|p| {
        !edits
            .iter()
            .any(|e| e.range.start <= *p && *p < e.range.end)
    });
    for p in list.iter_mut() {
        *p = cs.map_pos(*p, evo_text::Assoc::After);
    }
    list.retain(|p| *p < text.len_bytes());
}

impl Core {
    /// 自動閉じが働く文書なら、その言語。
    fn auto_close_language(&self, d: &Document) -> Option<&'static str> {
        let lang = d.language?.id;
        (d.is_normal() && self.doc_settings(d).auto_close).then_some(lang)
    }

    /// 位置が文字列かコメントの中か (構文の色で見分ける)。
    fn in_string_or_comment(d: &Document, pos: usize) -> bool {
        let spans = &d.syntax.spans;
        let i = spans.partition_point(|s| s.range.end < pos);
        spans[i..]
            .iter()
            .take_while(|s| s.range.start < pos)
            .any(|s| {
                let kind = s.name.split('.').next().unwrap_or("");
                kind == "comment" || kind == "string" && pos < s.range.end
            })
    }

    /// 文字を打った。自動閉じとして扱ったら `true` (偽なら、いつもの入力をする)。
    pub(crate) fn auto_close_typed(&mut self, c: char, env: &Env<'_>) -> bool {
        let d = self.cur_doc();
        let Some(lang) = self.auto_close_language(d) else {
            return false;
        };
        let close = close_of(lang, c);
        if close.is_none() && !is_close(lang, c) {
            return false;
        }
        let text = d.text.clone();
        let view = self.cur_view();
        let sel = view.selection.clone();
        if sel.ranges().iter().all(|r| !r.is_empty()) {
            let Some(close) = close else {
                return false;
            };
            self.surround(&text, &sel, c, close, env);
            return true;
        }
        if sel.ranges().iter().any(|r| !r.is_empty()) {
            return false;
        }
        let quote = close == Some(c);
        // 色は後から付くので、記録と再生の間は見ない (打つ速さで結果が変わらないように。04 §2.8)
        let colors = !self.macros.active();
        let plan: Vec<Typed> = sel
            .ranges()
            .iter()
            .map(|r| {
                let (next, prev) = (text.char_at(r.head), text.char_before(r.head));
                if next == Some(c) && view.closers.contains(&r.head) {
                    return Typed::Over;
                }
                match close {
                    Some(x) if room_after(next) => {
                        let bad = quote
                            && (prev.is_some_and(|p| is_word(p) || p == c || p == '\\')
                                || colors && Self::in_string_or_comment(d, r.head));
                        if bad { Typed::Plain } else { Typed::Pair(x) }
                    }
                    _ => Typed::Plain,
                }
            })
            .collect();
        if plan.iter().all(|p| *p == Typed::Plain) {
            return false;
        }
        let n = c.len_utf8();
        let mut edits = Vec::new();
        let mut carets = Vec::with_capacity(plan.len());
        let mut fresh = Vec::new();
        let mut added = 0;
        for (r, p) in sel.ranges().iter().zip(&plan) {
            let caret = r.head + added + n;
            carets.push(Range::point(caret));
            let s = match p {
                Typed::Over => continue,
                Typed::Plain => c.to_string(),
                Typed::Pair(x) => {
                    fresh.push(caret);
                    format!("{c}{x}")
                }
            };
            added += s.len();
            edits.push(Edit::new(r.head..r.head, s));
        }
        // 通り過ぎた閉じる側は忘れる
        let over: Vec<usize> = sel
            .ranges()
            .iter()
            .zip(&plan)
            .filter(|(_, p)| **p == Typed::Over)
            .map(|(r, _)| r.head)
            .collect();
        self.cur_view_mut().closers.retain(|p| !over.contains(p));
        let after = Selection::new(carets, sel.primary_index());
        if edits.is_empty() {
            let v = self.cur_view_mut();
            v.selection = after;
            v.sticky_col = None;
            self.ensure_visible(env);
            self.redraw = true;
            return true;
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        self.apply_change(cs, after, GroupKind::Typing, env);
        self.cur_view_mut().closers.extend(fresh);
        true
    }

    /// 選んだ文字を組で囲む。選択は中身に残す。
    fn surround(&mut self, text: &Text, sel: &Selection, open: char, close: char, env: &Env<'_>) {
        let n = open.len_utf8();
        let mut edits = Vec::new();
        let mut after = Vec::new();
        for (i, r) in sel.ranges().iter().enumerate() {
            edits.push(Edit::new(r.start()..r.start(), open.to_string()));
            edits.push(Edit::new(r.end()..r.end(), close.to_string()));
            let by = i * (n + close.len_utf8()) + n;
            after.push(Range::new(r.anchor + by, r.head + by));
        }
        let cs = ChangeSet::from_edits(text, Origin::User, edits);
        self.main_mut().history.seal();
        let after = Selection::new(after, sel.primary_index());
        self.apply_change(cs, after, GroupKind::Other, env);
        self.main_mut().history.seal();
    }

    /// 自動で入れた組の間か (Backspace で両方を消す)。
    pub(crate) fn between_auto_pair(&self, pos: usize) -> bool {
        let d = self.cur_doc();
        let Some(lang) = self.auto_close_language(d) else {
            return false;
        };
        self.cur_view().closers.contains(&pos)
            && d.text.char_before(pos).is_some_and(|c| {
                close_of(lang, c).is_some() && close_of(lang, c) == d.text.char_at(pos)
            })
    }

    /// 括弧の組の間か (Enter で、間の行を深くして閉じる側を下へ送る)。
    pub(crate) fn between_brackets(&self, d: &Document, pos: usize) -> bool {
        self.auto_close_language(d).is_some()
            && BRACKETS.iter().any(|(o, c)| {
                d.text.char_before(pos) == Some(*o) && d.text.char_at(pos) == Some(*c)
            })
    }

    /// カーソルが離れた行の閉じる側を忘れる (入力を1つ処理した後に呼ぶ)。
    pub(crate) fn auto_close_tidy(&mut self) {
        let docs = &self.docs;
        for v in self.views.values_mut().filter(|v| !v.closers.is_empty()) {
            let Some(d) = docs.get(&v.doc) else {
                v.closers.clear();
                continue;
            };
            let len = d.text.len_bytes();
            let lines: Vec<usize> = v
                .selection
                .ranges()
                .iter()
                .map(|r| d.text.line_of(r.head.min(len)))
                .collect();
            v.closers
                .retain(|p| *p < len && lines.binary_search(&d.text.line_of(*p)).is_ok());
        }
    }
}

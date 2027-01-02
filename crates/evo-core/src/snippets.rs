//! スニペットを入れて、埋める所を順に移る。利用者の定型文を選ぶ (04 §2.7、05 §2.17。ADR-0097)。

use std::ops::Range;

use evo_text::{Assoc, ChangeSet, Origin, Range as SelRange, Selection};
use evo_ui::{Message, PaletteItem, StatusItem, Value, ViewId};

use crate::core::{Core, Env};
use crate::fold::{fold, fuzzy_match};
use crate::history::GroupKind;
use crate::jobs::{CompletionItem, DocId};
use crate::picks::Pick;
use crate::sanitize::sanitize;
use crate::snippet::{Expansion, Hole, Place, Snippet, expand};

/// 重ねて使えるスニペットの数。超えたら、外側のものから忘れる。
const MAX_RUNS: usize = 8;

/// `snippets.toml` がないときに出す例。`{product}` には製品の名前を入れる。
const SNIPPETS_EXAMPLE: &str = r#"# 定型文 ({product} の中で保存すると、すぐ使える)。
# Snippets for {product} (applied when saved in {product}).
#
# prefix を打つと補完の一覧に出る。Ctrl+K Shift+S では一覧から選べる。
# $1、$2 は Tab で順に移る所、${1:既定} は既定の文字、$0 は終わりの場所。
# language を省くと、どの言語でも使える。["c", "cpp"] のようにも書ける。
#
# Type the prefix to see it in the completion list, or pick one with Ctrl+K Shift+S.
# $1, $2 are the places Tab moves through, ${1:default} has default text, $0 is the end.
# Without language, it works in every language.

[[snippet]]
prefix = "todo"
name = "TODO"
body = "TODO(${1:name}): $0"

[[snippet]]
prefix = "fn"
name = "function"
language = "rust"
body = """
fn ${1:name}($2) {
	$0
}
"""
"#;

/// 埋めている途中のスニペット。
#[derive(Debug, Clone)]
pub(crate) struct Run {
    view: ViewId,
    doc: DocId,
    /// 入れた文字列の範囲
    whole: Range<usize>,
    /// 埋める所 (文字列の中の順)
    holes: Vec<Hole>,
    /// 移る順の番号 (`0` が最後)
    order: Vec<u32>,
    at: usize,
}

impl Run {
    /// 今の番号の所か。
    fn is_current(&self, h: &Hole) -> bool {
        h.number == self.order[self.at]
    }

    /// 本文の変更で写す。今の所に打った文字は、その所に入れる。
    fn map(&mut self, cs: &ChangeSet) {
        let current: Vec<usize> = (0..self.holes.len())
            .filter(|i| self.is_current(&self.holes[*i]))
            .collect();
        // 今の所か、今の所を囲む所
        let grows = |i: usize| {
            current.iter().any(|c| {
                let mut at = Some(*c);
                while let Some(k) = at.filter(|k| *k != i) {
                    at = self.holes[k].parent;
                }
                at == Some(i)
            })
        };
        let inside = |i: usize| {
            let mut at = self.holes[i].parent;
            while let Some(k) = at {
                if current.contains(&k) {
                    return true;
                }
                at = self.holes[k].parent;
            }
            false
        };
        let edits = cs.edits();
        let mut out = self.holes.clone();
        let mut gone = Vec::new();
        for (i, h) in out.iter_mut().enumerate() {
            let old = h.range.clone();
            let (start, end) = if grows(i) {
                (Assoc::Before, Assoc::After)
            } else if inside(i) {
                // 今の所の中にあるものは、上から打たれて消えたら忘れる
                if edits.iter().any(|e| {
                    !e.range.is_empty() && e.range.start <= old.start && old.end <= e.range.end
                }) {
                    gone.push(i);
                }
                (Assoc::After, Assoc::Before)
            } else {
                // 並んで接しているものは、打った文字の前か後ろに残す
                let after = current
                    .iter()
                    .any(|c| *c < i && self.holes[*c].range.end == old.start);
                let a = if after { Assoc::After } else { Assoc::Before };
                (a, a)
            };
            let s = cs.map_pos(old.start, start);
            h.range = s..cs.map_pos(old.end, end).max(s);
        }
        self.holes = out;
        if !gone.is_empty() {
            self.forget(&gone);
        }
        let s = cs.map_pos(self.whole.start, Assoc::Before);
        self.whole = s..cs.map_pos(self.whole.end, Assoc::After).max(s);
    }

    /// 消えた所を忘れる。
    fn forget(&mut self, gone: &[usize]) {
        let now = self.order[self.at];
        let mut to = vec![None; self.holes.len()];
        let mut left = Vec::new();
        for (i, h) in std::mem::take(&mut self.holes).into_iter().enumerate() {
            if !gone.contains(&i) {
                to[i] = Some(left.len());
                left.push(h);
            }
        }
        for h in &mut left {
            h.parent = h.parent.and_then(|p| to[p]);
        }
        self.holes = left;
        self.order
            .retain(|n| self.holes.iter().any(|h| h.number == *n));
        self.at = self.order.iter().position(|n| *n == now).unwrap_or(0);
    }

    /// 今の番号の所を選ぶ選択。
    fn selection(&self) -> Selection {
        let list = self.holes.iter().filter(|h| self.is_current(h));
        Selection::new(
            list.map(|h| SelRange::new(h.range.start, h.range.end))
                .collect(),
            0,
        )
    }
}

/// 移る順 (小さい番号から。`0` は最後)。
fn order_of(holes: &[Hole]) -> Vec<u32> {
    let mut order: Vec<u32> = holes.iter().map(|h| h.number).collect();
    order.sort_by_key(|n| n.wrapping_sub(1));
    order.dedup();
    order
}

/// スニペットを入れるときの指定。
pub(crate) struct Insert<'a> {
    pub source: &'a str,
    /// 印の付いた文字列か
    pub marks: bool,
    /// 2行目からの字下げを直すか
    pub adjust: bool,
    pub selected: &'a str,
    pub range: Range<usize>,
    /// ほかの所の編集
    pub extra: Vec<(Range<usize>, String)>,
    pub origin: Origin,
}

impl Core {
    /// 印を除いて、入れる文字列を作る。
    pub(crate) fn snippet_expand(
        &self,
        doc: DocId,
        at: usize,
        source: &str,
        marks: bool,
        adjust: bool,
        selected: &str,
    ) -> Expansion {
        let d = &self.docs[&doc];
        let line = d.text.line_start(d.text.line_of(at));
        let mut base = String::new();
        let mut p = line;
        while let Some(c) = d
            .text
            .char_at(p)
            .filter(|c| p < at && matches!(c, ' ' | '\t'))
        {
            base.push(c);
            p += 1;
        }
        let name = d.path.as_ref().and_then(|p| p.file_name());
        let name = name.map(|n| n.to_string_lossy().into_owned());
        expand(
            source,
            marks,
            &Place {
                eol: d.eol.as_str(),
                base: &base,
                unit: &self.doc_settings(d).indent_unit(),
                adjust,
                file_name: name.as_deref().unwrap_or_default(),
                selected,
            },
        )
    }

    /// 今の文書に入れて、最初の埋める所を選ぶ。
    pub(crate) fn snippet_put(&mut self, i: Insert<'_>, env: &Env<'_>) {
        let doc = self.main_id();
        let e = self.snippet_expand(doc, i.range.start, i.source, i.marks, i.adjust, i.selected);
        let len = e.text.len();
        let mut edits = vec![(i.range.clone(), e.text)];
        edits.extend(i.extra);
        let text = self.main().text.clone();
        let Some(cs) = crate::edits::checked_edits(&text, i.origin, edits) else {
            return;
        };
        let end = cs.map_pos(i.range.end, Assoc::After);
        let start = end.saturating_sub(len);
        let mut holes = e.holes;
        for h in &mut holes {
            h.range = h.range.start + start..h.range.end + start;
        }
        let run = (!holes.is_empty()).then(|| Run {
            view: self.cur_view().id,
            doc,
            whole: start..end,
            order: order_of(&holes),
            holes,
            at: 0,
        });
        let sel = match &run {
            Some(r) => r.selection(),
            None => Selection::point(end),
        };
        self.main_mut().history.seal();
        self.apply_change(cs, sel, GroupKind::Other, env);
        self.main_mut().history.seal();
        // 終わりの場所しかないものは、移る所がない
        if let Some(r) = run.filter(|r| r.order.len() > 1) {
            if self.runs.len() >= MAX_RUNS {
                self.runs.remove(0);
            }
            self.runs.push(r);
        }
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 本文が変わった。
    pub(crate) fn snippet_after_change(&mut self, doc: DocId, cs: &ChangeSet) {
        for r in self.runs.iter_mut().filter(|r| r.doc == doc) {
            r.map(cs);
        }
    }

    /// 毎回の処理の後に、スニペットの外に出ていないかを確かめる。
    pub(crate) fn snippet_tidy(&mut self) {
        if self.runs.is_empty() || self.views.is_empty() || self.panes.is_empty() {
            return;
        }
        let active = self.active_view();
        let at = self
            .views
            .get(&active)
            .map(|v| (v.doc, v.selection.primary().head));
        let before = self.runs.len();
        self.runs.retain(|r| {
            r.view == active
                && !r.whole.is_empty()
                && at.is_some_and(|(doc, head)| {
                    doc == r.doc && r.whole.start <= head && head <= r.whole.end
                })
        });
        self.redraw |= self.runs.len() != before;
    }

    /// スニペットの中にいるか (キーの文脈 `snippet`)。
    pub(crate) fn in_snippet(&self) -> bool {
        self.runs
            .last()
            .is_some_and(|r| r.view == self.active_view())
    }

    /// `snippet.next`、`snippet.previous`。
    pub(crate) fn cmd_snippet_step(&mut self, forward: bool, env: &Env<'_>) {
        if !self.in_snippet() {
            return;
        }
        let Some(r) = self.runs.last_mut() else {
            return;
        };
        r.at = if forward {
            (r.at + 1).min(r.order.len() - 1)
        } else {
            r.at.saturating_sub(1)
        };
        let sel = r.selection();
        // 終わりの場所に着いた
        if r.order[r.at] == 0 {
            self.runs.pop();
        }
        self.main_mut().history.seal();
        let v = self.cur_view_mut();
        v.selection = sel;
        v.sticky_col = None;
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// `snippet.end` (Esc): 選択はそのままにして、埋めるのをやめる。
    pub(crate) fn cmd_snippet_end(&mut self) {
        if self.runs.pop().is_some() {
            self.redraw = true;
        }
    }

    /// ビューの、まだ移っていない埋める所 (下線で示す)。
    pub(crate) fn snippet_stops(&self, view: ViewId) -> Vec<Range<usize>> {
        let Some(r) = self.runs.last().filter(|r| r.view == view) else {
            return Vec::new();
        };
        let mut list: Vec<Range<usize>> = r
            .holes
            .iter()
            .filter(|h| !r.is_current(h) && !h.range.is_empty())
            .map(|h| h.range.clone())
            .collect();
        list.sort_by_key(|x| x.start);
        list
    }

    /// 状態表示の「Tab で次へ」。
    pub(crate) fn snippet_status(&self) -> Option<StatusItem> {
        let r = self.runs.last().filter(|_| self.in_snippet())?;
        let key = self.first_key("snippet.next");
        Some(StatusItem::Job(
            Message::new("status-snippet")
                .arg("key", key)
                .arg("at", r.at as u64 + 1)
                .arg("count", r.order.len() as u64),
        ))
    }

    // ---- 利用者の定型文 ----

    /// 今の文書で使える定型文。
    fn usable_snippets(&self, doc: DocId) -> impl Iterator<Item = &Snippet> {
        let lang = self.docs[&doc].language.map(|l| l.id);
        self.settings.snippets.iter().filter(move |s| s.fits(lang))
    }

    /// 補完の一覧に足す定型文 (`start..pos` を打っている途中)。
    pub(crate) fn snippet_items(
        &self,
        doc: DocId,
        start: usize,
        pos: usize,
    ) -> Vec<CompletionItem> {
        // `値.` の後ろは、メンバーの名前を打っている
        if !self.settings.completion_snippets
            || self.docs[&doc].text.char_before(start) == Some('.')
        {
            return Vec::new();
        }
        let kind = self.label("snippet-item");
        self.usable_snippets(doc)
            .map(|s| CompletionItem {
                label: s.prefix.clone(),
                detail: Some(format!("{kind} {}", s.name).trim_end().to_owned()),
                filter: s.prefix.clone(),
                range: start..pos,
                insert: s.body.clone(),
                snippet: true,
                ..Default::default()
            })
            .collect()
    }

    /// `snippet.insert`。引数がなければ枠を出す。
    pub(crate) fn cmd_snippet_insert(&mut self, args: &Value, env: &Env<'_>) {
        if self.cur_view().source.is_some() || !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        let doc = self.main_id();
        if let Some(prefix) = args.get("prefix").and_then(Value::as_str) {
            let found = self.usable_snippets(doc).find(|s| s.prefix == prefix);
            match found.cloned() {
                Some(s) => self.snippet_use(&s, env),
                None => self
                    .warn(Message::new("notice-snippet-unknown").arg("prefix", sanitize(prefix))),
            }
            return;
        }
        if self.usable_snippets(doc).next().is_none() {
            self.info("notice-snippet-none");
            return;
        }
        self.open_pick(Pick::Snippets, 0);
    }

    /// 選んでいる文字を置き換えて入れる。
    fn snippet_use(&mut self, s: &Snippet, env: &Env<'_>) {
        let r = self.cur_view().selection.primary();
        let range = r.start()..r.end();
        let selected = self.main().text.slice_to_string(range.clone());
        self.snippet_put(
            Insert {
                source: &s.body,
                marks: true,
                adjust: true,
                selected: &selected,
                range,
                extra: Vec::new(),
                origin: Origin::User,
            },
            env,
        );
    }

    /// 絞り込んだ定型文 (一致した文字の番号も)。
    fn snippet_ranked(&self, query: &str) -> Vec<(&Snippet, Vec<usize>)> {
        let q: Vec<char> = fold(query.trim()).chars().filter(|c| *c != ' ').collect();
        let mut found: Vec<_> = self
            .usable_snippets(self.main_id())
            .enumerate()
            .filter_map(|(i, s)| {
                if q.is_empty() {
                    return Some((0, i, s, Vec::new()));
                }
                fuzzy_match(&q, &s.prefix)
                    .map(|(score, m)| (score, i, s, m))
                    .or_else(|| {
                        // 名前だけに合うものは、後に出す
                        fuzzy_match(&q, &s.name).map(|(n, _)| (n + 1_000, i, s, Vec::new()))
                    })
            })
            .collect();
        found.sort_by_key(|(score, i, _, _)| (*score, *i));
        found.into_iter().map(|(_, _, s, m)| (s, m)).collect()
    }

    /// 枠に渡す候補。
    pub(crate) fn snippet_pick_items(&self, query: &str) -> Vec<PaletteItem> {
        self.snippet_ranked(query)
            .into_iter()
            .map(|(s, matched)| {
                let first = s.body.lines().next().unwrap_or_default().trim();
                let sep = if s.name.is_empty() { "" } else { "  " };
                PaletteItem {
                    command: "snippet.insert".into(),
                    label: Message::new("finder-item").arg("name", sanitize(&s.prefix)),
                    category: Message::new("finder-folder")
                        .arg("folder", sanitize(&format!("{}{sep}{first}", s.name))),
                    key: None,
                    matched,
                    enabled: true,
                    ..Default::default()
                }
            })
            .collect()
    }

    /// 枠で選んだ。
    pub(crate) fn snippet_accept(&mut self, query: &str, selected: usize, env: &Env<'_>) {
        let list = self.snippet_ranked(query);
        let at = selected.min(list.len().saturating_sub(1));
        if let Some(s) = list.get(at).map(|(s, _)| (*s).clone()) {
            self.snippet_use(&s, env);
        }
    }

    /// `snippet.edit`: 設定の場所の `snippets.toml` を開く。なければ例を入れる。
    pub(crate) fn cmd_snippet_edit(&mut self, env: &Env<'_>) {
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        self.request_open(dir.join(crate::SNIPPETS_FILE), None, false, env);
        if self.main().is_loading() {
            let example = SNIPPETS_EXAMPLE.replace("{product}", &self.product_name);
            self.main_mut().template = Some(example.into());
        }
    }
}

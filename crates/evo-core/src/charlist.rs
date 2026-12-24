//! 文字の点検の一覧のタブ (04 §7.4、05 §2.15、ADR-0095)。
//!
//! 見つけたものに印を付け、決めたら1回の編集で直す。決めるまで、元の文書は変えない。

use std::ops::Range;

use evo_text::{Assoc, ChangeSet, Edit, Origin, Selection, Text};
use evo_ui::Message;

use crate::charcheck::{CHECK_CAP, CharCheckSpec, CharFindings, CharIssue, CharKind};
use crate::commands::Context;
use crate::core::{Core, Env, JobPurpose};
use crate::document::{DocRole, ReadOnly};
use crate::history::GroupKind;
use crate::jobs::{DocId, JobKind};
use crate::sanitize::sanitize;

/// 一覧の前の行の数 (キーの案内、まとめ)。
const HEAD: usize = 2;
/// 文字のコードを並べる文字数の上限。これより長いものはコードを出さない。
const CODES_MAX: usize = 3;

/// 一覧の行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    /// 種類の見出し
    Kind(CharKind),
    /// 見つけたもの (`CharList::items` の番号)
    Item(usize),
}

/// 文字の点検の一覧。
#[derive(Debug, Clone)]
pub(crate) struct CharList {
    /// 調べた文書
    doc: DocId,
    /// 調べたときの版番号
    version: u64,
    /// 調べた範囲 (空なら全体)
    ranges: Vec<Range<usize>>,
    items: Vec<CharIssue>,
    /// 印 (`items` と同じ並び)
    on: Vec<bool>,
    capped: bool,
    /// 行ごとの中身 (`HEAD` の後から)
    rows: Vec<Row>,
    /// 最後に開いた場所 (調べたときの本文の範囲)。戻るときに、選択と取り違えないために持つ
    opened: Option<Range<usize>>,
}

impl CharList {
    fn new(doc: DocId, version: u64, ranges: Vec<Range<usize>>, found: CharFindings) -> Self {
        let mut items = found.issues;
        // 種類の順に並べる (同じ種類の中は位置の順のまま)
        items.sort_by_key(|i| i.kind);
        let on = items
            .iter()
            .map(|i| i.kind.starts_on() && i.to.is_some())
            .collect();
        let mut rows = Vec::new();
        for kind in CharKind::ALL {
            let of = |(i, x): (usize, &CharIssue)| (x.kind == kind).then_some(Row::Item(i));
            let mut list = items.iter().enumerate().filter_map(of).peekable();
            if list.peek().is_some() {
                rows.push(Row::Kind(kind));
                rows.extend(list);
            }
        }
        Self {
            doc,
            version,
            ranges,
            items,
            on,
            capped: found.capped,
            rows,
            opened: None,
        }
    }

    /// 種類の中で直せるものの番号。
    fn fixable(&self, kind: CharKind) -> impl Iterator<Item = usize> + '_ {
        self.items
            .iter()
            .enumerate()
            .filter(move |(_, i)| i.kind == kind && i.to.is_some())
            .map(|(n, _)| n)
    }

    /// 印を切り替える。直した形がなければ偽。
    fn toggle(&mut self, row: Row) -> bool {
        match row {
            Row::Item(i) if self.items[i].to.is_some() => self.on[i] = !self.on[i],
            Row::Item(_) => return false,
            Row::Kind(kind) => {
                let list: Vec<usize> = self.fixable(kind).collect();
                if list.is_empty() {
                    return false;
                }
                let all = list.iter().all(|i| self.on[*i]);
                for i in list {
                    self.on[i] = !all;
                }
            }
        }
        true
    }

    fn mark(&self, row: Row) -> &'static str {
        let of = |on: usize, all: usize| match on {
            _ if all == 0 => "[!]",
            0 => "[ ]",
            n if n == all => "[x]",
            _ => "[-]",
        };
        match row {
            Row::Item(i) => of(
                usize::from(self.on[i]),
                usize::from(self.items[i].to.is_some()),
            ),
            Row::Kind(kind) => {
                let list: Vec<usize> = self.fixable(kind).collect();
                of(list.iter().filter(|i| self.on[**i]).count(), list.len())
            }
        }
    }

    /// 印の付いたものを直す編集 (位置の順)。
    fn edits(&self) -> Vec<Edit> {
        let mut edits: Vec<Edit> = self
            .items
            .iter()
            .zip(&self.on)
            .filter(|(_, on)| **on)
            .filter_map(|(i, _)| Some(Edit::new(i.range.clone(), i.to.as_deref()?)))
            .collect();
        edits.sort_by_key(|e| e.range.start);
        edits
    }
}

/// 文字と、そのコード。
fn with_codes(s: &str) -> String {
    let shown = sanitize(s);
    if s.chars().count() > CODES_MAX {
        return shown;
    }
    let codes: Vec<String> = s.chars().map(|c| format!("U+{:04X}", c as u32)).collect();
    // 見えない文字は、もうコードの形になっている
    if s.chars().any(char::is_whitespace) || shown.contains("<U+") {
        return codes.join(" ");
    }
    format!("{shown} {}", codes.join(" "))
}

impl Core {
    fn char_list(&self) -> Option<&CharList> {
        match &self.cur_doc().role {
            DocRole::CharCheck(l) if self.cur_view().source.is_none() => Some(l),
            _ => None,
        }
    }

    /// `view.check_characters`。
    pub(crate) fn check_characters(&mut self) {
        if self.char_list().is_some() {
            self.char_check_refresh();
            return;
        }
        let doc = self.main();
        if doc.is_loading() || !doc.is_normal() {
            self.info("notice-char-check-unavailable");
            return;
        }
        let id = doc.id;
        // 差分のビューからは、元の文書の全体を調べる
        let ranges = if self.cur_view().source.is_some() {
            Vec::new()
        } else {
            let sel = &self.cur_view().selection;
            let picked = sel.ranges().iter().filter(|r| !r.is_empty());
            picked.map(|r| r.as_std()).collect()
        };
        let version = doc.version;
        if let Some(list) = self.char_list_of(id) {
            self.show_document(list);
            // 一覧から開いた場所のままなら、一覧に戻るだけにする (付けた印を残す)
            let back = self.char_list().is_some_and(|l| {
                l.version == version && l.opened.as_slice() == ranges && !ranges.is_empty()
            });
            if back {
                return;
            }
        }
        self.char_check_job(id, ranges);
    }

    fn char_check_job(&mut self, id: DocId, ranges: Vec<Range<usize>>) {
        let running = |p: &JobPurpose| matches!(p, JobPurpose::CharCheck(d, _) if *d == id);
        let old = self.jobs.iter().find(|(_, p)| running(p)).map(|(j, _)| *j);
        if let Some(j) = old {
            self.cancel_job(j);
        }
        let doc = &self.docs[&id];
        let spec = CharCheckSpec {
            text: doc.text.clone(),
            ranges: ranges.clone(),
            encoding: doc.encoding,
        };
        self.start_job(
            id,
            JobKind::CheckCharacters(Box::new(spec)),
            JobPurpose::CharCheck(id, ranges),
        );
    }

    fn char_list_of(&self, doc: DocId) -> Option<DocId> {
        self.docs
            .values()
            .find(|d| matches!(&d.role, DocRole::CharCheck(l) if l.doc == doc))
            .map(|d| d.id)
    }

    /// 調べ終えた。一覧を出す (もうあれば、中身を入れ替える)。
    pub(crate) fn char_checked(
        &mut self,
        id: DocId,
        version: u64,
        ranges: Vec<Range<usize>>,
        found: CharFindings,
    ) {
        let existing = self.char_list_of(id);
        if found.issues.is_empty() && existing.is_none() {
            self.info("notice-char-check-none");
            return;
        }
        if found.capped {
            self.warn(Message::new("notice-char-check-capped").arg("cap", CHECK_CAP as u64));
        }
        self.target = None;
        let list = match existing {
            // 前に出さずに入れ替える (直した後に、ほかのタブへ移っていることがある)
            Some(d) => d,
            None => self.git_tab(None),
        };
        // 入れ替えるときは、同じ行の所にカーソルを残す
        let keep = self
            .views
            .values()
            .find(|v| v.doc == list)
            .filter(|_| existing.is_some())
            .and_then(|v| {
                let d = self.docs.get(&list)?;
                Some(d.text.line_of(v.selection.primary().head))
            });
        let first = keep.unwrap_or(HEAD + 1);
        let name = self
            .docs
            .get(&id)
            .and_then(crate::document::Document::file_name);
        if let Some(d) = self.docs.get_mut(&list) {
            d.role = DocRole::CharCheck(Box::new(CharList::new(id, version, ranges, found)));
            d.read_only = Some(ReadOnly::CharCheck);
            d.title = Some(match name {
                Some(n) => Message::new("char-check-title").arg("name", sanitize(&n)),
                None => Message::new("char-check-title-untitled"),
            });
        }
        self.char_list_render(list, Some(first));
    }

    /// 本文を作り直す。`line` はカーソルを置く行。
    fn char_list_render(&mut self, list: DocId, line: Option<usize>) {
        let Some(DocRole::CharCheck(l)) = self.docs.get(&list).map(|d| &d.role) else {
            return;
        };
        let on = l.on.iter().filter(|x| **x).count();
        let mut out = format!("{}\n", self.git_list_hint(Context::CharCheck));
        out.push_str(&if l.items.is_empty() {
            self.label_or("char-check-empty", "Nothing found")
        } else {
            format!(
                "{} {}  {} {}{}",
                self.label_or("char-check-found", "Found:"),
                l.items.len(),
                self.label_or("char-check-marked", "Marked:"),
                on,
                if l.capped { "  …" } else { "" }
            )
        });
        out.push('\n');
        let gone = self.label_or("char-check-delete", "(delete)");
        for row in &l.rows {
            let mark = l.mark(*row);
            match row {
                Row::Kind(kind) => {
                    let (id, fallback) = kind.label();
                    let n = l.items.iter().filter(|i| i.kind == *kind).count();
                    out.push_str(&format!("{mark} {} ({n})\n", self.label_or(id, fallback)));
                }
                Row::Item(i) => {
                    let x = &l.items[*i];
                    let to = match x.to.as_deref() {
                        None => String::new(),
                        Some("") => format!(" → {gone}"),
                        Some(s) => format!(" → {}", with_codes(s)),
                    };
                    out.push_str(&format!(
                        "  {mark} {}:{}  {}{to}  | {}[{}]{}\n",
                        x.line + 1,
                        x.column + 1,
                        with_codes(&x.from),
                        sanitize(&x.before),
                        sanitize(&x.from),
                        sanitize(&x.after),
                    ));
                }
            }
        }
        let rows = l.rows.len();
        if let Some(d) = self.docs.get_mut(&list) {
            d.set_text(Text::from_str(&out));
            d.version += 1;
            if let Some(line) = line {
                let line = line.min((HEAD + rows).saturating_sub(1));
                let p = d.text.line_start(line);
                for v in self.views.values_mut().filter(|v| v.doc == list) {
                    v.selection = Selection::point(p);
                }
            }
        }
        self.redraw = true;
    }

    /// カーソルの行。
    fn char_row(&mut self) -> Option<(usize, Row)> {
        let line = self
            .cur_doc()
            .text
            .line_of(self.cur_view().selection.primary().head);
        let row = self
            .char_list()
            .and_then(|l| l.rows.get(line.checked_sub(HEAD)?).copied());
        if row.is_none() {
            self.info("notice-git-pick-row");
        }
        Some((line, row?))
    }

    /// `chars.toggle`。
    pub(crate) fn char_toggle(&mut self) {
        let Some((line, row)) = self.char_row() else {
            return;
        };
        let list = self.cur_view().doc;
        let Some(DocRole::CharCheck(l)) = self.docs.get_mut(&list).map(|d| &mut d.role) else {
            return;
        };
        if l.toggle(row) {
            self.char_list_render(list, Some(line));
        } else {
            self.info("notice-char-check-no-fix");
        }
    }

    /// `chars.open`。元の文書のその位置へ移る。
    pub(crate) fn char_open(&mut self, env: &Env<'_>) {
        let Some((_, row)) = self.char_row() else {
            return;
        };
        let Row::Item(i) = row else {
            self.info("notice-git-pick-row");
            return;
        };
        let Some(l) = self.char_list() else {
            return;
        };
        let (id, version, item) = (l.doc, l.version, l.items[i].clone());
        let Some(doc) = self.docs.get(&id) else {
            self.info("notice-char-check-closed");
            return;
        };
        // 調べた後の編集に合わせて写す。写せないほど古ければ、行と桁で移る
        let range = match doc.changes_since(version) {
            Some(changes) => changes.iter().fold(item.range.clone(), |r, cs| {
                let start = cs.map_pos(r.start, Assoc::After);
                start..cs.map_pos(r.end, Assoc::Before).max(start)
            }),
            None => {
                let p = crate::lineops::char_pos(&doc.text, item.line, Some(item.column)).1;
                p..p
            }
        };
        self.nav_push();
        if let Some(DocRole::CharCheck(l)) = self.docs.get_mut(&self.main_id()).map(|d| &mut d.role)
        {
            l.opened = Some(item.range);
        }
        self.show_document(id);
        if self.cur_view().doc != id {
            return;
        }
        self.cur_view_mut().selection =
            Selection::single(evo_text::Range::new(range.start, range.end));
        self.cur_view_mut().sticky_col = None;
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 調べた範囲を、今の本文に写す。写せなければ全体にする。
    fn char_ranges_now(&self, l: &CharList) -> Vec<Range<usize>> {
        let Some(changes) = self
            .docs
            .get(&l.doc)
            .and_then(|d| d.changes_since(l.version))
        else {
            return Vec::new();
        };
        let map = |r: &Range<usize>| {
            changes.iter().fold(r.clone(), |r, cs| {
                let start = cs.map_pos(r.start, Assoc::Before);
                start..cs.map_pos(r.end, Assoc::After).max(start)
            })
        };
        l.ranges.iter().map(map).collect()
    }

    /// F5: 調べ直す。
    pub(crate) fn char_check_refresh(&mut self) {
        let Some(l) = self.char_list() else {
            return;
        };
        let (id, ranges) = (l.doc, self.char_ranges_now(l));
        if self.docs.get(&id).is_none_or(|d| d.is_loading()) {
            self.info("notice-char-check-closed");
            return;
        }
        self.char_check_job(id, ranges);
    }

    /// `chars.apply`。印の付いたものを1回の編集で直し、調べ直す。
    pub(crate) fn char_apply(&mut self, env: &Env<'_>) {
        let Some(l) = self.char_list() else {
            self.info("notice-git-pick-row");
            return;
        };
        let (id, version, edits) = (l.doc, l.version, l.edits());
        let Some(doc) = self.docs.get(&id) else {
            self.info("notice-char-check-closed");
            return;
        };
        if doc.version != version {
            self.info("notice-char-check-stale");
            self.char_check_refresh();
            return;
        }
        if !doc.is_editable() {
            self.info("notice-char-check-readonly");
            return;
        }
        if edits.is_empty() {
            self.info("notice-char-check-nothing-marked");
            return;
        }
        let count = edits.len();
        let cs = ChangeSet::from_edits(&doc.text, Origin::User, edits);
        // 前に出ていない文書を直す
        let old = self.target.replace(id);
        let sel = self.main_selection().map(&cs);
        self.main_mut().history.seal();
        self.apply_change(cs, sel, GroupKind::Other, env);
        self.main_mut().history.seal();
        self.target = old;
        self.notice_info(Message::new("notice-char-check-fixed").arg("count", count as u64));
        self.char_check_refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> CharList {
        let text = Text::from_str("①ｱ髙か\u{3099}②");
        let spec = CharCheckSpec {
            text,
            ranges: Vec::new(),
            encoding: crate::encoding::TextEncoding::Utf8,
        };
        let found = crate::charcheck::check_characters(&spec, &|| false).unwrap();
        CharList::new(DocId(1), 0, Vec::new(), found)
    }

    #[test]
    fn grouped_rows_and_marks() {
        let mut l = list();
        assert_eq!(
            l.rows,
            [
                Row::Kind(CharKind::Decomposed),
                Row::Item(0),
                Row::Kind(CharKind::HalfKana),
                Row::Item(1),
                Row::Kind(CharKind::Vendor),
                Row::Item(2),
                Row::Item(3),
                Row::Item(4),
            ]
        );
        let marks = |l: &CharList| -> Vec<&str> { l.rows.iter().map(|r| l.mark(*r)).collect() };
        assert_eq!(
            marks(&l),
            ["[x]", "[x]", "[x]", "[x]", "[ ]", "[ ]", "[!]", "[ ]"]
        );
        assert!(l.toggle(Row::Item(2)));
        assert_eq!(l.mark(Row::Kind(CharKind::Vendor)), "[-]");
        // 直した形のないものには、印を付けない
        assert!(!l.toggle(Row::Item(3)));
        assert!(l.toggle(Row::Kind(CharKind::Vendor)));
        assert_eq!(l.on, [true, true, true, false, true]);
        assert!(l.toggle(Row::Kind(CharKind::Vendor)));
        assert_eq!(l.on, [true, true, false, false, false]);
        assert_eq!(l.edits().len(), 2);
        assert!(l.edits()[0].range.start < l.edits()[1].range.start);
    }

    #[test]
    fn codes_are_shown_for_short_text() {
        assert_eq!(with_codes("①"), "① U+2460");
        assert_eq!(with_codes("\u{200b}"), "U+200B");
        assert_eq!(with_codes("\u{a0}"), "U+00A0");
        assert_eq!(with_codes("ｶﾀｶﾅ"), "ｶﾀｶﾅ");
    }
}

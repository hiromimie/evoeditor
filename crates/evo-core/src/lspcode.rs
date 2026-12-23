//! 整形とコードアクション (v0.6.14。04 §11.3.1、ADR-0094)。

use std::collections::BTreeMap;
use std::time::Duration;

use evo_text::{ChangeSet, Eol, Origin, Text};
use evo_ui::{Message, Notice, PaletteItem};

use crate::core::{AfterSave, Core, Env, TimerPurpose};
use crate::diff::{LineHunk, diff_lines};
use crate::edits::{checked_change, checked_edits};
use crate::fold::rank;
use crate::history::GroupKind;
use crate::jobs::{
    DocId, LspAnswer, LspCodeAction, LspFileEdit, LspQuery, LspRequest, LspServerState,
    ServiceEffect,
};
use crate::lspquery::{Kind, Pending};
use crate::picks::Pick;
use crate::sanitize::sanitize;

/// 保存の前の整形の答えを待つ時間 (04 §11.3.1)。
const FORMAT_SAVE_WAIT: Duration = Duration::from_secs(2);

/// import の整理の種類。
const ORGANIZE: &str = "source.organizeImports";

/// 編集を当てた後に動かす、言語サーバーのコマンド。
#[derive(Debug, Clone)]
pub(crate) struct AfterEdit {
    /// もとの文書
    doc: DocId,
    /// 見出し
    title: String,
    /// コマンド
    command: String,
}

/// 整形を待っている保存。
#[derive(Debug)]
pub(crate) struct SaveWait {
    query: u64,
    then: Option<AfterSave>,
}

/// 整形とコードアクションの状態。
#[derive(Debug, Default)]
pub(crate) struct CodeState {
    /// 整形を待っている保存 (文書ごと)
    pub(crate) saves: BTreeMap<DocId, SaveWait>,
    /// 選ぶ枠に出しているコードアクションと、尋ねた文書
    actions: Option<(Pending, Vec<LspCodeAction>)>,
    /// 編集を当て終えたら動かすコマンド
    pub(crate) after: Option<AfterEdit>,
}

/// 新しい文字列の改行をそろえる。
fn with_eol(s: &str, eol: Eol) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                it.next_if_eq(&'\n');
                out.push_str(eol.as_str());
            }
            '\n' => out.push_str(eol.as_str()),
            c => out.push(c),
        }
    }
    out
}

/// 前と後の文字列の、頭と終わりの同じ所を除いた範囲 (前の側) と、残りの新しい文字列。
fn shrink<'a>(old: &str, new: &'a str) -> (std::ops::Range<usize>, &'a str) {
    let head: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    let tail: usize = old[head..]
        .chars()
        .rev()
        .zip(new[head..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    (head..old.len() - tail, &new[head..new.len() - tail])
}

/// `old` を `new` にする編集を、変わった所だけで作る。
fn minimal(old: &Text, new: &Text) -> Vec<(std::ops::Range<usize>, String)> {
    let mut out = Vec::new();
    let mut push = |old_range: std::ops::Range<usize>, new_range: std::ops::Range<usize>| {
        let a = old.slice_to_string(old_range.clone());
        let b = new.slice_to_string(new_range);
        let (r, s) = shrink(&a, &b);
        if !r.is_empty() || !s.is_empty() {
            let at = old_range.start;
            out.push((at + r.start..at + r.end, s.to_string()));
        }
    };
    for LineHunk { before, after } in diff_lines(old, new) {
        let span =
            |t: &Text, r: &std::ops::Range<usize>| t.line_start(r.start)..t.line_start(r.end);
        if before.len() == after.len() {
            // 行の数が同じなら、行ごとに直す (字下げだけの変更で、行の中のカーソルを動かさない)
            for (a, b) in before.zip(after) {
                let (mut x, mut y) = (span(old, &(a..a + 1)), span(new, &(b..b + 1)));
                // 改行の種類が混ざった文書で、改行だけの違いは変えない
                let (ends, end) = (old.line_end(a), new.line_end(b));
                if ends < x.end && end < y.end {
                    x.end = ends;
                    y.end = end;
                }
                push(x, y);
            }
        } else {
            push(span(old, &before), span(new, &after));
        }
    }
    out
}

impl Core {
    // ---- 整形 ----

    /// `lsp.format`、`lsp.format_selection`。
    pub(crate) fn cmd_format(&mut self, selection: bool) {
        let Some((doc, view, version, pos)) = self.lsp_target() else {
            self.lsp_not_ready();
            return;
        };
        if !self.docs[&doc].is_editable() {
            self.read_only_notice();
            return;
        }
        let range = selection.then(|| self.cur_view().selection.primary().as_std());
        if range.as_ref().is_some_and(std::ops::Range::is_empty) {
            self.info("notice-format-no-selection");
            return;
        }
        let query = self.format_query(doc, range);
        self.lsp_send(
            Pending {
                doc,
                view,
                version,
                pos,
                kind: Kind::Format,
            },
            query,
        );
    }

    fn format_query(&self, doc: DocId, range: Option<std::ops::Range<usize>>) -> LspQuery {
        let ds = self.doc_settings(&self.docs[&doc]);
        LspQuery::Format {
            range,
            width: if ds.insert_spaces {
                ds.indent_width
            } else {
                ds.tab_width
            },
            spaces: ds.insert_spaces,
        }
    }

    pub(crate) fn format_answer(
        &mut self,
        id: u64,
        p: &Pending,
        edits: Vec<(std::ops::Range<usize>, String)>,
        env: &Env<'_>,
    ) {
        let saving = self.format_save_take(p.doc, id);
        let stale = self.docs.get(&p.doc).map(|d| d.version) != Some(p.version);
        let changed = if stale {
            None
        } else {
            self.with_doc(p.doc, |c| c.apply_format(edits, env))
        };
        if let Some(then) = saving {
            if stale {
                self.info("notice-format-save-skipped");
            } else if changed.is_none() {
                self.info("notice-format-save-failed");
            }
            self.with_doc(p.doc, |c| c.save_after_format(then, env));
            return;
        }
        match changed {
            Some(0) => self.info("notice-format-nothing"),
            Some(n) => self.notify(Notice::info(
                Message::new("notice-formatted").arg("count", n as u64),
            )),
            None if stale => self.info("notice-lsp-stale"),
            None => self.info("notice-lsp-bad-edits"),
        }
    }

    /// 整形の答えを、変わった所だけの編集にして当てる (1回の undo で戻る)。返すのは変えた所の数。
    /// 答えの範囲が正しくなければ `None`。
    fn apply_format(
        &mut self,
        edits: Vec<(std::ops::Range<usize>, String)>,
        env: &Env<'_>,
    ) -> Option<usize> {
        let doc = self.main();
        if !doc.is_editable() {
            return None;
        }
        let old = doc.text.clone();
        let eol = doc.eol;
        let whole = checked_edits(
            &old,
            Origin::Lsp,
            edits.into_iter().map(|(r, s)| (r, with_eol(&s, eol))),
        )?;
        let mut new = old.clone();
        whole.apply(&mut new);
        let list = minimal(&old, &new);
        let n = list.len();
        if n > 0 {
            let cs = checked_edits(&old, Origin::Lsp, list)?;
            self.apply_lsp_change(cs, env);
        }
        Some(n)
    }

    /// 言語サーバーの編集を1つのまとまりとして当てる。
    fn apply_lsp_change(&mut self, cs: ChangeSet, env: &Env<'_>) {
        let sel = self.main_selection().map(&cs);
        self.main_mut().history.seal();
        self.apply_change(cs, sel, GroupKind::Other, env);
        self.main_mut().history.seal();
    }

    /// 保存の前の整形を求める。答えを待つなら `true`。
    pub(crate) fn format_before_save(&mut self, then: &Option<AfterSave>, env: &Env<'_>) -> bool {
        let id = self.main_id();
        if let Some(w) = self.q.code.saves.get_mut(&id) {
            // もう待っている。続きがあれば、それを使う
            if then.is_some() {
                w.then.clone_from(then);
            }
            return true;
        }
        let d = self.main();
        let ready = d
            .lsp
            .as_ref()
            .is_some_and(|l| l.state == LspServerState::Running);
        if !ready || !d.is_editable() || !self.doc_settings(d).format_on_save {
            return false;
        }
        let version = d.version;
        let view = self.cur_view().id;
        let query = self.format_query(id, None);
        let query = self.lsp_send(
            Pending {
                doc: id,
                view,
                version,
                pos: 0,
                kind: Kind::Format,
            },
            query,
        );
        let then = then.clone();
        self.q.code.saves.insert(id, SaveWait { query, then });
        self.set_timer(TimerPurpose::FormatSave(id), env.now + FORMAT_SAVE_WAIT);
        true
    }

    /// この問い合わせを待っていた保存を取り出す。
    fn format_save_take(&mut self, doc: DocId, query: u64) -> Option<Option<AfterSave>> {
        let w = self.q.code.saves.get(&doc)?;
        if w.query != query {
            return None;
        }
        self.q.code.saves.remove(&doc).map(|w| w.then)
    }

    /// 保存の前の整形ができなかった。整形せずに保存する。
    pub(crate) fn format_save_failed(
        &mut self,
        id: u64,
        answer: &LspAnswer,
        env: &Env<'_>,
    ) -> bool {
        let doc = self
            .q
            .code
            .saves
            .iter()
            .find(|(_, w)| w.query == id)
            .map(|(d, _)| *d);
        let Some(doc) = doc else {
            return false;
        };
        // 対応していない言語サーバーでは、保存のたびに知らせない
        if !matches!(answer, LspAnswer::Unsupported) {
            self.info("notice-format-save-failed");
        }
        if let Some(then) = self.format_save_take(doc, id) {
            self.with_doc(doc, |c| c.save_after_format(then, env));
        }
        true
    }

    /// 答えが時間内に来なかった。
    pub(crate) fn format_save_timeout(&mut self, doc: DocId, env: &Env<'_>) {
        let Some(w) = self.q.code.saves.remove(&doc) else {
            return;
        };
        self.lsp_cancel(w.query);
        if self.docs.contains_key(&doc) {
            self.info("notice-format-save-timeout");
            self.with_doc(doc, |c| c.save_after_format(w.then, env));
        }
    }

    fn save_after_format(&mut self, then: Option<AfterSave>, env: &Env<'_>) {
        if !self.can_save() {
            return;
        }
        if self.main().saving.is_some() {
            self.main_mut().save_queued = Some(then);
            return;
        }
        if let Some(path) = self.main().path.clone() {
            self.save_now(path, then, env);
        }
    }

    // ---- コードアクション ----

    /// `lsp.code_action`、`lsp.organize_imports`。
    pub(crate) fn cmd_code_action(&mut self, organize: bool) {
        let Some((doc, view, version, pos)) = self.lsp_target() else {
            self.lsp_not_ready();
            return;
        };
        if !self.docs[&doc].is_editable() {
            self.read_only_notice();
            return;
        }
        let range = if organize {
            0..self.docs[&doc].text.len_bytes()
        } else {
            self.cur_view().selection.primary().as_std()
        };
        self.lsp_send(
            Pending {
                doc,
                view,
                version,
                pos,
                kind: Kind::Actions { organize },
            },
            LspQuery::CodeActions {
                range,
                only: organize.then_some(ORGANIZE),
            },
        );
    }

    pub(crate) fn actions_answer(&mut self, p: &Pending, list: Vec<LspCodeAction>) {
        let organize = matches!(p.kind, Kind::Actions { organize: true });
        if !self.lsp_answer_fits(p) {
            return;
        }
        if list.is_empty() {
            self.info(if organize {
                "notice-organize-nothing"
            } else {
                "notice-no-code-actions"
            });
            return;
        }
        if organize {
            self.action_choose(p.clone(), list.into_iter().next().expect("空でない"));
            return;
        }
        self.q.code.actions = Some((p.clone(), list));
        self.open_pick(Pick::Actions, 0);
    }

    /// 尋ねたときの画面と本文のままか。本文が変わっていれば知らせる。
    pub(crate) fn lsp_answer_fits(&mut self, p: &Pending) -> bool {
        if self.active_view() != p.view || self.context() != crate::commands::Context::Editor {
            return false;
        }
        if self.docs.get(&p.doc).map(|d| d.version) != Some(p.version) {
            self.info("notice-lsp-stale");
            return false;
        }
        true
    }

    /// コードアクションの種類の名前。
    fn action_kind(kind: &str) -> &'static str {
        match kind.split('.').next().unwrap_or("") {
            "quickfix" => "code-action-quickfix",
            "refactor" => "code-action-refactor",
            "source" => "code-action-source",
            _ => "code-action-other",
        }
    }

    fn actions_ranked(&self, query: &str) -> Vec<(usize, Vec<usize>)> {
        let Some((_, list)) = &self.q.code.actions else {
            return Vec::new();
        };
        rank(query, list.iter().map(|a| a.title.as_str()))
    }

    pub(crate) fn action_items(&self, query: &str) -> Vec<PaletteItem> {
        let Some((_, list)) = &self.q.code.actions else {
            return Vec::new();
        };
        self.actions_ranked(query)
            .into_iter()
            .map(|(i, matched)| PaletteItem {
                command: "lsp.code_action".into(),
                label: Message::new("finder-item").arg("name", sanitize(&list[i].title)),
                category: Message::new(Self::action_kind(&list[i].kind)),
                key: None,
                matched,
                enabled: true,
            })
            .collect()
    }

    pub(crate) fn action_accept(&mut self, query: &str, selected: usize) {
        let ranked = self.actions_ranked(query);
        let Some((p, list)) = self.q.code.actions.take() else {
            return;
        };
        let at = selected.min(ranked.len().saturating_sub(1));
        if let Some(a) = ranked.get(at).and_then(|(i, _)| list.into_iter().nth(*i)) {
            self.action_choose(p, a);
        }
    }

    /// 選んだコードアクションの中身を求める。
    fn action_choose(&mut self, p: Pending, a: LspCodeAction) {
        let kind = Kind::Action(sanitize(&a.title));
        self.lsp_send(Pending { kind, ..p }, LspQuery::Action(a.raw));
    }

    pub(crate) fn action_answer(
        &mut self,
        p: &Pending,
        files: Vec<LspFileEdit>,
        command: Option<String>,
        env: &Env<'_>,
    ) {
        let Kind::Action(title) = p.kind.clone() else {
            return;
        };
        let after = command.map(|command| AfterEdit {
            doc: p.doc,
            title: title.clone(),
            command,
        });
        let empty = files.iter().all(|f| f.edits.is_empty());
        if empty {
            match after {
                Some(a) => self.execute_after(a),
                None => self.info("notice-lsp-rename-nothing"),
            }
            return;
        }
        match self.apply_or_review(p.doc, &title, files, after.clone(), env) {
            Applied::Done => {
                if let Some(a) = after {
                    self.execute_after(a);
                }
            }
            Applied::Review | Applied::No => {}
        }
    }

    /// 今の文書だけの編集ならすぐ当てる。ほかのファイルにもかかるなら、一覧に出して確かめる。
    fn apply_or_review(
        &mut self,
        doc: DocId,
        title: &str,
        files: Vec<LspFileEdit>,
        after: Option<AfterEdit>,
        env: &Env<'_>,
    ) -> Applied {
        let only = match files.as_slice() {
            [f] => f.doc.filter(|(d, _)| *d == doc),
            _ => None,
        };
        let Some((_, version)) = only else {
            self.review_edits("lsp-action-title", title, files, after);
            return Applied::Review;
        };
        let d = &self.docs[&doc];
        let eol = d.eol;
        let cs = (d.version == version && d.is_editable())
            .then(|| {
                let new: Vec<(_, &str, String)> = files[0]
                    .edits
                    .iter()
                    .map(|e| (e.range.clone(), e.old.as_str(), with_eol(&e.text, eol)))
                    .collect();
                checked_change(
                    &d.text,
                    Origin::Lsp,
                    new.iter().map(|(r, a, b)| (r.clone(), *a, b.as_str())),
                )
            })
            .flatten();
        let Some(cs) = cs else {
            self.info("notice-lsp-stale");
            return Applied::No;
        };
        self.with_doc(doc, |c| c.apply_lsp_change(cs, env));
        Applied::Done
    }

    /// 言語サーバーのコマンドを動かす。
    pub(crate) fn execute_after(&mut self, a: AfterEdit) {
        let Some(d) = self.docs.get(&a.doc) else {
            return;
        };
        let p = Pending {
            doc: a.doc,
            view: self.active_view(),
            version: d.version,
            pos: 0,
            kind: Kind::Execute(a.title),
        };
        self.lsp_send(p, LspQuery::Execute(a.command));
    }

    /// 動かしたコマンドの途中で、言語サーバーが本文の書き換えを求めた。
    pub(crate) fn apply_edit_asked(
        &mut self,
        token: u64,
        query: u64,
        files: Vec<LspFileEdit>,
        env: &Env<'_>,
    ) {
        let asked = self.lsp_pending(query).and_then(|p| match &p.kind {
            Kind::Execute(title) => Some((p.doc, title.clone())),
            _ => None,
        });
        let applied = match asked {
            Some((doc, title)) if self.docs.contains_key(&doc) => {
                let r = self.apply_or_review(doc, &title, files, None, env);
                matches!(r, Applied::Done)
            }
            _ => false,
        };
        self.emit(ServiceEffect::Lsp(LspRequest::EditApplied {
            token,
            applied,
        }));
    }
}

/// 編集の当て方の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Applied {
    /// 当てた
    Done,
    /// 一覧に出した
    Review,
    /// 当てられなかった
    No,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(old: &str, new: &str) -> (Vec<(std::ops::Range<usize>, String)>, String) {
        let mut t = Text::from_str(old);
        let list = minimal(&t, &Text::from_str(new));
        checked_edits(&t, Origin::Lsp, list.clone())
            .unwrap()
            .apply(&mut t);
        (list, t.to_string_lossless())
    }

    #[test]
    fn only_the_changed_parts_are_edited() {
        // 字下げだけ
        let (e, t) = run("a\n  b\nc\n", "a\n    b\nc\n");
        assert_eq!(t, "a\n    b\nc\n");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].1, "  ");
        // 行の数が変わる
        for (a, b) in [
            ("a\nb\n", "a\n\nb\n"),
            ("f(a,b)\nx", "f(\n  a,\n  b\n)\nx\n"),
            ("a\n\n\nb\n", "a\nb\n"),
            ("", "x\n"),
            ("x\n", ""),
            ("あい\r\nう", "あ い\r\nう\r\n"),
        ] {
            assert_eq!(run(a, b).1, b, "{a:?}");
        }
        assert!(run("a\n", "a\n").0.is_empty());
        // 混ざった改行は残す
        assert_eq!(run("a\r\nb\n", "a\n b\n").1, "a\r\n b\n");
    }

    #[test]
    fn line_ends_follow_the_document() {
        assert_eq!(with_eol("a\nb\r\nc\rd", Eol::CrLf), "a\r\nb\r\nc\r\nd");
        assert_eq!(with_eol("a\r\n", Eol::Lf), "a\n");
    }
}

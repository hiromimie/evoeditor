//! 言語サーバーへの問い合わせ (補完、ホバー、定義、参照、名前の変更。v0.5。04 §11.3、05 §2.9)。
//!
//! 問い合わせは番号を付けて係に送り、答えは `LspEvent::Answer` で受ける。送った後に本文や
//! カーソルが変わった答えは捨てる。ホバーは、新しく尋ねたら前の問い合わせを取り消す。補完だけは、
//! 同じ名前を打ち続けている間は答えを待ち、今の本文に写して使う (ADR-0093)。

use std::collections::HashMap;
use std::path::PathBuf;

use evo_text::{Assoc, ChangeSet, Origin};
use evo_ui::{Message, PopupItem, PopupKind, PopupLine, PopupModel, ViewId};

use crate::core::{Core, Env};
use crate::edits::with_eol;
use crate::jobs::{
    CompletionItem, DocId, ExactEdits, FileHits, Hit, JobKind, LspAnswer, LspFileEdit, LspLocation,
    LspQuery, LspRequest, LspServerState, ProjectReplace, ReplaceSkip, ReplaceSummary,
    ServiceEffect,
};
use crate::sanitize::sanitize;
use crate::snippets::Insert;
use crate::ui::{Field, InputPurpose, InputState};
use evo_ui::InputKind;

/// 補完の一覧に出す行の数 (05 §2.9)。
pub const COMPLETION_ROWS: usize = 10;
/// ホバーに出す行の数 (05 §2.9)。
pub const HOVER_ROWS: usize = 20;

/// 答えを待っている問い合わせ。
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    pub(crate) doc: DocId,
    pub(crate) view: ViewId,
    pub(crate) version: u64,
    pub(crate) pos: usize,
    pub(crate) kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    Completion,
    Hover,
    Definition,
    /// 実装、型の定義 (v0.6.21)
    Implementation,
    TypeDefinition,
    References,
    Rename(String),
    /// 整形 (v0.6.14。`lspcode.rs`)
    Format,
    /// コードアクションの一覧 (`organize` なら import の整理)
    Actions {
        organize: bool,
    },
    /// 選んだコードアクションの中身 (見出し)
    Action(String),
    /// コードアクションのコマンド (見出し)
    Execute(String),
    /// 引数の案内 (`signature.rs`)
    Signature,
    /// シンボル (`symbols.rs`)
    DocumentSymbols,
    WorkspaceSymbols,
    SymbolLocation,
}

/// 開いている補完の一覧。
#[derive(Debug, Clone)]
pub(crate) struct CompletionState {
    doc: DocId,
    view: ViewId,
    /// 名前の頭 (絞り込みの文字列はここからカーソルまで)
    start: usize,
    /// 文書の単語から作った (言語サーバーを使わない。04 §11.3.2)
    local: bool,
    /// ↑↓ などで候補を選んだ
    moved: bool,
    /// `items` の先頭にある、利用者の定型文の数
    own: usize,
    /// 候補 (範囲は今の本文に写したもの)
    items: Vec<CompletionItem>,
    /// 絞り込んだ候補の番号
    shown: Vec<usize>,
    selected: usize,
    first: usize,
    incomplete: bool,
    /// 待っている問い合わせ
    pending: Option<u64>,
    /// Ctrl+Space で求めた (候補がなければ知らせる)
    manual: bool,
    /// 最後に絞り込んだ文字列
    prefix: String,
    /// 待っている問い合わせを送った後の変更 (答えの範囲を今の本文に写す)
    since: Vec<ChangeSet>,
}

/// 開いているホバー。
#[derive(Debug, Clone)]
pub(crate) struct HoverState {
    view: ViewId,
    version: u64,
    pos: usize,
    lines: Vec<PopupLine>,
    first: usize,
}

/// 問い合わせの状態。
#[derive(Debug, Default)]
pub(crate) struct QueryState {
    next: u64,
    pending: HashMap<u64, Pending>,
    completion: Option<CompletionState>,
    hover: Option<HoverState>,
    /// Esc で一覧を閉じた名前 (ビューと名前の頭)。この名前の続きでは自動で求めない
    dismissed: Option<(ViewId, usize)>,
    /// 候補の単語がなかった名前 (ビュー、名前の頭、打った文字)。続けて打っても集め直さない
    exhausted: Option<(ViewId, usize, String)>,
    /// 整形とコードアクション (v0.6.14)
    pub(crate) code: crate::lspcode::CodeState,
    /// 引数の案内 (v0.6.14)
    pub(crate) signature: crate::signature::SignatureState,
    /// シンボル (v0.6.14)
    pub(crate) symbols: crate::symbols::SymbolState,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// 絞り込み (大文字と小文字を区別しない、飛ばし飛ばしの一致)。打った文字そのもの、頭からの一致、
/// ほかの一致の順に並べる。先頭の `own` 個は利用者の定型文で、打った文字そのもののときだけ前に出す。
fn filter_items(items: &[CompletionItem], own: usize, prefix: &str) -> Vec<usize> {
    let p = PrefixMatcher::new(prefix);
    let mut same = Vec::new();
    let mut head = Vec::new();
    let mut rest = Vec::new();
    for (i, it) in items
        .iter()
        .enumerate()
        .skip(own)
        .chain(items.iter().enumerate().take(own))
    {
        let key = if it.filter.is_empty() {
            &it.label
        } else {
            &it.filter
        };
        match p.rank(key) {
            Some(_) if key == prefix && i < own => same.insert(0, i),
            Some(_) if key == prefix => same.push(i),
            Some(true) => head.push(i),
            Some(false) => rest.push(i),
            None => {}
        }
    }
    same.extend(head);
    same.extend(rest);
    same
}

/// 補完の候補を、打った文字で絞り込む (大文字と小文字を区別しない)。
#[derive(Debug, Clone)]
pub struct PrefixMatcher(Vec<char>);

impl PrefixMatcher {
    /// 打った文字から作る。
    pub fn new(prefix: &str) -> Self {
        Self(prefix.chars().flat_map(char::to_lowercase).collect())
    }

    /// 合わなければ `None`、頭から合えば `true`、飛ばし飛ばしに合えば `false`。
    pub fn rank(&self, key: &str) -> Option<bool> {
        let mut k = key.chars().flat_map(char::to_lowercase);
        let mut head = true;
        for c in &self.0 {
            loop {
                if k.next()? == *c {
                    break;
                }
                head = false;
            }
        }
        Some(head)
    }
}

/// 候補の範囲を変更セットで写す。
fn map_items(items: &mut [CompletionItem], cs: &ChangeSet) {
    let map = |r: &mut std::ops::Range<usize>| {
        let s = cs.map_pos(r.start, Assoc::Before);
        *r = s..cs.map_pos(r.end, Assoc::After).max(s);
    };
    for it in items {
        map(&mut it.range);
        for (r, _) in &mut it.extra {
            map(r);
        }
    }
}

/// ホバーの文を行にする (Markdown は文字のまま。コードの囲みの印の行は出さない)。
fn hover_lines(s: &str) -> Vec<PopupLine> {
    let mut out = Vec::new();
    let mut code = false;
    for l in s.lines() {
        if l.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        out.push(PopupLine {
            text: sanitize(&l.replace('\t', "    ")),
            code,
        });
    }
    while out.last().is_some_and(|l| l.text.trim().is_empty()) {
        out.pop();
    }
    while out.first().is_some_and(|l| l.text.trim().is_empty()) {
        out.remove(0);
    }
    out
}

impl Core {
    /// 問い合わせを送れる文書 (前のビューが表示している、言語サーバーが動いている)。
    pub(crate) fn lsp_target(&self) -> Option<(DocId, ViewId, u64, usize)> {
        let v = self.cur_view();
        if v.source.is_some() {
            return None;
        }
        let d = self.docs.get(&v.doc)?;
        let l = d.lsp.as_ref()?;
        (l.state == LspServerState::Running).then_some((
            d.id,
            v.id,
            d.version,
            v.selection.primary().head,
        ))
    }

    /// 問い合わせを送れないわけを知らせる。
    pub(crate) fn lsp_not_ready(&mut self) {
        self.lsp_why_not();
    }

    fn lsp_ask(&mut self, kind: Kind) -> Option<u64> {
        self.lsp_ask_with(kind, None)
    }

    fn lsp_ask_with(&mut self, kind: Kind, trigger: Option<char>) -> Option<u64> {
        let Some((doc, view, version, pos)) = self.lsp_target() else {
            self.lsp_not_ready();
            return None;
        };
        let query = match &kind {
            Kind::Completion => LspQuery::Completion { trigger },
            Kind::Hover => LspQuery::Hover,
            Kind::Definition => LspQuery::Definition,
            Kind::Implementation => LspQuery::Implementation,
            Kind::TypeDefinition => LspQuery::TypeDefinition,
            Kind::References => LspQuery::References,
            Kind::Rename(n) => LspQuery::Rename(n.clone()),
            // ほかは `lsp_send` を使う
            _ => return None,
        };
        let p = Pending {
            doc,
            view,
            version,
            pos,
            kind,
        };
        Some(self.lsp_send(p, query))
    }

    /// 問い合わせを送り、答えを待つ。返すのは番号。
    pub(crate) fn lsp_send(&mut self, p: Pending, query: LspQuery) -> u64 {
        self.q.next += 1;
        let id = self.q.next;
        self.emit(ServiceEffect::Lsp(LspRequest::Query {
            id,
            doc: p.doc,
            version: p.version,
            pos: p.pos,
            kind: query,
        }));
        self.q.pending.insert(id, p);
        id
    }

    /// 答えを待っている問い合わせ。
    pub(crate) fn lsp_pending(&self, id: u64) -> Option<&Pending> {
        self.q.pending.get(&id)
    }

    pub(crate) fn lsp_cancel(&mut self, id: u64) {
        if self.q.pending.remove(&id).is_some() {
            self.emit(ServiceEffect::Lsp(LspRequest::Cancel(id)));
        }
    }

    // ---- 補完 ----

    /// 補完を求める (Ctrl+Space、区切りの文字、名前の途中の入力)。
    fn lsp_complete(&mut self, trigger: Option<char>, manual: bool) {
        if let Some(p) = self.q.completion.as_ref().and_then(|c| c.pending) {
            self.lsp_cancel(p);
        }
        self.q.dismissed = None;
        if self.local_completion() {
            self.words_complete(manual);
            return;
        }
        let Some((doc, view, _, pos)) = self.lsp_target() else {
            if manual {
                self.lsp_not_ready();
            }
            return;
        };
        let Some(id) = self.lsp_ask_with(Kind::Completion, trigger) else {
            return;
        };
        let start = crate::words::name_start(&self.docs[&doc].text, pos);
        let keep = self
            .q
            .completion
            .as_ref()
            .is_some_and(|c| c.view == view && c.start == start && !c.local);
        if keep {
            let c = self.q.completion.as_mut().expect("ある");
            c.pending = Some(id);
            c.manual |= manual;
            c.since.clear();
        } else {
            self.q.completion = Some(CompletionState {
                doc,
                view,
                start,
                local: false,
                moved: false,
                own: 0,
                items: Vec::new(),
                shown: Vec::new(),
                selected: 0,
                first: 0,
                incomplete: false,
                pending: Some(id),
                manual,
                prefix: String::new(),
                since: Vec::new(),
            });
        }
    }

    /// 文字を入れた後 (区切りの文字か、名前の途中なら補完を求める)。待たずに求め、答えを待つ間に
    /// 続けて打っても取り消さない (ADR-0093)。
    pub(crate) fn lsp_typed(&mut self, c: char) {
        if self.local_completion() {
            self.words_typed(c);
            return;
        }
        let Some((doc, view, _, pos)) = self.lsp_target() else {
            return;
        };
        let d = &self.docs[&doc];
        let trigger = d.lsp.as_ref().is_some_and(|l| l.triggers.contains(&c));
        if self.cur_view().selection.ranges().len() > 1 {
            return;
        }
        if trigger {
            self.lsp_close_completion();
            self.lsp_complete(Some(c), false);
            return;
        }
        if !is_word(c) {
            self.lsp_close_completion();
            return;
        }
        match &self.q.completion {
            Some(cs) if cs.view == view => {
                // 答えを待っているなら、届いた答えを今の本文に写して使う。一覧が途中なら尋ね直す。
                // そうでなければ手元で絞り込む
                if cs.pending.is_none() && cs.incomplete {
                    self.lsp_complete(None, false);
                }
            }
            _ => {
                let start = crate::words::name_start(&d.text, pos);
                if start + c.len_utf8() == pos {
                    // 新しい名前の頭
                    self.q.dismissed = None;
                }
                if self.settings.lsp_auto_completion && self.q.dismissed != Some((view, start)) {
                    self.lsp_complete(None, false);
                }
            }
        }
    }

    pub(crate) fn lsp_close_completion(&mut self) {
        if let Some(c) = self.q.completion.take() {
            if let Some(p) = c.pending {
                self.lsp_cancel(p);
            }
            self.redraw = true;
        }
    }

    fn completion_answer(
        &mut self,
        id: u64,
        p: &Pending,
        items: Vec<CompletionItem>,
        incomplete: bool,
    ) {
        let Some(c) = self.q.completion.as_mut() else {
            return;
        };
        if c.pending != Some(id) {
            return;
        }
        c.pending = None;
        // 答えを待つ間に選んだ候補は、新しい一覧でも選んだままにする
        let chosen = (c.selected > 0)
            .then(|| c.shown.get(c.selected).map(|i| c.items[*i].clone()))
            .flatten();
        c.items = items;
        for cs in std::mem::take(&mut c.since) {
            map_items(&mut c.items, &cs);
        }
        // 利用者の定型文も同じ一覧に出す (名前の途中か、Ctrl+Space のとき)
        let (doc, start, manual) = (c.doc, c.start, c.manual);
        let head = self.views.get(&p.view).map(|v| v.selection.primary().head);
        if let Some(head) = head.filter(|h| *h > start || (manual && *h == start)) {
            let mut own = self.snippet_items(doc, start, head);
            let c = self.q.completion.as_mut().expect("ある");
            c.own = own.len();
            own.append(&mut c.items);
            c.items = own;
        }
        let Some(c) = self.q.completion.as_mut() else {
            return;
        };
        c.incomplete = incomplete;
        c.prefix = "\u{0}".into();
        let manual = c.manual;
        self.lsp_refilter();
        let changed = self.docs.get(&p.doc).map(|d| d.version) != Some(p.version);
        let head = self.views.get(&p.view).map(|v| v.selection.primary().head);
        let Some(c) = self.q.completion.as_mut() else {
            return;
        };
        self.redraw = true;
        if changed && (incomplete || c.shown.is_empty() || head < Some(p.pos)) {
            // 尋ねた後に打った文字では候補が変わりうる。今の一覧を出したまま尋ね直す
            self.lsp_complete(None, false);
        } else if c.shown.is_empty() {
            self.q.completion = None;
            if manual {
                self.info("notice-lsp-no-completion");
            }
            return;
        }
        if let Some(x) = chosen
            && let Some(to) = self.q.completion.as_ref().and_then(|c| {
                c.shown
                    .iter()
                    .position(|i| c.items[*i].label == x.label && c.items[*i].detail == x.detail)
            })
        {
            self.lsp_completion_select(to);
        }
    }

    /// 言語サーバーが、本文が変わったなどのわけで答えなかった。まだ同じ名前の途中で、尋ねた後に
    /// 本文が変わっていれば尋ね直す。
    fn completion_dropped(&mut self, id: u64, p: &Pending) {
        let Some(c) = self.q.completion.as_mut().filter(|c| c.pending == Some(id)) else {
            return;
        };
        c.pending = None;
        if self.docs.get(&p.doc).map(|d| d.version) != Some(p.version) {
            self.lsp_complete(None, false);
        } else if c.shown.is_empty() {
            self.q.completion = None;
        }
    }

    /// 今の名前の頭からカーソルまでで絞り込む。
    fn lsp_refilter(&mut self) {
        let Some(c) = self.q.completion.as_ref() else {
            return;
        };
        let Some(d) = self.docs.get(&c.doc) else {
            self.q.completion = None;
            return;
        };
        let head = self
            .views
            .get(&c.view)
            .map_or(0, |v| v.selection.primary().head);
        let prefix = d.text.slice_to_string(c.start..head.max(c.start));
        if prefix == c.prefix {
            return;
        }
        let mut shown = filter_items(&c.items, c.own, &prefix);
        if c.local {
            // 打ち終わった単語そのものは、入れても変わらない
            shown.retain(|i| c.items[*i].snippet || c.items[*i].insert != prefix);
        }
        let c = self.q.completion.as_mut().expect("ある");
        c.shown = shown;
        c.prefix = prefix;
        c.selected = 0;
        c.first = 0;
        self.redraw = true;
    }

    /// 候補を選ぶ (↑↓)。
    fn lsp_completion_move(&mut self, down: bool) {
        let Some(c) = self.q.completion.as_mut() else {
            return;
        };
        let n = c.shown.len();
        if n == 0 {
            return;
        }
        let to = if down {
            (c.selected + 1) % n
        } else {
            (c.selected + n - 1) % n
        };
        c.moved = true;
        self.lsp_completion_select(to);
    }

    /// 1画面分送る (端で止まる。05 §3.6)。
    fn lsp_completion_page(&mut self, down: bool) {
        let Some(c) = self.q.completion.as_mut() else {
            return;
        };
        c.moved = true;
        let last = c.shown.len().saturating_sub(1);
        let to = if down {
            (c.selected + COMPLETION_ROWS).min(last)
        } else {
            c.selected.saturating_sub(COMPLETION_ROWS)
        };
        self.lsp_completion_select(to);
    }

    fn lsp_completion_select(&mut self, to: usize) {
        let Some(c) = self.q.completion.as_mut() else {
            return;
        };
        c.selected = to;
        if c.selected < c.first {
            c.first = c.selected;
        } else if c.selected >= c.first + COMPLETION_ROWS {
            c.first = c.selected + 1 - COMPLETION_ROWS;
        }
        self.redraw = true;
    }

    /// Enter を改行として扱うか: 選んでいる候補を入れても本文が変わらない (打った文字と同じ) とき。
    /// 単語の一覧が自動で出たときは、↑↓ で選ぶまで (ADR-0097)。
    pub(crate) fn lsp_completion_is_typed(&self) -> bool {
        let Some(c) = &self.q.completion else {
            return false;
        };
        let (Some(v), Some(d)) = (self.views.get(&c.view), self.docs.get(&c.doc)) else {
            return false;
        };
        if c.local && !c.manual && !c.moved {
            return true;
        }
        let head = v.selection.primary().head;
        c.shown.get(c.selected).is_some_and(|i| {
            let it = &c.items[*i];
            if it.snippet {
                let at = it.range.start.min(head);
                let e = self.snippet_expand(c.doc, at, &it.insert, true, !it.as_is, "");
                return it.extra.is_empty()
                    && it.range.end <= head
                    && d.text.slice_to_string(at..head) == e.text;
            }
            it.extra.is_empty()
                && it.range.end <= head
                && it.range.start <= head
                && d.text.slice_to_string(it.range.start..head) == it.insert
        })
    }

    /// 選んだ候補を入れる (Enter、Tab)。ほかの所の編集も同じトランザクションで当てる。
    fn lsp_completion_accept(&mut self, env: &Env<'_>) {
        let Some(c) = self.q.completion.take() else {
            return;
        };
        if let Some(p) = c.pending {
            self.lsp_cancel(p);
        }
        let Some(item) = c.shown.get(c.selected).and_then(|i| c.items.get(*i)) else {
            return;
        };
        if self.cur_view().id != c.view || !self.cur_doc().is_editable() {
            return;
        }
        let head = self.cur_view().selection.primary().head;
        let range = item.range.start.min(head)..item.range.end.max(head);
        self.snippet_put(
            Insert {
                source: &item.insert,
                marks: item.snippet,
                adjust: !item.as_is,
                selected: "",
                range,
                extra: item.extra.clone(),
                origin: Origin::Lsp,
            },
            env,
        );
    }

    // ---- 言語サーバーのない文書 (04 §11.3.2) ----

    /// 文書の単語と定型文を候補にするか。
    fn local_completion(&self) -> bool {
        let v = self.cur_view();
        let Some(d) = self.docs.get(&v.doc).filter(|_| v.source.is_none()) else {
            return false;
        };
        let served =
            |l: &crate::lsp::DocLsp| matches!(l.state, LspServerState::Running) && !l.no_completion;
        d.is_editable() && !d.lsp.as_deref().is_some_and(served)
    }

    /// 文字を入れた後。
    fn words_typed(&mut self, c: char) {
        if !crate::words::is_part(c) {
            self.lsp_close_completion();
            return;
        }
        let v = self.cur_view();
        if v.selection.ranges().len() > 1 {
            return;
        }
        let (view, pos) = (v.id, v.selection.primary().head);
        let d = &self.docs[&v.doc];
        // 日本語の文と、言語のない文書では、打っている間は出さない
        let auto =
            self.settings.lsp_auto_completion && d.language.is_some_and(|l| l.id != "markdown");
        let start = crate::words::start_of(&d.text, pos);
        let typed = d.text.slice_to_string(start..pos);
        match &self.q.completion {
            Some(cs) if cs.view == view => {
                if cs.incomplete {
                    let manual = cs.manual;
                    self.words_complete(manual);
                }
            }
            _ => {
                if start + c.len_utf8() == pos {
                    // 新しい名前の頭
                    self.q.dismissed = None;
                }
                let known = |x: &(ViewId, usize, String)| {
                    (x.0, x.1) == (view, start) && typed.starts_with(&x.2)
                };
                if auto
                    && typed.chars().nth(1).is_some()
                    && !typed.starts_with(char::is_numeric)
                    && self.q.dismissed != Some((view, start))
                    && !self.q.exhausted.as_ref().is_some_and(known)
                {
                    self.words_complete(false);
                }
            }
        }
    }

    /// 候補を集めて一覧を出す。
    fn words_complete(&mut self, manual: bool) {
        let v = self.cur_view();
        if v.selection.ranges().len() > 1 || !v.selection.primary().is_empty() {
            return;
        }
        let (doc, view, pos) = (v.doc, v.id, v.selection.primary().head);
        let start = crate::words::start_of(&self.docs[&doc].text, pos);
        let mut items = self.snippet_items(doc, start, pos);
        let own = items.len();
        let mut incomplete = false;
        if self.settings.completion_words {
            let (words, capped) = self.word_items(doc, start, pos);
            items.extend(words);
            incomplete = capped;
        }
        self.q.completion = Some(CompletionState {
            doc,
            view,
            start,
            local: true,
            moved: false,
            own,
            items,
            shown: Vec::new(),
            selected: 0,
            first: 0,
            incomplete,
            pending: None,
            manual,
            prefix: "\u{0}".into(),
            since: Vec::new(),
        });
        self.lsp_refilter();
        self.redraw = true;
        let empty = |c: &CompletionState| c.shown.is_empty();
        if self.q.completion.as_ref().is_some_and(empty) {
            self.words_none();
            if manual && self.settings.completion_words && !self.lsp_would_help(doc) {
                self.info("notice-lsp-no-completion");
            } else if manual {
                self.lsp_not_ready();
            }
        }
    }

    /// 合う単語がなくなった一覧を閉じる。続けて打っても増えないので、集め直さない。
    fn words_none(&mut self) {
        if let Some(c) = self.q.completion.take().filter(|c| !c.incomplete) {
            self.q.exhausted = Some((c.view, c.start, c.prefix));
        }
    }

    // ---- ホバー ----

    fn hover_answer(&mut self, p: &Pending, text: Option<String>) {
        let head = self.views.get(&p.view).map(|v| v.selection.primary().head);
        let cur = self.docs.get(&p.doc).map(|d| d.version);
        if head != Some(p.pos) || cur != Some(p.version) || self.active_view() != p.view {
            return;
        }
        let lines = text.as_deref().map(hover_lines).unwrap_or_default();
        if lines.is_empty() {
            self.info("notice-lsp-no-hover");
            return;
        }
        self.q.hover = Some(HoverState {
            view: p.view,
            version: p.version,
            pos: p.pos,
            lines,
            first: 0,
        });
        self.redraw = true;
    }

    fn hover_scroll(&mut self, down: bool) {
        let Some(h) = self.q.hover.as_mut() else {
            return;
        };
        let max = h.lines.len().saturating_sub(HOVER_ROWS);
        h.first = if down {
            (h.first + HOVER_ROWS).min(max)
        } else {
            h.first.saturating_sub(HOVER_ROWS)
        };
        self.redraw = true;
    }

    /// 浮かぶ要素を閉じる (Esc)。
    fn lsp_popup_close(&mut self) {
        self.q.dismissed = self.q.completion.as_ref().map(|c| (c.view, c.start));
        self.lsp_close_completion();
        if self.q.hover.take().is_some() {
            self.redraw = true;
        }
    }

    /// 毎回の処理の後に、浮かぶ要素がまだ合っているかを確かめる
    /// (ビューを変えた、カーソルが名前の外に出た、ホバーの位置から動いた)。
    pub(crate) fn lsp_check_popups(&mut self) {
        self.signature_check();
        if self.q.completion.is_none() && self.q.hover.is_none() {
            return;
        }
        if self.views.is_empty() || self.panes.is_empty() {
            return;
        }
        let active = self.active_view();
        let in_editor = self.context() == crate::commands::Context::Editor;
        if let Some(h) = &self.q.hover {
            let v = self.views.get(&h.view);
            let ok = in_editor
                && h.view == active
                && v.is_some_and(|v| {
                    v.selection.primary().head == h.pos
                        && self.docs.get(&v.doc).map(|d| d.version) == Some(h.version)
                });
            if !ok {
                self.q.hover = None;
                self.redraw = true;
            }
        }
        if let Some(c) = &self.q.completion {
            let v = self.views.get(&c.view);
            let ok = in_editor
                && c.view == active
                && v.is_some_and(|v| {
                    let sel = v.selection.primary();
                    let d = &self.docs[&v.doc];
                    v.doc == c.doc
                        && v.selection.ranges().len() == 1
                        && sel.is_empty()
                        && sel.head >= c.start
                        && sel.head <= d.text.len_bytes()
                        && d.text
                            .slice_to_string(c.start..sel.head)
                            .chars()
                            .all(is_word)
                });
            if ok {
                self.lsp_refilter();
                let empty = self
                    .q
                    .completion
                    .as_ref()
                    .is_some_and(|c| c.shown.is_empty() && c.pending.is_none());
                if empty && self.q.completion.as_ref().is_some_and(|c| c.local) {
                    self.words_none();
                    self.redraw = true;
                } else if empty {
                    self.lsp_close_completion();
                }
            } else {
                self.lsp_close_completion();
            }
        }
    }

    /// 本文が変わった。補完の候補の範囲を写す。
    pub(crate) fn lsp_query_after_change(&mut self, doc: DocId, cs: &ChangeSet) {
        if let Some(c) = self.q.completion.as_mut()
            && c.doc == doc
        {
            c.start = cs.map_pos(c.start, Assoc::Before);
            map_items(&mut c.items, cs);
            if c.pending.is_some() {
                c.since.push(cs.clone());
            }
        }
    }

    /// 文書を閉じた、言語サーバーにつながらなくなった。
    pub(crate) fn lsp_query_forget(&mut self, doc: DocId) {
        let ids: Vec<u64> = self
            .q
            .pending
            .iter()
            .filter(|(_, p)| p.doc == doc)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.q.pending.remove(&id);
        }
        self.signature_forget(doc);
        if self.q.completion.as_ref().is_some_and(|c| c.doc == doc) {
            self.q.completion = None;
        }
        if let Some(h) = &self.q.hover
            && self.views.get(&h.view).is_none_or(|v| v.doc == doc)
        {
            self.q.hover = None;
        }
    }

    /// 浮かぶ要素の表示モデル。
    pub(crate) fn lsp_popup(&self) -> Option<PopupModel> {
        if let Some(h) = &self.q.hover {
            let end = (h.first + HOVER_ROWS).min(h.lines.len());
            return Some(PopupModel {
                view: h.view,
                kind: PopupKind::Text {
                    lines: h.lines[h.first..end].to_vec(),
                    first: h.first,
                    total: h.lines.len(),
                },
            });
        }
        let c = self.q.completion.as_ref()?;
        if c.shown.is_empty() {
            return None;
        }
        let end = (c.first + COMPLETION_ROWS).min(c.shown.len());
        let items = c.shown[c.first..end]
            .iter()
            .map(|i| {
                let it = &c.items[*i];
                PopupItem {
                    label: sanitize(&it.label),
                    detail: it.detail.as_deref().map(sanitize),
                }
            })
            .collect();
        Some(PopupModel {
            view: c.view,
            kind: PopupKind::List {
                items,
                selected: c.selected,
                first: c.first,
                total: c.shown.len(),
            },
        })
    }

    /// 浮かぶ要素の文脈 (`completion`、`hover`)。
    pub(crate) fn popup_context(&self) -> Option<crate::commands::Context> {
        let active = self.active_view();
        if self.q.hover.as_ref().is_some_and(|h| h.view == active) {
            return Some(crate::commands::Context::Hover);
        }
        self.q
            .completion
            .as_ref()
            .is_some_and(|c| c.view == active && !c.shown.is_empty())
            .then_some(crate::commands::Context::Completion)
    }

    // ---- 定義、参照 ----

    fn locations_answer(&mut self, p: &Pending, list: Vec<LspLocation>, env: &Env<'_>) {
        let cur = self.docs.get(&p.doc).map(|d| d.version);
        if cur != Some(p.version) {
            return;
        }
        // 見つからないときの知らせ、一覧の見出し、1つだけなら移るか
        let (none, title, jump) = match p.kind {
            Kind::Implementation => (
                "notice-lsp-no-implementation",
                "lsp-implementations-title",
                true,
            ),
            Kind::TypeDefinition => (
                "notice-lsp-no-type-definition",
                "lsp-type-definitions-title",
                true,
            ),
            Kind::References => ("notice-lsp-no-references", "lsp-references-title", false),
            _ => ("notice-lsp-no-definition", "lsp-definitions-title", true),
        };
        if list.is_empty() {
            self.info(none);
            return;
        }
        if jump && list.len() == 1 {
            let loc = list.into_iter().next().expect("1つ");
            self.nav_push_at(p.doc, p.pos);
            self.jump_to(loc.path, loc.line, loc.column, env);
            return;
        }
        let count = list.len();
        let mut files: Vec<FileHits> = Vec::new();
        for l in list {
            let hit = Hit {
                line: l.line,
                column: l.column,
                preview: l.preview.trim_start().to_string(),
            };
            match files
                .iter_mut()
                .find(|f| crate::paths::same(&f.path, &l.path))
            {
                Some(f) => f.hits.push(hit),
                None => files.push(FileHits {
                    path: l.path,
                    hits: vec![hit],
                }),
            }
        }
        for f in &mut files {
            f.hits.sort_by_key(|h| (h.line, h.column));
        }
        let root = self.tree_root().map(PathBuf::from).unwrap_or_default();
        let title = Message::new(title)
            .arg("count", count as u64)
            .arg("files", files.len() as u64);
        if jump {
            self.nav_push_at(p.doc, p.pos);
        }
        self.results_tab(crate::project::Results::for_list(root, title, files));
    }

    /// ファイルを開いて行と列へ動かす (読み込み中なら読み終えてから)。
    pub(crate) fn jump_to(&mut self, path: PathBuf, line: usize, column: usize, env: &Env<'_>) {
        self.request_open(path, None, false, env);
        let d = self.main_mut();
        if d.is_loading() {
            d.pending_goto = Some((line, column));
        } else {
            self.goto_line_column(line, column, env);
        }
    }

    // ---- 名前の変更 ----

    /// `lsp.rename` (F2)。新しい名前を尋ねる。
    fn lsp_rename_ask(&mut self) {
        let Some((doc, _, _, pos)) = self.lsp_target() else {
            self.lsp_not_ready();
            return;
        };
        let text = &self.docs[&doc].text;
        let start = crate::words::name_start(text, pos);
        let line_end = text.line_end(text.line_of(pos));
        let after = text.slice_to_string(pos..line_end);
        let n: usize = after
            .chars()
            .take_while(|c| is_word(*c))
            .map(char::len_utf8)
            .sum();
        let word = text.slice_to_string(start..pos + n);
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::LspRename,
            vec![Field::new("input-new-name", word)],
        ));
    }

    /// 新しい名前が決まった。
    pub(crate) fn lsp_rename_accept(&mut self, name: String) {
        if name.trim().is_empty() {
            return;
        }
        self.input = None;
        self.lsp_ask(Kind::Rename(name));
    }

    fn rename_answer(&mut self, name: &str, files: Vec<LspFileEdit>) {
        self.review_edits("lsp-rename-title", name, files, None);
    }

    /// 編集を一覧に出して確かめる (名前の変更、ほかのファイルにもかかるコードアクション)。
    /// `after` は、当てた後に動かすコマンド。
    pub(crate) fn review_edits(
        &mut self,
        title: &str,
        name: &str,
        files: Vec<LspFileEdit>,
        after: Option<crate::lspcode::AfterEdit>,
    ) {
        let count: usize = files.iter().map(|f| f.edits.len()).sum();
        if count == 0 {
            self.info("notice-lsp-rename-nothing");
            return;
        }
        let root = self.tree_root().map(PathBuf::from).unwrap_or_default();
        let title = Message::new(title)
            .arg("name", sanitize(name))
            .arg("count", count as u64)
            .arg("files", files.len() as u64);
        let results =
            crate::project::Results::for_rename(root, title, name.to_string(), files, after);
        self.results_tab(results);
        self.info("notice-lsp-rename-review");
    }

    /// 確認した名前の変更を行う (結果のタブの Ctrl+Enter、Ctrl+D)。開いている文書は本文を変え
    /// (文書ごとに undo 1回)、開いていないファイルは保存の手順で書く (ADR-0065 と同じ)。
    pub(crate) fn apply_lsp_rename(&mut self, files: Vec<LspFileEdit>, env: &Env<'_>) {
        let mut summary = ReplaceSummary::default();
        let mut closed = Vec::new();
        for f in files {
            if f.edits.is_empty() {
                continue;
            }
            let open = self
                .docs
                .values()
                .find(|d| {
                    d.is_normal()
                        && d.path
                            .as_deref()
                            .is_some_and(|p| crate::paths::same(p, &f.path))
                })
                .map(|d| d.id);
            let Some(id) = open else {
                closed.push(ExactEdits {
                    path: f.path,
                    edits: f
                        .edits
                        .into_iter()
                        .map(|e| (e.range, e.old, e.text))
                        .collect(),
                });
                continue;
            };
            if !self.docs[&id].is_editable() {
                summary.skipped.push((f.path, ReplaceSkip::ReadOnly));
                continue;
            }
            let text = self.docs[&id].text.clone();
            let eol = self.docs[&id].eol;
            let n = f.edits.len();
            let new: Vec<String> = f.edits.iter().map(|e| with_eol(&e.text, eol)).collect();
            let Some(cs) = crate::edits::checked_change(
                &text,
                Origin::Lsp,
                f.edits
                    .iter()
                    .zip(&new)
                    .map(|(e, s)| (e.range.clone(), e.old.as_str(), s.as_str())),
            ) else {
                summary.skipped.push((f.path, ReplaceSkip::Changed));
                continue;
            };
            let old = self.target.replace(id);
            let sel = self.main_selection().map(&cs);
            self.main_mut().history.seal();
            self.apply_change(cs, sel, crate::history::GroupKind::Other, env);
            self.main_mut().history.seal();
            self.target = old;
            summary.files += 1;
            summary.replaced += n;
        }
        if closed.is_empty() {
            self.lsp_renamed(summary, ReplaceSummary::default());
            return;
        }
        let Some(doc) = self.project.doc.filter(|d| self.docs.contains_key(d)) else {
            return;
        };
        let req = ProjectReplace {
            files: Vec::new(),
            query: Default::default(),
            replacement: String::new(),
            cache_bytes: self.settings.cache_regex_bytes as usize,
            default_eol: self.settings.eol_default,
            history: self
                .settings
                .history_enabled
                .then_some(crate::jobs::HistoryLimits {
                    max_versions: self.settings.history_max_versions,
                    max_total: self.settings.history_max_total,
                }),
            exact: closed,
        };
        self.start_job(
            doc,
            JobKind::ReplaceInFiles(Box::new(req)),
            crate::core::JobPurpose::LspRename(Box::new(summary)),
        );
        self.redraw = true;
    }

    /// 名前の変更が終わった。
    pub(crate) fn lsp_renamed(&mut self, open: ReplaceSummary, closed: ReplaceSummary) {
        let files = open.files + closed.files;
        let replaced = open.replaced + closed.replaced;
        let skipped: Vec<_> = open.skipped.into_iter().chain(closed.skipped).collect();
        self.notify(evo_ui::Notice::info(
            Message::new("notice-lsp-renamed")
                .arg("replaced", replaced as u64)
                .arg("files", files as u64),
        ));
        self.notify_skipped(&skipped);
        if let Some(a) = self.q.code.after.take() {
            self.execute_after(a);
        }
    }

    // ---- 答えとコマンド ----

    /// 係からの答え。
    pub(crate) fn lsp_answer(&mut self, id: u64, answer: LspAnswer, env: &Env<'_>) {
        let Some(p) = self.q.pending.remove(&id) else {
            return;
        };
        match answer {
            LspAnswer::Completion { items, incomplete } => {
                self.completion_answer(id, &p, items, incomplete);
            }
            LspAnswer::Hover(text) => self.hover_answer(&p, text),
            LspAnswer::Locations(list) => self.locations_answer(&p, list, env),
            LspAnswer::Rename(files) => {
                if let Kind::Rename(name) = &p.kind {
                    let name = name.clone();
                    self.rename_answer(&name, files);
                }
            }
            LspAnswer::Format(edits) => self.format_answer(id, &p, edits, env),
            LspAnswer::CodeActions(list) => self.actions_answer(&p, list),
            LspAnswer::Action { files, command } => self.action_answer(&p, files, command, env),
            LspAnswer::Executed => {}
            LspAnswer::Signature { list, index } => self.signature_answer(id, list, index),
            LspAnswer::DocumentSymbols(list) => self.symbols_answer(&p, list),
            LspAnswer::WorkspaceSymbols(list) => self.workspace_symbols_answer(id, list),
            // 保存を待たせている整形、自動で求めた引数の案内、構文の木で代われるシンボル
            LspAnswer::Unsupported | LspAnswer::Dropped | LspAnswer::Failed(_)
                if self.format_save_failed(id, &answer, env)
                    || self.signature_failed(id, &answer)
                    || self.symbols_failed(id, &p, &answer) => {}
            LspAnswer::Dropped => self.completion_dropped(id, &p),
            LspAnswer::Unsupported => {
                if p.kind == Kind::Completion {
                    // 言語サーバーが動いているのに補完がなければ、文書の単語を使う
                    if let Some(l) = self.docs.get_mut(&p.doc).and_then(|d| d.lsp.as_mut())
                        && l.state == LspServerState::Running
                    {
                        l.no_completion = true;
                    }
                    let manual = self.q.completion.take().is_some_and(|c| c.manual);
                    if manual && self.active_view() == p.view && self.local_completion() {
                        self.words_complete(true);
                    }
                } else {
                    self.info("notice-lsp-unsupported");
                }
            }
            LspAnswer::Failed(reason) => {
                if p.kind == Kind::Completion {
                    let manual = self.q.completion.take().is_some_and(|c| c.manual);
                    if !manual {
                        // 自動で求めた分は、打つたびに知らせない (わけは係がログに書く)
                        return;
                    }
                }
                self.notify(evo_ui::Notice::warning(
                    Message::new("notice-lsp-query-failed").arg("reason", sanitize(&reason)),
                ));
            }
        }
    }

    /// 問い合わせのコマンド (`lsp.complete` など)。扱ったら `true`。
    pub(crate) fn lsp_query_command(&mut self, id: &str, env: &Env<'_>) -> bool {
        match id {
            "lsp.complete" => self.lsp_complete(None, true),
            "lsp.hover" => {
                self.q.hover = None;
                if let Some(id) = self
                    .q
                    .pending
                    .iter()
                    .find(|(_, p)| p.kind == Kind::Hover)
                    .map(|(id, _)| *id)
                {
                    self.lsp_cancel(id);
                }
                self.lsp_ask(Kind::Hover);
            }
            "lsp.goto_definition" => {
                if !self.name_search(true) {
                    self.lsp_ask(Kind::Definition);
                }
            }
            "lsp.goto_implementation" => {
                self.lsp_ask(Kind::Implementation);
            }
            "lsp.goto_type_definition" => {
                self.lsp_ask(Kind::TypeDefinition);
            }
            "lsp.references" => {
                if !self.name_search(false) {
                    self.lsp_ask(Kind::References);
                }
            }
            "lsp.rename" => self.lsp_rename_ask(),
            "lsp.format" => self.cmd_format(false),
            "lsp.format_selection" => self.cmd_format(true),
            "lsp.code_action" => self.cmd_code_action(false),
            "lsp.organize_imports" => self.cmd_code_action(true),
            "lsp.signature_help" => self.cmd_signature_help(),
            "lsp.document_symbols" => self.cmd_document_symbols(),
            "lsp.workspace_symbols" => self.cmd_workspace_symbols(),
            "lsp.completion_next" => self.lsp_completion_move(true),
            "lsp.completion_previous" => self.lsp_completion_move(false),
            "lsp.completion_page_down" => self.lsp_completion_page(true),
            "lsp.completion_page_up" => self.lsp_completion_page(false),
            "lsp.completion_accept" => self.lsp_completion_accept(env),
            "lsp.popup_close" => self.lsp_popup_close(),
            "lsp.hover_page_down" => self.hover_scroll(true),
            "lsp.hover_page_up" => self.hover_scroll(false),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str) -> CompletionItem {
        CompletionItem {
            label: label.into(),
            insert: label.into(),
            ..Default::default()
        }
    }

    #[test]
    fn filters_by_prefix_then_subsequence() {
        let items = [item("format"), item("from_str"), item("foo"), item("Bar")];
        assert_eq!(filter_items(&items, 0, "fo"), vec![0, 2, 1]);
        assert_eq!(filter_items(&items, 0, "fs"), vec![1]);
        assert_eq!(filter_items(&items, 0, "b"), vec![3]);
        assert_eq!(filter_items(&items, 0, ""), vec![0, 1, 2, 3]);
        // 頭からの一致を先に
        let items = [item("x_ab"), item("ab")];
        assert_eq!(filter_items(&items, 0, "ab"), vec![1, 0]);
        // 利用者の定型文 (先頭の1つ) は、同じ名前なら一番上、そうでなければ同じ合い方の後ろ
        let items = [item("for"), item("format"), item("for")];
        assert_eq!(filter_items(&items, 1, "for"), vec![0, 2, 1]);
        assert_eq!(filter_items(&items, 1, "fo"), vec![1, 2, 0]);
    }

    #[test]
    fn hover_text_marks_code_blocks() {
        let l = hover_lines("\n```rust\nfn a()\n```\n\nText\n\n");
        assert_eq!(l.len(), 3);
        assert!(l[0].code);
        assert_eq!(l[0].text, "fn a()");
        assert!(!l[2].code);
        assert_eq!(l[2].text, "Text");
    }

    #[test]
    fn word_start_stops_at_non_word() {
        let t = evo_text::Text::from_str("a.bcd é_x");
        assert_eq!(crate::words::name_start(&t, 5), 2);
        assert_eq!(crate::words::name_start(&t, 2), 2);
        assert_eq!(crate::words::name_start(&t, t.len_bytes()), 6);
    }
}

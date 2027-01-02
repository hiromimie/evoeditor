//! 検索と置換の操作 (04 §7)。

use std::time::Duration;

use evo_text::{Assoc, ChangeSet, Range, Selection, WordClass};
use evo_ui::{InputKind, Message, Value};

use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::history::GroupKind;
use crate::jobs::{DocId, JobKind, ReplaceAllError};
use crate::search::{MATCH_CAP, Matches};
use crate::ui::{Field, InputPurpose, InputState};

/// 覚えておく語の数 (04 §7)。
const RECALL_MAX: usize = 50;

/// 置換の対象の範囲 (04 §7)。置換の欄を開いたときの選択から作る。
#[derive(Debug, Clone)]
pub(crate) struct Scope {
    doc: DocId,
    range: std::ops::Range<usize>,
    /// 範囲の中だけを対象にしている
    on: bool,
}

/// 語を履歴の先頭に入れる。同じ語は1つにまとめる。
pub(crate) fn remember(list: &mut Vec<String>, s: &str) {
    if s.is_empty() {
        return;
    }
    list.retain(|x| x != s);
    list.insert(0, s.to_owned());
    list.truncate(RECALL_MAX);
}

/// 位置の右、なければ左の単語。空白と記号は単語としない。
fn word_near(text: &evo_text::Text, pos: usize) -> Option<Range> {
    let is_word = |c: Option<char>| {
        c.is_some_and(|c| {
            !matches!(
                evo_text::word_class(c),
                WordClass::Space | WordClass::Eol | WordClass::Punct
            )
        })
    };
    let near = is_word(text.char_at(pos)) || is_word(text.char_before(pos));
    let at = if is_word(text.char_at(pos)) {
        pos
    } else {
        pos.saturating_sub(text.char_before(pos).map_or(0, char::len_utf8))
    };
    let r = near.then(|| crate::mouse::run_at(text, at))?;
    (r.end() - r.start() < 1000).then_some(r)
}

/// 入力しながらの検索で、その場で探す長さ (バイト)。
const SYNC_SEARCH: usize = 4 << 20;

/// 編集の後に一致を数え直すまでの間。
const RECOUNT_DELAY: Duration = Duration::from_millis(300);

impl Core {
    /// 検索か置換の欄を開いているか。
    pub(crate) fn finding(&self) -> bool {
        (self.input.as_ref())
            .is_some_and(|i| matches!(i.purpose, InputPurpose::Find | InputPurpose::Replace))
    }

    pub(crate) fn open_find(&mut self, replace: bool, args: &Value, env: &Env<'_>) {
        if let Some(q) = args.get("query").and_then(Value::as_str) {
            self.search.query.pattern = q.to_string();
        }
        for (key, slot) in [
            ("case", &mut self.search.query.case_sensitive),
            ("word", &mut self.search.query.whole_word),
            ("regex", &mut self.search.query.regex),
            ("width", &mut self.search.query.width_insensitive),
        ] {
            if let Some(b) = args.get(key).and_then(Value::as_bool) {
                *slot = b;
            }
        }
        if let Some(r) = args.get("replacement").and_then(Value::as_str) {
            self.search.replacement = r.to_string();
        }
        let sel = self.cur_view().selection.primary();
        let mut origin = sel.start();
        // 検索と置換を切り替えるだけなら、打った語と、探し始めた所を変えない (05 §2.22)
        let switching = self.finding();
        if switching {
            origin = self.cur_view().search_origin.unwrap_or(origin);
        } else if args.get("query").is_none()
            && let Some(r) = self.search_seed()
        {
            self.search.query.pattern = self.cur_doc().text.slice_to_string(r.as_std());
            origin = r.start();
        }
        // 選択があれば、その中だけを置換できる。2行以上なら初めから入れる (04 §7)
        self.search.scope =
            (replace && !sel.is_empty() && self.cur_view().source.is_none()).then(|| {
                let doc = self.cur_doc();
                Scope {
                    doc: doc.id,
                    range: sel.as_std(),
                    on: doc.text.line_of(sel.start()) != doc.text.line_of(sel.end()),
                }
            });
        let mut fields = vec![Field::new("input-find", self.search.query.pattern.clone())];
        let (kind, purpose) = if replace {
            fields.push(Field::new(
                "input-replace-with",
                self.search.replacement.clone(),
            ));
            (InputKind::Replace, InputPurpose::Replace)
        } else {
            (InputKind::Find, InputPurpose::Find)
        };
        let mut input = InputState::new(kind, purpose, fields);
        // 探す語をもう打ってあるなら、次に打つのは置換後の文字
        if replace && switching && !self.search.query.pattern.is_empty() {
            input.active = 1;
        }
        self.open_input(input);
        let v = self.cur_view_mut();
        v.search_origin = Some(origin);
        v.search_highlight = true;
        self.incremental_search(env);
    }

    /// 検索の欄に初めに入れる所: 1行の中の選択か、カーソルの所の単語 (04 §7)。
    pub(crate) fn search_seed(&self) -> Option<Range> {
        let sel = self.cur_view().selection.primary();
        let text = &self.cur_doc().text;
        if sel.is_empty() {
            return word_near(text, sel.head.min(text.len_bytes()));
        }
        (text.line_of(sel.start()) == text.line_of(sel.end()) && sel.end() - sel.start() < 1000)
            .then_some(sel)
    }

    /// 入力欄の語を履歴に入れる。
    pub(crate) fn remember_search(&mut self) {
        remember(&mut self.search.finds, &self.search.query.pattern);
    }

    pub(crate) fn remember_replacement(&mut self) {
        remember(&mut self.search.replaces, &self.search.replacement);
    }

    /// 欄で ↑↓ を押したとき、前に使った語を入れる。履歴のない欄なら false。
    pub(crate) fn recall_search(&mut self, older: bool, env: &Env<'_>) -> bool {
        let Some(input) = self.input.as_mut() else {
            return false;
        };
        let list = match (&input.purpose, input.active) {
            (
                InputPurpose::Find
                | InputPurpose::Replace
                | InputPurpose::ProjectFind
                | InputPurpose::ExtractLines,
                0,
            ) => &self.search.finds,
            (InputPurpose::FilterCommand | InputPurpose::TaskCommand, 0) => &self.tasks.commands,
            (InputPurpose::Replace, 1) | (InputPurpose::ProjectReplace, 0) => &self.search.replaces,
            _ => return false,
        };
        let field = &mut input.fields[input.active];
        let text = if older {
            let (from, draft) = match input.recall.take() {
                Some((i, d)) => (i + 1, d),
                None => (0, field.text.clone()),
            };
            // 今の欄と同じ語は飛ばす
            let next = (from..list.len()).find(|i| list[*i] != field.text);
            let Some(i) = next else {
                if from > 0 {
                    input.recall = Some((from - 1, draft));
                }
                return true;
            };
            input.recall = Some((i, draft));
            list[i].clone()
        } else {
            match input.recall.take() {
                None => return true,
                Some((0, draft)) => draft,
                Some((i, draft)) => {
                    let s = list[i - 1].clone();
                    if i == 1 && s == draft {
                        draft
                    } else {
                        input.recall = Some((i - 1, draft));
                        s
                    }
                }
            }
        };
        field.set(text);
        let keep = input.recall.take();
        self.input_changed(env);
        if let Some(i) = self.input.as_mut() {
            i.recall = keep;
        }
        true
    }

    /// 置換の対象の範囲 (入れているときだけ)。
    fn active_scope(&self) -> Option<&Scope> {
        self.search.scope.as_ref().filter(|s| {
            s.on && self
                .input
                .as_ref()
                .is_some_and(|i| i.purpose == InputPurpose::Replace)
        })
    }

    /// 範囲の中だけを対象にしているか。
    pub(crate) fn search_scope_on(&self) -> bool {
        self.active_scope().is_some()
    }

    /// ビューに示す、置換の対象の範囲。
    pub(crate) fn search_scope_in(
        &self,
        view: &crate::document::View,
    ) -> Option<std::ops::Range<usize>> {
        self.active_scope()
            .filter(|s| s.doc == view.doc && view.source.is_none())
            .map(|s| s.range.clone())
    }

    /// 文書の中で探す範囲。
    fn search_bounds(&self, doc: DocId) -> std::ops::Range<usize> {
        let len = self.docs[&doc].text.len_bytes();
        match self.active_scope().filter(|s| s.doc == doc) {
            Some(s) => s.range.start.min(len)..s.range.end.min(len),
            None => 0..len,
        }
    }

    /// `search.toggle_in_selection`。
    pub(crate) fn toggle_search_scope(&mut self, env: &Env<'_>) {
        let open = self
            .input
            .as_ref()
            .is_some_and(|i| i.purpose == InputPurpose::Replace);
        if !open {
            // 欄の外から使ったら、選択の中を対象にして欄を開く
            if self.cur_view().selection.primary().is_empty() {
                self.info("notice-no-selection-scope");
                return;
            }
            self.open_find(true, &Value::Null, env);
        }
        let Some(s) = self.search.scope.as_mut() else {
            self.info("notice-no-selection-scope");
            return;
        };
        s.on = !open || !s.on;
        let start = s.range.start;
        if s.on {
            self.cur_view_mut().search_origin = Some(start);
        }
        self.incremental_search(env);
    }

    /// 探す条件を替える。前の条件で数えたものは、次へ進むのに使わない。
    pub(crate) fn set_searcher(&mut self, s: crate::search::Searcher) {
        self.search.searcher = Some(s);
        (self.search.counting, self.search.counted) = (None, None);
    }

    /// 条件を組み立て直し、起点から次の一致を選び、数えるジョブを出す。
    pub(crate) fn incremental_search(&mut self, env: &Env<'_>) {
        let d = self.shown_mut();
        d.matches = None;
        if let Some(j) = d.count_job.take() {
            self.cancel_job(j);
        }
        self.search.await_from = None;
        let cache = self.settings.cache_regex_bytes as usize;
        match self.search.query.compile(cache) {
            Ok(s) => {
                self.set_searcher(s);
                if let Some(i) = self.input.as_mut() {
                    i.error = None;
                }
            }
            Err(e) => {
                self.search.searcher = None;
                if let Some(i) = self.input.as_mut() {
                    i.error = if e.0.is_empty() { None } else { Some(e.0) };
                }
                self.redraw = true;
                return;
            }
        }
        self.cur_view_mut().search_highlight = true;
        if let Some(origin) = self.cur_view().search_origin {
            let text = self.cur_doc().text.clone();
            let bounds = self.search_bounds(self.cur_doc().id);
            let Some(s) = self.search.searcher.as_ref() else {
                return;
            };
            // 大きな文書では、近くだけをその場で探す。なければ、数えるジョブの結果から選ぶ
            // (打つたびに文書の終わりまで探して、入力を止めないように)
            // 記録した操作の再生では待てないので、その場で終わりまで探す (04 §2.8)
            let playing = self.macros.stepping();
            let found = if bounds.len() > SYNC_SEARCH && !playing {
                s.find_near(&text, bounds, origin, SYNC_SEARCH)
            } else {
                s.find_next_in(&text, bounds, origin).map(|(r, _)| r)
            };
            if playing {
                self.macro_searched(match &found {
                    None => Some("notice-search-not-found"),
                    Some(r) if r.start < origin => Some("notice-search-wrapped-top"),
                    Some(_) => None,
                });
            }
            match found {
                Some(r) => self.incremental_select(origin, r, env),
                None if playing => {}
                None => self.search.await_from = Some((self.cur_doc().id, origin)),
            }
        }
        self.recount();
        self.redraw = true;
    }

    /// 入力しながらの検索で、見つかった一致を選ぶ。
    fn incremental_select(&mut self, origin: usize, r: std::ops::Range<usize>, env: &Env<'_>) {
        if r.start != origin {
            self.nav_search_from(origin);
        }
        self.cur_view_mut().selection = Selection::single(Range::new(r.start, r.end));
        if r.start != origin {
            self.nav_search_landed();
        }
        self.ensure_visible(env);
    }

    /// 数え終わった: 入力しながらの検索が近くで見つけられずに待っていれば、起点の次の一致を選ぶ。
    fn incremental_resume(&mut self, env: &Env<'_>) {
        let Some((doc, origin)) = self.search.await_from.take() else {
            return;
        };
        // 待つ間に、欄を閉じたか、文書か起点が変わった
        if self.cur_doc().id != doc || self.cur_view().search_origin != Some(origin) {
            return;
        }
        let Some((_, m)) = &self.cur_doc().matches else {
            return;
        };
        let i = m.ranges.partition_point(|r| r.start < origin);
        let r = match m.ranges.get(i) {
            Some(r) => Some(r.clone()),
            // 上限で数えるのをやめた先は、その場で探す
            None if m.capped => {
                let text = self.cur_doc().text.clone();
                let bounds = self.search_bounds(doc);
                self.search
                    .searcher
                    .as_ref()
                    .and_then(|s| s.find_next_in(&text, bounds, origin))
                    .map(|(r, _)| r)
            }
            None => m.ranges.first().cloned(),
        };
        if let Some(r) = r {
            self.incremental_select(origin, r, env);
        }
    }

    /// 数え終わった一致の中の、次か前の一致と、端を越えたか。数え終わっていないか、上限で
    /// 数えるのをやめていれば `None`。
    fn counted_step(
        &self,
        forward: bool,
        sel: Range,
    ) -> Option<Option<(std::ops::Range<usize>, bool)>> {
        let d = self.cur_doc();
        // 範囲の中だけを数えたかもしれない一致も使わない
        if self.search.counted != Some((d.id, d.version)) || self.search.scope.is_some() {
            return None;
        }
        let (_, m) = d
            .matches
            .as_ref()
            .filter(|(v, m)| *v == d.version && !m.capped && d.count_job.is_none())?;
        let list = &m.ranges;
        // 一致の途中からは、そこから探すと並びにない一致が見つかることがある
        let from = if forward { sel.end() } else { sel.start() };
        let i = list.partition_point(|r| r.start < from);
        if i > 0 && list[i - 1].end > from {
            return None;
        }
        let hit = |i: usize, wrapped: bool| list.get(i).map(|r| (r.clone(), wrapped));
        Some(if forward {
            hit(i, false).or_else(|| hit(0, true))
        } else {
            match i.checked_sub(1) {
                Some(i) => hit(i, false),
                None => hit(list.len().wrapping_sub(1), true),
            }
        })
    }

    /// 一致を数えるジョブを出す。
    pub(crate) fn recount(&mut self) {
        let id = self.shown_id();
        // 再生の間は数えず、終わってから数える (04 §2.8)
        if self.macros.stepping() || self.search.searcher.is_none() || !self.highlighting(id) {
            return;
        }
        if let Some(j) = self.shown_mut().count_job.take() {
            self.cancel_job(j);
        }
        let text = self.docs[&id].text.clone();
        let range = self.search_bounds(id);
        let job = self.start_job(
            id,
            JobKind::Search {
                text,
                range,
                query: self.search.query.clone(),
                cache_bytes: self.settings.cache_regex_bytes as usize,
            },
            JobPurpose::Count,
        );
        self.shown_mut().count_job = Some(job);
        self.search.counting = Some(job);
    }

    /// 数えた結果を受ける。古ければ間の変更で写す (02 §3.3)。
    pub(crate) fn matches_done(&mut self, version: u64, m: Matches, env: &Env<'_>) {
        let job = self.shown_mut().count_job.take();
        self.search.counted =
            (job.is_some() && job == self.search.counting).then(|| (self.shown_id(), version));
        let doc = &self.docs[&self.shown_id()];
        let Some(changes) = doc.changes_since(version) else {
            self.recount();
            return;
        };
        let mut m = m;
        for cs in changes {
            map_ranges(&mut m, cs);
        }
        let v = doc.version;
        self.shown_mut().matches = Some((v, m));
        self.incremental_resume(env);
        self.redraw = true;
    }

    /// 編集の後、持っている一致を写し、少し後で数え直す。
    pub(crate) fn map_matches(&mut self, cs: &ChangeSet, env: &Env<'_>) {
        let id = self.main_id();
        if let Some(s) = self.search.scope.as_mut().filter(|s| s.doc == id) {
            // 端に入れた文字も範囲に入れる
            let start = cs.map_pos(s.range.start, Assoc::Before);
            s.range = start..cs.map_pos(s.range.end, Assoc::After).max(start);
        }
        if !self.highlighting(id) || self.search.searcher.is_none() {
            return;
        }
        let d = self.main_mut();
        let version = d.version;
        if let Some((v, m)) = d.matches.as_mut() {
            map_ranges(m, cs);
            *v = version;
        }
        self.set_timer(TimerPurpose::Recount(id), env.now + RECOUNT_DELAY);
    }

    pub(crate) fn find_step(&mut self, forward: bool, env: &Env<'_>) {
        if self.search.searcher.is_none() {
            if self.search.query.pattern.is_empty() {
                let args = Value::Null;
                self.open_find(false, &args, env);
                return;
            }
            let cache = self.settings.cache_regex_bytes as usize;
            match self.search.query.compile(cache) {
                Ok(s) => {
                    self.set_searcher(s);
                    self.shown_mut().matches = None;
                }
                Err(_) => return,
            }
        }
        self.remember_search();
        let v = self.cur_view_mut();
        v.search_highlight = true;
        v.search_origin = None;
        let text = self.cur_doc().text.clone();
        let bounds = self.search_bounds(self.cur_doc().id);
        let sel = self.cur_view().selection.primary();
        let Some(s) = self.search.searcher.as_ref() else {
            return;
        };
        let found = match self.counted_step(forward, sel) {
            Some(f) => f,
            None if forward => s.find_next_in(&text, bounds, sel.end()),
            None => s.find_prev_in(&text, bounds, sel.start()),
        };
        match found {
            Some((r, wrapped)) => {
                self.nav_search_from(sel.start());
                self.cur_view_mut().selection = Selection::single(Range::new(r.start, r.end));
                self.cur_view_mut().sticky_col = None;
                self.nav_search_landed();
                self.main_mut().history.seal();
                if wrapped {
                    self.notice_info(Message::new(if forward {
                        "notice-search-wrapped-top"
                    } else {
                        "notice-search-wrapped-bottom"
                    }));
                }
                self.ensure_visible(env);
            }
            None => self.notice_info(Message::new("notice-search-not-found")),
        }
        if self.cur_doc().matches.is_none() {
            self.recount();
        }
        self.redraw = true;
    }

    /// 今の選択が一致なら置換して、次の一致へ進む。
    pub(crate) fn replace_one(&mut self, env: &Env<'_>) {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        let Some(s) = self.search.searcher.clone() else {
            return;
        };
        self.remember_replacement();
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.primary();
        let bounds = self.search_bounds(self.main_id());
        let is_match = !sel.is_empty()
            && bounds.start <= sel.start()
            && s.find_all_in(&text, sel.start()..bounds.end, 1)
                .ranges
                .first()
                == Some(&sel.as_std());
        if is_match {
            let rep = s.expand(
                &text,
                sel.as_std(),
                &self.search.replacement,
                self.main().eol,
            );
            let cs = ChangeSet::from_edits(
                &text,
                evo_text::Origin::User,
                [evo_text::Edit::new(sel.as_std(), rep.clone())],
            );
            let after = Selection::point(sel.start() + rep.len());
            self.main_mut().history.seal();
            self.apply_change(cs, after, GroupKind::Other, env);
            // 置き換えながら進むのは、検索の続き
            self.nav_search_landed();
        }
        self.find_step(true, env);
    }

    /// すべて置換 (04 §7)。変更セットはジョブで作り、版が同じときだけ1回で当てる。
    pub(crate) fn replace_all(&mut self) {
        let extracting = |i: &InputState| i.purpose == InputPurpose::ExtractLines;
        if self.input.as_ref().is_some_and(extracting) {
            // 同じ形の欄だが、置き換える先を尋ねていない (元の文書を変えない)
            return;
        }
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        if self.search.query.pattern.is_empty() {
            return;
        }
        self.remember_search();
        self.remember_replacement();
        let doc = self.main();
        let (id, text, eol) = (doc.id, doc.text.clone(), doc.eol);
        let range = self.search_bounds(id);
        self.start_job(
            id,
            JobKind::ReplaceAll {
                text,
                range,
                query: self.search.query.clone(),
                replacement: self.search.replacement.clone(),
                eol,
                cache_bytes: self.settings.cache_regex_bytes as usize,
            },
            JobPurpose::ReplaceAll,
        );
    }

    pub(crate) fn replace_all_done(
        &mut self,
        version: u64,
        result: Result<(ChangeSet, usize), ReplaceAllError>,
        env: &Env<'_>,
    ) {
        match result {
            Ok((cs, n)) => {
                if version != self.main().version {
                    // 置換の途中で編集されたら、写さずに捨てる (04 §7)
                    self.warn(Message::new("notice-replace-all-stale"));
                    return;
                }
                if n == 0 {
                    self.notice_info(Message::new("notice-search-not-found"));
                    return;
                }
                let sel = self.cur_view().selection.map(&cs);
                self.main_mut().history.seal();
                self.apply_change(cs, sel, GroupKind::Other, env);
                self.main_mut().history.seal();
                self.notice_info(Message::new("notice-replaced").arg("count", n));
            }
            Err(ReplaceAllError::TooMany(cap)) => {
                self.warn(Message::new("notice-replace-all-too-many").arg("cap", cap));
            }
            Err(ReplaceAllError::Pattern(e)) => {
                self.warn(
                    Message::new("notice-search-pattern")
                        .arg("error", crate::sanitize::sanitize(&e)),
                );
            }
        }
    }

    pub(crate) fn toggle_search(
        &mut self,
        f: impl FnOnce(&mut crate::search::SearchQuery),
        env: &Env<'_>,
    ) {
        f(&mut self.search.query);
        self.search.searcher = None;
        if self
            .input
            .as_ref()
            .is_some_and(|i| matches!(i.purpose, InputPurpose::Find | InputPurpose::Replace))
        {
            self.incremental_search(env);
        }
        self.redraw = true;
    }

    /// 今の一致の番号 (1 から) と一致の数。
    pub(crate) fn match_position(&self) -> Option<(Option<u64>, u64, bool)> {
        let (_, m) = self.cur_doc().matches.as_ref()?;
        let sel = self.cur_view().selection.primary();
        let cur = m
            .ranges
            .binary_search_by(|r| r.start.cmp(&sel.start()))
            .ok()
            .filter(|&i| m.ranges[i].end == sel.end())
            .map(|i| i as u64 + 1);
        Some((
            cur,
            m.ranges.len() as u64,
            m.capped || m.ranges.len() >= MATCH_CAP,
        ))
    }
}

fn map_ranges(m: &mut Matches, cs: &ChangeSet) {
    if cs.is_identity() {
        return;
    }
    // 一致は前から並び、重ならないので、1つの窓口で写す (04 §1.3、ADR-0072)
    let mut mp = cs.mapper();
    m.ranges.retain_mut(|r| {
        let s = mp.map(r.start, Assoc::After);
        let e = mp.map(r.end, Assoc::Before);
        *r = s..e.max(s);
        s < e
    });
}

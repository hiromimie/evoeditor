//! 検索と置換の操作 (04 §7)。

use std::time::Duration;

use evo_text::{Assoc, ChangeSet, Range, Selection};
use evo_ui::{InputKind, Message, Value};

use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::history::GroupKind;
use crate::jobs::{JobKind, ReplaceAllError};
use crate::search::{MATCH_CAP, Matches};
use crate::ui::{Field, InputPurpose, InputState};

/// 編集の後に一致を数え直すまでの間。
const RECOUNT_DELAY: Duration = Duration::from_millis(300);

impl Core {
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
        // 1行の中の選択があれば、それを検索の文字列にする
        let sel = self.cur_view().selection.primary();
        if !sel.is_empty() && args.get("query").is_none() {
            let text = &self.cur_doc().text;
            if text.line_of(sel.start()) == text.line_of(sel.end())
                && sel.end() - sel.start() < 1000
            {
                self.search.query.pattern = text.slice_to_string(sel.as_std());
            }
        }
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
        self.open_input(InputState::new(kind, purpose, fields));
        let v = self.cur_view_mut();
        v.search_origin = Some(sel.start());
        v.search_highlight = true;
        self.incremental_search(env);
    }

    /// 条件を組み立て直し、起点から次の一致を選び、数えるジョブを出す。
    pub(crate) fn incremental_search(&mut self, env: &Env<'_>) {
        let d = self.shown_mut();
        d.matches = None;
        if let Some(j) = d.count_job.take() {
            self.cancel_job(j);
        }
        let cache = self.settings.cache_regex_bytes as usize;
        match self.search.query.compile(cache) {
            Ok(s) => {
                self.search.searcher = Some(s);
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
            if let Some((r, _)) = self
                .search
                .searcher
                .as_ref()
                .and_then(|s| s.find_next(&text, origin.min(text.len_bytes())))
            {
                if r.start != origin {
                    self.nav_search_from(origin);
                }
                self.cur_view_mut().selection = Selection::single(Range::new(r.start, r.end));
                if r.start != origin {
                    self.nav_search_landed();
                }
                self.ensure_visible(env);
            }
        }
        self.recount();
        self.redraw = true;
    }

    /// 一致を数えるジョブを出す。
    pub(crate) fn recount(&mut self) {
        let id = self.shown_id();
        if self.search.searcher.is_none() || !self.highlighting(id) {
            return;
        }
        if let Some(j) = self.shown_mut().count_job.take() {
            self.cancel_job(j);
        }
        let text = self.docs[&id].text.clone();
        let job = self.start_job(
            id,
            JobKind::Search {
                text,
                query: self.search.query.clone(),
                cache_bytes: self.settings.cache_regex_bytes as usize,
            },
            JobPurpose::Count,
        );
        self.shown_mut().count_job = Some(job);
    }

    /// 数えた結果を受ける。古ければ間の変更で写す (02 §3.3)。
    pub(crate) fn matches_done(&mut self, version: u64, m: Matches) {
        self.shown_mut().count_job = None;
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
        self.redraw = true;
    }

    /// 編集の後、持っている一致を写し、少し後で数え直す。
    pub(crate) fn map_matches(&mut self, cs: &ChangeSet, env: &Env<'_>) {
        let id = self.main_id();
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
                Ok(s) => self.search.searcher = Some(s),
                Err(_) => return,
            }
        }
        let v = self.cur_view_mut();
        v.search_highlight = true;
        v.search_origin = None;
        let text = self.cur_doc().text.clone();
        let sel = self.cur_view().selection.primary();
        let Some(s) = self.search.searcher.as_ref() else {
            return;
        };
        let found = if forward {
            s.find_next(&text, sel.end())
        } else {
            s.find_prev(&text, sel.start())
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
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.primary();
        let is_match =
            !sel.is_empty() && s.find_from(&text, sel.start()) == Some(sel.start()..sel.end());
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
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        if self.search.query.pattern.is_empty() {
            return;
        }
        let doc = self.main();
        let (id, text, eol) = (doc.id, doc.text.clone(), doc.eol);
        self.start_job(
            id,
            JobKind::ReplaceAll {
                text,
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

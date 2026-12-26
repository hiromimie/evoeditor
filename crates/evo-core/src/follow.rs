//! 末尾を追う (v0.6.16。04 §5.7、ADR-0096)。
//!
//! ファイルを読むのは evo-app のジョブ (`JobKind::Follow`) で、読む位置と文字コードの変換の
//! 途中の状態は [`FollowReader`] に持たせて、ジョブとの間で渡し合う。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use evo_text::{ChangeSet, Edit, Origin, Selection, Text};
use evo_ui::{Message, Notice, ViewId};

use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::document::{DocState, ReadOnly};
use crate::encoding::{StreamDecoder, TextEncoding};
use crate::jobs::{DocId, JobId, JobKind, LoadError, LoadRequest, Loaded};
use crate::sanitize::sanitize;

/// 変わったかを確かめる間隔。
const FOLLOW_EVERY: Duration = Duration::from_millis(500);
/// 持つ本文の上限 (バイト)。
pub const FOLLOW_CAP: usize = crate::LARGE_FILE_BYTES;
/// 追うのをやめたとき、元の行を探す範囲 (前後の行数)。
const LINE_SEARCH: usize = 20_000;

/// 読んでいる途中の状態。
#[derive(Debug, Default)]
pub struct FollowReader {
    /// 文字コード (決まるまでは `None`)
    pub encoding: Option<TextEncoding>,
    /// 利用者が選んだ文字コードか (決め直さない)
    pub fixed: bool,
    /// BOM があるか
    pub bom: bool,
    /// 変換の途中の状態。`None` なら、まだ読み始めていない
    pub decoder: Option<StreamDecoder>,
    /// 次に読む位置
    pub offset: u64,
    /// 読んでいるファイルのボリュームとファイルの番号
    pub file_id: Option<(u64, u128)>,
    /// 前に確かめたとき、ファイルがなかった
    pub missing: bool,
    /// 読んだ分が ASCII だけか (UTF-8 と決めてよいか、まだ分からない)
    pub ascii_only: bool,
    /// 行の途中で止まっているので、文字コードを決めるのを待ったときのファイルの大きさ
    pub waited: Option<u64>,
}

impl FollowReader {
    /// 先頭から読み直すように戻す。
    pub fn restart(&mut self) {
        if !self.fixed {
            self.encoding = None;
        }
        self.bom = false;
        self.decoder = None;
        self.offset = 0;
        self.missing = false;
        self.waited = None;
    }
}

/// 1回の確かめの結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowStep {
    /// 変わっていない
    Nothing,
    /// 書き足された
    Appended(FollowText),
    /// ファイルがない
    Missing,
    /// 読めない (OS の文)
    Failed(String),
}

/// 書き足された分。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowText {
    /// 本文
    pub text: String,
    /// 先頭から読み直した (小さくなった、別のファイルに替わった)。今の本文は捨てる
    pub restarted: bool,
    /// 前の部分を省いた
    pub partial: bool,
    /// まだ残りがある
    pub more: bool,
    /// 文字コード
    pub encoding: TextEncoding,
    /// BOM
    pub bom: bool,
}

/// 追っている文書の状態。
#[derive(Debug, Clone)]
pub(crate) struct FollowState {
    reader: Arc<Mutex<FollowReader>>,
    /// 走っているジョブ
    job: Option<JobId>,
    /// 走っている間に、また確かめるように言われた
    again: bool,
    /// まだ1回も本文を入れていない
    fresh: bool,
    /// ファイルがないと知らせた
    told_missing: bool,
    /// 前の部分を省いたか、捨てた
    partial: bool,
}

/// 追うのをやめたとき、カーソルを戻すための目印。
#[derive(Debug, Clone)]
pub(crate) struct FollowMark {
    /// 行 (0 から)
    line: usize,
    /// 終わりからの行の数
    from_end: usize,
    /// 行の中のバイトの位置
    column: usize,
    /// 行の中身
    content: String,
    /// 前の部分を省いていたか
    partial: bool,
}

impl Core {
    /// 末尾を追う、やめる (`view.toggle_follow`)。
    pub(crate) fn cmd_toggle_follow(&mut self, env: &Env<'_>) {
        if self.main().follow.is_some() {
            self.stop_follow();
            return;
        }
        let d = self.main();
        if !d.is_normal() || d.path.is_none() {
            self.notice_info(Message::new("notice-no-file"));
        } else if d.is_loading() {
            self.notice_info(Message::new("notice-loading-readonly"));
        } else if d.is_modified() || d.saving.is_some() {
            self.warn(Message::new("notice-follow-modified"));
        } else {
            // 読み込みを中止した文書では、文字コードがまだ決まっていない
            let known = d.record.is_some();
            let (id, enc) = (d.id, known.then_some(d.encoding));
            self.start_follow(id, enc, false, env);
        }
    }

    /// 追い始める (文字コードを替えて追い直すときも)。`fixed` は、利用者が選んだ文字コードか。
    pub(crate) fn start_follow(
        &mut self,
        doc: DocId,
        encoding: Option<TextEncoding>,
        fixed: bool,
        env: &Env<'_>,
    ) {
        self.end_follow_job(doc);
        self.delete_swap(doc, u64::MAX);
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        d.state = DocState::Ready;
        d.read_only = Some(ReadOnly::Following { partial: false });
        d.ignored_external = None;
        d.external_pending = None;
        d.recheck = false;
        d.pending_goto = None;
        d.pending_goto_char = None;
        d.pending_top = None;
        d.follow = Some(Box::new(FollowState {
            reader: Arc::new(Mutex::new(FollowReader {
                encoding,
                fixed,
                ..Default::default()
            })),
            job: None,
            again: false,
            fresh: true,
            told_missing: false,
            partial: false,
        }));
        self.follow_poll(doc, env);
        self.redraw = true;
    }

    /// 走っている確かめを止める。
    fn end_follow_job(&mut self, doc: DocId) {
        self.timers.retain(|_, p| *p != TimerPurpose::Follow(doc));
        let job = self.docs.get(&doc).and_then(|d| d.follow.as_ref()?.job);
        if let Some(j) = job {
            self.cancel_job(j);
        }
    }

    /// 文書を閉じた。
    pub(crate) fn follow_closed(&mut self, d: &crate::document::Document) {
        let doc = d.id;
        self.timers.retain(|_, p| *p != TimerPurpose::Follow(doc));
        if let Some(j) = d.follow.as_ref().and_then(|f| f.job) {
            self.cancel_job(j);
        }
    }

    /// 書き足しを確かめる。
    pub(crate) fn follow_poll(&mut self, doc: DocId, env: &Env<'_>) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let (Some(path), Some(f)) = (d.path.clone(), d.follow.as_mut()) else {
            return;
        };
        if f.job.is_some() {
            f.again = true;
            return;
        }
        let reader = f.reader.clone();
        let job = self.start_job(
            doc,
            JobKind::Follow {
                path,
                reader,
                cap: FOLLOW_CAP as u64,
            },
            JobPurpose::Follow,
        );
        if let Some(f) = self.docs.get_mut(&doc).and_then(|d| d.follow.as_mut()) {
            f.job = Some(job);
            f.again = false;
        }
        // 結果を待たずに次を決めておく (終わっていなければ、次の回で見る)
        self.set_timer(TimerPurpose::Follow(doc), env.now + FOLLOW_EVERY);
    }

    /// 確かめの結果。
    pub(crate) fn follow_stepped(
        &mut self,
        job: JobId,
        doc: DocId,
        step: FollowStep,
        env: &Env<'_>,
    ) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let Some(f) = d.follow.as_mut().filter(|f| f.job == Some(job)) else {
            return;
        };
        f.job = None;
        let mut again = std::mem::take(&mut f.again);
        let name = d
            .path
            .as_ref()
            .map(|p| sanitize(&p.to_string_lossy()))
            .unwrap_or_default();
        match step {
            FollowStep::Nothing => {}
            FollowStep::Missing => {
                if !std::mem::replace(&mut f.told_missing, true) {
                    self.warn(Message::new("notice-follow-missing").arg("path", name));
                }
            }
            FollowStep::Failed(e) => {
                d.follow = None;
                d.read_only = Some(ReadOnly::LoadAborted);
                self.timers.retain(|_, p| *p != TimerPurpose::Follow(doc));
                self.notify(Notice::error(
                    Message::new("notice-open-failed")
                        .arg("path", name)
                        .arg("reason", sanitize(&e)),
                ));
                again = false;
            }
            FollowStep::Appended(t) => {
                f.told_missing = false;
                again |= t.more;
                let restarted = t.restarted;
                self.with_doc(doc, |c| c.follow_append(doc, t, env));
                if restarted {
                    // 「なくなった」という知らせは、もう当てはまらない
                    let gone = |n: &Notice| n.message.id == "notice-follow-missing";
                    self.notice.take_if(|n| gone(n));
                    self.notice_info(Message::new("notice-follow-restarted").arg("path", name));
                }
            }
        }
        if again {
            self.follow_poll(doc, env);
        }
    }

    /// 書き足された分を本文に入れる。
    fn follow_append(&mut self, doc: DocId, t: FollowText, env: &Env<'_>) {
        let (max_entries, max_bytes) =
            (self.settings.undo_max_entries, self.settings.undo_max_bytes);
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        d.encoding = t.encoding;
        d.bom = t.bom;
        d.low_confidence = false;
        let fresh = d
            .follow
            .as_mut()
            .is_some_and(|f| std::mem::take(&mut f.fresh));
        if fresh || t.restarted {
            let text = Text::from_str(&t.text);
            let counts = text.count_eols();
            let eol = d.eol;
            d.reset_text(text, max_entries, max_bytes);
            d.eol = counts.dominant(eol);
            d.eol_mixed = counts.is_mixed();
            d.syntax.too_large = false;
            d.syntax.long_lines = false;
            let end = d.text.len_bytes();
            for v in self.views.values_mut().filter(|v| v.doc == doc) {
                v.selection = Selection::point(end);
                v.scroll_line = 0;
                v.scroll_off = 0;
                v.scroll_col = 0;
                v.folds = Default::default();
            }
            if let Some(f) = self.docs.get_mut(&doc).and_then(|d| d.follow.as_mut()) {
                f.partial = t.partial;
            }
            self.detect_language(doc);
            self.on_doc_loaded(doc, false, env);
        } else if !t.text.is_empty() {
            let old = d.text.len_bytes();
            let cs = ChangeSet::from_edits(
                &d.text,
                Origin::External,
                [Edit::new(old..old, t.text.as_str())],
            );
            d.apply(&cs);
            self.follow_changed(doc, &cs, Some(old), env);
        }
        self.follow_trim(doc, env);
        self.follow_scroll(doc, env);
        let partial = self.docs[&doc].follow.as_ref().is_some_and(|f| f.partial);
        if let Some(d) = self.docs.get_mut(&doc) {
            d.read_only = Some(ReadOnly::Following { partial });
        }
        self.redraw = true;
    }

    /// 本文が変わった後の、ビューと各機能の始末。`grown` は、末尾に足したときの前の長さ。
    pub(crate) fn follow_changed(
        &mut self,
        doc: DocId,
        cs: &ChangeSet,
        grown: Option<usize>,
        env: &Env<'_>,
    ) {
        let text = self.docs[&doc].text.clone();
        let version = self.docs[&doc].version;
        let len = text.len_bytes();
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            v.selection = match grown {
                // 末尾に置いたカーソルは、末尾に付いていく。ほかは動かさない
                Some(old) if v.selection == Selection::point(old) => Selection::point(len),
                Some(_) => v.selection.clone(),
                None => v.selection.map(cs).clamp(len),
            };
            v.folds.map(cs, &text, version);
        }
        self.on_doc_changed(doc, cs, env);
    }

    /// 上限を超えたら、古い行から捨てる。
    fn follow_trim(&mut self, doc: DocId, env: &Env<'_>) {
        let text = &self.docs[&doc].text;
        let len = text.len_bytes();
        if len <= FOLLOW_CAP {
            return;
        }
        let want = (len - FOLLOW_CAP).max(len / 4);
        let line = text.line_of(crate::core::snap(text, want)) + 1;
        let cut = if line < text.len_lines() {
            text.line_start(line)
        } else {
            crate::core::snap(text, want)
        };
        let cs = ChangeSet::from_edits(text, Origin::External, [Edit::new(0..cut, "")]);
        let dropped = text.line_of(cut);
        if let Some(d) = self.docs.get_mut(&doc) {
            d.apply(&cs);
            if let Some(f) = d.follow.as_mut() {
                f.partial = true;
            }
        }
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            v.scroll_line = v.scroll_line.saturating_sub(dropped);
        }
        self.follow_changed(doc, &cs, None, env);
    }

    /// 末尾にカーソルがあるビューを、末尾が見えるように送る。
    pub(crate) fn follow_scroll(&mut self, doc: DocId, env: &Env<'_>) {
        let text = &self.docs[&doc].text;
        let (end, last) = (text.len_bytes(), text.len_lines().saturating_sub(1));
        let at_end = Selection::point(end);
        let views: Vec<ViewId> = self
            .views
            .values()
            .filter(|v| v.doc == doc && v.selection == at_end)
            .map(|v| v.id)
            .collect();
        for vid in views {
            let pane = self
                .panes
                .iter()
                .find(|(_, p)| p.tabs.contains(&vid))
                .map(|(id, p)| (*id, p.active_view() == vid, p.rows as usize));
            match pane {
                Some((id, true, _)) => {
                    let focus = std::mem::replace(&mut self.focus, id);
                    self.ensure_visible(env);
                    self.focus = focus;
                }
                Some((_, false, rows)) => {
                    if let Some(v) = self.views.get_mut(&vid) {
                        v.scroll_line = last.saturating_sub(rows.saturating_sub(1));
                        v.scroll_off = 0;
                    }
                }
                None => {}
            }
        }
    }

    /// 追うのをやめ、ファイルを普通に読み直す。
    pub(crate) fn stop_follow(&mut self) {
        let doc = self.main_id();
        self.end_follow_job(doc);
        let head = self.main_selection().primary().head;
        let d = self.main_mut();
        let Some(f) = d.follow.take() else {
            return;
        };
        let Some(path) = d.path.clone() else {
            return;
        };
        let text = &d.text;
        let line = text.line_of(head.min(text.len_bytes()));
        let range = text.line_start(line)..text.line_end(line);
        let mark = FollowMark {
            line,
            from_end: text.len_lines() - line,
            column: head.saturating_sub(range.start),
            content: text.slice_to_string(range),
            partial: f.partial,
        };
        let req = LoadRequest {
            path,
            encoding: None,
            hint: Some(d.encoding),
            allow_binary: true,
            allow_other_encoding: true,
            reload_from: None,
        };
        d.last_load = Some(req.clone());
        let job = self.start_job(doc, JobKind::Load(req), JobPurpose::FollowEnd(mark));
        self.main_mut().state = DocState::Loading {
            job,
            done: 0,
            total: 0,
        };
        self.redraw = true;
    }

    /// 追うのをやめた後の読み直しが終わった。
    pub(crate) fn follow_ended(
        &mut self,
        doc: DocId,
        mark: FollowMark,
        r: Result<Loaded, LoadError>,
        env: &Env<'_>,
    ) {
        match r {
            Ok(l) => {
                let long = l.max_line_len >= crate::jobs::PREBUILD_MIN_LINE;
                self.apply_loaded(l);
                let line = find_line(&self.main().text, &mark);
                self.main_mut().pending_goto = Some((line, mark.column));
                self.on_doc_loaded(doc, long, env);
                if self.main().read_only.is_none() {
                    self.notice_info(Message::new("notice-follow-ended"));
                }
            }
            Err(LoadError::NotFound) => {
                // 消えたファイルの本文は残し、保存できるようにする
                let d = self.main_mut();
                d.state = DocState::Ready;
                d.read_only = None;
                d.record = None;
                d.saved_state = None;
                let name = self.main_path_name();
                self.warn(Message::new("notice-file-missing").arg("path", name));
            }
            Err(e) => {
                let d = self.main_mut();
                d.state = DocState::Ready;
                d.read_only = Some(ReadOnly::LoadAborted);
                let name = self.main_path_name();
                self.notify(Notice::error(crate::files::open_error(&e, name)));
            }
        }
        self.redraw = true;
    }
}

/// 読み直した本文で、元の行に当たる行を探す。中身の同じ行が近くになければ、最後の行。
fn find_line(text: &Text, mark: &FollowMark) -> usize {
    let lines = text.len_lines();
    let last = lines.saturating_sub(1);
    let guess = if mark.partial {
        lines.saturating_sub(mark.from_end)
    } else {
        mark.line
    }
    .min(last);
    let same = |l: usize| {
        let r = text.line_start(l)..text.line_end(l);
        r.len() == mark.content.len() && text.slice_to_string(r) == mark.content
    };
    (0..=LINE_SEARCH)
        .flat_map(|n| [guess.checked_sub(n), guess.checked_add(n)])
        .flatten()
        .filter(|l| *l <= last)
        .find(|l| same(*l))
        .unwrap_or(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_is_found_again_after_the_head_was_dropped() {
        let text = Text::from_str("a\nb\nc\nd\ne\n");
        let mark = |line, from_end, content: &str, partial| FollowMark {
            line,
            from_end,
            column: 0,
            content: content.into(),
            partial,
        };
        assert_eq!(find_line(&text, &mark(2, 4, "c", false)), 2);
        // 前を省いていたら、終わりから数える
        assert_eq!(find_line(&text, &mark(0, 4, "c", true)), 2);
        // 書き足されてずれていても、中身で見つける
        assert_eq!(find_line(&text, &mark(0, 2, "c", true)), 2);
        // 見つからなければ末尾
        assert_eq!(find_line(&text, &mark(1, 5, "x", false)), 5);
    }
}

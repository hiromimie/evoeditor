//! 差分のビューの中での直接の編集と自動の比べ直し (05 §2.6、ADR-0056。v0.4 の 5)。
//!
//! 差分のビューの本文は、左と右の行を並べた写しで、読み取り専用のまま持つ。編集のコマンドは、
//! カーソルのある行の元の文書 (追加と同じ行は右、削除の行は左) へ写して実行し、写しには
//! 結果を写して見せる。編集が止まって 300ms 後に、裏のジョブで比べ直す。

use std::time::Duration;

use evo_text::{ChangeSet, Edit, Origin, Range, Selection, Text};
use evo_ui::{InputKind, Message, Value, ViewId};

use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::diff::LineKind;
use crate::document::{DiffData, DiffExtra, DiffLineInfo, DocRole};
use crate::jobs::{DiffResult, DiffSource, DocId, JobKind};
use crate::ui::{Field, InputPurpose, InputState};

/// 比べ直すまでの待ち (05 §2.6)。
const REFRESH_DELAY: Duration = Duration::from_millis(300);
/// これより大きい文書は、自動では比べ直さない (ADR-0055 と同じ 2MB)。
const AUTO_REFRESH_MAX: usize = 2 * 1024 * 1024;

/// 元の文書の側。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// 差分のビューの行の、元の文書での行 (0 から)。
fn side_line(lines: &[DiffLineInfo], l: usize, side: Side) -> Option<usize> {
    let (a, b) = lines.get(l)?.numbers();
    match side {
        Side::Left => a.map(|n| n - 1),
        Side::Right => b.map(|n| n - 1),
    }
}

/// 元の文書の行から、差分のビューの行。
fn view_line(lines: &[DiffLineInfo], line: usize, side: Side) -> Option<usize> {
    // 左の行は、削除の行か同じ行に出る (反対の側だけの行に番号はない)
    lines.iter().position(|l| match side {
        Side::Left => l.numbers().0 == Some(line + 1),
        Side::Right => l.numbers().1 == Some(line + 1),
    })
}

/// 差分のビューの位置を、元の文書の位置へ写す。
fn to_source(
    dtext: &Text,
    lines: &[DiffLineInfo],
    pos: usize,
    side: Side,
    stext: &Text,
) -> Option<usize> {
    let l = dtext.line_of(pos);
    let col = pos - dtext.line_start(l);
    let sl = side_line(lines, l, side)?;
    if sl >= stext.len_lines() {
        return Some(stext.len_bytes());
    }
    Some((stext.line_start(sl) + col).min(stext.line_end(sl)))
}

/// 元の文書の位置を、差分のビューの位置へ写す。
fn to_view(
    dtext: &Text,
    lines: &[DiffLineInfo],
    pos: usize,
    side: Side,
    stext: &Text,
) -> Option<usize> {
    let sl = stext.line_of(pos);
    let col = pos - stext.line_start(sl);
    let l = view_line(lines, sl, side)?;
    Some((dtext.line_start(l) + col).min(dtext.line_end(l)))
}

impl Core {
    /// 本文を変えるコマンドか (差分のビューでは元の文書へ写して実行する)。
    pub(crate) fn is_edit_command(&self, id: &str) -> bool {
        matches!(id, "edit.undo" | "edit.redo")
            || self
                .registry
                .get(id)
                .is_some_and(|s| s.when.contains(crate::commands::Conditions::EDITABLE))
    }

    /// 前に出ているビューが差分のビューなら、その差分の情報。
    fn diff_info(&self, vid: ViewId) -> Option<(DocId, DocId, Option<DocId>)> {
        let v = self.views.get(&vid)?;
        let source = v.source?;
        let d = self.docs.get(&v.doc)?;
        let extra = &d.diff()?.extra;
        let left = match extra.other {
            DiffSource::Document(l) => Some(l),
            _ => None,
        };
        Some((v.doc, source, left))
    }

    /// 編集のコマンドを、差分のビューから元の文書へ写して実行する。差分のビューでなければ
    /// そのまま実行する。
    /// `rebuild` なら、写さずにその場で比べ直す (undo と redo)。
    pub(crate) fn diff_edit(&mut self, env: &Env<'_>, rebuild: bool, f: impl FnOnce(&mut Self)) {
        let vid = self.active_view();
        let Some((ddoc, right, left)) = self.diff_info(vid) else {
            f(self);
            return;
        };
        let (dtext, lines) = {
            let d = &self.docs[&ddoc];
            (
                d.text.clone(),
                d.diff().map(|x| x.lines.clone()).unwrap_or_default(),
            )
        };
        let view = self.views[&vid].clone();
        // カーソルの行で、編集する側を決める (削除の行は左、ほかは右)
        let side_of = |pos: usize| {
            let l = dtext.line_of(pos);
            match lines.get(l).map(|x| x.kind) {
                Some(LineKind::Removed) => Side::Left,
                _ => Side::Right,
            }
        };
        let side = side_of(view.selection.primary().head);
        let target = match side {
            Side::Right => Some(right),
            Side::Left => left,
        };
        let same_side = view
            .selection
            .ranges()
            .iter()
            .all(|r| side_of(r.anchor) == side && side_of(r.head) == side);
        let Some(target) =
            target.filter(|t| same_side && self.docs.get(t).is_some_and(|d| d.is_editable()))
        else {
            self.read_only_notice();
            return;
        };
        let stext = self.docs[&target].text.clone();
        let mut ranges = Vec::new();
        for r in view.selection.ranges() {
            let (Some(a), Some(h)) = (
                to_source(&dtext, &lines, r.anchor, side, &stext),
                to_source(&dtext, &lines, r.head, side, &stext),
            ) else {
                self.read_only_notice();
                return;
            };
            ranges.push(Range::new(a, h));
        }
        let version = self.docs[&target].version;
        // ビューを一時的に元の文書へ向けて、ふつうの編集を行う
        if let Some(v) = self.views.get_mut(&vid) {
            v.doc = target;
            v.source = None;
            v.selection = Selection::new(ranges, view.selection.primary_index());
            v.diff_inline = true;
        }
        self.diff_changes = Some(Vec::new());
        f(self);
        let changes = self.diff_changes.take().unwrap_or_default();
        let after = self
            .views
            .get(&vid)
            .map(|v| (v.selection.clone(), v.sticky_col));
        if let Some(v) = self.views.get_mut(&vid) {
            *v = view.clone();
        }
        let Some((sel, sticky)) = after else {
            return;
        };
        let new = self.docs[&target].text.clone();
        let changed = self.docs[&target].version != version;
        if changed {
            let patched = !rebuild
                && new.len_lines() == stext.len_lines()
                && changes
                    .first()
                    .filter(|_| changes.len() == 1)
                    .map(|cs| changed_lines(cs, &stext, &new))
                    .is_some_and(|touched| self.patch_diff_lines(ddoc, &touched, side, &new));
            if !patched {
                // 行の数が変わる編集、undo と redo: その場で比べ直す
                self.rebuild_diff_now(vid);
            }
            // 編集の間はビューを元の文書へ向けていたので、ここで比べ直しを頼む
            self.schedule_diff_refresh(target, env);
        }
        // 選択を差分のビューへ写し戻す
        let (dtext, lines) = {
            let d = &self.docs[&ddoc];
            (
                d.text.clone(),
                d.diff().map(|x| x.lines.clone()).unwrap_or_default(),
            )
        };
        let mapped: Option<Vec<Range>> = sel
            .ranges()
            .iter()
            .map(|r| {
                Some(Range::new(
                    to_view(&dtext, &lines, r.anchor, side, &new)?,
                    to_view(&dtext, &lines, r.head, side, &new)?,
                ))
            })
            .collect();
        if let Some(v) = self.views.get_mut(&vid) {
            if let Some(m) = mapped {
                v.selection = Selection::new(m, sel.primary_index());
            }
            v.sticky_col = sticky;
        }
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 行の数が変わらない編集の結果を、差分のビューの写しの行 (`touched`。重ならない) に写す。
    /// 写せなければ偽。
    fn patch_diff_lines(&mut self, ddoc: DocId, touched: &[usize], side: Side, new: &Text) -> bool {
        let Some(d) = self.docs.get(&ddoc) else {
            return false;
        };
        let lines = d.diff().map(|x| x.lines.clone()).unwrap_or_default();
        let dtext = d.text.clone();
        let mut edits = Vec::new();
        for &sl in touched {
            let Some(l) = view_line(&lines, sl, side) else {
                return false;
            };
            let content = new.slice_to_string(new.line_start(sl)..new.line_end(sl));
            edits.push(Edit::new(dtext.line_start(l)..dtext.line_end(l), &content));
        }
        edits.sort_by_key(|e| e.range.start);
        let cs = ChangeSet::from_edits(&dtext, Origin::User, edits);
        let d = self.docs.get_mut(&ddoc).expect("ある");
        d.apply(&cs);
        if let Some(extra) = d.diff_mut().map(|x| &mut x.extra) {
            for &sl in touched {
                if let Some(l) = view_line(&lines, sl, side) {
                    extra.inline.remove(&l);
                }
            }
        }
        true
    }

    /// 左の文書の版番号 (開いている文書と比べているとき)。
    pub(crate) fn diff_left_version(&self, vid: ViewId) -> Option<u64> {
        let (_, _, left) = self.diff_info(vid)?;
        left.and_then(|l| self.docs.get(&l)).map(|d| d.version)
    }

    /// 左と右の今の本文。
    fn diff_texts(&self, vid: ViewId) -> Option<(Text, Text)> {
        let (ddoc, right, left) = self.diff_info(vid)?;
        let extra = &self.docs.get(&ddoc)?.diff()?.extra;
        let l = match left {
            Some(l) => self.docs.get(&l)?.text.clone(),
            None => extra.left.clone(),
        };
        Some((l, self.docs.get(&right)?.text.clone()))
    }

    /// その場で比べ直す (行の数が変わる編集の後)。
    fn rebuild_diff_now(&mut self, vid: ViewId) {
        let Some((l, r)) = self.diff_texts(vid) else {
            return;
        };
        let Some(title) = self
            .views
            .get(&vid)
            .and_then(|v| self.docs.get(&v.doc))
            .and_then(|d| d.title.clone())
        else {
            return;
        };
        let view = crate::diff::build_view(&l, &r);
        self.diff_update(
            vid,
            DiffResult {
                view,
                title,
                left: l,
                right: None,
                right_encoding: None,
            },
        );
    }

    /// 文書が変わった: その文書を比べている差分のビューを、止まってから比べ直す。
    pub(crate) fn schedule_diff_refresh(&mut self, doc: DocId, env: &Env<'_>) {
        let vids: Vec<ViewId> = self
            .views
            .keys()
            .copied()
            .filter(|v| {
                self.diff_info(*v)
                    .is_some_and(|(_, r, l)| r == doc || l == Some(doc))
            })
            .collect();
        for vid in vids {
            let small = self.diff_texts(vid).is_some_and(|(l, r)| {
                l.len_bytes() <= AUTO_REFRESH_MAX && r.len_bytes() <= AUTO_REFRESH_MAX
            });
            if small {
                self.set_timer(TimerPurpose::DiffRefresh(vid), env.now + REFRESH_DELAY);
            }
        }
    }

    /// 裏のジョブで比べ直す (タイマー、ハンクの操作の後)。
    pub(crate) fn diff_refresh_job(&mut self, vid: ViewId) {
        let Some((l, r)) = self.diff_texts(vid) else {
            return;
        };
        let Some((ddoc, right, left)) = self.diff_info(vid) else {
            return;
        };
        let Some(title) = self.docs.get(&ddoc).and_then(|d| d.title.clone()) else {
            return;
        };
        let lv = left.and_then(|l| self.docs.get(&l)).map(|d| d.version);
        self.start_job(
            right,
            JobKind::DiffTexts {
                left: l,
                right: r,
                title,
            },
            JobPurpose::DiffUpdate(vid, lv),
        );
    }

    /// `diff.refresh`。ファイルと比べているなら、ファイルを読み直して比べる。
    pub(crate) fn cmd_diff_refresh(&mut self) {
        let vid = self.active_view();
        self.diff_reread(vid);
    }

    /// 差分のビューを比べ直す。ファイルや Git の内容と比べるビューは、相手を読み直す。
    pub(crate) fn diff_reread(&mut self, vid: ViewId) {
        let Some((ddoc, right, _)) = self.diff_info(vid) else {
            return;
        };
        let other = self.docs[&ddoc].diff().map(|d| d.extra.other.clone());
        match other {
            Some(
                o @ (DiffSource::Saved { .. }
                | DiffSource::File(_)
                | DiffSource::Git { .. }
                | DiffSource::Revision { .. }
                | DiffSource::History { .. }),
            ) => {
                let text = self.docs[&right].text.clone();
                self.start_job(
                    right,
                    JobKind::Diff { text, other: o },
                    JobPurpose::DiffUpdate(vid, None),
                );
            }
            _ => self.diff_refresh_job(vid),
        }
    }

    /// 比べ直した結果を、差分のビューに入れる。カーソルは元の文書の同じ位置に保つ。
    pub(crate) fn diff_update(&mut self, vid: ViewId, mut r: DiffResult) {
        let Some((ddoc, right, left)) = self.diff_info(vid) else {
            return;
        };
        if let Some(t) = r.right.clone()
            && let Some(d) = self.docs.get_mut(&right)
            && matches!(d.role, DocRole::GitIndex)
        {
            // HEAD と index の差分: 右の index の内容を入れ替える
            d.set_text(t);
            if let Some((enc, bom)) = r.right_encoding {
                (d.encoding, d.bom) = (enc, bom);
            }
        }
        // 空白を無視しているなら、ここで比べ直す (v0.6.1。04 §10.7.8)
        let ignore_ws = self.docs[&ddoc].diff().is_some_and(|d| d.extra.ignore_ws);
        if ignore_ws {
            let l = match left.and_then(|l| self.docs.get(&l)) {
                Some(d) => d.text.clone(),
                None => r.left.clone(),
            };
            r.view = crate::diff::build_view_ignoring_whitespace(&l, &self.docs[&right].text);
        }
        r.title = ws_title(r.title, ignore_ws);
        let (dtext, lines) = {
            let d = &self.docs[&ddoc];
            (
                d.text.clone(),
                d.diff().map(|x| x.lines.clone()).unwrap_or_default(),
            )
        };
        let view = self.views[&vid].clone();
        // カーソルの元の文書での位置 (側、行、列)
        let head = view.selection.primary().head.min(dtext.len_bytes());
        let hl = dtext.line_of(head);
        let col = head - dtext.line_start(hl);
        let anchor = match lines.get(hl).map(|l| (l.kind, l.numbers())) {
            Some((LineKind::Removed, (Some(a), _))) => Some((Side::Left, a - 1)),
            Some((_, (_, Some(b)))) => Some((Side::Right, b - 1)),
            _ => None,
        };
        let (rows, row_of) = crate::diff::align(&r.view.lines);
        let mut other = self.docs[&ddoc]
            .diff()
            .map_or(DiffSource::Document(right), |d| d.extra.other.clone());
        other.set_index_encoding(r.right_encoding);
        let extra = Box::new(DiffExtra {
            inline: r.view.inline,
            rows,
            row_of,
            other,
            left: if left.is_some() { Text::new() } else { r.left },
            ignore_ws,
        });
        let new_lines = std::sync::Arc::new(r.view.lines);
        let new_text = r.view.text;
        let pos = match anchor {
            Some((side, sl)) => view_line(&new_lines, sl, side)
                .map(|l| (new_text.line_start(l) + col).min(new_text.line_end(l))),
            None => None,
        }
        .unwrap_or_else(|| {
            let l = hl.min(new_text.len_lines().saturating_sub(1));
            new_text.line_start(l)
        });
        let delta = new_text.line_of(pos) as isize - hl as isize;
        if let Some(d) = self.docs.get_mut(&ddoc) {
            d.set_text(new_text);
            d.version += 1;
            d.role = DocRole::Diff(Box::new(DiffData {
                lines: new_lines,
                extra,
            }));
            d.title = Some(r.title);
        }
        if let Some(v) = self.views.get_mut(&vid) {
            v.selection = Selection::point(pos);
            v.scroll_line = (v.scroll_line as isize + delta).max(0) as usize;
        }
        self.redraw = true;
    }

    /// `diff.with_document`。開いている文書 (左) と、今の文書 (右) を比べる。
    pub(crate) fn cmd_diff_with_document(&mut self, args: &Value) {
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            self.start_diff_document(p);
            return;
        }
        let me = self.main_id();
        let mut candidates: Vec<String> = self
            .docs
            .values()
            .filter(|d| d.id != me && !d.is_diff() && !d.is_results())
            .filter_map(|d| d.path.as_ref().map(|p| p.to_string_lossy().into_owned()))
            .collect();
        candidates.sort();
        if candidates.is_empty() {
            self.info("notice-diff-no-document");
            return;
        }
        let first = candidates[0].clone();
        self.open_input(InputState::new(
            InputKind::DiffDocument,
            InputPurpose::DiffDocument(candidates),
            vec![Field::new("input-path", first)],
        ));
    }

    /// パスで選んだ開いている文書と比べる。
    pub(crate) fn start_diff_document(&mut self, path: &str) {
        let me = self.main_id();
        let Some(left) = self
            .docs
            .values()
            .find(|d| {
                d.id != me
                    && !d.is_diff()
                    && d.path.as_ref().is_some_and(|p| p.to_string_lossy() == path)
            })
            .map(|d| d.id)
        else {
            if let Some(i) = self.input.as_mut() {
                i.error = Some(crate::sanitize::sanitize(path));
                self.redraw = true;
            }
            return;
        };
        self.input = None;
        let name = crate::sanitize::sanitize(path);
        let (l, r) = (self.docs[&left].text.clone(), self.main().text.clone());
        self.start_job(
            me,
            JobKind::DiffTexts {
                left: l,
                right: r,
                title: Message::new("diff-title-document").arg("path", name),
            },
            JobPurpose::Diff(DiffSource::Document(left), None),
        );
    }

    /// クリップボードの中身と比べる (`diff.with_clipboard`。ADR-0064)。
    pub(crate) fn start_diff_clipboard(&mut self, clip: String) {
        let me = self.main_id();
        let left = evo_text::Text::from_str(&self.main().eol.normalize(&clip));
        let right = self.main().text.clone();
        self.start_job(
            me,
            JobKind::DiffTexts {
                left,
                right,
                title: Message::new("diff-title-clipboard"),
            },
            JobPurpose::Diff(DiffSource::Clipboard, None),
        );
    }
}

/// 行の数が同じ本文の間で、変更セットが変えた行 (新しい本文の行。前から並び、重ならない)。
fn changed_lines(cs: &ChangeSet, old: &Text, new: &Text) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut shifted = false;
    let (mut added, mut removed) = (0, 0);
    for e in cs.edits() {
        let start = e.range.start + added - removed;
        let end = start + e.text.len();
        let (first, last) = (new.line_of(start), new.line_of(end));
        shifted |= last - first != old.line_of(e.range.end) - old.line_of(e.range.start);
        added += e.text.len();
        removed += e.range.len();
        let from = out.last().map_or(first, |l| first.max(l + 1));
        out.extend(from..=last);
    }
    // 行を消した所と足した所があれば、間の行もずれている
    match (out.first(), out.last()) {
        (Some(&a), Some(&b)) if shifted => (a..=b).collect(),
        _ => out,
    }
}

/// 空白を無視しているときの見出し (前の包みは外してから包む)。
pub(crate) fn ws_title(t: evo_ui::Message, on: bool) -> evo_ui::Message {
    let base = if t.id == WS_TITLE {
        match t.get("title") {
            Some(evo_ui::MessageArg::Message(m)) => (**m).clone(),
            _ => t,
        }
    } else {
        t
    };
    if on {
        evo_ui::Message::new(WS_TITLE).arg("title", base)
    } else {
        base
    }
}

const WS_TITLE: &str = "diff-title-ignore-ws";

impl Core {
    /// `diff.toggle_ignore_whitespace` (v0.6.1)。
    pub(crate) fn diff_toggle_ignore_whitespace(&mut self, env: &Env<'_>) {
        let vid = self.active_view();
        let Some(ddoc) = self
            .views
            .get(&vid)
            .filter(|v| v.source.is_some())
            .map(|v| v.doc)
        else {
            return;
        };
        let Some(on) = self.docs.get_mut(&ddoc).and_then(|d| match &mut d.role {
            DocRole::Diff(x) => {
                x.extra.ignore_ws = !x.extra.ignore_ws;
                Some(x.extra.ignore_ws)
            }
            _ => None,
        }) else {
            return;
        };
        self.rebuild_diff_now(vid);
        self.ensure_visible(env);
        self.info(if on {
            "notice-diff-ignore-ws-on"
        } else {
            "notice-diff-ignore-ws-off"
        });
    }
}

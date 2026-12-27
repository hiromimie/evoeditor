//! CSV と TSV の表の表示 (04 §2.5、ADR-0095)。
//!
//! 列のそろえ方は `evo_text::table` が決める。ここには、文書ごとの状態 (いつ求め直すか) と、
//! 表の間だけの操作 (セルの移動、セルの値としての入力と削除) を置く。

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use evo_text::table::{Cell, Grid, Record, Table, TableOptions, encode_cell};
use evo_text::{ChangeSet, Edit, Origin, Selection, Text};
use evo_ui::{Message, Value};

use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::document::{Document, View};
use crate::history::GroupKind;
use crate::jobs::{DocId, JobId, JobKind};

/// ここまでの大きさは、編集のたびにその場で求め直す。
const SYNC_BYTES: usize = 256 * 1024;
/// 区切りの文字の判定で読む長さ。
const DETECT_BYTES: usize = 64 * 1024;
/// 編集の後に、裏で求め直すまでの間。
const REBUILD_DELAY: Duration = Duration::from_millis(300);
/// 状態表示に出す見出しの長さ (文字)。
const NAME_MAX: usize = 20;
/// 見出しの行を残すのに要る、区画の行の数。
const PIN_ROWS: u32 = 4;

/// 文書の表の状態。
#[derive(Debug, Clone)]
pub(crate) struct TableState {
    table: Table,
    /// 裏で求め直しているジョブ
    job: Option<JobId>,
}

impl TableState {
    pub(crate) fn grid(&self) -> &Arc<Grid> {
        &self.table.grid
    }

    pub(crate) fn delimiter(&self) -> u8 {
        self.table.grid.delimiter()
    }
}

/// 開いたら表で見せるファイルの、拡張子で決まる区切り (`None` は中身から判定する)。
/// 表のファイルでなければ外側が `None`。
fn table_file(doc: &Document) -> Option<Option<u8>> {
    let ext = doc.path.as_deref()?.extension()?.to_string_lossy();
    match ext.to_ascii_lowercase().as_str() {
        "csv" => Some(None),
        "tsv" | "tab" => Some(Some(b'\t')),
        _ => None,
    }
}

/// 本文の頭から区切りの文字を決める。
fn detect(text: &Text) -> Option<u8> {
    let len = text.len_bytes();
    let head = crate::core::snap(text, len.min(DETECT_BYTES));
    evo_text::table::detect_delimiter(&text.slice_to_string(0..head), head == len)
}

/// 囲みの中の位置を、`""` の間にならないように直す。`up` なら後ろへずらす。
fn outside_pair(text: &Text, inner: &Range<usize>, pos: usize, up: bool) -> usize {
    let mut at = pos;
    while at > inner.start && text.byte(at - 1) == b'"' {
        at -= 1;
    }
    if (pos - at).is_multiple_of(2) {
        pos
    } else if up {
        pos + 1
    } else {
        pos - 1
    }
}

/// セルの中の置き換え (元の範囲と、入れる値)。
type Op<'a> = (Range<usize>, &'a str);

/// セルの値としての置き換えの編集と、それぞれの挿入の後ろの位置 (変更の後)。
/// 本文をそのまま置き換えればよいときと、2つ以上のセルにかかるものがあるときは `None`。
fn cell_edits(text: &Text, grid: &Grid, ops: &[Op<'_>]) -> Option<(Vec<Edit>, Vec<usize>)> {
    // 同じセルのものをまとめる
    let mut groups: Vec<(Cell, Vec<Op<'_>>)> = Vec::new();
    for (r, s) in ops {
        if let Some((c, list)) = groups.last_mut()
            && c.range.start <= r.start
            && r.end <= c.range.end
        {
            list.push((r.clone(), s));
            continue;
        }
        let mut rec = grid.record(text, grid.record_start(text, r.start));
        let i = rec.cell_at(r.start);
        let cell = rec.cells.swap_remove(i);
        if r.end > cell.range.end {
            return None;
        }
        groups.push((cell, vec![(r.clone(), s)]));
    }
    let mut edits = Vec::new();
    let mut after = Vec::new();
    let mut plain = true;
    let mut delta = 0isize;
    for (cell, list) in groups {
        let (edit, ends, same) = if cell.quoted {
            quoted_edit(text, &cell, &list)
        } else {
            bare_edit(text, &cell, &list, grid.delimiter())
        };
        plain &= same;
        let start = (edit.range.start as isize + delta) as usize;
        after.extend(ends.into_iter().map(|e| start + e));
        delta += edit.text.len() as isize - edit.range.len() as isize;
        edits.push(edit);
    }
    (!plain).then_some((edits, after))
}

/// 囲んだセルの中の置き換え。戻り値は、編集、挿入の終わり (編集の頭から)、
/// 本文をそのまま置き換えるのと同じか。
fn quoted_edit(text: &Text, cell: &Cell, list: &[Op<'_>]) -> (Edit, Vec<usize>, bool) {
    let inner = &cell.inner;
    let mut out = String::new();
    let mut ends = Vec::new();
    let mut same = true;
    let mut from = None;
    let mut at = 0;
    for (r, s) in list {
        let clamp = |p: usize| p.clamp(inner.start, inner.end);
        let (a, b) = (clamp(r.start), clamp(r.end));
        let a = outside_pair(text, inner, a, false).max(at);
        let b = outside_pair(text, inner, b, !r.is_empty()).max(a);
        same &= (a..b) == *r && !s.contains('"');
        if from.is_none() {
            from = Some(a);
        } else {
            out.push_str(&text.slice_to_string(at..a));
        }
        out.push_str(&s.replace('"', "\"\""));
        ends.push(out.len());
        at = b;
    }
    let from = from.unwrap_or(inner.start);
    (Edit::new(from..at.max(from), out), ends, same)
}

/// 囲んでいないセルの中の置き換え。要るときは、セルごと囲む。
fn bare_edit(text: &Text, cell: &Cell, list: &[Op<'_>], delim: u8) -> (Edit, Vec<usize>, bool) {
    let mut value = String::new();
    let mut ends = Vec::new();
    let mut at = cell.range.start;
    for (r, s) in list {
        value.push_str(&text.slice_to_string(at..r.start.max(at)));
        value.push_str(s);
        ends.push(value.len());
        at = r.end.max(at);
    }
    value.push_str(&text.slice_to_string(at..cell.range.end));
    let special = |s: &str| {
        s.bytes()
            .any(|b| b == delim || matches!(b, b'"' | b'\n' | b'\r'))
    };
    // 頭に `"` が来ると囲みの始まりに見えるので、そのときも囲む
    if !value.starts_with('"') && !list.iter().any(|(_, s)| special(s)) {
        return (Edit::new(cell.range.clone(), value), ends, true);
    }
    for e in &mut ends {
        *e += 1 + value[..*e].matches('"').count();
    }
    let new = encode_cell(&value, delim, true);
    (Edit::new(cell.range.clone(), new), ends, false)
}

impl Core {
    // ---- 状態 ----

    /// 表にできる文書か。
    fn can_table(doc: &Document) -> bool {
        doc.is_normal() && !doc.is_loading() && doc.text.len_bytes() <= crate::LARGE_FILE_BYTES
    }

    /// 前に出ているビューで、表の操作が効くときの状態。
    fn active_table(&self) -> Option<&TableState> {
        let v = self.cur_view();
        // 差分のビューからの編集 (`diff_edit`) の間は、普通の本文として扱う
        self.cur_doc()
            .table
            .as_deref()
            .filter(|_| v.source.is_none() && !v.diff_inline)
    }

    /// 表の文脈にいるか (05 §3.5)。
    pub(crate) fn in_table(&self) -> bool {
        self.active_table().is_some()
    }

    fn table_options(&self, delimiter: u8, limit: usize) -> TableOptions {
        TableOptions {
            delimiter,
            max_width: self.settings.table_max_column_width.clamp(8, 200),
            limit,
        }
    }

    /// 表にする。大きければ、頭の分の幅で先に見せ、残りは裏で求める。
    pub(crate) fn table_start(&mut self, id: DocId, delimiter: u8, env: &Env<'_>) {
        let Some(doc) = self.docs.get(&id) else {
            return;
        };
        let sync = doc.text.len_bytes() <= SYNC_BYTES || env.layout.cells().is_none();
        let limit = if sync { usize::MAX } else { SYNC_BYTES };
        let t = self.table_options(delimiter, limit);
        let opts = self.display_options_of(doc);
        let m = env.layout.measure();
        let Some(table) = evo_text::table::build(&doc.text, &t, &opts, m, &|| false) else {
            return;
        };
        self.table_stop_job(id);
        if let Some(d) = self.docs.get_mut(&id) {
            d.table = Some(Box::new(TableState { table, job: None }));
        }
        // 表の間は折り返さない
        for v in self.views.values_mut().filter(|v| v.doc == id) {
            v.scroll_off = 0;
        }
        if !sync {
            self.table_job(id, env);
        }
        self.redraw = true;
    }

    fn table_stop_job(&mut self, id: DocId) {
        let job = self
            .docs
            .get_mut(&id)
            .and_then(|d| d.table.as_mut()?.job.take());
        if let Some(j) = job {
            self.cancel_job(j);
        }
    }

    /// 裏で求め直す。
    fn table_job(&mut self, id: DocId, env: &Env<'_>) {
        let Some(measure) = env.layout.cells() else {
            return;
        };
        self.table_stop_job(id);
        let Some(doc) = self.docs.get(&id) else {
            return;
        };
        let Some(t) = &doc.table else {
            return;
        };
        let kind = JobKind::Table {
            text: doc.text.clone(),
            table: self.table_options(t.delimiter(), usize::MAX),
            opts: self.display_options_of(doc),
            measure,
        };
        let job = self.start_job(id, kind, JobPurpose::Table(id));
        if let Some(t) = self.docs.get_mut(&id).and_then(|d| d.table.as_mut()) {
            t.job = Some(job);
        }
    }

    /// 求め終えた。間に編集があれば、位置を写す。
    pub(crate) fn table_done(&mut self, id: DocId, job: JobId, version: u64, mut table: Table) {
        let Some(doc) = self.docs.get_mut(&id) else {
            return;
        };
        if doc.table.as_ref().is_none_or(|t| t.job != Some(job)) {
            return;
        }
        let Some(changes) = doc.changes_since(version) else {
            // 時機が来れば求め直す
            return;
        };
        for cs in changes {
            table.grid = Arc::new(table.grid.mapped(cs));
        }
        doc.table = Some(Box::new(TableState { table, job: None }));
        self.redraw = true;
    }

    /// 時機が来た: 求め直す。
    pub(crate) fn table_rebuild(&mut self, id: DocId, env: &Env<'_>) {
        let delim = self
            .docs
            .get(&id)
            .and_then(|d| Some(d.table.as_ref()?.delimiter()));
        if delim.is_some() {
            self.table_job(id, env);
        }
    }

    /// 読み終えた。表のファイルなら表で見せる。
    pub(crate) fn table_loaded(&mut self, id: DocId, env: &Env<'_>) {
        let doc = &self.docs[&id];
        if let Some(t) = &doc.table {
            // 開き直した: 同じ区切りで求め直す
            let delim = t.delimiter();
            self.table_start(id, delim, env);
            return;
        }
        // 空の文書は、最初の行を打てるように、表にしない
        if !self.settings.table_auto || !Self::can_table(doc) || doc.text.is_empty() {
            return;
        }
        let Some(delim) = table_file(doc) else {
            return;
        };
        let delim = delim.or_else(|| detect(&doc.text)).unwrap_or(b',');
        self.table_start(id, delim, env);
    }

    /// 本文が変わった。
    pub(crate) fn table_changed(&mut self, id: DocId, cs: &ChangeSet, env: &Env<'_>) {
        let Some(doc) = self.docs.get(&id) else {
            return;
        };
        let Some(t) = &doc.table else {
            return;
        };
        if !Self::can_table(doc) {
            self.table_stop(id);
            return;
        }
        if doc.text.len_bytes() <= SYNC_BYTES || env.layout.cells().is_none() {
            let delim = t.delimiter();
            self.table_start(id, delim, env);
            return;
        }
        let grid = Arc::new(t.grid().mapped(cs));
        if let Some(t) = self.docs.get_mut(&id).and_then(|d| d.table.as_mut()) {
            t.table.grid = grid;
        }
        self.set_timer(TimerPurpose::Table(id), env.now + REBUILD_DELAY);
    }

    /// 表をやめる。
    fn table_stop(&mut self, id: DocId) {
        self.table_stop_job(id);
        self.timers.retain(|_, p| *p != TimerPurpose::Table(id));
        if let Some(d) = self.docs.get_mut(&id) {
            d.table = None;
        }
        self.redraw = true;
    }

    /// `view.toggle_table`。引数 `delimiter` (1文字) があれば、その区切りの表にする。
    pub(crate) fn cmd_toggle_table(&mut self, args: &Value, env: &Env<'_>) {
        let id = self.cur_view().doc;
        let doc = self.cur_doc();
        let wanted = args.get("delimiter").and_then(Value::as_str);
        if doc.table.is_some() && wanted.is_none() {
            self.table_stop(id);
            self.ensure_visible(env);
            self.info("notice-table-off");
            return;
        }
        if self.cur_view().source.is_some() || !Self::can_table(doc) {
            self.info("notice-table-unavailable");
            return;
        }
        let delim = match wanted {
            Some("\\t") => Some(b'\t'),
            Some(s) => {
                let one = s.as_bytes().first().copied().filter(|b| {
                    s.len() == 1 && (*b == b'\t' || b.is_ascii_graphic() && *b != b'"')
                });
                if one.is_none() {
                    self.info("notice-table-bad-delimiter");
                    return;
                }
                one
            }
            None => table_file(doc)
                .flatten()
                .or_else(|| detect(&doc.text))
                .or_else(|| table_file(doc).map(|_| b',')),
        };
        let Some(delim) = delim else {
            self.info("notice-table-no-delimiter");
            return;
        };
        self.table_start(id, delim, env);
        self.ensure_visible(env);
        let Some(t) = &self.cur_doc().table else {
            return;
        };
        let (columns, irregular) = (t.table.columns as u64, t.table.irregular as u64);
        let m = if irregular > 0 {
            Message::new("notice-table-on-irregular").arg("irregular", irregular)
        } else {
            Message::new("notice-table-on")
        };
        self.notice_info(m.arg("columns", columns));
    }

    // ---- 見え方 ----

    /// 見出しの行を、区画の一番上に残しているか (05 §2.15)。
    pub(crate) fn table_pinned(&self, view: &View) -> bool {
        let Some(doc) = self.docs.get(&view.doc) else {
            return false;
        };
        let Some(t) = &doc.table else {
            return false;
        };
        view.scroll_line > 0
            && self.pane_of(view.id).is_some_and(|p| p.rows >= PIN_ROWS)
            && !t.grid().is_continued(doc.text.line_start(1))
    }

    /// 状態表示の「表 3/12 単価」。
    pub(crate) fn table_status(&self) -> Option<Message> {
        let t = self.active_table()?;
        let text = &self.cur_doc().text;
        let grid = t.grid();
        let head = self.cur_view().selection.primary().head;
        let rec = grid.record(text, grid.record_start(text, head));
        let i = rec.cell_at(head);
        let heading = grid.record(text, 0);
        let name = heading.cells.get(i).map_or(String::new(), |c| {
            let s = text.slice_to_string(c.inner.clone());
            let s = if c.quoted { s.replace("\"\"", "\"") } else { s };
            short(&s)
        });
        let m = if t.table.irregular > 0 {
            Message::new("status-table-irregular").arg("irregular", t.table.irregular as u64)
        } else {
            Message::new("status-table")
        };
        Some(
            m.arg("column", i as u64 + 1)
                .arg("total", heading.cells.len() as u64)
                .arg("name", name),
        )
    }

    // ---- 移動 ----

    /// カーソルのあるセルの始まり。
    pub(crate) fn table_cell_start(&self) -> Option<usize> {
        self.table_here()
            .map(|(_, _, rec, i)| rec.cells[i].inner.start)
    }

    /// 位置のレコードとセルの番号。
    fn table_here(&self) -> Option<(Text, Arc<Grid>, Record, usize)> {
        let grid = self.active_table()?.grid().clone();
        let text = self.cur_doc().text.clone();
        let head = self.cur_view().selection.primary().head;
        let rec = grid.record(&text, grid.record_start(&text, head));
        let i = rec.cell_at(head);
        Some((text, grid, rec, i))
    }

    fn table_select(&mut self, range: Range<usize>, env: &Env<'_>) {
        let v = self.cur_view_mut();
        v.selection = Selection::single(evo_text::Range::new(range.start, range.end));
        v.sticky_col = None;
        self.main_mut().history.seal();
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// `table.next_cell`、`table.previous_cell`。
    pub(crate) fn table_step(&mut self, forward: bool, env: &Env<'_>) {
        let Some((text, grid, rec, i)) = self.table_here() else {
            self.info("notice-table-needed");
            return;
        };
        let cell = if forward {
            match rec.cells.get(i + 1) {
                Some(c) => c.clone(),
                None => match next_record(&text, &grid, &rec) {
                    Some(r) => r.cells[0].clone(),
                    None => rec.cells[i].clone(),
                },
            }
        } else if i > 0 {
            rec.cells[i - 1].clone()
        } else {
            match previous_record(&text, &grid, &rec) {
                Some(mut r) => r.cells.pop().unwrap_or_else(|| rec.cells[i].clone()),
                None => rec.cells[i].clone(),
            }
        };
        self.table_select(cell.inner, env);
    }

    /// `table.cell_below`。
    pub(crate) fn table_below(&mut self, env: &Env<'_>) {
        let Some((text, grid, rec, i)) = self.table_here() else {
            self.info("notice-table-needed");
            return;
        };
        let to = next_record(&text, &grid, &rec).unwrap_or(rec);
        let cell = to.cells[i.min(to.cells.len() - 1)].clone();
        self.table_select(cell.inner, env);
    }

    /// `table.insert_row`。
    pub(crate) fn table_insert_row(&mut self, env: &Env<'_>) {
        let Some((text, grid, rec, _)) = self.table_here() else {
            self.info("notice-table-needed");
            return;
        };
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        let columns = grid.record(&text, 0).cells.len();
        let row = String::from(char::from(grid.delimiter())).repeat(columns - 1);
        // 空の行の上なら、その行を使う
        let (new, lead) = if rec.is_blank() && columns > 1 {
            (row, 0)
        } else {
            let eol = self.main().eol.as_str();
            (format!("{eol}{row}"), eol.len())
        };
        let cs = ChangeSet::from_edits(&text, Origin::User, [Edit::new(rec.end..rec.end, new)]);
        self.main_mut().history.seal();
        self.apply_change(cs, Selection::point(rec.end + lead), GroupKind::Other, env);
        self.main_mut().history.seal();
    }

    /// 列の操作の前に、本文の全体から求め直したセルの分け方。裏で求め直している間の、
    /// 古いものは使わない。
    fn table_exact(&mut self) -> Option<(Text, Arc<Grid>, Record, usize)> {
        let Some(t) = self.active_table() else {
            self.info("notice-table-needed");
            return None;
        };
        let delim = t.delimiter();
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return None;
        }
        let text = self.main().text.clone();
        let grid = evo_text::table::split(&text, delim, &|| false)?;
        let head = self.cur_view().selection.primary().head;
        let rec = grid.record(&text, grid.record_start(&text, head));
        let i = rec.cell_at(head);
        Some((text, grid, rec, i))
    }

    /// `table.insert_column_right`、`table.insert_column_left` (04 §2.5、ADR-0103)。
    pub(crate) fn table_insert_column(&mut self, right: bool, env: &Env<'_>) {
        let Some((text, grid, here, i)) = self.table_exact() else {
            return;
        };
        let delim = char::from(grid.delimiter()).to_string();
        let mut edits = Vec::new();
        let mut short = 0u64;
        let mut cursor = 0;
        for rec in records(&text, &grid) {
            let Some(c) = rec.cells.get(i) else {
                short += 1;
                continue;
            };
            let at = if right { c.range.end } else { c.range.start };
            if rec.start == here.start {
                cursor = at + edits.len() + usize::from(right);
            }
            edits.push(Edit::new(at..at, delim.clone()));
        }
        if edits.is_empty() {
            return;
        }
        if here.is_blank() {
            // 空の行には足さないので、カーソルはその行に残す
            cursor = here.start + edits.iter().filter(|e| e.range.start < here.start).count();
        }
        self.table_edit_columns(&text, edits, cursor, env);
        self.notice_info(if short > 0 {
            Message::new("notice-table-column-added-short").arg("rows", short)
        } else {
            Message::new("notice-table-column-added")
        });
    }

    /// `table.delete_column`。1つの行の中で2つ以上のセルにかかる選択なら、そのどれも消す。
    pub(crate) fn table_delete_column(&mut self, env: &Env<'_>) {
        let Some((text, grid, here, i)) = self.table_exact() else {
            return;
        };
        let sel = self.cur_view().selection.primary();
        let (lo, hi) = if here.start <= sel.start() && sel.end() <= here.end {
            (here.cell_at(sel.start()), here.cell_at(sel.end()))
        } else {
            (i, i)
        };
        if lo == 0 && hi + 1 >= grid.record(&text, 0).cells.len() {
            self.info("notice-table-last-column");
            return;
        }
        let mut edits = Vec::new();
        let mut short = 0u64;
        for rec in records(&text, &grid) {
            if rec.cells.len() <= lo {
                short += 1;
                continue;
            }
            edits.push(without_cells(&rec, lo, hi));
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, edits.clone());
        // 消した所の次の列。なければ、前の列の終わり
        let cursor = match here.cells.get(hi + 1) {
            Some(c) => cs.map_pos(c.inner.start, evo_text::Assoc::After),
            None => cs.map_pos(here.cells[lo].range.start, evo_text::Assoc::Before),
        };
        self.table_edit_columns(&text, edits, cursor, env);
        let m = if short > 0 {
            Message::new("notice-table-column-deleted-short").arg("rows", short)
        } else {
            Message::new("notice-table-column-deleted")
        };
        self.notice_info(m.arg("columns", (hi - lo + 1) as u64));
    }

    /// 列の操作の編集を、undo 1回で戻せる形で当てる。
    fn table_edit_columns(&mut self, text: &Text, edits: Vec<Edit>, cursor: usize, env: &Env<'_>) {
        let cs = ChangeSet::from_edits(text, Origin::User, edits);
        self.main_mut().history.seal();
        self.apply_change(cs, Selection::point(cursor), GroupKind::Other, env);
        self.main_mut().history.seal();
    }

    /// `table.next_irregular`、`table.previous_irregular`。端まで行ったら、反対の端から続ける。
    pub(crate) fn table_irregular(&mut self, forward: bool, env: &Env<'_>) {
        let Some((text, grid, rec, _)) = self.table_here() else {
            self.info("notice-table-needed");
            return;
        };
        let columns = grid.record(&text, 0).cells.len();
        let len = text.len_bytes();
        let mut found: Option<Record> = None;
        let mut wrapped: Option<Record> = None;
        let mut at = 0;
        while at < len {
            let r = grid.record(&text, at);
            at = r.next;
            if r.is_blank() || r.cells.len() == columns {
                continue;
            }
            if forward {
                // カーソルの後ろの最初のもの。なければ、頭からの最初のもの
                if r.start > rec.start {
                    found = Some(r);
                    break;
                }
                wrapped.get_or_insert(r);
            } else if r.start < rec.start {
                found = Some(r);
            } else {
                if found.is_some() {
                    break;
                }
                wrapped = Some(r);
            }
        }
        let Some(r) = found.or(wrapped) else {
            self.info("notice-table-regular");
            return;
        };
        self.nav_push();
        self.cur_view_mut().selection = Selection::point(r.start);
        self.cur_view_mut().sticky_col = None;
        self.ensure_visible(env);
        self.notice_info(
            Message::new("notice-table-irregular")
                .arg("columns", r.cells.len() as u64)
                .arg("expected", columns as u64),
        );
        self.redraw = true;
    }

    // ---- 値としての編集 ----

    /// 前のビューの選択を置き換えると、本文のままではセルが崩れるか。
    pub(crate) fn table_needs_care(&self, s: &str) -> bool {
        let Some(t) = self.active_table() else {
            return false;
        };
        let ops: Vec<Op<'_>> = self
            .cur_view()
            .selection
            .ranges()
            .iter()
            .map(|r| (r.as_std(), s))
            .collect();
        cell_edits(&self.main().text, t.grid(), &ops).is_some()
    }

    /// 選択を、セルの値として置き換える。普通の置き換えでよいときは偽を返す。
    pub(crate) fn table_replace(
        &mut self,
        texts: &[&str],
        kind: GroupKind,
        origin: Origin,
        env: &Env<'_>,
    ) -> bool {
        let sel = self.cur_view().selection.clone();
        let ops: Vec<Op<'_>> = sel
            .ranges()
            .iter()
            .zip(texts)
            .map(|(r, s)| (r.as_std(), *s))
            .collect();
        self.table_apply(&ops, &sel, kind, origin, env)
    }

    fn table_apply(
        &mut self,
        ops: &[Op<'_>],
        sel: &Selection,
        kind: GroupKind,
        origin: Origin,
        env: &Env<'_>,
    ) -> bool {
        let Some(t) = self.active_table() else {
            return false;
        };
        let text = &self.main().text;
        let Some((edits, after)) = cell_edits(text, t.grid(), ops) else {
            return false;
        };
        let cs = ChangeSet::from_edits(text, origin, edits);
        let after = Selection::new(
            after.into_iter().map(evo_text::Range::point).collect(),
            sel.primary_index(),
        );
        if cs.is_identity() {
            // 消すものがない (空の囲みの中の Backspace など)
            self.cur_view_mut().selection = after;
            self.redraw = true;
        } else {
            self.apply_change(cs, after, kind, env);
        }
        true
    }

    /// 行として貼り付けるか: 行の頭への改行を含む貼り付けと、空の行への貼り付け。
    pub(crate) fn table_pastes_rows(&self, s: &str) -> bool {
        let Some(t) = self.active_table() else {
            return false;
        };
        let text = &self.cur_doc().text;
        let grid = t.grid();
        let multi = s.contains(['\n', '\r']);
        self.cur_view().selection.ranges().iter().all(|r| {
            let start = grid.record_start(text, r.start());
            r.is_empty()
                && start == r.start()
                && (multi || start == text.line_end(text.line_of(start)))
        })
    }

    /// Backspace と Delete。セルの境目は消さない。表の間でなければ偽を返す。
    /// `target` は、カーソルから消す範囲のもう一方の端。
    pub(crate) fn table_delete(&mut self, target: &dyn Fn(usize) -> usize, env: &Env<'_>) -> bool {
        let Some(t) = self.active_table() else {
            return false;
        };
        let grid = t.grid().clone();
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let mut ops: Vec<Op<'_>> = Vec::new();
        for r in sel.ranges() {
            if !r.is_empty() {
                ops.push((r.as_std(), ""));
                continue;
            }
            let rec = grid.record(&text, grid.record_start(&text, r.head));
            let inner = &rec.cells[rec.cell_at(r.head)].inner;
            let h = r.head.clamp(inner.start, inner.end);
            let to = target(h).clamp(inner.start, inner.end);
            let from = ops.last().map_or(0, |(o, _)| o.end);
            let a = h.min(to).max(from);
            ops.push((a..h.max(to).max(a), ""));
        }
        if ops.iter().all(|(r, _)| r.is_empty()) {
            return true; // セルの端
        }
        if self.table_apply(&ops, &sel, GroupKind::Typing, Origin::User, env) {
            return true;
        }
        let edits: Vec<Edit> = ops
            .into_iter()
            .filter(|(r, _)| !r.is_empty())
            .map(|(r, _)| Edit::new(r, ""))
            .collect();
        if !edits.is_empty() {
            let cs = ChangeSet::from_edits(&text, Origin::User, edits);
            let after = sel
                .ranges()
                .iter()
                .map(|r| evo_text::Range::point(cs.map_pos(r.start(), evo_text::Assoc::Before)))
                .collect();
            let after = Selection::new(after, sel.primary_index());
            self.apply_change(cs, after, GroupKind::Typing, env);
        }
        true
    }

    /// 1つの囲みの中だけを選んだ文字列なら、`""` を `"` に戻したもの。
    pub(crate) fn table_copied(&self, r: &Range<usize>) -> Option<String> {
        let t = self.active_table()?;
        let text = &self.cur_doc().text;
        let rec = t.grid().record(text, t.grid().record_start(text, r.start));
        let c = &rec.cells[rec.cell_at(r.start)];
        (c.quoted && c.inner.start <= r.start && r.end <= c.inner.end)
            .then(|| text.slice_to_string(r.clone()).replace("\"\"", "\""))
    }

    /// 前のビューの文書を閉じた。走っているジョブと時機を止める。
    pub(crate) fn table_closed(&mut self, d: &Document) {
        if let Some(j) = d.table.as_ref().and_then(|t| t.job) {
            self.cancel_job(j);
        }
        let id = d.id;
        self.timers.retain(|_, p| *p != TimerPurpose::Table(id));
    }

    /// 設定が変わった: 開いている表の幅を求め直す。
    pub(crate) fn tables_refresh(&mut self, env: &Env<'_>) {
        let open: Vec<(DocId, u8)> = self
            .docs
            .values()
            .filter_map(|d| Some((d.id, d.table.as_ref()?.delimiter())))
            .collect();
        for (id, delim) in open {
            self.table_start(id, delim, env);
        }
    }
}

/// 空の行を除いた、すべてのレコード。
fn records(text: &Text, grid: &Grid) -> impl Iterator<Item = Record> {
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < text.len_bytes() {
            let r = grid.record(text, at);
            at = r.next;
            if !r.is_blank() {
                return Some(r);
            }
        }
        None
    })
}

/// レコードから、`lo` から `hi` までのセルを区切りごと消す編集。`lo` のセルはある。
fn without_cells(rec: &Record, lo: usize, hi: usize) -> Edit {
    let cells = &rec.cells;
    let hi = hi.min(cells.len() - 1);
    let range = if lo > 0 {
        cells[lo - 1].range.end..cells[hi].range.end
    } else if let Some(next) = cells.get(hi + 1) {
        cells[0].range.start..next.range.start
    } else {
        cells[0].range.start..cells[hi].range.end
    };
    // 何も残らない行は、空の行 (1件と数えない) にならないように、空の囲みを書く
    if range.len() == rec.end - rec.start {
        Edit::new(range, "\"\"")
    } else {
        Edit::new(range, "")
    }
}

/// 状態表示のために、1行に直して短くする。
fn short(s: &str) -> String {
    let one = crate::sanitize::sanitize(&s.split_whitespace().collect::<Vec<_>>().join(" "));
    let g = evo_text::grapheme_indices(&one);
    match g.get(NAME_MAX) {
        Some((i, _)) => format!("{}…", &one[..*i]),
        None => one,
    }
}

/// 次の、空でないレコード。
fn next_record(text: &Text, grid: &Grid, rec: &Record) -> Option<Record> {
    let mut at = rec.next;
    while at < text.len_bytes() {
        let r = grid.record(text, at);
        if !r.is_blank() {
            return Some(r);
        }
        at = r.next;
    }
    None
}

/// 前の、空でないレコード。
fn previous_record(text: &Text, grid: &Grid, rec: &Record) -> Option<Record> {
    let mut at = rec.start;
    while at > 0 {
        let line = text.line_of(at) - 1;
        at = grid.record_start(text, text.line_start(line));
        let r = grid.record(text, at);
        if !r.is_blank() {
            return Some(r);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` をカーソル、`[` と `]` を選択の印にして、置き換えた結果を同じ形で返す。
    /// 普通の置き換えでよいときは `None`。
    fn put(s: &str, new: &str) -> Option<String> {
        let mut raw = String::new();
        let mut ops: Vec<Range<usize>> = Vec::new();
        let mut open = 0;
        for c in s.chars() {
            match c {
                '|' => ops.push(raw.len()..raw.len()),
                '[' => open = raw.len(),
                ']' => ops.push(open..raw.len()),
                c => raw.push(c),
            }
        }
        let mut text = Text::from_str(&raw);
        let grid = evo_text::table::split(&text, b',', &|| false).unwrap();
        let ops: Vec<Op<'_>> = ops.into_iter().map(|r| (r, new)).collect();
        let (edits, after) = cell_edits(&text, &grid, &ops)?;
        ChangeSet::from_edits(&text, Origin::User, edits).apply(&mut text);
        let mut out = text.to_string_lossless();
        for p in after.into_iter().rev() {
            out.insert(p, '|');
        }
        Some(out)
    }

    fn some(s: &str) -> Option<String> {
        Some(s.to_owned())
    }

    #[test]
    fn typed_values_are_quoted_when_needed() {
        assert_eq!(put("a,b|c,d", "x"), None);
        assert_eq!(put("a,b|c,d", ","), some("a,\"b,|c\",d"));
        assert_eq!(put("a,b|c,d", "\""), some("a,\"b\"\"|c\",d"));
        assert_eq!(put("a,b|c,d", "1\n2"), some("a,\"b1\n2|c\",d"));
        assert_eq!(put("a,|", ","), some("a,\",|\""));
        assert_eq!(put("|", "\""), some("\"\"\"|\""));
        // 囲みの中では、`"` だけを重ねる
        assert_eq!(put("a,\"b|c\",d", ","), None);
        assert_eq!(put("a,\"b|c\",d", "\""), some("a,\"b\"\"|c\",d"));
        // 囲みの外側のカーソルは、内側に入れる
        assert_eq!(put("a,|\"bc\",d", "x"), some("a,\"x|bc\",d"));
        assert_eq!(put("a,\"bc\"|,d", "x"), some("a,\"bcx|\",d"));
        // `""` の間には入れない
        assert_eq!(put("\"a\"|\"b\"", "x"), some("\"ax|\"\"b\""));
    }

    #[test]
    fn selections_and_many_cursors() {
        assert_eq!(put("a,[bc],d", ","), some("a,\",|\",d"));
        // 囲みごと選んでも、囲みは残す
        assert_eq!(put("a,[\"bc\"],d", "x"), some("a,\"x|\",d"));
        assert_eq!(put("a,[\"bc\"],d", ""), some("a,\"|\",d"));
        // 2つ以上のセルにかかる選択は、本文のまま
        assert_eq!(put("[a,b],c", ","), None);
        // 同じセルと、別のセルのカーソル
        assert_eq!(put("a|b|c,d|", ","), some("\"a,|b,|c\",\"d,|\""));
        assert_eq!(
            put("\"a|b|\",c|", "\""),
            some("\"a\"\"|b\"\"|\",\"c\"\"|\"")
        );
        // 囲みの始まりに見えるようになる削除
        assert_eq!(put("[a]\"b,c", ""), some("\"|\"\"b\",c"));
    }

    #[test]
    fn pairs_are_kept() {
        let t = Text::from_str("\"a\"\"b\"");
        let inner = 1..5;
        assert_eq!(outside_pair(&t, &inner, 2, false), 2);
        assert_eq!(outside_pair(&t, &inner, 3, false), 2);
        assert_eq!(outside_pair(&t, &inner, 3, true), 4);
        assert_eq!(outside_pair(&t, &inner, 4, false), 4);
        // `""` の片方だけを選んで消しても、組ごと消える
        assert_eq!(put("\"a[\"]\"b\"", ""), some("\"a|b\""));
    }
}

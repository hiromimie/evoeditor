//! 条件に合う行の抜き出し (04 §7.3) と、重複した行を探す処理 (04 §2.1.4)。ADR-0095。
//!
//! どちらも「行」か、表の表示の間は「レコード」(囲みの中の改行を含む1件) を単位にする。

use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;

use evo_text::table::Grid;
use evo_text::{Edit, Origin, Reader, Selection, Text};
use evo_ui::{InputKind, Message};

use crate::core::{Core, Env, JobPurpose};
use crate::history::GroupKind;
use crate::jobs::{DocId, JobKind};
use crate::search::{SearchQuery, Searcher};
use crate::ui::{Field, InputPurpose, InputState};

/// 本文を分ける単位。
pub(crate) struct Units<'a> {
    text: &'a Text,
    reader: Reader<'a>,
    /// 表なら、そのセルの分け方
    grid: Option<&'a Grid>,
}

/// 1つの単位 (行か、レコード)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unit {
    pub start: usize,
    /// 終わり (改行を除く)
    pub end: usize,
    /// 次の単位の頭
    pub next: usize,
}

impl<'a> Units<'a> {
    pub(crate) fn new(text: &'a Text, grid: Option<&'a Grid>) -> Self {
        Self {
            text,
            reader: Reader::new(text),
            grid,
        }
    }

    /// 位置を含む単位。
    pub(crate) fn at(&self, pos: usize) -> Unit {
        if let Some(g) = self.grid {
            let r = g.record(self.text, g.record_start(self.text, pos));
            return Unit {
                start: r.start,
                end: r.end,
                next: r.next,
            };
        }
        let l = self.reader.line(self.reader.line_of(pos));
        Unit {
            start: l.start,
            end: l.end,
            next: l.next,
        }
    }

    /// 範囲がかかる単位をすべて含むように広げ、重なるものをまとめる。
    pub(crate) fn cover(
        &self,
        ranges: impl IntoIterator<Item = Range<usize>>,
    ) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for r in ranges {
            let start = self.at(r.start).start;
            let end = self.at(r.end).next;
            match out.last_mut().filter(|l| start < l.end) {
                Some(l) => l.end = l.end.max(end),
                None => out.push(start..end),
            }
        }
        out
    }
}

/// 抜き出す条件。
#[derive(Debug, Clone)]
pub struct ExtractSpec {
    /// 本文の写し
    pub text: Text,
    /// 調べる範囲 (行の頭から行の終わりまで。空なら文書の全体)
    pub ranges: Vec<Range<usize>>,
    /// 検索の条件
    pub query: SearchQuery,
    /// 正規表現のキャッシュの上限
    pub cache_bytes: usize,
    /// 合わない行を集める
    pub invert: bool,
    /// 表なら、区切りの文字
    pub delimiter: Option<u8>,
}

/// 抜き出した結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extracted {
    /// 抜き出した本文
    pub text: String,
    /// 行の数 (表なら、見出しを除くレコードの数)
    pub count: usize,
}

/// 条件に合う行を集める。途中でやめたら `None`。条件を組み立てられないときは、わけを返す。
pub fn extract_lines(
    spec: &ExtractSpec,
    cancelled: &dyn Fn() -> bool,
) -> Option<Result<Extracted, String>> {
    let text = &spec.text;
    let searcher = match spec.query.compile(spec.cache_bytes) {
        Ok(s) => s,
        Err(e) => return Some(Err(e.0)),
    };
    let grid = match spec.delimiter {
        Some(d) => Some(evo_text::table::split(text, d, cancelled)?),
        None => None,
    };
    let units = Units::new(text, grid.as_deref());
    let whole = std::iter::once(0..text.len_bytes());
    let ranges = if spec.ranges.is_empty() {
        whole.collect()
    } else {
        spec.ranges.clone()
    };
    let mut out = String::new();
    // 見出しのレコードは、条件に関わらず先頭に入れる
    let head = if grid.is_some() && !text.is_empty() {
        let h = units.at(0).next;
        out.push_str(&text.slice_to_string(0..h));
        h
    } else {
        0
    };
    let mut count = 0;
    for r in ranges {
        let r = r.start.max(head)..r.end;
        let found = matched_units(&searcher, &units, r.clone(), cancelled)?;
        if spec.invert {
            // 合った単位の間にあるものを集める
            let mut at = r.start;
            for f in found.iter().copied().chain([Unit {
                start: r.end,
                end: r.end,
                next: r.end,
            }]) {
                while at < f.start {
                    if cancelled() {
                        return None;
                    }
                    let u = units.at(at);
                    out.push_str(&units.reader.slice(u.start..u.next));
                    count += 1;
                    at = u.next;
                }
                at = at.max(f.next);
            }
        } else {
            for u in &found {
                out.push_str(&units.reader.slice(u.start..u.next));
            }
            count += found.len();
        }
    }
    Some(Ok(Extracted { text: out, count }))
}

/// 範囲 (単位の境目にそろえたもの) の中の、一致がかかる単位。
fn matched_units(
    s: &Searcher,
    units: &Units<'_>,
    range: Range<usize>,
    cancelled: &dyn Fn() -> bool,
) -> Option<Vec<Unit>> {
    let mut found = Vec::new();
    let mut finder = s.finder();
    let mut at = range.start;
    while at < range.end {
        if cancelled() {
            return None;
        }
        // 空の一致 (`^$` など) も、その行が合ったとみなす
        let Some(m) = finder.next(units.text, at..range.end) else {
            break;
        };
        if m.start >= range.end {
            break;
        }
        let last = m.end.max(m.start + 1).min(range.end);
        let mut u = units.at(m.start);
        loop {
            found.push(u);
            at = u.next;
            if at >= last {
                break;
            }
            u = units.at(at);
        }
    }
    Some(found)
}

/// 重複した単位を消す編集と、消す数。範囲ごとに、最初の1つを残す。空の行は残す。
pub(crate) fn duplicate_edits(units: &Units<'_>, ranges: &[Range<usize>]) -> (Vec<Edit>, usize) {
    let text = units.text;
    let len = text.len_bytes();
    let mut cuts: Vec<Range<usize>> = Vec::new();
    let mut count = 0;
    for r in ranges {
        let mut seen: HashSet<Cow<'_, str>> = HashSet::new();
        let mut at = r.start;
        // 前の、残した単位の終わり (改行の前)
        let mut kept = r.start;
        while at < r.end {
            let u = units.at(at);
            at = u.next;
            if u.start == u.end || seen.insert(units.reader.slice(u.start..u.end)) {
                kept = u.end;
                continue;
            }
            count += 1;
            match cuts.last_mut().filter(|c| c.end == u.start) {
                Some(c) => c.end = u.next,
                None => cuts.push(u.start..u.next),
            }
            if u.next == len && u.end == len {
                // 改行のない最後の行を消したら、残る最後の行の改行も消す
                if let Some(c) = cuts.last_mut() {
                    c.start = kept;
                }
            }
        }
    }
    (cuts.into_iter().map(|c| Edit::new(c, "")).collect(), count)
}

impl Core {
    /// 表の表示の間の、今の本文のセルの分け方 (行の操作を、レコードごとにする)。
    fn unit_grid(&self) -> Option<std::sync::Arc<Grid>> {
        let doc = self.main();
        let delim = doc.table.as_ref()?.delimiter();
        evo_text::table::split(&doc.text, delim, &|| false)
    }

    /// 選択がかかる行の範囲。
    fn selected_lines(&self, sel: &Selection) -> Vec<Range<usize>> {
        let text = &self.main().text;
        crate::multicursor::line_blocks(text, sel)
            .into_iter()
            .map(|(a, b)| text.line_start(a)..text.line_end(b))
            .collect()
    }

    /// `edit.remove_duplicate_lines` (v0.6.15。04 §2.1.4)。
    pub(crate) fn remove_duplicate_lines(&mut self, env: &Env<'_>) {
        if !self.line_op_ready(env) {
            return;
        }
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let grid = self.unit_grid();
        let units = Units::new(&text, grid.as_deref());
        let ranges = if sel.ranges().iter().all(evo_text::Range::is_empty) {
            std::iter::once(0..text.len_bytes()).collect()
        } else {
            units.cover(self.selected_lines(&sel))
        };
        let (edits, count) = duplicate_edits(&units, &ranges);
        if edits.is_empty() {
            self.info("notice-no-duplicates");
            return;
        }
        let cs = evo_text::ChangeSet::from_edits(&text, Origin::User, edits);
        let after = crate::lineops::map_selection(&sel, &cs);
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
        self.main_mut().history.seal();
        self.notice_info(Message::new("notice-duplicates-removed").arg("count", count as u64));
    }

    /// `search.extract_lines` (v0.6.15。04 §7.3)。条件を尋ねる。
    pub(crate) fn cmd_extract_lines(&mut self) {
        if self.main().is_loading() {
            self.info("notice-loading-readonly");
            return;
        }
        if let Some(r) = self.search_seed() {
            self.search.query.pattern = self.cur_doc().text.slice_to_string(r.as_std());
        }
        self.search.invert = false;
        self.open_input(InputState::new(
            InputKind::Find,
            InputPurpose::ExtractLines,
            vec![Field::new("input-find", self.search.query.pattern.clone())],
        ));
    }

    /// `search.toggle_invert`。
    pub(crate) fn toggle_invert(&mut self) {
        let open = self
            .input
            .as_ref()
            .is_some_and(|i| i.purpose == InputPurpose::ExtractLines);
        if open {
            self.search.invert.toggle();
            self.redraw = true;
        } else {
            self.info("notice-invert-only-extract");
        }
    }

    /// 欄を決めた。条件が正しければ、裏で集める。
    pub(crate) fn extract_accept(&mut self, pattern: String) {
        self.search.query.pattern = pattern;
        let cache_bytes = self.settings.cache_regex_bytes as usize;
        if let Err(e) = self.search.query.compile(cache_bytes) {
            if let Some(i) = self.input.as_mut() {
                i.error = Some(e.0).filter(|e| !e.is_empty());
            }
            return;
        }
        self.search.searcher = None;
        self.remember_search();
        self.input = None;
        let doc = self.main();
        let (id, text) = (doc.id, doc.text.clone());
        let delimiter = doc.table.as_ref().map(|t| t.delimiter());
        // 2行以上の選択があれば、その行だけ
        let sel = self.main_selection();
        let lines = crate::multicursor::line_blocks(&text, &sel);
        let many = lines.iter().map(|(a, b)| b - a + 1).sum::<usize>() > 1;
        let ranges = if many && !sel.ranges().iter().all(evo_text::Range::is_empty) {
            let grid = self.unit_grid();
            Units::new(&text, grid.as_deref()).cover(self.selected_lines(&sel))
        } else {
            Vec::new()
        };
        let spec = ExtractSpec {
            text,
            ranges,
            query: self.search.query.clone(),
            cache_bytes,
            invert: self.search.invert,
            delimiter,
        };
        self.start_job(
            id,
            JobKind::ExtractLines(Box::new(spec)),
            JobPurpose::ExtractLines(delimiter),
        );
    }

    /// 集め終えた。新しいタブに出す。
    pub(crate) fn extracted(
        &mut self,
        from: DocId,
        delimiter: Option<u8>,
        r: Result<Extracted, String>,
        env: &Env<'_>,
    ) {
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                let e = crate::sanitize::sanitize(&e);
                self.warn(Message::new("notice-search-pattern").arg("error", e));
                return;
            }
        };
        if r.count == 0 {
            self.info("notice-extract-none");
            return;
        }
        let Some(src) = self.docs.get(&from) else {
            return;
        };
        let (encoding, bom, eol, mixed) = (src.encoding, src.bom, src.eol, src.eol_mixed);
        self.target = None;
        self.cmd_new(env);
        let doc = self.main_mut();
        (doc.encoding, doc.bom, doc.eol, doc.eol_mixed) = (encoding, bom, eol, mixed);
        let id = doc.id;
        let edit = Edit::new(0..0, r.text);
        let cs = evo_text::ChangeSet::from_edits(&doc.text, Origin::User, [edit]);
        self.apply_change(cs, Selection::point(0), GroupKind::Other, env);
        self.main_mut().history.seal();
        if let Some(d) = delimiter {
            self.table_start(id, d, env);
        }
        self.notice_info(Message::new("notice-extracted").arg("count", r.count as u64));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, pattern: &str, invert: bool, delimiter: Option<u8>) -> (String, usize) {
        let spec = ExtractSpec {
            text: Text::from_str(text),
            ranges: Vec::new(),
            query: SearchQuery {
                pattern: pattern.into(),
                regex: true,
                ..Default::default()
            },
            cache_bytes: 1 << 20,
            invert,
            delimiter,
        };
        let r = extract_lines(&spec, &|| false).unwrap().unwrap();
        (r.text, r.count)
    }

    #[test]
    fn collects_matching_and_other_lines() {
        let t = "ab\r\nc\r\n\r\nAb a\r\nend";
        assert_eq!(run(t, "a", false, None), ("ab\r\nAb a\r\n".into(), 2));
        assert_eq!(run(t, "a", true, None), ("c\r\n\r\nend".into(), 3));
        assert_eq!(run(t, "^$", false, None), ("\r\n".into(), 1));
        assert_eq!(run(t, "^$", true, None).1, 4);
        // 行の終わりと、改行のない最後の行
        assert_eq!(run(t, "d$", false, None), ("end".into(), 1));
        // 行をまたぐ一致は、かかる行をすべて入れる
        assert_eq!(run(t, r"b\nc", false, None), ("ab\r\nc\r\n".into(), 2));
        assert_eq!(run(t, "zz", false, None), (String::new(), 0));
        assert_eq!(run(t, "zz", true, None), (t.into(), 5));
        // 最後の改行の後ろは、行に数えない
        assert_eq!(run("a\n", "^", false, None), ("a\n".into(), 1));
    }

    #[test]
    fn table_uses_records_and_keeps_the_heading() {
        let t = "名前,メモ\n太郎,\"a\nb\"\n花子,c\n";
        assert_eq!(
            run(t, "b", false, Some(b',')),
            ("名前,メモ\n太郎,\"a\nb\"\n".into(), 1)
        );
        assert_eq!(
            run(t, "b", true, Some(b',')),
            ("名前,メモ\n花子,c\n".into(), 1)
        );
        assert_eq!(run(t, "名前", false, Some(b',')).1, 0);
    }

    #[test]
    fn only_the_given_ranges() {
        let text = Text::from_str("a1\na2\na3\na4\n");
        let spec = ExtractSpec {
            text,
            ranges: vec![3..6, 9..12],
            query: SearchQuery {
                pattern: "a".into(),
                ..Default::default()
            },
            cache_bytes: 1 << 20,
            invert: false,
            delimiter: None,
        };
        let r = extract_lines(&spec, &|| false).unwrap().unwrap();
        assert_eq!(r.text, "a2\na4\n");
    }

    fn dedup(s: &str, delim: Option<u8>) -> (String, usize) {
        let mut t = Text::from_str(s);
        let grid = delim.and_then(|d| evo_text::table::split(&t, d, &|| false));
        let units = Units::new(&t, grid.as_deref());
        let whole = 0..t.len_bytes();
        let (edits, n) = duplicate_edits(&units, std::slice::from_ref(&whole));
        evo_text::ChangeSet::from_edits(&t, Origin::User, edits).apply(&mut t);
        (t.to_string_lossless(), n)
    }

    #[test]
    fn removes_later_duplicates() {
        assert_eq!(dedup("a\nb\na\n", None), ("a\nb\n".into(), 1));
        // 改行のない最後の行
        assert_eq!(dedup("a\r\nb\r\na", None), ("a\r\nb".into(), 1));
        assert_eq!(dedup("a\r\nb\r\na\r\nb\r\na", None), ("a\r\nb".into(), 3));
        assert_eq!(dedup("a\na", None), ("a".into(), 1));
        // 改行の種類が違っても、中身が同じなら重複
        assert_eq!(dedup("a\r\na\nb", None), ("a\r\nb".into(), 1));
        // 空の行は消さない。行末の空白は区別する
        assert_eq!(dedup("a\n\nb\n\na \n", None), ("a\n\nb\n\na \n".into(), 0));
        assert_eq!(dedup("", None), (String::new(), 0));
    }

    #[test]
    fn removes_duplicate_records() {
        let t = "a,\"x\ny\"\nb\na,\"x\ny\"\ny\"\n";
        assert_eq!(dedup(t, Some(b',')), ("a,\"x\ny\"\nb\ny\"\n".into(), 1));
    }
}

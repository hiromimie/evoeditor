//! 行番号で移動と行の操作 (04 §2.1。ADR-0062)。

use std::borrow::Cow;

use evo_text::layout::Measure as _;
use evo_text::{ChangeSet, Edit, LineSpan, Origin, Range, Reader, Selection, Text};
use evo_ui::{InputKind, Message, Value};

use crate::core::{Core, Env};
use crate::history::GroupKind;
use crate::multicursor::line_blocks;
use crate::ui::{Field, InputPurpose, InputState};

/// 言語のコメントの記号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Comment {
    /// 行コメント
    Line(&'static str),
    /// 1行ずつ囲む
    Block(&'static str, &'static str),
}

/// 言語 (04 §9.1) のコメントの記号。コメントのない言語は `None`。
pub(crate) fn comment_for(language: Option<&str>) -> Option<Comment> {
    match language? {
        "rust" | "c" | "cpp" | "csharp" | "javascript" | "typescript" | "tsx" | "go" | "java"
        | "php" => Some(Comment::Line("//")),
        "python" | "yaml" | "toml" | "bash" | "powershell" | "dockerfile" | "makefile"
        | "properties" => Some(Comment::Line("#")),
        "sql" => Some(Comment::Line("--")),
        "ini" => Some(Comment::Line(";")),
        "vb" => Some(Comment::Line("'")),
        "batch" => Some(Comment::Line("REM")),
        "css" => Some(Comment::Block("/*", "*/")),
        "html" | "xml" | "markdown" => Some(Comment::Block("<!--", "-->")),
        _ => None,
    }
}

/// `行` か `行:桁` を読む (1から数える)。
pub(crate) fn parse_line_column(s: &str) -> Option<(usize, Option<usize>)> {
    let s = s.trim();
    let (l, c) = match s.split_once([':', ',']) {
        Some((l, c)) => (l.trim(), Some(c.trim())),
        None => (s, None),
    };
    let line: usize = l.parse().ok().filter(|n| *n > 0)?;
    let col = match c {
        Some(c) if !c.is_empty() => Some(c.parse::<usize>().ok().filter(|n| *n > 0)?),
        _ => None,
    };
    Some((line, col))
}

/// 行の字下げの終わり (バイト)。
fn indent_end(text: &Reader<'_>, line: usize) -> usize {
    let (start, end) = (text.line_start(line), text.line_end(line));
    let mut i = start;
    while i < end && matches!(text.byte(i), b' ' | b'\t') {
        i += 1;
    }
    i
}

/// 行の中身の終わり (後ろの空白を除く)。
fn content_end(text: &Reader<'_>, line: usize) -> usize {
    let (start, end) = (text.line_start(line), text.line_end(line));
    let mut i = end;
    while i > start && matches!(text.byte(i - 1), b' ' | b'\t') {
        i -= 1;
    }
    i
}

/// コメントを切り替える編集。空でない行がなければ `None`。
#[cfg(test)]
pub(crate) fn toggle_comment_edits(
    text: &Text,
    first: usize,
    last: usize,
    c: Comment,
) -> Option<Vec<Edit>> {
    toggle_comment_lines(text, first..=last, c)
}

/// 行の列 (昇順) のコメントを切り替える編集。すべてが注釈なら外し、そうでなければ付ける。
pub(crate) fn toggle_comment_lines(
    text: &Text,
    lines: impl IntoIterator<Item = usize>,
    c: Comment,
) -> Option<Vec<Edit>> {
    let text = &Reader::new(text);
    let lines: Vec<usize> = lines
        .into_iter()
        .filter(|&l| indent_end(text, l) < text.line_end(l))
        .collect();
    if lines.is_empty() {
        return None;
    }
    let (open, close) = match c {
        Comment::Line(o) => (o, None),
        Comment::Block(o, e) => (o, Some(e)),
    };
    let body = |l: usize| text.slice(indent_end(text, l)..content_end(text, l));
    // `REM` は大文字と小文字を区別せず、語として読む (`REMOVE` はコメントでない)
    let word = open.ends_with(|c: char| c.is_ascii_alphabetic());
    let opened = |b: &str| {
        b.get(..open.len())
            .is_some_and(|h| h.eq_ignore_ascii_case(open))
            && !(word && b[open.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    };
    let commented = lines.iter().all(|&l| {
        let b = body(l);
        opened(&b) && close.is_none_or(|e| b.len() >= open.len() + e.len() && b.ends_with(e))
    });
    let mut edits = Vec::new();
    if commented {
        for &l in &lines {
            let s = indent_end(text, l);
            let mut e = s + open.len();
            if e < text.line_end(l) && text.byte(e) == b' ' {
                e += 1;
            }
            if let Some(close) = close {
                let ce = content_end(text, l);
                let mut cs = ce - close.len();
                if cs > e && text.byte(cs - 1) == b' ' {
                    cs -= 1;
                }
                // 開きと閉じが重なるとき (`/**/`) は、まとめて消す
                if cs <= e {
                    edits.push(Edit::new(s..ce, ""));
                    continue;
                }
                edits.push(Edit::new(s..e, ""));
                edits.push(Edit::new(cs..ce, ""));
            } else {
                edits.push(Edit::new(s..e, ""));
            }
        }
    } else {
        let min = lines
            .iter()
            .map(|&l| indent_end(text, l) - text.line_start(l))
            .min()
            .unwrap_or(0);
        for &l in &lines {
            let at = text.line_start(l) + min;
            edits.push(Edit::new(at..at, format!("{open} ")));
            if let Some(close) = close {
                let ce = content_end(text, l);
                edits.push(Edit::new(ce..ce, format!(" {close}")));
            }
        }
    }
    Some(edits)
}

/// 行 (0から) と桁 (書記素。0から) の位置。範囲の外なら最後の行と行の末尾にする。
/// 返すのは、行と位置 (バイト)。
pub(crate) fn char_pos(text: &Text, line: usize, col: Option<usize>) -> (usize, usize) {
    let l = line.min(text.len_lines().saturating_sub(1));
    let start = text.line_start(l);
    let Some(c) = col.filter(|c| *c > 0) else {
        return (l, start);
    };
    let s = text.slice_to_string(start..text.line_end(l));
    let off = evo_text::grapheme_indices(&s)
        .get(c)
        .map_or(s.len(), |(i, _)| *i);
    (l, start + off)
}

/// 位置の、行の中での桁 (書記素。0から)。
fn char_column(text: &Text, pos: usize) -> usize {
    let start = text.line_start(text.line_of(pos));
    evo_text::grapheme_indices(&text.slice_to_string(start..pos)).len()
}

/// 行をつなぐ編集 (04 §2.1.1)。`wide` は全角の文字か。つなぐ次の行がなければ `None`。
fn join_edits(
    text: &Reader<'_>,
    first: usize,
    last: usize,
    wide: &dyn Fn(char) -> bool,
) -> Option<Vec<Edit>> {
    let blank = |l: usize| indent_end(text, l) == text.line_end(l);
    let mut last = last;
    if first == last {
        last += 1;
        // 文書の末尾の空の行とはつながない (最後の改行を消すことになる)
        let end = text.text().len_lines();
        if last >= end || (last + 1 == end && text.line_start(last) == text.line_end(last)) {
            return None;
        }
    }
    let mut edits = Vec::new();
    let mut from = content_end(text, first);
    let mut empty = blank(first);
    for l in first + 1..=last {
        if blank(l) {
            if l == last {
                edits.push(Edit::new(from..text.line_end(l), ""));
            }
            continue;
        }
        let to = indent_end(text, l);
        let both_wide =
            text.char_before(from).is_some_and(wide) && text.char_at(to).is_some_and(wide);
        edits.push(Edit::new(
            from..to,
            if empty || both_wide { "" } else { " " },
        ));
        from = content_end(text, l);
        empty = false;
    }
    Some(edits)
}

/// 行を並べ替えた中身 (04 §2.1.1)。改行は行の場所の側に残す。
fn sorted_block(text: &Text, first: usize, last: usize, descending: bool) -> String {
    let r = Reader::new(text);
    let spans: Vec<LineSpan> = (first..=last).map(|l| r.line(l)).collect();
    // 本文の塊に収まる行は、写さずに並べる
    let mut lines: Vec<Cow<'_, str>> = spans.iter().map(|l| r.slice(l.start..l.end)).collect();
    // UTF-8 のバイト順は、コードポイントの順と同じ
    if descending {
        lines.sort_by(|a, b| b.cmp(a));
    } else {
        lines.sort();
    }
    let size = spans.last().map_or(0, |l| l.next) - spans.first().map_or(0, |l| l.start);
    let mut out = String::with_capacity(size);
    for (l, s) in spans.iter().zip(lines) {
        out.push_str(&s);
        text.push_to(l.end..l.next, &mut out);
    }
    out
}

impl Core {
    /// `cursor.goto_line`。引数がなければ入力欄で尋ねる。
    pub(crate) fn cmd_goto_line(&mut self, args: &Value, env: &Env<'_>) {
        if let Some(line) = args.get("line").and_then(Value::as_i64) {
            let col = args.get("column").and_then(Value::as_i64);
            if line < 1 || col.is_some_and(|c| c < 1) {
                self.notice_info(Message::new("notice-goto-invalid"));
                return;
            }
            self.nav_push();
            self.goto_line_char(line as usize - 1, col.map(|c| c as usize - 1), env);
            return;
        }
        let line = self
            .main()
            .text
            .line_of(self.cur_view().selection.primary().head);
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GotoLine,
            vec![Field::new("input-goto-line", (line + 1).to_string())],
        ));
    }

    /// 入力欄の確定。読めなければ入力欄を閉じずに知らせる。
    pub(crate) fn goto_accept(&mut self, text: &str, env: &Env<'_>) {
        let Some((line, col)) = parse_line_column(text) else {
            if let Some(i) = self.input.as_mut() {
                i.error = Some(crate::sanitize::sanitize(text));
            }
            self.notice_info(Message::new("notice-goto-invalid"));
            return;
        };
        self.input = None;
        self.nav_push();
        self.goto_line_char(line - 1, col.map(|c| c - 1), env);
    }

    /// 行 (0から) と桁 (書記素。0から) へ動かす。範囲の外なら最後の行と行の末尾にする。
    /// 画面の外なら中ほどに出す。
    pub(crate) fn goto_line_char(&mut self, line: usize, col: Option<usize>, env: &Env<'_>) {
        let text = self.main().text.clone();
        let (l, pos) = char_pos(&text, line, col);
        self.cur_view_mut().selection = Selection::point(pos);
        self.reveal_cursors(self.active_view());
        let rows = self.pane().rows as usize;
        if self.wrap_options(self.cur_view()).is_none() && !self.side_by_side() {
            let hidden = self.hidden(self.cur_view());
            let v = self.cur_view_mut();
            let (at, top) = (hidden.index_of(l), hidden.index_of(v.scroll_line));
            if at < top || at >= top + rows.max(1) {
                v.scroll_line = hidden.line_at(at.saturating_sub(rows / 2));
            }
        }
        self.ensure_visible(env);
        self.redraw = true;
    }

    pub(crate) fn line_op_ready(&mut self, env: &Env<'_>) -> bool {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return false;
        }
        // 隠れた行を気づかずに変えない (04 §2.4)
        self.open_selected_folds(env);
        true
    }

    /// `edit.toggle_comment`。選択がかかる行をまとめて切り替える (04 §2.2)。
    pub(crate) fn toggle_comment(&mut self, env: &Env<'_>) {
        if !self.line_op_ready(env) {
            return;
        }
        let lang = self.main().language.map(|l| l.id);
        let Some(c) = comment_for(lang) else {
            self.notice_info(Message::new("notice-no-comment"));
            return;
        };
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let blocks = line_blocks(&text, &sel);
        let lines = blocks.iter().flat_map(|&(f, l)| f..=l);
        let Some(edits) = toggle_comment_lines(&text, lines, c) else {
            return;
        };
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let after = map_selection(&sel, &cs);
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    /// `edit.delete_lines` (v0.6.8)。対象の行を改行ごと消す。
    pub(crate) fn delete_lines(&mut self, env: &Env<'_>) {
        if !self.line_op_ready(env) {
            return;
        }
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let mut edits = Vec::new();
        // (消した後の行、桁、主選択か)
        let mut cursors: Vec<(usize, usize)> = Vec::new();
        let mut primary = 0;
        let mut removed = 0;
        let main = sel.primary();
        let len = text.len_bytes();
        // まとまりも選択も前から並ぶので、選択は1回だけなぞる
        let mut rest = sel.ranges();
        for (first, last) in line_blocks(&text, &sel) {
            let mut start = text.line_start(first);
            let end = text.line_end_with_eol(last);
            if text.line_end(last) == end && first > 0 {
                // 最後の行は、前の行の改行ごと消す
                start = text.line_end(first - 1);
            }
            let inside = |r: &Range| (first..=last).contains(&text.line_of(r.head.min(end)));
            let (block, after) =
                rest.split_at(rest.partition_point(|r| r.start() < end || end == len));
            rest = after;
            let head = if inside(&main) {
                primary = cursors.len();
                main.head
            } else {
                let first = block.iter().find(|r| inside(r));
                first.map_or(start, |r| r.head)
            };
            cursors.push((first - removed, char_column(&text, head)));
            removed += last - first + 1;
            if start < end {
                edits.push(Edit::new(start..end, ""));
            }
        }
        if edits.is_empty() {
            return;
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let mut new = text.clone();
        cs.apply(&mut new);
        let after = Selection::new(
            cursors
                .into_iter()
                .map(|(l, c)| Range::point(char_pos(&new, l, Some(c)).1))
                .collect(),
            primary,
        );
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    /// `edit.join_lines` (v0.6.8)。対象が1行なら、次の行をつなぐ。
    pub(crate) fn join_lines(&mut self, env: &Env<'_>) {
        if !self.line_op_ready(env) {
            return;
        }
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let measure = env.cell_measure(&self.settings);
        let wide = |c: char| measure.width(c.encode_utf8(&mut [0; 4])) == 2;
        let reader = Reader::new(&text);
        let edits: Vec<Edit> = line_blocks(&text, &sel)
            .into_iter()
            .filter_map(|(first, last)| join_edits(&reader, first, last, &wide))
            .flatten()
            .collect();
        if edits.is_empty() {
            return;
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let after = map_selection(&sel, &cs);
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    /// `edit.sort_lines_ascending`、`edit.sort_lines_descending` (v0.6.8)。
    pub(crate) fn sort_lines(&mut self, descending: bool, env: &Env<'_>) {
        if !self.line_op_ready(env) {
            return;
        }
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let blocks = line_blocks(&text, &sel);
        if blocks.iter().all(|(first, last)| first == last) {
            self.notice_info(Message::new("notice-sort-one-line"));
            return;
        }
        let mut edits = Vec::new();
        let mut ranges = Vec::new();
        let mut primary = 0;
        for (first, last) in blocks {
            let range = text.line_start(first)..text.line_end_with_eol(last);
            let new = sorted_block(&text, first, last, descending);
            if !text.slice_eq(range.clone(), &new) {
                edits.push(Edit::new(range.clone(), new));
            }
            if range.start <= sel.primary().start() {
                primary = ranges.len();
            }
            // 長さは変わらない。並べ替えた行を選んだままにする
            ranges.push(Range::new(range.start, range.end));
        }
        if edits.is_empty() {
            return;
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        self.main_mut().history.seal();
        self.apply_change(cs, Selection::new(ranges, primary), GroupKind::Other, env);
    }

    /// `edit.duplicate_lines_down`、`edit.duplicate_lines_up`。行のまとまりごとに写す。
    pub(crate) fn duplicate_lines(&mut self, up: bool, env: &Env<'_>) {
        if !self.line_op_ready(env) {
            return;
        }
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let eol = self.main().eol.as_str();
        // (まとまりの終わり、入れる文字列)
        let mut inserts: Vec<(usize, usize, String)> = Vec::new();
        for (first, last) in line_blocks(&text, &sel) {
            let start = text.line_start(first);
            let end = text.line_end_with_eol(last);
            let block = text.slice_to_string(start..end);
            if block.is_empty() {
                continue; // 文書の末尾の空の行
            }
            // 写しを元のすぐ後ろに入れる。最後の行に改行がなければ、文書の改行を足す
            let insert = if text.line_end(last) == end {
                format!("{eol}{block}")
            } else {
                block
            };
            inserts.push((start, end, insert));
        }
        if inserts.is_empty() {
            return;
        }
        // (まとまりの範囲、それより前の写しの長さの合計、写しの長さ)
        let mut total = 0;
        let blocks: Vec<(usize, usize, usize, usize)> = inserts
            .iter()
            .map(|(start, end, s)| {
                total += s.len();
                (*start, *end, total - s.len(), s.len())
            })
            .collect();
        let edits = inserts
            .into_iter()
            .map(|(_, end, s)| Edit::new(end..end, s));
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        // 選択は、下へ写すなら写しの側へ、上へなら元の位置 (前のまとまりの写しの分だけずれる)
        let shift_of = |x: usize| -> usize {
            match blocks.get(blocks.partition_point(|b| b.1 < x)) {
                Some(&(start, _, before, len)) if !up && start <= x => x + before + len,
                Some(&(_, _, before, _)) => x + before,
                None => x + total,
            }
        };
        let after = Selection::new(
            sel.ranges()
                .iter()
                .map(|r| Range::new(shift_of(r.anchor), shift_of(r.head)))
                .collect(),
            sel.primary_index(),
        );
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    /// `edit.move_lines_up`、`edit.move_lines_down`。行のまとまりごとに動かす。
    /// どれか1つでも動かせなければ (先頭か末尾) 何もしない。
    pub(crate) fn move_lines(&mut self, up: bool, env: &Env<'_>) {
        if !self.line_op_ready(env) {
            return;
        }
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let mut moves = Vec::new();
        for (first, last) in line_blocks(&text, &sel) {
            let Some(m) = move_block(&text, first, last, up) else {
                return;
            };
            moves.push(m);
        }
        let edits = moves
            .iter_mut()
            .map(|(region, new, _, _)| Edit::new(region.clone(), std::mem::take(new)));
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let mv = |x: usize| -> usize {
            let i = moves.partition_point(|m| m.2.end < x);
            let d = moves.get(i).filter(|m| m.2.start <= x).map_or(0, |m| m.3);
            (x as isize + d).max(0) as usize
        };
        let after = Selection::new(
            sel.ranges()
                .iter()
                .map(|r| Range::new(mv(r.anchor), mv(r.head)))
                .collect(),
            sel.primary_index(),
        );
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }
}

/// 変更の後の選択 (範囲の始まりは前に、終わりは後ろに寄せる。カーソルだけなら後ろに)。
pub(crate) fn map_selection(sel: &Selection, cs: &ChangeSet) -> Selection {
    use evo_text::Assoc;
    // 範囲は前から並んでいるので、1つの窓口で前の端から写す (04 §1.3、ADR-0072)
    let mut m = cs.mapper();
    Selection::new(
        sel.ranges()
            .iter()
            .map(|r| {
                if r.is_empty() {
                    Range::point(m.map(r.head, Assoc::After))
                } else if r.anchor <= r.head {
                    let a = m.map(r.anchor, Assoc::Before);
                    Range::new(a, m.map(r.head, Assoc::After))
                } else {
                    let h = m.map(r.head, Assoc::Before);
                    Range::new(m.map(r.anchor, Assoc::After), h)
                }
            })
            .collect(),
        sel.primary_index(),
    )
}

/// 1つの行のまとまりを上か下へ動かす編集 (書き換える範囲、新しい中身、まとまりのバイト範囲、
/// まとまりのずれ)。動かせなければ `None`。
#[allow(clippy::type_complexity)]
fn move_block(
    text: &Text,
    first: usize,
    last: usize,
    up: bool,
) -> Option<(
    std::ops::Range<usize>,
    String,
    std::ops::Range<usize>,
    isize,
)> {
    let n = text.len_lines();
    let bstart = text.line_start(first);
    let bend = text.line_end_with_eol(last);
    let block_has_eol = text.line_end(last) != bend;
    if bstart == bend {
        return None; // 文書の末尾の空の行
    }
    if up {
        if first == 0 {
            return None;
        }
        let ps = text.line_start(first - 1);
        let prev = text.slice_to_string(ps..bstart);
        let prev_content = text.slice_to_string(ps..text.line_end(first - 1));
        let prev_eol = &prev[prev_content.len()..];
        let block = text.slice_to_string(bstart..bend);
        let new = if block_has_eol {
            format!("{block}{prev}")
        } else {
            format!("{block}{prev_eol}{prev_content}")
        };
        Some((ps..bend, new, bstart..bend, -(prev.len() as isize)))
    } else {
        if last + 1 >= n || !block_has_eol {
            return None;
        }
        let ns = bend;
        let ne = text.line_end_with_eol(last + 1);
        if ns == ne {
            return None; // 次は文書の末尾の空の行
        }
        let next = text.slice_to_string(ns..ne);
        let next_content = text.slice_to_string(ns..text.line_end(last + 1));
        let block = text.slice_to_string(bstart..bend);
        let block_content = text.slice_to_string(bstart..text.line_end(last));
        let block_eol = &block[block_content.len()..];
        let new = if next.len() == next_content.len() {
            // 次の行が最後の行で改行がない: 改行の有無は末尾に残す
            format!("{next_content}{block_eol}{block_content}")
        } else {
            format!("{next}{block}")
        };
        let moved = if next.len() == next_content.len() {
            next_content.len() + block_eol.len()
        } else {
            next.len()
        };
        Some((bstart..ne, new, bstart..bend, moved as isize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(s: &str, edits: Vec<Edit>) -> String {
        let t = Text::from_str(s);
        let cs = ChangeSet::from_edits(&t, Origin::User, edits);
        let mut t2 = t.clone();
        cs.apply(&mut t2);
        t2.to_string_lossless()
    }

    #[test]
    fn parse_positions() {
        assert_eq!(parse_line_column("12"), Some((12, None)));
        assert_eq!(parse_line_column(" 3:7 "), Some((3, Some(7))));
        assert_eq!(parse_line_column("3,"), Some((3, None)));
        assert_eq!(parse_line_column("0"), None);
        assert_eq!(parse_line_column("x"), None);
        assert_eq!(parse_line_column("2:0"), None);
    }

    #[test]
    fn line_comments_toggle() {
        let s = "fn a() {\n    x();\n\n  y();\n}\n";
        let t = Text::from_str(s);
        let e = toggle_comment_edits(&t, 1, 3, Comment::Line("//")).unwrap();
        let c = apply(s, e);
        assert_eq!(c, "fn a() {\n  //   x();\n\n  // y();\n}\n");
        let t = Text::from_str(&c);
        let e = toggle_comment_edits(&t, 1, 3, Comment::Line("//")).unwrap();
        assert_eq!(apply(&c, e), s);
        // 一部だけコメントなら付ける
        let s = "# a\nb\n";
        let t = Text::from_str(s);
        let e = toggle_comment_edits(&t, 0, 1, Comment::Line("#")).unwrap();
        assert_eq!(apply(s, e), "# # a\n# b\n");
        // 空の行だけなら何もしない
        assert!(toggle_comment_edits(&Text::from_str("\n\n"), 0, 1, Comment::Line("#")).is_none());
    }

    #[test]
    fn block_comments_toggle() {
        let s = "<p>a</p>  \n";
        let t = Text::from_str(s);
        let e = toggle_comment_edits(&t, 0, 0, Comment::Block("<!--", "-->")).unwrap();
        let c = apply(s, e);
        assert_eq!(c, "<!-- <p>a</p> -->  \n");
        let t = Text::from_str(&c);
        let e = toggle_comment_edits(&t, 0, 0, Comment::Block("<!--", "-->")).unwrap();
        assert_eq!(apply(&c, e), s);
        let t = Text::from_str("/**/\n");
        let e = toggle_comment_edits(&t, 0, 0, Comment::Block("/*", "*/")).unwrap();
        assert_eq!(apply("/**/\n", e), "\n");
    }

    #[test]
    fn languages_have_comments() {
        assert_eq!(comment_for(Some("rust")), Some(Comment::Line("//")));
        assert_eq!(comment_for(Some("toml")), Some(Comment::Line("#")));
        assert_eq!(comment_for(Some("json")), None);
        assert_eq!(comment_for(None), None);
    }
}

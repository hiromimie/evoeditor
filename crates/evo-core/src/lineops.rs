//! 行番号で移動と行の操作 (04 §2.1。ADR-0062)。

use evo_text::{ChangeSet, Edit, Origin, Range, Selection, Text};
use evo_ui::{InputKind, Message, Value};

use crate::core::{Core, Env};
use crate::history::GroupKind;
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
        "rust" | "c" | "cpp" | "csharp" | "javascript" | "typescript" | "tsx" => {
            Some(Comment::Line("//"))
        }
        "python" | "yaml" | "toml" | "bash" | "powershell" => Some(Comment::Line("#")),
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

/// 対象の行 (04 §2.1)。選択の終わりが行の頭なら、その行を含めない。
fn target_lines(text: &Text, sel: Range) -> (usize, usize) {
    let first = text.line_of(sel.start());
    let mut last = text.line_of(sel.end());
    if last > first && sel.end() == text.line_start(last) {
        last -= 1;
    }
    (first, last)
}

/// 行の字下げの終わり (バイト)。
fn indent_end(text: &Text, line: usize) -> usize {
    let (start, end) = (text.line_start(line), text.line_end(line));
    let mut i = start;
    while i < end && matches!(text.byte(i), b' ' | b'\t') {
        i += 1;
    }
    i
}

/// 行の中身の終わり (後ろの空白を除く)。
fn content_end(text: &Text, line: usize) -> usize {
    let (start, end) = (text.line_start(line), text.line_end(line));
    let mut i = end;
    while i > start && matches!(text.byte(i - 1), b' ' | b'\t') {
        i -= 1;
    }
    i
}

/// コメントを切り替える編集。空でない行がなければ `None`。
pub(crate) fn toggle_comment_edits(
    text: &Text,
    first: usize,
    last: usize,
    c: Comment,
) -> Option<Vec<Edit>> {
    let lines: Vec<usize> = (first..=last)
        .filter(|&l| indent_end(text, l) < text.line_end(l))
        .collect();
    if lines.is_empty() {
        return None;
    }
    let (open, close) = match c {
        Comment::Line(o) => (o, None),
        Comment::Block(o, e) => (o, Some(e)),
    };
    let body = |l: usize| text.slice_to_string(indent_end(text, l)..content_end(text, l));
    let commented = lines.iter().all(|&l| {
        let b = body(l);
        b.starts_with(open)
            && close.is_none_or(|e| b.len() >= open.len() + e.len() && b.ends_with(e))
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

impl Core {
    /// `cursor.goto_line`。引数がなければ入力欄で尋ねる。
    pub(crate) fn cmd_goto_line(&mut self, args: &Value, env: &Env<'_>) {
        if let Some(line) = args.get("line").and_then(Value::as_i64) {
            let col = args.get("column").and_then(Value::as_i64);
            if line < 1 || col.is_some_and(|c| c < 1) {
                self.notice_info(Message::new("notice-goto-invalid"));
                return;
            }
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
        self.goto_line_char(line - 1, col.map(|c| c - 1), env);
    }

    /// 行 (0から) と桁 (書記素。0から) へ動かす。範囲の外なら最後の行と行の末尾にする。
    /// 画面の外なら中ほどに出す。
    pub(crate) fn goto_line_char(&mut self, line: usize, col: Option<usize>, env: &Env<'_>) {
        let text = self.main().text.clone();
        let l = line.min(text.len_lines().saturating_sub(1));
        let start = text.line_start(l);
        let end = text.line_end(l);
        let s = text.slice_to_string(start..end);
        let off = match col {
            None => 0,
            Some(c) => evo_text::grapheme_indices(&s)
                .get(c)
                .map_or(s.len(), |(i, _)| *i),
        };
        self.cur_view_mut().selection = Selection::point(start + off);
        let rows = self.pane().rows as usize;
        if self.wrap_options(self.cur_view()).is_none() && !self.side_by_side() {
            let v = self.cur_view_mut();
            if l < v.scroll_line || l >= v.scroll_line + rows.max(1) {
                v.scroll_line = l.saturating_sub(rows / 2);
            }
        }
        self.ensure_visible(env);
        self.redraw = true;
    }

    fn line_op_ready(&mut self) -> bool {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return false;
        }
        true
    }

    /// `edit.toggle_comment`。
    pub(crate) fn toggle_comment(&mut self, env: &Env<'_>) {
        if !self.line_op_ready() {
            return;
        }
        let lang = self.main().language.map(|l| l.id);
        let Some(c) = comment_for(lang) else {
            self.notice_info(Message::new("notice-no-comment"));
            return;
        };
        let text = self.main().text.clone();
        let p = self.cur_view().selection.primary();
        let (first, last) = target_lines(&text, p);
        let Some(edits) = toggle_comment_edits(&text, first, last, c) else {
            return;
        };
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let after = Selection::single(Range::new(
            cs.map_pos(p.anchor, evo_text::Assoc::Before),
            cs.map_pos(p.head, evo_text::Assoc::After),
        ));
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    /// `edit.duplicate_lines_down`、`edit.duplicate_lines_up`。
    pub(crate) fn duplicate_lines(&mut self, up: bool, env: &Env<'_>) {
        if !self.line_op_ready() {
            return;
        }
        let text = self.main().text.clone();
        let p = self.cur_view().selection.primary();
        let (first, last) = target_lines(&text, p);
        let start = text.line_start(first);
        let end = text.line_end_with_eol(last);
        let block = text.slice_to_string(start..end);
        if block.is_empty() {
            return; // 文書の末尾の空の行
        }
        // 写しを元のすぐ後ろに入れる。最後の行に改行がなければ、文書の改行を足す
        let (at, insert) = if text.line_end(last) == end {
            let eol = self.main().eol.as_str();
            (end, format!("{eol}{block}"))
        } else {
            (end, block)
        };
        let shift = if up { 0 } else { insert.len() };
        let cs = ChangeSet::from_edits(&text, Origin::User, vec![Edit::new(at..at, insert)]);
        let after = Selection::single(Range::new(p.anchor + shift, p.head + shift));
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    /// `edit.move_lines_up`、`edit.move_lines_down`。
    pub(crate) fn move_lines(&mut self, up: bool, env: &Env<'_>) {
        if !self.line_op_ready() {
            return;
        }
        let text = self.main().text.clone();
        let p = self.cur_view().selection.primary();
        let (first, last) = target_lines(&text, p);
        let n = text.len_lines();
        let bstart = text.line_start(first);
        let bend = text.line_end_with_eol(last);
        let block_has_eol = text.line_end(last) != bend;
        if bstart == bend {
            return; // 文書の末尾の空の行
        }
        let (region, new, delta): (std::ops::Range<usize>, String, isize) = if up {
            if first == 0 {
                return;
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
            (ps..bend, new, -(prev.len() as isize))
        } else {
            if last + 1 >= n || !block_has_eol {
                return;
            }
            let ns = bend;
            let ne = text.line_end_with_eol(last + 1);
            if ns == ne {
                return; // 次は文書の末尾の空の行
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
            (bstart..ne, new, moved as isize)
        };
        let cs = ChangeSet::from_edits(&text, Origin::User, vec![Edit::new(region, new)]);
        let mv = |x: usize| (x as isize + delta).max(0) as usize;
        let after = Selection::single(Range::new(mv(p.anchor), mv(p.head)));
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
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

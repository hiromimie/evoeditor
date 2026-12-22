//! 文字を調べる、変える、保存できない文字を示す (ADR-0064。v0.4.7)。

use evo_text::{ChangeSet, Edit, Origin, Range, Selection, Text};
use evo_ui::Message;

use crate::core::{Core, Env};
use crate::encoding::{StreamEncoder, TextEncoding};
use crate::fold::Convert;
use crate::history::GroupKind;

/// 保存できない文字を示す文字コードか (UTF-8 と UTF-16 はどの文字も表せる)。
pub(crate) fn may_be_unencodable(enc: TextEncoding) -> bool {
    matches!(enc, TextEncoding::Legacy(_))
}

/// `s` が文字コードで表せないか。
pub(crate) fn is_unencodable(enc: TextEncoding, s: &str) -> bool {
    !s.is_ascii() && crate::encoding::find_unencodable(enc, s).is_some()
}

/// 本文の `from` から後ろ、終わりまで行ったら頭から `from` まで、表せない最初の文字の位置。
pub fn find_unencodable_from(
    text: &Text,
    enc: TextEncoding,
    from: usize,
    cancelled: &dyn Fn() -> bool,
) -> Option<usize> {
    let from = from.min(text.len_bytes());
    for range in [from..text.len_bytes(), 0..from] {
        let mut e = StreamEncoder::new(enc);
        let mut sink = Vec::new();
        let mut at = range.start;
        for chunk in text.chunks(range.clone()) {
            if cancelled() {
                return None;
            }
            sink.clear();
            if let Err(i) = e.encode(chunk, false, &mut sink) {
                return Some(at + i);
            }
            at += chunk.len();
        }
    }
    None
}

/// 数えた文字数 (04 §2.1.1)。改行は数えない。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CharCount {
    /// 文字数 (書記素)
    pub chars: u64,
    /// 空白を除いた文字数
    pub solid: u64,
    /// 行数
    pub lines: u64,
}

/// 文書全体と、選んだ範囲の文字数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CharReport {
    /// 文書全体
    pub total: CharCount,
    /// 選んだ範囲 (選んでいなければ `None`)
    pub selected: Option<CharCount>,
}

/// 一度に取り出して数える大きさ (とても長い行で、写しを大きくしない)。
const COUNT_CHUNK: usize = 64 * 1024;

fn count_range(
    text: &Text,
    range: std::ops::Range<usize>,
    out: &mut CharCount,
    cancelled: &dyn Fn() -> bool,
) {
    let mut line = text.line_of(range.start);
    let mut at = range.start;
    while at < range.end && !cancelled() {
        let end = text.line_end(line).min(range.end);
        while at < end {
            let mut to = end.min(at + COUNT_CHUNK);
            if to < end {
                to = crate::core::snap(text, to);
                if !evo_text::is_grapheme_boundary(text, to) {
                    to = evo_text::prev_grapheme_boundary(text, to);
                }
                if to <= at {
                    to = end;
                }
            }
            let s = text.slice_to_string(at..to);
            if s.is_ascii() {
                out.chars += s.len() as u64;
                out.solid += s.bytes().filter(|b| !b.is_ascii_whitespace()).count() as u64;
            } else {
                for (_, g) in evo_text::grapheme_indices(&s) {
                    out.chars += 1;
                    out.solid += u64::from(!g.chars().all(char::is_whitespace));
                }
            }
            at = to;
        }
        line += 1;
        at = text
            .line_start(line.min(text.len_lines().saturating_sub(1)))
            .max(at);
        if line >= text.len_lines() {
            break;
        }
    }
}

/// 文書全体と、選んだ範囲 `ranges` の文字数を数える。
pub fn count_chars(
    text: &Text,
    ranges: &[std::ops::Range<usize>],
    cancelled: &dyn Fn() -> bool,
) -> CharReport {
    let mut total = CharCount {
        lines: text.len_lines() as u64,
        ..CharCount::default()
    };
    count_range(text, 0..text.len_bytes(), &mut total, cancelled);
    let selected = (!ranges.is_empty()).then(|| {
        let mut c = CharCount::default();
        for r in ranges {
            count_range(text, r.clone(), &mut c, cancelled);
        }
        let sel = Selection::new(
            ranges.iter().map(|r| Range::new(r.start, r.end)).collect(),
            0,
        );
        c.lines = crate::multicursor::line_blocks(text, &sel)
            .iter()
            .map(|(a, b)| (b - a + 1) as u64)
            .sum();
        c
    });
    CharReport { total, selected }
}

impl Core {
    /// `view.count_characters`。文書全体と選んだ範囲の文字数を、ジョブで数える。
    pub(crate) fn count_characters(&mut self) {
        let doc = self.cur_doc();
        let (id, text) = (doc.id, doc.text.clone());
        let ranges = self
            .cur_view()
            .selection
            .ranges()
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| r.as_std())
            .collect();
        self.start_job(
            id,
            crate::jobs::JobKind::CountChars { text, ranges },
            crate::core::JobPurpose::CountChars,
        );
    }

    pub(crate) fn counted_chars(&mut self, r: CharReport) {
        let mut m = Message::new(if r.selected.is_some() {
            "notice-char-count-selection"
        } else {
            "notice-char-count"
        })
        .arg("chars", r.total.chars)
        .arg("solid", r.total.solid)
        .arg("lines", r.total.lines);
        if let Some(s) = r.selected {
            m = m
                .arg("sel-chars", s.chars)
                .arg("sel-solid", s.solid)
                .arg("sel-lines", s.lines);
        }
        self.notice_info(m);
    }

    /// `view.char_info`。カーソル位置の書記素の情報を知らせる。
    pub(crate) fn char_info(&mut self, env: &Env<'_>) {
        let text = self.main().text.clone();
        // 選んでいれば、選んだ範囲の最初の文字
        let p = self.cur_view().selection.primary();
        let head = if p.is_empty() { p.head } else { p.start() };
        let l = text.line_of(head);
        let (start, end) = (text.line_start(l), text.line_end(l));
        let line = text.slice_to_string(start..end);
        let Some((_, g)) = evo_text::grapheme_indices(&line)
            .into_iter()
            .find(|(i, g)| start + i + g.len() > head)
        else {
            self.notice_info(Message::new("notice-char-info-none"));
            return;
        };
        let codes: Vec<String> = g.chars().map(|c| format!("U+{:04X}", c as u32)).collect();
        let enc = self.main().encoding;
        let width = env.layout.measure().width(g) as u64;
        let shown = crate::sanitize::sanitize(g);
        let mut bytes = Vec::new();
        let m = if StreamEncoder::new(enc).encode(g, true, &mut bytes).is_ok() {
            let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
            Message::new("notice-char-info").arg("bytes", hex.join(" "))
        } else {
            Message::new("notice-char-info-unencodable")
        };
        self.notice_info(
            m.arg("char", shown)
                .arg("codes", codes.join(" "))
                .arg("encoding", enc.name())
                .arg("width", width),
        );
    }

    /// `edit.to_halfwidth` などの文字の変換。選んだ範囲だけを変える (選択ごと。04 §2.2)。
    pub(crate) fn convert_selection(&mut self, kind: Convert, env: &Env<'_>) {
        if self
            .cur_view()
            .selection
            .ranges()
            .iter()
            .all(|r| r.is_empty())
        {
            self.notice_info(Message::new("notice-convert-no-selection"));
            return;
        }
        if self.cur_view().source.is_some() {
            // 差分のビュー: 元の文書へ写して変える
            self.diff_edit(env, false, |c| c.convert_ranges(kind, env));
            return;
        }
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        self.convert_ranges(kind, env);
    }

    fn convert_ranges(&mut self, kind: Convert, env: &Env<'_>) {
        let text = self.main().text.clone();
        let sel = self.cur_view().selection.clone();
        let mut edits = Vec::new();
        let mut ranges = Vec::new();
        let mut delta: isize = 0;
        for r in sel.ranges() {
            let start = (r.start() as isize + delta) as usize;
            if r.is_empty() {
                ranges.push(Range::point(start));
                continue;
            }
            let s = text.slice_to_string(r.start()..r.end());
            let to = crate::fold::convert(&s, kind);
            let len = to.len();
            delta += len as isize - s.len() as isize;
            if to != s {
                edits.push(Edit::new(r.start()..r.end(), to));
            }
            // 変えた範囲を選んだままにする (向きも保つ)
            ranges.push(if r.anchor <= r.head {
                Range::new(start, start + len)
            } else {
                Range::new(start + len, start)
            });
        }
        if edits.is_empty() {
            return;
        }
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let after = Selection::new(ranges, sel.primary_index());
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
    }

    /// `search.next_unencodable`。カーソルの後ろの次の表せない文字を、ジョブで探す。
    pub(crate) fn next_unencodable(&mut self) {
        let enc = self.main().encoding;
        if !may_be_unencodable(enc) {
            self.notice_info(Message::new("notice-unencodable-none").arg("encoding", enc.name()));
            return;
        }
        let id = self.main_id();
        let text = self.main().text.clone();
        let p = self.cur_view().selection.primary();
        // 今の位置の文字が表せなければ、その次から探す
        let from = if p.is_empty() { p.head } else { p.end() };
        let from = crate::core::snap(&text, (from + 1).min(text.len_bytes()));
        let view = self.active_view();
        let version = self.main().version;
        self.start_job(
            id,
            crate::jobs::JobKind::FindUnencodable {
                text,
                encoding: enc,
                from,
            },
            crate::core::JobPurpose::Unencodable(view, version),
        );
    }

    /// 探した結果を受ける。
    pub(crate) fn unencodable_found(
        &mut self,
        view: evo_ui::ViewId,
        version: u64,
        at: Option<usize>,
        env: &Env<'_>,
    ) {
        let Some(doc) = self.views.get(&view).map(|v| v.doc) else {
            return;
        };
        if self.docs.get(&doc).is_none_or(|d| d.version != version) || self.active_view() != view {
            return;
        }
        let Some(at) = at else {
            let enc = self.main().encoding;
            self.notice_info(Message::new("notice-unencodable-none").arg("encoding", enc.name()));
            return;
        };
        let text = self.main().text.clone();
        let end =
            evo_text::grapheme_indices(&text.slice_to_string(at..text.len_bytes().min(at + 64)))
                .first()
                .map_or(at, |(_, g)| at + g.len());
        self.cur_view_mut().selection = Selection::single(Range::new(at, end));
        self.ensure_visible(env);
        self.redraw = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_unencodable_after_position_and_wraps() {
        let sjis = TextEncoding::from_label("shift_jis").unwrap();
        let text = Text::from_str("a😀b髙c");
        assert!(is_unencodable(sjis, "😀"));
        assert!(!is_unencodable(sjis, "あ"));
        assert_eq!(find_unencodable_from(&text, sjis, 0, &|| false), Some(1));
        // 後ろになければ頭から探す
        assert_eq!(find_unencodable_from(&text, sjis, 6, &|| false), Some(1));
        assert_eq!(
            find_unencodable_from(&Text::from_str("abc"), sjis, 1, &|| false),
            None
        );
    }
}

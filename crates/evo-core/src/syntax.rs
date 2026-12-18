//! 構文の色付けの Core の側 (04 §9)。
//!
//! 解析と色の計算は evo-syntax のスレッドが行う。Core は文書ごとに、届いた色の範囲を持ち、
//! 編集に合わせてずらし、見えている範囲が変わったら依頼を出す。

use std::ops::Range;

use evo_text::{ChangeSet, Op};
use evo_ui::{Message, Value};

use crate::core::Core;
use crate::document::Document;
use crate::jobs::{DocId, ServiceEffect, SyntaxRequest, SyntaxResult, SyntaxSpan};

/// 見えている範囲の前後に、何画面分の色を求めるか (04 §9.2)。
const MARGIN_SCREENS: usize = 2;

/// 1回に色を求める範囲の上限 (バイト)。
const MAX_RANGE_BYTES: usize = 1024 * 1024;
/// 構文の木で色を付ける文書の大きさの上限。構文の木は本文の数十倍になるので、大きいファイルの
/// 上限 (ADR-0033) より小さくする (ADR-0055)。超えた文書は簡易の色付けにする (04 §9.5、ADR-0058)。
pub(crate) const SYNTAX_MAX_BYTES: usize = 2 * 1024 * 1024;

/// スレッドに送った本文の版。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sent {
    version: u64,
    epoch: u64,
    language: &'static str,
    lite: bool,
}

/// 文書ごとの色付けの状態。
#[derive(Debug, Clone, Default)]
pub(crate) struct SyntaxState {
    /// 色の付いた範囲 (今の版の位置。重ならず、前から順)
    pub spans: Vec<SyntaxSpan>,
    /// 色を求め終えた範囲 (今の版の位置)
    covered: Range<usize>,
    /// 依頼して結果を待っている範囲 (今の版の位置)
    pending: Option<Range<usize>>,
    /// スレッドが持っている本文の版
    sent: Option<Sent>,
    /// 解析を時間の上限で打ち切った (言語か本文を丸ごと変えるまで、色を付けない)
    pub timed_out: bool,
    /// 大きすぎて色を付けない (ADR-0033 の 10MB。読み込みのときと、編集で超えたときに決める)
    pub too_large: bool,
    /// 読み込んだときに 1行 10万バイトを超える行があった (ADR-0033)。構文の木では色を付けない。
    /// 簡易の色付けでは、その行だけ色を付けない (04 §9.5)
    pub long_lines: bool,
    /// 簡易の色付けにした (2MB を超えた。開き直すか言語を選び直すまで続ける。04 §9.5)
    pub lite: bool,
}

impl SyntaxState {
    /// 本文の変更に合わせて、色と範囲をずらす。
    pub(crate) fn map(&mut self, cs: &ChangeSet) {
        map_spans(&mut self.spans, cs);
        self.covered = map_range(&self.covered, cs);
        if let Some(p) = self.pending.as_mut() {
            *p = map_range(p, cs);
        }
    }

    /// スレッドが木を持っているか。
    pub(crate) fn is_sent(&self) -> bool {
        self.sent.is_some()
    }

    /// 色を捨てる (本文を丸ごと差し替えた)。
    pub(crate) fn clear(&mut self) {
        self.spans.clear();
        self.covered = 0..0;
        self.pending = None;
    }
}

fn map_range(r: &Range<usize>, cs: &ChangeSet) -> Range<usize> {
    let s = cs.map_pos(r.start, evo_text::Assoc::Before);
    let e = cs.map_pos(r.end, evo_text::Assoc::After);
    s..e.max(s)
}

/// 前から順に並んだ範囲を、変更セットに合わせて1回の走査でずらす。
/// 消された範囲と、空になった範囲は除く。範囲の中への挿入は範囲を広げる。
pub(crate) fn map_spans(spans: &mut Vec<SyntaxSpan>, cs: &ChangeSet) {
    if spans.is_empty() || cs.is_identity() {
        return;
    }
    let ops = cs.ops();
    // (元の位置, 新しい位置) を前から進める
    let mut i = 0;
    let mut old = 0;
    let mut new = 0;
    // `pos` を写す。`after` が真なら、その位置への挿入の後ろへ寄せる
    let mut map = |pos: usize, after: bool| -> usize {
        loop {
            let Some(op) = ops.get(i) else {
                return new + (pos - old);
            };
            match op {
                Op::Retain(n) => {
                    if pos < old + n {
                        return new + (pos - old);
                    }
                    old += n;
                    new += n;
                }
                Op::Delete(s) => {
                    if pos < old + s.len() {
                        return new;
                    }
                    old += s.len();
                }
                Op::Insert(s) => {
                    if pos == old && !after {
                        return new;
                    }
                    new += s.len();
                }
            }
            i += 1;
        }
    };
    let mut out = Vec::with_capacity(spans.len());
    for sp in spans.drain(..) {
        let s = map(sp.range.start, true);
        let e = map(sp.range.end, false);
        if s < e {
            out.push(SyntaxSpan {
                range: s..e,
                name: sp.name,
            });
        }
    }
    *spans = out;
}

impl Core {
    /// 文書に色を付けるなら、その言語の名前と、簡易の色付けにするか (04 §9.3、§9.5)。
    fn syntax_language(&self, d: &Document) -> Option<(&'static str, bool)> {
        let lang = d.language?;
        let len = d.text.len_bytes();
        let ok = self.settings.syntax_enabled
            && !d.syntax.too_large
            && !d.syntax.timed_out
            && !d.is_loading()
            && !d.is_diff()
            && len <= crate::LARGE_FILE_BYTES;
        if !ok {
            return None;
        }
        let lite = d.syntax.lite || len > SYNTAX_MAX_BYTES;
        if !lite && d.syntax.long_lines {
            return None;
        }
        Some((lang.id, lite))
    }

    /// 状態表示の言語 (表示名と、打ち切ったか)。色を付けていなければ `None` (05 §7.3)。
    /// 簡易の色付けなら、名前の後に「(簡易)」を付ける (境界型を変えないため、名前の文字列に入れる)。
    pub(crate) fn syntax_status(&self, d: &Document) -> Option<(String, bool)> {
        let lang = d.language?;
        if d.syntax.timed_out {
            return Some((lang.label.to_string(), true));
        }
        let (_, lite) = self.syntax_language(d)?;
        if !lite {
            return Some((lang.label.to_string(), false));
        }
        let mark = match self.settings.ui_language {
            crate::settings::UiLanguage::En => "basic",
            _ => "簡易",
        };
        Some((format!("{} ({mark})", lang.label), false))
    }

    /// 文書を見せているビューの、見えている行の範囲と、前後に広げた範囲 (バイト)。
    fn syntax_interest(&self, doc: DocId) -> Option<(Range<usize>, Range<usize>)> {
        let d = self.docs.get(&doc)?;
        let text = &d.text;
        let last = text.len_lines().saturating_sub(1);
        let mut need: Option<Range<usize>> = None;
        let mut want: Option<Range<usize>> = None;
        for p in self.panes.values() {
            let Some(v) = self.views.get(&p.active_view()) else {
                continue;
            };
            if v.doc != doc {
                continue;
            }
            let rows = (p.rows as usize).max(1);
            let first = v.scroll_line.min(last);
            let end = (first + rows).min(last);
            let n = text.line_start(first)..text.line_end_with_eol(end);
            let wf = first.saturating_sub(rows * MARGIN_SCREENS);
            let we = (end + rows * MARGIN_SCREENS).min(last);
            let mut w = text.line_start(wf)..text.line_end_with_eol(we);
            if w.len() > MAX_RANGE_BYTES {
                // 見えている範囲を中心に縮める
                let half = MAX_RANGE_BYTES / 2;
                let mid = n.start + n.len() / 2;
                w = mid.saturating_sub(half).max(w.start)..(mid + half).min(w.end);
                w = w.start.min(n.start)..w.end.max(n.end);
            }
            need = Some(match need {
                Some(r) => r.start.min(n.start)..r.end.max(n.end),
                None => n,
            });
            want = Some(match want {
                Some(r) => r.start.min(w.start)..r.end.max(w.end),
                None => w,
            });
        }
        Some((need?, want?))
    }

    /// 色付けのスレッドへの依頼を出す (入力を1つ処理した後に呼ぶ)。
    pub(crate) fn sync_syntax(&mut self) {
        let ids: Vec<DocId> = self.docs.keys().copied().collect();
        for id in ids {
            // 編集で大きさの境目を越えたら、そこで切り替える (04 §9.5)
            let d = &self.docs[&id];
            let len = d.text.len_bytes();
            if d.language.is_some() && !d.is_loading() {
                let st = &mut self.docs.get_mut(&id).expect("文書がある").syntax;
                if len > crate::LARGE_FILE_BYTES {
                    st.too_large = true;
                } else if len > SYNTAX_MAX_BYTES {
                    st.lite = true;
                }
            }
            let d = &self.docs[&id];
            let Some((language, lite)) = self.syntax_language(d) else {
                if d.syntax.sent.is_some() || !d.syntax.spans.is_empty() {
                    let st = &mut self.docs.get_mut(&id).expect("文書がある").syntax;
                    let was_sent = st.sent.take().is_some();
                    st.clear();
                    if was_sent {
                        self.emit(ServiceEffect::Syntax(SyntaxRequest::Close(id)));
                    }
                    self.redraw = true;
                }
                continue;
            };
            let Some((need, want)) = self.syntax_interest(id) else {
                // 見えていない文書の木は捨てる (木は本文の数十倍の大きさになる。ADR-0039)。
                // 色は残し、前に出したときに全体を解析し直す。簡易の色付けは目印だけなので残す
                let st = &mut self.docs.get_mut(&id).expect("文書がある").syntax;
                if st.sent.is_some_and(|s| !s.lite) && st.sent.take().is_some() {
                    st.pending = None;
                    self.emit(ServiceEffect::Syntax(SyntaxRequest::Close(id)));
                }
                continue;
            };
            let d = &self.docs[&id];
            let st = &d.syntax;
            let cur = Sent {
                version: d.version,
                epoch: d.text_epoch,
                language,
                lite,
            };
            let inside = |r: &Range<usize>| r.start <= need.start && need.end <= r.end;
            let fresh = st.sent == Some(cur);
            if fresh && (inside(&st.covered) || st.pending.as_ref().is_some_and(inside)) {
                continue;
            }
            // 前に送った版からの変更 (同じ言語で、本文を丸ごと差し替えていなければ)
            let changes = match st.sent {
                Some(s) if s.epoch == cur.epoch && s.language == language && s.lite == lite => d
                    .changes_since(s.version)
                    .map(|cs| cs.into_iter().cloned().reduce(|a, b| a.compose(&b))),
                _ => None,
            };
            let changes = match changes {
                Some(Some(cs)) => Some(cs),
                Some(None) => Some(ChangeSet::identity(
                    d.text.len_bytes(),
                    evo_text::Origin::User,
                )),
                None => None,
            };
            let req = SyntaxRequest::Update {
                doc: id,
                version: d.version,
                language,
                text: d.text.clone(),
                changes,
                range: want.clone(),
                lite,
            };
            let st = &mut self.docs.get_mut(&id).expect("文書がある").syntax;
            st.sent = Some(cur);
            st.pending = Some(want);
            self.emit(ServiceEffect::Syntax(req));
        }
    }

    /// 色付けの結果を受ける。
    pub(crate) fn syntax_done(&mut self, r: SyntaxResult) {
        let Some(d) = self.docs.get_mut(&r.doc) else {
            return;
        };
        if d.syntax.sent.is_none() {
            return; // 色を付けなくなったか、木を捨てた
        }
        if r.timed_out {
            d.syntax.timed_out = true;
            d.syntax.clear();
            d.syntax.sent = None;
            self.emit(ServiceEffect::Syntax(SyntaxRequest::Close(r.doc)));
            self.notify(evo_ui::Notice::warning(Message::new(
                "notice-syntax-timeout",
            )));
            return;
        }
        let Some(cs) = d.changes_since(r.version) else {
            return; // 写せないほど古い
        };
        let cs: Vec<ChangeSet> = cs.into_iter().cloned().collect();
        let mut spans = r.spans;
        let mut range = r.range;
        for c in &cs {
            map_spans(&mut spans, c);
            range = map_range(&range, c);
        }
        let latest = d.syntax.sent.is_some_and(|s| s.version == r.version);
        d.syntax.spans = spans;
        d.syntax.covered = range;
        if latest {
            d.syntax.pending = None;
        }
        self.redraw = true;
    }

    /// `view.set_language`: 文書の言語を利用者が選ぶ (04 §9.1)。`none` で色を付けない。
    pub(crate) fn cmd_set_language(&mut self, args: &Value) {
        let Some(name) = args.get("language").and_then(Value::as_str) else {
            return;
        };
        let lang = if name == "none" {
            None
        } else {
            match crate::language::by_id(name) {
                Some(l) => Some(l),
                None => {
                    self.warn(Message::new("notice-unknown-language").arg("name", name));
                    return;
                }
            }
        };
        let id = self.shown_id();
        let d = self.shown_mut();
        d.language_fixed = true;
        d.syntax.timed_out = false;
        // 選び直したときは、そのときの大きさで決め直す (04 §9.5)
        d.syntax.lite = false;
        self.set_language(id, lang);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_text::{Edit, Origin, Text};
    use std::sync::Arc;

    fn sp(r: Range<usize>) -> SyntaxSpan {
        SyntaxSpan {
            range: r,
            name: Arc::from("keyword"),
        }
    }

    #[test]
    fn spans_follow_edits() {
        let t = Text::from_str("let a = 1; let b = 2;");
        let mut spans = vec![sp(0..3), sp(11..14), sp(19..20)];
        // 先頭に2バイト入れ、"a" を消す
        let cs = ChangeSet::from_edits(
            &t,
            Origin::User,
            [Edit::new(0..0, "//"), Edit::new(4..5, "")],
        );
        map_spans(&mut spans, &cs);
        let got: Vec<_> = spans.iter().map(|s| s.range.clone()).collect();
        assert_eq!(got, [2..5, 12..15, 20..21]);
        // 範囲の中の挿入は範囲を広げ、範囲をまるごと消すと除く
        let t2 = Text::from_str("//let  = 1; let b = 2;");
        let cs = ChangeSet::from_edits(
            &t2,
            Origin::User,
            [Edit::new(3..3, "XX"), Edit::new(12..15, "")],
        );
        map_spans(&mut spans, &cs);
        let got: Vec<_> = spans.iter().map(|s| s.range.clone()).collect();
        assert_eq!(got, [2..7, 19..20]);
    }

    #[test]
    fn map_matches_map_pos() {
        let t = Text::from_str("abcdefghij");
        let cs = ChangeSet::from_edits(
            &t,
            Origin::User,
            [Edit::new(2..4, "XYZ"), Edit::new(7..7, "-")],
        );
        let mut spans = vec![sp(0..2), sp(4..7), sp(7..10)];
        map_spans(&mut spans, &cs);
        for (s, (a, b)) in spans.iter().zip([(0, 2), (4, 7), (7, 10)]) {
            assert_eq!(s.range.start, cs.map_pos(a, evo_text::Assoc::After));
            assert_eq!(s.range.end, cs.map_pos(b, evo_text::Assoc::Before));
        }
    }
}

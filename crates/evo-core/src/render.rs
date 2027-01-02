//! 表示モデルとシェルのモデルを作る (05 §4、§7)。

use std::hash::{Hash, Hasher};

use evo_text::layout::{ControlKind, Glyph, layout_with};
use evo_text::{LineSpan, Reader, Text};
use evo_ui::{
    ConfirmModel, ControlCharKind, CursorShape, Decoration, DiffKind, DisplayLine, Gutter,
    HelpModel, HelpRow, InputField, InputKind, InputModel, InputToggle, MenuGroup, MenuItem,
    MenuModel, Message, PaneModel, ScrollInfo, Segment, ShellModel, StatusItem, TabModel,
    ViewCursor, ViewId, ViewModel, ViewRequest, WhitespaceKind,
};

use crate::commands::{Context, command_label_id};
use crate::core::{Core, Env};
use crate::diff::LineKind;
use crate::document::{DocState, Document};
use crate::menu::MenuGroupId;
use crate::sanitize::{sanitize, sanitize_with_cursor};

/// 行と列 (どちらも 1 から。列は書記素単位。04 §1.2)。
pub fn line_col(text: &Text, pos: usize) -> (u64, u64) {
    let pos = pos.min(text.len_bytes());
    let line = text.line_of(pos);
    let mut p = text.line_start(line);
    let mut col = 1u64;
    while p < pos {
        let n = evo_text::next_grapheme_boundary(text, p);
        if n <= p {
            break;
        }
        p = n;
        col += 1;
    }
    (line as u64 + 1, col)
}

fn control_kind(k: &ControlKind) -> ControlCharKind {
    match k {
        ControlKind::C0 => ControlCharKind::C0,
        ControlKind::C1 => ControlCharKind::C1,
        ControlKind::Bidi => ControlCharKind::Bidi,
        ControlKind::ZeroWidth => ControlCharKind::ZeroWidth,
        ControlKind::Invalid => ControlCharKind::Invalid,
    }
}

fn digits(mut n: usize) -> u32 {
    let mut d = 1;
    while n >= 10 {
        n /= 10;
        d += 1;
    }
    d
}

struct LineBuilder {
    segments: Vec<Segment>,
    cur: Option<Segment>,
}

impl LineBuilder {
    fn push(
        &mut self,
        text: &str,
        source: std::ops::Range<usize>,
        width: u32,
        decos: &[Decoration],
        is_virtual: bool,
    ) {
        // 本文と同じ文字列の区間だけをつなぐ (タブの空白はつながない。フロントエンドが
        // 区間の中の位置を書記素で数えられるように)
        if !is_virtual
            && text.len() == source.len()
            && let Some(c) = self.cur.as_mut()
            && !c.is_virtual
            && c.decorations[..] == *decos
            && c.source
                .as_ref()
                .is_some_and(|s| s.end == source.start && s.len() == c.text.len())
        {
            c.text.push_str(text);
            c.width += width;
            if let Some(s) = c.source.as_mut() {
                s.end = source.end;
            }
            return;
        }
        self.flush();
        let seg = Segment {
            text: text.to_string(),
            source: Some(source),
            width,
            decorations: decos.to_vec(),
            is_virtual,
        };
        if is_virtual {
            self.segments.push(seg);
        } else {
            self.cur = Some(seg);
        }
    }

    fn push_virtual(
        &mut self,
        text: String,
        width: u32,
        decos: Vec<Decoration>,
        source: Option<std::ops::Range<usize>>,
    ) {
        self.flush();
        self.segments.push(Segment {
            text,
            source,
            width,
            decorations: decos,
            is_virtual: true,
        });
    }

    fn flush(&mut self) {
        if let Some(c) = self.cur.take() {
            self.segments.push(c);
        }
    }
}

/// 表示行を作るときに共通のもの。
struct LineCtx<'a> {
    text: &'a Text,
    /// 前の行から順に作るので、続けて読む窓口を通す (ADR-0114)
    reader: Reader<'a>,
    doc: &'a Document,
    view: &'a crate::document::View,
    opts: evo_text::layout::DisplayOptions,
    m: &'a dyn evo_text::layout::Measure,
    matches: Option<&'a [std::ops::Range<usize>]>,
    opts_h: u64,
    /// 表せない文字に印を付ける文字コード (ADR-0064)
    unencodable: Option<crate::encoding::TextEncoding>,
    /// 見えている範囲に重なる診断 (前から順。ADR-0072)
    diags: Vec<&'a crate::jobs::Diag>,
    /// blame の欄 (v0.6.1)
    blame: Option<(&'a Core, &'a crate::blame::DocBlame)>,
    /// 示す括弧の組 (v0.6.9)
    brackets: Option<[std::ops::Range<usize>; 2]>,
    /// カーソルのある名前 (同じものを示すときだけ。v0.6.21)
    name: Option<String>,
    /// 置換の対象の範囲 (v0.6.9)
    scope: Option<std::ops::Range<usize>>,
    /// スニペットの、まだ移っていない埋める所
    stops: Vec<std::ops::Range<usize>>,
    /// カーソルのある論理行 (示すときだけ。v0.6.9)
    current_line: Option<usize>,
    /// その行の装飾の名前。一覧のタブでは、選んでいる行として強く示す (v0.6.10。05 §5.5)
    current_name: &'static str,
    /// 折りたたみで隠れている行 (v0.6.14)
    hidden: std::sync::Arc<crate::folding::Hidden>,
    core: &'a Core,
    /// 主カーソルの位置に出す、未確定の文字列 (05 §2.19)
    preedit: Option<&'a evo_ui::Preedit>,
    /// 折りたたみの印を出す、カーソルのある行
    fold_line: Option<usize>,
}

/// 書記素の装飾を決めるもの。前の書記素と同じなら、装飾の列を作り直さない (ADR-0072)。
#[derive(Clone, Copy, PartialEq, Eq)]
struct DecoKey {
    /// 構文の色の番号
    span: Option<usize>,
    diag: Option<evo_ui::DiagSeverity>,
    selected: bool,
    /// 検索の一致 (真は今の一致)
    search: Option<bool>,
    inline: Option<DiffKind>,
    /// 対応する括弧 (v0.6.9。04 §2.1.2)
    bracket: bool,
    /// カーソルのある名前と同じ名前 (v0.6.21。04 §2.9)
    same_name: bool,
    /// 置換の対象の範囲の中 (v0.6.9。04 §7)
    scope: bool,
    stop: bool,
}

/// 1つの表示行の範囲と、並べ始める位置。
struct RowSpec {
    line: usize,
    /// 表示行の本文の範囲 (折り返さないなら論理行全体)
    start: usize,
    end: usize,
    /// 並べ始める位置と、その表示桁
    from: usize,
    from_col: u32,
    /// 見せる表示桁の範囲
    left: u32,
    right: u32,
    /// 論理行の最初と最後の表示行か
    first: bool,
    last: bool,
    /// 左右並びの差分のビューの列 (0 が左)。行番号をどちらの側から取るか
    side: Option<u8>,
}

fn build_line(c: &LineCtx<'_>, r: &RowSpec) -> DisplayLine {
    let (text, view, m) = (c.text, c.view, c.m);
    let opts = &c.opts;
    let sel = &view.selection;
    let primary = sel.primary();
    let (start, end, left, right) = (r.start, r.end, r.left, r.right);
    let mut b = LineBuilder {
        segments: Vec::new(),
        cur: None,
    };
    let line_matches: &[std::ops::Range<usize>] = c
        .matches
        .map(|ms| {
            let lo = ms.partition_point(|x| x.end <= start);
            let hi = ms.partition_point(|x| x.start < end.max(start + 1));
            &ms[lo..hi.max(lo)]
        })
        .unwrap_or(&[]);
    // 表示行の境目のカーソルは後ろの表示行に出す
    let head_here = primary.head >= start && (primary.head < end || r.last || start == end);
    let mut preedit_done = false;
    let emit_preedit = |b: &mut LineBuilder, at: usize| {
        let Some(p) = c.preedit.filter(|_| at == primary.head && head_here) else {
            return false;
        };
        // 変換している文節と、その前後に分ける
        let t = p.target.clone().unwrap_or(0..0);
        for (r, deco) in [
            (0..t.start, Decoration::Preedit),
            (t.clone(), Decoration::PreeditTarget),
            (t.end..p.text.len(), Decoration::Preedit),
        ] {
            let s = &p.text[r];
            if !s.is_empty() {
                b.push_virtual(s.to_string(), m.width(s), vec![deco], None);
            }
        }
        true
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    c.opts_h.hash(&mut hasher);
    let from = r.from;
    // 行内の差分 (FR-503)。行の始まりからのバイト範囲
    let LineSpan {
        start: line_start,
        end: line_end,
        ..
    } = c.reader.line(r.line);
    let inline: &[std::ops::Range<usize>] = c
        .doc
        .diff()
        .and_then(|d| d.extra.inline.get(&r.line))
        .map_or(&[], |v| &v[..]);
    let inline_kind = c
        .doc
        .diff()
        .and_then(|d| match d.lines.get(r.line).map(|l| l.kind) {
            Some(LineKind::Added) => Some(DiffKind::Added),
            Some(LineKind::Removed) => Some(DiffKind::Removed),
            _ => None,
        });
    inline.hash(&mut hasher);
    // 構文の色 (04 §9)。差分のビューでは付けない
    let spans: &[crate::jobs::SyntaxSpan] = if !c.doc.is_diff() {
        let all = &c.doc.syntax.spans;
        let lo = all.partition_point(|x| x.range.end <= from);
        let hi = all.partition_point(|x| x.range.start < end.max(from + 1));
        &all[lo..hi.max(lo)]
    } else {
        &[]
    };
    for s in spans {
        (
            s.range.start.saturating_sub(from),
            s.range.end - s.range.start,
        )
            .hash(&mut hasher);
        s.name.hash(&mut hasher);
    }
    // 診断 (05 §2.9)。表示行に重なるものだけ。見えている範囲に重なるものから選ぶ (ADR-0072)
    let line_diags: Vec<&crate::jobs::Diag> = c
        .diags
        .iter()
        .copied()
        .filter(|x| x.range.start <= end && x.range.end >= from)
        .collect();
    for x in &line_diags {
        (
            x.range.start.saturating_sub(from),
            x.range.len(),
            x.severity,
        )
            .hash(&mut hasher);
    }
    // 選択は前から並び、重ならない。表示行に重なるものだけを前から順に見る (ADR-0072)
    let ranges = sel.ranges();
    let line_sel = {
        let lo = ranges.partition_point(|x| x.end() <= from);
        let hi = ranges.partition_point(|x| x.start() < end.max(from + 1));
        &ranges[lo..hi.max(lo)]
    };
    let mut sel_i = 0;
    let names = c.name.as_deref().map_or(Vec::new(), |n| {
        crate::occurrences::in_row(text, &c.doc.syntax.spans, n, from..end)
    });
    // 書記素ごとの装飾。前の書記素と同じなら作り直さない (ADR-0072)
    let mut base_key: Option<DecoKey> = None;
    let mut base: Vec<Decoration> = Vec::new();
    let mut extra: Vec<Decoration> = Vec::new();
    let mut span_i = 0;
    let mut seen_end = from;
    // 表の囲みの続きの行は、セルの位置から描く (04 §2.5)。字下げをそろえた折り返しの続きの行も同じ。
    // 横へ動かした長い行の `from_col` は、`left` より前なので空けない
    let indent = opts.line_indent(from).max(r.from_col).min(right);
    if indent > left {
        let w = indent - left;
        b.push_virtual(" ".repeat(m.blanks(w)), w, Vec::new(), None);
    }
    layout_with(&c.reader, from..end, r.from_col, opts, m, |g, s| {
        if g.col >= right {
            return false;
        }
        seen_end = g.start + g.len;
        if !preedit_done && g.start >= primary.head {
            preedit_done = emit_preedit(&mut b, g.start);
        }
        if g.col + g.width <= left && g.width > 0 {
            return true;
        }
        let range = g.start..g.start + g.len;
        while span_i < spans.len() && spans[span_i].range.end <= range.start {
            span_i += 1;
        }
        while sel_i < line_sel.len() && line_sel[sel_i].end() < range.end {
            sel_i += 1;
        }
        let key = DecoKey {
            span: spans
                .get(span_i)
                .filter(|s| s.range.start <= range.start)
                .map(|_| span_i),
            diag: crate::lsp::range_severity(line_diags.iter().copied(), &range),
            selected: line_sel
                .get(sel_i)
                .is_some_and(|x| !x.is_empty() && x.start() <= range.start && range.end <= x.end()),
            search: line_matches
                .iter()
                .find(|x| x.start <= range.start && range.end <= x.end)
                .map(|mr| mr.start == primary.start() && mr.end == primary.end()),
            inline: inline_kind.filter(|_| {
                let rel = range.start - line_start..range.end - line_start;
                inline
                    .iter()
                    .any(|x| x.start <= rel.start && rel.end <= x.end)
            }),
            bracket: c.brackets.as_ref().is_some_and(|b| b.contains(&range)),
            same_name: names
                .iter()
                .any(|x| x.start <= range.start && range.end <= x.end),
            scope: c
                .scope
                .as_ref()
                .is_some_and(|x| x.start <= range.start && range.end <= x.end),
            stop: c
                .stops
                .iter()
                .any(|x| x.start <= range.start && range.end <= x.end),
        };
        if base_key != Some(key) {
            base.clear();
            if key.scope {
                base.push(Decoration::Named("search.scope".into()));
            }
            if key.same_name {
                base.push(Decoration::Named("word.match".into()));
            }
            if let Some(i) = key.span {
                base.push(Decoration::Syntax(spans[i].name.into()));
            }
            if let Some(sev) = key.diag {
                base.push(Decoration::Diagnostic(sev.name().into()));
            }
            if key.stop {
                base.push(Decoration::Named("snippet.stop".into()));
            }
            if key.bracket {
                base.push(Decoration::Named("bracket.match".into()));
            }
            if key.selected {
                base.push(Decoration::Selection);
            }
            match key.search {
                Some(true) => base.push(Decoration::SearchCurrent),
                Some(false) => base.push(Decoration::SearchMatch),
                None => {}
            }
            if let Some(k) = key.inline {
                base.push(Decoration::DiffInline(k));
            }
            base_key = Some(key);
        }
        // 書記素だけの装飾 (空白、制御文字、表せない文字) を足した列
        let with = |extra: &mut Vec<Decoration>, more: &[Decoration]| {
            extra.clear();
            extra.extend_from_slice(&base);
            extra.extend_from_slice(more);
        };
        if g.col < left {
            // 左の端で切れた幅の広い文字は空白で埋める
            let w = g.col + g.width - left;
            b.push_virtual(" ".repeat(m.blanks(w)), w, base.clone(), Some(range));
            return true;
        }
        match &g.glyph {
            Glyph::Text => {
                let bad = c
                    .unencodable
                    .is_some_and(|enc| crate::chars::is_unencodable(enc, s));
                let ws = if view.show_whitespace {
                    match s {
                        " " => Some(WhitespaceKind::Space),
                        "\u{3000}" => Some(WhitespaceKind::Ideographic),
                        _ => None,
                    }
                } else {
                    None
                };
                if bad || ws.is_some() {
                    let mut more = Vec::new();
                    if bad {
                        more.push(Decoration::Diagnostic("unencodable".into()));
                    }
                    if let Some(k) = ws {
                        more.push(Decoration::Whitespace(k));
                    }
                    with(&mut extra, &more);
                    b.push(s, range, g.width, &extra, false);
                } else {
                    b.push(s, range, g.width, &base, false);
                }
            }
            Glyph::Tab => {
                if view.show_whitespace {
                    with(&mut extra, &[Decoration::Whitespace(WhitespaceKind::Tab)]);
                    b.push(
                        &" ".repeat(m.blanks(g.width)),
                        range,
                        g.width,
                        &extra,
                        false,
                    );
                } else {
                    b.push(&" ".repeat(m.blanks(g.width)), range, g.width, &base, false);
                }
            }
            Glyph::Separator => {
                // 区切りの文字を、次の列までの空きと縦の線で描く (04 §2.5)
                let sep = opts.table.as_ref().map_or(1, |t| t.separator_width());
                let pad = " ".repeat(m.blanks(g.width.saturating_sub(sep)));
                let named = Decoration::Named("table.separator".into());
                with(&mut extra, &[named]);
                let line = evo_text::table::SEPARATOR;
                b.push(&format!("{pad}{line}"), range, g.width, &extra, false);
            }
            Glyph::Control { repr, kind } => {
                with(&mut extra, &[Decoration::ControlChar(control_kind(kind))]);
                b.push_virtual(repr.clone(), g.width, extra.clone(), Some(range));
            }
            Glyph::Eol | Glyph::Hidden => {}
        }
        true
    });
    if !preedit_done && head_here && primary.head <= end {
        emit_preedit(&mut b, primary.head);
    }
    if view.show_whitespace && r.last && (seen_end >= end || from >= end) {
        // 改行の種類を、幅のない仮想の区間で示す (05 §4.4)。行が右の外へ続くときは出さない
        let byte_at = |i: usize| (i < text.len_bytes()).then(|| text.byte(i));
        (byte_at(end), byte_at(end + 1)).hash(&mut hasher);
        let kind = match (byte_at(end), byte_at(end + 1)) {
            (Some(b'\r'), Some(b'\n')) => Some((WhitespaceKind::CrLf, 2)),
            (Some(b'\n'), _) => Some((WhitespaceKind::Lf, 1)),
            (Some(b'\r'), _) => Some((WhitespaceKind::Cr, 1)),
            _ => None,
        };
        if let Some((k, n)) = kind {
            b.push_virtual(
                String::new(),
                0,
                vec![Decoration::Whitespace(k)],
                Some(end..end + n),
            );
        }
    }
    // 閉じた折りたたみ: 隠した行の数を、行の後ろに出す (05 §2.14)
    let closed = c.hidden.closed_at(r.line).filter(|_| r.last);
    closed.hash(&mut hasher);
    if let Some(n) = closed.filter(|_| seen_end >= end || from >= end) {
        let s = format!(" ⋯ +{n}");
        let w = m.width(&s);
        let hidden = end..text.line_end(r.line + n);
        b.push_virtual(
            s,
            w,
            vec![Decoration::Named("fold.summary".into())],
            Some(hidden),
        );
    }
    b.flush();
    let line = r.line;
    let (mut line_decorations, mut gutter) = match c.doc.diff().map(|d| &d.lines) {
        Some(kinds) => {
            let (kind, nums) = kinds
                .get(line)
                .map_or((LineKind::Same, (None, None)), |l| (l.kind, l.numbers()));
            let dk = match kind {
                LineKind::Same => None,
                LineKind::Added => Some(DiffKind::Added),
                LineKind::Removed => Some(DiffKind::Removed),
            };
            let number = match (r.side, kind) {
                (Some(0), _) | (None, LineKind::Removed) => nums.0,
                _ => nums.1,
            };
            (
                dk.map_or_default(|k| vec![Decoration::DiffLine(k)]),
                Gutter {
                    number: number.map(|n| n as u64),
                    diff: dk,
                    diag: None,
                    blame: None,
                    fold: None,
                },
            )
        }
        None => (
            // 競合の塊 (v0.6。ADR-0076): 印の行と各側の行に色を付ける
            c.doc
                .conflicts
                .as_deref()
                .and_then(|bs| crate::conflict::role_at(bs, line))
                .map_or_default(|role| vec![Decoration::Named(role.style().into())]),
            Gutter {
                number: Some(line as u64 + 1),
                // Git の変更行 (04 §10.2)
                diff: c
                    .doc
                    .git
                    .as_deref()
                    .and_then(|g| crate::git::mark_at(g, line_start, line_end)),
                // 診断の印 (05 §2.9)
                diag: crate::lsp::line_severity(c.doc, line_start, line_end),
                // blame の欄 (v0.6.1)
                blame: c.blame.map(|(core, b)| {
                    let start = line_start;
                    if line > 0 && start == c.doc.text.len_bytes() {
                        // 最後の改行の後ろの空の行 (git は行として数えない)
                        return String::new();
                    }
                    let prev = line.checked_sub(1).map(|l| c.doc.text.line_start(l));
                    core.blame_text(b, start, prev)
                }),
                fold: None,
            },
        ),
    };
    if r.first && c.doc.diff().is_none() {
        gutter.fold = c
            .core
            .fold_mark(c.doc, &c.hidden, line, c.fold_line == Some(line));
    }
    if !r.first {
        // 折り返した続きの表示行には行番号を出さない
        gutter.number = None;
        if gutter.blame.is_some() {
            gutter.blame = Some(String::new());
        }
    }
    if c.current_line == Some(line) {
        // 差分や競合の色を上に重ねるので、先頭に置く
        line_decorations.insert(0, Decoration::Named(c.current_name.into()));
    }
    line_decorations.hash(&mut hasher);
    gutter.fold.map(|f| f as u8).hash(&mut hasher);
    // 括弧と範囲の、この行に重なる部分 (行の始まりからの位置)
    let marks = c.brackets.iter().flatten().chain(&c.scope).chain(&c.stops);
    for x in marks.chain(&names) {
        if x.start <= end && x.end >= from {
            (x.start.max(from) - from, x.end.min(end).max(from) - from).hash(&mut hasher);
        }
    }
    // 行の版は、描いた範囲の本文と始まりの桁から作る (長い行でも行全体をなぞらない)
    (from, r.from_col, left, end - start, r.first, r.last).hash(&mut hasher);
    if let Some(p) = c.preedit.filter(|_| head_here) {
        (&p.text, &p.target, primary.head - start).hash(&mut hasher);
    }
    for ch in text.chunks(from..seen_end.max(from)) {
        ch.hash(&mut hasher);
    }
    DisplayLine {
        line: line as u64,
        range: start..end,
        version: hasher.finish(),
        start_col: left,
        segments: b.segments,
        line_decorations,
        gutter,
    }
}

/// 見えている範囲の表示モデル。
pub(crate) fn view_model(core: &Core, req: &ViewRequest, env: &Env<'_>) -> ViewModel {
    let Some(view) = core.views.get(&req.view) else {
        return ViewModel {
            view: req.view,
            ..Default::default()
        };
    };
    let Some(doc) = core.docs.get(&view.doc) else {
        return ViewModel::default();
    };
    let text = &doc.text;
    let opts = core.display_options_of(doc);
    let m = env.layout.measure();
    let total = text.len_lines();
    let hidden = core.hidden(view);
    let first = hidden.shown(view.scroll_line.min(total.saturating_sub(1)));
    let rows = req.rows.max(1) as usize;
    let sel = &view.selection;
    let matches = if view.search_highlight {
        doc.matches
            .as_ref()
            .filter(|(v, _)| *v == doc.version)
            .map(|(_, m)| &m.ranges[..])
    } else {
        None
    };
    let mut opts_hash = std::collections::hash_map::DefaultHasher::new();
    opts.hash(&mut opts_hash);
    let wrap = core.wrap_options(view);
    wrap.hash(&mut opts_hash);
    view.show_whitespace.hash(&mut opts_hash);
    let unencodable = (core.settings.show_unencodable
        && !doc.is_diff()
        && crate::chars::may_be_unencodable(doc.encoding))
    .then_some(doc.encoding);
    unencodable.map(|e| e.name()).hash(&mut opts_hash);
    // 見えている範囲に重なる診断を先に選ぶ (表示行ごとに文書の全部をなぞらない。ADR-0072)。
    // 1つの論理行は少なくとも1行を取るので、基準の行から画面の行数だけ先までを見る
    let diags = match &doc.lsp {
        Some(l) if !l.diags.is_empty() => {
            let top = if wrap.is_some() {
                core.anchor_row(view, env).line
            } else {
                first
            };
            let lo = text.line_start(top.min(total.saturating_sub(1)));
            let hi = text.line_end(hidden.step(top, rows as isize, total).0);
            l.diags
                .iter()
                .filter(|x| x.range.start <= hi && x.range.end >= lo)
                .collect()
        }
        _ => Vec::new(),
    };
    let is_list = doc.is_list();
    let ctx = LineCtx {
        text,
        reader: Reader::new(text),
        doc,
        view,
        opts: opts.clone(),
        m,
        matches,
        opts_h: opts_hash.finish(),
        unencodable,
        diags,
        blame: doc
            .blame
            .as_deref()
            .filter(|_| !doc.is_diff())
            .map(|b| (core, b)),
        brackets: core.shown_brackets(view, doc),
        name: core.shown_name(view, doc),
        scope: core.search_scope_in(view),
        stops: core.snippet_stops(view.id),
        current_line: (is_list
            || core.settings.current_line
                && view.id == core.active_view()
                && !core.tree_focused()
                && !doc.is_diff())
        .then_some(sel.primary())
        .filter(|r| r.is_empty())
        .map(|r| text.line_of(r.head.min(text.len_bytes()))),
        current_name: if !is_list {
            "current_line"
        } else if view.id == core.active_view() && core.context() == Context::Editor {
            "list.current"
        } else {
            "list.current.inactive"
        },
        core,
        preedit: core.view_preedit(view.id),
        fold_line: (view.id == core.active_view())
            .then(|| text.line_of(sel.primary().head.min(text.len_bytes()))),
        hidden,
    };

    let mut lines = Vec::new();
    // 折り返しているときの、上と下の端にいるか (表示行で決まる)
    let mut wrap_ends: Option<(bool, bool)> = None;
    let mut columns: Vec<Vec<DisplayLine>> = Vec::new();
    let mut total_rows = total;
    if let Some(extra) = doc.diff().map(|d| &d.extra).filter(|_| !view.diff_inline) {
        // 左右並び (05 §2.6): 基準は位置合わせした行の番号
        total_rows = extra.rows.len();
        let first = view.scroll_line.min(total_rows.saturating_sub(1));
        let left = view.scroll_col;
        let half = (core.pane_of(view.id).map_or(80, |p| p.width) / 2).max(1);
        let right = left + half;
        let mut cols = doc.cols(&opts);
        columns = vec![Vec::new(), Vec::new()];
        for (a, b) in extra.rows.iter().skip(first).take(rows).map(|p| p.get()) {
            for (side, l) in [(0u8, a), (1u8, b)] {
                let dl = match l {
                    Some(line) => {
                        let (from, from_col) = cols.seek(&ctx.reader, line, left, &opts, m);
                        build_line(
                            &ctx,
                            &RowSpec {
                                line,
                                start: ctx.reader.line_start(line),
                                end: ctx.reader.line_end(line),
                                from,
                                from_col,
                                left,
                                right,
                                first: true,
                                last: true,
                                side: Some(side),
                            },
                        )
                    }
                    // 片側にない行は空の行で埋める
                    None => DisplayLine {
                        line: u64::MAX,
                        range: usize::MAX..usize::MAX,
                        version: 0,
                        start_col: left,
                        segments: Vec::new(),
                        line_decorations: Vec::new(),
                        gutter: Gutter::default(),
                    },
                };
                columns[side as usize].push(dl);
            }
        }
    } else if let Some(wo) = wrap {
        // 折り返す: 基準の表示行から、画面の行数だけ表示行を並べる (05 §4.3)
        let anchor = core.anchor_row(view, env);
        let mut line = anchor.line;
        let mut from = anchor.start;
        wrap_ends = Some((
            line == 0 && from == 0,
            anchor.last && ctx.hidden.next(line) >= total,
        ));
        while lines.len() < rows && line < total {
            let line_start = text.line_start(line);
            evo_text::wrap::rows_from(text, line, from, &opts, m, &wo, |row| {
                lines.push(build_line(
                    &ctx,
                    &RowSpec {
                        line,
                        start: row.start,
                        end: row.end,
                        from: row.start,
                        from_col: row.indent,
                        left: 0,
                        right: u32::MAX,
                        first: row.start == line_start,
                        last: row.last,
                        side: None,
                    },
                ));
                lines.len() < rows
            });
            line = ctx.hidden.next(line);
            if line < total {
                from = text.line_start(line);
            }
        }
    } else {
        let left = view.scroll_col;
        let right = left + core.pane_of(view.id).map_or(80, |p| p.width);
        let mut cols = doc.cols(&opts);
        // 表の見出しの行は、一番上に残す。その下の1行は隠れる (05 §2.15)
        let pinned = core.table_pinned(view);
        let mut line = if pinned { 0 } else { first };
        while line < total && lines.len() < rows {
            let LineSpan { start, end, .. } = ctx.reader.line(line);
            // 長い行は、見えている桁の近くの目印から並べる (NFR-205)
            let (from, from_col) = cols.seek(&ctx.reader, line, left, &opts, m);
            lines.push(build_line(
                &ctx,
                &RowSpec {
                    line,
                    start,
                    end,
                    from,
                    from_col,
                    left,
                    right,
                    first: true,
                    last: true,
                    side: None,
                },
            ));
            line = if pinned && lines.len() == 1 {
                ctx.hidden.next(first)
            } else {
                ctx.hidden.next(line)
            };
        }
    }
    let first = if columns.is_empty() && wrap.is_none() {
        first
    } else if columns.is_empty() {
        lines.first().map_or(first, |l| l.line as usize)
    } else {
        view.scroll_line.min(total_rows.saturating_sub(1))
    };
    let cursors = sel
        .ranges()
        .iter()
        .enumerate()
        .map(|(i, r)| ViewCursor {
            pos: r.head,
            anchor: r.anchor,
            primary: i == sel.primary_index(),
        })
        .collect();
    // blame の欄の幅 (設定 `git.blame_width` と区切りの1桁。v0.6.1)
    let blame_width = if ctx.blame.is_some() {
        core.settings.git_blame_width.clamp(8, 80) + 1
    } else {
        0
    };
    ViewModel {
        view: view.id,
        version: doc.version,
        lines,
        cursors,
        cursor_shape: if doc.is_diff() {
            CursorShape::Block
        } else {
            CursorShape::Bar
        },
        scroll: ScrollInfo {
            // 折りたたんでいれば、見えている行で数える
            total_lines: if columns.is_empty() {
                ctx.hidden.total(total) as u64
            } else {
                total_rows as u64
            },
            first_line: ctx.hidden.index_of(first) as u64,
            at_start: wrap_ends.map_or(first == 0, |e| e.0),
            at_end: wrap_ends.map_or_else(
                || {
                    if columns.is_empty() {
                        ctx.hidden.next(first) >= total
                    } else {
                        first + 1 >= total_rows
                    }
                },
                |e| e.1,
            ),
        },
        // 言語サーバーが付いていれば、行番号の左に診断の印の1桁を取る
        gutter_digits: digits(total) + u32::from(doc.lsp.is_some()) + blame_width,
        columns,
        diag_column: doc.lsp.is_some(),
        blame_width,
        preedit: ctx.preedit.cloned(),
    }
}

fn status_items(core: &Core) -> Vec<StatusItem> {
    let view = core.cur_view();
    let doc: &Document = &core.docs[&view.doc];
    let main = core.main();
    let mut items = Vec::new();
    if let Some(t) = &doc.title {
        items.push(StatusItem::DiffTitle(t.clone()));
    } else {
        match main.file_name() {
            Some(n) => items.push(StatusItem::FileName(sanitize(&n))),
            None => items.push(StatusItem::Untitled),
        }
        if main.is_modified() {
            items.push(StatusItem::Modified);
        }
    }
    if doc.title.is_none()
        && let Some((name, stopped)) = core.syntax_status(main)
    {
        items.push(StatusItem::Language { name, stopped });
    }
    if doc.title.is_none() {
        let head = view.selection.primary().head;
        items.extend(core.lsp_status_items(main, head));
        items.extend(core.snippet_status());
        items.extend(core.name_status());
    }
    items.push(StatusItem::Encoding {
        name: main.encoding.name().to_string(),
        bom: main.bom,
    });
    items.push(StatusItem::Eol {
        name: main.eol.name().to_string(),
        mixed: main.eol_mixed,
    });
    if let DocState::Loading { done, .. } = main.state
        && core.stdin_job(main.id).is_some()
    {
        // 終わりが分からないので、割合ではなく読んだ量を出す (04 §8.9)
        items.push(StatusItem::Job(
            Message::new("status-stdin-reading")
                .arg("size", crate::localhistory::size_text(done))
                .arg("key", core.first_key("task.stop")),
        ));
    } else if let DocState::Loading { done, total, .. } = main.state {
        items.push(StatusItem::Loading { done, total });
    } else if let Some(r) = &main.read_only {
        items.push(StatusItem::ReadOnly(r.message()));
    }
    if main.low_confidence {
        items.push(StatusItem::LowConfidence);
    }
    if main.swap_unavailable {
        items.push(StatusItem::SwapUnavailable);
    }
    if core.workspace_trusted() == Some(false) {
        items.push(StatusItem::Restricted);
    }
    // 前置きのキーの後は、続けて押すキーを待っていることを出す (ADR-0078)
    if let Some(k) = core.key_prefix {
        items.push(StatusItem::Job(
            Message::new("status-key-prefix").arg("key", k.to_string()),
        ));
    }
    items.extend(core.macro_status().map(StatusItem::Job));
    items.extend(core.ops_status_items());
    items.extend(core.git_status_items());
    items.extend(core.task_status_items());
    // blame の欄: カーソルの行のコミットの件名 (v0.6.1。05 §2.8.1)
    if let Some(c) = core.blame_cursor_commit() {
        let short: String = c.hash.chars().take(7).collect();
        items.push(StatusItem::Job(
            Message::new("status-git-blame")
                .arg("hash", short)
                .arg("summary", crate::sanitize::sanitize(&c.summary)),
        ));
    }
    items.extend(core.update_status_items());
    items.extend(core.github_status_items());
    if core.cur_view().search_highlight
        && let Some((current, total, capped)) = core.match_position()
    {
        items.push(StatusItem::Search {
            current,
            total,
            capped,
        });
    }
    let head = view.selection.primary().head.min(doc.text.len_bytes());
    let line = doc.text.line_of(head) as u64 + 1;
    let column = doc
        .cols(&core.display_options_of(doc))
        .graphemes_mut(&doc.text, head)
        + 1;
    items.extend(core.table_status().map(StatusItem::Job));
    let cursors = view.selection.ranges().len();
    if cursors > 1 {
        items.push(StatusItem::Cursors(cursors as u64));
    }
    items.push(StatusItem::Position { line, column });
    items
}

fn input_model(core: &Core) -> Option<InputModel> {
    let i = core.input.as_ref()?;
    let title = Message::new(match i.kind {
        InputKind::Find => match i.purpose {
            crate::ui::InputPurpose::ExtractLines => "input-title-extract-lines",
            _ => "input-title-find",
        },
        InputKind::Replace => "input-title-replace",
        InputKind::OpenPath => "input-title-open",
        InputKind::SavePath => "input-title-save-as",
        InputKind::DiffPath => "input-title-diff",
        InputKind::FolderPath => match i.purpose {
            crate::ui::InputPurpose::TreeMoveMany(_) => "input-title-move-many",
            _ => "input-title-open-folder",
        },
        InputKind::MovePath => "input-title-move",
        InputKind::ProjectFind => "input-title-project-find",
        InputKind::DiffDocument => "input-title-diff-document",
        InputKind::Name => i.purpose.name_title(),
        InputKind::Encoding => match i.purpose {
            crate::ui::InputPurpose::Reopen => "input-title-reopen",
            crate::ui::InputPurpose::ConvertFolder(_) => "input-title-convert-folder",
            _ => "input-title-save-encoding",
        },
        _ => "input-title-find",
    });
    let fields = i
        .fields
        .iter()
        .enumerate()
        .map(|(n, f)| {
            let (text, cursor) = sanitize_with_cursor(&f.text, f.cursor);
            let selection = f.selection().map(|r| {
                let at = |i| sanitize_with_cursor(&f.text, i).1;
                at(r.start)..at(r.end)
            });
            InputField {
                label: Message::new(f.label),
                text,
                cursor,
                selection,
                preedit: core.input_preedit(i.kind, n).cloned(),
            }
        })
        .collect();
    let key = |cmd: &str| {
        core.keymap
            .keys_for(Context::Input, cmd)
            .first()
            .map(ToString::to_string)
    };
    let toggles = if matches!(
        i.kind,
        InputKind::Find | InputKind::Replace | InputKind::ProjectFind
    ) {
        let q = &core.search.query;
        let mut t = vec![
            InputToggle {
                label: Message::new("toggle-case"),
                command: "search.toggle_case".into(),
                key: key("search.toggle_case"),
                on: q.case_sensitive,
            },
            InputToggle {
                label: Message::new("toggle-word"),
                command: "search.toggle_word".into(),
                key: key("search.toggle_word"),
                on: q.whole_word,
            },
            InputToggle {
                label: Message::new("toggle-regex"),
                command: "search.toggle_regex".into(),
                key: key("search.toggle_regex"),
                on: q.regex,
            },
            InputToggle {
                label: Message::new("toggle-width"),
                command: "search.toggle_width_insensitive".into(),
                key: key("search.toggle_width_insensitive"),
                on: q.width_insensitive,
            },
        ];
        if i.purpose == crate::ui::InputPurpose::ExtractLines {
            // 結果が反対になるので、幅の狭い画面でも見える先頭に置く
            t.insert(
                0,
                InputToggle {
                    label: Message::new("toggle-invert"),
                    command: "search.toggle_invert".into(),
                    key: key("search.toggle_invert"),
                    on: core.search.invert,
                },
            );
        }
        if i.kind == InputKind::Replace {
            t.push(InputToggle {
                label: Message::new("toggle-in-selection"),
                command: "search.toggle_in_selection".into(),
                key: key("search.toggle_in_selection"),
                on: core.search_scope_on(),
            });
        }
        if i.kind == InputKind::ProjectFind {
            t.push(InputToggle {
                label: Message::new("toggle-include-ignored"),
                command: "search.toggle_include_ignored".into(),
                key: key("search.toggle_include_ignored"),
                on: core.project.include_ignored,
            });
        }
        t
    } else {
        Vec::new()
    };
    let hint = match (&i.error, i.kind) {
        (Some(e), InputKind::Encoding) => {
            Some(Message::new("input-unknown-encoding").arg("name", e.clone()))
        }
        (Some(e), _) => Some(Message::new("input-pattern-error").arg("error", sanitize(e))),
        (None, InputKind::Replace) => Some(
            Message::new("input-hint-replace")
                .arg("all", key("search.replace_all").unwrap_or_default()),
        ),
        _ => None,
    };
    Some(InputModel {
        kind: i.kind,
        title,
        fields,
        active: i.active,
        toggles,
        hint,
        candidates: i.shown_candidates(),
    })
}

/// コマンドを今使えるか。
fn enabled(core: &Core, id: &str) -> bool {
    if !core.command_enabled(id) {
        return false;
    }
    let main = core.main();
    let in_diff = core.cur_doc().is_diff();
    match id {
        "file.cancel_load" => main.is_loading(),
        "file.enable_editing" => main
            .read_only
            .as_ref()
            .is_some_and(|r| r.can_enable_editing()),
        "view.close_diff" => in_diff,
        "file.save" | "file.save_as" => !main.is_loading(),
        "file.reload" | "file.reopen_with_encoding" | "diff.with_saved" => main.path.is_some(),
        "edit.undo" => core.cur_doc().is_editable() && main.history.can_undo(),
        "edit.redo" => core.cur_doc().is_editable() && main.history.can_redo(),
        "edit.cut" | "edit.paste" | "edit.indent" | "edit.outdent" | "search.replace"
        | "search.replace_all" => core.cur_doc().is_editable(),
        _ => true,
    }
}

fn menu_model(core: &Core) -> Option<MenuModel> {
    fn items(core: &Core, nodes: &[crate::menu::Node]) -> Vec<MenuItem> {
        crate::menu::rows(nodes)
            .into_iter()
            .map(|r| {
                let items = items(core, r.items);
                let leaf = items.is_empty();
                MenuItem {
                    label: Message::new(crate::menu::item_label_id(r.id)),
                    key: leaf.then(|| core.first_key(r.id)).filter(|k| !k.is_empty()),
                    enabled: if leaf {
                        enabled(core, r.id)
                    } else {
                        items.iter().any(|i| i.enabled)
                    },
                    separator: r.line,
                    command: if leaf { r.id.to_owned() } else { String::new() },
                    items,
                }
            })
            .collect()
    }
    let m = core.menu?;
    let groups = MenuGroupId::ALL
        .iter()
        .zip(&core.menus)
        .map(|(g, nodes)| MenuGroup {
            label: Message::new(g.label_id()),
            items: items(core, nodes),
        })
        .collect();
    Some(MenuModel {
        groups,
        open: m.open,
        selected: m.selected,
        child: m.child,
    })
}

impl Core {
    /// 案内の文に出すキー。割り当てがなければ空。
    pub(crate) fn first_key(&self, id: &str) -> String {
        self.display_keys(id).into_iter().next().unwrap_or_default()
    }

    /// メニュー、パレット、ヘルプに出すキー (どこでも届くキーを先に)。メニューの見出しを開く
    /// コマンドは、メニューを開くキーの後に押す頭文字を `F10 → G` の形で出す (ADR-0080)。
    pub(crate) fn display_keys(&self, id: &str) -> Vec<String> {
        let mut keys: Vec<String> = self
            .keymap
            .keys_for(Context::Editor, id)
            .iter()
            .map(ToString::to_string)
            .collect();
        // ツリーと一覧の操作は、その中のキーも出す (どこでも届くキーを先に。ADR-0084、ADR-0089)
        let inner = match id {
            "view.actions" => Some(Context::List),
            _ if id.starts_with("list.") => Some(Context::List),
            _ if id.starts_with("tree.") => Some(Context::Tree),
            _ if id.starts_with("snippet.") => Some(Context::Snippet),
            _ => None,
        };
        if let Some(ctx) = inner {
            let mut tree: Vec<(bool, String)> = self
                .keymap
                .keys_for(ctx, id)
                .iter()
                .map(|k| (!k.portable(), k.to_string()))
                .collect();
            tree.sort_by_key(|(far, _)| *far);
            for (_, k) in tree {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
        }
        if id.starts_with("menu.open_")
            && let Some(letter) = self.keymap.keys_for(Context::Menu, id).first()
        {
            for open in self.keymap.keys_for(Context::Editor, "menu.open") {
                if open.to_string() != "Alt" {
                    keys.push(format!("{open} → {letter}"));
                }
            }
        }
        keys
    }
}

impl Core {
    /// キーの一覧の最後の行の番号 (これより先へは送らない)。
    pub(crate) fn help_last_row(&self) -> u32 {
        let rows = self.registry.all().iter().filter(|s| s.listed).count();
        rows.saturating_sub(1) as u32
    }
}

fn help_model(core: &Core) -> Option<HelpModel> {
    let h = core.help?;
    let rows = core
        .registry
        .all()
        .iter()
        .filter(|s| s.listed)
        .map(|s| HelpRow {
            label: Message::new(command_label_id(&s.id)),
            command: s.id.clone(),
            keys: core.display_keys(&s.id),
        })
        .collect();
    Some(HelpModel {
        rows,
        scroll: h.scroll,
        footer: core.help_footer.clone(),
    })
}

/// 終わりの `depth + 1` 個の部品 (ファイル名と、親のフォルダ `depth` 個)。
fn tail(parts: &[String], depth: usize) -> &[String] {
    &parts[parts.len().saturating_sub(depth + 1)..]
}

/// タブの名前。同じファイル名が並ぶときは、違いが分かるところまで親のフォルダ名を足す (05 §2.5.3)。
fn tab_titles(core: &Core, views: &[ViewId]) -> Vec<Option<String>> {
    // 部品に分けるのは1度だけにし、比べるのはファイル名が同じものだけにする (ADR-0092)
    let parts: Vec<Option<Vec<String>>> = views
        .iter()
        .map(|v| {
            let p = core
                .views
                .get(v)
                .and_then(|v| core.docs.get(&v.doc))
                .and_then(|d| d.path.as_ref())?;
            let names = p.components().map(|c| c.as_os_str().to_string_lossy());
            Some(names.map(|n| n.into_owned()).collect())
        })
        .collect();
    let mut by_name: std::collections::HashMap<&str, Vec<&[String]>> =
        std::collections::HashMap::new();
    for p in parts.iter().flatten() {
        if let Some(n) = p.last() {
            by_name.entry(n).or_default().push(p);
        }
    }
    parts
        .iter()
        .map(|p| {
            let p = p.as_ref()?;
            let same = by_name.get(p.last()?.as_str())?;
            let mut depth = 0;
            loop {
                let mine = tail(p, depth);
                let clash = same.iter().any(|q| *q != p && tail(q, depth) == mine);
                if !clash || depth >= p.len() {
                    return Some(sanitize(&mine.join(std::path::MAIN_SEPARATOR_STR)));
                }
                depth += 1;
            }
        })
        .collect()
}

fn pane_models(core: &Core) -> Vec<PaneModel> {
    let all: Vec<ViewId> = core.panes.values().flat_map(|p| p.tabs.clone()).collect();
    let titles = tab_titles(core, &all);
    let title_of = |v: ViewId| {
        all.iter()
            .position(|x| *x == v)
            .and_then(|i| titles[i].clone())
    };
    crate::workspace::panes(&core.layout)
        .into_iter()
        .filter_map(|id| {
            let p = core.panes.get(&id)?;
            let tabs = p
                .tabs
                .iter()
                .filter_map(|v| {
                    let view = core.views.get(v)?;
                    let doc = core.docs.get(&view.doc)?;
                    let source = view.source.and_then(|s| core.docs.get(&s));
                    Some(TabModel {
                        view: *v,
                        title: title_of(*v),
                        diff_title: doc.title.clone(),
                        modified: source.unwrap_or(doc).is_modified(),
                        read_only: doc.read_only.is_some() || doc.is_loading(),
                        external_changed: source.unwrap_or(doc).external_pending.is_some(),
                    })
                })
                .collect();
            Some(PaneModel {
                id,
                tabs,
                active: p.active,
            })
        })
        .collect()
}

/// 画面全体の構成。
pub(crate) fn shell_model(core: &Core) -> ShellModel {
    ShellModel {
        editor: core.active_view(),
        layout: core.layout.clone(),
        panes: pane_models(core),
        focus: core.focus,
        status: status_items(core),
        palette: core.palette_model(),
        input: input_model(core),
        confirm: core.confirms.front().map(|c| ConfirmModel {
            message: c.message.clone(),
            details: c.details.clone(),
            choices: c
                .choices
                .iter()
                .map(|(m, _)| (m.clone(), "confirm.accept".to_string()))
                .collect(),
            selected: c.selected,
        }),
        notice: core.notice.clone(),
        notice_more: core.notice_more(),
        menu: menu_model(core),
        help: help_model(core),
        tree: core.tree_model(),
        popup: core.lsp_popup(),
        signature: core.signature_model(),
        key_target: core.key_target(),
        text_input: core.text_input(),
        key_prefix: core.key_prefix.map(|k| k.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use crate::Core;
    use crate::commands::Keymap;
    use crate::settings::Settings;
    use evo_ui::Capabilities;

    #[test]
    fn menu_heading_keys_show_opener_and_letter_without_alt() {
        let core = Core::new(
            Settings::default(),
            Keymap::defaults(),
            Capabilities::default(),
        );
        let keys = core.display_keys("menu.open_git");
        assert!(keys.iter().any(|k| k == "F10 → G"), "{keys:?}");
        assert!(keys.iter().any(|k| k == "Ctrl+K M → G"), "{keys:?}");
        assert!(keys.iter().all(|k| !k.contains("Alt")), "{keys:?}");
        // どの既定のキーにも Alt を使わない (Alt だけを押して離すのは除く。ADR-0080)。
        for id in [
            "palette.open",
            "view.toggle_wrap",
            "cursor.back",
            "edit.move_lines_up",
        ] {
            assert!(
                core.display_keys(id).iter().all(|k| !k.contains("Alt+")),
                "{id}"
            );
        }
    }
}

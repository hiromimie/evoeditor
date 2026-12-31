//! CSV と TSV の表の表示 (04 §2.5、ADR-0095)。
//!
//! 本文は変えず、区切りの文字を描く幅だけを変えて列をそろえる。ここには、セルの分け方
//! (RFC 4180 に合わせる) と、列の幅の求め方を置く。[`Grid`] を
//! [`DisplayOptions`](crate::layout::DisplayOptions) に入れると、桁の計算と描画の両方が列にそろう。

use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::change::{Assoc, ChangeSet};
use crate::layout::{CellMeasure, DisplayOptions, Glyph, Measure, classify};
use crate::text::Text;

/// 囲みの `"` を閉じる `"` を探す長さ。これより先まで閉じなければ、ただの文字とみなす。
const QUOTE_MAX: usize = 64 * 1024;
/// 幅を持つ列の数の上限。これより右の列はそろえない。
const COLUMNS_MAX: usize = 1024;
/// 区切りの判定で読み比べる文字。先のものを優先する。
const DELIMITERS: [u8; 4] = *b",\t;|";
/// 区切りの判定で見るレコードの数。
const DETECT_RECORDS: usize = 200;
/// 区切りの線。
pub const SEPARATOR: &str = "│";

/// セルの中のどこにいるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// セルの頭
    Start,
    /// 囲みのないセルの中 (囲みを閉じた後に続く文字も)
    Plain,
    /// 囲みの中
    Quoted,
    /// 囲みの中の `"` の直後 (閉じたか、`""` の1つ目)
    QuoteEnd,
}

/// 本文を頭から読み進めるときの状態。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Walker {
    state: State,
    cell: usize,
}

impl Walker {
    const RECORD: Self = Self {
        state: State::Start,
        cell: 0,
    };

    /// 1バイト進める。`literal` は、このバイトがただの文字とみなす `"` か。区切りなら真。
    fn feed(&mut self, b: u8, delim: u8, literal: impl FnOnce() -> bool) -> bool {
        match self.state {
            State::Quoted => {
                if b == b'"' {
                    self.state = State::QuoteEnd;
                }
                return false;
            }
            State::QuoteEnd if b == b'"' => {
                self.state = State::Quoted;
                return false;
            }
            State::Start if b == b'"' => {
                self.state = if literal() {
                    State::Plain
                } else {
                    State::Quoted
                };
                return false;
            }
            _ => {}
        }
        if b == delim {
            self.state = State::Start;
            self.cell += 1;
            return true;
        }
        if matches!(b, b'\n' | b'\r') {
            *self = Self::RECORD;
        } else {
            self.state = State::Plain;
        }
        false
    }
}

/// 列のそろえ方。同じ `id` なら中身も同じ (比べるときとハッシュでは `id` だけを見る)。
#[derive(Debug, Clone)]
pub struct Grid {
    id: u64,
    delim: u8,
    /// 列の始まりの表示の桁 (最後は、最後の列の右の端の次)
    stops: Vec<u32>,
    /// 囲みの続きで始まる行の頭と、そのセルの番号
    cont: Vec<(usize, usize)>,
    /// ただの文字とみなす、セルの頭の `"` の位置
    literal: Vec<usize>,
    /// 区切りの線の幅
    sep: u32,
    /// 空白と、囲みの `"` の幅
    space: u32,
    quote: u32,
}

impl PartialEq for Grid {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Grid {}

impl Hash for Grid {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// 1つのセル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// 本文の範囲 (囲みの `"` を含み、区切りを含まない)
    pub range: Range<usize>,
    /// 中身の範囲 (囲みの `"` を除く)
    pub inner: Range<usize>,
    /// 囲んであるか
    pub quoted: bool,
}

/// 1件 (囲みの中の改行を含めた1行)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// 頭の位置
    pub start: usize,
    /// セル (1つ以上)
    pub cells: Vec<Cell>,
    /// 終わり (改行を除く)
    pub end: usize,
    /// 次の1件の頭 (なければ本文の終わり)
    pub next: usize,
}

impl Record {
    /// 空の行か。
    pub fn is_blank(&self) -> bool {
        self.start == self.end
    }

    /// 位置を含むセルの番号。
    pub fn cell_at(&self, pos: usize) -> usize {
        self.cells
            .partition_point(|c| c.range.end < pos)
            .min(self.cells.len() - 1)
    }
}

impl Grid {
    /// 区切りの文字。
    pub fn delimiter(&self) -> u8 {
        self.delim
    }

    /// 区切りの線の幅。
    pub fn separator_width(&self) -> u32 {
        self.sep
    }

    /// 列の始まりの桁 (試験のため)。
    pub fn stops(&self) -> &[u32] {
        &self.stops
    }

    /// 行の頭が、囲みの続きか。
    pub fn is_continued(&self, line_start: usize) -> bool {
        self.cont
            .binary_search_by_key(&line_start, |(p, _)| *p)
            .is_ok()
    }

    /// 囲みの続きの行を描き始める桁。そのセルの、囲みの `"` の次にそろえる。ほかの行は 0。
    pub fn indent(&self, line_start: usize) -> u32 {
        match self.cont.binary_search_by_key(&line_start, |(p, _)| *p) {
            Ok(i) => {
                let stop = self.stops.get(self.cont[i].1).or(self.stops.last());
                stop.map_or(0, |s| s + self.quote)
            }
            Err(_) => 0,
        }
    }

    fn is_literal(&self, pos: usize) -> bool {
        self.literal.binary_search(&pos).is_ok()
    }

    fn walker_at_line(&self, line_start: usize) -> Walker {
        match self.cont.binary_search_by_key(&line_start, |(p, _)| *p) {
            Ok(i) => Walker {
                state: State::Quoted,
                cell: self.cont[i].1,
            },
            Err(_) => Walker::RECORD,
        }
    }

    /// 行の途中の位置の状態。
    pub(crate) fn walker_at(&self, text: &Text, pos: usize) -> Walker {
        let start = text.line_start(text.line_of(pos));
        let mut w = self.walker_at_line(start);
        self.walk(&mut w, text, start..pos);
        w
    }

    /// 行の中で、表示桁が `col` 以下で始まる最後のセルの頭と、その表示桁。横に長い表を途中から
    /// 描くのに使う。囲みの続きの行は `None` (頭から並べる)。
    pub(crate) fn seek(
        &self,
        text: &Text,
        line: Range<usize>,
        col: u32,
        opts: &DisplayOptions,
        m: &dyn Measure,
    ) -> Option<(usize, u32)> {
        if self.is_continued(line.start) {
            return None;
        }
        let start = line.start;
        let mut w = Walker::RECORD;
        let mut best = (start, 0);
        // 1バイトが1桁を超えない計測でなければ、いつも測る
        let exact = self.space != 1;
        let (mut from, mut from_col, mut odd) = (line.start, 0u32, exact);
        let mut at = line.start;
        for chunk in text.chunks(line) {
            for b in chunk.bytes() {
                let cell = w.cell;
                if at == from && at > start && !b.is_ascii() && joins_back(text, at) {
                    // 区切りと1つの書記素になる文字がある行は、頭から並べる
                    return None;
                }
                if w.feed(b, self.delim, || self.is_literal(at)) {
                    let bytes = u32::try_from(at - from).unwrap_or(u32::MAX);
                    let line_at = self.stops.get(cell + 1).map(|s| s - self.sep);
                    from_col = match line_at {
                        // 測らなくても、列に収まると分かる
                        Some(x) if !odd && from_col.saturating_add(bytes) <= x => x,
                        _ => {
                            let end = from_col + measure(&text.slice_to_string(from..at), opts, m);
                            line_at.map_or(end + self.space, |x| x.max(end))
                        }
                    } + self.sep;
                    (from, odd) = (at + 1, exact);
                    if from_col > col {
                        return Some(best);
                    }
                    best = (from, from_col);
                } else {
                    odd |= matches!(b, 0..=0x1f | 0x7f | 0xc2 | 0xcc..=0xcd | 0xd8 | 0xe1..=0xe3 | 0xef..);
                }
                at += 1;
            }
        }
        Some(best)
    }

    fn walk(&self, w: &mut Walker, text: &Text, range: Range<usize>) {
        let mut at = range.start;
        for chunk in text.chunks(range) {
            for b in chunk.bytes() {
                w.feed(b, self.delim, || self.is_literal(at));
                at += 1;
            }
        }
    }

    /// 書記素1つの見せ方と幅。`w` を進める。
    pub(crate) fn place(
        &self,
        w: &mut Walker,
        g: &str,
        start: usize,
        col: u32,
        opts: &DisplayOptions,
        m: &dyn Measure,
    ) -> Option<(Glyph, u32)> {
        let cell = w.cell;
        let mut separator = false;
        for (i, b) in g.bytes().enumerate() {
            let hit = w.feed(b, self.delim, || self.is_literal(start + i));
            separator |= hit && i == 0;
        }
        if separator {
            // 次の列の始まりの手前に線を引く。はみ出したセルは、すぐ後ろに引く
            let pad = match self.stops.get(cell + 1) {
                Some(stop) => (stop - self.sep).saturating_sub(col),
                None => self.space,
            };
            return Some((Glyph::Separator, pad + self.sep));
        }
        // セルの中のタブは、列の始まりがずれないように同じ幅にする
        (g == "\t").then(|| (Glyph::Tab, m.tab_unit(opts.tab_width)))
    }

    /// 編集に合わせて位置を写す (幅はそのまま)。
    pub fn mapped(&self, cs: &ChangeSet) -> Self {
        let mut g = self.clone();
        g.id = next_id();
        let mut mp = cs.mapper();
        for (p, _) in &mut g.cont {
            *p = mp.map(*p, Assoc::Before);
        }
        g.cont.dedup_by_key(|(p, _)| *p);
        let mut mp = cs.mapper();
        for p in &mut g.literal {
            *p = mp.map(*p, Assoc::After);
        }
        g.literal.dedup();
        g
    }

    /// 位置を含む1件の頭。
    pub fn record_start(&self, text: &Text, pos: usize) -> usize {
        let mut line = text.line_of(pos.min(text.len_bytes()));
        loop {
            let start = text.line_start(line);
            if line == 0 || !self.is_continued(start) {
                return start;
            }
            line -= 1;
        }
    }

    /// `start` から始まる1件を読む。
    pub fn record(&self, text: &Text, start: usize) -> Record {
        let len = text.len_bytes();
        let mut w = Walker::RECORD;
        let mut cells = Vec::new();
        let mut from = start;
        let mut at = start;
        let mut quoted = false;
        let mut end = len;
        let push = |cells: &mut Vec<Cell>, range: Range<usize>, closed: bool| {
            let inner = if closed {
                range.start + 1..range.end - 1
            } else {
                range.clone()
            };
            cells.push(Cell {
                range,
                inner,
                quoted: closed,
            });
        };
        'read: for chunk in text.chunks(start..len) {
            for b in chunk.bytes() {
                let before = w.state;
                let closed = quoted && before == State::QuoteEnd;
                if matches!(b, b'\n' | b'\r') && before != State::Quoted {
                    end = at;
                    break 'read;
                }
                if w.feed(b, self.delim, || self.is_literal(at)) {
                    push(&mut cells, from..at, closed);
                    from = at + 1;
                    quoted = false;
                } else if before == State::Start && w.state == State::Quoted {
                    quoted = true;
                } else if w.state == State::Plain {
                    // 閉じた後ろに文字が続くものは、囲みとして扱わない
                    quoted = false;
                }
                at += 1;
            }
        }
        push(&mut cells, from..end, quoted && w.state == State::QuoteEnd);
        let next = match (end < len, text.byte(end)) {
            (true, b'\r') if text.byte(end + 1) == b'\n' => end + 2,
            (true, _) => end + 1,
            _ => len,
        };
        Record {
            start,
            cells,
            end,
            next,
        }
    }
}

/// 表として読んだ結果。
#[derive(Debug, Clone)]
pub struct Table {
    /// 列のそろえ方
    pub grid: Arc<Grid>,
    /// 最初の1件の列の数
    pub columns: usize,
    /// 空でない件数
    pub records: usize,
    /// 列の数が最初の1件と違う件数
    pub irregular: usize,
}

/// 列の幅の求め方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableOptions {
    /// 区切りの文字
    pub delimiter: u8,
    /// 1つの列の幅の上限
    pub max_width: u32,
    /// 本文の頭から読む長さ (それより後ろは読まない)
    pub limit: usize,
}

/// 本文を読んで、列の幅などを求める。`cancelled` が真を返したら `None`。
pub fn build(
    text: &Text,
    t: &TableOptions,
    opts: &DisplayOptions,
    m: &dyn Measure,
    cancelled: &dyn Fn() -> bool,
) -> Option<Table> {
    let len = text.len_bytes();
    let end = if t.limit < len {
        // 文字の途中で切らない
        let mut e = t.limit;
        while !text.is_char_boundary(e) {
            e -= 1;
        }
        e
    } else {
        len
    };
    let (space, quote) = (m.space(), m.width("\"").max(1));
    // 1バイトが1桁を超えない計測でなければ、いつも測る
    let exact = space != 1;
    let cap = t.max_width.max(1).saturating_mul(space);
    let mut widths: Vec<u32> = Vec::new();
    let mut cont: Vec<(usize, usize)> = Vec::new();
    let mut literal: Vec<usize> = Vec::new();
    let mut w = Walker::RECORD;
    // 読んでいるセルの、今の行の分の始まり
    let mut from = 0;
    // 囲みの続きの行は、囲みの `"` の次の桁から描くので、その分を足す
    let mut lead = 0;
    // 囲みの中の、前の行までの幅の最大
    let mut above = 0;
    // 幅が、バイト数を超えることがある文字を含むか
    let mut odd = exact;
    let mut opened = 0;
    let mut opened_cont = 0;
    let mut record_start = 0;
    let (mut columns, mut records, mut irregular) = (0, 0, 0);
    let mut pos = 0;
    'restart: loop {
        let mut base = pos;
        for chunk in text.chunks(pos..end) {
            if cancelled() {
                return None;
            }
            let bytes = chunk.as_bytes();
            for (i, &b) in bytes.iter().enumerate() {
                let at = base + i;
                let before = w;
                if before.state == State::Quoted && at - opened > QUOTE_MAX {
                    // 閉じない `"`: ただの文字として読み直す
                    literal.push(opened);
                    cont.truncate(opened_cont);
                    w.state = State::Plain;
                    (from, lead, above) = (opened, 0, 0);
                    odd = true;
                    pos = opened + 1;
                    continue 'restart;
                }
                let sep = w.feed(b, t.delimiter, || false);
                let eol = matches!(b, b'\n' | b'\r');
                if before.state == State::Start && w.state == State::Quoted {
                    opened = at;
                    opened_cont = cont.len();
                }
                let width = |from: usize, stop: usize| {
                    if from >= base && stop <= at {
                        measure(&chunk[from - base..stop - base], opts, m)
                    } else {
                        measure(&text.slice_to_string(from..stop), opts, m)
                    }
                };
                if eol && before.state == State::Quoted {
                    let known = widths.get(w.cell).copied().unwrap_or(0).max(above);
                    if known < cap && (odd || lead as usize + at - from > known as usize) {
                        above = above.max(lead + width(from, at));
                    }
                    (from, lead, odd) = (at + 1, quote, exact);
                    if b == b'\n' || text.byte(at + 1) != b'\n' {
                        cont.push((at + 1, w.cell));
                    }
                    continue;
                }
                if !(sep || eol) {
                    odd |= matches!(b, 0..=0x1f | 0x7f | 0xc2 | 0xd8 | 0xe1 | 0xe2 | 0xef..);
                    continue;
                }
                let blank = eol && record_start == at;
                if !blank {
                    let bytes = lead as usize + at - from;
                    grow(&mut widths, before.cell, bytes, odd, cap, || {
                        lead + width(from, at)
                    });
                    grow(&mut widths, before.cell, 0, above > 0, cap, || above);
                }
                (from, lead, above, odd) = (at + 1, 0, 0, exact);
                if eol {
                    if !blank {
                        records += 1;
                        let n = before.cell + 1;
                        if columns == 0 {
                            columns = n;
                        }
                        irregular += usize::from(n != columns);
                    }
                    record_start = at + 1;
                }
            }
            base += chunk.len();
        }
        if w.state == State::Quoted && end == len {
            literal.push(opened);
            cont.truncate(opened_cont);
            w.state = State::Plain;
            (from, lead, above) = (opened, 0, 0);
            odd = true;
            pos = opened + 1;
            continue;
        }
        break;
    }
    if record_start < end {
        // 頭だけを読んだときは、改行の直後で終わることもある
        let from = from.min(end);
        grow(
            &mut widths,
            w.cell,
            lead as usize + end - from,
            odd,
            cap,
            || lead + measure(&text.slice_to_string(from..end), opts, m),
        );
        grow(&mut widths, w.cell, 0, above > 0, cap, || above);
        if end == len {
            records += 1;
            if columns == 0 {
                columns = w.cell + 1;
            }
            irregular += usize::from(w.cell + 1 != columns);
        } else if columns == 0 {
            columns = w.cell + 1;
        }
    }
    let sep = m.width(SEPARATOR).max(1);
    let mut stops = Vec::with_capacity(widths.len() + 1);
    let mut at = 0u32;
    stops.push(0);
    for w in widths {
        at = at.saturating_add(w + space + sep);
        stops.push(at);
    }
    Some(Table {
        grid: Arc::new(Grid {
            id: next_id(),
            delim: t.delimiter,
            stops,
            cont,
            literal,
            sep,
            space,
            quote,
        }),
        columns,
        records,
        irregular,
    })
}

/// 幅を求めずに、セルの分け方だけを読む (レコードごとに調べるとき)。
pub fn split(text: &Text, delimiter: u8, cancelled: &dyn Fn() -> bool) -> Option<Arc<Grid>> {
    let t = TableOptions {
        delimiter,
        max_width: 1,
        limit: usize::MAX,
    };
    build(
        text,
        &t,
        &DisplayOptions::default(),
        &CellMeasure::default(),
        cancelled,
    )
    .map(|t| t.grid)
}

/// 列の幅を、セルの幅まで広げる。測らなくても分かるときは測らない。
fn grow(
    widths: &mut Vec<u32>,
    cell: usize,
    bytes: usize,
    odd: bool,
    cap: u32,
    width: impl FnOnce() -> u32,
) {
    if cell >= COLUMNS_MAX {
        return;
    }
    if widths.len() <= cell {
        widths.resize(cell + 1, 0);
    }
    let now = widths[cell];
    // 幅の広い文字は3バイト以上で2桁なので、ふつうの文字だけなら、幅はバイト数を超えない
    if now >= cap || !odd && bytes <= now as usize {
        return;
    }
    widths[cell] = now.max(width().min(cap));
}

/// `at` の文字が、前の文字に付く (結合文字など) か。
fn joins_back(text: &Text, at: usize) -> bool {
    text.char_at(at).is_some_and(|c| {
        !matches!(c, '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fc}' | '\u{4e00}'..='\u{9fff}')
            && crate::grapheme::grapheme_indices(&format!(",{c}")).len() == 1
    })
}

/// セルの中の文字列の幅 (タブは固定の幅)。
fn measure(s: &str, opts: &DisplayOptions, m: &dyn Measure) -> u32 {
    if !s.bytes().any(|b| !(0x20..0x7f).contains(&b)) {
        return m.width(s);
    }
    let mut n = 0u32;
    for (_, g) in crate::grapheme::grapheme_indices(s) {
        let glyph = classify(g, opts);
        n = n.saturating_add(if glyph == Glyph::Tab {
            m.tab_unit(opts.tab_width)
        } else {
            crate::layout::glyph_width(g, &glyph, 0, opts, m)
        });
    }
    n
}

/// 本文の頭から、区切りの文字を決める。列に分かれるものがなければ `None`。
/// `whole` は `head` が本文の全体か (違えば、最後の途中の1件は見ない)。
pub fn detect_delimiter(head: &str, whole: bool) -> Option<u8> {
    let mut best: Option<(f64, u8)> = None;
    for d in DELIMITERS {
        let counts = record_columns(head, whole, d);
        let Some(mode) = mode(&counts).filter(|n| *n > 1) else {
            continue;
        };
        let same = counts.iter().filter(|n| **n == mode).count();
        let score = same as f64 / counts.len() as f64;
        if score >= 0.5 && best.is_none_or(|(s, _)| score > s) {
            best = Some((score, d));
        }
    }
    best.map(|(_, d)| d)
}

fn mode(v: &[usize]) -> Option<usize> {
    let mut s = v.to_vec();
    s.sort_unstable();
    s.chunk_by(|a, b| a == b)
        .max_by_key(|c| c.len())
        .map(|c| c[0])
}

fn record_columns(head: &str, whole: bool, delim: u8) -> Vec<usize> {
    let mut out = Vec::new();
    let mut w = Walker::RECORD;
    let mut start = 0;
    for (i, b) in head.bytes().enumerate() {
        let n = w.cell + 1;
        let quoted = w.state == State::Quoted;
        w.feed(b, delim, || false);
        if !quoted && matches!(b, b'\n' | b'\r') {
            if start < i {
                out.push(n);
            }
            start = i + 1;
            if out.len() >= DETECT_RECORDS {
                return out;
            }
        }
    }
    if whole && start < head.len() {
        out.push(w.cell + 1);
    }
    out
}

/// セルの値を、本文に書く形にする。区切り、`"`、改行を含むものと `quote` のものは囲む。
pub fn encode_cell(value: &str, delim: u8, quote: bool) -> String {
    let needs = value
        .bytes()
        .any(|b| b == delim || matches!(b, b'"' | b'\n' | b'\r'));
    if needs || quote {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{CellMeasure, layout_range};
    use crate::{Edit, Origin, Reader};
    use proptest::prelude::*;

    const M: CellMeasure = CellMeasure {
        ambiguous_wide: false,
    };

    fn table_of(s: &str, delimiter: u8) -> (Text, Table) {
        let text = Text::from_str(s);
        let t = TableOptions {
            delimiter,
            max_width: 40,
            limit: usize::MAX,
        };
        let r = build(&text, &t, &DisplayOptions::default(), &M, &|| false).unwrap();
        (text, r)
    }

    /// 画面に出る形 (区切りは `│`)。
    fn shown(text: &Text, grid: &Arc<Grid>) -> Vec<String> {
        let opts = DisplayOptions {
            table: Some(grid.clone()),
            ..Default::default()
        };
        (0..text.len_lines())
            .map(|l| {
                let range = text.line_start(l)..text.line_end(l);
                let mut out = " ".repeat(opts.line_indent(range.start) as usize);
                layout_range(text, range, 0, &opts, &M, |g| {
                    match g.glyph {
                        Glyph::Separator => {
                            out.push_str(&" ".repeat(g.width as usize - 1));
                            out.push('│');
                        }
                        Glyph::Tab => out.push_str(&"·".repeat(g.width as usize)),
                        _ => out.push_str(&text.slice_to_string(g.start..g.start + g.len)),
                    }
                    true
                });
                out
            })
            .collect()
    }

    fn records(text: &Text, grid: &Grid) -> Vec<Vec<String>> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < text.len_bytes() {
            let r = grid.record(text, at);
            out.push(
                r.cells
                    .iter()
                    .map(|c| text.slice_to_string(c.range.clone()))
                    .collect(),
            );
            at = r.next;
        }
        out
    }

    #[test]
    fn columns_are_aligned() {
        let (text, t) = table_of("品名,数量,備考\r\nりんご,10,赤い\r\nぶどう酒,5,\r\n", b',');
        assert_eq!(
            shown(&text, &t.grid),
            [
                "品名     │数量 │備考",
                "りんご   │10   │赤い",
                "ぶどう酒 │5    │",
                ""
            ]
        );
        assert_eq!((t.columns, t.records, t.irregular), (3, 3, 0));
    }

    #[test]
    fn quoted_cells_keep_delimiters_and_newlines() {
        let s = "a,\"1,000\",x\nb,\"上\n下\",y\nc,\"\"\"q\"\"\",z\n";
        let (text, t) = table_of(s, b',');
        assert_eq!(
            shown(&text, &t.grid),
            [
                "a │\"1,000\" │x",
                "b │\"上",
                "    下\"    │y",
                "c │\"\"\"q\"\"\" │z",
                ""
            ]
        );
        assert_eq!((t.records, t.irregular), (3, 0));
        let r = t.grid.record(&text, 0);
        assert!(r.cells[1].quoted);
        assert_eq!(text.slice_to_string(r.cells[1].inner.clone()), "1,000");
        // 続きの行からも、1件の頭が分かる
        let inside = s.find('下').unwrap();
        assert_eq!(t.grid.record_start(&text, inside), s.find("b,").unwrap());
        assert_eq!(t.grid.record(&text, r.next).cells.len(), 3);
    }

    #[test]
    fn an_unclosed_quote_is_a_plain_character() {
        let (text, t) = table_of("a,b\n\"x,1\ny,2\n", b',');
        assert_eq!(t.irregular, 0);
        assert_eq!(
            records(&text, &t.grid),
            [vec!["a", "b"], vec!["\"x", "1"], vec!["y", "2"]]
        );
        // 64KB より先で閉じるものも、囲みにしない
        let far = format!("a,b\n\"x,1\n{}\"z\",3\n", "y,2\n".repeat(20_000));
        let (_, t) = table_of(&far, b',');
        assert_eq!((t.records, t.irregular), (20_003, 0));
    }

    #[test]
    fn wide_cells_overflow_and_the_rest_catches_up() {
        let long = "あ".repeat(30);
        let (text, t) = table_of(&format!("{long},b,c\nx,y,z\n"), b',');
        assert_eq!(t.grid.stops(), [0, 42, 45, 48]);
        let s = shown(&text, &t.grid);
        assert_eq!(s[0], format!("{long}│b│c"));
        assert_eq!(s[1], format!("x{}│y │z", " ".repeat(40)));
    }

    #[test]
    fn tabs_inside_cells_have_a_fixed_width() {
        let (text, t) = table_of("a\tb,c\nabc\td,e\n", b',');
        assert_eq!(shown(&text, &t.grid)[..2], ["a····b   │c", "abc····d │e"]);
        // TSV では、タブが区切り
        let (text, t) = table_of("a\tb\n\t\n", b'\t');
        assert_eq!(shown(&text, &t.grid)[..2], ["a │b", "  │"]);
    }

    #[test]
    fn blank_lines_are_not_records() {
        let (_, t) = table_of("a,b\n\nc,d\nx\n\n", b',');
        assert_eq!((t.columns, t.records, t.irregular), (2, 3, 1));
    }

    #[test]
    fn delimiters_are_detected() {
        assert_eq!(detect_delimiter("a,b\n1,2\n", true), Some(b','));
        assert_eq!(detect_delimiter("a\tb,c\n1\t2\n3\t4\n", true), Some(b'\t'));
        assert_eq!(detect_delimiter("a;b;c\n1,5;2;3\n", true), Some(b';'));
        assert_eq!(detect_delimiter("これは文章です。\n次の行。\n", true), None);
        assert_eq!(detect_delimiter("", true), None);
        // 途中で切れた最後の1件は見ない
        assert_eq!(detect_delimiter("a|b|c\n1", false), Some(b'|'));
    }

    #[test]
    fn the_head_alone_can_be_measured() {
        let text = Text::from_str(&"あい,b\n".repeat(1000));
        let t = TableOptions {
            delimiter: b',',
            max_width: 40,
            limit: 100,
        };
        let r = build(&text, &t, &DisplayOptions::default(), &M, &|| false).unwrap();
        assert_eq!(r.grid.stops()[1], 6);
        assert_eq!((r.columns, r.irregular), (2, 0));
        assert!(build(&text, &t, &DisplayOptions::default(), &M, &|| true).is_none());
    }

    #[test]
    fn cells_are_encoded() {
        assert_eq!(encode_cell("a b", b',', false), "a b");
        assert_eq!(encode_cell("1,000", b',', false), "\"1,000\"");
        assert_eq!(encode_cell("a\"b", b'\t', false), "\"a\"\"b\"");
        assert_eq!(encode_cell("x", b',', true), "\"x\"");
    }

    /// 比べる相手: 1文字ずつ読む、素直な読み方。
    fn plain_parse(s: &str) -> Vec<Vec<String>> {
        let b: Vec<char> = s.chars().collect();
        let mut out = Vec::new();
        let (mut row, mut cell) = (Vec::new(), String::new());
        let mut i = 0;
        let mut head = true;
        while i < b.len() {
            if head && b[i] == '"' {
                let mut j = i + 1;
                let close = loop {
                    match b.get(j) {
                        None => break None,
                        Some('"') if b.get(j + 1) == Some(&'"') => j += 2,
                        Some('"') => break Some(j),
                        Some(_) => j += 1,
                    }
                };
                if let Some(j) = close {
                    cell.extend(&b[i..=j]);
                    i = j + 1;
                    head = false;
                    continue;
                }
            }
            head = false;
            match b[i] {
                ',' => {
                    row.push(std::mem::take(&mut cell));
                    head = true;
                }
                '\n' | '\r' => {
                    if b[i] == '\r' && b.get(i + 1) == Some(&'\n') {
                        i += 1;
                    }
                    row.push(std::mem::take(&mut cell));
                    out.push(std::mem::take(&mut row));
                    head = true;
                }
                c => cell.push(c),
            }
            i += 1;
        }
        if !row.is_empty() || !cell.is_empty() {
            row.push(cell);
            out.push(row);
        }
        out
    }

    fn csv() -> impl Strategy<Value = String> {
        proptest::collection::vec(
            prop_oneof![
                Just("a"),
                Just("あ"),
                Just("か\u{3099}"),
                Just("\u{301}"),
                Just("\t"),
                Just("\u{200B}"),
                Just(","),
                Just(","),
                Just("\""),
                Just("\""),
                Just("\"\""),
                Just("\n"),
                Just("\r\n"),
                Just("\r"),
            ],
            0..60,
        )
        .prop_map(|v| v.concat())
    }

    proptest! {
        #[test]
        fn cells_match_a_plain_parser(s in csv()) {
            let (text, t) = table_of(&s, b',');
            let expected = plain_parse(&s);
            prop_assert_eq!(&records(&text, &t.grid), &expected);
            let full: Vec<_> = expected.iter().filter(|r| r.len() > 1 || !r[0].is_empty()).collect();
            prop_assert_eq!(t.records, full.len());
            let first = full.first().map_or(0, |r| r.len());
            prop_assert_eq!(t.columns, first);
            prop_assert_eq!(t.irregular, full.iter().filter(|r| r.len() != first).count());
        }

        /// 囲みの中に改行があっても、幅の上限を超えなければ、線はいつも列の終わりに来る。
        #[test]
        fn separators_end_at_the_column(s in csv()) {
            let text = Text::from_str(&s);
            let t = TableOptions { delimiter: b',', max_width: 10_000, limit: usize::MAX };
            let grid = build(&text, &t, &DisplayOptions::default(), &M, &|| false).unwrap().grid;
            let opts = DisplayOptions { table: Some(grid.clone()), ..Default::default() };
            let mut cache = crate::colcache::ColumnCache::new();
            for l in 0..text.len_lines() {
                let (start, end) = (text.line_start(l), text.line_end(l));
                let mut seps = Vec::new();
                layout_range(&text, start..end, 0, &opts, &M, |g| {
                    if g.glyph == Glyph::Separator { seps.push(g.col + g.width); }
                    true
                });
                for x in seps {
                    prop_assert!(grid.stops().contains(&x), "{} {:?}", x, grid.stops());
                }
                // 続きの行も、行の頭と終わりの桁の求め方がそろう
                let indent = opts.line_indent(start);
                for pos in [start, end] {
                    let col = crate::layout::column_of(&text, pos, &opts, &M);
                    prop_assert!(col >= indent);
                    prop_assert_eq!(cache.column_at(&Reader::new(&text), pos, &opts, &M).col, col);
                }
                for col in 0..indent {
                    prop_assert_eq!(cache.pos_at_column(&Reader::new(&text), l, col, &opts, &M), start);
                }
            }
        }

        /// 行の途中から並べても、頭から並べたときと同じ桁になる。
        #[test]
        fn layout_from_the_middle_agrees(s in csv()) {
            let (text, t) = table_of(&s, b',');
            let opts = DisplayOptions { table: Some(t.grid.clone()), ..Default::default() };
            for l in 0..text.len_lines() {
                let end = text.line_end(l);
                let mut all = Vec::new();
                layout_range(&text, text.line_start(l)..end, 0, &opts, &M, |g| { all.push(g); true });
                for (i, g) in all.iter().enumerate() {
                    let mut rest = Vec::new();
                    layout_range(&text, g.start..end, g.col, &opts, &M, |g| { rest.push(g); true });
                    prop_assert_eq!(&rest[..], &all[i..]);
                }
            }
        }

        /// 途中のセルから並べ始める所は、頭から並べたときの同じ所と、桁がそろう。
        #[test]
        fn seek_agrees_with_the_full_layout(
            rows in proptest::collection::vec(proptest::collection::vec(
                "[ab\"\\t\u{0}\u{7f}\u{ad}\u{85}\u{e9}\u{301}\u{3042}\u{3000}\u{3099}\u{200b}\u{202e}\u{61c}\u{e000}\u{fdd0}\u{ff71}\u{2500}\u{1f468}\u{1f1ef}\u{180e}\u{5d0}]{0,6}",
                1..14), 1..5),
            wide in proptest::bool::ANY,
            cap in 1usize..12,
        ) {
            let s = rows.iter().map(|r| r.join(",")).collect::<Vec<_>>().join("\n");
            let text = Text::from_str(&s);
            let m = CellMeasure { ambiguous_wide: wide };
            let t = TableOptions { delimiter: b',', max_width: cap as u32, limit: usize::MAX };
            let grid = build(&text, &t, &DisplayOptions::default(), &m, &|| false).unwrap().grid;
            let opts = DisplayOptions { table: Some(grid.clone()), ..Default::default() };
            for l in 0..text.len_lines() {
                let line = text.line_start(l)..text.line_end(l);
                let mut all = Vec::new();
                layout_range(&text, line.clone(), 0, &opts, &m, |g| { all.push((g.start, g.col)); true });
                let last = all.last().map_or(0, |g| g.1) + 3;
                for col in 0..last {
                    let Some((at, c)) = grid.seek(&text, line.clone(), col, &opts, &m) else { continue };
                    prop_assert!(c <= col, "{} {}", c, col);
                    if at < line.end {
                        prop_assert!(all.contains(&(at, c)), "{:?} {} {:?} {:?}", s, col, (at, c), all);
                    }
                }
            }
        }

        /// 引用符と改行に触れない編集なら、写したものと求め直したもので、分け方が同じになる。
        #[test]
        fn mapped_grids_split_the_same(s in csv(), at in 0usize..200, ins in "[ab,]{0,3}") {
            let (mut text, t) = table_of(&s, b',');
            let mut at = at.min(text.len_bytes());
            while !text.is_char_boundary(at) { at -= 1; }
            // `"` の隣では囲みの始まりと終わりが変わるので、除く
            let near = |i: usize| matches!(text.byte(i), b'"');
            prop_assume!(!near(at) && !(at > 0 && near(at - 1)));
            // CRLF の間に入れると行が増えるので、除く (編集では入らない)
            prop_assume!(!(at > 0 && text.byte(at - 1) == b'\r' && text.byte(at) == b'\n'));
            let cs = ChangeSet::from_edits(&text, Origin::User, [Edit::new(at..at, ins)]);
            let g = t.grid.mapped(&cs);
            cs.apply(&mut text);
            let (_, fresh) = table_of(&text.to_string_lossless(), b',');
            prop_assert_eq!(records(&text, &g), records(&text, &fresh.grid));
            for l in 0..text.len_lines() {
                let p = text.line_start(l);
                prop_assert_eq!(g.record_start(&text, p), fresh.grid.record_start(&text, p));
            }
        }
    }
}

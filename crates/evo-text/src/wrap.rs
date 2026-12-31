//! 折り返し (FR-106、ADR-0052、05 §4.5)。
//!
//! 論理行を画面の幅で表示行に分ける。英語などの単語の途中では折らず、空白や
//! 全角の文字の前後で折る。1語が幅を超えるときは途中で折る。禁則は追い出しだけで守る。
//!
//! とても長い行でも計算を短く保つため、行を [`CHUNK`] バイトごとの固定の区切りに分け、
//! 区切りでは必ず表示行を改める (折り返しの目印。ADR-0033)。表示行の始まりは、
//! その区切りから前へ数えるだけで求まる。

use unicode_width::UnicodeWidthChar;

use crate::grapheme::{is_grapheme_boundary, next_grapheme_boundary};
use crate::layout::{DisplayOptions, Glyph, Measure, layout_range, layout_with};
use crate::reader::{LineSpan, Reader};
use crate::text::Text;

/// 折り返しの目印の間隔 (バイト)。これより短い行は区切らない。
pub const CHUNK: usize = 16 * 1024;

/// 折り返しの設定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WrapOptions {
    /// 本文の幅 (計測の単位)
    pub width: u32,
    /// 禁則を守るか (`display.kinsoku`)
    pub kinsoku: bool,
    /// 続きの表示行を、論理行の字下げにそろえるか (`display.wrap_indent`。ADR-0104)
    pub indent: bool,
}

/// 表示行 (本文のバイトの範囲。改行を含まない)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// 論理行
    pub line: usize,
    /// 始まり
    pub start: usize,
    /// 終わり (含まない)。論理行の最後の表示行なら、行の終わり (改行の前)
    pub end: usize,
    /// 論理行の最後の表示行か
    pub last: bool,
    /// 描き始める桁 (字下げをそろえた続きの行だけ 0 より大きい)
    pub indent: u32,
}

/// 行頭に来てはいけない文字 (05 §4.5)。
pub fn is_no_line_start(c: char) -> bool {
    matches!(
        c,
        '、' | '。'
            | '，'
            | '．'
            | '・'
            | '：'
            | '；'
            | '？'
            | '！'
            | '‼'
            | '⁇'
            | '⁈'
            | '⁉'
            | '）'
            | '］'
            | '｝'
            | '」'
            | '』'
            | '】'
            | '〕'
            | '〉'
            | '》'
            | '〙'
            | '〗'
            | '〟'
            | '’'
            | '”'
            | '｠'
            | '»'
            | 'ゝ'
            | 'ゞ'
            | 'ヽ'
            | 'ヾ'
            | '々'
            | ','
            | '.'
            | ':'
            | ';'
            | '?'
            | '!'
            | ')'
            | ']'
            | '}'
    )
}

/// 行末に来てはいけない文字 (05 §4.5)。
pub fn is_no_line_end(c: char) -> bool {
    matches!(
        c,
        '（' | '［'
            | '｛'
            | '「'
            | '『'
            | '【'
            | '〔'
            | '〈'
            | '《'
            | '〘'
            | '〖'
            | '〝'
            | '‘'
            | '“'
            | '｟'
            | '«'
            | '('
            | '['
            | '{'
    )
}

/// 区切りの番号 `k` の始まり (書記素の境界にそろえる)。
fn chunk_at(text: &Text, line_start: usize, line_end: usize, k: usize) -> usize {
    if k == 0 {
        return line_start;
    }
    let mut b = (line_start + k * CHUNK).min(line_end);
    while b < line_end && !text.is_char_boundary(b) {
        b += 1;
    }
    if b < line_end && !is_grapheme_boundary(text, b) {
        b = next_grapheme_boundary(text, b).min(line_end);
    }
    b
}

/// `pos` を含む区切りの (始まり, 終わり)。
fn chunk_of(text: &Text, line_start: usize, line_end: usize, pos: usize) -> (usize, usize) {
    let mut k = pos.saturating_sub(line_start) / CHUNK;
    loop {
        let s = chunk_at(text, line_start, line_end, k);
        if s <= pos || k == 0 {
            return (s, chunk_at(text, line_start, line_end, k + 1));
        }
        k -= 1;
    }
}

/// 折れる場所を探すための、並べた書記素。
#[derive(Clone, Copy)]
struct Item {
    start: usize,
    first: char,
    /// 空白 (後ろで折れる)
    space: bool,
    /// 半角の語の文字 (前後が同じなら間で折らない)
    word: bool,
}

fn item(g: &str, start: usize, glyph: &Glyph) -> Item {
    let first = g.chars().next().unwrap_or(' ');
    let space = matches!(glyph, Glyph::Tab) || first == ' ' || first == '\u{3000}';
    let word = matches!(glyph, Glyph::Text)
        && !space
        && first.width().unwrap_or(1) == 1
        && !first.is_whitespace();
    Item {
        start,
        first,
        space,
        word,
    }
}

/// `items[i]` の前で折れるか。
fn can_break_before(items: &[Item], i: usize) -> bool {
    if i == 0 {
        return false;
    }
    let (a, b) = (items[i - 1], items[i]);
    a.space || !(a.word && b.word)
}

/// 禁則に当たらないか。
fn kinsoku_ok(items: &[Item], i: usize) -> bool {
    !is_no_line_start(items[i].first) && !is_no_line_end(items[i - 1].first)
}

/// 論理行の続きの表示行を描き始める桁。頭の空白の幅にし、本文の幅の半分を超えるなら下げない。
fn continued_indent(
    text: &Text,
    line_start: usize,
    line_end: usize,
    opts: &DisplayOptions,
    m: &dyn Measure,
    wo: &WrapOptions,
) -> u32 {
    if !wo.indent {
        return 0;
    }
    let max = wo.width / 2;
    let mut col = 0;
    // 空白でない文字が見つかるまで `None` (空白だけの行は下げない)
    let mut found = None;
    // 表示行の長さと同じく、見る範囲を限る
    let mut end = (line_start + (max as usize + 2) * 4).min(line_end);
    while !text.is_char_boundary(end) {
        end += 1;
    }
    layout_with(&Reader::new(text), line_start..end, 0, opts, m, |g, s| {
        let space = matches!(g.glyph, Glyph::Tab) || s.starts_with([' ', '\u{3000}']);
        if !space {
            found = Some(col);
            return false;
        }
        col = g.col + g.width;
        col <= max
    });
    found.unwrap_or(0)
}

fn is_blank(text: &Text, range: std::ops::Range<usize>) -> bool {
    text.chunks(range)
        .all(|c| c.chars().all(|c| matches!(c, ' ' | '\t' | '\u{3000}')))
}

/// `start` から始まる表示行の終わり (区切りの終わり `limit` まで)。`indent` は描き始める桁。
/// `floor` までの所では、語の途中になっても折らない。
#[expect(clippy::too_many_arguments, reason = "折り返しの中だけで使う")]
fn row_end(
    r: &Reader<'_>,
    start: usize,
    floor: usize,
    indent: u32,
    limit: usize,
    opts: &DisplayOptions,
    m: &dyn Measure,
    wo: &WrapOptions,
    items: &mut Vec<Item>,
) -> usize {
    let width = wo.width.max(1);
    items.clear();
    let mut overflow: Option<usize> = None;
    // 1つの表示行に入る本文は幅の数倍のバイトまでなので、その先は並べない
    let mut scan_end = (start + (width as usize + 1) * 16).min(limit);
    while scan_end < limit && !r.is_char_boundary(scan_end) {
        scan_end += 1;
    }
    if scan_end < limit && !is_grapheme_boundary(r.text(), scan_end) {
        scan_end = next_grapheme_boundary(r.text(), scan_end).min(limit);
    }
    // 並べた最後の書記素の終わり
    let mut end = start;
    layout_with(r, start..scan_end, indent, opts, m, |g, s| {
        let over = g.col + g.width > width && g.col > indent && !items.is_empty();
        items.push(item(s, g.start, &g.glyph));
        end = g.start + g.len;
        if over {
            // 空白は幅を超えても前の行に残す (次の行の頭に空白を出さない)
            let stay = matches!(g.glyph, Glyph::Tab) || s.starts_with(' ');
            overflow = Some(items.len() - usize::from(!stay));
        }
        !over
    });
    let Some(over) = overflow else {
        // 幅のない文字ばかりが続いたときは、並べた所で区切る
        return scan_end;
    };
    if over >= items.len() {
        // 幅を超えた空白の後ろで折る
        return end.min(limit);
    }
    // 幅に収まる最後の位置から前へ、折れる場所を探す
    let fits = over;
    let pick =
        |ok: &dyn Fn(usize) -> bool| (1..=fits).rev().find(|&i| items[i].start > floor && ok(i));
    let i = if wo.kinsoku {
        pick(&|i| can_break_before(items, i) && kinsoku_ok(items, i))
            // 1語が幅を超える: 途中で折る。禁則に当たれば少しだけ前へ追い出す
            .or_else(|| {
                (fits.saturating_sub(4).max(1)..=fits)
                    .rev()
                    .find(|&i| kinsoku_ok(items, i))
            })
            .or_else(|| pick(&|i| can_break_before(items, i)))
            .unwrap_or(fits)
    } else {
        pick(&|i| can_break_before(items, i)).unwrap_or(fits)
    };
    items[i.max(1)].start
}

/// 論理行 `line` の、`from` (表示行の始まり) からの表示行を順に `f` に渡す。`f` が false を返したら止める。
pub fn rows_from(
    text: &Text,
    line: usize,
    from: usize,
    opts: &DisplayOptions,
    m: &dyn Measure,
    wo: &WrapOptions,
    mut f: impl FnMut(Row) -> bool,
) {
    let reader = Reader::new(text);
    let LineSpan {
        start: line_start,
        end: line_end,
        ..
    } = reader.line(line);
    let mut s = from.clamp(line_start, line_end);
    if line_start == line_end {
        f(Row {
            line,
            start: line_start,
            end: line_end,
            last: true,
            indent: 0,
        });
        return;
    }
    let mut continued = None;
    let mut items = Vec::new();
    // 区切りの終わり。越えるまで求め直さない
    let mut chunk_end = s;
    while s < line_end {
        if s >= chunk_end {
            (_, chunk_end) = chunk_of(text, line_start, line_end, s);
        }
        let limit = chunk_end.max(s + 1).min(line_end);
        let indent = if s == line_start {
            0
        } else {
            *continued
                .get_or_insert_with(|| continued_indent(text, line_start, line_end, opts, m, wo))
        };
        let mut end_after =
            |floor| row_end(&reader, s, floor, indent, limit, opts, m, wo, &mut items);
        let mut e = end_after(s).clamp(s + 1, limit);
        if wo.indent && s == line_start && e < limit && is_blank(text, s..e) {
            // 続きの行も同じだけ下がるので、字下げのすぐ後ろで折っても語は入らない
            let c = continued_indent(text, line_start, line_end, opts, m, wo);
            if c > 0 {
                e = end_after(e).clamp(s + 1, limit);
            }
        }
        let e = if reader.is_char_boundary(e) { e } else { limit };
        let last = e >= line_end;
        if !f(Row {
            line,
            start: s,
            end: if last { line_end } else { e },
            last,
            indent,
        }) {
            return;
        }
        s = e;
    }
}

/// `pos` を含む表示行。表示行の境目の位置は、後ろの表示行に含める。
pub fn row_of(
    text: &Text,
    pos: usize,
    opts: &DisplayOptions,
    m: &dyn Measure,
    wo: &WrapOptions,
) -> Row {
    let pos = pos.min(text.len_bytes());
    let line = text.line_of(pos);
    let line_start = text.line_start(line);
    let line_end = text.line_end(line);
    let pos = pos.min(line_end);
    let (cs, _) = chunk_of(text, line_start, line_end, pos);
    let mut found = Row {
        line,
        start: cs,
        end: line_end,
        last: true,
        indent: 0,
    };
    rows_from(text, line, cs, opts, m, wo, |r| {
        found = r;
        !(pos < r.end || r.last)
    });
    found
}

/// `start` (表示行の始まり) から始まる表示行。
pub fn row_starting(
    text: &Text,
    line: usize,
    start: usize,
    opts: &DisplayOptions,
    m: &dyn Measure,
    wo: &WrapOptions,
) -> Row {
    let mut found = Row {
        line,
        start,
        end: text.line_end(line),
        last: true,
        indent: 0,
    };
    rows_from(text, line, start, opts, m, wo, |r| {
        found = r;
        false
    });
    found
}

/// 次の表示行。文書の最後の表示行なら `None`。
pub fn next_row(
    text: &Text,
    row: &Row,
    opts: &DisplayOptions,
    m: &dyn Measure,
    wo: &WrapOptions,
) -> Option<Row> {
    if !row.last {
        return Some(row_starting(text, row.line, row.end, opts, m, wo));
    }
    if row.line + 1 < text.len_lines() {
        let line = row.line + 1;
        return Some(row_starting(text, line, text.line_start(line), opts, m, wo));
    }
    None
}

/// 前の表示行。文書の最初の表示行なら `None`。
pub fn prev_row(
    text: &Text,
    row: &Row,
    opts: &DisplayOptions,
    m: &dyn Measure,
    wo: &WrapOptions,
) -> Option<Row> {
    let (r, moved) = step(text, row, -1, opts, m, wo);
    (moved == 1).then_some(r)
}

/// 表示行で `delta` 行動く。文書の端で止まる。戻り値は (着いた表示行, 動いた行数)。
pub fn step(
    text: &Text,
    row: &Row,
    delta: i64,
    opts: &DisplayOptions,
    m: &dyn Measure,
    wo: &WrapOptions,
) -> (Row, u64) {
    let want = delta.unsigned_abs();
    let mut r = *row;
    let mut moved = 0;
    if delta >= 0 {
        while moved < want {
            match next_row(text, &r, opts, m, wo) {
                Some(n) => r = n,
                None => break,
            }
            moved += 1;
        }
        return (r, moved);
    }
    // 上へ: 区切りの中の表示行の始まりをまとめて求め、後ろから取る
    while moved < want {
        let line_start = text.line_start(r.line);
        let (line, end) = if r.start > line_start {
            (r.line, r.start)
        } else if r.line > 0 {
            let l = r.line - 1;
            // 前の論理行の最後の表示行も含めて数えるため、行の終わりの次を終わりにする
            (l, text.line_end(l) + 1)
        } else {
            break;
        };
        let ls = text.line_start(line);
        let le = text.line_end(line);
        let (cs, _) = chunk_of(text, ls, le, (end - 1).min(le));
        let mut rows: Vec<Row> = Vec::new();
        rows_from(text, line, cs, opts, m, wo, |x| {
            if x.start < end {
                rows.push(x);
                x.end < end && !x.last
            } else {
                false
            }
        });
        if rows.is_empty() {
            break;
        }
        while moved < want {
            match rows.pop() {
                Some(x) => {
                    r = x;
                    moved += 1;
                }
                None => break,
            }
        }
    }
    (r, moved)
}

/// 表示行の中の `pos` の表示桁。
pub fn col_in_row(
    text: &Text,
    row: &Row,
    pos: usize,
    opts: &DisplayOptions,
    m: &dyn Measure,
) -> u32 {
    let mut col = row.indent;
    layout_range(
        text,
        row.start..pos.clamp(row.start, row.end),
        row.indent,
        opts,
        m,
        |g| {
            col = g.col + g.width;
            true
        },
    );
    col
}

/// 表示行の中で、表示桁 `col` に当たる書記素の境界。後ろに表示行が続くなら、その境目の手前で止める。
pub fn pos_in_row(
    text: &Text,
    row: &Row,
    col: u32,
    opts: &DisplayOptions,
    m: &dyn Measure,
) -> usize {
    let mut result = row.end;
    let mut last_start = row.start;
    layout_range(text, row.start..row.end, row.indent, opts, m, |g| {
        last_start = g.start;
        if g.col + g.width > col {
            result = g.start;
            return false;
        }
        true
    });
    if result == row.end && !row.last && row.end > row.start {
        // 境目の位置は次の表示行に属するので、この行の最後の書記素の前に置く
        return last_start;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::CellMeasure;

    fn rows(s: &str, width: u32, kinsoku: bool) -> Vec<String> {
        let t = Text::from_str(s);
        let o = DisplayOptions::default();
        let m = CellMeasure::default();
        let wo = WrapOptions {
            width,
            kinsoku,
            indent: false,
        };
        let mut out = Vec::new();
        for line in 0..t.len_lines() {
            rows_from(&t, line, t.line_start(line), &o, &m, &wo, |r| {
                out.push(t.slice_to_string(r.start..r.end));
                true
            });
        }
        out
    }

    #[test]
    fn breaks_at_spaces() {
        assert_eq!(
            rows("hello world foo", 8, true),
            vec!["hello ", "world ", "foo"]
        );
        // 1語が幅を超えるときは途中で折る
        assert_eq!(rows("abcdefghij", 4, true), vec!["abcd", "efgh", "ij"]);
        assert_eq!(rows("", 4, true), vec![""]);
        assert_eq!(rows("ab\ncd", 4, true), vec!["ab", "cd"]);
    }

    #[test]
    fn japanese_and_kinsoku() {
        // 全角は1文字ずつ折れる (幅 6 に 3 文字)
        assert_eq!(rows("あいうえお", 6, true), vec!["あいう", "えお"]);
        // 句点は行頭に来ないので、前の文字と一緒に追い出す
        assert_eq!(rows("あいう。えお", 6, true), vec!["あい", "う。え", "お"]);
        assert_eq!(rows("あいう。えお", 6, false), vec!["あいう", "。えお"]);
        // 始めかっこは行末に来ない
        assert_eq!(rows("あい「う」", 6, true), vec!["あい", "「う」"]);
    }

    #[test]
    fn row_lookup_and_columns() {
        let t = Text::from_str("hello world foo\nx");
        let o = DisplayOptions::default();
        let m = CellMeasure::default();
        let wo = WrapOptions {
            width: 8,
            kinsoku: true,
            indent: true,
        };
        let r = row_of(&t, 7, &o, &m, &wo);
        assert_eq!((r.start, r.end, r.last), (6, 12, false));
        // 境目は後ろの表示行
        assert_eq!(row_of(&t, 6, &o, &m, &wo).start, 6);
        assert_eq!(col_in_row(&t, &r, 8, &o, &m), 2);
        assert_eq!(pos_in_row(&t, &r, 2, &o, &m), 8);
        assert_eq!(pos_in_row(&t, &r, 100, &o, &m), 11);
        let p = prev_row(&t, &r, &o, &m, &wo).unwrap();
        assert_eq!((p.start, p.end), (0, 6));
        assert!(prev_row(&t, &p, &o, &m, &wo).is_none());
        let last = row_of(&t, 15, &o, &m, &wo);
        assert!(last.last);
        assert_eq!(next_row(&t, &last, &o, &m, &wo).map(|r| r.start), Some(16));
        let x = row_of(&t, 16, &o, &m, &wo);
        assert_eq!(step(&t, &x, -3, &o, &m, &wo), (p, 3));
        assert_eq!(step(&t, &p, 5, &o, &m, &wo), (x, 3));
    }

    #[test]
    fn continued_rows_line_up_with_the_indent() {
        let o = DisplayOptions::default();
        let m = CellMeasure::default();
        let wo = WrapOptions {
            width: 12,
            kinsoku: true,
            indent: true,
        };
        let rows = |s: &str| {
            let t = Text::from_str(s);
            let mut out = Vec::new();
            rows_from(&t, 0, 0, &o, &m, &wo, |r| {
                assert_eq!(row_of(&t, r.start, &o, &m, &wo), r);
                // 行の中の位置と桁は行き来できる
                assert_eq!(col_in_row(&t, &r, r.start, &o, &m), r.indent);
                assert_eq!(pos_in_row(&t, &r, r.indent, &o, &m), r.start);
                // 字下げの所を指すと、その表示行の頭
                assert_eq!(pos_in_row(&t, &r, 0, &o, &m), r.start);
                assert!(col_in_row(&t, &r, r.end, &o, &m) <= wo.width + 1);
                out.push((r.indent, t.slice_to_string(r.start..r.end)));
                true
            });
            out
        };
        let own = |v: &[(u32, &str)]| -> Vec<(u32, String)> {
            v.iter().map(|(i, s)| (*i, (*s).to_owned())).collect()
        };
        assert_eq!(
            rows("  hello world foo"),
            own(&[(0, "  hello "), (2, "world foo")])
        );
        assert_eq!(rows("\tabcdefgh ij"), own(&[(0, "\tabcdefgh "), (4, "ij")]));
        assert_eq!(
            rows("\u{3000}あいうえおかき"),
            own(&[(0, "\u{3000}あいうえお"), (2, "かき")])
        );
        // 幅の半分までは下げ、超えたら下げない
        assert_eq!(rows("      abcdefgh")[1], (6, "gh".to_owned()));
        assert_eq!(rows("       abcdefgh")[1], (0, "abcdefgh".to_owned()));
        // 字下げのない行と、空白だけの行
        assert_eq!(rows("abcdefghijklmn")[1].0, 0);
        assert!(rows(&" ".repeat(40)).iter().all(|r| r.0 == 0));
        // 途中の表示行から数えても同じ
        let t = Text::from_str("  hello world foo bar baz");
        let last = row_of(&t, t.len_bytes(), &o, &m, &wo);
        assert_eq!(last.indent, 2);
        let first = step(&t, &last, -9, &o, &m, &wo).0;
        assert_eq!((first.start, first.indent), (0, 0));
        assert_eq!(step(&t, &first, 9, &o, &m, &wo).0, last);
    }

    #[test]
    fn long_lines_restart_at_chunks() {
        let s = "abc ".repeat(CHUNK / 2);
        let t = Text::from_str(&s);
        let o = DisplayOptions::default();
        let m = CellMeasure::default();
        let wo = WrapOptions {
            width: 10,
            kinsoku: true,
            indent: true,
        };
        // 区切りの近くの位置でも、区切りから数えて表示行が決まる
        let r = row_of(&t, CHUNK + 5, &o, &m, &wo);
        assert!(r.start >= CHUNK && r.start <= CHUNK + 5, "{r:?}");
        let r2 = row_of(&t, CHUNK - 1, &o, &m, &wo);
        assert!(r2.end <= CHUNK, "{r2:?}");
    }
}

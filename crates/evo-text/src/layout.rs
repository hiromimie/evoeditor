//! 表示桁と表示の規則 (05 §4.4、ADR-0031)。evo-layout を切り出すまでの置き場所 (02 §1.2)。
//!
//! 本文の書記素を、画面にどう出すか (そのまま、タブ、改行、制御文字の表記) に分け、
//! 計測 trait で幅を数える。コアとフロントエンドが同じ関数を使うので、
//! コアの問い合わせと描画の結果が一致する (05 B5)。v0.1 は折り返さない (FR-106 は v0.2)。

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

use crate::reader::Reader;
use crate::text::Text;

/// 表示の設定 (06 §6.4)。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DisplayOptions {
    /// タブの幅
    pub tab_width: u32,
    /// 東アジアの曖昧幅の文字を全角で数えるか
    pub ambiguous_wide: bool,
    /// 双方向テキストの制御文字を `<U+202E>` の形で見せるか
    pub show_bidi_controls: bool,
    /// 単独のゼロ幅の文字を `<U+200B>` の形で見せるか
    pub show_zero_width: bool,
    /// CSV と TSV の列のそろえ方 (表の表示の間だけ。04 §2.5)
    pub table: Option<std::sync::Arc<crate::table::Grid>>,
}

impl Default for DisplayOptions {
    fn default() -> Self {
        Self {
            tab_width: 4,
            ambiguous_wide: false,
            show_bidi_controls: true,
            show_zero_width: true,
            table: None,
        }
    }
}

impl DisplayOptions {
    /// 行を描き始める桁。表の囲みの続きの行だけ、セルの位置になる (04 §2.5)。
    pub fn line_indent(&self, line_start: usize) -> u32 {
        self.table.as_ref().map_or(0, |t| t.indent(line_start))
    }
}

/// 制御文字の表記の種類 (05 §5 の `ControlChar(kind)`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ControlKind {
    /// C0 の制御文字と DEL
    C0,
    /// C1 の制御文字と、改行にしない区切りの文字 (U+2028 など)
    C1,
    /// 双方向テキストの制御文字
    Bidi,
    /// 単独のゼロ幅の文字
    ZeroWidth,
    /// 不正な書記素と非文字
    Invalid,
}

/// 書記素の見せ方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Glyph {
    /// そのまま描く
    Text,
    /// タブ (次のタブ位置までの空き)
    Tab,
    /// 表の区切り (次の列までの空きと、縦の線。04 §2.5)
    Separator,
    /// 改行 (描かない。幅 0)
    Eol,
    /// 仮想の文字で示す (`^[`、`<U+202E>`、点線の丸を補った文字)
    Control {
        /// 描く文字列 (制御文字を含まない)
        repr: String,
        /// 種類
        kind: ControlKind,
    },
    /// 設定で隠した文字 (幅 0。方向の制御も効かせない)
    Hidden,
}

/// 書記素の見せ方を決める。
pub fn classify(g: &str, opts: &DisplayOptions) -> Glyph {
    let mut chars = g.chars();
    let Some(first) = chars.next() else {
        return Glyph::Hidden;
    };
    let single = chars.next().is_none();
    match first {
        '\t' if single => return Glyph::Tab,
        '\n' if single => return Glyph::Eol,
        '\r' if single || g == "\r\n" => return Glyph::Eol,
        _ => {}
    }
    if single {
        if let Some(repr) = c0_repr(first) {
            return Glyph::Control {
                repr,
                kind: ControlKind::C0,
            };
        }
        if ('\u{80}'..='\u{9F}').contains(&first) || matches!(first, '\u{2028}' | '\u{2029}') {
            return control_u(first, ControlKind::C1);
        }
        if is_bidi_control(first) {
            return if opts.show_bidi_controls {
                control_u(first, ControlKind::Bidi)
            } else {
                Glyph::Hidden
            };
        }
        if is_zero_width(first) {
            return if opts.show_zero_width {
                control_u(first, ControlKind::ZeroWidth)
            } else {
                Glyph::Hidden
            };
        }
        if is_noncharacter(first) {
            return control_u(first, ControlKind::Invalid);
        }
    }
    // 書記素の中に制御文字が入ることはない (UAX #29 は制御文字で必ず区切る) が、
    // 念のため、制御文字を含む書記素は1文字ずつの表記にする
    if g.chars().any(|c| c.is_control() || is_bidi_control(c)) {
        let repr: String = g
            .chars()
            .map(|c| c0_repr(c).unwrap_or_else(|| format!("<U+{:04X}>", c as u32)))
            .collect();
        return Glyph::Control {
            repr,
            kind: ControlKind::Invalid,
        };
    }
    // 前に基底の文字がない結合文字 (行頭や制御文字の直後) は、点線の丸を補う
    if first.width() == Some(0) {
        return Glyph::Control {
            repr: format!("\u{25CC}{g}"),
            kind: ControlKind::Invalid,
        };
    }
    Glyph::Text
}

fn control_u(c: char, kind: ControlKind) -> Glyph {
    Glyph::Control {
        repr: format!("<U+{:04X}>", c as u32),
        kind,
    }
}

/// C0 と DEL の `^@` 形の表記。
fn c0_repr(c: char) -> Option<String> {
    let n = c as u32;
    if n < 0x20 {
        Some(format!("^{}", char::from_u32(n + 0x40)?))
    } else if n == 0x7F {
        Some("^?".to_owned())
    } else {
        None
    }
}

/// 双方向テキストの制御文字 (05 §4.4)。
pub fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// 単独で現れたときに見せるゼロ幅の文字。
fn is_zero_width(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'
            | '\u{200C}'
            | '\u{200D}'
            | '\u{2060}'..='\u{2064}'
            | '\u{FEFF}'
            | '\u{180E}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{E0100}'..='\u{E01EF}'
    )
}

fn is_noncharacter(c: char) -> bool {
    let n = c as u32;
    (0xFDD0..=0xFDEF).contains(&n) || (n & 0xFFFE) == 0xFFFE
}

/// 計測 trait。TUI はセル幅、GUI はフォントの実測で実装する (ADR-0006)。
pub trait Measure {
    /// 描く文字列 (書記素1つか、制御文字の表記) の幅。
    fn width(&self, s: &str) -> u32;
    /// 空白1つの幅 (1以上)。設定で決める幅 (タブ、列の幅、画面の端の余白) は、この何個分かで数える。
    fn space(&self) -> u32 {
        self.width(" ").max(1)
    }
    /// タブの1段の幅 (空白の幅 × タブの幅)。
    fn tab_unit(&self, tab_width: u32) -> u32 {
        tab_width.max(1) * self.space()
    }
    /// 幅を埋めるのに要る空白の数。割り切れなければ多いほうにする。
    fn blanks(&self, width: u32) -> usize {
        width.div_ceil(self.space()) as usize
    }
}

/// 端末のセル幅で数える計測 (試験の固定幅の計測にも使う)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellMeasure {
    /// 曖昧幅を全角で数えるか
    pub ambiguous_wide: bool,
}

impl CellMeasure {
    /// 書記素1つの幅。端末は書記素を1つの絵として描く前提で、先頭の文字の幅を使う。
    /// 後ろに付いた半角の濁点と半濁点 (「ﾃﾞ」) は、1桁ずつ足す (06 §4.5)。
    pub fn grapheme_width(&self, g: &str) -> u32 {
        let mut chars = g.chars();
        let Some(first) = chars.next() else {
            return 0;
        };
        let base = if self.ambiguous_wide || is_wide_symbol(first) {
            first.width_cjk()
        } else {
            first.width()
        }
        .unwrap_or(1) as u32;
        let rest = chars.as_str();
        if base == 1 && (rest.contains(['\u{FE0F}', '\u{FF9E}', '\u{FF9F}']) || is_regional_pair(g))
        {
            return 2;
        }
        base.min(2)
    }

    /// 端末やフォントによって、描く幅が数えた幅と違うことがある書記素か。
    /// 描いた後の位置を当てにしてはいけない (06 §4.5)。
    pub fn is_uncertain(&self, g: &str) -> bool {
        let mut chars = g.chars();
        let first = chars.next().and_then(UnicodeWidthChar::width).unwrap_or(1) as u32;
        first != self.grapheme_width(g) || chars.as_str().contains(['\u{FF9E}', '\u{FF9F}'])
    }
}

/// 曖昧幅の文字のうち、日本語のフォントが全角の幅で描き、日本語の文章で使う記号。
/// 1桁で並べると次の文字に重なるので、いつも2桁で数える (06 §4.5)。
/// 罫線、矢印、ギリシャ文字などは入れない (1桁の字形のフォントが多く、表やコードで使うため)。
fn is_wide_symbol(c: char) -> bool {
    matches!(
        c,
        // 丸や括弧で囲んだ数字と英字、ローマ数字
        '\u{2460}'..='\u{24FF}'
            | '\u{2776}'..='\u{277F}'
            | '\u{3248}'..='\u{324F}'
            | '\u{2160}'..='\u{217F}'
            // 単位と注記
            | '※' | '℃' | '℡'
            // 図形
            | '■' | '□' | '▲' | '△' | '▼' | '▽' | '◆' | '◇'
            | '○' | '◎' | '●' | '◯' | '★' | '☆' | '♀' | '♂' | '♪'
    )
}

fn is_regional_pair(g: &str) -> bool {
    g.chars()
        .filter(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c))
        .count()
        >= 2
}

impl Measure for CellMeasure {
    fn space(&self) -> u32 {
        1
    }

    fn width(&self, s: &str) -> u32 {
        if s.len() == 1 && matches!(s.as_bytes()[0], 0x20..=0x7e) {
            return 1;
        }
        let mut chars = s.chars();
        if chars.next().is_some() && chars.next().is_none() {
            // 1文字なら、書記素も1つ
            return self.grapheme_width(s);
        }
        s.graphemes(true).map(|g| self.grapheme_width(g)).sum()
    }
}

/// 1つの書記素を並べた結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedGlyph {
    /// 本文のバイト位置
    pub start: usize,
    /// 本文のバイト数
    pub len: usize,
    /// 見せ方
    pub glyph: Glyph,
    /// 表示桁の始まり (行の始まりからの計測の単位)
    pub col: u32,
    /// 幅
    pub width: u32,
}

/// 書記素の幅を求める。
pub fn glyph_width(
    g: &str,
    glyph: &Glyph,
    col: u32,
    opts: &DisplayOptions,
    m: &dyn Measure,
) -> u32 {
    match glyph {
        Glyph::Text => m.width(g).max(if g.is_empty() { 0 } else { 1 }),
        Glyph::Tab => {
            let unit = m.tab_unit(opts.tab_width);
            unit - (col % unit)
        }
        // 幅は列の始まりで決まる ([`crate::table::Grid::place`])
        Glyph::Separator => 1,
        Glyph::Eol | Glyph::Hidden => 0,
        Glyph::Control { repr, .. } => m.width(repr),
    }
}

/// 本文の範囲 (1行の中) の書記素を順に並べ、`f` に渡す。`f` が false を返したら止める。
/// `start_col` は範囲の始まりの表示桁 (タブの位置合わせに使う)。表の囲みの続きの行の頭から
/// 並べるときは、[`DisplayOptions::line_indent`] の桁から始める。改行は `Glyph::Eol` で渡す。
pub fn layout_range(
    text: &Text,
    range: std::ops::Range<usize>,
    start_col: u32,
    opts: &DisplayOptions,
    m: &dyn Measure,
    mut f: impl FnMut(PlacedGlyph) -> bool,
) {
    layout_with(&Reader::new(text), range, start_col, opts, m, |g, _| f(g));
}

/// [`layout_range`] と同じ。`f` に書記素の文字列も渡すので、本文を引き直さずに済む (ADR-0114)。
pub fn layout_with(
    r: &Reader<'_>,
    range: std::ops::Range<usize>,
    start_col: u32,
    opts: &DisplayOptions,
    m: &dyn Measure,
    mut f: impl FnMut(PlacedGlyph, &str) -> bool,
) {
    const BLOCK: usize = 64 * 1024;
    let mut col = start_col.max(opts.line_indent(range.start));
    let mut pos = range.start;
    // 本文を 64KB ほどの文字列に区切って書記素に分ける。区切りで書記素が切れないように、
    // 最後の書記素は次の区切りで数え直す (ロープを書記素ごとにたどるより速い)
    let mut buf = String::new();
    let grid = opts.table.as_deref();
    let mut walker = grid.map(|t| t.walker_at(r.text(), range.start));
    let mut place = |g: &str, start: usize, col: u32| {
        if let (Some(t), Some(w)) = (grid, walker.as_mut())
            && let Some(p) = t.place(w, g, start, col, opts, m)
        {
            return p;
        }
        let glyph = classify(g, opts);
        let width = glyph_width(g, &glyph, col, opts, m);
        (glyph, width)
    };
    while pos < range.end {
        let mut bend = (pos + BLOCK).min(range.end);
        while bend < range.end && !r.is_char_boundary(bend) {
            bend += 1;
        }
        let last_block = bend == range.end;
        // 1つの塊に入っていれば、写しを作らない (ふつうの行はほとんどこれで済む)
        let buf: &str = match r.part(pos..bend) {
            Some(s) => s,
            None => {
                buf.clear();
                r.text().push_to(pos..bend, &mut buf);
                &buf
            }
        };
        let mut consumed = 0;
        while consumed < buf.len() {
            let i = consumed;
            let g = match plain_char(buf, i) {
                Some(n) => &buf[i..i + n],
                None => buf[i..].graphemes(true).next().unwrap_or(&buf[i..]),
            };
            if !last_block && i + g.len() == buf.len() {
                break;
            }
            let (glyph, width) = place(g, pos + i, col);
            let placed = PlacedGlyph {
                start: pos + i,
                len: g.len(),
                glyph,
                col,
                width,
            };
            col += width;
            if !f(placed, g) {
                return;
            }
            consumed = i + g.len();
        }
        if consumed == 0 {
            // 区切りより長い書記素: 1つだけ境界を求めて進む
            let next = crate::grapheme::next_grapheme_boundary(r.text(), pos).min(range.end);
            if next <= pos {
                break;
            }
            let g = r.slice(pos..next);
            let (glyph, width) = place(&g, pos, col);
            let placed = PlacedGlyph {
                start: pos,
                len: next - pos,
                glyph,
                col,
                width,
            };
            col += width;
            if !f(placed, &g) {
                return;
            }
            consumed = next - pos;
        }
        pos += consumed;
    }
}

/// `at` (書記素の境界) の文字が、次の文字とつながらないと分かる普通の文字なら、その長さ。
/// ほとんどの文字はこれで済むので、書記素の分け方の表を引かない。
fn plain_char(s: &str, at: usize) -> Option<usize> {
    let b = s.as_bytes();
    // かな、漢字、よく使う句読点。後ろに付く濁点 (U+3099、U+309A) は除く
    let plain = |at: usize| -> Option<usize> {
        match *b.get(at)? {
            0x20..=0x7e => Some(1),
            0xe3..=0xe9 => {
                let c = s[at..].chars().next()?;
                matches!(c, '\u{3001}'..='\u{3002}' | '\u{300c}'..='\u{300d}'
                    | '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fc}'
                    | '\u{4e00}'..='\u{9fff}')
                .then_some(3)
            }
            _ => None,
        }
    };
    let n = plain(at)?;
    // 次の文字が ASCII (改行と制御文字も) か、普通の文字なら、間は必ず書記素の境目
    (b.get(at + n)?.is_ascii() || plain(at + n).is_some()).then_some(n)
}

/// 行の始まりから `pos` までの表示桁。
pub fn column_of(text: &Text, pos: usize, opts: &DisplayOptions, m: &dyn Measure) -> u32 {
    let line = text.line_of(pos);
    let start = text.line_start(line);
    let mut col = opts.line_indent(start);
    layout_range(text, start..pos, 0, opts, m, |g| {
        col = g.col + g.width;
        true
    });
    col
}

/// 行の中で、表示桁 `col` に当たる書記素の境界 (上下移動の sticky column に使う)。
/// 書記素の途中に当たれば、その書記素の始まりを返す。
pub fn pos_at_column(
    text: &Text,
    line: usize,
    col: u32,
    opts: &DisplayOptions,
    m: &dyn Measure,
) -> usize {
    let start = text.line_start(line);
    let end = text.line_end(line);
    let mut result = end;
    layout_range(text, start..end, 0, opts, m, |g| {
        if g.col + g.width > col {
            // 書記素の途中に当たれば、その書記素の始まりにする
            result = g.start;
            return false;
        }
        true
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> DisplayOptions {
        DisplayOptions::default()
    }

    #[test]
    fn control_reprs() {
        let o = opts();
        assert_eq!(
            classify("\u{1b}", &o),
            Glyph::Control {
                repr: "^[".into(),
                kind: ControlKind::C0
            }
        );
        assert_eq!(
            classify("\u{7f}", &o),
            Glyph::Control {
                repr: "^?".into(),
                kind: ControlKind::C0
            }
        );
        assert_eq!(
            classify("\u{85}", &o),
            Glyph::Control {
                repr: "<U+0085>".into(),
                kind: ControlKind::C1
            }
        );
        assert_eq!(
            classify("\u{202E}", &o),
            Glyph::Control {
                repr: "<U+202E>".into(),
                kind: ControlKind::Bidi
            }
        );
        let hidden = DisplayOptions {
            show_bidi_controls: false,
            show_zero_width: false,
            ..o.clone()
        };
        assert_eq!(classify("\u{202E}", &hidden), Glyph::Hidden);
        assert_eq!(classify("\u{200B}", &hidden), Glyph::Hidden);
        assert_eq!(classify("\t", &o), Glyph::Tab);
        assert_eq!(classify("\r\n", &o), Glyph::Eol);
        assert_eq!(classify("あ", &o), Glyph::Text);
        std::assert_matches!(
            classify("\u{301}", &o),
            Glyph::Control {
                kind: ControlKind::Invalid,
                ..
            }
        );
        std::assert_matches!(
            classify("\u{FFFE}", &o),
            Glyph::Control {
                kind: ControlKind::Invalid,
                ..
            }
        );
    }

    #[test]
    fn widths() {
        let m = CellMeasure::default();
        assert_eq!(m.width("a"), 1);
        assert_eq!(m.width("あ"), 2);
        assert_eq!(m.width("\u{3000}"), 2);
        assert_eq!(m.width("e\u{301}"), 1);
        assert_eq!(m.width("👨\u{200D}👩"), 2);
        // 半角カナの濁点と半濁点は1桁ずつ足す
        assert_eq!(m.width("ﾃﾞｰﾀ"), 4);
        assert_eq!(m.width("ﾊﾟ"), 2);
        // 曖昧幅。日本語のフォントが2桁で描く記号は、いつも2桁
        for s in ["①", "⑳", "⑴", "Ⅳ", "ⅳ", "※", "○", "★", "㈱"] {
            assert_eq!(m.width(s), 2, "{s}");
        }
        for s in ["│", "→", "№", "α"] {
            assert_eq!(m.width(s), 1, "{s}");
        }
        assert_eq!(
            CellMeasure {
                ambiguous_wide: true
            }
            .width("│"),
            2
        );
        for (g, uncertain) in [
            ("a", false),
            ("日", false),
            ("①", true),
            ("ﾃﾞ", true),
            ("│", false),
        ] {
            assert_eq!(m.is_uncertain(g), uncertain, "{g}");
        }
    }

    #[test]
    fn tabs_and_columns() {
        let t = Text::from_str("a\tあ\tb\n");
        let o = opts();
        let m = CellMeasure::default();
        assert_eq!(column_of(&t, 2, &o, &m), 4);
        assert_eq!(column_of(&t, 5, &o, &m), 6);
        assert_eq!(column_of(&t, 6, &o, &m), 8);
        assert_eq!(pos_at_column(&t, 0, 5, &o, &m), 2);
        assert_eq!(pos_at_column(&t, 0, 100, &o, &m), 7);
    }

    #[test]
    fn block_layout_matches_grapheme_walk() {
        // 区切り (64KB) をまたぐ結合文字、絵文字、CRLF を含む長い行
        let unit = "ab\u{0301}c👨\u{200D}👩\u{200D}👧日本\t🇯🇵x";
        let mut s = String::new();
        while s.len() < 200_000 {
            s.push_str(unit);
        }
        let t = Text::from_str(&s);
        let o = opts();
        let m = CellMeasure::default();
        let mut starts = Vec::new();
        layout_range(&t, 0..t.len_bytes(), 0, &o, &m, |g| {
            starts.push(g.start);
            true
        });
        let mut expect = Vec::new();
        let mut p = 0;
        while p < t.len_bytes() {
            expect.push(p);
            p = crate::grapheme::next_grapheme_boundary(&t, p);
        }
        assert_eq!(starts, expect);
    }

    /// 普通の文字を表を引かずに分けても、書記素の分け方の表と同じになる。
    #[test]
    fn plain_chars_split_like_the_grapheme_tables() {
        let after = [
            '\u{301}',
            '\u{3099}',
            '\u{309a}',
            '\u{200d}',
            '\u{fe0f}',
            '\u{302a}',
            '\u{1f1ef}',
            '\u{600}',
            '\u{1f3fb}',
            '\u{ff9e}',
            '\u{11a8}',
            '\u{94d}',
            '\r',
            '\n',
            '\t',
            '\u{0}',
            'a',
            '~',
            '\u{3042}',
            '\u{4e9c}',
            '\u{30fc}',
            '\u{e9}',
        ];
        for c in (' '..='~').chain('\u{3000}'..='\u{9fff}') {
            for a in after {
                let s: String = [c, a, 'z'].iter().collect();
                let want: Vec<&str> = s.graphemes(true).collect();
                if let Some(n) = plain_char(&s, 0) {
                    assert_eq!(want[0].len(), n, "{s:?}");
                }
                assert_eq!(
                    CellMeasure::default().width(want[0]),
                    CellMeasure::default().grapheme_width(want[0])
                );
            }
        }
    }
}

//! 画面のセルと、前のフレームとの差分の書き出し (06 §4.4、ADR-0040)。

use std::fmt::Write as _;

use evo_text::graphemes;
use evo_text::layout::CellMeasure;
use std::sync::Arc;

use evo_ui::ColorDepth;

use evo_theme::{Theme, ThemeStyle, nearest16, nearest256};

pub use evo_theme::Color;

/// 色の SGR の引数。`bg` なら背景。
fn color_sgr(c: Color, bg: bool, depth: ColorDepth) -> String {
    let (base, bright) = if bg { (40, 100) } else { (30, 90) };
    if c == Color::Default {
        return (base + 9).to_string();
    }
    if let Some(n) = c.index() {
        return if n < 8 {
            (base + n as u32).to_string()
        } else {
            (bright + (n - 8) as u32).to_string()
        };
    }
    let Color::Rgb(r, g, b) = c else {
        unreachable!("16色は上で返した")
    };
    let lead = if bg { 48 } else { 38 };
    match depth {
        ColorDepth::Ansi16 => color_sgr(Color::Ansi(nearest16(r, g, b)), bg, depth),
        ColorDepth::Ansi256 => format!("{lead};5;{}", nearest256(r, g, b)),
        _ => format!("{lead};2;{r};{g};{b}"),
    }
}

/// セルの見た目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    /// 文字の色
    pub fg: Color,
    /// 背景の色
    pub bg: Color,
    /// 太字
    pub bold: bool,
    /// 下線
    pub underline: bool,
    /// 斜体
    pub italic: bool,
    /// 反転
    pub reverse: bool,
    /// 薄く
    pub dim: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fg: Color::Default,
            bg: Color::Default,
            bold: false,
            underline: false,
            italic: false,
            reverse: false,
            dim: false,
        }
    }
}

impl Style {
    /// 反転。
    pub fn reversed() -> Self {
        Self {
            reverse: true,
            ..Self::default()
        }
    }

    /// テーマの指定を重ねる。背景があれば、反転をやめてその色で描く (ADR-0059)。
    pub fn overlay(&mut self, t: &ThemeStyle) {
        if let Some(c) = t.fg {
            self.fg = c;
        }
        if let Some(c) = t.bg {
            self.bg = c;
            self.reverse = false;
        }
        if let Some(b) = t.bold {
            self.bold = b;
        }
        if let Some(b) = t.italic {
            self.italic = b;
        }
        if let Some(b) = t.underline {
            self.underline = b;
        }
    }
}

/// セルの書記素。ほとんどは短いので、確保せずに中に持つ (ADR-0114)。
#[derive(Clone, PartialEq, Eq)]
pub struct CellText(Repr);

/// 中に持てる長さ。`CellText` を16バイトに収める。
const INLINE: usize = 14;

#[derive(Clone, PartialEq, Eq)]
enum Repr {
    /// 長さと中身 (残りは 0)
    Inline(u8, [u8; INLINE]),
    /// 長い書記素 (家族の絵文字など)
    Long(Arc<String>),
}

impl CellText {
    /// 空白。
    const SPACE: Self = {
        let mut b = [0; INLINE];
        b[0] = b' ';
        Self(Repr::Inline(1, b))
    };
    /// 幅の広い文字の右半分。
    const EMPTY: Self = Self(Repr::Inline(0, [0; INLINE]));

    /// 中身が空か。
    pub fn is_empty(&self) -> bool {
        matches!(self.0, Repr::Inline(0, _))
    }

    /// 文字列として。
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Repr::Inline(n, b) => std::str::from_utf8(&b[..usize::from(*n)]).unwrap_or(" "),
            Repr::Long(s) => s,
        }
    }
}

impl From<&str> for CellText {
    fn from(s: &str) -> Self {
        let mut b = [0; INLINE];
        match b.get_mut(..s.len()) {
            Some(to) => {
                to.copy_from_slice(s.as_bytes());
                Self(Repr::Inline(s.len() as u8, b))
            }
            None => Self(Repr::Long(Arc::new(s.to_owned()))),
        }
    }
}

impl std::fmt::Debug for CellText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_str().fmt(f)
    }
}

impl PartialEq<&str> for CellText {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

/// 1つのセル。幅の広い文字の右半分は `text` が空。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// 書記素
    pub text: CellText,
    /// 見た目
    pub style: Style,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            text: CellText::SPACE,
            style: Style::default(),
        }
    }
}

/// 端末のカーソル。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorState {
    /// 隠す
    Hidden,
    /// 縦線 (列、行)
    Bar(u16, u16),
    /// 箱 (列、行)
    Block(u16, u16),
}

/// 画面。
#[derive(Debug, Clone)]
pub struct Screen {
    /// 幅
    pub width: u16,
    /// 高さ
    pub height: u16,
    cells: Vec<Cell>,
    /// カーソル
    pub cursor: CursorState,
    measure: CellMeasure,
    depth: ColorDepth,
    theme: Arc<Theme>,
    /// テーマの地の色 (前景, 背景)
    base: (Color, Color),
    /// 押せる所 (描いたときに足す。後のものが上)
    hits: Vec<(u16, u16, u16, Hit)>,
}

/// 押せる所を押したときにすること (05 §2.13)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    /// タブを前に出す
    Tab(evo_ui::ViewId),
    /// メニューの見出し
    Menu(usize),
    /// メニューの項目
    MenuItem(usize),
    /// 子のメニューの項目 (親の番号と、子の番号)
    MenuChild(usize, usize),
    /// パレットの候補
    PaletteItem(usize),
    /// 操作の一覧の子の項目 (親の番号と、子の番号)
    PaletteChild(usize, usize),
    /// 確認の選択肢
    Choice(usize),
    /// コマンド
    Command(&'static str),
    /// 何もしない (メニューやパレットの枠の中)
    Nothing,
}

/// 端末に出してよい文字か。制御文字は出さない (NFR-306、多層の防御)。
fn safe_char(c: char) -> char {
    let u = c as u32;
    let control = u < 0x20 || u == 0x7f || (0x80..0xa0).contains(&u);
    let bidi = matches!(u, 0x202a..=0x202e | 0x2066..=0x2069 | 0x200e | 0x200f | 0x061c);
    if control || bidi { '?' } else { c }
}

impl Screen {
    /// 空の画面。
    pub fn new(width: u16, height: u16, measure: CellMeasure) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::default(); width as usize * height as usize],
            cursor: CursorState::Hidden,
            measure,
            depth: ColorDepth::Ansi16,
            theme: Arc::new(Theme::terminal()),
            base: (Color::Default, Color::Default),
            hits: Vec::new(),
        }
    }

    /// 行 `y` の `x0`〜`x1` を、押せる所にする。
    pub(crate) fn add_hit(&mut self, y: u16, x0: u16, x1: u16, hit: Hit) {
        self.hits.push((y, x0, x1, hit));
    }

    /// 画面の位置の、押せる所。
    pub fn hit_at(&self, col: u16, row: u16) -> Option<&Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(y, x0, x1, _)| *y == row && *x0 <= col && col < *x1)
            .map(|(_, _, _, h)| h)
    }

    /// セル。
    pub fn cell(&self, x: u16, y: u16) -> Option<&Cell> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.cells
            .get(y as usize * self.width as usize + x as usize)
    }

    /// セルの見た目を置き換える (文字はそのまま。幅の広い文字の右半分なら左半分も)。
    pub fn restyle(&mut self, x: u16, y: u16, style: Style) {
        if x >= self.width || y >= self.height {
            return;
        }
        let w = self.width as usize;
        let i = y as usize * w + x as usize;
        let mut i = i;
        if self.cells[i].text.is_empty() && x > 0 {
            i -= 1;
        }
        self.cells[i].style = style;
        if i + 1 < (y as usize + 1) * w && self.cells[i + 1].text.is_empty() {
            self.cells[i + 1].style = style;
        }
    }

    /// 1行の文字列 (試験用。右の空白は除く)。
    pub fn row_text(&self, y: u16) -> String {
        let mut s = String::new();
        for x in 0..self.width {
            if let Some(c) = self.cell(x, y) {
                s.push_str(c.text.as_str());
            }
        }
        s.trim_end().to_owned()
    }

    /// 使える色の数 (能力の宣言。05 §8)。24ビット色はこれに合わせて置き換える。
    pub fn set_color_depth(&mut self, depth: ColorDepth) {
        self.depth = depth;
    }

    /// テーマ (05 §5.3)。
    pub fn set_theme(&mut self, theme: Arc<Theme>) {
        self.base = theme.base();
        self.theme = theme;
    }

    /// テーマ。
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// 幅の測り方。
    pub fn measure(&self) -> CellMeasure {
        self.measure
    }

    /// 書記素1つの幅。
    pub fn grapheme_width(&self, g: &str) -> u16 {
        self.measure.grapheme_width(g) as u16
    }

    /// 文字列の幅。
    pub fn text_width(&self, s: &str) -> u16 {
        graphemes(s).map(|g| self.grapheme_width(g)).sum()
    }

    /// 行を見た目で埋める。
    pub fn fill(&mut self, y: u16, x0: u16, x1: u16, style: Style) {
        for x in x0..x1.min(self.width) {
            self.put_cell(x, y, CellText::SPACE, style);
        }
    }

    fn put_cell(&mut self, x: u16, y: u16, text: CellText, style: Style) {
        if x >= self.width || y >= self.height {
            return;
        }
        let i = y as usize * self.width as usize + x as usize;
        // 幅の広い文字の片方を上書きしたら、もう片方を空白にする
        if self.cells[i].text.is_empty() && x > 0 {
            self.cells[i - 1].text = CellText::SPACE;
        }
        if x + 1 < self.width && self.cells[i + 1].text.is_empty() {
            self.cells[i + 1].text = CellText::SPACE;
        }
        self.cells[i] = Cell { text, style };
    }

    /// 文字列を書く。`max_x` を越える分は切る。書き終えた位置を返す。
    pub fn put_str(&mut self, x: u16, y: u16, s: &str, style: Style, max_x: u16) -> u16 {
        let max_x = max_x.min(self.width);
        let mut x = x;
        let mut safe = String::new();
        for g in graphemes(s) {
            let g = if g.chars().all(|c| safe_char(c) == c) {
                g
            } else {
                safe.clear();
                safe.extend(g.chars().map(safe_char));
                &safe
            };
            let w = self.grapheme_width(g);
            if w == 0 {
                continue;
            }
            if x + w > max_x {
                // 入りきらない幅の広い文字は空白で埋める
                while x < max_x {
                    self.put_cell(x, y, CellText::SPACE, style);
                    x += 1;
                }
                break;
            }
            self.put_cell(x, y, g.into(), style);
            if w == 2 {
                let i = y as usize * self.width as usize + x as usize + 1;
                if y < self.height && x + 1 < self.width {
                    if x + 2 < self.width && self.cells[i + 1].text.is_empty() {
                        self.cells[i + 1].text = CellText::SPACE;
                    }
                    self.cells[i] = Cell {
                        text: CellText::EMPTY,
                        style,
                    };
                }
            }
            x += w;
        }
        x
    }

    /// 地の色を決めていないセルの地を、まとめて塗る (フォーカスのない区画。05 §5.5)。
    pub fn tint(&mut self, y: u16, x0: u16, x1: u16, bg: Color) {
        let row = y as usize * self.width as usize;
        for x in x0..x1.min(self.width) {
            if let Some(c) = self.cells.get_mut(row + x as usize)
                && c.style.bg == Color::Default
            {
                c.style.bg = bg;
            }
        }
    }

    /// 端末の既定の色を、テーマの地の色 (`ui.text`) に置き換える (ADR-0059)。
    fn resolve(&self, mut s: Style) -> Style {
        if s.fg == Color::Default {
            s.fg = self.base.0;
        }
        if s.bg == Color::Default {
            s.bg = self.base.1;
        }
        s
    }

    /// 前のフレームとの差分を、1つのバイト列にまとめる (同期出力で囲む)。
    pub fn diff(&self, prev: Option<&Screen>) -> String {
        let mut out = String::with_capacity(4096);
        out.push_str("\u{1b}[?2026h\u{1b}[?25l");
        let full = prev.is_none_or(|p| p.width != self.width || p.height != self.height);
        if full {
            out.push_str("\u{1b}[0m\u{1b}[2J");
        }
        let mut cur_style: Option<Style> = None;
        let mut cur_pos: Option<(u16, u16)> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                let i = y as usize * self.width as usize + x as usize;
                let c = &self.cells[i];
                if c.text.is_empty() {
                    continue;
                }
                let changed = full
                    || prev.is_none_or(|p| {
                        p.cells[i] != *c
                            || (x + 1 < self.width && p.cells[i + 1] != self.cells[i + 1])
                    });
                if !changed {
                    continue;
                }
                if cur_pos != Some((x, y)) {
                    let _ = write!(out, "\u{1b}[{};{}H", y + 1, x + 1);
                }
                if cur_style != Some(c.style) {
                    sgr(&mut out, self.resolve(c.style), self.depth);
                    cur_style = Some(c.style);
                }
                let text = c.text.as_str();
                let w = self.grapheme_width(text).max(1);
                // 端末の数える幅が違うかもしれない文字は、先に2桁とも空白にしてから描き、
                // 次の文字の位置を指定し直す。残像と重なりが出ない (06 §4.5)
                let uncertain = self.measure.is_uncertain(text);
                if uncertain {
                    for _ in 0..w {
                        out.push(' ');
                    }
                    let _ = write!(out, "\u{1b}[{};{}H", y + 1, x + 1);
                }
                // 書くときに `safe_char` を通してある
                out.push_str(text);
                cur_pos = (!uncertain).then_some((x + w, y));
            }
        }
        out.push_str("\u{1b}[0m");
        match self.cursor {
            CursorState::Hidden => {}
            CursorState::Bar(x, y) => {
                let _ = write!(out, "\u{1b}[{};{}H\u{1b}[6 q\u{1b}[?25h", y + 1, x + 1);
            }
            CursorState::Block(x, y) => {
                let _ = write!(out, "\u{1b}[{};{}H\u{1b}[2 q\u{1b}[?25h", y + 1, x + 1);
            }
        }
        out.push_str("\u{1b}[?2026l");
        out
    }
}

fn sgr(out: &mut String, s: Style, depth: ColorDepth) {
    out.push_str("\u{1b}[0");
    for (on, code) in [
        (s.bold, "1"),
        (s.dim, "2"),
        (s.italic, "3"),
        (s.underline, "4"),
        (s.reverse, "7"),
    ] {
        if on {
            out.push(';');
            out.push_str(code);
        }
    }
    if s.fg != Color::Default {
        out.push(';');
        out.push_str(&color_sgr(s.fg, false, depth));
    }
    if s.bg != Color::Default {
        out.push(';');
        out.push_str(&color_sgr(s.bg, true, depth));
    }
    out.push('m');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_follow_depth() {
        let c = Color::Rgb(255, 128, 0);
        assert_eq!(color_sgr(c, false, ColorDepth::TrueColor), "38;2;255;128;0");
        assert_eq!(color_sgr(c, true, ColorDepth::Ansi256), "48;5;208");
        assert_eq!(
            color_sgr(Color::Rgb(250, 250, 250), false, ColorDepth::Ansi16),
            "97"
        );
        assert_eq!(color_sgr(Color::Ansi(9), false, ColorDepth::Ansi16), "91");
        assert_eq!(color_sgr(Color::Gray, true, ColorDepth::Ansi16), "100");
        assert_eq!(color_sgr(Color::Default, false, ColorDepth::Ansi16), "39");
        assert_eq!(
            color_sgr(Color::Rgb(128, 128, 128), false, ColorDepth::Ansi256),
            "38;5;244"
        );
    }

    /// 背景のある項目は反転をやめる (ADR-0059)。
    #[test]
    fn bg_cancels_reverse() {
        let mut s = Style::reversed();
        s.overlay(&ThemeStyle {
            bg: Some(Color::Blue),
            ..Default::default()
        });
        assert!(!s.reverse);
        let mut s = Style::reversed();
        s.overlay(&ThemeStyle {
            fg: Some(Color::Blue),
            ..Default::default()
        });
        assert!(s.reverse);
    }

    /// 画面の外の行に書いても落ちず、画面も変わらない。返す位置は、画面の中と同じ。
    #[test]
    fn put_str_outside_is_ignored() {
        let mut s = Screen::new(6, 2, CellMeasure::default());
        for y in [2, 3, u16::MAX] {
            assert_eq!(s.put_str(0, y, "a日本語", Style::default(), 6), 6);
        }
        assert!((0..2).all(|y| s.row_text(y).trim().is_empty()));
    }

    #[test]
    fn wide_chars_and_diff() {
        let mut s = Screen::new(6, 2, CellMeasure::default());
        let end = s.put_str(0, 0, "a日本", Style::default(), 6);
        assert_eq!(end, 5);
        assert_eq!(s.cell(1, 0).unwrap().text, "日");
        assert_eq!(s.cell(2, 0).unwrap().text, "");
        // 入りきらない幅の広い文字
        let end = s.put_str(0, 1, "abcde日", Style::default(), 6);
        assert_eq!(end, 6);
        assert_eq!(s.cell(5, 1).unwrap().text, " ");
        let first = s.diff(None);
        assert!(first.contains("a日本"));
        let mut t = s.clone();
        t.put_str(0, 0, "b", Style::default(), 6);
        let d = t.diff(Some(&s));
        assert!(d.contains("\u{1b}[1;1H"));
        assert!(!d.contains("日本"));
        // 幅の広い文字の半分を上書きしたら残りを空白にする
        t.put_str(2, 0, "x", Style::default(), 6);
        assert_eq!(t.cell(1, 0).unwrap().text, " ");
    }

    /// 端末の数え方が違うかもしれない文字は、後ろの文字の位置を指定し直す。
    #[test]
    fn uncertain_widths_do_not_shift_what_follows() {
        let mut s = Screen::new(10, 1, CellMeasure::default());
        s.put_str(0, 0, "①会ﾃﾞｰ", Style::default(), 10);
        let out = s.diff(None);
        assert!(out.contains("  \u{1b}[1;1H①\u{1b}[1;3H会"), "{out:?}");
        assert!(out.contains("  \u{1b}[1;5Hﾃﾞ\u{1b}[1;7Hｰ"), "{out:?}");
    }

    #[test]
    fn output_has_no_control_chars_from_text() {
        let mut s = Screen::new(10, 1, CellMeasure::default());
        s.put_str(0, 0, "a\u{1b}[31m\u{202e}b\u{85}", Style::default(), 10);
        let out = s.diff(None);
        // 自分で出す ESC の列以外に、本文由来の制御文字が残らない
        let stripped: String = out
            .split('\u{1b}')
            .skip(1)
            .map(|p| {
                let end = p
                    .find(|c: char| c.is_ascii_alphabetic() && c != '?')
                    .map_or(p.len(), |i| i + 1);
                &p[end..]
            })
            .collect();
        assert!(
            !stripped.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "{stripped:?}"
        );
    }
}

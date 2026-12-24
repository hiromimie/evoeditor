//! 画面のセルと、前のフレームとの差分の書き出し (06 §4.4、ADR-0040)。

use std::fmt::Write as _;

use evo_text::layout::CellMeasure;
use std::sync::Arc;

use evo_ui::ColorDepth;

use crate::theme::Theme;
use unicode_segmentation::UnicodeSegmentation;

/// 色。既定の見た目は端末の16色だけで作る (05 §5.1)。テーマ (05 §5.3) は 16色の残りと
/// 24ビット色も使える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// 端末の既定
    Default,
    /// 赤
    Red,
    /// 緑
    Green,
    /// 黄
    Yellow,
    /// 青
    Blue,
    /// 紫
    Magenta,
    /// 水色
    Cyan,
    /// 灰 (明るい黒)
    Gray,
    /// 白 (明るい白)
    White,
    /// 黒
    Black,
    /// 16色の番号 (0〜15)
    Ansi(u8),
    /// 24ビット色。使えない端末では近い色に置き換える
    Rgb(u8, u8, u8),
}

impl Color {
    /// 16色の番号 (24ビット色は `None`)。
    fn index(self) -> Option<u8> {
        Some(match self {
            Color::Default | Color::Rgb(..) => return None,
            Color::Black => 0,
            Color::Red => 1,
            Color::Green => 2,
            Color::Yellow => 3,
            Color::Blue => 4,
            Color::Magenta => 5,
            Color::Cyan => 6,
            Color::Gray => 8,
            Color::White => 15,
            Color::Ansi(n) => n & 15,
        })
    }

    /// SGR の引数。`bg` なら背景。
    fn sgr(self, bg: bool, depth: ColorDepth) -> String {
        let (base, bright) = if bg { (40, 100) } else { (30, 90) };
        if self == Color::Default {
            return (base + 9).to_string();
        }
        if let Some(n) = self.index() {
            return if n < 8 {
                (base + n as u32).to_string()
            } else {
                (bright + (n - 8) as u32).to_string()
            };
        }
        let Color::Rgb(r, g, b) = self else {
            unreachable!("16色は上で返した")
        };
        let lead = if bg { 48 } else { 38 };
        match depth {
            ColorDepth::Ansi16 => Color::Ansi(nearest16(r, g, b)).sgr(bg, depth),
            ColorDepth::Ansi256 => format!("{lead};5;{}", nearest256(r, g, b)),
            _ => format!("{lead};2;{r};{g};{b}"),
        }
    }
}

/// 16色の代表の値 (xterm の既定)。
const ANSI16: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 0, 0),
    (0, 205, 0),
    (205, 205, 0),
    (0, 0, 238),
    (205, 0, 205),
    (0, 205, 205),
    (229, 229, 229),
    (127, 127, 127),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (92, 92, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

fn dist(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let d = |x: u8, y: u8| (x as i32 - y as i32).unsigned_abs();
    d(a.0, b.0).pow(2) + d(a.1, b.1).pow(2) + d(a.2, b.2).pow(2)
}

fn nearest16(r: u8, g: u8, b: u8) -> u8 {
    (0..16u8)
        .min_by_key(|&i| dist(ANSI16[i as usize], (r, g, b)))
        .unwrap_or(7)
}

/// 256色の番号 (16 から) の色。6x6x6 の立方体と、灰色の帯。
pub(crate) fn ansi256(i: u8) -> (u8, u8, u8) {
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    if i >= 232 {
        let v = 8 + (i - 232) * 10;
        return (v, v, v);
    }
    let n = usize::from(i - 16);
    (STEPS[n / 36], STEPS[n / 6 % 6], STEPS[n % 6])
}

/// 見た目の近さで比べるための色 (OKLab)。RGB の近さでは、淡い地の色が別の色みに化ける。
fn oklab((r, g, b): (u8, u8, u8)) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_5 * r + 0.536_332_5 * g + 0.051_446 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_397 * b).cbrt();
    let s = (0.088_302_5 * r + 0.281_718_8 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_3 * l + 0.793_617_8 * m - 0.004_072 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904 * l + 0.782_771_8 * m - 0.808_675_8 * s,
    ]
}

/// 256色のうち、見た目が一番近いもの (最初の16色は端末ごとに違うので使わない)。
pub(crate) fn nearest256(r: u8, g: u8, b: u8) -> u8 {
    static LAB: std::sync::LazyLock<Vec<[f32; 3]>> =
        std::sync::LazyLock::new(|| (16..=255).map(|i| oklab(ansi256(i))).collect());
    let c = oklab((r, g, b));
    let far = |x: &[f32; 3]| (0..3).map(|k| (x[k] - c[k]).powi(2)).sum::<f32>();
    (16..=255u8)
        .zip(LAB.iter())
        .min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
        .map_or(255, |(i, _)| i)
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
}

/// 1つのセル。幅の広い文字の右半分は `text` が空。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// 書記素
    pub text: String,
    /// 見た目
    pub style: Style,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            text: " ".to_owned(),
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
    /// パレットの候補
    PaletteItem(usize),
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
                s.push_str(&c.text);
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
        s.graphemes(true).map(|g| self.grapheme_width(g)).sum()
    }

    /// 行を見た目で埋める。
    pub fn fill(&mut self, y: u16, x0: u16, x1: u16, style: Style) {
        for x in x0..x1.min(self.width) {
            self.put_cell(x, y, " ", style);
        }
    }

    fn put_cell(&mut self, x: u16, y: u16, text: &str, style: Style) {
        if x >= self.width || y >= self.height {
            return;
        }
        let i = y as usize * self.width as usize + x as usize;
        // 幅の広い文字の片方を上書きしたら、もう片方を空白にする
        if self.cells[i].text.is_empty() && x > 0 {
            self.cells[i - 1].text = " ".to_owned();
        }
        if x + 1 < self.width && self.cells[i + 1].text.is_empty() {
            self.cells[i + 1].text = " ".to_owned();
        }
        self.cells[i] = Cell {
            text: text.to_owned(),
            style,
        };
    }

    /// 文字列を書く。`max_x` を越える分は切る。書き終えた位置を返す。
    pub fn put_str(&mut self, x: u16, y: u16, s: &str, style: Style, max_x: u16) -> u16 {
        let max_x = max_x.min(self.width);
        let mut x = x;
        for g in s.graphemes(true) {
            let g: String = g.chars().map(safe_char).collect();
            let w = self.grapheme_width(&g);
            if w == 0 {
                continue;
            }
            if x + w > max_x {
                // 入りきらない幅の広い文字は空白で埋める
                while x < max_x {
                    self.put_cell(x, y, " ", style);
                    x += 1;
                }
                break;
            }
            self.put_cell(x, y, &g, style);
            if w == 2 {
                let i = y as usize * self.width as usize + x as usize + 1;
                if y < self.height && x + 1 < self.width {
                    if x + 2 < self.width && self.cells[i + 1].text.is_empty() {
                        self.cells[i + 1].text = " ".to_owned();
                    }
                    self.cells[i] = Cell {
                        text: String::new(),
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
                let w = self.grapheme_width(&c.text).max(1);
                // 端末の数える幅が違うかもしれない文字は、先に2桁とも空白にしてから描き、
                // 次の文字の位置を指定し直す。残像と重なりが出ない (06 §4.5)
                let uncertain = self.measure.is_uncertain(&c.text);
                if uncertain {
                    for _ in 0..w {
                        out.push(' ');
                    }
                    let _ = write!(out, "\u{1b}[{};{}H", y + 1, x + 1);
                }
                for ch in c.text.chars() {
                    out.push(safe_char(ch));
                }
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
        out.push_str(&s.fg.sgr(false, depth));
    }
    if s.bg != Color::Default {
        out.push(';');
        out.push_str(&s.bg.sgr(true, depth));
    }
    out.push('m');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_follow_depth() {
        let c = Color::Rgb(255, 128, 0);
        assert_eq!(c.sgr(false, ColorDepth::TrueColor), "38;2;255;128;0");
        assert_eq!(c.sgr(true, ColorDepth::Ansi256), "48;5;208");
        assert_eq!(
            Color::Rgb(250, 250, 250).sgr(false, ColorDepth::Ansi16),
            "97"
        );
        assert_eq!(Color::Ansi(9).sgr(false, ColorDepth::Ansi16), "91");
        assert_eq!(Color::Gray.sgr(true, ColorDepth::Ansi16), "100");
        assert_eq!(Color::Default.sgr(false, ColorDepth::Ansi16), "39");
        assert_eq!(
            Color::Rgb(128, 128, 128).sgr(false, ColorDepth::Ansi256),
            "38;5;244"
        );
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

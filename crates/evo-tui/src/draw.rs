//! 表示モデルとシェルのモデルを画面に描く (05 §4、§7)。

use evo_ui::{
    ConfirmModel, ControlCharKind, CursorShape, Decoration, DiagSeverity, DiffKind, DisplayLine,
    DriveKind, FoldMark, GitMark, HelpModel, InputModel, MenuModel, Message, Notice, PaletteModel,
    PaneId, PaneModel, PopupKind, PopupModel, ScrollInfo, Segment, Severity, ShellModel,
    SignatureModel, SplitDir, SplitModel, StatusItem, TabModel, TreeModel, TreeRowKind, ViewId,
    ViewModel, WhitespaceKind,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::i18n::Translator;
use evo_text::layout::CellMeasure;

use crate::screen::{Color, CursorState, Hit, Screen, Style};
use crate::theme::Theme;

/// 画面の矩形 (左の列、上の行、幅、行数)。
type Rect = (u16, u16, u16, u16);

/// 区画1つの場所 (05 §7.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneRect {
    /// 区画
    pub pane: PaneId,
    /// 前に出ているビュー
    pub view: ViewId,
    /// 左の列
    pub x: u16,
    /// 本文の上の行 (タブの行の下)
    pub y: u16,
    /// 幅 (行番号の欄を含む)
    pub width: u16,
    /// 本文の行数
    pub rows: u16,
    /// タブの行。出さないなら `None`
    pub tab_row: Option<u16>,
    /// 行番号の欄の幅
    pub gutter: u16,
    /// 本文の幅
    pub text_width: u16,
    /// 右の外 (`x + width`) の1桁に縦のスクロールバーを出すか (05 §4.7)
    pub scrollbar: bool,
}

impl PaneRect {
    /// 画面の位置が、この区画の本文の中にあるか。
    pub fn contains_text(&self, col: u16, row: u16) -> bool {
        col >= self.x && col < self.x + self.width && row >= self.y && row < self.y + self.rows
    }
}

/// ドラッグで動かせる分割の境目 (05 §2.13)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boundary {
    /// 分割の節 (根からの子の番号の列)
    pub path: Vec<usize>,
    /// 境目の前の子の番号
    pub index: usize,
    /// 向き
    pub dir: SplitDir,
    /// つかめる所 (左の列、上の行、幅、行数)。上下の分割では、下の区画のタブの行
    pub rect: (u16, u16, u16, u16),
    /// 境目が 0 のときの位置 (前の子の間の仕切りを足したもの)
    pub start: u16,
    /// 子に使える大きさ
    pub len: u16,
}

impl Boundary {
    /// 画面の位置がつかめる所にあるか。
    pub fn contains(&self, col: u16, row: u16) -> bool {
        let (x, y, w, h) = self.rect;
        col >= x && col < x + w && row >= y && row < y + h
    }

    /// ポインタの位置に境目を置くときの割合 (千分率)。
    pub fn permille(&self, col: u16, row: u16) -> u32 {
        let at = match self.dir {
            SplitDir::Horizontal => col,
            _ => row,
        };
        let at = u32::from(at.saturating_sub(self.start).min(self.len));
        (at * 1000 + u32::from(self.len) / 2) / u32::from(self.len.max(1))
    }
}

/// 画面の区画。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    /// 編集の領域の上の行
    pub editor_top: u16,
    /// 編集の領域の行数 (タブの行を含む)
    pub editor_rows: u16,
    /// 区画 (分割の木の葉の順)
    pub panes: Vec<PaneRect>,
    /// 左右の分割の境目 (列、上の行、行数)
    pub separators: Vec<(u16, u16, u16)>,
    /// ドラッグで動かせる境目 (05 §2.13)
    pub boundaries: Vec<Boundary>,
    /// 前に出ている区画の番号 (`panes` の中)
    pub focus: usize,
    /// 下の区画 (入力欄、確認、知らせ) の上の行
    pub panel_top: u16,
    /// 状態表示の行
    pub status_row: u16,
    /// ファイルツリーの幅と、行の数 (見出しの行を除く)。出していなければ `None`
    pub tree: Option<(u16, u16)>,
}

impl Layout {
    /// 前に出ている区画。
    pub fn focused(&self) -> Option<&PaneRect> {
        self.panes.get(self.focus)
    }

    /// 画面の位置にある区画の本文。
    pub fn pane_at(&self, col: u16, row: u16) -> Option<&PaneRect> {
        // スクロールバーの上も、その区画として扱う (ホイール。05 §4.7)
        self.panes.iter().find(|p| {
            p.contains_text(col, row)
                || (p.scrollbar && col == p.x + p.width && row >= p.y && row < p.y + p.rows)
        })
    }
}

/// 知らせと確認の文の、折り返す行数の上限。
const MESSAGE_MAX_ROWS: usize = 3;

/// 文を幅 `width` で折り返す (長いパスが入った文が切れないように)。上限を超えた分は捨てる。
pub(crate) fn wrap(text: &str, width: u16, m: &CellMeasure) -> Vec<String> {
    let width = u32::from(width.max(1));
    let mut lines = vec![String::new()];
    let mut used = 0u32;
    for g in text.graphemes(true) {
        let gw = m.grapheme_width(g);
        if used + gw > width && used > 0 {
            if lines.len() == MESSAGE_MAX_ROWS {
                break;
            }
            lines.push(String::new());
            used = 0;
        }
        if let Some(l) = lines.last_mut() {
            l.push_str(g);
        }
        used += gw;
    }
    lines
}

/// 文の幅 (左右に1列ずつ空ける)。
fn message_width(width: u16) -> u16 {
    width.saturating_sub(2).max(1)
}

/// 下の区画の行数を数える。
fn panel_rows(
    shell: &ShellModel,
    tr: &Translator,
    m: &CellMeasure,
    width: u16,
    height: u16,
) -> u16 {
    let lines = |msg| wrap(&tr.tr(msg), message_width(width), m).len() as u16;
    let mut n = 0u16;
    if let Some(c) = &shell.confirm {
        let choices = choice_lines(c, tr, m, width).len().max(1) as u16;
        n += lines(&c.message) + choices + (c.details.len() as u16).min(height / 3);
    } else if let Some(i) = &shell.input {
        n += 1 + i.fields.len() as u16;
    }
    if let Some(notice) = &shell.notice {
        n += notice_lines(shell, notice, tr, m, width).len() as u16;
    }
    n.min(height.saturating_sub(2))
}

/// 区画を決める。`digits` は区画ごとの行番号の桁数。
pub fn layout(
    shell: &ShellModel,
    tr: &Translator,
    m: &CellMeasure,
    width: u16,
    height: u16,
    digits: &dyn Fn(PaneId) -> u32,
) -> Layout {
    let status_row = height.saturating_sub(1);
    let panel = panel_rows(shell, tr, m, width, height);
    let editor_rows = height.saturating_sub(1 + panel).max(1);
    let mut lay = Layout {
        editor_top: 0,
        editor_rows,
        panes: Vec::new(),
        separators: Vec::new(),
        boundaries: Vec::new(),
        focus: 0,
        panel_top: editor_rows,
        status_row,
        tree: None,
    };
    // ファイルツリーは編集の領域の左に固定する (05 §2.7)。右に仕切りを1列
    let left = match &shell.tree {
        Some(t) if width > 4 => {
            let tw = (t.width.min(u32::from(u16::MAX)) as u16).clamp(1, width / 2);
            // 見出しの1行と、キーの案内の1行 (案内があるとき。v0.6.5)
            let hint = u16::from(!t.hint.is_empty() && editor_rows > 3);
            lay.tree = Some((tw, editor_rows.saturating_sub(1 + hint).max(1)));
            lay.separators.push((tw, 0, editor_rows));
            tw + 1
        }
        _ => 0,
    };
    let split = shell.panes.len() > 1;
    let mut place = |id: PaneId, (x, y, w, h): Rect, lay: &mut Layout| {
        let Some(p) = shell.panes.iter().find(|p| p.id == id) else {
            return;
        };
        let tabs = split || p.tabs.len() > 1;
        let (tab_row, y, h) = if tabs && h > 1 {
            (Some(y), y + 1, h - 1)
        } else {
            (None, y, h)
        };
        let gutter = (digits(id) as u16 + 2).min(w / 2);
        let (w, scrollbar) = with_scrollbar(w, gutter);
        if id == shell.focus {
            lay.focus = lay.panes.len();
        }
        lay.panes.push(PaneRect {
            pane: id,
            view: p.active_view().unwrap_or(shell.editor),
            x,
            y,
            width: w,
            rows: h.max(1),
            tab_row,
            gutter,
            text_width: w.saturating_sub(gutter).max(1),
            scrollbar,
        });
    };
    if shell.panes.is_empty() {
        // 区画を知らないホスト (v0.1 の形) では、編集の領域を1つとして扱う
        let gutter = (digits(PaneId::default()) as u16 + 2).min(width / 2);
        let (w, scrollbar) = with_scrollbar(width, gutter);
        lay.panes.push(PaneRect {
            pane: PaneId::default(),
            view: shell.editor,
            x: 0,
            y: 0,
            width: w,
            rows: editor_rows,
            tab_row: None,
            gutter,
            text_width: w.saturating_sub(gutter).max(1),
            scrollbar,
        });
    } else {
        split_rects(
            &shell.layout,
            (left, 0, width.saturating_sub(left).max(1), editor_rows),
            &mut Vec::new(),
            &mut lay,
            &mut place,
        );
    }
    lay
}

/// 本文が 10 桁以上残るなら、右端の1桁をスクロールバーに使う (05 §4.7)。
/// 戻り値は (バーを除いた幅, バーを出すか)。
fn with_scrollbar(w: u16, gutter: u16) -> (u16, bool) {
    if w.saturating_sub(gutter) > 10 {
        (w - 1, true)
    } else {
        (w, false)
    }
}

/// つまみの位置と長さ (溝の中の行。05 §4.7)。
pub(crate) fn scroll_thumb(rows: u16, s: &ScrollInfo) -> (u16, u16) {
    let rows64 = u64::from(rows.max(1));
    let total = s.total_lines.max(1);
    if total <= rows64 {
        return (0, rows.max(1));
    }
    let len = (rows64 * rows64).div_ceil(total).clamp(1, rows64);
    let range = total - rows64;
    let room = rows64 - len;
    let top = (s.first_line.min(range) * room + range / 2) / range;
    (top as u16, len as u16)
}

/// つまみの上の端を溝の `top` 行目に置くときの、表示の一番上の行。全体が入るなら `None`。
pub(crate) fn scroll_line_at(rows: u16, total: u64, top: u16) -> Option<u64> {
    let rows64 = u64::from(rows.max(1));
    let (_, len) = scroll_thumb(
        rows,
        &ScrollInfo {
            total_lines: total,
            first_line: 0,
        },
    );
    let room = rows64 - u64::from(len);
    let range = total.checked_sub(rows64).filter(|r| *r > 0)?;
    if room == 0 {
        return None;
    }
    Some((u64::from(top).min(room) * range + room / 2) / room)
}

/// 縦のスクロールバーを区画の右の外の1桁に描く (05 §4.7)。
fn draw_scrollbar(scr: &mut Screen, lay: &PaneRect, vm: &ViewModel) {
    if !lay.scrollbar {
        return;
    }
    let x = lay.x + lay.width;
    let track = ui(scr, "ui.scrollbar", Style::default());
    let thumb = ui(scr, "ui.scrollbar.thumb", Style::reversed());
    let (top, len) = scroll_thumb(lay.rows, &vm.scroll);
    for r in 0..lay.rows {
        let st = if r >= top && r < top + len {
            thumb
        } else {
            track
        };
        scr.put_str(x, lay.y + r, " ", st, x + 1);
    }
}

/// 割合 (千分率) に従って、大きさ `len` を分ける。どの子も、入るなら1以上。
fn sizes(weights: &[u32], n: usize, len: u16) -> Vec<u16> {
    // 割合を持たないホストでは等分にする
    let w: Vec<u64> = if weights.len() == n && weights.iter().any(|w| *w > 0) {
        weights.iter().map(|w| u64::from(*w)).collect()
    } else {
        vec![1; n]
    };
    let total: u64 = w.iter().sum();
    let mut out = Vec::with_capacity(n);
    let (mut sum, mut used) = (0u64, 0u16);
    for (i, x) in w.iter().enumerate() {
        sum += x;
        let left = (n - 1 - i) as u16;
        let end = ((sum * u64::from(len) + total / 2) / total) as u16;
        let end = end
            .min(len.saturating_sub(left))
            .max((used + 1).min(len))
            .max(used);
        out.push(end - used);
        used = end;
    }
    out
}

/// 分割の木に従って区画を置く。`path` は根からの子の番号の列。
fn split_rects(
    node: &SplitModel,
    (x, y, w, h): Rect,
    path: &mut Vec<usize>,
    lay: &mut Layout,
    place: &mut dyn FnMut(PaneId, Rect, &mut Layout),
) {
    match node {
        SplitModel::Leaf(id) => place(*id, (x, y, w, h), lay),
        SplitModel::Node {
            dir,
            children,
            weights,
        } => {
            let n = children.len().max(1);
            // 左右の分割では、境目に1列ずつ使う
            let across = *dir == SplitDir::Horizontal;
            let avail = if across {
                w.saturating_sub(n as u16 - 1)
            } else {
                h
            };
            let mut at = if across { x } else { y };
            for (i, (c, size)) in children.iter().zip(sizes(weights, n, avail)).enumerate() {
                let rect = if across {
                    (at, y, size.max(1), h)
                } else {
                    (x, at, w, size.max(1))
                };
                path.push(i);
                split_rects(c, rect, path, lay, place);
                path.pop();
                at += size;
                if i + 1 == n {
                    break;
                }
                let grab = if across {
                    lay.separators.push((at, y, h));
                    (at, y, 1, h)
                } else {
                    (x, at, w, 1)
                };
                lay.boundaries.push(Boundary {
                    path: path.clone(),
                    index: i,
                    dir: *dir,
                    rect: grab,
                    start: if across { x + i as u16 } else { y },
                    len: avail,
                });
                at += u16::from(across);
            }
        }
    }
}

/// 装飾のスタイルの名前 (05 §5、§5.3)。テーマはこの名前で色を変える。
fn style_name(d: &Decoration) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow::{Borrowed, Owned};
    let diff = |k: &DiffKind| match k {
        DiffKind::Added => "added",
        DiffKind::Removed => "removed",
        _ => "changed",
    };
    Some(match d {
        Decoration::Selection => Borrowed("selection"),
        Decoration::SearchMatch => Borrowed("search.match"),
        Decoration::SearchCurrent => Borrowed("search.current"),
        Decoration::Preedit => Borrowed("preedit"),
        Decoration::Whitespace(_) => Borrowed("whitespace"),
        Decoration::ControlChar(ControlCharKind::Bidi) => Borrowed("control.bidi"),
        Decoration::ControlChar(_) => Borrowed("control"),
        Decoration::Syntax(n) => Owned(format!("syntax.{n}")),
        Decoration::Diagnostic(n) => Owned(format!("diagnostic.{n}")),
        Decoration::DiffLine(k) => Owned(format!("diff.{}", diff(k))),
        Decoration::DiffInline(k) => Owned(format!("diff.inline.{}", diff(k))),
        Decoration::Suggestion => Borrowed("suggestion"),
        Decoration::Named(n) => Borrowed(n.as_str()),
        _ => return None,
    })
}

fn deco_style(theme: &Theme, decos: &[Decoration], line: &[Decoration]) -> Style {
    let mut s = Style::default();
    for d in line {
        // 競合の塊の行 (v0.6。ADR-0076)
        if matches!(d, Decoration::Named(_)) {
            themed(theme, d, &mut s);
        }
        if let Decoration::DiffLine(k) = d {
            s.fg = match k {
                DiffKind::Added => Color::Green,
                DiffKind::Removed => Color::Red,
                _ => Color::Yellow,
            };
            themed(theme, d, &mut s);
        }
    }
    // 構文の色を先に当て、選択や検索の一致を上に重ねる
    for d in decos {
        if matches!(d, Decoration::Syntax(_)) {
            themed(theme, d, &mut s);
        }
    }
    // 一覧で選んでいる行は、行の中の色より勝つ (v0.6.10。05 §5.5)
    if let Some(d) = line.iter().find(|d| is_list_row(d)) {
        s = list_row(theme, d);
    }
    for d in decos {
        match d {
            Decoration::Selection => s.reverse = true,
            Decoration::SearchMatch => {
                s.bg = Color::Yellow;
                s.fg = Color::Black;
            }
            Decoration::SearchCurrent => {
                s.bg = Color::Cyan;
                s.fg = Color::Black;
                s.bold = true;
            }
            Decoration::Preedit => s.underline = true,
            Decoration::DiffInline(k) => {
                s.bold = true;
                s.fg = Color::Black;
                s.bg = match k {
                    DiffKind::Added => Color::Green,
                    DiffKind::Removed => Color::Red,
                    _ => Color::Yellow,
                };
            }
            Decoration::ControlChar(ControlCharKind::Bidi) => {
                s.bg = Color::Red;
                s.fg = Color::White;
                s.bold = true;
            }
            Decoration::ControlChar(_) => s.fg = Color::Cyan,
            Decoration::Whitespace(_) => s.dim = true,
            Decoration::Diagnostic(n) if n == "unencodable" => {
                // 保存の文字コードで表せない文字 (ADR-0064)
                s.fg = Color::Red;
                s.underline = true;
            }
            // 言語サーバーの診断 (05 §2.9)。下線を描けない端末では色で分かる
            Decoration::Diagnostic(n) => {
                s.underline = true;
                s.fg = match n.as_str() {
                    "error" => Color::Red,
                    "warning" => Color::Yellow,
                    _ => s.fg,
                };
            }
            _ => {}
        }
        if !matches!(d, Decoration::Syntax(_)) {
            themed(theme, d, &mut s);
        }
    }
    // 今の一致は選択でもあるので、反転が残ると地と文字が入れ替わり、ほかの一致より目立たなくなる
    if decos.iter().any(|d| matches!(d, Decoration::SearchCurrent)) {
        s.reverse = false;
    }
    s
}

/// 一覧で選んでいる行の装飾か (05 §5.5)。
fn is_list_row(d: &Decoration) -> bool {
    matches!(d, Decoration::Named(n) if n == "list.current" || n == "list.current.inactive")
}

/// 一覧で選んでいる行の見た目。テーマになければ、フォーカスがあれば反転、なければ下線。
fn list_row(theme: &Theme, d: &Decoration) -> Style {
    let mut s = if matches!(d, Decoration::Named(n) if n == "list.current") {
        Style::reversed()
    } else {
        Style {
            underline: true,
            ..Style::default()
        }
    };
    themed(theme, d, &mut s);
    s
}

/// 地の上に重ねる見た目。前景のないテーマでは `fallback` の色にする。
fn over(scr: &Screen, base: Style, name: &str, fallback: Color) -> Style {
    ui(
        scr,
        name,
        Style {
            fg: fallback,
            ..base
        },
    )
}

/// 今使えない項目の見た目。端末の薄い字は端末ごとに読みにくさが違うので、テーマの色があればそれを使う。
fn disabled(scr: &Screen, base: Style) -> Style {
    let dim = scr.theme().lookup("ui.disabled").is_none();
    ui(scr, "ui.disabled", Style { dim, ..base })
}

/// 画面の部品の見た目 (05 §5.4)。テーマに `name` があれば `fallback` に重ねる。
fn ui(scr: &Screen, name: &str, fallback: Style) -> Style {
    let mut s = fallback;
    if let Some(t) = scr.theme().lookup(name) {
        t.apply(&mut s);
    }
    s
}

/// 前景だけを決めた見た目。
fn fg(c: Color) -> Style {
    Style {
        fg: c,
        ..Style::default()
    }
}

/// テーマに名前があれば重ねる。
fn themed(theme: &Theme, d: &Decoration, s: &mut Style) {
    if let Some(st) = style_name(d).and_then(|n| theme.lookup(&n).copied()) {
        st.apply(s);
    }
}

/// 空白の可視化 (FR-107) の記号。空白の区間でなければ `None`。
/// 改行の記号は幅 0 の区間に出すので、行の後ろの1列を使う。
fn whitespace_text(scr: &Screen, seg: &Segment) -> Option<String> {
    let kind = seg.decorations.iter().find_map(|d| match d {
        Decoration::Whitespace(k) => Some(*k),
        _ => None,
    })?;
    let n = seg.width as usize;
    // 曖昧幅を全角で数える設定では、1 列の ASCII の記号に替える
    let pick = |s: &'static str, ascii: &'static str| {
        if scr.text_width(s) == 1 { s } else { ascii }
    };
    Some(match kind {
        WhitespaceKind::Space => pick("·", ".").repeat(seg.text.chars().count()),
        WhitespaceKind::Ideographic => {
            // 四角はいつも幅 2 で数える (06 §4.5)
            "□".repeat(seg.text.chars().count())
        }
        WhitespaceKind::Tab => format!("{}{}", pick("→", ">"), " ".repeat(n.saturating_sub(1))),
        WhitespaceKind::CrLf => pick("↵", "$").into(),
        WhitespaceKind::Lf => pick("↓", "$").into(),
        WhitespaceKind::Cr => pick("←", "$").into(),
        _ => return None,
    })
}

/// 1行を描く。
fn draw_line(scr: &mut Screen, y: u16, lay: &PaneRect, line: &DisplayLine, vm: &ViewModel) {
    let (digits, diag_column) = (vm.gutter_digits, vm.diag_column);
    let gstyle = ui(scr, "ui.gutter", fg(Color::Gray));
    // カーソルのある行は、番号の色も変える (v0.6.9。05 §2.13)
    let current = line
        .line_decorations
        .iter()
        .any(|d| matches!(d, Decoration::Named(n) if n == "current_line"));
    let row = line.line_decorations.iter().find(|d| is_list_row(d));
    let row = row.map(|d| list_row(scr.theme(), d));
    let nstyle = match row {
        Some(st) => st,
        None if current => ui(scr, "ui.gutter.current", gstyle),
        None => gstyle,
    };
    let num = line
        .gutter
        .number
        .map(|n| format!("{n:>w$}", w = digits as usize))
        .unwrap_or_else(|| " ".repeat(digits as usize));
    // 差分と Git の変更行の印 (05 §2.8。スタイル `diff.gutter.*`)
    let (mark, mstyle) = match line.gutter.diff {
        Some(k) => {
            let (m, fg, name) = match k {
                DiffKind::Added => ("+", Color::Green, "diff.gutter.added"),
                DiffKind::Removed => ("-", Color::Red, "diff.gutter.removed"),
                _ => ("~", Color::Yellow, "diff.gutter.modified"),
            };
            let mut st = Style {
                fg,
                ..Style::default()
            };
            if let Some(t) = scr.theme().lookup(name) {
                t.apply(&mut st);
            }
            (m, st)
        }
        None => (" ", row.unwrap_or(gstyle)),
    };
    let gend = lay.x + lay.gutter;
    let x = scr.put_str(lay.x, y, &num, nstyle, gend);
    // blame の欄 (v0.6.1。05 §2.8.1)。行番号の欄の一番左。最後の1桁は区切り
    let bw = u16::try_from(vm.blame_width).unwrap_or(0).min(lay.gutter);
    if bw > 0 {
        let bstyle = ui(scr, "ui.gutter.blame", fg(Color::Gray));
        let bend = lay.x + bw - 1;
        scr.fill(y, lay.x, lay.x + bw, gstyle);
        if let Some(t) = &line.gutter.blame {
            scr.put_str(lay.x, y, t, bstyle, bend);
        }
    }
    let dx = lay.x + bw;
    // 診断の印 (05 §2.9)。行番号の欄の一番左の1桁 (blame の欄があればその右)
    if diag_column && let Some(sev) = line.gutter.diag {
        let (m, color) = match sev {
            DiagSeverity::Error => ("E", Color::Red),
            DiagSeverity::Warning => ("W", Color::Yellow),
            _ => ("i", Color::Gray),
        };
        let mut st = Style {
            fg: color,
            bold: true,
            ..Style::default()
        };
        if let Some(t) = scr
            .theme()
            .lookup(&format!("diagnostic.gutter.{}", sev.name()))
        {
            t.apply(&mut st);
        }
        scr.put_str(dx, y, m, st, gend);
    }
    let x = scr.put_str(x, y, mark, mstyle, gend);
    scr.fill(y, x, gend, row.unwrap_or_default());
    // 折りたたみの印 (v0.6.14。05 §2.14)。本文の前の空き1桁に出す
    if let Some(f) = line.gutter.fold
        && x < gend
    {
        let m = match f {
            FoldMark::Closed => ("▸", ">"),
            FoldMark::Open => ("▾", "v"),
        };
        let st = ui(scr, "ui.gutter.fold", fg(Color::Cyan));
        // 曖昧幅を全角で数える設定では、1列の文字に替える
        let m = if scr.text_width(m.0) == 1 { m.0 } else { m.1 };
        scr.put_str(gend - 1, y, m, st, gend);
    }
    let max = gend + lay.text_width;
    let mut x = gend;
    for seg in &line.segments {
        let st = deco_style(scr.theme(), &seg.decorations, &line.line_decorations);
        x = match whitespace_text(scr, seg) {
            Some(t) => scr.put_str(x, y, &t, st, max),
            None => scr.put_str(x, y, &seg.text, st, max),
        };
        if x >= max {
            break;
        }
    }
    let rest = if line.line_decorations.is_empty() {
        Style::default()
    } else {
        deco_style(scr.theme(), &[], &line.line_decorations)
    };
    scr.fill(y, x, max, rest);
}

/// 論理位置の画面の列 (本文の領域の中の 0 から)。見つからなければ `None`。
pub fn column_of(scr: &Screen, line: &DisplayLine, pos: usize) -> Option<u16> {
    if pos < line.range.start || pos > line.range.end {
        return None;
    }
    let mut col: u32 = 0;
    for seg in &line.segments {
        if seg.is_virtual {
            if let Some(s) = &seg.source
                && s.start <= pos
                && pos < s.end
            {
                return Some(col as u16);
            }
            // 未確定の文字列などは、その後ろにカーソルを置く
            col += seg.width;
            continue;
        }
        let Some(s) = &seg.source else {
            col += seg.width;
            continue;
        };
        if pos < s.start {
            return Some(col as u16);
        }
        if pos < s.end {
            if seg.text.len() == s.len() {
                let off = pos - s.start;
                let w: u32 = seg.text[..off]
                    .graphemes(true)
                    .map(|g| u32::from(scr.grapheme_width(g)))
                    .sum();
                return Some((col + w) as u16);
            }
            return Some(col as u16);
        }
        col += seg.width;
    }
    Some(col as u16)
}

/// 画面の列から論理位置へ (マウス)。
pub fn pos_at(scr: &Screen, line: &DisplayLine, x: u16) -> usize {
    let mut col: u32 = 0;
    let x = u32::from(x);
    let mut last = line.range.start;
    for seg in &line.segments {
        let end = col + seg.width;
        if let Some(s) = &seg.source {
            last = s.end;
            if x < end {
                if seg.is_virtual || seg.text.len() != s.len() {
                    return s.start;
                }
                let mut c = col;
                let mut off = 0;
                for g in seg.text.graphemes(true) {
                    let w = u32::from(scr.grapheme_width(g));
                    if x < c + w {
                        return s.start + off;
                    }
                    c += w;
                    off += g.len();
                }
                return s.end;
            }
        }
        col = end;
    }
    last.max(line.range.start)
        .min(line.range.end)
        .max(if line.segments.is_empty() {
            line.range.start
        } else {
            line.range.end
        })
}

/// 区画の本文の列 (左右並びの差分のビューなら2つ) と、その表示行。
pub fn view_columns<'a>(lay: &PaneRect, vm: &'a ViewModel) -> Vec<(PaneRect, &'a [DisplayLine])> {
    if vm.columns.len() < 2 {
        return vec![(lay.clone(), &vm.lines[..])];
    }
    // 左右に分け、間に1列の仕切りを置く。行番号の欄は列ごとに持つ
    let col_w = lay.width.saturating_sub(1) / 2;
    let mk = |x: u16, w: u16| {
        let gutter = lay.gutter.min(w / 2);
        PaneRect {
            x,
            width: w,
            gutter,
            text_width: w.saturating_sub(gutter).max(1),
            ..lay.clone()
        }
    };
    vec![
        (mk(lay.x, col_w), &vm.columns[0][..]),
        (
            mk(lay.x + col_w + 1, lay.width.saturating_sub(col_w + 1)),
            &vm.columns[1][..],
        ),
    ]
}

/// 区画の本文を描く。`cursor` なら主カーソルの位置を決める。
pub fn draw_view(scr: &mut Screen, lay: &PaneRect, vm: &ViewModel, cursor: bool) {
    let cols = view_columns(lay, vm);
    if cols.len() > 1 {
        let sep = ui(scr, "ui.separator", fg(Color::Gray));
        let x = cols[1].0.x - 1;
        for r in 0..lay.rows {
            scr.put_str(x, lay.y + r, "│", sep, x + 1);
        }
    }
    if cursor {
        scr.cursor = CursorState::Hidden;
    }
    for (rect, lines) in cols {
        draw_lines(scr, &rect, lines, vm, cursor);
    }
    draw_scrollbar(scr, lay, vm);
}

fn draw_lines(
    scr: &mut Screen,
    lay: &PaneRect,
    lines: &[DisplayLine],
    vm: &ViewModel,
    cursor: bool,
) {
    let end = lay.x + lay.width;
    for row in 0..lay.rows {
        let y = lay.y + row;
        match lines.get(row as usize) {
            Some(line) => draw_line(scr, y, lay, line, vm),
            None => {
                scr.fill(y, lay.x, end, Style::default());
                let st = ui(scr, "ui.nontext", fg(Color::Gray));
                scr.put_str(lay.x, y, "~", st, lay.x + lay.gutter);
            }
        }
    }
    if !cursor {
        return;
    }
    // 主でないカーソルは、その文字の見た目を変えて示す (04 §2.2)
    if vm.cursors.len() > 1 {
        let st = ui(scr, "ui.cursor.secondary", Style::reversed());
        for c in vm.cursors.iter().filter(|c| !c.primary) {
            if let Some(row) = lines
                .iter()
                .rposition(|l| l.range.start <= c.pos && c.pos <= l.range.end)
                && let Some(col) = column_of(scr, &lines[row], c.pos)
                && col < lay.text_width
            {
                scr.restyle(lay.x + lay.gutter + col, lay.y + row as u16, st);
            }
        }
    }
    if let Some(c) = vm.cursors.iter().find(|c| c.primary) {
        // 折り返しの境目の位置は、後ろの表示行に出す
        if let Some(row) = lines
            .iter()
            .rposition(|l| l.range.start <= c.pos && c.pos <= l.range.end)
        {
            let line = &lines[row];
            // 折り返しで幅を超えて残した空白の後ろは、右の端に出す
            if let Some(col) = column_of(scr, line, c.pos).map(|col| {
                if col == lay.text_width {
                    col.saturating_sub(1)
                } else {
                    col
                }
            }) && col < lay.text_width
            {
                let x = lay.x + lay.gutter + col;
                let y = lay.y + row as u16;
                scr.cursor = match vm.cursor_shape {
                    CursorShape::Block => CursorState::Block(x, y),
                    CursorShape::Hidden => CursorState::Hidden,
                    _ => CursorState::Bar(x, y),
                };
            }
        }
    }
}

/// タブの名前。
fn tab_label(tr: &Translator, t: &TabModel) -> String {
    let mut s = match (&t.diff_title, &t.title) {
        (Some(d), _) => tr.tr(d),
        (None, Some(n)) => n.clone(),
        (None, None) => tr.id("tui-status-untitled"),
    };
    if t.modified {
        s.push_str(" *");
    }
    format!(" {s} ")
}

/// 入りきらないときに出すタブの範囲 (先頭と、終わりの次)。前に出ているタブが必ず入る。
/// 隠れたタブがある側には、数の印の分を空ける。
fn tab_window(widths: &[u16], active: usize, avail: u16) -> (usize, usize) {
    let n = widths.len();
    let mark = |hidden: usize| {
        if hidden == 0 {
            0
        } else {
            hidden.to_string().len() as u16 + 2
        }
    };
    let mut first = 0;
    loop {
        let mut used = mark(first);
        let mut end = first;
        while end < n && used + widths[end] + mark(n - end - 1) <= avail {
            used += widths[end];
            end += 1;
        }
        if active < end || first >= active {
            return (first, end.max(first + 1).min(n));
        }
        first += 1;
    }
}

/// 区画のタブの行を描く。入りきらなければ左右を省き、隠れた数を出す (05 §2.13)。
fn draw_tabs(scr: &mut Screen, tr: &Translator, lay: &PaneRect, pane: &PaneModel, focused: bool) {
    let Some(y) = lay.tab_row else {
        return;
    };
    let end = lay.x + lay.width + u16::from(lay.scrollbar);
    let bar = ui(
        scr,
        "ui.tabbar",
        Style {
            fg: Color::Gray,
            ..Style::reversed()
        },
    );
    let active = ui(scr, "ui.tab.active", Style::default());
    scr.fill(y, lay.x, end, bar);
    let labels: Vec<String> = pane.tabs.iter().map(|t| tab_label(tr, t)).collect();
    let widths: Vec<u16> = labels.iter().map(|l| scr.text_width(l) + 1).collect();
    let (first, last) = tab_window(&widths, pane.active, end - lay.x);
    // 曖昧幅を全角で数える設定では、1列の記号に替える
    let mark = |scr: &Screen, s: &'static str, ascii: &'static str| {
        if scr.text_width(s) == 1 { s } else { ascii }
    };
    let mut x = lay.x;
    if first > 0 {
        let text = format!("{}{first} ", mark(scr, "‹", "<"));
        let to = scr.put_str(x, y, &text, bar, end);
        scr.add_hit(y, x, to, Hit::Tab(pane.tabs[first - 1].view));
        x = to;
    }
    // 右に隠れたタブがあれば、印の分を残す
    let right = (last < labels.len()).then(|| {
        let text = format!("{}{} ", labels.len() - last, mark(scr, "›", ">"));
        end.saturating_sub(scr.text_width(&text)).max(lay.x)
    });
    let end = right.unwrap_or(end);
    if let Some(rx) = right {
        let text = format!("{}{} ", labels.len() - last, mark(scr, "›", ">"));
        let to = scr.put_str(rx, y, &text, bar, lay.x + lay.width + 1);
        scr.add_hit(y, rx, to, Hit::Tab(pane.tabs[last].view));
    }
    for (i, label) in labels.iter().enumerate().take(last).skip(first) {
        if x >= end {
            break;
        }
        // キーが届く区画のタブだけを、フォーカスの塗りにする (05 §5.5)
        let st = if i == pane.active && focused {
            ui(
                scr,
                "ui.tab.focused",
                Style {
                    bold: true,
                    ..active
                },
            )
        } else if i == pane.active {
            Style {
                underline: true,
                ..active
            }
        } else {
            bar
        };
        let to = scr.put_str(x, y, label, st, end);
        scr.add_hit(y, x, to, Hit::Tab(pane.tabs[i].view));
        x = (to + 1).min(end);
    }
}

/// ファイルツリーを左の `width` 列に描く (05 §2.7)。1行目は根の名前。
/// フォーカスがあるときは、見出しを帯にし、地の色と選んでいる行の色も変える (05 §2.7.1)。
fn draw_tree(
    scr: &mut Screen,
    tr: &Translator,
    t: &TreeModel,
    (width, rows): (u16, u16),
    uncovered: bool,
) {
    let focused = t.focused && uncovered;
    let ground = if t.focused {
        "ui.tree.focused"
    } else {
        "ui.tree"
    };
    let base = ui(scr, ground, Style::default());
    for y in 0..=rows {
        scr.fill(y, 0, width, base);
    }
    let head = if focused {
        let st = ui(
            scr,
            "ui.tree.title.focused",
            Style {
                bold: true,
                ..Style::reversed()
            },
        );
        scr.fill(0, 0, width, st);
        st
    } else {
        ui(scr, "ui.tree.title", Style { bold: true, ..base })
    };
    let title = if t.drives {
        tr.id("tui-tree-drives")
    } else {
        t.root.clone()
    };
    scr.put_str(0, 0, &format!(" {title}"), head, width);
    // 区画の一番下にキーの案内 (05 §2.7.1。ADR-0084)
    if !t.hint.is_empty() {
        let mut st = Style {
            fg: Color::Gray,
            ..base
        };
        if let Some(ts) = scr.theme().lookup("ui.hint") {
            ts.apply(&mut st);
        }
        scr.fill(rows + 1, 0, width, st);
        scr.put_str(0, rows + 1, &format!(" {}", t.hint), st, width);
    }
    for (i, r) in t.rows.iter().enumerate() {
        let y = 1 + i as u16;
        let indent = " ".repeat((r.depth as usize * 2 + 1).min(usize::from(width)));
        let mark = |link: &Option<bool>| match link {
            Some(true) => format!(" {}", tr.id("tui-tree-outside")),
            Some(false) => " →".to_owned(),
            None => String::new(),
        };
        let (text, dim) = match &r.kind {
            TreeRowKind::Folder {
                expanded,
                link,
                ignored,
            } => (
                format!(
                    "{indent}{} {}{}",
                    if *expanded { "▾" } else { "▸" },
                    r.name,
                    mark(link)
                ),
                *ignored,
            ),
            TreeRowKind::File {
                link,
                offline,
                ignored,
            } => {
                let cloud = if *offline {
                    format!(" {}", tr.id("tui-tree-offline"))
                } else {
                    String::new()
                };
                (
                    format!("{indent}  {}{}{cloud}", r.name, mark(link)),
                    *ignored,
                )
            }
            TreeRowKind::Drive { kind, label, empty } => {
                let kind = tr.id(match kind {
                    DriveKind::Fixed => "tui-drive-fixed",
                    DriveKind::Removable => "tui-drive-removable",
                    DriveKind::Network => "tui-drive-network",
                    DriveKind::Optical => "tui-drive-optical",
                    DriveKind::Ram => "tui-drive-ram",
                    _ => "tui-drive-unknown",
                });
                let label = match label {
                    Some(l) if !l.is_empty() => format!(" {l}"),
                    _ => String::new(),
                };
                (format!("{indent}{}{label} ({kind})", r.name), *empty)
            }
            TreeRowKind::Place { recent } => {
                let kind = tr.id(if *recent {
                    "tui-place-recent"
                } else {
                    "tui-place-bookmark"
                });
                (format!("{indent}{} ({kind})", r.name), false)
            }
            TreeRowKind::Loading => (format!("{indent}{}", tr.id("tui-tree-loading")), true),
            TreeRowKind::More(n) => (
                format!(
                    "{indent}{}",
                    tr.tr(&Message::new("tui-tree-more").arg("count", *n))
                ),
                true,
            ),
            TreeRowKind::Error(e) => (
                format!(
                    "{indent}{}",
                    tr.tr(&Message::new("tui-tree-error").arg("reason", e.as_str()))
                ),
                true,
            ),
            _ => (indent, true),
        };
        let mut st = if r.selected && focused {
            ui(scr, "ui.tree.selected", Style::reversed())
        } else if r.selected {
            ui(
                scr,
                "ui.tree.selected.inactive",
                Style {
                    underline: true,
                    ..base
                },
            )
        } else if dim {
            ui(
                scr,
                "ui.tree.dim",
                Style {
                    fg: Color::Gray,
                    ..base
                },
            )
        } else {
            base
        };
        // Git の印: 名前の色と右端の1文字 (05 §2.8。スタイル `tree.git.*`)
        let git = r.git.map(|g| match g {
            GitMark::Modified => ("M", Color::Yellow, "tree.git.modified"),
            GitMark::Added => ("A", Color::Green, "tree.git.added"),
            GitMark::Untracked => ("?", Color::Green, "tree.git.untracked"),
            GitMark::Conflicted => ("U", Color::Red, "tree.git.conflicted"),
            GitMark::Submodule => ("S", Color::Cyan, "tree.git.submodule"),
            GitMark::SubmoduleModified => ("S*", Color::Yellow, "tree.git.modified"),
            _ => ("*", Color::Yellow, "tree.git.contains"),
        });
        if let Some((_, fg, name)) = git
            && !(r.selected && focused)
        {
            st.fg = fg;
            if let Some(ts) = scr.theme().lookup(name) {
                ts.apply(&mut st);
            }
        }
        // 印を付けた行: 行の頭に `*` と色 (v0.6.5。スタイル `tree.marked`)
        let text = if r.marked {
            if !(r.selected && focused) {
                st.fg = Color::Yellow;
                if let Some(ts) = scr.theme().lookup("tree.marked") {
                    ts.apply(&mut st);
                }
            }
            st.bold = true;
            format!("*{}", text.strip_prefix(' ').unwrap_or(&text))
        } else {
            text
        };
        if r.selected {
            scr.fill(y, 0, width, st);
        }
        let end = if git.is_some() && width > 4 {
            width - 2
        } else {
            width
        };
        scr.put_str(0, y, &text, st, end);
        if let Some((letter, _, _)) = git
            && width > 4
        {
            scr.put_str(width - 2, y, letter, st, width);
        }
    }
}

/// 状態表示の文字列 (左と右)。
pub fn status_text(tr: &Translator, items: &[StatusItem]) -> (String, String) {
    let (left, right) = status_parts(tr, items);
    let right: Vec<String> = right.into_iter().map(|(s, _)| s).collect();
    (left.join(" "), right.join("  "))
}

/// 状態表示の部分 (左の列と、右の列)。右の列は、押したときに使うコマンドを添える (05 §2.13)。
type StatusParts = (Vec<String>, Vec<(String, Option<&'static str>)>);

fn status_parts(tr: &Translator, items: &[StatusItem]) -> StatusParts {
    let mut left: Vec<String> = Vec::new();
    let mut right: Vec<String> = Vec::new();
    let mut commands: Vec<Option<&'static str>> = Vec::new();
    for it in items {
        commands.resize(right.len(), None);
        let command = match it {
            StatusItem::Branch(_) => Some("git.branches"),
            StatusItem::Language { .. } => Some("view.set_language"),
            StatusItem::Encoding { .. } => Some("file.choose_encoding"),
            StatusItem::Eol { .. } => Some("file.set_eol"),
            _ => None,
        };
        match it {
            StatusItem::FileName(n) => left.push(n.clone()),
            StatusItem::Untitled => left.push(tr.id("tui-status-untitled")),
            StatusItem::DiffTitle(m) => left.push(tr.tr(m)),
            StatusItem::Modified => left.push(format!("[{}]", tr.id("tui-status-modified"))),
            StatusItem::ReadOnly(m) => left.push(format!("[{}]", tr.tr(m))),
            StatusItem::Loading { done, total } => {
                let pct = if *total == 0 { 100 } else { done * 100 / total };
                left.push(tr.tr(&Message::new("tui-status-loading").arg("percent", pct)));
            }
            StatusItem::LowConfidence => {
                left.push(format!("[{}]", tr.id("tui-status-low-confidence")));
            }
            StatusItem::Restricted => {
                right.push(format!("[{}]", tr.id("tui-status-restricted")));
            }
            StatusItem::Branch(b) => {
                right.push(tr.tr(&Message::new("tui-status-branch").arg("name", b.as_str())));
            }
            StatusItem::GitAheadBehind { ahead, behind } => {
                let mut s = String::new();
                if *ahead > 0 {
                    s.push_str(&format!("↑{ahead}"));
                }
                if *behind > 0 {
                    if !s.is_empty() {
                        s.push(' ');
                    }
                    s.push_str(&format!("↓{behind}"));
                }
                right.push(s);
            }
            StatusItem::GitUnavailable => right.push(tr.id("tui-status-git-unavailable")),
            StatusItem::GitRestricted => right.push(tr.id("tui-status-git-restricted")),
            StatusItem::Job(m) => left.push(tr.tr(m)),
            StatusItem::SwapUnavailable => {
                left.push(format!("[{}]", tr.id("tui-status-swap-unavailable")));
            }
            StatusItem::LanguageServer { starting } => {
                // 言語の名前 (直前の項目) の横に印を付ける (05 §2.9)
                let mark = if *starting { "…" } else { "!" };
                match right.last_mut() {
                    Some(l) => l.push_str(mark),
                    None => right.push(mark.to_string()),
                }
            }
            StatusItem::Diagnostics { errors, warnings } => {
                let mut s = Vec::new();
                if *errors > 0 {
                    s.push(format!("E{errors}"));
                }
                if *warnings > 0 {
                    s.push(format!("W{warnings}"));
                }
                right.push(s.join(" "));
            }
            StatusItem::DiagnosticHere(_, text) => left.push(text.clone()),
            StatusItem::Language { name, stopped } => {
                if *stopped {
                    right.push(tr.tr(
                        &Message::new("tui-status-language-stopped").arg("name", name.as_str()),
                    ));
                } else {
                    right.push(name.clone());
                }
            }
            StatusItem::Search {
                current,
                total,
                capped,
            } => {
                let m = if *capped {
                    Message::new("tui-status-search-capped").arg("total", *total)
                } else if let Some(c) = current {
                    Message::new("tui-status-search")
                        .arg("current", *c)
                        .arg("total", *total)
                } else {
                    Message::new("tui-status-search-total").arg("total", *total)
                };
                right.push(tr.tr(&m));
            }
            StatusItem::Cursors(n) => {
                right.push(tr.tr(&Message::new("tui-status-cursors").arg("count", *n)));
            }
            StatusItem::Position { line, column } => right.push(
                tr.tr(&Message::new("tui-status-position")
                    .arg("line", *line)
                    .arg("column", *column)),
            ),
            StatusItem::Encoding { name, bom } => {
                if *bom {
                    right.push(format!("{name} {}", tr.id("tui-status-bom")));
                } else {
                    right.push(name.clone());
                }
            }
            StatusItem::Eol { name, mixed } => {
                let name = name.to_ascii_uppercase();
                if *mixed {
                    right.push(tr.tr(&Message::new("tui-status-eol-mixed").arg("eol", name)));
                } else {
                    right.push(name);
                }
            }
            _ => {}
        }
        if command.is_some() && right.len() > commands.len() {
            commands.resize(right.len(), command);
        }
    }
    commands.resize(right.len(), None);
    (left, right.into_iter().zip(commands).collect())
}

fn draw_status(scr: &mut Screen, lay: &Layout, tr: &Translator, shell: &ShellModel) {
    let y = lay.status_row;
    let st = ui(scr, "ui.statusbar", Style::reversed());
    scr.fill(y, 0, scr.width, st);
    let (left, parts) = status_parts(tr, &shell.status);
    let left = left.join(" ");
    let mut right = parts
        .iter()
        .map(|(s, _)| s.as_str())
        .collect::<Vec<_>>()
        .join("  ");
    // 右側が入りきらなければ、位置を残して前から削る
    while scr.text_width(&right) + 2 > scr.width && !right.is_empty() {
        let n = right.graphemes(true).next().map_or(1, str::len);
        right.drain(..n);
    }
    let rw = scr.text_width(&right);
    let w = scr.width;
    let lx = scr.put_str(1, y, &left, st, w.saturating_sub(rw + 2));
    let rx = w.saturating_sub(rw + 1).max(lx + 1);
    let mut end = scr.put_str(rx, y, &right, st, w);
    // 前から削ることがあるので、押せる所は後ろから数える
    for (text, command) in parts.iter().rev() {
        let start = end.saturating_sub(scr.text_width(text)).max(rx);
        if let Some(c) = command.filter(|_| start < end) {
            scr.add_hit(y, start, end, Hit::Command(c));
        }
        end = start.saturating_sub(2);
    }
}

/// 知らせの行。隠れた知らせがあれば、後ろにその数を添える (05 §2.12)。長くて入りきらないときは、
/// 最後の行の終わりを詰めて残す。
fn notice_lines(
    shell: &ShellModel,
    n: &Notice,
    tr: &Translator,
    m: &CellMeasure,
    width: u16,
) -> Vec<String> {
    let width = message_width(width);
    let text = tr.tr(&n.message);
    let Some(more) = shell.notice_more.as_ref().map(|x| tr.tr(x)) else {
        return wrap(&text, width, m);
    };
    let mut lines = wrap(&format!("{text} {more}"), width, m);
    if lines.concat().ends_with(&more) {
        return lines;
    }
    let tw = |s: &str| -> u32 { s.graphemes(true).map(|g| m.grapheme_width(g)).sum() };
    if let Some(last) = lines.last_mut() {
        while tw(last) + tw(&more) + 1 > u32::from(width) {
            let Some((i, _)) = last.grapheme_indices(true).next_back() else {
                break;
            };
            last.truncate(i);
        }
        last.push(' ');
        last.push_str(&more);
    }
    lines
}

/// 知らせを描き、使った行数を返す。
fn draw_notice(
    scr: &mut Screen,
    y: u16,
    max_rows: u16,
    tr: &Translator,
    shell: &ShellModel,
    n: &Notice,
) -> u16 {
    let panel = ui(scr, "ui.panel", Style::default());
    let bold = Style {
        bold: true,
        ..panel
    };
    let st = match n.severity {
        Severity::Error => over(scr, bold, "ui.notice.error", Color::Red),
        Severity::Warning => over(scr, bold, "ui.notice.warning", Color::Yellow),
        _ => panel,
    };
    let w = scr.width;
    let lines = notice_lines(shell, n, tr, &scr.measure(), w);
    let mut used = 0;
    for line in lines.iter().take(max_rows as usize) {
        scr.fill(y + used, 0, w, panel);
        scr.put_str(1, y + used, line, st, w);
        used += 1;
    }
    used
}

/// 入力の欄の中身 (文字、カーソル、選択) を `x`〜`right` に描き、カーソルの桁を返す。長い文字列は、
/// カーソルが見える位置まで左を切る。
fn put_field(
    scr: &mut Screen,
    y: u16,
    x: u16,
    right: u16,
    (text, cursor, selection): (&str, usize, &Option<std::ops::Range<usize>>),
    st: Style,
) -> u16 {
    scr.fill(y, x, right, st);
    let avail = right.saturating_sub(x);
    let cursor = cursor.min(text.len());
    let mut start = 0;
    while start < cursor && scr.text_width(&text[start..cursor]) >= avail {
        start += text[start..].graphemes(true).next().map_or(1, str::len);
    }
    let start = start.min(cursor);
    // 選んでいる部分は地の色を変える (左を切ったときは、見えている分だけ)
    let r = selection.clone().unwrap_or(start..start);
    let (a, b) = (r.start.max(start), r.end.max(start));
    let chosen = ui(scr, "selection", Style::reversed());
    let px = scr.put_str(x, y, &text[start..a], st, right);
    let px = scr.put_str(px, y, &text[a..b], chosen, right);
    scr.put_str(px, y, &text[b..], st, right);
    x + scr.text_width(&text[start..cursor])
}

fn draw_input(scr: &mut Screen, top: u16, tr: &Translator, input: &InputModel) {
    let w = scr.width;
    let panel = ui(scr, "ui.panel", Style::default());
    let hint = over(scr, panel, "ui.hint", Color::Gray);
    let head = Style {
        bold: true,
        ..panel
    };
    scr.fill(top, 0, w, panel);
    let mut x = scr.put_str(1, top, &tr.tr(&input.title), head, w);
    for t in &input.toggles {
        let label = format!(" [{}{}]", if t.on { "x " } else { "  " }, tr.tr(&t.label));
        let st = if t.on {
            over(scr, panel, "ui.key", Color::Cyan)
        } else {
            panel
        };
        x = scr.put_str(x, top, &label, st, w);
        if let Some(k) = &t.key {
            x = scr.put_str(x, top, &format!(" {k}"), hint, w);
        }
    }
    if let Some(h) = &input.hint {
        scr.put_str(x + 2, top, &tr.tr(h), hint, w);
    }
    let label_w = input
        .fields
        .iter()
        .map(|f| scr.text_width(&tr.tr(&f.label)))
        .max()
        .unwrap_or(0);
    let field = Style {
        underline: true,
        ..Style::default()
    };
    for (i, f) in input.fields.iter().enumerate() {
        let y = top + 1 + i as u16;
        scr.fill(y, 0, w, panel);
        let label = tr.tr(&f.label);
        let fx = (1 + label_w + 2).max(1 + scr.text_width(&label) + 1);
        // キーが届く欄は、見出しをフォーカスの塗りにし、欄の地も変える (05 §5.5)
        let active = i == input.active;
        let (label_style, field_style) = if active {
            let st = Style {
                bold: true,
                ..Style::reversed()
            };
            let st = ui(scr, "ui.field.label", st);
            scr.fill(y, 0, fx - 1, st);
            (st, ui(scr, "ui.field.active", field))
        } else {
            (panel, ui(scr, "ui.field", field))
        };
        let x0 = scr.put_str(1, y, &label, label_style, w);
        scr.put_str(x0, y, ":", label_style, w);
        let right = w.saturating_sub(1);
        let cx = put_field(
            scr,
            y,
            fx,
            right,
            (&f.text, f.cursor, &f.selection),
            field_style,
        );
        if active {
            scr.cursor = CursorState::Bar(cx.min(right), y);
        }
    }
    if !input.candidates.is_empty() {
        // 候補は見出しの行の右に、入る分だけ出す
        let text = input.candidates.join("  ");
        let x = w.saturating_sub(scr.text_width(&text).min(w / 2) + 1);
        scr.put_str(x, top, &text, hint, w);
    }
}

/// 確認の選択肢を、画面の幅に入るように行に分ける (入らなければ折り返す。ADR-0077)。
/// 各行は (選択肢の番号, 文字列) の列。
fn choice_lines(
    c: &ConfirmModel,
    tr: &Translator,
    m: &CellMeasure,
    width: u16,
) -> Vec<Vec<(usize, String)>> {
    let tw = |s: &str| -> u32 { s.graphemes(true).map(|g| m.grapheme_width(g)).sum() };
    let avail = u32::from(width.saturating_sub(1)).max(1);
    let mut out: Vec<Vec<(usize, String)>> = vec![Vec::new()];
    let mut x = 1u32;
    for (i, (label, _)) in c.choices.iter().enumerate() {
        let text = format!(" {}:{} ", i + 1, tr.tr(label));
        let w = tw(&text);
        if x > 1 && x + w > avail {
            out.push(Vec::new());
            x = 1;
        }
        x += w + 1;
        if let Some(line) = out.last_mut() {
            line.push((i, text));
        }
    }
    out
}

fn draw_confirm(scr: &mut Screen, top: u16, rows: u16, tr: &Translator, c: &ConfirmModel) {
    let w = scr.width;
    let panel = ui(scr, "ui.panel", Style::default());
    for y in top..top + rows {
        scr.fill(y, 0, w, panel);
    }
    let bold = Style {
        bold: true,
        ..panel
    };
    let head = over(scr, bold, "ui.notice.warning", Color::Yellow);
    let chosen = ui(scr, "ui.choice.selected", Style::reversed());
    let lines = wrap(&tr.tr(&c.message), message_width(w), &scr.measure());
    let choices = choice_lines(c, tr, &scr.measure(), w);
    let choice_rows = (choices.len() as u16).min(rows.saturating_sub(1)).max(1);
    let head_rows = (lines.len() as u16)
        .min(rows.saturating_sub(choice_rows))
        .max(1);
    for (i, line) in lines.iter().take(head_rows as usize).enumerate() {
        scr.put_str(1, top + i as u16, line, head, w);
    }
    let detail_rows = rows.saturating_sub(head_rows + choice_rows);
    for (i, d) in c.details.iter().take(detail_rows as usize).enumerate() {
        scr.put_str(3, top + head_rows + i as u16, d, panel, w);
    }
    // 選択肢は下の行から詰める (入りきらないときは、選んでいる行が見えるように)
    let first = choices
        .iter()
        .position(|l| l.iter().any(|(i, _)| *i == c.selected))
        .unwrap_or(0)
        .saturating_sub(choice_rows as usize - 1)
        .min(choices.len().saturating_sub(choice_rows as usize));
    let y0 = top + rows.saturating_sub(choice_rows);
    for (row, line) in choices
        .iter()
        .skip(first)
        .take(choice_rows as usize)
        .enumerate()
    {
        let y = y0 + row as u16;
        let mut x = 1;
        for (i, text) in line {
            let st = if *i == c.selected { chosen } else { panel };
            let to = scr.put_str(x, y, text, st, w);
            scr.add_hit(y, x, to, Hit::Choice(*i));
            x = to + 1;
        }
    }
    scr.cursor = CursorState::Hidden;
}

fn draw_menu(scr: &mut Screen, tr: &Translator, m: &MenuModel, editor_rows: u16) {
    let w = scr.width;
    let bar = ui(scr, "ui.menubar", Style::reversed());
    let open = ui(
        scr,
        "ui.menubar.open",
        Style {
            bold: true,
            ..Style::default()
        },
    );
    let item = ui(scr, "ui.menu", Style::default());
    let picked = ui(scr, "ui.menu.selected", Style::reversed());
    scr.fill(0, 0, w, bar);
    let mut x = 1;
    let mut open_x = 1;
    // 狭い画面では、見出しの間を詰める (見出しが7つになった。v0.6.5)
    let mut labels: Vec<String> = m.groups.iter().map(|g| tr.tr(&g.label)).collect();
    let full: u16 = labels.iter().map(|l| scr.text_width(l) + 2).sum();
    let tight = full + 1 > w;
    // それでも入らなければ、頭文字のキーの案内 `(F)` を省く (見出しが8つになった。v0.6.16)
    if full.saturating_sub(labels.len() as u16) + 1 > w {
        for l in &mut labels {
            if let Some(i) = l.rfind('(') {
                l.truncate(l[..i].trim_end().len());
            }
        }
    }
    for (i, label) in labels.iter().enumerate() {
        let text = if tight {
            format!("{label} ")
        } else {
            format!(" {label} ")
        };
        let st = if i == m.open {
            open_x = x;
            open
        } else {
            bar
        };
        let to = scr.put_str(x, 0, &text, st, w);
        scr.add_hit(0, x, to, Hit::Menu(i));
        x = to;
    }
    let Some(g) = m.groups.get(m.open) else {
        return;
    };
    let items: Vec<(String, String, bool)> = g
        .items
        .iter()
        .map(|it| {
            (
                tr.tr(&it.label),
                it.key.clone().unwrap_or_default(),
                it.enabled,
            )
        })
        .collect();
    let lw = items
        .iter()
        .map(|i| scr.text_width(&i.0))
        .max()
        .unwrap_or(0);
    let kw = items
        .iter()
        .map(|i| scr.text_width(&i.1))
        .max()
        .unwrap_or(0);
    let box_w = (lw + kw + 5).min(w);
    let x0 = open_x.min(w.saturating_sub(box_w));
    let max_rows = editor_rows.saturating_sub(1) as usize;
    // 表示の行: 区切り線 (None) と項目 (ADR-0077)
    let mut lines: Vec<Option<usize>> = Vec::new();
    for (i, it) in g.items.iter().enumerate() {
        if it.separator && i > 0 {
            lines.push(None);
        }
        lines.push(Some(i));
    }
    let sel_line = lines
        .iter()
        .position(|l| *l == Some(m.selected))
        .unwrap_or(0);
    let first = sel_line.saturating_sub(max_rows.saturating_sub(1));
    for (row, line) in lines.iter().skip(first).take(max_rows).enumerate() {
        let y = 1 + row as u16;
        let hit = line.map_or(Hit::Nothing, Hit::MenuItem);
        scr.add_hit(y, x0, x0 + box_w, hit);
        let Some(i) = *line else {
            scr.fill(y, x0, x0 + box_w, item);
            let rule = "─".repeat(box_w.saturating_sub(2) as usize);
            scr.put_str(x0 + 1, y, &rule, disabled(scr, item), x0 + box_w - 1);
            continue;
        };
        let (label, key, enabled) = &items[i];
        let st = match (i == m.selected, enabled) {
            (true, _) => picked,
            (false, true) => item,
            (false, false) => disabled(scr, item),
        };
        scr.fill(y, x0, x0 + box_w, st);
        scr.put_str(x0 + 1, y, label, st, x0 + box_w);
        // とても狭い画面では、キーの案内を省く
        if let Some(dx) = box_w.checked_sub(kw + 1) {
            scr.put_str(x0 + dx, y, key, st, x0 + box_w);
        }
    }
    let shown = lines.len().min(max_rows);
    scroll_marks(
        scr,
        (x0 + box_w).saturating_sub(1),
        first,
        shown,
        lines.len(),
        item,
    );
    scr.cursor = CursorState::Hidden;
}

/// コマンドパレットを編集の領域の上に重ねて描く (05 §3.2.2)。
fn draw_palette(scr: &mut Screen, tr: &Translator, p: &PaletteModel, editor_rows: u16) {
    let w = scr.width;
    let box_w = w.saturating_sub(4).clamp(1, 72);
    let x0 = (w - box_w) / 2;
    let x1 = x0 + box_w;
    let base = ui(scr, "ui.palette", Style::default());
    let picked = ui(scr, "ui.palette.selected", Style::reversed());
    let head = ui(scr, "ui.palette", Style::reversed());
    let field = ui(
        scr,
        "ui.field.active",
        Style {
            underline: true,
            ..Style::default()
        },
    );
    scr.fill(0, x0, x1, head);
    scr.add_hit(0, x0, x1, Hit::Nothing);
    let px = scr.put_str(x0 + 1, 0, "> ", head, x1);
    let right = x1.saturating_sub(1);
    let cx = put_field(scr, 0, px, right, (&p.query, p.cursor, &p.selection), field);
    scr.cursor = CursorState::Bar(cx.min(right), 0);
    let max_rows = editor_rows.saturating_sub(1).clamp(1, 12) as usize;
    if p.items.is_empty() {
        scr.fill(1, x0, x1, base);
        scr.add_hit(1, x0, x1, Hit::Nothing);
        let st = ui(
            scr,
            "ui.hint",
            Style {
                fg: Color::Gray,
                ..base
            },
        );
        scr.put_str(x0 + 1, 1, &tr.id("tui-palette-empty"), st, x1);
        return;
    }
    let hint = ui(
        scr,
        "ui.hint",
        Style {
            fg: Color::Gray,
            ..base
        },
    );
    let first = p.selected.saturating_sub(max_rows - 1);
    for (row, (i, item)) in p
        .items
        .iter()
        .enumerate()
        .skip(first)
        .take(max_rows)
        .enumerate()
    {
        let y = 1 + row as u16;
        // 今使えないコマンドは薄く出す (ADR-0077)
        let st = match (i == p.selected, item.enabled) {
            (true, true) => picked,
            (true, false) => Style {
                dim: true,
                ..picked
            },
            (false, true) => base,
            (false, false) => disabled(scr, base),
        };
        scr.fill(y, x0, x1, st);
        scr.add_hit(y, x0, x1, Hit::PaletteItem(i));
        let key = item.key.clone().unwrap_or_default();
        let kw = scr.text_width(&key);
        let label_end = x1.saturating_sub(kw + 2);
        // ファイル名で開く (05 §3.2.3) とシンボルは、名前の後ろに場所を薄く出す
        let file = matches!(
            item.category.id.as_str(),
            "finder-folder" | "symbol-place" | "symbol-file"
        );
        let cat = if file {
            String::new()
        } else {
            let c = format!("{}: ", tr.tr(&item.category));
            // 名前がもう分類で始まっていれば重ねない (「Git: Git: …」にしない)
            if tr.tr(&item.label).starts_with(&c) {
                String::new()
            } else {
                c
            }
        };
        let x = scr.put_str(
            x0 + 1,
            y,
            &cat,
            if i == p.selected { st } else { hint },
            label_end,
        );
        // 一致した文字を太く出す
        let label = tr.tr(&item.label);
        let mut x = x;
        for (ci, g) in label.chars().enumerate() {
            let gs = if item.matched.contains(&ci) {
                Style { bold: true, ..st }
            } else {
                st
            };
            let mut b = [0u8; 4];
            x = scr.put_str(x, y, g.encode_utf8(&mut b), gs, label_end);
        }
        if file {
            let folder = tr.tr(&item.category);
            if !folder.is_empty() {
                let x = scr.put_str(x, y, "  ", st, label_end);
                scr.put_str(
                    x,
                    y,
                    &folder,
                    if i == p.selected { st } else { hint },
                    label_end,
                );
            }
        }
        scr.put_str(x1.saturating_sub(kw + 1), y, &key, st, x1);
    }
    let shown = p.items.len().min(max_rows);
    scroll_marks(scr, x1.saturating_sub(1), first, shown, p.items.len(), hint);
}

/// 一覧の上下に続きがあれば、右端に ▴ と ▾ を出す (メニューとパレット)。
fn scroll_marks(scr: &mut Screen, x: u16, first: usize, shown: usize, total: usize, st: Style) {
    if shown == 0 {
        return;
    }
    if first > 0 {
        scr.put_str(x, 1, "▴", st, x + 1);
    }
    if first + shown < total {
        scr.put_str(x, shown as u16, "▾", st, x + 1);
    }
}

fn draw_help(scr: &mut Screen, tr: &Translator, h: &HelpModel, rows: u16) {
    let w = scr.width;
    for y in 0..rows {
        scr.fill(y, 0, w, Style::default());
    }
    let title = ui(
        scr,
        "ui.title",
        Style {
            bold: true,
            ..Style::default()
        },
    );
    scr.fill(0, 0, w, title);
    scr.put_str(1, 0, &tr.id("tui-help-title"), title, w);
    let footer: Vec<String> = h.footer.iter().map(|m| tr.tr(m)).collect();
    let body_rows = rows.saturating_sub(2 + footer.len() as u16) as usize;
    let labels: Vec<String> = h.rows.iter().map(|r| tr.tr(&r.label)).collect();
    let lw = labels
        .iter()
        .map(|l| scr.text_width(l))
        .max()
        .unwrap_or(0)
        .min(w / 2);
    let no_key = tr.id("tui-help-no-key");
    for (i, (r, label)) in h
        .rows
        .iter()
        .zip(&labels)
        .skip(h.scroll as usize)
        .take(body_rows)
        .enumerate()
    {
        let y = 1 + i as u16;
        scr.put_str(2, y, label, Style::default(), 2 + lw);
        let keys = if r.keys.is_empty() {
            no_key.clone()
        } else {
            r.keys.join(", ")
        };
        let st = if r.keys.is_empty() {
            ui(scr, "ui.hint", fg(Color::Gray))
        } else {
            ui(scr, "ui.key", fg(Color::Cyan))
        };
        scr.put_str(4 + lw, y, &keys, st, w);
    }
    let hint = ui(scr, "ui.hint", fg(Color::Gray));
    for (i, f) in footer.iter().enumerate() {
        let y = rows.saturating_sub(footer.len() as u16) + i as u16;
        scr.put_str(1, y, f, hint, w);
    }
    scr.cursor = CursorState::Hidden;
}

/// 画面全体を描く。`views` は `lay.panes` と同じ順の表示モデル。
pub fn draw(
    scr: &mut Screen,
    lay: &Layout,
    tr: &Translator,
    shell: &ShellModel,
    views: &[ViewModel],
) {
    // ツリーにフォーカスがあるときは、編集の区画のカーソルを出さない
    let in_tree = shell.tree.as_ref().is_some_and(|t| t.focused);
    // 上に重なる部品がキーを受けている間は、下の区画とツリーをフォーカスのない見た目にする
    // (05 §5.5。フォーカスの塗りは、いまキーが届く所だけ)
    let covered = shell.confirm.is_some()
        || shell.input.is_some()
        || shell.menu.is_some()
        || shell.help.is_some()
        || shell.palette.is_some();
    let mut popup_at = None;
    for (i, (rect, vm)) in lay.panes.iter().zip(views).enumerate() {
        let focused = i == lay.focus && !in_tree;
        draw_view(scr, rect, vm, focused);
        // フォーカスのない区画は、面を奥に下げる。重なった部品では変えない (打つたびに画面全体が
        // 明滅し、配色を選ぶ枠でも本文の地が見えなくなるため)
        if !focused && let Some(bg) = scr.theme().lookup("ui.text.inactive").and_then(|s| s.bg) {
            for y in rect.y..rect.y + rect.rows {
                scr.tint(y, rect.x, rect.x + rect.width, bg);
            }
        }
        if focused
            && (shell.popup.as_ref().is_some_and(|p| p.view == vm.view)
                || shell.signature.as_ref().is_some_and(|s| s.view == vm.view))
        {
            popup_at = match scr.cursor {
                CursorState::Bar(x, y) | CursorState::Block(x, y) => Some((rect.clone(), x, y)),
                CursorState::Hidden => None,
            };
        }
        if let Some(p) = shell.panes.iter().find(|p| p.id == rect.pane) {
            draw_tabs(scr, tr, rect, p, focused && !covered);
        }
    }
    if let Some((rect, x, y)) = popup_at {
        // 引数の案内はカーソルの上の行。入らなければ下の行に出し、一覧をその下へ送る
        let sig = shell.signature.as_ref().filter(|s| s.view == rect.view);
        let below = sig.is_some() && y <= rect.y;
        let used = shell
            .popup
            .as_ref()
            .filter(|p| p.view == rect.view)
            .and_then(|p| draw_popup(scr, &rect, x, y + u16::from(below), p));
        if let Some(s) = sig {
            let top = used.map_or(y, |u| u.min(y));
            let row = if top > rect.y { top - 1 } else { y + 1 };
            if row < rect.y + rect.rows {
                draw_signature(scr, x, row, s);
            }
        }
    }
    if let (Some(t), Some((w, rows))) = (&shell.tree, lay.tree) {
        draw_tree(scr, tr, t, (w, rows), !covered);
    }
    let sep = ui(scr, "ui.separator", fg(Color::Gray));
    for &(x, y, rows) in &lay.separators {
        for r in y..y + rows {
            scr.put_str(x, r, "│", sep, x + 1);
        }
    }
    let mut y = lay.panel_top;
    if let Some(n) = &shell.notice
        && y < lay.status_row
    {
        y += draw_notice(scr, y, lay.status_row - y, tr, shell, n);
    }
    if let Some(c) = &shell.confirm {
        let rows = lay.status_row.saturating_sub(y);
        draw_confirm(scr, y, rows, tr, c);
    } else if let Some(i) = &shell.input {
        draw_input(scr, y, tr, i);
    }
    draw_status(scr, lay, tr, shell);
    if let Some(h) = &shell.help {
        draw_help(scr, tr, h, lay.status_row);
    } else if let Some(m) = &shell.menu {
        draw_menu(scr, tr, m, lay.editor_rows);
    } else if let Some(p) = &shell.palette {
        draw_palette(scr, tr, p, lay.editor_rows);
    }
}

/// 引数の案内 (v0.6.14。05 §2.14)。1行で、今の引数を強調する。長ければ前を省く。
fn draw_signature(scr: &mut Screen, cx: u16, y: u16, s: &SignatureModel) {
    let base = ui(scr, "ui.popup", Style::reversed());
    let detail = ui(scr, "ui.popup.detail", fg(Color::Gray));
    let active = ui(
        scr,
        "ui.popup.active",
        Style {
            bold: true,
            underline: true,
            ..base
        },
    );
    let r = s.active.clone().unwrap_or(0..0);
    let (mut before, now, after) = (
        s.label[..r.start].to_string(),
        &s.label[r.clone()],
        &s.label[r.end..],
    );
    let count = if s.count > 1 {
        format!("{}/{} ", s.index + 1, s.count)
    } else {
        String::new()
    };
    let max = scr.width.saturating_sub(2).clamp(1, 100);
    let fixed = 2 + scr.text_width(&count);
    let avail = max.saturating_sub(fixed);
    // 今の引数が入るまで、前を1文字ずつ省く
    if scr.text_width(&before) + scr.text_width(now) > avail {
        let need = avail.saturating_sub(scr.text_width(now) + scr.text_width("…"));
        while !before.is_empty() && scr.text_width(&before) > need {
            let n = before.graphemes(true).next().map_or(1, str::len);
            before.drain(..n);
        }
        before.insert(0, '…');
    }
    let want = fixed + scr.text_width(&before) + scr.text_width(now) + scr.text_width(after);
    let w = want.min(max);
    let x0 = cx.min(scr.width.saturating_sub(w));
    let end = x0 + w;
    scr.fill(y, x0, end, base);
    let limit = end.saturating_sub(1);
    let mut x = scr.put_str(x0 + 1, y, &count, detail, limit);
    for (t, st) in [(before.as_str(), base), (now, active), (after, base)] {
        x = scr.put_str(x, y, t, st, limit);
    }
}

/// 浮かぶ要素 (補完の一覧、ホバー。05 §2.9)。カーソルの下に、入らなければ上に出す。
/// 返すのは、出した一番上の行。
fn draw_popup(scr: &mut Screen, rect: &PaneRect, cx: u16, cy: u16, p: &PopupModel) -> Option<u16> {
    let base = ui(scr, "ui.popup", Style::reversed());
    let picked = ui(scr, "ui.popup.selected", Style::default());
    let detail = ui(scr, "ui.popup.detail", fg(Color::Gray));
    let code = ui(scr, "ui.popup.code", fg(Color::Cyan));
    // 中身の幅と行
    let rows: Vec<(String, Option<String>, bool, bool)> = match &p.kind {
        PopupKind::List {
            items,
            selected,
            first,
            ..
        } => items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                (
                    it.label.clone(),
                    it.detail.clone(),
                    first + i == *selected,
                    false,
                )
            })
            .collect(),
        PopupKind::Text { lines, .. } => lines
            .iter()
            .map(|l| (l.text.clone(), None, false, l.code))
            .collect(),
    };
    if rows.is_empty() {
        return None;
    }
    let max_w = match p.kind {
        PopupKind::List { .. } => 60,
        PopupKind::Text { .. } => 80,
    }
    .min(scr.width.saturating_sub(2))
    .max(1);
    let want = rows
        .iter()
        .map(|(l, d, _, _)| {
            scr.text_width(l) + d.as_deref().map_or(0, |d| 2 + scr.text_width(d)) + 2
        })
        .max()
        .unwrap_or(1);
    // 下に続きがあることを示す印の分
    let more = match &p.kind {
        PopupKind::List { first, total, .. } | PopupKind::Text { first, total, .. } => {
            first + rows.len() < *total || *first > 0
        }
    };
    let w = (want + u16::from(more)).clamp(8.min(max_w), max_w);
    let h = rows.len() as u16;
    let top = rect.y;
    let bottom = rect.y + rect.rows;
    let y0 = if cy + 1 + h <= bottom {
        cy + 1
    } else if cy >= top + h {
        cy - h
    } else {
        (cy + 1).min(bottom.saturating_sub(1))
    };
    let x0 = cx.min(scr.width.saturating_sub(w));
    let x1 = x0 + w;
    for (i, (label, det, sel, is_code)) in rows.iter().enumerate() {
        let y = y0 + i as u16;
        if y >= bottom || y >= scr.height {
            break;
        }
        let st = if *sel {
            picked
        } else if *is_code {
            code
        } else {
            base
        };
        scr.fill(y, x0, x1, if *sel { picked } else { base });
        let end = scr.put_str(x0 + 1, y, label, st, x1.saturating_sub(1));
        if let Some(d) = det {
            let dw = scr.text_width(d);
            let dx = x1.saturating_sub(1 + dw).max(end + 2);
            if dx < x1.saturating_sub(1) {
                let ds = if *sel { picked } else { detail };
                scr.put_str(dx, y, d, ds, x1.saturating_sub(1));
            }
        }
    }
    if more {
        let (first, total) = match &p.kind {
            PopupKind::List { first, total, .. } | PopupKind::Text { first, total, .. } => {
                (*first, *total)
            }
        };
        if first > 0 {
            scr.put_str(x1 - 1, y0, "▴", detail, x1);
        }
        if first + rows.len() < total {
            let y = (y0 + h - 1).min(bottom.saturating_sub(1));
            scr.put_str(x1 - 1, y, "▾", detail, x1);
        }
    }
    Some(y0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_colors_syntax_under_selection() {
        let t = Theme::terminal();
        let kw = Decoration::Syntax("keyword".into());
        let s = deco_style(&t, std::slice::from_ref(&kw), &[]);
        assert_eq!(s.fg, Color::Blue);
        assert!(s.bold);
        // 選択は構文の色の上に重なる
        let s = deco_style(&t, &[kw, Decoration::Selection], &[]);
        assert!(s.reverse);
        // テーマで選択の見た目も変えられる
        let v = evo_ui::Value::object([(
            "styles",
            evo_ui::Value::object([(
                "selection",
                evo_ui::Value::object([("bg", evo_ui::Value::from("#203040"))]),
            )]),
        )]);
        let (t, w) = Theme::build(crate::theme::TERMINAL_THEME, &[("mine".into(), v)]);
        assert!(w.is_empty());
        let s = deco_style(&t, &[Decoration::Selection], &[]);
        assert_eq!(s.bg, Color::Rgb(0x20, 0x30, 0x40));
        // 背景を決めた選択は反転しない (ADR-0059)
        assert!(!s.reverse);
        // 既定のテーマでも、選択は構文の色を残して背景を変える
        let t = Theme::builtin();
        let kw = Decoration::Syntax("keyword".into());
        let s = deco_style(&t, &[kw, Decoration::Selection], &[]);
        assert_eq!(s.fg, t.lookup("syntax.keyword").unwrap().fg.unwrap());
        assert_eq!(s.bg, t.lookup("selection").unwrap().bg.unwrap());
        assert!(!s.reverse);
    }

    #[test]
    fn scrollbar_thumb() {
        let si = |total, first| ScrollInfo {
            total_lines: total,
            first_line: first,
        };
        // 画面に入るなら全体
        assert_eq!(scroll_thumb(10, &si(5, 0)), (0, 10));
        // 100 行を 10 行で見る: 長さ 1、先頭と末尾
        assert_eq!(scroll_thumb(10, &si(100, 0)), (0, 1));
        assert_eq!(scroll_thumb(10, &si(100, 90)), (9, 1));
        // 末尾より先へスクロールしても下に留まる
        assert_eq!(scroll_thumb(10, &si(100, 99)), (9, 1));
        // 20 行を 10 行で見る: 長さ 5、半分で真ん中
        assert_eq!(scroll_thumb(10, &si(20, 5)), (3, 5));
    }

    /// つまみを置いた行へ送ると、つまみはそこに描かれる (05 §4.7)。
    #[test]
    fn scrollbar_inverse() {
        for total in [12u64, 20, 57, 100, 12_345] {
            let (_, len) = scroll_thumb(
                10,
                &ScrollInfo {
                    total_lines: total,
                    first_line: 0,
                },
            );
            for top in 0..=(10 - len) {
                let first = scroll_line_at(10, total, top).unwrap();
                assert!(first <= total - 10);
                let s = ScrollInfo {
                    total_lines: total,
                    first_line: first,
                };
                // 短い文書では、つまみの刻みより行が少ない
                let got = scroll_thumb(10, &s).0;
                assert!(got.abs_diff(top) <= u16::from(total < 20), "{total} {top}");
            }
            assert_eq!(scroll_line_at(10, total, 99), Some(total - 10));
        }
        assert_eq!(scroll_line_at(10, 10, 3), None);
    }

    #[test]
    fn split_sizes() {
        assert_eq!(sizes(&[500, 500], 2, 79), [40, 39]);
        assert_eq!(sizes(&[], 3, 9), [3, 3, 3]);
        assert_eq!(sizes(&[100, 900], 2, 5), [1, 4]);
        assert_eq!(sizes(&[900, 100], 2, 5), [4, 1]);
        assert_eq!(sizes(&[900, 100], 2, 1), [1, 0]);
        // 境目を置いた所に、そのまま出る
        for len in [20u16, 79, 80, 213] {
            for at in 2..len - 2 {
                let b = Boundary {
                    path: vec![],
                    index: 0,
                    dir: SplitDir::Horizontal,
                    rect: (0, 0, 1, 1),
                    start: 5,
                    len,
                };
                let p = b.permille(5 + at, 0);
                assert_eq!(sizes(&[p, 1000 - p], 2, len)[0], at, "{len}");
            }
        }
    }

    #[test]
    fn tab_windows() {
        assert_eq!(tab_window(&[5, 5, 5], 2, 15), (0, 3));
        // 入りきらない: 右の印 (3桁) を残す
        assert_eq!(tab_window(&[5, 5, 5, 5], 0, 15), (0, 2));
        assert_eq!(tab_window(&[5, 5, 5, 5], 3, 15), (2, 4));
        assert_eq!(tab_window(&[5, 5, 5, 5], 2, 11), (2, 3));
        // 1つも入らない幅でも、前に出ているタブは出す
        assert_eq!(tab_window(&[50, 50], 1, 10), (1, 2));
    }

    #[test]
    fn wrap_long_messages() {
        let m = CellMeasure::default();
        assert_eq!(wrap("abc", 10, &m), vec!["abc"]);
        assert_eq!(wrap("日本語です", 5, &m), vec!["日本", "語で", "す"]);
        // 上限の行数で止める
        assert_eq!(wrap(&"a".repeat(100), 10, &m).len(), MESSAGE_MAX_ROWS);
    }
}

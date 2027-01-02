//! マウスでの選択: クリックの回数、単語と行の単位、区画の端を越えたときの送り
//! (05 §2.12、ADR-0087)。

use std::time::{Duration, Instant};

use evo_text::{Range, Selection, Text, WordClass, word_class};
use evo_ui::{PointerButton, PointerEvent, PointerKind, ViewId};

use crate::column::Corner;
use crate::commands::Context;
use crate::core::{Core, Env, TimerPurpose};

/// 続けて押したとみなす間隔。
const MULTI_CLICK: Duration = Duration::from_millis(500);
/// 区画の端を越えている間に送る間隔。
const DRAG_SCROLL: Duration = Duration::from_millis(50);
/// 1回に送る行数の上限。
const DRAG_SCROLL_MAX: u32 = 10;

/// 選ぶ単位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Char,
    Word,
    Line,
}

/// 押している間の状態と、最後に押した場所。
#[derive(Debug)]
pub(crate) struct MouseState {
    view: ViewId,
    /// 最後に押した位置と時刻、続けて押した回数
    pos: usize,
    at: Instant,
    unit: Unit,
    /// 押したときに選んだ範囲 (動かしても外れない)
    origin: Range,
    /// ポインタのある位置
    head: usize,
    /// 区画の上下に出た行数 (上は負)
    overflow: i32,
    /// 送りのタイマーが動いている
    scrolling: bool,
    /// Alt を押しながら引いている: 押した角 (v0.6.14。04 §2.3)
    column: Option<Corner>,
}

/// 位置にある、同じ種類の文字の並び。改行の前なら、前の文字の並び。
pub(crate) fn run_at(text: &Text, pos: usize) -> Range {
    let class_of = |c: Option<char>| c.map(word_class).filter(|c| *c != WordClass::Eol);
    let Some(class) = class_of(text.char_at(pos)).or_else(|| class_of(text.char_before(pos)))
    else {
        return Range::point(pos);
    };
    let (mut start, mut end) = (pos, pos);
    while let Some(c) = text.char_before(start).filter(|c| word_class(*c) == class) {
        start -= c.len_utf8();
    }
    while let Some(c) = text.char_at(end).filter(|c| word_class(*c) == class) {
        end += c.len_utf8();
    }
    Range::new(start, end)
}

fn unit_at(text: &Text, pos: usize, unit: Unit) -> Range {
    match unit {
        Unit::Char => Range::point(pos),
        Unit::Word => run_at(text, pos),
        Unit::Line => {
            let line = text.line_of(pos);
            Range::new(text.line_start(line), text.line_end_with_eol(line))
        }
    }
}

impl MouseState {
    /// 押した後で本文が変わっていても、覚えた位置を本文の中の文字の境目に収める。
    fn fit(&mut self, text: &Text) {
        let fix = |p: usize| crate::core::snap(text, p.min(text.len_bytes()));
        self.origin = Range::new(fix(self.origin.anchor), fix(self.origin.head));
        self.head = fix(self.head);
    }
}

/// 入力欄かパレットの欄を押した所 (05 §2.22)。
#[derive(Debug)]
pub(crate) struct FieldMouse {
    field: usize,
    pos: usize,
    at: Instant,
    /// 1回なら文字、2回なら語、3回なら全体 (`Line`)
    unit: Unit,
    /// 押したときに選んだ範囲
    origin: Range,
}

impl Core {
    /// `Event::FieldPointer`: 入力欄かパレットの欄の中を押した、引いた。
    pub(crate) fn field_pointer(
        &mut self,
        kind: PointerKind,
        index: usize,
        shown: usize,
        shift: bool,
        env: &Env<'_>,
    ) {
        let press = kind == PointerKind::Press;
        let field = match self.context() {
            Context::Input => self.input.as_mut().and_then(|i| {
                if press && index < i.fields.len() && index != i.active {
                    (i.active, i.candidate, i.recall) = (index, None, None);
                }
                (index == i.active).then(|| i.field())
            }),
            Context::Palette => self.palette.as_mut().map(|p| &mut p.query),
            _ => None,
        };
        let Some(f) = field else { return };
        let text = Text::from_str(&f.text);
        let pos = crate::sanitize::source_position(&f.text, shown);
        let pos = if evo_text::is_grapheme_boundary(&text, pos) {
            pos
        } else {
            evo_text::prev_grapheme_boundary(&text, pos)
        };
        let around = |unit: Unit| match unit {
            Unit::Line => Range::new(0, text.len_bytes()),
            _ => unit_at(&text, pos, unit),
        };
        match (kind, &self.field_mouse) {
            (PointerKind::Press, last) => {
                let again = last.as_ref().filter(|m| {
                    !shift
                        && m.field == index
                        && m.pos == pos
                        && env.now.saturating_duration_since(m.at) < MULTI_CLICK
                });
                let unit = match again.map(|m| m.unit) {
                    Some(Unit::Char) => Unit::Word,
                    Some(Unit::Word) => Unit::Line,
                    _ => Unit::Char,
                };
                let origin = if shift {
                    Range::new(f.anchor(), pos)
                } else {
                    around(unit)
                };
                f.select(origin.anchor, origin.head);
                self.field_mouse = Some(FieldMouse {
                    field: index,
                    pos,
                    at: env.now,
                    unit,
                    origin: if shift {
                        Range::point(origin.anchor)
                    } else {
                        origin
                    },
                });
                self.preedit = None;
            }
            (PointerKind::Drag, Some(m)) if m.field == index => {
                let (to, from) = (around(m.unit), m.origin);
                if to.start() < from.start() {
                    f.select(from.end(), to.start());
                } else {
                    f.select(from.start(), to.end().max(from.end()));
                }
            }
            _ => return,
        }
        self.redraw = true;
    }

    pub(crate) fn pointer(&mut self, p: PointerEvent, env: &Env<'_>) {
        let menu = p.button == PointerButton::Right && p.kind == PointerKind::Press;
        if !(menu || p.button == PointerButton::Left) || self.context() != Context::Editor {
            return;
        }
        if p.view != self.active_view()
            && !(p.kind == PointerKind::Press && self.focus_view(p.view))
        {
            return;
        }
        let text = self.cur_doc().text.clone();
        let pos = p.pos.min(text.len_bytes());
        let pos = if evo_text::is_grapheme_boundary(&text, pos) {
            pos
        } else {
            evo_text::prev_grapheme_boundary(&text, pos)
        };
        if menu {
            self.context_menu_at(pos);
            return;
        }
        if p.kind == PointerKind::Press && p.mods.alt && !p.mods.shift && !p.mods.ctrl {
            // Alt+クリック: カーソルを足す、外す (04 §2.2)。そのまま引けば矩形選択
            let corner = self.pointer_corner(&text, pos, p.col, env);
            self.toggle_cursor_at(pos, env);
            self.mouse = self.column_ready().then(|| MouseState {
                view: p.view,
                pos,
                at: env.now,
                unit: Unit::Char,
                origin: Range::point(pos),
                head: pos,
                overflow: 0,
                scrolling: false,
                column: Some(corner),
            });
            self.cur_view_mut().dragging = true;
            return;
        }
        match p.kind {
            PointerKind::Press => self.mouse_press(&text, pos, p.mods.shift, env),
            PointerKind::Drag => {
                let corner = self.pointer_corner(&text, pos, p.col, env);
                self.mouse_drag(&text, pos, corner, p.overflow, env);
            }
            PointerKind::Release => {
                self.cur_view_mut().dragging = false;
                if let Some(m) = self.mouse.as_mut() {
                    m.overflow = 0;
                }
            }
            _ => {}
        }
        self.main_mut().history.seal();
        self.redraw = true;
    }

    /// 本文の右クリック (05 §2.21)。選んだ範囲の中なら選択を残し、外ならカーソルを移してから、
    /// その場所でできる操作を出す。
    fn context_menu_at(&mut self, pos: usize) {
        self.mouse = None;
        let v = self.cur_view_mut();
        v.dragging = false;
        let mut ranges = v.selection.ranges().iter();
        if !ranges.any(|r| (r.start()..r.end()).contains(&pos)) {
            v.selection = Selection::point(pos);
            v.sticky_col = None;
        }
        self.main_mut().history.seal();
        self.show_actions();
    }

    /// `Event::Select`: ビューの選択を決める (05 §2.19)。確認やメニューを出している間は受けない。
    pub(crate) fn select_in(&mut self, view: ViewId, anchor: usize, head: usize, env: &Env<'_>) {
        self.tree_unfocus();
        if self.context() != Context::Editor
            || (view != self.active_view() && !self.focus_view(view))
        {
            return;
        }
        let text = &self.cur_doc().text;
        let at = |p| crate::core::snap(text, p);
        let sel = Selection::single(Range::new(at(anchor), at(head)));
        let v = self.cur_view_mut();
        v.selection = sel;
        v.sticky_col = None;
        v.dragging = false;
        self.main_mut().history.seal();
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// ポインタの角。本文の右の外でも、桁はポインタのある所にする。
    fn pointer_corner(&self, text: &Text, pos: usize, col: Option<u32>, env: &Env<'_>) -> Corner {
        let at = self.corner_at(pos, env);
        match col {
            Some(c) if pos == text.line_end(at.0) => {
                (at.0, at.1.max(self.cur_view().scroll_col + c))
            }
            _ => at,
        }
    }

    fn mouse_press(&mut self, text: &Text, pos: usize, shift: bool, env: &Env<'_>) {
        let view = self.active_view();
        // 続けて押した回数で、単位を文字、単語、行と変える
        let unit = match &self.mouse {
            Some(m)
                if !shift
                    && m.column.is_none()
                    && m.view == view
                    && m.pos == pos
                    && env.now.saturating_duration_since(m.at) < MULTI_CLICK =>
            {
                match m.unit {
                    Unit::Char => Unit::Word,
                    Unit::Word => Unit::Line,
                    Unit::Line => Unit::Char,
                }
            }
            _ => Unit::Char,
        };
        let v = self.cur_view_mut();
        let origin = if shift {
            Range::point(v.selection.primary().anchor)
        } else {
            unit_at(text, pos, unit)
        };
        v.selection = Selection::single(if shift {
            Range::new(origin.anchor, pos)
        } else {
            origin
        });
        v.sticky_col = None;
        v.dragging = true;
        let scrolling = self.mouse.as_ref().is_some_and(|m| m.scrolling);
        self.mouse = Some(MouseState {
            view,
            pos,
            at: env.now,
            unit,
            origin,
            head: pos,
            overflow: 0,
            scrolling,
            column: None,
        });
        // 単語と行は、押した場所が見えているので送らない (行の選択の端は次の行の頭になる)
        if unit == Unit::Char {
            self.ensure_visible(env);
        }
    }

    fn mouse_drag(
        &mut self,
        text: &Text,
        pos: usize,
        corner: Corner,
        overflow: i32,
        env: &Env<'_>,
    ) {
        let view = self.active_view();
        if !self.cur_view().dragging {
            return;
        }
        let Some(m) = self.mouse.as_mut().filter(|m| m.view == view) else {
            return;
        };
        m.overflow = overflow;
        m.fit(text);
        let start_timer = overflow != 0 && !m.scrolling;
        // 端を越えて送っている間は、タイマーが位置を進める
        if (overflow == 0 || start_timer)
            && let Some(from) = m.column
        {
            self.column_select(from, corner, env);
        } else if overflow == 0 || start_timer {
            m.head = pos;
            self.cur_view_mut().sticky_col = None;
            self.mouse_extend(text, env);
        }
        if start_timer {
            if let Some(m) = self.mouse.as_mut() {
                m.scrolling = true;
            }
            self.set_timer(TimerPurpose::DragScroll, env.now + DRAG_SCROLL);
        }
    }

    /// 押した範囲から、ポインタのある単位までを選ぶ。
    fn mouse_extend(&mut self, text: &Text, env: &Env<'_>) {
        let Some(m) = &self.mouse else {
            return;
        };
        let (origin, unit) = (m.origin, m.unit);
        let r = unit_at(text, m.head, unit);
        let sel = if m.head < origin.start() {
            Range::new(origin.end(), r.start())
        } else {
            Range::new(origin.start(), r.end().max(origin.end()))
        };
        self.cur_view_mut().selection = Selection::single(sel);
        if unit == Unit::Char {
            self.ensure_visible(env);
        }
    }

    /// 区画の端を越えている間、送りながら選ぶ。
    pub(crate) fn drag_scroll(&mut self, env: &Env<'_>) {
        let active = self.active_view();
        let on = self.context() == Context::Editor && self.cur_view().dragging;
        let Some(m) = self.mouse.as_mut() else {
            return;
        };
        m.scrolling = false;
        if !on || m.view != active || m.overflow == 0 {
            return;
        }
        m.fit(&self.docs[&self.views[&active].doc].text);
        let (before, overflow) = (m.head, m.overflow);
        if m.column.is_some() {
            let what = if overflow < 0 { "up" } else { "down" };
            let at = |c: &Self| c.column_state().map(|s| s.head.0);
            let before = at(self);
            for _ in 0..overflow.unsigned_abs().min(DRAG_SCROLL_MAX) {
                self.column_move(what, env);
            }
            if before.is_some() && at(self) != before {
                if let Some(m) = self.mouse.as_mut() {
                    m.scrolling = true;
                }
                self.set_timer(TimerPurpose::DragScroll, env.now + DRAG_SCROLL);
            }
            return;
        }
        let id = if overflow < 0 {
            "cursor.up"
        } else {
            "cursor.down"
        };
        // 折り返しと桁の保ち方を、キーでの上下と同じにする
        self.cur_view_mut().selection = Selection::point(before);
        for _ in 0..overflow.unsigned_abs().min(DRAG_SCROLL_MAX) {
            self.cursor_command(id, env);
        }
        let head = self.cur_view().selection.primary().head;
        if let Some(m) = self.mouse.as_mut() {
            m.head = head;
            // 文書の端に着いたら止める (また動かせば始まる)
            m.scrolling = head != before;
        }
        let text = self.cur_doc().text.clone();
        self.mouse_extend(&text, env);
        if head != before {
            self.set_timer(TimerPurpose::DragScroll, env.now + DRAG_SCROLL);
        }
        self.redraw = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_follow_the_kind_of_character() {
        let t = Text::from_str("let 漢字かな = a_1;\r\n  \n");
        let run = |pos: usize| {
            let r = run_at(&t, pos);
            t.slice_to_string(r.as_std())
        };
        assert_eq!(run(1), "let");
        assert_eq!(run(4), "漢字");
        assert_eq!(run(10), "かな");
        assert_eq!(run(3), " ");
        assert_eq!(run(t.line_end(0)), ";");
        assert_eq!(run(t.line_start(1)), "  ");
        assert_eq!(run(t.len_bytes()), "");
        let line = unit_at(&t, 5, Unit::Line);
        assert_eq!((line.start(), line.end()), (0, t.line_start(1)));
    }
}

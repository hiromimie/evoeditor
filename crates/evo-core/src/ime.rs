//! 日本語入力の未確定の文字列 (05 §2.19、§3.1)。
//!
//! 未確定の文字列は1つだけなので、受けた場所と一緒に Core が持つ。場所が変わったら消える。

use evo_ui::{InputKind, KeyTarget, Preedit, ViewId};

use crate::commands::Context;
use crate::core::Core;
use crate::sanitize::sanitize_with_cursor;

/// 未確定の文字列を受けた場所。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreeditPlace {
    View(ViewId),
    /// 入力欄の種類と、欄の番号
    Input(InputKind, usize),
    Palette,
}

impl Core {
    /// 今、文字の入力を受ける場所。受けないなら `None`。
    fn preedit_place(&self) -> Option<PreeditPlace> {
        match self.context() {
            Context::Editor => {
                let v = self.cur_view();
                (v.source.is_some() || self.cur_doc().is_editable())
                    .then_some(PreeditPlace::View(v.id))
            }
            Context::Input => {
                let i = self.input.as_ref()?;
                Some(PreeditPlace::Input(i.kind, i.active))
            }
            Context::Palette => Some(PreeditPlace::Palette),
            _ => None,
        }
    }

    /// 未確定の文字列を置き換える。空なら消す。
    pub(crate) fn set_preedit(
        &mut self,
        text: &str,
        cursor: Option<usize>,
        target: Option<std::ops::Range<usize>>,
    ) {
        let place = self.preedit_place().filter(|_| !text.is_empty());
        self.preedit = place.map(|place| {
            let (shown, at) = sanitize_with_cursor(text, cursor.unwrap_or(text.len()));
            let target = target
                .map(|r| {
                    let at = |i| sanitize_with_cursor(text, i).1;
                    at(r.start)..at(r.end)
                })
                .filter(|r| !r.is_empty());
            (
                place,
                Preedit {
                    text: shown,
                    cursor: at,
                    target,
                },
            )
        });
        self.redraw = true;
    }

    /// 場所が変わっていたら、未確定の文字列を消す。
    pub(crate) fn preedit_tidy(&mut self) {
        if let Some((at, _)) = &self.preedit
            && self.preedit_place() != Some(*at)
        {
            self.preedit = None;
            self.redraw = true;
        }
    }

    fn preedit_at(&self, place: PreeditPlace) -> Option<&Preedit> {
        self.preedit
            .as_ref()
            .filter(|(at, _)| *at == place)
            .map(|(_, p)| p)
    }

    /// ビューの未確定の文字列。
    pub(crate) fn view_preedit(&self, view: ViewId) -> Option<&Preedit> {
        self.preedit_at(PreeditPlace::View(view))
    }

    /// 入力欄の未確定の文字列。
    pub(crate) fn input_preedit(&self, kind: InputKind, field: usize) -> Option<&Preedit> {
        self.preedit_at(PreeditPlace::Input(kind, field))
    }

    /// パレットの未確定の文字列。
    pub(crate) fn palette_preedit(&self) -> Option<&Preedit> {
        self.preedit_at(PreeditPlace::Palette)
    }

    /// キーが届く所。
    pub(crate) fn key_target(&self) -> KeyTarget {
        match self.context() {
            Context::Confirm => KeyTarget::Confirm,
            // ヘルプはメニューの上に出る
            Context::Menu if self.help.is_some() => KeyTarget::Help,
            Context::Menu => KeyTarget::Menu,
            Context::Palette => KeyTarget::Palette,
            Context::Input => KeyTarget::Input,
            Context::Tree => KeyTarget::Tree,
            _ => KeyTarget::Editor,
        }
    }

    /// 文字の入力を受けるか。ツリーは、打った文字で名前を探すので受ける。
    pub(crate) fn text_input(&self) -> bool {
        self.key_prefix.is_none()
            && (self.context() == Context::Tree || self.preedit_place().is_some())
    }
}

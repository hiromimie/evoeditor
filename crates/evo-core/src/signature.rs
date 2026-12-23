//! 引数の案内 (v0.6.14。04 §11.3.1、05 §2.14、ADR-0094)。
//!
//! 出している間は、入力とカーソルの移動のたびに求め直す。待つ問い合わせは1つだけにし、
//! 答えが届いたときに古ければ、もう一度だけ求める。

use evo_ui::{SignatureModel, ViewId};

use crate::commands::Context;
use crate::core::Core;
use crate::jobs::{DocId, LspAnswer, LspQuery, LspSignature};
use crate::lspquery::{Kind, Pending};
use crate::sanitize::sanitize;

/// 出している案内。
#[derive(Debug, Clone)]
struct Shown {
    list: Vec<LspSignature>,
    index: usize,
}

/// 求めている、または出している案内。
#[derive(Debug, Clone)]
struct Active {
    doc: DocId,
    view: ViewId,
    /// 最後に尋ねた版と位置
    asked: (u64, usize),
    /// 待っている問い合わせ
    pending: Option<u64>,
    /// 手で求めた (なければ知らせる)
    manual: bool,
    shown: Option<Shown>,
}

/// 引数の案内の状態。
#[derive(Debug, Default)]
pub(crate) struct SignatureState(Option<Active>);

impl Core {
    /// 文字を入れた後。言語サーバーの決めた文字なら求める。
    pub(crate) fn signature_typed(&mut self, c: char) {
        if !self.settings.lsp_signature_help || self.cur_view().selection.ranges().len() > 1 {
            return;
        }
        let Some((doc, ..)) = self.lsp_target() else {
            return;
        };
        let hit = self.docs[&doc]
            .lsp
            .as_ref()
            .is_some_and(|l| l.signature_triggers.contains(&c));
        if hit {
            self.signature_ask(Some(c), false);
        }
    }

    /// `lsp.signature_help`。出していれば次の形を出す。
    pub(crate) fn cmd_signature_help(&mut self) {
        if let Some(a) = &mut self.q.signature.0
            && let Some(s) = &mut a.shown
        {
            s.index = (s.index + 1) % s.list.len();
            self.redraw = true;
            return;
        }
        self.signature_ask(None, true);
    }

    fn signature_ask(&mut self, trigger: Option<char>, manual: bool) {
        let Some((doc, view, version, pos)) = self.lsp_target() else {
            if manual {
                self.lsp_not_ready();
            }
            return;
        };
        let old = self.q.signature.0.take().filter(|a| a.view == view);
        if let Some(p) = old.as_ref().and_then(|a| a.pending) {
            self.lsp_cancel(p);
        }
        let shown = old.as_ref().and_then(|a| a.shown.clone());
        let id = self.lsp_send(
            Pending {
                doc,
                view,
                version,
                pos,
                kind: Kind::Signature,
            },
            LspQuery::Signature {
                trigger,
                again: shown.is_some(),
            },
        );
        self.q.signature.0 = Some(Active {
            doc,
            view,
            asked: (version, pos),
            pending: Some(id),
            manual,
            shown,
        });
    }

    pub(crate) fn signature_answer(&mut self, id: u64, list: Vec<LspSignature>, index: usize) {
        let Some(a) = self
            .q
            .signature
            .0
            .as_mut()
            .filter(|a| a.pending == Some(id))
        else {
            return;
        };
        a.pending = None;
        self.redraw = true;
        if list.is_empty() {
            let manual = a.manual;
            self.q.signature.0 = None;
            if manual {
                self.info("notice-lsp-no-signature");
            }
            return;
        }
        a.manual = false;
        // 利用者が選んだ形は、同じ関数の間は保つ
        let kept = a.shown.as_ref().and_then(|s| {
            let same = s.list.len() == list.len()
                && s.list.iter().zip(&list).all(|(x, y)| x.label == y.label);
            same.then_some(s.index)
        });
        a.shown = Some(Shown {
            index: kept.unwrap_or(index).min(list.len() - 1),
            list,
        });
    }

    /// 答えが得られなかった。引数の案内の問い合わせなら `true` (自動で求めた分は知らせない)。
    pub(crate) fn signature_failed(&mut self, id: u64, answer: &LspAnswer) -> bool {
        let Some(a) = self
            .q
            .signature
            .0
            .as_mut()
            .filter(|a| a.pending == Some(id))
        else {
            return false;
        };
        a.pending = None;
        let manual = a.manual;
        if matches!(answer, LspAnswer::Dropped) {
            // 本文が変わったので答えなかった。次の確かめで尋ね直す
            return true;
        }
        self.q.signature.0 = None;
        self.redraw = true;
        if manual {
            self.info(match answer {
                LspAnswer::Unsupported => "notice-lsp-unsupported",
                _ => "notice-lsp-no-signature",
            });
        }
        true
    }

    /// 入力を1つ処理した後。場面が変わったら消し、本文か位置が変わったら求め直す。
    pub(crate) fn signature_check(&mut self) {
        let Some(a) = &self.q.signature.0 else {
            return;
        };
        let here = (!self.views.is_empty() && !self.panes.is_empty())
            .then(|| self.lsp_target())
            .flatten();
        let ok = here.is_some_and(|(doc, view, ..)| doc == a.doc && view == a.view)
            && self.context() == Context::Editor
            && self.cur_view().selection.ranges().len() == 1;
        let Some((_, _, version, pos)) = here.filter(|_| ok) else {
            self.signature_close();
            return;
        };
        if a.pending.is_none() && a.asked != (version, pos) {
            let manual = a.manual;
            self.signature_ask(None, manual);
        }
    }

    /// 消す。出していたら `true`。
    pub(crate) fn signature_close(&mut self) -> bool {
        let Some(a) = self.q.signature.0.take() else {
            return false;
        };
        if let Some(p) = a.pending {
            self.lsp_cancel(p);
        }
        self.redraw = true;
        a.shown.is_some()
    }

    /// 文書を閉じた、言語サーバーにつながらなくなった。
    pub(crate) fn signature_forget(&mut self, doc: DocId) {
        if self.q.signature.0.as_ref().is_some_and(|a| a.doc == doc) {
            self.q.signature.0 = None;
            self.redraw = true;
        }
    }

    /// 引数の案内の表示モデル。
    pub(crate) fn signature_model(&self) -> Option<SignatureModel> {
        let a = self.q.signature.0.as_ref()?;
        let s = a.shown.as_ref()?;
        let sig = &s.list[s.index];
        // 改行は空白にし、制御文字を除く。強調する範囲がずれないよう、3つに分けて直す
        let clean = |t: &str| sanitize(&t.replace(['\r', '\n', '\t'], " "));
        let r = sig
            .active
            .clone()
            .filter(|r| sig.label.get(r.clone()).is_some())
            .unwrap_or(0..0);
        let mut label = clean(&sig.label[..r.start]);
        let start = label.len();
        label.push_str(&clean(&sig.label[r.clone()]));
        let active = start..label.len();
        label.push_str(&clean(&sig.label[r.end..]));
        Some(SignatureModel {
            view: a.view,
            label,
            active: (!active.is_empty()).then_some(active),
            index: s.index,
            count: s.list.len(),
        })
    }
}

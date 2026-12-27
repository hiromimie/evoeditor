//! undo / redo の履歴 (04 §3。ADR-0023、ADR-0039、ADR-0044)。
//!
//! 直線の履歴。各トランザクションに番号を付け、「状態」をその番号で表す。保存した時点も
//! この番号で記録するので、上限で古い履歴を捨てても、redo の分を捨てても、判定がずれない。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use evo_text::{ChangeSet, Eol, Selection};

/// トランザクションのまとめ方の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    /// 文字の入力 (続けて入力すると1つにまとめる)
    Typing,
    /// それ以外 (1回で1つ)
    Other,
}

/// 連続した入力をまとめる間隔 (04 §3)。
pub const TYPING_GAP: Duration = Duration::from_secs(1);

/// トランザクション。
#[derive(Debug, Clone)]
pub struct Transaction {
    /// 状態の番号 (この変更を当てた後の状態)
    pub id: u64,
    /// 変更セット
    pub changes: ChangeSet,
    /// 編集の前の選択
    pub sel_before: Selection,
    /// 編集の後の選択
    pub sel_after: Selection,
    /// 最後に足した時刻
    pub time: Instant,
    /// まとめ方
    pub kind: GroupKind,
}

impl Transaction {
    fn bytes(&self) -> u64 {
        let ranges = self.sel_before.ranges().len() + self.sel_after.ranges().len();
        (self.changes.byte_size() + ranges * std::mem::size_of::<evo_text::Range>()) as u64
    }
}

/// 履歴。
#[derive(Debug, Clone)]
pub struct History {
    entries: VecDeque<Transaction>,
    /// 当てた件数 (entries[..pos] を当てた状態)
    pos: usize,
    /// entries[0] の前の状態の番号
    base_id: u64,
    next_id: u64,
    bytes: u64,
    max_entries: usize,
    max_bytes: u64,
    /// 入力のまとまりを切るか (カーソルを動かしたなど)
    seal: bool,
    /// 古い履歴を捨てるのを待つか (`hold`)
    held: bool,
    /// 改行をそろえた変更。undo と redo で、文書の改行の種類も戻すため
    eol_switches: Vec<EolSwitch>,
}

/// ファイル全体の改行をそろえた変更 (ADR-0100)。
#[derive(Debug, Clone, Copy)]
struct EolSwitch {
    /// 変更の前の状態の番号と、改行の種類、混ざっていたか
    before: (u64, Eol, bool),
    /// 変更の後の状態の番号と、改行の種類
    after: (u64, Eol),
}

impl History {
    /// 作る。
    pub fn new(max_entries: usize, max_bytes: u64) -> Self {
        Self {
            entries: VecDeque::new(),
            pos: 0,
            base_id: 0,
            next_id: 1,
            bytes: 0,
            max_entries: max_entries.max(1),
            max_bytes,
            seal: false,
            held: false,
            eol_switches: Vec::new(),
        }
    }

    /// 今の状態の番号。
    pub fn state_id(&self) -> u64 {
        if self.pos == 0 {
            self.base_id
        } else {
            self.entries[self.pos - 1].id
        }
    }

    /// 次の入力を、前の入力とまとめないようにする。
    pub fn seal(&mut self) {
        self.seal = true;
    }

    /// 今の状態が、改行をそろえた変更の直後だと覚える。`before` は、その前の状態の番号、
    /// 改行の種類、混ざっていたか。
    pub(crate) fn note_eol(&mut self, before: (u64, Eol, bool), eol: Eol) {
        let after = (self.state_id(), eol);
        self.eol_switches.push(EolSwitch { before, after });
    }

    /// 状態 `from` から今の状態へ undo か redo で移ったときに、文書の改行の種類も変わるなら、
    /// その種類と、混ざっているか。
    pub(crate) fn eol_after_move(&self, from: u64) -> Option<(Eol, bool)> {
        let to = self.state_id();
        self.eol_switches.iter().find_map(|s| {
            if (s.after.0, s.before.0) == (from, to) {
                Some((s.before.1, s.before.2))
            } else if (s.before.0, s.after.0) == (from, to) {
                Some((s.after.1, false))
            } else {
                None
            }
        })
    }

    /// 件数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 空か。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 持っている変更のバイト数。
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// 変更を記録する。`protected` は今の状態の番号を変えてはいけない (保存した時点など) ときに
    /// 渡し、そのときは前のまとまりに足さない。
    pub fn record(
        &mut self,
        changes: ChangeSet,
        sel_before: Selection,
        sel_after: Selection,
        kind: GroupKind,
        now: Instant,
        protected: Option<u64>,
    ) {
        // redo の分を捨てる
        while self.entries.len() > self.pos {
            if let Some(t) = self.entries.pop_back() {
                self.bytes -= t.bytes();
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        let merge = kind == GroupKind::Typing
            && !self.seal
            && protected != Some(self.state_id())
            && self.entries.back().is_some_and(|last| {
                last.kind == GroupKind::Typing
                    && now.saturating_duration_since(last.time) < TYPING_GAP
            });
        self.seal = false;
        if merge && let Some(last) = self.entries.back_mut() {
            self.bytes -= last.bytes();
            last.changes = last.changes.compose(&changes);
            last.sel_after = sel_after;
            last.time = now;
            // まとめた後は別の状態なので番号を変える
            last.id = id;
            self.bytes += last.bytes();
        } else {
            let t = Transaction {
                id,
                changes,
                sel_before,
                sel_after,
                time: now,
                kind,
            };
            self.bytes += t.bytes();
            self.entries.push_back(t);
            self.pos = self.entries.len();
        }
        self.trim();
    }

    /// 上限を超えた古い履歴を捨てる。直前の1件は必ず残す (ADR-0044)。
    fn trim(&mut self) {
        while !self.held
            && self.entries.len() > 1
            && self.pos > 1
            && (self.entries.len() > self.max_entries || self.bytes > self.max_bytes)
        {
            if let Some(t) = self.entries.pop_front() {
                self.bytes -= t.bytes();
                self.base_id = t.id;
                self.pos -= 1;
            }
        }
    }

    /// 古い履歴を捨てるのを待つか。記録した操作の再生の間に、始まりを捨てないため (04 §2.8)。
    pub(crate) fn hold(&mut self, on: bool) {
        self.held = on;
        self.trim();
    }

    /// undo で戻る先の状態の番号。
    pub(crate) fn undo_state(&self) -> Option<u64> {
        Some(match self.pos.checked_sub(1)? {
            0 => self.base_id,
            i => self.entries[i - 1].id,
        })
    }

    /// 状態 `start` の後の変更を、1つにまとめる。`start` が残っていなければ、何もしない。
    pub(crate) fn merge_since(&mut self, start: u64) {
        let from = if self.base_id == start {
            0
        } else {
            match self.entries.iter().position(|t| t.id == start) {
                Some(i) => i + 1,
                None => return,
            }
        };
        if self.pos != self.entries.len() || self.pos < from + 2 {
            return;
        }
        let mut list: Vec<Transaction> = self.entries.drain(from..).collect();
        self.bytes -= list.iter().map(Transaction::bytes).sum::<u64>();
        // 合成には長さだけ時間がかかるので、2つずつまとめる
        while list.len() > 1 {
            let mut next = Vec::with_capacity(list.len().div_ceil(2));
            let mut it = list.into_iter();
            while let Some(mut a) = it.next() {
                if let Some(b) = it.next() {
                    a.changes = a.changes.compose(&b.changes);
                    (a.id, a.sel_after, a.time) = (b.id, b.sel_after, b.time);
                }
                a.kind = GroupKind::Other;
                next.push(a);
            }
            list = next;
        }
        for t in list {
            self.bytes += t.bytes();
            self.entries.push_back(t);
        }
        self.pos = self.entries.len();
        self.trim();
    }

    /// undo できるか。
    pub fn can_undo(&self) -> bool {
        self.pos > 0
    }

    /// redo できるか。
    pub fn can_redo(&self) -> bool {
        self.pos < self.entries.len()
    }

    /// undo: 当てる変更セット (逆変換) と、戻す選択を返す。
    pub fn undo(&mut self) -> Option<(ChangeSet, Selection)> {
        if self.pos == 0 {
            return None;
        }
        self.pos -= 1;
        self.seal = true;
        let t = &self.entries[self.pos];
        Some((t.changes.invert(), t.sel_before.clone()))
    }

    /// redo: 当てる変更セットと、選択を返す。
    pub fn redo(&mut self) -> Option<(ChangeSet, Selection)> {
        if self.pos >= self.entries.len() {
            return None;
        }
        let t = &self.entries[self.pos];
        self.pos += 1;
        self.seal = true;
        Some((t.changes.clone(), t.sel_after.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_text::{Edit, Origin, Text};

    fn ins(t: &Text, at: usize, s: &str) -> ChangeSet {
        ChangeSet::from_edits(t, Origin::User, [Edit::new(at..at, s)])
    }

    #[test]
    fn typing_groups_and_saved_state() {
        let now = Instant::now();
        let mut h = History::new(100, 1 << 20);
        let mut t = Text::new();
        let sel = Selection::point(0);
        let saved = h.state_id();
        for (i, c) in ["a", "b"].iter().enumerate() {
            let cs = ins(&t, i, c);
            cs.apply(&mut t);
            h.record(
                cs,
                sel.clone(),
                sel.clone(),
                GroupKind::Typing,
                now,
                Some(saved),
            );
        }
        assert_eq!(h.len(), 1);
        let (cs, _) = h.undo().unwrap();
        cs.apply(&mut t);
        assert_eq!(t.to_string_lossless(), "");
        assert_eq!(h.state_id(), saved);
        // 1秒以上空くと別のまとまり
        let (cs, _) = h.redo().unwrap();
        cs.apply(&mut t);
        let mid = h.state_id();
        let cs = ins(&t, 2, "c");
        cs.apply(&mut t);
        h.record(
            cs,
            sel.clone(),
            sel.clone(),
            GroupKind::Typing,
            now + TYPING_GAP,
            None,
        );
        assert_eq!(h.len(), 2);
        assert_ne!(h.state_id(), mid);
        // 保存した時点に当たる状態にはまとめない
        let protected = h.state_id();
        let cs = ins(&t, 3, "d");
        cs.apply(&mut t);
        h.record(
            cs,
            sel.clone(),
            sel.clone(),
            GroupKind::Typing,
            now + TYPING_GAP,
            Some(protected),
        );
        assert_eq!(h.len(), 3);
    }

    #[test]
    fn limits_keep_last() {
        let now = Instant::now();
        let mut h = History::new(2, 1000);
        let mut t = Text::new();
        let sel = Selection::point(0);
        for i in 0..5 {
            let cs = ins(&t, i, "x");
            cs.apply(&mut t);
            h.record(cs, sel.clone(), sel.clone(), GroupKind::Other, now, None);
        }
        assert_eq!(h.len(), 2);
        // 大きな1件でも直前の1件は残す
        let big = "y".repeat(2000);
        let cs = ins(&t, 0, &big);
        cs.apply(&mut t);
        h.record(cs, sel.clone(), sel.clone(), GroupKind::Other, now, None);
        assert_eq!(h.len(), 1);
        assert!(h.undo().is_some());
        assert!(h.undo().is_none());
    }

    #[test]
    fn redo_dropped_on_new_edit() {
        let now = Instant::now();
        let mut h = History::new(100, 1 << 20);
        let mut t = Text::new();
        let sel = Selection::point(0);
        let cs = ins(&t, 0, "a");
        cs.apply(&mut t);
        h.record(cs, sel.clone(), sel.clone(), GroupKind::Other, now, None);
        let saved = h.state_id();
        let (cs, _) = h.undo().unwrap();
        cs.apply(&mut t);
        let cs = ins(&t, 0, "b");
        cs.apply(&mut t);
        h.record(cs, sel.clone(), sel.clone(), GroupKind::Other, now, None);
        assert!(!h.can_redo());
        // 保存した状態には二度と戻らない
        assert_ne!(h.state_id(), saved);
        h.undo();
        assert_ne!(h.state_id(), saved);
    }
}

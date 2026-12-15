//! 変更セット (04 §1.3)。
//!
//! 変更セットは「残す・消す・挿入する」の操作の列。消す操作は消した文字列を持つので、
//! 元の本文がなくても逆の変更セットを作れる (undo のため)。長さはすべてバイトで数える。

use std::ops::Range as StdRange;

use crate::text::Text;

/// 変更の出どころ (ADR-0043)。v0.1 で使うのは利用者と外部でのファイル変更だけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Origin {
    /// 利用者の操作
    #[default]
    User,
    /// AI による変更
    Ai,
    /// 外部のエージェントからの変更
    Agent,
    /// LSP による変更
    Lsp,
    /// 外部でのファイルの変更 (読み直し)
    External,
}

/// 操作。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Op {
    /// 元の本文をこのバイト数だけ残す
    Retain(usize),
    /// 元の本文のこの文字列を消す
    Delete(String),
    /// この文字列を挿入する
    Insert(String),
}

impl Op {
    fn len_before(&self) -> usize {
        match self {
            Op::Retain(n) => *n,
            Op::Delete(s) => s.len(),
            Op::Insert(_) => 0,
        }
    }
}

/// 位置の写像で、挿入された場所の位置をどちら側に寄せるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assoc {
    /// 挿入の前に残す
    Before,
    /// 挿入の後ろへ動かす
    After,
}

/// 1つの置き換え (元の本文の範囲を、文字列で置き換える)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// 元の本文の範囲 (バイト)
    pub range: StdRange<usize>,
    /// 置き換える文字列
    pub text: String,
}

impl Edit {
    /// 作る。
    pub fn new(range: StdRange<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }
}

/// 変更セット。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChangeSet {
    ops: Vec<Op>,
    len_before: usize,
    len_after: usize,
    origin: Origin,
}

impl ChangeSet {
    /// 何もしない変更セット。
    pub fn identity(len: usize, origin: Origin) -> Self {
        let mut b = ChangeSetBuilder::new(origin);
        b.retain(len);
        b.finish()
    }

    /// 本文に対する置き換えの列から作る。置き換えは位置の順に並べ直し、重なりは許さない。
    ///
    /// # Panics
    /// 置き換えの範囲が重なっているか、本文の外か、文字の境界にないとき。
    pub fn from_edits(text: &Text, origin: Origin, edits: impl IntoIterator<Item = Edit>) -> Self {
        let mut edits: Vec<Edit> = edits.into_iter().collect();
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        let mut b = ChangeSetBuilder::new(origin);
        let mut pos = 0;
        for e in edits {
            assert!(e.range.start >= pos, "置き換えが重なっている");
            assert!(e.range.end <= text.len_bytes(), "置き換えが本文の外にある");
            assert!(
                text.is_char_boundary(e.range.start) && text.is_char_boundary(e.range.end),
                "置き換えが文字の境界にない"
            );
            b.retain(e.range.start - pos);
            if !e.range.is_empty() {
                b.delete(text.slice_to_string(e.range.clone()));
            }
            b.insert(e.text);
            pos = e.range.end;
        }
        b.retain(text.len_bytes() - pos);
        b.finish()
    }

    /// 操作の列。
    pub fn ops(&self) -> &[Op] {
        &self.ops
    }

    /// 出どころ。
    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// 出どころを変えた写し。
    pub fn with_origin(mut self, origin: Origin) -> Self {
        self.origin = origin;
        self
    }

    /// 当てる前の本文の長さ。
    pub fn len_before(&self) -> usize {
        self.len_before
    }

    /// 当てた後の本文の長さ。
    pub fn len_after(&self) -> usize {
        self.len_after
    }

    /// 本文を変えないか。
    pub fn is_identity(&self) -> bool {
        self.ops.iter().all(|op| matches!(op, Op::Retain(_)))
    }

    /// 持っている文字列 (挿入と削除) の合計のバイト数 (undo の上限に使う。ADR-0039)。
    pub fn byte_size(&self) -> usize {
        self.ops
            .iter()
            .map(|op| match op {
                Op::Retain(_) => 0,
                Op::Delete(s) | Op::Insert(s) => s.len(),
            })
            .sum::<usize>()
            + self.ops.len() * std::mem::size_of::<Op>()
    }

    /// 本文に当てる。
    ///
    /// # Panics
    /// 本文の長さが `len_before` と違うとき。
    pub fn apply(&self, text: &mut Text) {
        assert_eq!(
            text.len_bytes(),
            self.len_before,
            "変更セットと本文の長さが違う"
        );
        let mut pos = 0;
        for op in &self.ops {
            match op {
                Op::Retain(n) => pos += n,
                Op::Delete(s) => text.remove(pos..pos + s.len()),
                Op::Insert(s) => {
                    text.insert(pos, s);
                    pos += s.len();
                }
            }
        }
    }

    /// 逆の変更セット (当てた後の本文を、当てる前に戻す)。
    pub fn invert(&self) -> ChangeSet {
        let mut b = ChangeSetBuilder::new(self.origin);
        for op in &self.ops {
            match op {
                Op::Retain(n) => b.retain(*n),
                Op::Delete(s) => b.insert(s.clone()),
                Op::Insert(s) => b.delete(s.clone()),
            }
        }
        b.finish()
    }

    /// `self` の後に `next` を当てるのと同じ変更セット。出どころは `self` のものを使う。
    ///
    /// # Panics
    /// `self.len_after() != next.len_before()` のとき。
    pub fn compose(&self, next: &ChangeSet) -> ChangeSet {
        assert_eq!(self.len_after, next.len_before, "合成できない長さ");
        let mut out = ChangeSetBuilder::new(self.origin);
        let mut a = OpCursor::new(&self.ops);
        let mut b = OpCursor::new(&next.ops);
        loop {
            match (a.peek(), b.peek()) {
                (None, None) => break,
                (Some(Op::Delete(_)), _) => {
                    let Some(Op::Delete(s)) = a.take_all() else {
                        unreachable!()
                    };
                    out.delete(s);
                }
                (_, Some(Op::Insert(_))) => {
                    let Some(Op::Insert(s)) = b.take_all() else {
                        unreachable!()
                    };
                    out.insert(s);
                }
                (Some(x), Some(y)) => {
                    let ka = match x {
                        Op::Retain(n) => *n,
                        Op::Insert(s) => s.len(),
                        Op::Delete(_) => unreachable!(),
                    } - a.offset;
                    let kb = y.len_before() - b.offset;
                    let k = ka.min(kb);
                    let xa = a.take(k);
                    let yb = b.take(k);
                    match (xa, yb) {
                        (Op::Retain(_), Op::Retain(_)) => out.retain(k),
                        (Op::Retain(_), Op::Delete(t)) => out.delete(t),
                        (Op::Insert(s), Op::Retain(_)) => out.insert(s),
                        (Op::Insert(_), Op::Delete(_)) => {}
                        _ => unreachable!(),
                    }
                }
                (Some(_), None) | (None, Some(_)) => {
                    unreachable!("長さを確かめてあるので、片方だけが残ることはない")
                }
            }
        }
        out.finish()
    }

    /// 当てる前の位置を、当てた後の位置へ写す。
    pub fn map_pos(&self, pos: usize, assoc: Assoc) -> usize {
        let mut old = 0;
        let mut new = 0;
        for op in &self.ops {
            match op {
                Op::Retain(n) => {
                    if pos < old + n {
                        return new + (pos - old);
                    }
                    old += n;
                    new += n;
                }
                Op::Delete(s) => {
                    if pos < old + s.len() {
                        return new;
                    }
                    old += s.len();
                }
                Op::Insert(s) => {
                    if pos == old && assoc == Assoc::Before {
                        return new;
                    }
                    new += s.len();
                }
            }
        }
        new + pos.saturating_sub(old)
    }

    /// 置き換えの列 (元の本文の範囲と、挿入する文字列) として返す。
    pub fn edits(&self) -> Vec<Edit> {
        let mut out: Vec<Edit> = Vec::new();
        let mut pos = 0;
        for op in &self.ops {
            match op {
                Op::Retain(n) => pos += n,
                Op::Delete(s) => {
                    match out.last_mut() {
                        Some(last) if last.range.end == pos => last.range.end += s.len(),
                        _ => out.push(Edit::new(pos..pos + s.len(), String::new())),
                    }
                    pos += s.len();
                }
                Op::Insert(s) => match out.last_mut() {
                    Some(last) if last.range.end == pos => last.text.push_str(s),
                    _ => out.push(Edit::new(pos..pos, s.clone())),
                },
            }
        }
        out
    }
}

/// 操作の列を部分的に取り出すための位置。
struct OpCursor<'a> {
    ops: &'a [Op],
    index: usize,
    offset: usize,
}

impl<'a> OpCursor<'a> {
    fn new(ops: &'a [Op]) -> Self {
        Self {
            ops,
            index: 0,
            offset: 0,
        }
    }

    fn peek(&self) -> Option<&'a Op> {
        self.ops.get(self.index)
    }

    /// 今の操作の残りをすべて取る。
    fn take_all(&mut self) -> Option<Op> {
        let op = self.peek()?;
        let rest = match op {
            Op::Retain(n) => Op::Retain(n - self.offset),
            Op::Delete(s) => Op::Delete(s[self.offset..].to_owned()),
            Op::Insert(s) => Op::Insert(s[self.offset..].to_owned()),
        };
        self.index += 1;
        self.offset = 0;
        Some(rest)
    }

    /// 今の操作から k バイトを取る。
    fn take(&mut self, k: usize) -> Op {
        let op = &self.ops[self.index];
        let start = self.offset;
        let (part, len) = match op {
            Op::Retain(n) => (Op::Retain(k), *n),
            Op::Delete(s) => (Op::Delete(s[start..start + k].to_owned()), s.len()),
            Op::Insert(s) => (Op::Insert(s[start..start + k].to_owned()), s.len()),
        };
        self.offset += k;
        if self.offset == len {
            self.index += 1;
            self.offset = 0;
        }
        part
    }
}

/// 変更セットを順に組み立てる。続く同じ種類の操作はまとめる。
#[derive(Debug)]
pub struct ChangeSetBuilder {
    ops: Vec<Op>,
    len_before: usize,
    len_after: usize,
    origin: Origin,
}

impl ChangeSetBuilder {
    /// 空の組み立て。
    pub fn new(origin: Origin) -> Self {
        Self {
            ops: Vec::new(),
            len_before: 0,
            len_after: 0,
            origin,
        }
    }

    /// 残す。
    pub fn retain(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        self.len_before += n;
        self.len_after += n;
        if let Some(Op::Retain(m)) = self.ops.last_mut() {
            *m += n;
        } else {
            self.ops.push(Op::Retain(n));
        }
    }

    /// 消す。
    pub fn delete(&mut self, s: String) {
        if s.is_empty() {
            return;
        }
        self.len_before += s.len();
        // 挿入と削除が並ぶときは、削除を先に置く (表現を一つにそろえる)
        match self.ops.as_mut_slice() {
            [.., Op::Delete(d)] => d.push_str(&s),
            [.., Op::Delete(d), Op::Insert(_)] => d.push_str(&s),
            [.., Op::Insert(_)] => {
                let ins = self.ops.pop();
                self.ops.push(Op::Delete(s));
                self.ops.extend(ins);
            }
            _ => self.ops.push(Op::Delete(s)),
        }
    }

    /// 挿入する。
    pub fn insert(&mut self, s: String) {
        if s.is_empty() {
            return;
        }
        self.len_after += s.len();
        if let Some(Op::Insert(i)) = self.ops.last_mut() {
            i.push_str(&s);
        } else {
            self.ops.push(Op::Insert(s));
        }
    }

    /// 組み立てを終える。
    pub fn finish(self) -> ChangeSet {
        ChangeSet {
            ops: self.ops,
            len_before: self.len_before,
            len_after: self.len_after,
            origin: self.origin,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, cs: &ChangeSet) -> String {
        let mut t = Text::from_str(text);
        cs.apply(&mut t);
        t.to_string_lossless()
    }

    #[test]
    fn edits_apply_and_invert() {
        let t = Text::from_str("hello world");
        let cs = ChangeSet::from_edits(
            &t,
            Origin::User,
            [Edit::new(0..5, "やあ"), Edit::new(6..11, "")],
        );
        let after = apply("hello world", &cs);
        assert_eq!(after, "やあ ");
        assert_eq!(apply(&after, &cs.invert()), "hello world");
    }

    #[test]
    fn compose_matches_sequential() {
        let t = Text::from_str("abcdef");
        let a = ChangeSet::from_edits(&t, Origin::User, [Edit::new(1..3, "XYZ")]);
        let mid = Text::from_str(&apply("abcdef", &a));
        let b = ChangeSet::from_edits(&mid, Origin::User, [Edit::new(2..5, "")]);
        let c = a.compose(&b);
        assert_eq!(apply("abcdef", &c), apply(&mid.to_string_lossless(), &b));
    }

    #[test]
    fn map_positions() {
        let t = Text::from_str("abcdef");
        let cs = ChangeSet::from_edits(&t, Origin::User, [Edit::new(2..4, "XYZ")]);
        assert_eq!(cs.map_pos(1, Assoc::After), 1);
        assert_eq!(cs.map_pos(2, Assoc::Before), 2);
        assert_eq!(cs.map_pos(3, Assoc::After), 2);
        assert_eq!(cs.map_pos(4, Assoc::After), 5);
        assert_eq!(cs.map_pos(6, Assoc::After), 7);
        let ins = ChangeSet::from_edits(&t, Origin::User, [Edit::new(2..2, "Q")]);
        assert_eq!(ins.map_pos(2, Assoc::Before), 2);
        assert_eq!(ins.map_pos(2, Assoc::After), 3);
    }

    #[test]
    fn edits_roundtrip() {
        let t = Text::from_str("abcdef");
        let e = vec![Edit::new(0..1, "x"), Edit::new(3..3, "y")];
        let cs = ChangeSet::from_edits(&t, Origin::User, e.clone());
        assert_eq!(cs.edits(), e);
    }
}

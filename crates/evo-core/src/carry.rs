//! 整形や読み直しで本文が置き換わったときに、カーソルと選択を同じ文字の所へ運ぶ (04 §11.3.1、ADR-0104)。
//!
//! 変わった範囲の前と後を、空白と改行を除いた文字の並びで対応づける。変更セットの位置の写しだけだと、
//! 置き換わった範囲の中のカーソルは、どれも範囲の端へ寄ってしまう。

use std::ops::Range as Bytes;

use evo_text::{Assoc, ChangeSet, Op, Range, Selection, Text, WordClass, word_class};
use imara_diff::{Algorithm, Diff, InternedInput, TokenSource};

use crate::core::{Core, Env};
use crate::history::GroupKind;

/// 中身が違う所を文字ごとに比べる上限 (前と後のそれぞれの文字の数。空白を除く)。
const MAX_CHARS: usize = 20_000;

/// 変わった範囲の1つ。
struct Region<'a> {
    old: Bytes<usize>,
    new: Bytes<usize>,
    deleted: Vec<&'a str>,
    inserted: Vec<&'a str>,
}

/// 変わった範囲の、文字の対応。
struct Chars {
    /// 空白でない文字の位置と長さ (範囲の始まりから)
    old: Vec<Bytes<usize>>,
    new: Vec<Bytes<usize>>,
    /// 違う所 (文字の番号)。間の文字は順に対応する
    hunks: Vec<(Bytes<usize>, Bytes<usize>)>,
}

struct Slice<'a>(&'a [char]);

impl<'a> TokenSource for Slice<'a> {
    type Token = char;
    type Tokenizer = std::iter::Copied<std::slice::Iter<'a, char>>;
    fn tokenize(&self) -> Self::Tokenizer {
        self.0.iter().copied()
    }
    fn estimate_tokens(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap_or(u32::MAX)
    }
}

fn solid(parts: &[&str]) -> (Vec<Bytes<usize>>, Vec<char>) {
    let mut at = 0;
    let (mut spans, mut chars) = (Vec::new(), Vec::new());
    for c in parts.iter().flat_map(|s| s.chars()) {
        let end = at + c.len_utf8();
        if !c.is_whitespace() {
            spans.push(at..end);
            chars.push(c);
        }
        at = end;
    }
    (spans, chars)
}

impl Chars {
    /// 対応づける。残った文字が半分に満たないときと、違う所が大きすぎるときは `None`。
    fn new(r: &Region<'_>) -> Option<Self> {
        let (old, a) = solid(&r.deleted);
        let (new, b) = solid(&r.inserted);
        let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let tail = a[head..]
            .iter()
            .rev()
            .zip(b[head..].iter().rev())
            .take_while(|(x, y)| x == y)
            .count();
        let (ma, mb) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
        if ma.len().max(mb.len()) > MAX_CHARS {
            return None;
        }
        let input = InternedInput::new(Slice(ma), Slice(mb));
        let mut diff = Diff::compute(Algorithm::Myers, &input);
        diff.postprocess_no_heuristic(&input);
        let shift = |r: Bytes<u32>| r.start as usize + head..r.end as usize + head;
        let hunks: Vec<_> = diff
            .hunks()
            .map(|h| (shift(h.before), shift(h.after)))
            .collect();
        let gone: usize = hunks.iter().map(|h| h.0.len()).sum();
        (gone * 2 <= a.len()).then_some(Self { old, new, hunks })
    }

    /// 前の `i` 番目の文字が行った先。残っていれば `Ok`、なくなっていれば、そこに入った文字の範囲。
    fn target(&self, i: usize) -> Result<usize, Bytes<usize>> {
        let k = self.hunks.partition_point(|h| h.0.end <= i);
        match self.hunks.get(k) {
            Some((b, a)) if b.contains(&i) => Err(a.clone()),
            _ => Ok(match k.checked_sub(1) {
                Some(p) => self.hunks[p].1.end + (i - self.hunks[p].0.end),
                None => i,
            }),
        }
    }
}

struct Carrier<'a> {
    old: &'a Text,
    new: Text,
    cs: &'a ChangeSet,
    regions: Vec<Region<'a>>,
    chars: Vec<Option<Option<Chars>>>,
}

impl<'a> Carrier<'a> {
    fn new(old: &'a Text, cs: &'a ChangeSet) -> Self {
        let mut new = old.clone();
        cs.apply(&mut new);
        let mut regions: Vec<Region<'a>> = Vec::new();
        let (mut o, mut n) = (0, 0);
        for op in cs.ops() {
            let (dl, il) = match op {
                Op::Retain(k) => {
                    o += k;
                    n += k;
                    continue;
                }
                Op::Delete(s) => (s.len(), 0),
                Op::Insert(s) => (0, s.len()),
            };
            if !regions
                .last()
                .is_some_and(|r| r.old.end == o && r.new.end == n)
            {
                regions.push(Region {
                    old: o..o,
                    new: n..n,
                    deleted: Vec::new(),
                    inserted: Vec::new(),
                });
            }
            let r = regions.last_mut().expect("今足したか、前からある");
            match op {
                Op::Delete(s) => r.deleted.push(s),
                Op::Insert(s) => r.inserted.push(s),
                Op::Retain(_) => {}
            }
            o += dl;
            n += il;
            r.old.end = o;
            r.new.end = n;
        }
        let chars = regions.iter().map(|_| None).collect();
        Self {
            old,
            new,
            cs,
            regions,
            chars,
        }
    }

    /// 変わった範囲の中か、境目にあるか。
    fn touches(&self, p: usize) -> bool {
        let k = self.regions.partition_point(|r| r.old.end < p);
        self.regions.get(k).is_some_and(|r| r.old.start <= p)
    }

    /// 前の本文の `at` にある空白でない文字の、新しい本文での範囲 (`before` は前の端、`after` は後ろの端)。
    fn char_at(&mut self, at: usize) -> Option<Bytes<usize>> {
        let k = self.regions.partition_point(|r| r.old.end <= at);
        let Some(r) = self.regions.get(k).filter(|r| r.old.start <= at) else {
            let len = self.old.char_at(at)?.len_utf8();
            let s = self.cs.map_pos(at, Assoc::After);
            return Some(s..s + len);
        };
        let c = self.chars[k]
            .get_or_insert_with(|| Chars::new(r))
            .as_ref()?;
        let i = c
            .old
            .binary_search_by_key(&(at - r.old.start), |x| x.start)
            .ok()?;
        let (s, e) = (r.new.start, r.new.end);
        Some(match c.target(i) {
            Ok(j) => s + c.new[j].start..s + c.new[j].end,
            Err(a) if a.is_empty() => {
                // 何も入らずに消えた。隣の文字の間に置く
                let p = c.new.get(a.start).map_or(e, |x| s + x.start);
                p..p
            }
            Err(a) => s + c.new[a.start].start..s + c.new[a.end - 1].end,
        })
    }

    /// `p` の右で最初の、空白でない文字の位置と、そこまでに改行があるか。
    fn right(&self, p: usize) -> (Option<usize>, bool) {
        let mut at = p;
        let mut eol = false;
        for c in self
            .old
            .chunks(p..self.old.len_bytes())
            .flat_map(str::chars)
        {
            if !c.is_whitespace() {
                return (Some(at), eol);
            }
            eol |= c == '\n' || c == '\r';
            at += c.len_utf8();
        }
        (None, eol)
    }

    /// `p` の左で最初の、空白でない文字の位置と、そこまでの改行の数。
    fn left(&self, p: usize) -> (Option<usize>, usize) {
        let mut at = p;
        let mut eols = 0;
        while let Some(c) = self.old.char_before(at) {
            at -= c.len_utf8();
            if !c.is_whitespace() {
                return (Some(at), eols);
            }
            eols += usize::from(c == '\n');
        }
        (None, eols)
    }

    /// カーソルの行き先。対応が取れなければ `None`。
    fn cursor(&mut self, p: usize) -> Option<usize> {
        let word = |c: Option<char>| {
            c.is_some_and(|c| {
                !matches!(
                    word_class(c),
                    WordClass::Punct | WordClass::Space | WordClass::Eol
                )
            })
        };
        if word(self.old.char_at(p)) {
            return Some(self.char_at(p)?.start);
        }
        let before = self.old.char_before(p);
        if word(before) {
            let at = p - before.map_or(0, char::len_utf8);
            return Some(self.char_at(at)?.end);
        }
        let (next, eol) = self.right(p);
        let line_start = p == 0 || before == Some('\n');
        if let Some(n) = next.filter(|_| !eol) {
            let to = self.char_at(n)?.start;
            if line_start && n > p {
                // 字下げの前にあったら、新しい行でも字下げの前に置く
                let start = self.new.line_start(self.new.line_of(to));
                let indent = self.new.slice_to_string(start..to);
                if indent.chars().all(char::is_whitespace) {
                    return Some(start);
                }
            }
            return Some(to);
        }
        let (prev, eols) = self.left(p);
        let from = match prev {
            Some(l) => self.char_at(l)?.end,
            None => 0,
        };
        if eols == 0 {
            return Some(from);
        }
        // 空の行にあった。前の文字から同じ数だけ下の、空の行に置く
        let first = self.new.line_of(from);
        let mut line = first;
        while line < first + eols && line + 1 < self.new.len_lines() {
            let next = line + 1;
            let s = self
                .new
                .slice_to_string(self.new.line_start(next)..self.new.line_end(next));
            if !s.chars().all(char::is_whitespace) {
                break;
            }
            line = next;
        }
        if line == first {
            return Some(from);
        }
        let column = p - self.old.line_start(self.old.line_of(p));
        Some((self.new.line_start(line) + column).min(self.new.line_end(line)))
    }

    /// 範囲の行き先。対応が取れなければ `None`。
    fn range(&mut self, r: &Range) -> Option<Range> {
        if r.is_empty() {
            return self
                .touches(r.head)
                .then(|| self.cursor(r.head))?
                .map(Range::point);
        }
        if !self.touches(r.start()) && !self.touches(r.end()) {
            return None;
        }
        let first = self.right(r.start()).0.filter(|&a| a < r.end())?;
        let last = self.left(r.end()).0.filter(|&a| a >= first)?;
        // 選択の端の空白は、端が変わった所にあるときだけ外す
        let start = if self.touches(r.start()) {
            self.char_at(first)?.start
        } else {
            self.cs.map_pos(r.start(), Assoc::After)
        };
        let end = if self.touches(r.end()) {
            self.char_at(last)?.end
        } else {
            self.cs.map_pos(r.end(), Assoc::Before)
        };
        let end = end.max(start);
        Some(if r.anchor < r.head {
            Range::new(start, end)
        } else {
            Range::new(end, start)
        })
    }
}

/// 選択を `cs` の後の本文へ運ぶ。対応が取れない範囲は、変更セットの位置の写しを使う。
pub(crate) fn carry(old: &Text, sel: &Selection, cs: &ChangeSet) -> Selection {
    let mut c = Carrier::new(old, cs);
    let mut m = cs.mapper();
    let ranges = sel
        .ranges()
        .iter()
        .map(|r| {
            let plain = r.map_with(&mut m);
            c.range(r).unwrap_or(plain)
        })
        .collect();
    Selection::new(ranges, sel.primary_index())
}

/// カーソル1つを運ぶ。対応が取れなければ `None`。
pub(crate) fn carry_cursor(old: &Text, pos: usize, cs: &ChangeSet) -> Option<usize> {
    let mut c = Carrier::new(old, cs);
    if c.touches(pos) {
        c.cursor(pos)
    } else {
        Some(cs.map_pos(pos, Assoc::After))
    }
}

impl Core {
    /// 外から来た書き直し (整形、読み直し) を当てる。文書を出しているどのビューのカーソルも、同じ文字の所に残す。
    pub(crate) fn apply_carried(&mut self, cs: ChangeSet, env: &Env<'_>) {
        let text = self.main().text.clone();
        let main = self.main_id();
        let sel = carry(&text, &self.main_selection(), &cs);
        let current = self.active_view();
        let others: Vec<_> = self
            .views
            .iter()
            .filter(|(id, v)| v.doc == main && **id != current)
            .map(|(id, v)| (*id, carry(&text, &v.selection, &cs)))
            .collect();
        self.main_mut().history.seal();
        self.apply_change(cs, sel, GroupKind::Other, env);
        self.main_mut().history.seal();
        let len = self.main().text.len_bytes();
        for (id, s) in others {
            if let Some(v) = self.views.get_mut(&id) {
                v.selection = s.clamp(len);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use evo_text::{Edit, Origin};

    use super::*;

    /// `|` をカーソルとして、全体を置き換えた後の本文に `|` を付けて返す。
    fn moved(before: &str, after: &str) -> String {
        let p = before.find('|').expect("カーソル");
        let old = before.replacen('|', "", 1);
        let text = Text::from_str(&old);
        let cs = ChangeSet::from_edits(&text, Origin::Lsp, [Edit::new(0..old.len(), after)]);
        let sel = carry(&text, &Selection::point(p), &cs);
        let mut out = after.to_owned();
        out.insert(sel.primary().head, '|');
        out
    }

    #[test]
    fn the_cursor_stays_at_the_same_word() {
        assert_eq!(
            moved(
                "call(first, second, |third);\n",
                "call(\n    first,\n    second,\n    third,\n);\n"
            ),
            "call(\n    first,\n    second,\n    |third,\n);\n"
        );
        assert_eq!(
            moved("f(\n  aaa,\n  b|bb\n)\n", "f(aaa, bbb)\n"),
            "f(aaa, b|bb)\n"
        );
        assert_eq!(
            moved(
                "if(a){foo( b );|bar( c )}\n",
                "if (a) {\n  foo(b);\n  bar(c);\n}\n"
            ),
            "if (a) {\n  foo(b);\n  |bar(c);\n}\n"
        );
        // 語の終わりは、語の終わりのまま
        assert_eq!(moved("a+foo|(b)", "a + foo (b)"), "a + foo| (b)");
        // 日本語
        assert_eq!(moved("x=\"日本|語\";", "x = '日本語';"), "x = '日本|語';");
        // 行の終わりと字下げの前
        assert_eq!(moved("a;|\nb;\n", "  a;\n  b;\n"), "  a;|\n  b;\n");
        assert_eq!(moved("{\n|  a;\n}\n", "{\n    a;\n}\n"), "{\n|    a;\n}\n");
        // 空の行
        assert_eq!(moved("a;\n\n|\n\nb ;\n", "a;\n\nb;\n"), "a;\n|\nb;\n");
        assert_eq!(moved("a ;\n|", "a;\n"), "a;\n|");
    }

    #[test]
    fn a_rewritten_range_uses_the_plain_mapping() {
        assert_eq!(moved("abc def |ghi", "12345"), "|12345");
        assert_eq!(moved("   |   ", " "), "| ");
    }

    #[test]
    fn a_selection_keeps_its_characters() {
        let text = Text::from_str("f(a,bbb,c);");
        let new = "f(\n  a,\n  bbb,\n  c\n);";
        let cs = ChangeSet::from_edits(&text, Origin::Lsp, [Edit::new(0..text.len_bytes(), new)]);
        for (a, h) in [(4, 9), (9, 4)] {
            let r = carry(&text, &Selection::single(Range::new(a, h)), &cs).primary();
            assert_eq!(&new[r.as_std()], "bbb,\n  c");
            assert_eq!(a < h, r.anchor < r.head);
        }
    }

    /// 空白と改行だけが変わったなら、どの位置のカーソルも、隣にあった文字の隣に残る。
    #[test]
    fn every_position_stays_next_to_its_character() {
        let old = "fn  main( ){let x=1;\n\n\n  foo (x , 日本) ;}\n// 終わり  \n";
        let new = "fn main() {\n    let x = 1;\n\n    foo(x, 日本);\n}\n// 終わり\n";
        // `{` の後の改行などで空白以外は変わらない
        let solid = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        assert_eq!(solid(old), solid(new));
        let text = Text::from_str(old);
        let cs = ChangeSet::from_edits(&text, Origin::Lsp, [Edit::new(0..old.len(), new)]);
        let mut last = 0;
        for (p, _) in old.char_indices().chain([(old.len(), ' ')]) {
            let q = carry(&text, &Selection::point(p), &cs).primary().head;
            assert!(new.is_char_boundary(q));
            let (a, b) = (
                solid(&old[..p]).chars().count(),
                solid(&new[..q]).chars().count(),
            );
            assert_eq!(a, b, "{p}");
            // 順番は入れ替わらない
            assert!(q >= last || solid(&new[q..last]).is_empty(), "{p}");
            last = q;
        }
    }

    #[test]
    fn many_cursors_and_small_edits() {
        let text = Text::from_str("a(b);\nc(d);\n");
        let cs = ChangeSet::from_edits(
            &text,
            Origin::Lsp,
            [Edit::new(1..1, " "), Edit::new(7..7, " ")],
        );
        let sel = Selection::new(vec![Range::point(1), Range::point(3), Range::point(7)], 2);
        let heads: Vec<_> = carry(&text, &sel, &cs)
            .ranges()
            .iter()
            .map(|r| r.head)
            .collect();
        assert_eq!(heads, [1, 4, 8]);
    }
}

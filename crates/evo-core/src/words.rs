//! 文書の中の単語を補完の候補にする (04 §11.3.2。ADR-0097)。言語サーバーがない文書で使う。

use std::collections::HashMap;

use evo_text::Text;

use crate::core::{Core, snap};
use crate::jobs::{CompletionItem, DocId};
use crate::sanitize::sanitize;

/// 今の文書から集める範囲 (カーソルの前と後ろのそれぞれ) と、ほかの文書を合わせた大きさ。
const WINDOW: usize = 256 << 10;
/// 候補にする単語の長さ (文字の数)。
const MIN_CHARS: usize = 3;
const MAX_CHARS: usize = 100;
/// 候補の数の上限。超えたら、続けて打ったときに集め直す。
const MAX_WORDS: usize = 1_000;

/// 候補の単語に使う文字か。続けて書くので切れ目の分からない、かな、漢字、ハングルと、全角の
/// 英数字は除く。
pub(crate) fn is_part(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    let wide = matches!(c,
        '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{a4cf}' | '\u{a960}'..='\u{a97f}'
        | '\u{ac00}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}'
        | '\u{1aff0}'..='\u{1b16f}' | '\u{20000}'..='\u{3ffff}');
    c.is_alphanumeric() && !wide
}

/// `pos` の前の名前 (文字、数字、`_`) の頭。言語サーバーの補完で使う。行の頭からの写しを作らない。
pub fn name_start(text: &Text, pos: usize) -> usize {
    let mut p = pos.min(text.len_bytes());
    while let Some(c) = text
        .char_before(p)
        .filter(|c| c.is_alphanumeric() || *c == '_')
    {
        p -= c.len_utf8();
    }
    p
}

/// `pos` の前の、候補の単語の頭。
pub(crate) fn start_of(text: &Text, pos: usize) -> usize {
    let mut p = pos;
    while let Some(c) = text.char_before(p).filter(|c| is_part(*c)) {
        p -= c.len_utf8();
        if pos - p > MAX_CHARS * 4 {
            break;
        }
    }
    p
}

/// 文字列の中の単語 (位置と単語)。
fn runs(s: &str) -> impl Iterator<Item = (usize, &str)> {
    s.split(|c| !is_part(c))
        .filter(|w| !w.is_empty())
        // 切り出した所は `s` の中なので、番地の差が位置になる
        .map(|w| (w.as_ptr() as usize - s.as_ptr() as usize, w))
}

/// 候補にする単語か。`first` は打った頭の文字。
fn wanted(w: &str, first: Option<char>) -> bool {
    let same = |a: char, b: char| {
        if a.is_ascii() && b.is_ascii() {
            a.eq_ignore_ascii_case(&b)
        } else {
            a.to_lowercase().eq(b.to_lowercase())
        }
    };
    let head = w.chars().next().expect("空でない");
    w.len() >= MIN_CHARS
        && first.is_none_or(|f| same(f, head))
        && !head.is_numeric()
        && (MIN_CHARS..=MAX_CHARS).contains(&w.chars().count())
}

/// `start..pos` を打っている途中の、近い順の単語。
fn near(text: &Text, start: usize, pos: usize, first: Option<char>) -> Vec<String> {
    let from = snap(text, start.saturating_sub(WINDOW));
    let before = text.slice_to_string(from..start);
    let to = snap(text, pos.saturating_add(WINDOW)).max(pos);
    let after = text.slice_to_string(pos..to);
    let mut best: HashMap<&str, usize> = HashMap::new();
    let before_words = runs(&before)
        // 切った所の単語は途中かもしれない
        .filter(|(at, _)| *at > 0 || from == 0)
        .map(|(at, w)| (w, before.len() - at));
    let after_words = runs(&after)
        // 打っている途中の単語の残り
        .filter(|(at, w)| *at > 0 && (at + w.len() < after.len() || to == text.len_bytes()))
        .map(|(at, w)| (w, at));
    for (w, distance) in before_words.chain(after_words) {
        if wanted(w, first) {
            let d = best.entry(w).or_insert(distance);
            *d = distance.min(*d);
        }
    }
    let mut list: Vec<(usize, &str)> = best.into_iter().map(|(w, d)| (d, w)).collect();
    list.sort_unstable();
    // 上限を超えた分は使わない (超えたかどうかが分かるだけ残す)
    list.truncate(MAX_WORDS + 1);
    list.into_iter().map(|(_, w)| w.to_owned()).collect()
}

impl Core {
    /// `start..pos` を打っている途中の候補と、上限を超えて省いたか。
    pub(crate) fn word_items(
        &self,
        doc: DocId,
        start: usize,
        pos: usize,
    ) -> (Vec<CompletionItem>, bool) {
        let d = &self.docs[&doc];
        let typed = d.text.slice_to_string(start..pos);
        let first = typed.chars().next();
        let item = |w: String, detail: Option<String>| CompletionItem {
            label: w.clone(),
            detail,
            filter: w.clone(),
            range: start..pos,
            insert: w,
            ..Default::default()
        };
        let own = near(&d.text, start, pos, first);
        let mut seen: std::collections::HashSet<String> = own.iter().cloned().collect();
        seen.insert(typed);
        let mut out: Vec<CompletionItem> = own.into_iter().map(|w| item(w, None)).collect();
        // 開いている同じ言語の文書
        let mut left = WINDOW;
        let mut others: Vec<_> = self
            .docs
            .values()
            .filter(|o| o.id != doc && o.is_normal() && d.language.is_some())
            .filter(|o| o.language.map(|l| l.id) == d.language.map(|l| l.id))
            .collect();
        others.sort_by_key(|o| std::cmp::Reverse(o.id));
        for o in others {
            if left == 0 || out.len() > MAX_WORDS {
                break;
            }
            let name = o.path.as_ref().and_then(|p| p.file_name());
            let name = name.map(|n| sanitize(&n.to_string_lossy()));
            let end = snap(&o.text, left);
            left -= end.min(left);
            let part = o.text.slice_to_string(0..end);
            for (at, w) in runs(&part) {
                let whole = at + w.len() < part.len() || end == o.text.len_bytes();
                if whole && wanted(w, first) && seen.insert(w.to_owned()) {
                    out.push(item(w.to_owned(), name.clone()));
                }
            }
        }
        let capped = out.len() > MAX_WORDS;
        out.truncate(MAX_WORDS);
        (out, capped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_split_from_japanese() {
        let s = "変数foo_barの値 été １２ab x9 9lives";
        let got: Vec<&str> = runs(s).map(|(_, w)| w).collect();
        assert_eq!(got, ["foo_bar", "été", "ab", "x9", "9lives"]);
        for (at, w) in runs(s) {
            assert_eq!(&s[at..at + w.len()], w);
        }
        let t = Text::from_str("変数foo");
        assert_eq!(start_of(&t, t.len_bytes()), "変数".len());
    }

    #[test]
    fn nearer_words_come_first() {
        let t = Text::from_str("fourth 4fun fox fo far first\nfo|obar\nfifth Four fourth");
        let pos = "fourth 4fun fox fo far first\nfo".len();
        assert_eq!(
            near(&t, pos - 2, pos, Some('f')),
            ["fifth", "first", "far", "Four", "fourth", "fox"]
        );
        assert_eq!(near(&t, pos - 2, pos, Some('z')), [] as [&str; 0]);
    }

    #[test]
    fn words_cut_by_the_window_are_dropped() {
        let line = "abcdefgh ".repeat(WINDOW / 9 + 10);
        let t = Text::from_str(&format!("{line}\n{line}"));
        let pos = line.len() + 1;
        assert_eq!(near(&t, pos, pos, None), ["abcdefgh"]);
    }
}

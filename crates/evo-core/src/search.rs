//! 検索と置換 (04 §7、ADR-0013、ADR-0046、ADR-0048)。
//!
//! 本文をコピーせずに regex-cursor で探す。コアの中 (次と前の一致) と、検索のジョブ
//! (一致の数、すべて置換) の両方から使う、I/O のない関数だけを置く。

use std::ops::Range;

use evo_text::{ChangeSet, ChangeSetBuilder, Eol, Origin, Text};
use regex_cursor::Input;
use regex_cursor::engines::meta::{Cache, Regex};
use regex_cursor::regex_automata::meta as raw;
use regex_cursor::regex_automata::util::captures::Captures;
use regex_cursor::regex_automata::util::syntax;

/// 一致の数の上限 (確定、ADR-0048)。設定にはしない。
pub const MATCH_CAP: usize = 100_000;

/// 検索の条件。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchQuery {
    /// 検索する文字列
    pub pattern: String,
    /// 大文字と小文字を区別するか
    pub case_sensitive: bool,
    /// 単語単位か
    pub whole_word: bool,
    /// 正規表現か
    pub regex: bool,
    /// 全角と半角、ひらがなとカタカナを区別しない (FR-203)
    pub width_insensitive: bool,
}

/// 組み立てた検索。
#[derive(Debug, Clone)]
pub struct Searcher {
    re: Regex,
    quick: Option<RawFilter>,
    /// 濁点を分けて書いた文字を1文字として見る (全角と半角を区別しない、正規表現でない検索)
    joins: bool,
}

/// ファイルを文字に直す前に、バイトのまま「語がない」と言い切るための絞り込み (04 §7.2、ADR-0104)。
#[derive(Debug, Clone)]
enum RawFilter {
    /// ASCII だけの語。どの文字コードでも ASCII の文字は同じバイトなので、この並びがなければ語はない
    Ascii {
        re: raw::Regex,
        /// 大文字と小文字を区別しない `k` か `s` があり、`K` (U+212A) と `ſ` (U+017F) にも合うか
        kelvin: bool,
    },
    /// ASCII でない文字を含む語。ASCII だけのファイルにはない
    NotAscii,
}

/// 大文字と小文字を区別しないときに、ASCII の文字と同じとみなす、ASCII でない文字。
const FOLDS_TO_ASCII: [char; 2] = ['\u{212A}', '\u{17F}'];

impl RawFilter {
    fn new(q: &SearchQuery) -> Option<Self> {
        if q.regex || q.width_insensitive || q.pattern.contains(['\r', '\n']) {
            return None;
        }
        if !q.pattern.is_ascii() {
            let only_wide = q
                .pattern
                .chars()
                .any(|c| !c.is_ascii() && (q.case_sensitive || !FOLDS_TO_ASCII.contains(&c)));
            return only_wide.then_some(Self::NotAscii);
        }
        let syn = syntax::Config::new()
            .unicode(false)
            .utf8(false)
            .case_insensitive(!q.case_sensitive);
        let re = raw::Regex::builder()
            .syntax(syn)
            .build(&regex_syntax_escape(&q.pattern))
            .ok()?;
        let kelvin = !q.case_sensitive && q.pattern.contains(['k', 'K', 's', 'S']);
        Some(Self::Ascii { re, kelvin })
    }

    fn may_match(&self, bytes: &[u8]) -> bool {
        // NUL は UTF-16 かテキストでないもの、ESC は ISO-2022-JP のしるし。バイトのままでは決められない
        let unclear = || bytes.iter().any(|&b| b == 0 || b == 0x1B);
        match self {
            Self::NotAscii => !bytes.is_ascii() || unclear(),
            Self::Ascii { re, kelvin } => {
                if re.is_match(bytes) || unclear() {
                    return true;
                }
                *kelvin
                    && !bytes.is_ascii()
                    && std::str::from_utf8(bytes).map_or(true, |s| s.contains(FOLDS_TO_ASCII))
            }
        }
    }
}

/// 検索を組み立てられなかった理由 (利用者に見せる文)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError(pub String);

impl SearchQuery {
    /// 組み立てる。`cache_bytes` は正規表現エンジンのキャッシュの上限 (ADR-0039)。
    pub fn compile(&self, cache_bytes: usize) -> Result<Searcher, PatternError> {
        if self.pattern.is_empty() {
            return Err(PatternError(String::new()));
        }
        let body = if self.regex {
            let p = expand_newlines(&self.pattern);
            if self.width_insensitive {
                widen_regex(&p, self.case_sensitive)
            } else {
                p
            }
        } else if self.width_insensitive {
            literal_widened(&self.pattern, self.case_sensitive)
        } else {
            literal_pattern(&self.pattern)
        };
        let body = if self.whole_word {
            format!(r"\b(?:{body})\b")
        } else {
            body
        };
        let syn = syntax::Config::new()
            .multi_line(true)
            .crlf(true)
            .case_insensitive(!self.case_sensitive);
        let config = Regex::config()
            .hybrid_cache_capacity(cache_bytes.max(64 * 1024))
            .nfa_size_limit(Some(16 << 20));
        let re = Regex::builder()
            .syntax(syn)
            .configure(config)
            .build(&body)
            .map_err(|e| PatternError(sanitize_error(&e.to_string())))?;
        Ok(Searcher {
            re,
            quick: RawFilter::new(self),
            joins: self.width_insensitive && !self.regex,
        })
    }
}

/// 正規表現でない検索の文字列を、正規表現の形に直す。改行は文書のどの改行にも合わせる。
fn literal_pattern(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str(NEWLINE);
            }
            '\n' => out.push_str(NEWLINE),
            _ => {
                let mut buf = [0u8; 4];
                out.push_str(&regex_syntax_escape(c.encode_utf8(&mut buf)));
            }
        }
    }
    out
}

const NEWLINE: &str = r"(?:\r\n|\r|\n)";

/// 同じとみなす書き方の組を、正規表現の選択にする。
/// `case` なら大文字と小文字は区別したままにする。
fn alternation(c: char, case: bool) -> Option<String> {
    let vs = crate::fold::variants(crate::fold::fold(&c.to_string()).chars().next()?)?;
    let alts: Vec<String> = vs
        .iter()
        .filter(|v| {
            !case
                || !c.is_alphabetic()
                || v.chars()
                    .next()
                    .is_some_and(|x| x.is_uppercase() == c.is_uppercase())
        })
        .map(|v| regex_syntax_escape(v))
        .collect();
    Some(format!("(?:{})", alts.join("|")))
}

/// 大文字か小文字のある文字か。
fn cased(c: char) -> bool {
    c.is_uppercase() || c.is_lowercase()
}

/// 全角と半角などを区別しない文字列の検索 (FR-203。04 §7)。本文の写しを作らず、
/// パターンの各文字を、同じとみなす書き方の選択に広げて本文をそのまま探す。
fn literal_widened(s: &str, case: bool) -> String {
    let mut out = String::new();
    let src: Vec<char> = s.chars().collect();
    // 半角カタカナと濁点の組は1文字として広げる
    let (folded, map) = crate::fold::fold_with_map(s);
    for (k, f) in folded.iter().enumerate() {
        let i = map[k];
        let c = src[i];
        match c {
            '\r' => {
                if src.get(i + 1) == Some(&'\n') {
                    continue;
                }
                out.push_str(NEWLINE);
            }
            '\n' => out.push_str(NEWLINE),
            // 大文字と小文字を区別するなら、英字だけは元の文字で見る
            _ => match alternation(if case && cased(c) { c } else { *f }, case) {
                Some(a) => out.push_str(&a),
                None => {
                    let mut buf = [0u8; 4];
                    out.push_str(&regex_syntax_escape(c.encode_utf8(&mut buf)));
                }
            },
        }
    }
    out
}

/// 正規表現の、文字クラスと `{}` と `(?` の外にある ASCII でない文字だけを広げる。
/// ASCII の文字は構文と区別できないので広げない (05 §3.3 の注)。
fn widen_regex(p: &str, case: bool) -> String {
    let mut out = String::with_capacity(p.len());
    let mut chars = p.chars().peekable();
    let (mut in_class, mut in_brace) = (0usize, false);
    let mut prev = ' ';
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                if let Some(d) = chars.next() {
                    out.push(d);
                }
                prev = 'x';
                continue;
            }
            '[' => in_class += 1,
            ']' if in_class > 0 => in_class -= 1,
            '{' if in_class == 0 => in_brace = true,
            '}' if in_brace => in_brace = false,
            _ => {}
        }
        if in_class == 0
            && !in_brace
            && !c.is_ascii()
            && prev != '?'
            && let joined = chars.peek().and_then(|&n| crate::fold::joined(c, n))
            && let Some(a) = alternation(joined.unwrap_or(c), case)
        {
            out.push_str(&a);
            if joined.is_some() {
                chars.next();
            }
        } else {
            out.push(c);
        }
        prev = c;
    }
    out
}

fn regex_syntax_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// パターンの `\n` を、文書のどの改行 (CR、LF、CRLF) にも合う形に直す (ADR-0046)。
/// 文字クラスの中では CR と LF の両方にする。
fn expand_newlines(p: &str) -> String {
    let mut out = String::with_capacity(p.len());
    let mut chars = p.chars();
    let mut in_class = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => {
                    if in_class > 0 {
                        out.push_str(r"\r\n");
                    } else {
                        out.push_str(NEWLINE);
                    }
                }
                Some(d) => {
                    out.push('\\');
                    out.push(d);
                }
                None => out.push('\\'),
            },
            '[' => {
                in_class += 1;
                out.push(c);
            }
            ']' if in_class > 0 => {
                in_class -= 1;
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

fn sanitize_error(s: &str) -> String {
    // 端末に出すので、制御文字を空白に置き換えて1行にする (ADR-0031)
    let one: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    one.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 一致を探した結果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Matches {
    /// 一致の範囲 (並び順)
    pub ranges: Vec<Range<usize>>,
    /// 上限で数えるのをやめたか
    pub capped: bool,
}

/// 途中でやめられるカーソル。一致のない大きな本文では、正規表現の1回の検索が終わりまで続くので、
/// 塊を移るたびに確かめる。
struct StopCursor<'a> {
    inner: regex_cursor::RopeyCursor<'a>,
    stop: &'a dyn Fn() -> bool,
}

impl regex_cursor::Cursor for StopCursor<'_> {
    fn chunk(&self) -> &[u8] {
        self.inner.chunk()
    }

    fn advance(&mut self) -> bool {
        !(self.stop)() && self.inner.advance()
    }

    fn backtrack(&mut self) -> bool {
        self.inner.backtrack()
    }

    fn total_bytes(&self) -> Option<usize> {
        self.inner.total_bytes()
    }

    fn offset(&self) -> usize {
        self.inner.offset()
    }
}

/// 続けて探すための窓口 (キャッシュを使い回す)。
pub(crate) struct Finder<'a> {
    searcher: &'a Searcher,
    cache: Cache,
}

impl Finder<'_> {
    /// 範囲の中の最初の一致。空の一致も返す。
    pub(crate) fn next(&mut self, text: &Text, range: Range<usize>) -> Option<Range<usize>> {
        let mut input = self.searcher.input(text, range);
        let m = self.searcher.re.search_with(&mut self.cache, &mut input)?;
        Some(m.start()..m.end())
    }
}

impl Searcher {
    /// ファイルのバイトのまま絞り込めるか。`false` なら [`Self::may_match`] はいつも `true`。
    pub fn can_filter(&self) -> bool {
        self.quick.is_some()
    }

    /// 文字に直す前のファイルの全体 `bytes` に、一致があるかもしれないか。`false` なら、
    /// どの文字コードで読んでも一致はない。
    pub fn may_match(&self, bytes: &[u8]) -> bool {
        self.quick.as_ref().is_none_or(|q| q.may_match(bytes))
    }

    pub(crate) fn finder(&self) -> Finder<'_> {
        Finder {
            searcher: self,
            cache: self.re.create_cache(),
        }
    }

    fn input<'a>(
        &self,
        text: &'a Text,
        range: Range<usize>,
    ) -> Input<regex_cursor::RopeyCursor<'a>> {
        // 木をたどって範囲の頭の塊へ直接移る。`Input::new(rope)` は頭の塊から始まり、
        // `set_range` が1つずつ進むので、後ろの一致ほど遅くなる (04 §7、ADR-0092)
        let cursor = regex_cursor::RopeyCursor::at(text.as_rope().slice(..), range.start);
        let mut input = Input::new(cursor);
        input.set_range(range);
        input
    }

    /// `from` から後ろで最初の一致 (空の一致は飛ばす)。
    pub fn find_from(&self, text: &Text, from: usize) -> Option<Range<usize>> {
        let mut cache = self.re.create_cache();
        self.find_in(text, &mut cache, from, text.len_bytes())
    }

    fn find_in(
        &self,
        text: &Text,
        cache: &mut Cache,
        from: usize,
        end: usize,
    ) -> Option<Range<usize>> {
        self.find_in_until(text, cache, from, end, &|| false)
    }

    /// `find_in` の、途中でやめられる形。`stop` が真になったら、そこで本文が終わったものとして
    /// 返すので、呼ぶ側はもう一度 `stop` を見て結果を捨てる。
    fn find_in_until(
        &self,
        text: &Text,
        cache: &mut Cache,
        mut from: usize,
        end: usize,
        stop: &dyn Fn() -> bool,
    ) -> Option<Range<usize>> {
        while from <= end {
            let cursor = StopCursor {
                inner: regex_cursor::RopeyCursor::at(text.as_rope().slice(..), from),
                stop,
            };
            let mut input = Input::new(cursor);
            input.set_range(from..end);
            let m = self.re.search_with(cache, &mut input)?;
            if m.start() < m.end() {
                if self.joins && splits_kana(text, m.end()) {
                    // 「カ」は「ｶﾞ」の前半分に当てない (置き換えると濁点だけが残る)
                    from = m.start() + text.char_at(m.start()).map_or(1, char::len_utf8);
                    continue;
                }
                return Some(m.start()..m.end());
            }
            // 空の一致は飛ばして続ける
            from = evo_text::next_grapheme_boundary(text, m.end().max(from));
            if from >= end && m.end() >= end {
                return None;
            }
        }
        None
    }

    /// 次の一致。末尾まで見つからなければ先頭から続ける。`(範囲, 折り返したか)`。
    pub fn find_next(&self, text: &Text, from: usize) -> Option<(Range<usize>, bool)> {
        if let Some(r) = self.find_from(text, from) {
            return Some((r, false));
        }
        let mut cache = self.re.create_cache();
        self.find_in(text, &mut cache, 0, text.len_bytes())
            .filter(|r| r.start < from || from == 0)
            .map(|r| (r, from != 0))
    }

    /// 前の一致 (終わりが `before` 以下で、始まりが最も後ろのもの)。先頭まで見つからなければ末尾から。
    pub fn find_prev(&self, text: &Text, before: usize) -> Option<(Range<usize>, bool)> {
        if let Some(r) = self.last_before(text, before) {
            return Some((r, false));
        }
        self.last_before(text, text.len_bytes())
            .filter(|r| r.start >= before)
            .map(|r| (r, true))
    }

    /// 範囲の中での次の一致 (v0.6.9)。範囲の終わりまで見つからなければ、範囲の頭から続ける。
    pub fn find_next_in(
        &self,
        text: &Text,
        range: Range<usize>,
        from: usize,
    ) -> Option<(Range<usize>, bool)> {
        let from = from.min(text.len_bytes());
        if range == (0..text.len_bytes()) {
            return self.find_next(text, from);
        }
        let from = from.clamp(range.start, range.end);
        let first = |at| self.find_all_in(text, at..range.end, 1).ranges.pop();
        first(from)
            .map(|r| (r, false))
            .or_else(|| first(range.start).map(|r| (r, true)))
    }

    /// `from` から `span` バイトまでの中の最初の一致。文字の間で終わるときは手前まで見る。
    /// 見えない先まで続くかもしれない一致 (終わりが端にかかるもの) は返さない。
    pub(crate) fn find_near(
        &self,
        text: &Text,
        range: Range<usize>,
        from: usize,
        span: usize,
    ) -> Option<Range<usize>> {
        let from = from.clamp(range.start, range.end);
        let end = crate::core::snap(text, from.saturating_add(span).min(range.end));
        let r = self.find_all_in(text, from..end, 1).ranges.pop()?;
        (r.end < end || end == range.end).then_some(r)
    }

    /// 範囲の中での前の一致 (v0.6.9)。範囲の頭まで見つからなければ、範囲の終わりから続ける。
    pub fn find_prev_in(
        &self,
        text: &Text,
        range: Range<usize>,
        before: usize,
    ) -> Option<(Range<usize>, bool)> {
        if range == (0..text.len_bytes()) {
            return self.find_prev(text, before);
        }
        let mut all = self.find_all_in(text, range, MATCH_CAP).ranges;
        let n = all.partition_point(|r| r.start < before);
        if n > 0 {
            return Some((all.swap_remove(n - 1), false));
        }
        all.pop().map(|r| (r, true))
    }

    fn last_before(&self, text: &Text, before: usize) -> Option<Range<usize>> {
        // 後ろから窓を広げながら探す (行の境目から始める)
        let mut cache = self.re.create_cache();
        let mut window = 64 * 1024;
        loop {
            let start_guess = before.saturating_sub(window);
            let start = text.line_start(text.line_of(start_guess));
            let mut pos = start;
            let mut last = None;
            while let Some(r) = self.find_in(text, &mut cache, pos, text.len_bytes()) {
                if r.start >= before {
                    break;
                }
                // 前の一致は、カーソルより前で始まるもの
                pos = r.end;
                last = Some(r);
            }
            if last.is_some() || start == 0 {
                return last;
            }
            window *= 4;
        }
    }

    /// 本文の全体で一致を探す (上限 `cap` まで)。
    pub fn find_all(&self, text: &Text, cap: usize) -> Matches {
        self.find_all_in(text, 0..text.len_bytes(), cap)
    }

    /// 範囲の中で一致を探す。
    pub fn find_all_in(&self, text: &Text, range: Range<usize>, cap: usize) -> Matches {
        self.find_all_until(text, range, cap, &|| false)
            .expect("やめない")
    }

    /// `find_all_in` の、途中でやめられる形。`stop` が真を返したら `None`。
    pub fn find_all_until(
        &self,
        text: &Text,
        range: Range<usize>,
        cap: usize,
        stop: &dyn Fn() -> bool,
    ) -> Option<Matches> {
        let mut cache = self.re.create_cache();
        let mut out = Matches::default();
        let mut pos = range.start;
        while let Some(r) = self.find_in_until(text, &mut cache, pos, range.end, stop) {
            if stop() {
                return None;
            }
            if out.ranges.len() >= cap {
                out.capped = true;
                break;
            }
            pos = r.end;
            out.ranges.push(r);
        }
        // 一致のない所を探している間にやめた
        (!stop()).then_some(out)
    }

    /// 1つの一致の置換後の文字列 (`$1`、`${name}`、`$$`。改行は文書の改行に合わせる)。
    pub fn expand(&self, text: &Text, m: Range<usize>, template: &str, eol: Eol) -> String {
        let mut caps = self.re.create_captures();
        let mut cache = self.re.create_cache();
        // 一致の終わりまでに限る。範囲を区切って探した一致より、先へ伸ばさない
        let mut input = self.input(text, m);
        input.set_anchored(regex_cursor::regex_automata::Anchored::Yes);
        self.re
            .search_captures_with(&mut cache, &mut input, &mut caps);
        expand_template(text, &caps, template, eol)
    }

    /// すべて置換の変更セットを作る。一致が上限を超えたら `Err(上限)` を返し、何も置換しない (ADR-0048)。
    pub fn replace_all(
        &self,
        text: &Text,
        template: &str,
        eol: Eol,
        cap: usize,
    ) -> Result<(ChangeSet, usize), usize> {
        self.replace_all_in(text, 0..text.len_bytes(), template, eol, cap)
    }

    /// 範囲の中だけのすべて置換 (v0.6.9。04 §7)。
    pub fn replace_all_in(
        &self,
        text: &Text,
        range: Range<usize>,
        template: &str,
        eol: Eol,
        cap: usize,
    ) -> Result<(ChangeSet, usize), usize> {
        self.replace_all_until(text, range, template, eol, cap, &|| false)
            .expect("やめない")
    }

    /// `replace_all_in` の、途中でやめられる形。`stop` が真を返したら `None`。
    pub fn replace_all_until(
        &self,
        text: &Text,
        range: Range<usize>,
        template: &str,
        eol: Eol,
        cap: usize,
        stop: &dyn Fn() -> bool,
    ) -> Option<Result<(ChangeSet, usize), usize>> {
        let matches = self.find_all_until(text, range, cap, stop)?;
        if matches.capped {
            return Some(Err(cap));
        }
        let cs = self.replace_ranges(text, &matches.ranges, template, eol, stop)?;
        Some(Ok((cs, matches.ranges.len())))
    }

    /// 選んだ行 (0 から、並び順) の一致だけを置換する変更セット (プロジェクト全体の置換。ADR-0065)。
    /// 選んだ行のどれかに一致がなければ、検索の後に変わったとみなして `None` を返す。
    pub fn replace_on_lines(
        &self,
        text: &Text,
        template: &str,
        eol: Eol,
        lines: &[usize],
        cap: usize,
    ) -> Option<(ChangeSet, usize)> {
        let mut matches = self.find_all(text, cap);
        if matches.capped {
            return None;
        }
        let mut seen = vec![false; lines.len()];
        matches.ranges.retain(|m| {
            let at = lines.binary_search(&text.line_of(m.start));
            if let Ok(i) = at {
                seen[i] = true;
            }
            at.is_ok()
        });
        if seen.iter().any(|s| !s) {
            return None;
        }
        let cs = self.replace_ranges(text, &matches.ranges, template, eol, &|| false)?;
        Some((cs, matches.ranges.len()))
    }

    /// 一致した範囲 (並び順) を置き換える変更セット。`stop` が真を返したら `None`。
    fn replace_ranges(
        &self,
        text: &Text,
        ranges: &[Range<usize>],
        template: &str,
        eol: Eol,
        stop: &dyn Fn() -> bool,
    ) -> Option<ChangeSet> {
        let mut b = ChangeSetBuilder::new(Origin::User);
        let mut pos = 0;
        let mut caps = self.re.create_captures();
        let mut cache = self.re.create_cache();
        for m in ranges {
            if stop() {
                return None;
            }
            let mut input = self.input(text, m.clone());
            input.set_anchored(regex_cursor::regex_automata::Anchored::Yes);
            self.re
                .search_captures_with(&mut cache, &mut input, &mut caps);
            let rep = expand_template(text, &caps, template, eol);
            b.retain(m.start - pos);
            b.delete(text.slice_to_string(m.clone()));
            b.insert(rep);
            pos = m.end;
        }
        b.retain(text.len_bytes() - pos);
        Some(b.finish())
    }
}

/// `at` が、分けて書いた濁点か半濁点のすぐ前か。
fn splits_kana(text: &Text, at: usize) -> bool {
    text.char_at(at)
        .zip(text.char_before(at))
        .is_some_and(|(mark, c)| crate::fold::joined(c, mark).is_some())
}

fn expand_template(text: &Text, caps: &Captures, template: &str, eol: Eol) -> String {
    let group = |i: Option<usize>, name: Option<&str>| -> String {
        let span = match (i, name) {
            (Some(i), _) => caps.get_group(i),
            (None, Some(n)) => caps.get_group_by_name(n),
            _ => None,
        };
        span.map(|s| text.slice_to_string(s.start..s.end))
            .unwrap_or_default()
    };
    let mut out = String::new();
    let mut chars = template.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some((_, '$')) => {
                chars.next();
                out.push('$');
            }
            Some((start, '{')) => {
                chars.next();
                let rest = &template[start + 1..];
                if let Some(end) = rest.find('}') {
                    let name = &rest[..end];
                    for _ in 0..=name.chars().count() {
                        chars.next();
                    }
                    if let Ok(i) = name.parse::<usize>() {
                        out.push_str(&group(Some(i), None));
                    } else {
                        out.push_str(&group(None, Some(name)));
                    }
                } else {
                    out.push_str("${");
                }
            }
            Some((_, d)) if d.is_ascii_digit() => {
                let mut n = 0usize;
                while let Some((_, d)) = chars.peek().copied() {
                    if let Some(v) = d.to_digit(10) {
                        n = n.saturating_mul(10).saturating_add(v as usize);
                        chars.next();
                    } else {
                        break;
                    }
                }
                out.push_str(&group(Some(n), None));
            }
            _ => out.push('$'),
        }
    }
    eol.normalize(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(p: &str, regex: bool) -> Searcher {
        SearchQuery {
            pattern: p.into(),
            case_sensitive: false,
            whole_word: false,
            regex,
            width_insensitive: false,
        }
        .compile(1 << 20)
        .unwrap()
    }

    #[test]
    fn line_anchors_any_eol() {
        let t = Text::from_str("ab\r\ncd\ref\ngh");
        let s = q("^.+$", true);
        let m = s.find_all(&t, 100);
        let got: Vec<String> = m
            .ranges
            .iter()
            .map(|r| t.slice_to_string(r.clone()))
            .collect();
        assert_eq!(got, ["ab", "cd", "ef", "gh"]);
    }

    #[test]
    fn newline_matches_any_eol() {
        let t = Text::from_str("a\r\nb a\nb a\rb");
        assert_eq!(q(r"a\nb", true).find_all(&t, 100).ranges.len(), 3);
        assert_eq!(q("a\nb", false).find_all(&t, 100).ranges.len(), 3);
        assert_eq!(q(r"a[\n]+b", true).find_all(&t, 100).ranges.len(), 3);
    }

    #[test]
    fn raw_filter_leaves_out_only_what_cannot_match() {
        let f = |p: &str, case: bool| {
            SearchQuery {
                pattern: p.into(),
                case_sensitive: case,
                ..Default::default()
            }
            .compile(1 << 20)
            .unwrap()
        };
        let s = f("Foo.b", false);
        assert!(s.can_filter());
        assert!(s.may_match(b"xfOO.B") && !s.may_match(b"fooxb") && !s.may_match("あ".as_bytes()));
        assert!(!f("Foo.b", true).may_match(b"xfOO.B"));
        // NUL と ESC があれば決めない
        assert!(s.may_match(b"f\0o\0") && s.may_match(b"\x1b$B"));
        // k と s は、ASCII でない文字にも合う。UTF-8 でなければ決めない
        let s = f("task", false);
        assert!(s.may_match("ta\u{17F}k".as_bytes()) && s.may_match(b"\x82\xa0"));
        assert!(!s.may_match("あ".as_bytes()) && !s.may_match(b"tas"));
        // ASCII でない文字を含む語は、ASCII だけのファイルを外す
        let s = f("日本 a", false);
        assert!(!s.may_match(b"a a a") && s.may_match("あ".as_bytes()));
        assert!(!f("\u{212A}", false).can_filter() && f("\u{212A}", true).can_filter());
        for q in [q("a.b", true), q("a\nb", false)] {
            assert!(!q.can_filter() && q.may_match(b""));
        }
    }

    #[test]
    fn literal_and_case() {
        let t = Text::from_str("Foo foo f.o");
        assert_eq!(q("f.o", false).find_all(&t, 100).ranges, vec![8..11]);
        assert_eq!(q("foo", false).find_all(&t, 100).ranges.len(), 2);
        let cs = SearchQuery {
            pattern: "foo".into(),
            case_sensitive: true,
            ..Default::default()
        }
        .compile(1 << 20)
        .unwrap();
        assert_eq!(cs.find_all(&t, 100).ranges, vec![4..7]);
    }

    #[test]
    fn whole_word() {
        let t = Text::from_str("cat concat cat_x cat");
        let s = SearchQuery {
            pattern: "cat".into(),
            whole_word: true,
            ..Default::default()
        }
        .compile(1 << 20)
        .unwrap();
        assert_eq!(s.find_all(&t, 100).ranges, vec![0..3, 17..20]);
    }

    #[test]
    fn next_prev_wrap() {
        let t = Text::from_str("x a x a x");
        let s = q("x", false);
        assert_eq!(s.find_next(&t, 1), Some((4..5, false)));
        assert_eq!(s.find_next(&t, 9), Some((0..1, true)));
        assert_eq!(s.find_prev(&t, 4), Some((0..1, false)));
        assert_eq!(s.find_prev(&t, 0), Some((8..9, true)));
    }

    #[test]
    fn cap() {
        let t = Text::from_str(&"a".repeat(50));
        let m = q("a", false).find_all(&t, 10);
        assert!(m.capped);
        assert_eq!(m.ranges.len(), 10);
        assert_eq!(
            q("a", false).replace_all(&t, "b", Eol::Lf, 10).err(),
            Some(10)
        );
    }

    /// 塊をいくつもまたぐ本文で、途中から探しても、文字列をそのまま探したのと同じ所が見つかる
    /// (塊へ直接移る探し方。ADR-0092)。
    #[test]
    fn matches_across_chunks_are_the_same_as_in_a_string() {
        let s: String = (0..20_000)
            .map(|i| match i % 7 {
                0 => "needle\r\n",
                1 => "needle\n",
                2 => "ね needle",
                3 => "日本語 ",
                _ => "abneedlex ",
            })
            .collect();
        let t = Text::from_str(&s);
        let want: Vec<_> = s
            .match_indices("needle")
            .map(|(i, m)| i..i + m.len())
            .collect();
        assert!(q("needle", false).find_all(&t, MATCH_CAP).ranges == want);
        // 行の頭は、探し始めた位置の前の文字で決まる
        let heads: Vec<_> = want
            .iter()
            .filter(|r| r.start == 0 || s[..r.start].ends_with('\n'))
            .cloned()
            .collect();
        assert!(heads.len() > 100);
        assert!(q("^needle", true).find_all(&t, MATCH_CAP).ranges == heads);
        let mid = want[want.len() / 2].start;
        let half = q("needle", false).find_all_in(&t, mid..s.len(), MATCH_CAP);
        assert!(half.ranges == want[want.len() / 2..]);
    }

    #[test]
    fn stops_when_asked() {
        let t = Text::from_str(&"a ".repeat(100));
        let n = std::cell::Cell::new(0);
        let stop = || {
            n.set(n.get() + 1);
            n.get() > 10
        };
        let s = q("a", false);
        assert_eq!(s.find_all_until(&t, 0..t.len_bytes(), 1000, &stop), None);
        assert_eq!(n.get(), 11);
        n.set(0);
        let r = s.replace_all_until(&t, 0..t.len_bytes(), "b", Eol::Lf, 1000, &stop);
        assert!(r.is_none());
    }

    #[test]
    fn replace_all_with_groups() {
        let t = Text::from_str("k1=v1\r\nk2=v2\r\n");
        let s = q(r"(?<k>\w+)=(\w+)", true);
        let (cs, n) = s.replace_all(&t, "$2=${k} $$\n", Eol::CrLf, 100).unwrap();
        assert_eq!(n, 2);
        let mut t2 = t.clone();
        cs.apply(&mut t2);
        assert_eq!(t2.to_string_lossless(), "v1=k1 $\r\n\r\nv2=k2 $\r\n\r\n");
        // 1回の変更セットなので、逆変換で戻る
        cs.invert().apply(&mut t2);
        assert_eq!(t2.to_string_lossless(), t.to_string_lossless());
    }

    #[test]
    fn bad_pattern() {
        let e = SearchQuery {
            pattern: "(".into(),
            regex: true,
            ..Default::default()
        }
        .compile(1 << 20);
        assert!(e.is_err());
    }

    #[test]
    fn width_and_kana_insensitive() {
        let t = Text::from_str("ＡＢＣ abc ｶﾞｷﾞ がぎ ガギ　x");
        let q = |p: &str, regex: bool, case: bool| {
            SearchQuery {
                pattern: p.into(),
                case_sensitive: case,
                regex,
                width_insensitive: true,
                ..Default::default()
            }
            .compile(1 << 20)
            .unwrap()
            .find_all(&t, 100)
            .ranges
            .len()
        };
        assert_eq!(q("abc", false, false), 2);
        assert_eq!(q("ABC", false, true), 1);
        assert_eq!(q("がぎ", false, false), 3);
        assert_eq!(q("ｶﾞｷﾞ", false, false), 3);
        assert_eq!(q("ぎ x", false, false), 1);
        // 正規表現では ASCII でない文字だけを広げる
        assert_eq!(q("ガ.", true, false), 3);
        assert_eq!(q("[が]", true, false), 1);
        assert_eq!(q("ガ{1}", true, false), 3);
        // 半角の濁点の組は1文字として見る (v0.6.23)
        assert_eq!(q("ｶﾞｷﾞ", false, true), 3);
        assert_eq!(q("ｶﾞ.", true, false), 3);
        assert_eq!((q("カ", false, false), q("カ", false, true)), (0, 0));
    }

    /// `$1` は、範囲を区切って探した一致より先へ伸びない (v0.6.23)。
    #[test]
    fn groups_stay_inside_the_range() {
        let t = Text::from_str("foobar");
        let s = q(r"(\w+)", true);
        let (cs, n) = s
            .replace_all_in(&t, 0..3, "[$1]", Eol::Lf, 100)
            .expect("上限を超えない");
        let mut u = t.clone();
        cs.apply(&mut u);
        assert_eq!((u.to_string_lossless().as_str(), n), ("[foo]bar", 1));
        assert_eq!(s.expand(&t, 0..3, "[$1]", Eol::Lf), "[foo]");
    }
}

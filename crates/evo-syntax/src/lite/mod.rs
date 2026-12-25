//! 簡易の色付け (04 §9.5、ADR-0058)。
//!
//! 2MB を超え 10MB までの文書に、行ごとの状態を持つ軽い字句解析で色を付ける。
//! 構文の木を作らないので、メモリは行の始まりの状態の目印 (1000 行ごと) だけで済む。
//! 字句の決まりは logos で書く。言語は7つの仲間に分ける。
//! - `json`: JSON
//! - `clike`: C、C++、C#、JavaScript、TypeScript、TSX、Rust、CSS、Go、Java
//! - `hash`: Python、YAML、TOML、Bash、PowerShell
//! - `markup`: XML、HTML、Markdown
//! - `php`: PHP
//! - `script`: SQL、Visual Basic、バッチ (大きさによらず、いつもここで色を付ける。04 §9.6)
//! - `config`: INI、Properties、Dockerfile、Makefile (同上)

mod clike;
mod config;
mod hash;
mod json;
mod markup;
mod php;
mod script;

use std::ops::Range;
use std::sync::{Arc, OnceLock};

use evo_core::jobs::SyntaxSpan;
use evo_text::{ChangeSet, Text};

use crate::grammar::STYLE_NAMES;

/// 目印を置く間隔 (行)。
pub(crate) const CHECKPOINT_LINES: usize = 1000;

/// 色を付けない長い行の大きさ (ADR-0033 の 1行 10万バイト)。
pub(crate) const LONG_LINE_BYTES: usize = 100_000;

/// 装飾の名前の番号 ([`STYLE_NAMES`] の並び)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Attribute,
    Comment,
    CommentDoc,
    Constant,
    ConstantBuiltin,
    Function,
    FunctionMacro,
    Keyword,
    Label,
    Heading,
    Link,
    Number,
    Property,
    String,
    Escape,
    Tag,
    Type,
    TypeBuiltin,
    Parameter,
}

impl Style {
    fn name(self) -> &'static str {
        match self {
            Self::Attribute => "attribute",
            Self::Comment => "comment",
            Self::CommentDoc => "comment.doc",
            Self::Constant => "constant",
            Self::ConstantBuiltin => "constant.builtin",
            Self::Function => "function",
            Self::FunctionMacro => "function.macro",
            Self::Keyword => "keyword",
            Self::Label => "label",
            Self::Heading => "markup.heading",
            Self::Link => "markup.link",
            Self::Number => "number",
            Self::Property => "property",
            Self::String => "string",
            Self::Escape => "string.escape",
            Self::Tag => "tag",
            Self::Type => "type",
            Self::TypeBuiltin => "type.builtin",
            Self::Parameter => "variable.parameter",
        }
    }

    /// 名前の共有の文字列 (毎回作らない)。
    fn arc(self) -> Arc<str> {
        static ARCS: OnceLock<Vec<Arc<str>>> = OnceLock::new();
        let arcs = ARCS.get_or_init(|| STYLE_NAMES.iter().map(|s| Arc::from(*s)).collect());
        let i = STYLE_NAMES
            .iter()
            .position(|s| *s == self.name())
            .expect("STYLE_NAMES にある");
        Arc::clone(&arcs[i])
    }
}

/// 行の始まりの状態 (コメントの中、文字列の中など)。
///
/// `mode` の意味は言語の仲間ごとに決める。0 は「何の中でもない」。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct State {
    pub mode: u8,
    /// 入れ子の深さ、引用符の数など
    pub n: u32,
    /// ヒアドキュメントの終わりの印など
    pub tag: Option<Arc<str>>,
}

impl State {
    pub(crate) fn new(mode: u8, n: u32) -> Self {
        Self { mode, n, tag: None }
    }
}

/// 1行の色 (行の中のバイト範囲) を足していく先。
#[derive(Debug, Default)]
pub(crate) struct Out {
    pub spans: Vec<(Range<usize>, Style)>,
}

impl Out {
    pub(crate) fn push(&mut self, r: Range<usize>, s: Style) {
        if r.start < r.end {
            self.spans.push((r, s));
        }
    }
}

/// 簡易の色付けの言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lang {
    Json,
    C(&'static clike::Spec),
    Hash(hash::Kind),
    Markup(markup::Kind),
    Php,
    Script(script::Kind),
    Config(config::Kind),
}

impl Lang {
    /// 言語の名前 (04 §9.1) から。
    pub(crate) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "json" => Self::Json,
            "python" => Self::Hash(hash::Kind::Python),
            "yaml" => Self::Hash(hash::Kind::Yaml),
            "toml" => Self::Hash(hash::Kind::Toml),
            "bash" => Self::Hash(hash::Kind::Bash),
            "powershell" => Self::Hash(hash::Kind::PowerShell),
            "xml" => Self::Markup(markup::Kind::Xml),
            "html" => Self::Markup(markup::Kind::Html),
            "markdown" => Self::Markup(markup::Kind::Markdown),
            "php" => Self::Php,
            "sql" => Self::Script(script::Kind::Sql),
            "vb" => Self::Script(script::Kind::Vb),
            "batch" => Self::Script(script::Kind::Batch),
            "ini" => Self::Config(config::Kind::Ini),
            "properties" => Self::Config(config::Kind::Properties),
            "dockerfile" => Self::Config(config::Kind::Dockerfile),
            "makefile" => Self::Config(config::Kind::Makefile),
            _ => Self::C(clike::spec(id)?),
        })
    }

    /// 1行の色を求め、行の終わりの状態を返す。`line` は改行を含まない。
    pub(crate) fn line(self, line: &str, state: &State, out: &mut Out) -> State {
        match self {
            Self::Json => json::line(line, state, out),
            Self::C(spec) => clike::line(spec, line, state, out),
            Self::Hash(k) => hash::line(k, line, state, out),
            Self::Markup(k) => markup::line(k, line, state, out),
            Self::Php => php::line(line, state, out),
            Self::Script(k) => script::line(k, line, state, out),
            Self::Config(k) => config::line(k, line, state, out),
        }
    }
}

/// 簡易の色付けの文書。本文と、行の始まりの状態の目印を持つ。
#[derive(Debug)]
pub(crate) struct LiteDoc {
    pub language: &'static str,
    lang: Lang,
    pub text: Text,
    /// 確かめた目印 (行、その行の始まりの状態)。行の順。最初は必ず (0, 既定)
    marks: Vec<(usize, State)>,
    /// 編集の後ろにあって、まだ確かめていない目印 (今の版の行に直したもの、組の番号)。行の順。
    /// 同じ組の目印の間には編集がないので、組の最初で状態が合えば組の残りも正しい
    tail: Vec<(usize, State, u64)>,
    /// 次に使う組の番号
    next_group: u64,
    /// 前に色を求めた範囲の最初の行とその始まりの状態 (目印の間でも、入力のたびに
    /// 目印から読み直さないため)
    last: Option<(usize, State)>,
    /// 行を写す作業用の文字列
    buf: String,
}

impl LiteDoc {
    pub(crate) fn new(language: &'static str, text: Text) -> Option<Self> {
        Some(Self {
            language,
            lang: Lang::of(language)?,
            text,
            marks: vec![(0, State::default())],
            tail: Vec::new(),
            next_group: 0,
            last: None,
            buf: String::new(),
        })
    }

    /// 本文の変更を受ける。変わった行より後ろの目印は、確かめ直すまで `tail` に置く。
    pub(crate) fn edit(&mut self, text: Text, cs: &ChangeSet) {
        if cs.is_identity() {
            self.text = text;
            return;
        }
        if cs.len_before() != self.text.len_bytes() || cs.len_after() != text.len_bytes() {
            // 変更が今の本文に合わない (取りこぼし)。最初から読み直す
            self.reset(text);
            return;
        }
        let edits = cs.edits();
        let old = &self.text;
        let (Some(first), Some(last)) = (
            edits.iter().map(|e| e.range.start).min(),
            edits.iter().map(|e| e.range.end).max(),
        ) else {
            self.text = text;
            return;
        };
        let first_line = old.line_of(first);
        if self.last.as_ref().is_some_and(|(l, _)| *l > first_line) {
            self.last = None;
        }
        let last_line = old.line_of(last.min(old.len_bytes()));
        let old_lines = old.len_lines() as isize;
        let new_lines = text.len_lines() as isize;
        let delta = new_lines - old_lines;
        // 変わった行の始まりの状態は、それより前の行だけで決まるので残せる。
        // 確かめていない目印は、変わった行より前ならそのまま、後ろなら新しい組に分けて残す
        let shift = |l: usize| {
            let nl = l as isize + delta;
            (nl > first_line as isize && (nl as usize) < text.len_lines()).then_some(nl as usize)
        };
        let mut keep = Vec::new();
        let mut tail = Vec::new();
        let marks_group = self.next_group;
        self.next_group += 1;
        for (l, s) in std::mem::take(&mut self.marks) {
            if l <= first_line {
                keep.push((l, s));
            } else if l > last_line
                && let Some(nl) = shift(l)
            {
                tail.push((nl, s, marks_group));
            }
        }
        let mut prev: Option<(u64, u64)> = None;
        for (l, s, g) in std::mem::take(&mut self.tail) {
            if l < first_line {
                tail.push((l, s, g));
            } else if l > last_line
                && let Some(nl) = shift(l)
            {
                let ng = match prev {
                    Some((old, new)) if old == g => new,
                    _ => {
                        self.next_group += 1;
                        prev = Some((g, self.next_group - 1));
                        self.next_group - 1
                    }
                };
                tail.push((nl, s, ng));
            }
        }
        self.marks = keep;
        self.tail = tail;
        self.text = text;
    }

    /// 本文を丸ごと差し替える。
    pub(crate) fn reset(&mut self, text: Text) {
        self.text = text;
        self.marks = vec![(0, State::default())];
        self.tail.clear();
        self.last = None;
    }

    /// 次の1行を読む。長い行は色を付けずに状態だけ進める。改行を含めた長さも返す。
    fn lex_next(
        &mut self,
        rd: &mut LineReader<'_>,
        state: &State,
        out: &mut Out,
    ) -> (State, usize) {
        let len = rd.next_line(&mut self.buf);
        let s = self.lang.line(&self.buf, state, out);
        if self.buf.len() > LONG_LINE_BYTES {
            out.spans.clear();
        }
        (s, len)
    }

    /// `line` の始まりの状態。確かめた目印から読み進め、目印の間が開いていれば目印を足す。
    /// 確かめていない目印に着いて状態が同じなら、それより後ろもまとめて確かめたことにする。
    fn state_at(&mut self, line: usize) -> State {
        let mut scratch = Out::default();
        loop {
            let i = self.marks.partition_point(|(l, _)| *l <= line) - 1;
            let (mut ml, mut ms) = (self.marks[i].0, self.marks[i].1.clone());
            if let Some((ll, ls)) = &self.last
                && ml < *ll
                && *ll <= line
                && line - ml < CHECKPOINT_LINES
            {
                (ml, ms) = (*ll, ls.clone());
            }
            let mut s = ms;
            let text = self.text.clone();
            let mut rd = LineReader::new(&text, text.line_start(ml));
            if line - ml < CHECKPOINT_LINES {
                for _ in ml..line {
                    scratch.spans.clear();
                    s = self.lex_next(&mut rd, &s, &mut scratch).0;
                }
                return s;
            }
            // 次の目印まで読む
            let target = ml + CHECKPOINT_LINES;
            let mut l = ml;
            let mut merged = false;
            while l < target {
                scratch.spans.clear();
                s = self.lex_next(&mut rd, &s, &mut scratch).0;
                l += 1;
                while self.tail.first().is_some_and(|(tl, _, _)| *tl < l) {
                    self.tail.remove(0);
                }
                if self.tail.first().is_some_and(|(tl, _, _)| *tl == l) {
                    if self.tail[0].1 == s {
                        merged = true;
                        break;
                    }
                    self.tail.remove(0);
                }
            }
            let at = self.marks.partition_point(|(ml2, _)| *ml2 < l);
            if self.marks.get(at).is_none_or(|(ml2, _)| *ml2 != l) {
                self.marks.insert(at, (l, s));
            }
            if merged {
                // 同じ組の残りは前と同じ。ほかの組は確かめていないまま残す
                let g = self.tail[0].2;
                let n = self.tail.iter().take_while(|t| t.2 == g).count();
                let t: Vec<_> = self.tail.drain(..n).collect();
                self.marks.extend(
                    t.into_iter()
                        .filter(|t| t.0 > l)
                        .map(|(tl, ts, _)| (tl, ts)),
                );
            }
        }
    }

    /// 範囲の色を求める。
    pub(crate) fn highlight(&mut self, range: Range<usize>) -> Vec<SyntaxSpan> {
        let len = self.text.len_bytes();
        let range = range.start.min(len)..range.end.min(len);
        let mut spans = Vec::new();
        if range.is_empty() {
            return spans;
        }
        let first = self.text.line_of(range.start);
        let last = self
            .text
            .line_of(range.end.saturating_sub(1).max(range.start));
        let mut state = self.state_at(first);
        self.last = Some((first, state.clone()));
        let mut out = Out::default();
        let mut paint: Vec<Option<Style>> = Vec::new();
        let text = self.text.clone();
        let mut base = text.line_start(first);
        let mut rd = LineReader::new(&text, base);
        for _ in first..=last {
            out.spans.clear();
            let line_base = base;
            let (st, n) = self.lex_next(&mut rd, &state, &mut out);
            state = st;
            base += n;
            let base = line_base;
            if out.spans.is_empty() {
                continue;
            }
            // 後から足した範囲が勝つ (文字列の中のエスケープなど)
            let len = self.buf.len();
            paint.clear();
            paint.resize(len, None);
            for (r, st) in out.spans.drain(..) {
                let e = r.end.min(len);
                if r.start < e {
                    paint[r.start..e].fill(Some(st));
                }
            }
            let mut i = 0;
            while i < len {
                let st = paint[i];
                let mut j = i + 1;
                while j < len && paint[j] == st {
                    j += 1;
                }
                if let Some(st) = st {
                    let (s, e) = ((base + i).max(range.start), (base + j).min(range.end));
                    if s < e {
                        spans.push(SyntaxSpan {
                            range: s..e,
                            name: st.arc(),
                        });
                    }
                }
                i = j;
            }
        }
        spans
    }

    /// 持っている目印の数 (試験と測定用)。
    #[cfg(test)]
    pub(crate) fn marks(&self) -> &[(usize, State)] {
        &self.marks
    }
}

/// 本文を行の順に読む (行ごとに位置を引き直すより速い)。改行は `\n`、`\r\n`、`\r`。
struct LineReader<'a> {
    chunks: evo_text::Chunks<'a>,
    cur: &'a str,
}

impl<'a> LineReader<'a> {
    fn new(text: &'a Text, from: usize) -> Self {
        Self {
            chunks: text.chunks(from..text.len_bytes()),
            cur: "",
        }
    }

    /// 次の1行の中身を `buf` に入れ、改行を含めた長さを返す。
    fn next_line(&mut self, buf: &mut String) -> usize {
        buf.clear();
        let mut len = 0;
        loop {
            if self.cur.is_empty() {
                match self.chunks.next() {
                    Some(c) => self.cur = c,
                    None => return len,
                }
            }
            let Some(i) = self.cur.find(['\n', '\r']) else {
                buf.push_str(self.cur);
                len += self.cur.len();
                self.cur = "";
                continue;
            };
            buf.push_str(&self.cur[..i]);
            len += i + 1;
            let cr = self.cur.as_bytes()[i] == b'\r';
            self.cur = &self.cur[i + 1..];
            if cr {
                if self.cur.is_empty() {
                    // `\r\n` が塊の境目で分かれていることがある
                    self.cur = self.chunks.next().unwrap_or("");
                }
                if let Some(rest) = self.cur.strip_prefix('\n') {
                    self.cur = rest;
                    len += 1;
                }
            }
            return len;
        }
    }
}

/// 識別子の文字か (ASCII の英数字と `_`、ASCII でない文字)。
pub(crate) fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// 行 `s` の `at` から始まる引用の中身を読み、閉じの印 `close` の後ろの位置を返す。
/// 閉じなければ `None`。`esc` はエスケープの文字で、エスケープの範囲を `out` に足す。
/// `doubled` が真なら、閉じの印を2つ重ねたものはエスケープとみなす (`''` など)。
pub(crate) fn scan_quoted(
    s: &str,
    at: usize,
    close: &str,
    esc: Option<char>,
    doubled: bool,
    out: &mut Out,
) -> Option<usize> {
    let mut i = at;
    while i < s.len() {
        if s[i..].starts_with(close) {
            if doubled && s[i + close.len()..].starts_with(close) {
                out.push(i..i + 2 * close.len(), Style::Escape);
                i += 2 * close.len();
                continue;
            }
            return Some(i + close.len());
        }
        let c = s[i..].chars().next().expect("文字の境目");
        if Some(c) == esc {
            let next = s[i + c.len_utf8()..].chars().next();
            let w = c.len_utf8() + next.map_or(0, char::len_utf8);
            out.push(i..i + w, Style::Escape);
            i += w;
            continue;
        }
        i += c.len_utf8();
    }
    None
}

/// 次の文字 (空白を飛ばさない)。
pub(crate) fn peek(s: &str, at: usize) -> Option<char> {
    s.get(at..)?.chars().next()
}

/// 空白を飛ばした次の文字。
pub(crate) fn peek_past_space(s: &str, at: usize) -> Option<char> {
    s.get(at..)?.chars().find(|c| !c.is_whitespace())
}

#[cfg(test)]
mod tests;

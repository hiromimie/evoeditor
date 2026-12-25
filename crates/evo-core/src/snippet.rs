//! スニペットの読み方と、入れる文字列の作り方 (04 §2.7。ADR-0097)。画面の側は `snippets.rs`。

use std::ops::Range;

/// 利用者の定型文 (`snippets.toml`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// 打つ文字
    pub prefix: String,
    /// 説明の名前 (なければ空)
    pub name: String,
    /// 使える言語の ID (空なら、どの言語でも)
    pub languages: Vec<String>,
    /// 本文 (印の付いた文字列。改行は LF)
    pub body: String,
}

impl Snippet {
    /// 言語の文書で使えるか。
    pub fn fits(&self, language: Option<&str>) -> bool {
        self.languages.is_empty() || language.is_some_and(|l| self.languages.iter().any(|x| x == l))
    }
}

/// 入れ子の深さの上限。超えた所は、ただの文字として入れる。
const MAX_DEPTH: usize = 16;
/// 作るときに見る印と文字の並びの数の上限 (同じ番号の写しが重なって増え続けないように)。
const MAX_STEPS: usize = 10_000;
/// 作る文字列の大きさの目安 (バイト。選んでいた文字の分は別に足す)。小さな本文でも、長い既定を
/// 何度も写すと際限なく大きくなるので、超えたらそこでやめる。
const MAX_TEXT: usize = 1 << 20;

#[derive(Debug, Clone)]
enum Node {
    Text(String),
    /// 埋める所と、既定の中身
    Stop(u32, Vec<Node>),
    /// 名前の決まった値。既定がなければ、書いたとおりの文字
    Var(String, Result<Vec<Node>, String>),
}

struct Parser<'a> {
    s: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s[self.at..].chars().next()
    }

    fn eat(&mut self, c: char) -> bool {
        let ok = self.peek() == Some(c);
        if ok {
            self.at += c.len_utf8();
        }
        ok
    }

    fn take(&mut self, f: impl Fn(char) -> bool) -> &str {
        let from = self.at;
        while let Some(c) = self.peek().filter(|c| f(*c)) {
            self.at += c.len_utf8();
        }
        &self.s[from..self.at]
    }

    /// `inner` なら、`}` まで (`}` は読まない)。
    fn nodes(&mut self, inner: bool, depth: usize) -> Vec<Node> {
        let mut out = Vec::new();
        let mut text = String::new();
        while let Some(c) = self.peek() {
            if inner && c == '}' {
                break;
            }
            if c == '$' && depth < MAX_DEPTH {
                let from = self.at;
                if let Some(n) = self.mark(depth) {
                    if !text.is_empty() {
                        out.push(Node::Text(std::mem::take(&mut text)));
                    }
                    out.push(n);
                    continue;
                }
                self.at = from;
            }
            self.at += c.len_utf8();
            if c == '\\'
                && let Some(n) = self.peek().filter(|n| matches!(n, '$' | '}' | '\\'))
            {
                self.at += 1;
                text.push(n);
            } else {
                text.push(c);
            }
        }
        if !text.is_empty() {
            out.push(Node::Text(text));
        }
        out
    }

    /// `$` で始まる印。印でなければ `None` (読んだ位置は呼んだ側が戻す)。
    fn mark(&mut self, depth: usize) -> Option<Node> {
        let from = self.at;
        self.at += 1;
        let brace = self.eat('{');
        let digits = self.take(|c| c.is_ascii_digit()).to_owned();
        let name = if digits.is_empty() {
            self.take(|c| c.is_ascii_alphanumeric() || c == '_')
                .to_owned()
        } else {
            String::new()
        };
        let number = match digits.parse::<u32>() {
            Ok(n) => Some(n),
            Err(_) if name.is_empty() => return None,
            Err(_) => None,
        };
        if !brace {
            return Some(match number {
                Some(n) => Node::Stop(n, Vec::new()),
                None => Node::Var(name, Err(self.s[from..self.at].to_owned())),
            });
        }
        let body = if self.eat(':') {
            Some(self.nodes(true, depth + 1))
        } else if number.is_some() && self.eat('|') {
            Some(vec![Node::Text(self.first_choice()?)])
        } else {
            if self.peek() == Some('/') {
                self.skip_transform();
            }
            None
        };
        if !self.eat('}') {
            return None;
        }
        Some(match number {
            Some(n) => Node::Stop(n, body.unwrap_or_default()),
            None => Node::Var(name, body.ok_or_else(|| self.s[from..self.at].to_owned())),
        })
    }

    /// `a,b|` の先頭のもの。
    fn first_choice(&mut self) -> Option<String> {
        let mut out = String::new();
        let mut first = true;
        loop {
            let mut c = self.peek()?;
            self.at += c.len_utf8();
            match c {
                '|' => return Some(out),
                ',' => {
                    first = false;
                    continue;
                }
                '\\' => {
                    if let Some(n) = self
                        .peek()
                        .filter(|n| matches!(n, ',' | '|' | '$' | '}' | '\\'))
                    {
                        self.at += 1;
                        c = n;
                    }
                }
                _ => {}
            }
            if first {
                out.push(c);
            }
        }
    }

    /// 置き換えの規則 (`/…/…/…`) は使わないので、印の終わりの `}` まで飛ばす。
    fn skip_transform(&mut self) {
        let mut depth = 0usize;
        while let Some(c) = self.peek() {
            match c {
                '{' => depth += 1,
                '}' if depth == 0 => return,
                '}' => depth -= 1,
                '\\' => self.at += 1,
                _ => {}
            }
            match self.peek() {
                Some(c) => self.at += c.len_utf8(),
                None => return,
            }
        }
    }
}

/// 入れる場所のようす。
#[derive(Debug, Clone, Default)]
pub(crate) struct Place<'a> {
    pub eol: &'a str,
    /// 行の字下げ
    pub base: &'a str,
    /// 1段の字下げ
    pub unit: &'a str,
    /// 2行目からに字下げを付け、行の頭のタブを直す
    pub adjust: bool,
    pub file_name: &'a str,
    pub selected: &'a str,
}

/// 埋める所。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hole {
    pub number: u32,
    pub range: Range<usize>,
    /// 囲んでいる埋める所の番号 (並びの中の)
    pub parent: Option<usize>,
}

/// 入れる文字列と、埋める所 (文字列の中の順)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Expansion {
    pub text: String,
    pub holes: Vec<Hole>,
}

struct Builder<'a> {
    p: &'a Place<'a>,
    nodes: &'a [Node],
    out: Expansion,
    /// 行の頭にいる (空白だけを入れた)
    head: bool,
    /// 行の字下げをまだ入れていない (空の行に空白を残さないため、次の文字のときに入れる)
    owed: bool,
    /// 作っている途中の番号 (自分を含む既定で繰り返さない)
    active: Vec<u32>,
    steps: usize,
}

/// 番号の既定の中身 (最初に書いてあるもの)。
fn default_of(nodes: &[Node], number: u32) -> Option<&[Node]> {
    nodes.iter().find_map(|n| match n {
        Node::Stop(k, body) if *k == number && !body.is_empty() => Some(body.as_slice()),
        Node::Stop(_, body) | Node::Var(_, Ok(body)) => default_of(body, number),
        _ => None,
    })
}

impl<'a> Builder<'a> {
    fn pay(&mut self) {
        if std::mem::take(&mut self.owed) {
            self.out.text.push_str(self.p.base);
        }
    }

    fn text(&mut self, s: &str) {
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '\r' if it.peek() == Some(&'\n') => {}
                '\r' | '\n' => {
                    self.out.text.push_str(self.p.eol);
                    (self.head, self.owed) = (true, self.p.adjust);
                }
                '\t' if self.head && self.p.adjust => {
                    self.pay();
                    self.out.text.push_str(self.p.unit);
                }
                _ => {
                    self.pay();
                    self.head &= c == ' ' || c == '\t';
                    self.out.text.push(c);
                }
            }
        }
    }

    /// 選んでいた文字などの値。自分の字下げを持つので、印の前に足した分だけを2行目からに付ける。
    fn value(&mut self, s: &str) {
        self.pay();
        let line = match self.out.text.rfind('\n') {
            Some(i) => &self.out.text[i + 1..],
            None => "",
        };
        let lead = &line[..line.len() - line.trim_start().len()];
        let extra = lead.strip_prefix(self.p.base).unwrap_or(lead).to_owned();
        for (i, l) in s.lines().enumerate() {
            if i > 0 {
                self.out.text.push_str(self.p.eol);
                if !l.is_empty() && self.p.adjust {
                    self.out.text.push_str(&extra);
                }
            }
            self.out.text.push_str(l);
            self.head &= l.trim_start().is_empty();
        }
        if s.ends_with('\n') {
            self.out.text.push_str(self.p.eol);
            (self.head, self.owed) = (true, self.p.adjust);
        }
    }

    /// `copy` なら、同じ番号の既定の写し (中の印は、埋める所にしない)。
    fn nodes(&mut self, nodes: &'a [Node], parent: Option<usize>, copy: bool, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for n in nodes {
            self.steps += 1;
            if self.steps > MAX_STEPS || self.out.text.len() > MAX_TEXT + 4 * self.p.selected.len()
            {
                return;
            }
            match n {
                Node::Text(s) => self.text(s),
                Node::Stop(number, body) => {
                    if self.active.contains(number) {
                        continue;
                    }
                    let (body, mirror) = match body.is_empty() {
                        true => (default_of(self.nodes, *number).unwrap_or(&[]), true),
                        false => (body.as_slice(), false),
                    };
                    self.pay();
                    let start = self.out.text.len();
                    self.active.push(*number);
                    if copy {
                        self.nodes(body, None, true, depth + 1);
                        self.active.pop();
                        continue;
                    }
                    let i = self.out.holes.len();
                    self.out.holes.push(Hole {
                        number: *number,
                        range: start..start,
                        parent,
                    });
                    self.nodes(body, Some(i), mirror, depth + 1);
                    self.active.pop();
                    self.out.holes[i].range.end = self.out.text.len();
                }
                Node::Var(name, default) => {
                    let file = self.p.file_name;
                    let value = match name.as_str() {
                        "TM_FILENAME" => file,
                        "TM_FILENAME_BASE" => match file.rsplit_once('.') {
                            Some((base, _)) if !base.is_empty() => base,
                            _ => file,
                        },
                        "TM_SELECTED_TEXT" => self.p.selected,
                        _ => match default {
                            Ok(body) => {
                                self.nodes(body, parent, copy, depth + 1);
                                continue;
                            }
                            Err(raw) => {
                                self.text(raw);
                                continue;
                            }
                        },
                    };
                    match default {
                        Ok(body) if value.is_empty() => self.nodes(body, parent, copy, depth + 1),
                        _ => self.value(value),
                    }
                }
            }
        }
    }
}

/// 入れる文字列を作る。`marks` が偽なら、印のない普通の文字列。
pub(crate) fn expand(src: &str, marks: bool, p: &Place<'_>) -> Expansion {
    let nodes = if marks {
        Parser { s: src, at: 0 }.nodes(false, 0)
    } else {
        vec![Node::Text(src.to_owned())]
    };
    let mut b = Builder {
        p,
        nodes: &nodes,
        out: Expansion::default(),
        head: true,
        owed: false,
        active: Vec::new(),
        steps: 0,
    };
    b.nodes(&nodes, None, false, 0);
    b.pay();
    let mut out = b.out;
    if !out.holes.is_empty() && out.holes.iter().all(|h| h.number != 0) {
        // `$0` がなければ、終わりの場所は文字列の終わり
        let end = out.text.len();
        out.holes.push(Hole {
            number: 0,
            range: end..end,
            parent: None,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn place<'a>() -> Place<'a> {
        Place {
            eol: "\n",
            base: "",
            unit: "    ",
            adjust: true,
            file_name: "main.test.rs",
            selected: "",
        }
    }

    /// 埋める所を `[番号:中身]` で書いたもの。
    fn shown(src: &str, p: &Place<'_>) -> String {
        let e = expand(src, true, p);
        let mut marks: Vec<(usize, usize, usize, String)> = Vec::new();
        for (i, h) in e.holes.iter().enumerate() {
            marks.push((h.range.start, 1, i, format!("[{}:", h.number)));
            // 閉じる側は、内側から
            marks.push((
                h.range.end,
                if h.range.is_empty() { 1 } else { 0 },
                i,
                "]".into(),
            ));
        }
        marks.sort_by_key(|(at, k, i, _)| (*at, *k, if *k == 0 { usize::MAX - i } else { *i }));
        let mut out = String::new();
        let mut at = 0;
        for (pos, _, _, m) in marks {
            out.push_str(&e.text[at..pos]);
            out.push_str(&m);
            at = pos;
        }
        out + &e.text[at..]
    }

    #[test]
    fn marks_are_read() {
        let p = place();
        for (src, want) in [
            ("foo(${1:a}, ${2:b})$0", "foo([1:a], [2:b])[0:]"),
            ("vec![$1]", "vec![[1:]][0:]"),
            ("${1|one,two|};", "[1:one];[0:]"),
            (r"${1|a\,b\|c,d|}", "[1:a,b|c][0:]"),
            ("${1:x${2:y}z}", "[1:x[2:y]z][0:]"),
            // 同じ番号には、同じ既定の中身を入れる (後ろに書いてあっても)
            ("$1=${1:i};", "[1:i]=[1:i];[0:]"),
            ("${1:a${2:b}} $1", "[1:a[2:b]] [1:ab][0:]"),
            (r"a\$b \} \\ \n", r"a$b } \ \n"),
            ("cost $ and ${", "cost $ and ${"),
            ("${1:open", "${1:open"),
            ("${1/(.*)/${1:/upcase}/g} x", "[1:] x[0:]"),
            ("$TM_FILENAME ${TM_FILENAME_BASE}", "main.test.rs main.test"),
            ("${TM_SELECTED_TEXT:${1:none}}", "[1:none][0:]"),
            ("$HOME ${HOME} ${HOME:x}", "$HOME ${HOME} x"),
            ("plain", "plain"),
            // 自分を指す既定
            ("${1:a$1}", "[1:a][0:]"),
        ] {
            assert_eq!(shown(src, &p), want, "{src}");
        }
    }

    #[test]
    fn lines_follow_the_indent_of_the_place() {
        let p = Place {
            eol: "\r\n",
            base: "  ",
            selected: "one\n  two\n\nthree",
            ..place()
        };
        assert_eq!(
            shown("if $1 {\n\t$0\n\n\tx\ty\n}", &p),
            "if [1:] {\r\n      [0:]\r\n\r\n      x\ty\r\n  }"
        );
        // 選んでいた文字は、自分の字下げに、足した分だけを付ける
        assert_eq!(
            expand("{\n\t$TM_SELECTED_TEXT\n}", true, &p).text,
            "{\r\n      one\r\n      two\r\n\r\n    three\r\n  }"
        );
        // そのまま入れる候補は、改行だけを直す
        let raw = Place { adjust: false, ..p };
        assert_eq!(expand("a\n\tb", true, &raw).text, "a\r\n\tb");
        assert_eq!(expand("a$1\n", false, &raw).text, "a$1\r\n");
    }

    #[test]
    fn copies_of_copies_do_not_grow_without_end() {
        let mut src = String::new();
        for i in 1..=20 {
            src.push_str(&format!("${{{i}:{}}}", format!("${}", i + 1).repeat(20)));
        }
        src.push_str("${21:x}");
        assert!(expand(&src, true, &place()).text.len() <= MAX_STEPS);
    }

    /// 小さな本文から、とても大きな文字列を作らない。
    #[test]
    fn expansion_is_bounded_by_bytes() {
        // 30KB ほどの本文: 10KB の既定を、5,000 回写す
        let src = format!("${{1:{}}}{}", "A".repeat(10_000), "$1".repeat(5_000));
        assert!(src.len() < 32 << 10);
        let e = expand(&src, true, &place());
        assert!(e.text.len() <= 2 * MAX_TEXT, "{}", e.text.len());
    }

    proptest! {
        /// どんな文字列でも落ちず、埋める所は文字列の中にあり、囲む所からはみ出さない。
        #[test]
        fn any_source_is_safe(parts in prop::collection::vec(prop::sample::select(vec![
            "$", "{", "}", ":", "|", ",", "/", "\\", "1", "2", "0", "a", "あ", "\n", "\r\n", "\t",
            "${1:", "$1", "${2:$1", "${TM_SELECTED_TEXT:", "$TM_FILENAME", "${1|",
        ]), 0..40)) {
            let e = expand(&parts.concat(), true, &Place { selected: "x\ny", base: "\t", ..place() });
            for h in &e.holes {
                prop_assert!(h.range.start <= h.range.end && e.text.get(h.range.clone()).is_some());
                if let Some(p) = h.parent {
                    let p = &e.holes[p].range;
                    prop_assert!(p.start <= h.range.start && h.range.end <= p.end);
                }
            }
        }
    }
}

//! マークアップの簡易の色付け (04 §9.5): XML、HTML、Markdown。
//!
//! XML と HTML は、タグの中の字句を logos で読む。タグとコメントは複数行にわたってよい。
//! HTML の script と style の中には色を付けない。Markdown は行の形で見出し、リンク、
//! コードのブロックを見分ける (コードのブロックの中には色を付けない)。

use std::sync::Arc;

use logos::Logos;

use super::{Out, State, Style, peek};

/// 言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Xml,
    Html,
    Markdown,
}

/// 1行の色を求める。
pub(super) fn line(k: Kind, s: &str, state: &State, out: &mut Out) -> State {
    match k {
        Kind::Xml => sgml(false, s, state, out),
        Kind::Html => sgml(true, s, state, out),
        Kind::Markdown => markdown(s, state, out),
    }
}

/// 本文の中
const TEXT: u8 = 0;
/// コメントの中
const COMMENT: u8 = 1;
/// CDATA の中
const CDATA: u8 = 2;
/// タグの中 (属性を読んでいる)。`tag` は HTML の script と style の名前
const TAG: u8 = 3;
/// タグの中の `"…"` の中
const TAG_DQ: u8 = 4;
/// タグの中の `'…'` の中
const TAG_SQ: u8 = 5;
/// HTML の script と style の中 (`tag` は閉じのタグの名前)
const RAW: u8 = 6;
/// `<!DOCTYPE …>` や `<?xml …?>` の中
const DECL: u8 = 7;

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\f\r\n]+")]
enum TagTok {
    #[regex(r"[A-Za-z_:\x{80}-\x{10FFFF}][A-Za-z0-9_:.\-\x{80}-\x{10FFFF}]*")]
    Name,
    #[token("\"")]
    Dq,
    #[token("'")]
    Sq,
    #[token(">")]
    #[token("/>")]
    #[token("?>")]
    End,
    #[token("=")]
    Eq,
}

fn sgml(html: bool, s: &str, state: &State, out: &mut Out) -> State {
    let mut st = state.clone();
    let mut pos = 0;
    loop {
        if pos > s.len() {
            return st;
        }
        let next = match st.mode {
            COMMENT => close(s, pos, "-->", Style::Comment, &st, out),
            CDATA => close(s, pos, "]]>", Style::String, &st, out),
            DECL => close(s, pos, ">", Style::Keyword, &st, out),
            TAG_DQ | TAG_SQ => {
                let q = if st.mode == TAG_DQ { '"' } else { '\'' };
                match s[pos..].find(q) {
                    Some(i) => {
                        out.push(pos..pos + i + 1, Style::String);
                        let mut ns = st.clone();
                        ns.mode = TAG;
                        Ok((pos + i + 1, ns))
                    }
                    None => {
                        out.push(pos..s.len(), Style::String);
                        Err(st.clone())
                    }
                }
            }
            TAG => tag(html, s, pos, &st, out),
            RAW => {
                let name = st.tag.as_deref().unwrap_or("script");
                match find_close_tag(s, pos, name) {
                    Some(i) => Ok((i, State::default())),
                    None => Err(st.clone()),
                }
            }
            _ => text(html, s, pos, out),
        };
        match next {
            Ok((p, ns)) => {
                if p >= s.len() && ns.mode == TEXT {
                    return ns;
                }
                pos = p;
                st = ns;
                if pos >= s.len() {
                    return st;
                }
            }
            Err(ns) => return ns,
        }
    }
}

/// `close` で閉じるところまで色を付ける。
fn close(
    s: &str,
    pos: usize,
    close: &str,
    style: Style,
    st: &State,
    out: &mut Out,
) -> Result<(usize, State), State> {
    match s[pos..].find(close) {
        Some(i) => {
            let end = pos + i + close.len();
            out.push(pos..end, style);
            Ok((end, State::default()))
        }
        None => {
            out.push(pos..s.len(), style);
            Err(st.clone())
        }
    }
}

/// 本文の中を読む。`<` か `&` を探す。
fn text(html: bool, s: &str, pos: usize, out: &mut Out) -> Result<(usize, State), State> {
    let mut i = pos;
    while let Some(off) = s[i..].find(['<', '&']) {
        let at = i + off;
        if s[at..].starts_with('&') {
            // 文字の参照 (&amp;、&#123;)
            let end = s[at + 1..]
                .char_indices()
                .take(32)
                .find(|(_, c)| !(c.is_alphanumeric() || *c == '#'))
                .filter(|(_, c)| *c == ';')
                .map(|(j, _)| at + 1 + j + 1);
            match end {
                Some(e) => {
                    out.push(at..e, Style::Escape);
                    i = e;
                }
                None => i = at + 1,
            }
            continue;
        }
        let rest = &s[at..];
        if rest.starts_with("<!--") {
            out.push(at..at + 4, Style::Comment);
            return Ok((at + 4, State::new(COMMENT, 0)));
        }
        if rest.starts_with("<![CDATA[") {
            out.push(at..at + 9, Style::String);
            return Ok((at + 9, State::new(CDATA, 0)));
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            out.push(at..at + 2, Style::Keyword);
            let st = if rest.starts_with("<?") {
                // <?xml … ?> はタグとして属性を読む
                let e = name_end(s, at + 2);
                out.push(at + 2..e, Style::Keyword);
                return Ok((e, State::new(TAG, 0)));
            } else {
                State::new(DECL, 0)
            };
            return Ok((at + 2, st));
        }
        let closing = rest.starts_with("</");
        let nstart = at + if closing { 2 } else { 1 };
        let e = name_end(s, nstart);
        if e == nstart {
            i = at + 1;
            continue;
        }
        out.push(nstart..e, Style::Tag);
        let mut st = State::new(TAG, 0);
        if html && !closing {
            let name = s[nstart..e].to_ascii_lowercase();
            if name == "script" || name == "style" {
                st.tag = Some(Arc::from(name.as_str()));
            }
        }
        return Ok((e, st));
    }
    Ok((s.len(), State::default()))
}

/// タグの名前の終わり。
fn name_end(s: &str, mut e: usize) -> usize {
    while let Some(c) =
        peek(s, e).filter(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '.' | '-'))
    {
        e += c.len_utf8();
    }
    e
}

/// タグの中 (属性) を読む。
fn tag(
    html: bool,
    s: &str,
    pos: usize,
    st: &State,
    out: &mut Out,
) -> Result<(usize, State), State> {
    let mut lex = TagTok::lexer(&s[pos..]);
    // `=` の後ろ (引用符のない値)
    let mut value = false;
    while let Some(t) = lex.next() {
        let r = lex.span();
        let (a, b) = (pos + r.start, pos + r.end);
        let after_eq = std::mem::take(&mut value);
        match t {
            Ok(TagTok::Name) if after_eq => {
                let e = s[a..]
                    .find(|c: char| c.is_whitespace() || c == '>')
                    .map_or(s.len(), |i| a + i)
                    // 名前の字句が、ここで空白とみなす文字 (U+0085 など) を含むことがある
                    .max(b);
                out.push(a..e, Style::String);
                lex.bump(e - b);
            }
            Ok(TagTok::Eq) => value = true,
            Ok(TagTok::Name) => out.push(a..b, Style::Attribute),
            Ok(TagTok::Dq | TagTok::Sq) => {
                let q = if t == Ok(TagTok::Dq) { '"' } else { '\'' };
                match s[b..].find(q) {
                    Some(i) => {
                        out.push(a..b + i + 1, Style::String);
                        lex.bump(i + 1);
                    }
                    None => {
                        out.push(a..s.len(), Style::String);
                        let mut ns = st.clone();
                        ns.mode = if q == '"' { TAG_DQ } else { TAG_SQ };
                        return Err(ns);
                    }
                }
            }
            Ok(TagTok::End) => {
                let self_closing = s[a..b].starts_with('/');
                if html
                    && !self_closing
                    && let Some(name) = st.tag.clone()
                {
                    let mut ns = State::new(RAW, 0);
                    ns.tag = Some(name);
                    return Ok((b, ns));
                }
                return Ok((b, State::default()));
            }
            Err(()) => {}
        }
    }
    Err(st.clone())
}

/// `</name` (大文字と小文字を区別しない) の位置。
fn find_close_tag(s: &str, pos: usize, name: &str) -> Option<usize> {
    let mut i = pos;
    while let Some(off) = s[i..].find("</") {
        let at = i + off;
        let n = &s[at + 2..];
        if n.len() >= name.len()
            && n.is_char_boundary(name.len())
            && n[..name.len()].eq_ignore_ascii_case(name)
        {
            return Some(at);
        }
        i = at + 2;
    }
    None
}

// ---- Markdown ----

/// コードのブロックの中 (`tag` は閉じの印の文字、`n` はその数)
const FENCE: u8 = 1;
/// HTML のコメントの中
const MD_COMMENT: u8 = 2;

fn markdown(s: &str, state: &State, out: &mut Out) -> State {
    let indent = s.len() - s.trim_start_matches(' ').len();
    let t = &s[indent..];
    match state.mode {
        FENCE => {
            let ch = state.tag.as_deref().unwrap_or("`");
            let n = t.len() - t.trim_start_matches(ch).len();
            if indent < 4 && n >= state.n as usize && t[n..].trim().is_empty() {
                return State::default();
            }
            return state.clone();
        }
        MD_COMMENT => match s.find("-->") {
            Some(i) => {
                out.push(0..i + 3, Style::Comment);
                return State::default();
            }
            None => {
                out.push(0..s.len(), Style::Comment);
                return state.clone();
            }
        },
        _ => {}
    }
    if indent >= 4 {
        return State::default();
    }
    // コードのブロックの始まり
    for ch in ["`", "~"] {
        let n = t.len() - t.trim_start_matches(ch).len();
        if n >= 3 && !(ch == "`" && t[n..].contains('`')) {
            let mut st = State::new(FENCE, n as u32);
            st.tag = Some(Arc::from(ch));
            return st;
        }
    }
    // 見出し
    let hashes = t.len() - t.trim_start_matches('#').len();
    if (1..=6).contains(&hashes) && matches!(peek(t, hashes), None | Some(' ' | '\t')) {
        out.push(indent..s.len(), Style::Heading);
        return State::default();
    }
    if t.starts_with("<!--") {
        return match t.find("-->") {
            Some(i) => {
                out.push(indent..indent + i + 3, Style::Comment);
                State::default()
            }
            None => {
                out.push(indent..s.len(), Style::Comment);
                State::new(MD_COMMENT, 0)
            }
        };
    }
    // リンクの定義 [名前]: URL
    if t.starts_with('[')
        && let Some(i) = t.find("]:")
    {
        let u = indent + i + 2;
        let ustart = u + (s[u..].len() - s[u..].trim_start().len());
        let uend = s[ustart..]
            .find([' ', '\t'])
            .map_or(s.len(), |j| ustart + j);
        out.push(indent..indent + i + 1, Style::Label);
        out.push(ustart..uend, Style::Link);
        return State::default();
    }
    // 行の中のリンク [文字](URL) と <URL>
    let mut i = indent;
    while let Some(off) = s[i..].find("](") {
        let at = i + off;
        let end = s[at + 2..].find(')').map_or(s.len(), |j| at + 2 + j);
        out.push(at + 2..end, Style::Link);
        i = end.min(s.len());
        if i >= s.len() {
            break;
        }
    }
    let mut i = indent;
    while let Some(off) = s[i..].find('<') {
        let at = i + off;
        let rest = &s[at + 1..];
        if (rest.starts_with("http://") || rest.starts_with("https://"))
            && let Some(j) = rest.find('>')
        {
            out.push(at + 1..at + 1 + j, Style::Link);
            i = at + 1 + j;
        } else {
            i = at + 1;
        }
    }
    State::default()
}

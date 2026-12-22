//! `.editorconfig` の字下げの項目を読む (06 §6.5、ADR-0087)。ファイルを読むのは evo-app の仕事で、
//! ここは中身の解析と、節の名前の突き合わせだけを行う。

/// 1つのファイルの大きさの上限。
pub const MAX_BYTES: usize = 64 * 1024;
/// 上へたどる段の数の上限。
pub const MAX_DEPTH: usize = 64;
/// `{a,b}` を広げた後の形の数の上限。
const MAX_PATTERNS: usize = 256;
/// 1つの形の長さの上限 (文字)。
const MAX_PATTERN: usize = 1024;

/// 1つの文書に当てる字下げ。書いていない項目は `None`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndentRules {
    /// 空白で字下げする (`indent_style`)
    pub spaces: Option<bool>,
    /// 段の幅 (`indent_size`)
    pub size: Option<u32>,
    /// タブ文字の幅 (`tab_width`)
    pub tab_width: Option<u32>,
}

/// 項目の値。`Unset` は、遠いファイルや前の節で決めた値を取り消す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry<T> {
    Set(T),
    Unset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Size {
    Columns(u32),
    /// `tab_width` に合わせる
    Tab,
}

#[derive(Debug, Clone, Default)]
struct Section {
    patterns: Vec<Vec<Token>>,
    style: Option<Entry<bool>>,
    size: Option<Entry<Size>>,
    tab_width: Option<Entry<u32>>,
}

/// 1つの `.editorconfig`。
#[derive(Debug, Clone, Default)]
pub struct EditorConfig {
    /// `root = true` (これより上を見ない)
    pub root: bool,
    sections: Vec<Section>,
}

impl EditorConfig {
    /// 中身を読む。読めない行は飛ばす。
    pub fn parse(src: &str) -> Self {
        let mut out = Self::default();
        let mut current: Option<Section> = None;
        for line in src.trim_start_matches('\u{FEFF}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                out.sections.extend(current.take());
                current = Some(Section {
                    patterns: patterns(name),
                    ..Section::default()
                });
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().to_ascii_lowercase();
            let Some(section) = current.as_mut() else {
                if key == "root" {
                    out.root = value == "true";
                }
                continue;
            };
            match key.as_str() {
                "indent_style" => {
                    section.style = match value.as_str() {
                        "space" => Some(Entry::Set(true)),
                        "tab" => Some(Entry::Set(false)),
                        "unset" => Some(Entry::Unset),
                        _ => section.style,
                    }
                }
                "indent_size" => {
                    section.size = match value.as_str() {
                        "tab" => Some(Entry::Set(Size::Tab)),
                        "unset" => Some(Entry::Unset),
                        v => columns(v)
                            .map(|n| Entry::Set(Size::Columns(n)))
                            .or(section.size),
                    }
                }
                "tab_width" => {
                    section.tab_width = match value.as_str() {
                        "unset" => Some(Entry::Unset),
                        v => columns(v).map(Entry::Set).or(section.tab_width),
                    }
                }
                _ => {}
            }
        }
        out.sections.extend(current);
        out
    }
}

/// 幅の数。1〜16 の外は受けない (`editor.tab_width` と同じ)。
fn columns(s: &str) -> Option<u32> {
    s.parse().ok().filter(|n| (1..=16).contains(n))
}

/// 文書に当てる字下げを決める。`files` は、近いフォルダのものから順に、中身と、そのフォルダからの
/// 相対のパス (区切りは `/`)。
pub fn resolve(files: &[(EditorConfig, String)]) -> IndentRules {
    fn put<T: Copy>(to: &mut Option<T>, e: Option<Entry<T>>) {
        match e {
            Some(Entry::Set(v)) => *to = Some(v),
            Some(Entry::Unset) => *to = None,
            None => {}
        }
    }
    let mut spaces = None;
    let mut size = None;
    let mut tab_width = None;
    for (config, path) in files.iter().rev() {
        let path: Vec<char> = path.chars().collect();
        for s in &config.sections {
            if s.patterns.iter().any(|p| matches(p, &path)) {
                put(&mut spaces, s.style);
                put(&mut size, s.size);
                put(&mut tab_width, s.tab_width);
            }
        }
    }
    let columns = match size {
        Some(Size::Columns(n)) => Some(n),
        Some(Size::Tab) => tab_width,
        None => None,
    };
    IndentRules {
        spaces,
        size: columns,
        tab_width: tab_width.or(columns),
    }
}

// ---- 節の名前 ----

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Char(char),
    /// `?`
    Any,
    /// `*`
    Star,
    /// `**`
    StarStar,
    /// `**/` (フォルダがなくてもよい)
    Folders,
    /// `[...]` (否定か、文字の範囲)
    Class(bool, Vec<(char, char)>),
    /// `{1..9}`
    Range(i64, i64),
}

/// 節の名前を、突き合わせる形の列にする。
fn patterns(name: &str) -> Vec<Vec<Token>> {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() > MAX_PATTERN {
        return Vec::new();
    }
    let anywhere = !name.contains('/');
    let body = if chars.first() == Some(&'/') {
        &chars[1..]
    } else {
        &chars[..]
    };
    expand(body)
        .into_iter()
        .map(|mut p| {
            if anywhere {
                p.insert(0, Token::Folders);
            }
            p
        })
        .collect()
}

/// `{` に合う `}` の位置と、中の区切りの `,` の位置。
fn braces(s: &[char], open: usize) -> Option<(usize, Vec<usize>)> {
    let mut depth = 0usize;
    let mut commas = Vec::new();
    let mut i = open;
    while i < s.len() {
        match s[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((i, commas));
                }
            }
            ',' if depth == 1 => commas.push(i),
            _ => {}
        }
        i += 1;
    }
    None
}

/// `1..9` の形。
fn number_range(s: &[char]) -> Option<(i64, i64)> {
    let s: String = s.iter().collect();
    let (a, b) = s.split_once("..")?;
    let (a, b): (i64, i64) = (a.parse().ok()?, b.parse().ok()?);
    Some((a.min(b), a.max(b)))
}

/// `[...]` の中身。閉じていなければ `None`。返すのは、閉じた後の位置と形。
fn class(s: &[char], open: usize) -> Option<(usize, Token)> {
    let mut i = open + 1;
    let negated = matches!(s.get(i), Some('!' | '^'));
    if negated {
        i += 1;
    }
    let mut set = Vec::new();
    let first = i;
    loop {
        let mut c = *s.get(i)?;
        if c == ']' && i > first {
            return Some((i + 1, Token::Class(negated, set)));
        }
        if c == '/' {
            return None;
        }
        if c == '\\' {
            i += 1;
            c = *s.get(i)?;
        }
        if s.get(i + 1) == Some(&'-') && s.get(i + 2).is_some_and(|e| *e != ']') {
            set.push((c, s[i + 2]));
            i += 3;
        } else {
            set.push((c, c));
            i += 1;
        }
    }
}

/// `{a,b}` を広げて、形の列にする。
fn expand(s: &[char]) -> Vec<Vec<Token>> {
    let mut out: Vec<Vec<Token>> = vec![Vec::new()];
    let push = |out: &mut Vec<Vec<Token>>, t: Token| {
        for p in out {
            p.push(t.clone());
        }
    };
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            '\\' if i + 1 < s.len() => {
                push(&mut out, Token::Char(s[i + 1]));
                i += 2;
            }
            '?' => {
                push(&mut out, Token::Any);
                i += 1;
            }
            '*' if s.get(i + 1) == Some(&'*') => {
                let at_start = i == 0 || s[i - 1] == '/';
                if at_start && s.get(i + 2) == Some(&'/') {
                    push(&mut out, Token::Folders);
                    i += 3;
                } else {
                    push(&mut out, Token::StarStar);
                    i += 2;
                }
            }
            '*' => {
                push(&mut out, Token::Star);
                i += 1;
            }
            '[' => match class(s, i) {
                Some((next, t)) => {
                    push(&mut out, t);
                    i = next;
                }
                None => {
                    push(&mut out, Token::Char('['));
                    i += 1;
                }
            },
            '{' => match braces(s, i) {
                Some((close, commas)) if !commas.is_empty() => {
                    let mut choices: Vec<Vec<Token>> = Vec::new();
                    let mut from = i + 1;
                    for end in commas.into_iter().chain([close]) {
                        choices.extend(expand(&s[from..end]));
                        from = end + 1;
                    }
                    if out.len() * choices.len() > MAX_PATTERNS {
                        return Vec::new();
                    }
                    out = out
                        .iter()
                        .flat_map(|p| choices.iter().map(move |c| [&p[..], &c[..]].concat()))
                        .collect();
                    i = close + 1;
                }
                Some((close, _)) if number_range(&s[i + 1..close]).is_some() => {
                    if let Some((a, b)) = number_range(&s[i + 1..close]) {
                        push(&mut out, Token::Range(a, b));
                    }
                    i = close + 1;
                }
                // 選ぶものが1つだけなら、かっこも文字として扱う
                _ => {
                    push(&mut out, Token::Char('{'));
                    i += 1;
                }
            },
            c => {
                push(&mut out, Token::Char(c));
                i += 1;
            }
        }
    }
    out
}

/// 形がパスの全体に当たるか。今いられる位置の集まりを1つずつ進めるので、戻ってやり直さない。
fn matches(pattern: &[Token], path: &[char]) -> bool {
    let n = path.len();
    let mut at = vec![false; n + 1];
    at[0] = true;
    for t in pattern {
        let mut next = vec![false; n + 1];
        match t {
            Token::Star | Token::StarStar => {
                let mut on = false;
                for i in 0..=n {
                    on = at[i] || (on && (*t == Token::StarStar || path[i - 1] != '/'));
                    next[i] = on;
                }
            }
            Token::Folders => {
                let mut seen = false;
                for i in 0..=n {
                    next[i] = at[i] || (seen && path[i - 1] == '/');
                    seen |= at[i];
                }
            }
            Token::Range(a, b) => {
                for i in (0..n).filter(|&i| at[i]) {
                    let sign = usize::from(matches!(path[i], '-' | '+'));
                    let digits = path[i + sign..]
                        .iter()
                        .take(18)
                        .take_while(|c| c.is_ascii_digit())
                        .count();
                    for k in 1..=digits {
                        let s: String = path[i..i + sign + k].iter().collect();
                        if s.parse::<i64>().is_ok_and(|v| (*a..=*b).contains(&v)) {
                            next[i + sign + k] = true;
                        }
                    }
                }
            }
            Token::Char(_) | Token::Any | Token::Class(..) => {
                for i in (0..n).filter(|&i| at[i]) {
                    let c = path[i];
                    next[i + 1] = match t {
                        Token::Char(x) => c == *x,
                        Token::Class(negated, set) => {
                            c != '/' && set.iter().any(|(a, b)| (*a..=*b).contains(&c)) != *negated
                        }
                        _ => c != '/',
                    };
                }
            }
        }
        if !next.contains(&true) {
            return false;
        }
        at = next;
    }
    at[n]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(pattern: &str, path: &str) -> bool {
        let p: Vec<char> = path.chars().collect();
        patterns(pattern).iter().any(|t| matches(t, &p))
    }

    #[test]
    fn section_names() {
        for (pattern, path, want) in [
            ("*", "a.rs", true),
            ("*", "src/a.rs", true),
            ("*.rs", "src/deep/a.rs", true),
            ("*.rs", "a.rsx", false),
            ("Makefile", "sub/Makefile", true),
            ("Makefile", "sub/xMakefile", false),
            ("src/*.rs", "src/a.rs", true),
            ("src/*.rs", "src/b/a.rs", false),
            ("src/**.rs", "src/b/a.rs", true),
            ("src/**/a.rs", "src/a.rs", true),
            ("src/**/a.rs", "src/x/y/a.rs", true),
            ("/a.rs", "a.rs", true),
            ("/a.rs", "b/a.rs", false),
            ("a?.txt", "ab.txt", true),
            ("a?b", "a/b", false),
            ("*.{js,ts}", "x.ts", true),
            ("*.{js,ts}", "x.tsx", false),
            ("{package.json,.travis.yml}", "package.json", true),
            ("*.{a,b{c,d}}", "x.bd", true),
            ("{single}.b", "{single}.b", true),
            ("{single}.b", "single.b", false),
            ("f{1..12}.txt", "f11.txt", true),
            ("f{1..12}.txt", "f13.txt", false),
            ("f{-3..3}", "f-2", true),
            ("[ab].txt", "b.txt", true),
            ("[!ab].txt", "b.txt", false),
            ("[!ab].txt", "c.txt", true),
            ("[a-c]x", "bx", true),
            ("[ab.txt", "[ab.txt", true),
            ("\\*.txt", "*.txt", true),
            ("\\*.txt", "a.txt", false),
            ("*.{md", "x.{md", true),
            ("日*.txt", "日本語.txt", true),
        ] {
            assert_eq!(hit(pattern, path), want, "{pattern} と {path}");
        }
    }

    #[test]
    fn hostile_patterns_stay_cheap() {
        assert!(!hit(
            &"*a".repeat(500),
            &"a".repeat(4000).replace("aaaa", "aaab")
        ));
        assert!(patterns(&"{a,b}".repeat(20)).is_empty());
        assert!(patterns(&"x".repeat(MAX_PATTERN + 1)).is_empty());
    }

    fn rules(files: &[(&str, &str)]) -> IndentRules {
        let files: Vec<_> = files
            .iter()
            .map(|(src, path)| (EditorConfig::parse(src), (*path).to_string()))
            .collect();
        resolve(&files)
    }

    #[test]
    fn nearer_files_and_later_sections_win() {
        let near = "[*.md]\nindent_size = 2\n";
        let far = "root = true\n; 注\n[*]\nindent_style = space\nindent_size = 4\n[*.go]\nINDENT_STYLE = Tab\nindent_size=unset\ntab_width = 8\n";
        assert!(EditorConfig::parse(far).root);
        assert_eq!(
            rules(&[(near, "a.md"), (far, "docs/a.md")]),
            IndentRules {
                spaces: Some(true),
                size: Some(2),
                tab_width: Some(2)
            }
        );
        assert_eq!(
            rules(&[(near, "a.go"), (far, "docs/a.go")]),
            IndentRules {
                spaces: Some(false),
                size: None,
                tab_width: Some(8)
            }
        );
    }

    #[test]
    fn odd_values_are_ignored() {
        assert_eq!(
            rules(&[(
                "\u{FEFF}[*]\r\nindent_size = 99\r\nindent_style = both\r\ntab_width = x\r\nno equals\r\n",
                "a"
            )]),
            IndentRules::default()
        );
        // indent_size = tab は tab_width に合わせる
        assert_eq!(
            rules(&[("[*]\nindent_size = tab\ntab_width = 3\n", "a")]),
            IndentRules {
                spaces: None,
                size: Some(3),
                tab_width: Some(3)
            }
        );
        // 節の外の indent_style は使わない
        assert_eq!(
            rules(&[("indent_style = tab\n", "a")]),
            IndentRules::default()
        );
    }
}

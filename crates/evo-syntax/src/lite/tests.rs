use super::*;
use evo_text::{Edit, Origin};
use proptest::prelude::*;

/// 本文の色 (名前ごとの字句の一覧) を求める。
fn colors(lang: &'static str, src: &str) -> Vec<(String, &'static str)> {
    let mut d = LiteDoc::new(lang, Text::from_str(src)).expect("言語がある");
    d.highlight(0..src.len())
        .into_iter()
        .map(|s| {
            let name: &'static str = STYLE_NAMES
                .iter()
                .find(|n| **n == &*s.name)
                .expect("名前がある");
            (src[s.range].to_string(), name)
        })
        .collect()
}

/// `needle` (最初のもの) の先頭の文字に付いた名前。
fn name_at(lang: &'static str, src: &str, needle: &str) -> Option<&'static str> {
    let at = src.find(needle).expect("ある");
    let mut d = LiteDoc::new(lang, Text::from_str(src)).expect("言語がある");
    d.highlight(0..src.len())
        .into_iter()
        .find(|s| s.range.start <= at && at < s.range.end)
        .map(|s| {
            *STYLE_NAMES
                .iter()
                .find(|n| **n == &*s.name)
                .expect("名前がある")
        })
}

/// 言語ごとの見本 (試験で使う)。
const SAMPLES: &[(&str, &str)] = &[
    (
        "go",
        r##"package main // c
type Foo struct { n int }
func (f *Foo) Run() error { s := `raw
"in" text`; x := "a\n" + s; return nil }
"##,
    ),
    (
        "java",
        r##"/** doc */
@Override public class Foo extends Bar { int n = 0x1F; String s = """
  te\"xt "q"
  """; void run() { call(null, 'a', MAX); } }
@interface Mark {}
"##,
    ),
    (
        "php",
        r##"<b>if</b> <?php /** doc */ namespace App;
#[Attr(1)] class Foo extends Bar { public function run(int $n): ?string { return $this->class(TRUE); } }
$s = "a\n $x
more"; $t = 'it\'s \n'; // c ?> out <?= $u->name ?>
<?php $h = <<<EOT
body \t EOTX
  EOT . 'z'; # c
"##,
    ),
    (
        "json",
        r##"{
  "a": [1, -2.5e3, true, null],
  "b": "x\ny" // c
}
"##,
    ),
    (
        "c",
        r##"#include <stdio.h>
static int main(void) { char *s = "a\n"; /* c */ return NULL; }
"##,
    ),
    (
        "cpp",
        r##"auto s = R"x(raw
)x"; class Foo {}; nullptr;
"##,
    ),
    (
        "csharp",
        r##"/// doc
public class Foo { string s = @"a""b"; var t = $"x{y}"; }
"##,
    ),
    (
        "javascript",
        r##"const re = /a[/]b/g; let t = `x${a + {b: 1}.b}y`; f(Foo, BAR, 'q');
"##,
    ),
    (
        "typescript",
        r##"interface A { x: number }
@Dec class B implements A {}
"##,
    ),
    (
        "tsx",
        r##"const x: string = "s";
"##,
    ),
    (
        "css",
        r##"a.cls #id:hover { color: #fff; margin: 0 10px !important; } @media x {}
"##,
    ),
    (
        "python",
        r##"@dec
def f(x: int) -> None:
    s = r'a\b' + f"{x}" # c
    t = """
multi
"""
class A: pass
"##,
    ),
    (
        "yaml",
        r##"# c
key: value # c
list:
  - a: 1
    b: "s"
  - true
block: |
  text
  more
next: [1, 'x', k: v]
"##,
    ),
    (
        "toml",
        r##"[server.main]
name = "x" # c
port = 8080
ok = true
ml = """
line
"""
"##,
    ),
    (
        "bash",
        r##"#!/bin/sh
if [ -f x ]; then echo "$HOME ${x}"; fi
X=1 cat <<EOF
body $x
EOF
ls -la # c
"##,
    ),
    (
        "powershell",
        r##"<# block
#>
function Get-X { param([int]$a) Write-Host "v $a" -ForegroundColor Red; if ($a -eq $true) {} }
"##,
    ),
    (
        "xml",
        r##"<?xml version="1.0"?>
<a x="1"
  y='2'><!-- c
--><b>t &amp; u</b><![CDATA[x]]></a>
"##,
    ),
    (
        "html",
        r##"<!DOCTYPE html><script>if (a<b) x();</script><p class=x>hi</p>
"##,
    ),
    (
        "markdown",
        r##"# Title

text [l](http://x) <https://y>
```rust
fn x
```
[r]: http://z
"##,
    ),
    (
        "rust",
        r##"/// doc
#[derive(Debug)]
fn main() -> u32 { let s = r#"raw"#; println!("{}", 'a'); Foo::BAR; x.len(); 'outer: loop {} }
/* a /* b */ c */ let
"##,
    ),
    (
        "sql",
        r##"-- head
SELECT t.id, count(*), [my col], `tick`, "q" FROM users AS t /* c
d */ WHERE name = 'it''s
more' AND n >= 10.5 AND x IS NULL AND y = :bind AND z = @var;
create table a (n varchar2(20)); select ARRAY['q', 1];
rem old
"##,
    ),
    (
        "ini",
        r##"; head
[server]
port = 8080 ; tail
path=C:\dir\
name = "a b"
on=true
"Reg"=hex:00,\
  01,02
key = %HOME%x
"##,
    ),
    (
        "properties",
        r##"# head
export FOO=bar
url: ${base}/x
Port 22
long = a \
  b=c
last=yes
"##,
    ),
    (
        "batch",
        r##"@echo off
:: head
rem old
setlocal enabledelayedexpansion
set /a count=1+2
set "DIR=%~dp0sub"
for %%i in (*.txt) do copy "%%i" !out! /y
if not exist "%DIR%" goto :end
echo if you %PATH% go & del x^&y
:end tail
"##,
    ),
    (
        "dockerfile",
        r##"# head
FROM rust:1.97 AS build
ARG VER=1
RUN --mount=type=cache cargo build \
  # mid
  && echo "x ${VER}" 'y'
EXPOSE 8080
COPY <<EOF /etc/x
body RUN
EOF
CMD ["run"]
"##,
    ),
    (
        "makefile",
        "# head\nCC ?= gcc # tail\nSRC := $(wildcard src/*.c) $(X)\nifeq ($(CC),gcc)\nendif\n.PHONY: all\nall: $(SRC)\n\t@echo \"hi $(CC)\" $@ \\\n\t  more: x\nnext: all\n",
    ),
    (
        "vb",
        r##"' head
#If DEBUG Then
Public Class Foo
  Private Function Bar(ByVal n As Integer) As String
    Dim s = "a""b" : Rem old
    If n = &HFF Then Return Nothing ' tail
  End Function
End Class
"##,
    ),
];

/// 簡易の色付けがある言語のすべて。
fn all_languages() -> Vec<&'static str> {
    let l = crate::LANGUAGES.iter().chain(crate::LITE_LANGUAGES);
    l.copied().collect()
}

/// 言語ごとの見本で、主な字句に期待どおりの名前が付く。
#[test]
fn samples_have_expected_names() {
    let cases: &[(&str, &str, &str)] = &[
        ("json", "\"a\"", "property"),
        ("json", "-2.5e3", "number"),
        ("json", "null", "constant.builtin"),
        ("json", "\\n", "string.escape"),
        ("json", "// c", "comment"),
        ("c", "#include", "keyword"),
        ("c", "<stdio.h>", "string"),
        ("c", "main", "function"),
        ("c", "/* c */", "comment"),
        ("c", "NULL", "constant.builtin"),
        ("cpp", "R\"x(raw", "string"),
        ("cpp", ")x\"", "string"),
        ("cpp", "Foo", "type"),
        ("csharp", "/// doc", "comment.doc"),
        ("csharp", "\"\"", "string.escape"),
        ("csharp", "$\"x", "string"),
        ("javascript", "/a[/]b/g", "string"),
        ("javascript", "`x", "string"),
        ("javascript", "y`", "string"),
        ("javascript", "BAR", "constant"),
        ("typescript", "interface", "keyword"),
        ("typescript", "number", "type.builtin"),
        ("typescript", "@Dec", "attribute"),
        ("tsx", "\"s\"", "string"),
        ("css", "color", "property"),
        ("css", "10px", "number"),
        ("css", "@media", "keyword"),
        ("python", "@dec", "attribute"),
        ("python", "f(", "function"),
        ("python", "multi", "string"),
        ("python", "# c", "comment"),
        ("python", "class", "keyword"),
        ("yaml", "key", "property"),
        ("yaml", "more", "string"),
        ("yaml", "true", "constant.builtin"),
        ("yaml", "'x'", "string"),
        ("toml", "server.main", "property"),
        ("toml", "8080", "number"),
        ("toml", "line", "string"),
        ("bash", "$HOME", "property"),
        ("bash", "1 cat", "number"),
        ("bash", "cat", "function"),
        ("bash", "body", "string"),
        ("bash", "# c", "comment"),
        ("powershell", "#>", "comment"),
        ("powershell", "Get-X", "function"),
        ("powershell", "-ForegroundColor", "variable.parameter"),
        ("powershell", "-eq", "keyword"),
        ("powershell", "$true", "constant.builtin"),
        ("xml", "version", "attribute"),
        ("xml", "'2'", "string"),
        ("xml", "-->", "comment"),
        ("xml", "&amp;", "string.escape"),
        ("xml", "<![CDATA[", "string"),
        ("html", "<!DOCTYPE", "keyword"),
        ("html", "class", "attribute"),
        ("markdown", "# Title", "markup.heading"),
        ("markdown", "http://x", "markup.link"),
        ("markdown", "https://y", "markup.link"),
        ("go", "// c", "comment"),
        ("go", "Foo struct", "type"),
        ("go", "int }", "type.builtin"),
        ("go", "Run", "function"),
        ("go", "`raw", "string"),
        ("go", "\"in\"", "string"),
        ("go", "\"a", "string"),
        ("go", "\\n", "string.escape"),
        ("go", "nil", "constant.builtin"),
        ("java", "/** doc", "comment.doc"),
        ("java", "@Override", "attribute"),
        ("java", "Bar", "type"),
        ("java", "0x1F", "number"),
        ("java", "\"\"\"", "string"),
        ("java", "\\\"xt", "string.escape"),
        ("java", "\"q\"", "string"),
        ("java", "void", "type.builtin"),
        ("java", "call", "function"),
        ("java", "null", "constant.builtin"),
        ("java", "MAX", "constant"),
        ("java", "@interface", "keyword"),
        ("java", "Mark", "type"),
        ("php", "<?php", "tag"),
        ("php", "/** doc", "comment.doc"),
        ("php", "namespace", "keyword"),
        ("php", "#[Attr", "attribute"),
        ("php", "Bar", "type"),
        ("php", "run", "function"),
        ("php", "int $n", "type.builtin"),
        ("php", "class(TRUE", "function"),
        ("php", "TRUE", "constant.builtin"),
        ("php", "\\n $x", "string.escape"),
        ("php", "more", "string"),
        ("php", "\\'s", "string.escape"),
        ("php", "\\n';", "string"),
        ("php", "// c", "comment"),
        ("php", "?> out", "tag"),
        ("php", "<?= ", "tag"),
        ("php", "EOT\n", "label"),
        ("php", "EOTX", "string"),
        ("php", "\\t", "string.escape"),
        ("php", "EOT .", "label"),
        ("php", "'z'", "string"),
        ("php", "# c", "comment"),
        ("rust", "/// doc", "comment.doc"),
        ("rust", "#[derive", "attribute"),
        ("rust", "r#\"raw", "string"),
        ("rust", "println!", "function.macro"),
        ("rust", "'a'", "string"),
        ("rust", "'outer", "label"),
        ("rust", "/* b */", "comment"),
        ("rust", " c */", "comment"),
        ("sql", "-- head", "comment"),
        ("sql", "SELECT", "keyword"),
        ("sql", "count", "function"),
        ("sql", "[my col]", "property"),
        ("sql", "`tick`", "property"),
        ("sql", "\"q\"", "string"),
        ("sql", "d */", "comment"),
        ("sql", "WHERE", "keyword"),
        ("sql", "''s", "string.escape"),
        ("sql", "more'", "string"),
        ("sql", "10.5", "number"),
        ("sql", "NULL", "constant.builtin"),
        ("sql", ":bind", "variable.parameter"),
        ("sql", "@var", "variable.parameter"),
        ("sql", "create", "keyword"),
        ("sql", "varchar2", "type.builtin"),
        ("sql", "'q'", "string"),
        ("sql", "rem old", "comment"),
        ("ini", "; head", "comment"),
        ("ini", "[server]", "type"),
        ("ini", "port", "property"),
        ("ini", "8080", "number"),
        ("ini", "; tail", "comment"),
        // `\` で終わるパスの次の行も、キーとして読む
        ("ini", "name", "property"),
        ("ini", "\"a b\"", "string"),
        ("ini", "true", "constant.builtin"),
        ("ini", "\"Reg\"", "property"),
        ("ini", "key", "property"),
        ("ini", "%HOME%", "property"),
        ("properties", "# head", "comment"),
        ("properties", "export", "keyword"),
        ("properties", "FOO", "property"),
        ("properties", "url", "property"),
        ("properties", "${base}", "property"),
        ("properties", "Port", "property"),
        ("properties", "22", "number"),
        ("properties", "yes", "constant.builtin"),
        ("batch", "echo off", "function"),
        ("batch", "off", "constant.builtin"),
        ("batch", ":: head", "comment"),
        ("batch", "rem old", "comment"),
        ("batch", "setlocal", "keyword"),
        ("batch", "/a", "attribute"),
        ("batch", "count", "property"),
        ("batch", "1+2", "number"),
        ("batch", "DIR=", "property"),
        ("batch", "%~dp0", "property"),
        ("batch", "sub\"", "string"),
        ("batch", "%%i in", "property"),
        ("batch", "copy", "function"),
        ("batch", "!out!", "property"),
        ("batch", "exist", "keyword"),
        ("batch", "goto", "keyword"),
        ("batch", ":end", "label"),
        ("batch", "%PATH%", "property"),
        ("batch", "del x", "function"),
        ("batch", "^&", "string.escape"),
        ("batch", ":end tail", "label"),
        ("batch", "tail", "comment"),
        ("dockerfile", "# head", "comment"),
        ("dockerfile", "FROM", "keyword"),
        ("dockerfile", "AS", "keyword"),
        ("dockerfile", "VER=", "property"),
        ("dockerfile", "--mount", "attribute"),
        ("dockerfile", "# mid", "comment"),
        ("dockerfile", "\"x ", "string"),
        ("dockerfile", "${VER}", "property"),
        ("dockerfile", "'y'", "string"),
        ("dockerfile", "8080", "number"),
        ("dockerfile", "<<EOF", "label"),
        ("dockerfile", "body RUN", "string"),
        ("dockerfile", "EOF\nCMD", "label"),
        ("dockerfile", "CMD", "keyword"),
        ("makefile", "# head", "comment"),
        ("makefile", "CC", "property"),
        ("makefile", "# tail", "comment"),
        ("makefile", "wildcard", "function"),
        ("makefile", "$(X)", "property"),
        ("makefile", "ifeq", "keyword"),
        ("makefile", ".PHONY", "attribute"),
        ("makefile", "all: $", "function"),
        ("makefile", "@echo", "attribute"),
        ("makefile", "\"hi", "string"),
        ("makefile", "$(CC)\" ", "property"),
        ("makefile", "$@", "property"),
        ("makefile", "next", "function"),
        ("vb", "' head", "comment"),
        ("vb", "#If", "attribute"),
        ("vb", "Public", "keyword"),
        ("vb", "Foo", "type"),
        ("vb", "Bar", "function"),
        ("vb", "Integer", "type.builtin"),
        ("vb", "\"a", "string"),
        ("vb", "\"\"b", "string.escape"),
        ("vb", "Rem old", "comment"),
        ("vb", "&HFF", "number"),
        ("vb", "Nothing", "constant.builtin"),
        ("vb", "' tail", "comment"),
    ];
    for (lang, needle, want) in cases {
        let src = SAMPLES.iter().find(|(l, _)| l == lang).expect("見本").1;
        assert_eq!(
            name_at(lang, src, needle),
            Some(*want),
            "{lang} の {needle:?}"
        );
    }
    // 色を付けないもの
    let none: &[(&str, &str)] = &[
        ("markdown", "text"),
        ("rust", "x.len"),
        ("html", "hi"),
        ("bash", "-la"),
        ("php", "if</b>"),
        ("php", " out"),
        ("sql", "id,"),
        ("sql", "users"),
        ("ini", "C:"),
        ("ini", "01,02"),
        ("properties", "b=c"),
        ("batch", "if you"),
        ("batch", "go &"),
        ("dockerfile", "cargo"),
        ("makefile", "more"),
        ("php", "name ?>"),
    ];
    for (lang, needle) in none {
        let src = SAMPLES.iter().find(|(l, _)| l == lang).expect("見本").1;
        assert_eq!(name_at(lang, src, needle), None, "{lang} の {needle:?}");
    }
}

/// 語の表は二分探索で引くので、並んでいて、小文字で、重ならない。
#[test]
fn word_tables_are_sorted() {
    for (name, table) in script::tables() {
        for w in table.windows(2) {
            assert!(w[0] < w[1], "{name}: {} {}", w[0], w[1]);
        }
        assert!(table.iter().all(|w| *w == w.to_lowercase()), "{name}");
    }
}

/// どの言語にも見本があり、どれにも色が付く。
#[test]
fn every_language_has_a_sample() {
    for lang in all_languages() {
        let src = SAMPLES
            .iter()
            .find(|(l, _)| *l == lang)
            .unwrap_or_else(|| panic!("{lang} の見本がない"))
            .1;
        assert!(!colors(lang, src).is_empty(), "{lang}");
    }
}

/// 色の範囲は重ならず、順に並び、文字の境目にある。
#[test]
fn spans_are_sorted_and_on_char_boundaries() {
    for (lang, src) in SAMPLES {
        let src = format!("{src}日本語 \"あ\" // い\n");
        let mut d = LiteDoc::new(lang, Text::from_str(&src)).expect("言語");
        let spans = d.highlight(0..src.len());
        let mut end = 0;
        for s in &spans {
            assert!(
                s.range.start >= end && s.range.start < s.range.end,
                "{lang}"
            );
            assert!(src.is_char_boundary(s.range.start) && src.is_char_boundary(s.range.end));
            end = s.range.end;
        }
    }
}

/// 範囲を絞ると、全体の色をその範囲で切ったものと同じになる。
#[test]
fn range_is_clipped() {
    let src = SAMPLES.iter().find(|(l, _)| *l == "rust").expect("見本").1;
    let mut d = LiteDoc::new("rust", Text::from_str(src)).expect("言語");
    let all = d.highlight(0..src.len());
    let r = 10..60;
    let part = d.highlight(r.clone());
    let want: Vec<_> = all
        .into_iter()
        .filter_map(|s| {
            let a = s.range.start.max(r.start);
            let b = s.range.end.min(r.end);
            (a < b).then_some(SyntaxSpan {
                range: a..b,
                name: s.name,
            })
        })
        .collect();
    assert_eq!(part, want);
}

/// 複数行にまたがる注釈や文字列の状態が、目印 (1000行ごと) を越えて引き継がれる。
#[test]
fn state_crosses_checkpoints() {
    let mut src = String::from("/*\n");
    for _ in 0..2500 {
        src.push_str("let x = 1;\n");
    }
    src.push_str("*/ fn after() {}\n");
    let mut d = LiteDoc::new("rust", Text::from_str(&src)).expect("言語");
    let at = src.find("fn after").expect("ある");
    let spans = d.highlight(at..src.len());
    assert_eq!(&*spans[0].name, "keyword");
    // 間の行は注釈
    let mid = src.find("let x").expect("ある") + 11 * 1200;
    let spans = d.highlight(mid..mid + 3);
    assert_eq!(&*spans[0].name, "comment");
    // 目印は 1000 行ごと
    let lines: Vec<usize> = d.marks().iter().map(|(l, _)| *l).collect();
    assert_eq!(lines, vec![0, 1000, 2000]);
}

/// 10 万バイトを超える行には色を付けないが、状態は次の行へ引き継ぐ。
#[test]
fn long_line_is_plain_but_carries_state() {
    let mut src = String::from("let a = 1; /* ");
    src.push_str(&"x".repeat(LONG_LINE_BYTES + 10));
    src.push_str("\n*/ let b = 2;\n");
    let mut d = LiteDoc::new("rust", Text::from_str(&src)).expect("言語");
    let spans = d.highlight(0..src.len());
    let second = src.find("\n*/").expect("ある") + 1;
    assert!(
        spans.iter().all(|s| s.range.start >= second),
        "長い行に色がない"
    );
    assert_eq!(name_at("rust", &src, "*/ let"), Some("comment"));
    assert_eq!(name_at("rust", &src, "let b"), Some("keyword"));
}

/// 言語の見本を繰り返した長い本文 (目印が何個もできるように)。
fn big(lang: &str, lines: usize) -> String {
    let src = SAMPLES.iter().find(|(l, _)| *l == lang).expect("見本").1;
    let mut s = String::new();
    while s.lines().count() < lines {
        s.push_str(src);
    }
    s
}

/// 編集の断片: 状態を変えやすい印を多めに混ぜる。
fn piece() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z0-9 \\n]{0,6}",
        Just("\"".to_string()),
        Just("'".to_string()),
        Just("`".to_string()),
        Just("/*".to_string()),
        Just("*/".to_string()),
        Just("<!--".to_string()),
        Just("-->".to_string()),
        Just("\"\"\"".to_string()),
        Just("```\n".to_string()),
        Just("<<EOF\n".to_string()),
        Just("<<<EOT\n".to_string()),
        Just("\nEOT;\n".to_string()),
        Just("<?php ".to_string()),
        Just("?>".to_string()),
        Just("\nEOF\n".to_string()),
        Just("<#".to_string()),
        Just("#>".to_string()),
        Just("<script>".to_string()),
        Just("|\n".to_string()),
        Just("\n".to_string()),
        Just("\r\n".to_string()),
        Just("\r".to_string()),
        Just("日本".to_string()),
        Just("\\\n".to_string()),
        Just("<<EOF /x\n".to_string()),
        Just("\t@".to_string()),
    ]
}

/// 本文の編集を、文字の境目にそろえて作る。
fn apply(text: &Text, edits: &[(usize, usize, String)]) -> (Text, ChangeSet) {
    let len = text.len_bytes();
    let mut sorted: Vec<_> = edits
        .iter()
        .map(|(a, b, s)| {
            let a = a % (len + 1);
            (a, (a + b).min(len), s.clone())
        })
        .collect();
    sorted.sort_by_key(|x| x.0);
    let mut es = Vec::new();
    let mut last = 0;
    for (a, b, s) in sorted {
        let mut a = a.max(last);
        while a < len && !text.is_char_boundary(a) {
            a += 1;
        }
        let mut b = b.max(a);
        while b < len && !text.is_char_boundary(b) {
            b += 1;
        }
        es.push(Edit::new(a..b, s));
        last = b;
    }
    let cs = ChangeSet::from_edits(text, Origin::User, es);
    let mut t = text.clone();
    cs.apply(&mut t);
    (t, cs)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// 編集を受けて色を求め直した結果は、最初から読み直した結果と同じ (04 §9.5)。
    /// 目印を越える長い本文で、見ている範囲を動かしながら確かめる。
    #[test]
    fn incremental_matches_full(
        lang in prop::sample::select(all_languages()),
        steps in prop::collection::vec(
            (
                prop::collection::vec((0usize..200_000, 0usize..12, piece()), 1..4),
                0usize..200_000,
            ),
            1..6,
        ),
    ) {
        let src = big(lang, 2600);
        let mut text = Text::from_str(&src);
        let mut inc = LiteDoc::new(lang, text.clone()).expect("言語");
        // 後ろの方を先に見て、目印を作っておく
        let _ = inc.highlight(text.len_bytes().saturating_sub(100)..text.len_bytes());
        for (edits, view) in &steps {
            let (t, cs) = apply(&text, edits);
            text = t;
            inc.edit(text.clone(), &cs);
            let len = text.len_bytes();
            let a = view % (len + 1);
            let r = a..(a + 4000).min(len);
            let got = inc.highlight(r.clone());
            let want = LiteDoc::new(lang, text.clone()).expect("言語").highlight(r);
            prop_assert_eq!(got, want);
        }
        // 最後に全体も比べる
        let len = text.len_bytes();
        let got = inc.highlight(0..len);
        let want = LiteDoc::new(lang, text.clone()).expect("言語").highlight(0..len);
        prop_assert_eq!(got, want);
    }

    /// 行を順に読んだ結果は、行ごとに位置を引いた結果と同じ (`\r\n` が塊の境目で分かれても)。
    #[test]
    fn line_reader_matches_text_lines(
        src in "([a-z日]{0,40}(\r\n|\r|\n)){0,300}[a-z]{0,5}",
        from in 0usize..400,
    ) {
        let t = Text::from_str(&src);
        let from = from % t.len_lines();
        let mut rd = LineReader::new(&t, t.line_start(from));
        let mut buf = String::new();
        for l in from..t.len_lines() {
            let n = rd.next_line(&mut buf);
            prop_assert_eq!(&buf[..], &src[t.line_start(l)..t.line_end(l)]);
            prop_assert_eq!(n, t.line_end_with_eol(l) - t.line_start(l));
        }
    }

    /// どんな本文でも止まらず、範囲は本文の中で文字の境目にある。
    #[test]
    fn never_panics(
        lang in prop::sample::select(all_languages()),
        src in "(\\PC|[\"'`\\\\/*#<>!\\-\\[\\]{}()$@=:|\\n\\r\\t])*",
    ) {
        let mut d = LiteDoc::new(lang, Text::from_str(&src)).expect("言語");
        for s in d.highlight(0..src.len()) {
            prop_assert!(s.range.start < s.range.end && s.range.end <= src.len());
            prop_assert!(src.is_char_boundary(s.range.start) && src.is_char_boundary(s.range.end));
        }
    }
}

/// fuzz で見つかった例: Bash のヒアドキュメントの引用符の直後が複数バイトの文字。
#[test]
fn bash_heredoc_quote_before_multibyte_char() {
    for src in ["~#<<'C\u{FFFD}\0", "cat <<'E日", "cat <<\"E\u{FFFD}x"] {
        let mut d = LiteDoc::new("bash", Text::from_str(src)).expect("言語");
        let _ = d.highlight(0..src.len());
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        // 1件が小さいので多めに回す
        cases: 20_000,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// 字句の始まりになりやすい印と、複数バイトの文字を並べた本文でも止まらない。
    #[test]
    fn never_panics_on_tricky_pieces(
        lang in prop::sample::select(all_languages()),
        parts in prop::collection::vec(
            prop::sample::select(&[
                "<?php", "<?=", "?>", "<<<", "<<<A", "#[", "->", "<<", "<<-", "'", "\"", "`", "#", "@", "$", "${", "$(", "r#", "r\"", "R\"", "@\"",
                "$\"", "/", "*", "/*", "*/", "//", "\\", "-", "--", "<!--", "-->", "<?", "<![CDATA[",
                "&", "&#", "```", "~~~", "<#", "#>", "@'", "'@", "\"\"\"", "'''", "|", ">", "[", "]",
                "{", "}", "(", ")", ":", "=", "!", "\u{FFFD}", "é", "日", "😀", " ", "\t", "\n",
                "\r\n", "a", "Z", "0", "1e", "x", "%", "%~", "%%", "%%~", "^", "RUN ", "ENV ", "echo ", "set ", "set /a ", "$$",
                "<<A", "rem", "::", "&H",
            ][..]),
            0..40,
        ),
    ) {
        let src: String = parts.concat();
        let mut d = LiteDoc::new(lang, Text::from_str(&src)).expect("言語");
        let _ = d.highlight(0..src.len());
    }
}

/// 属性の値の名前に、空白とみなす文字 (U+0085) が入っても panic しない (fuzz で見つかった)。
#[test]
fn attribute_value_with_next_line_char() {
    let src =
        String::from_utf8_lossy(b"\xf5k\x81k<A=z\xc4\xa2\x9c\xc2\x85\xdd\xac\xf5css").into_owned();
    for lang in ["html", "xml"] {
        if crate::LANGUAGES.contains(&lang) {
            let _ = colors(lang, &src);
        }
    }
}

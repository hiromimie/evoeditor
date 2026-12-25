use super::*;
use evo_text::{Edit, Origin};
use proptest::prelude::*;

fn update(
    doc: u64,
    version: u64,
    lang: &'static str,
    text: &Text,
    changes: Option<ChangeSet>,
) -> SyntaxRequest {
    SyntaxRequest::Update {
        doc: DocId(doc),
        version,
        language: lang,
        text: text.clone(),
        changes,
        range: 0..text.len_bytes(),
        lite: false,
    }
}

/// 本文の中の `needle` (最初のもの) の先頭に付いた名前。
fn name_at(text: &str, spans: &[SyntaxSpan], needle: &str) -> Option<String> {
    let at = text.find(needle).expect("ある");
    spans
        .iter()
        .find(|s| s.range.start <= at && at < s.range.end)
        .map(|s| s.name.to_string())
}

fn colors(lang: &'static str, src: &str) -> Vec<SyntaxSpan> {
    let mut e = Engine::new();
    let t = Text::from_str(src);
    let r = e.handle(update(1, 1, lang, &t, None)).expect("結果");
    assert!(!r.timed_out);
    r.spans
}

#[test]
fn every_language_builds() {
    for id in LANGUAGES {
        match grammar::build(id) {
            Some(Ok(c)) => assert!(!c.styles.is_empty(), "{id}"),
            Some(Err(e)) => panic!("{e}"),
            None => panic!("{id} がない"),
        }
    }
    for l in evo_core::language::LANGUAGES {
        assert!(has_language(l.id), "{}", l.id);
        assert_eq!(l.lite_only, LITE_LANGUAGES.contains(&l.id), "{}", l.id);
    }
}

/// 言語ごとに、主な字句に付く名前を確かめる (04 §9.4)。
#[test]
fn names_per_language() {
    // (言語, 本文, [(字句, 名前の頭)])
    type Case = (
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
    );
    let cases: &[Case] = &[
        (
            "rust",
            "// c\nfn main() { let s = \"hi\"; }\n",
            &[
                ("// c", "comment"),
                ("fn", "keyword"),
                ("\"hi\"", "string"),
                ("main", "function"),
            ],
        ),
        (
            "c",
            "/* c */ int main(void) { return 0; }\n",
            &[
                ("/* c */", "comment"),
                ("return", "keyword"),
                ("0;", "number"),
            ],
        ),
        (
            "cpp",
            "class A {}; // c\nint x = 1;\n",
            &[("class", "keyword"), ("// c", "comment"), ("1;", "number")],
        ),
        (
            "csharp",
            "class A { string s = \"x\"; }\n",
            &[("class", "keyword"), ("\"x\"", "string")],
        ),
        ("css", "a { color: red; }\n", &[("color", "property")]),
        (
            "go",
            "package a // c\nfunc main() { s := `x`; n := 12 }\n",
            &[
                ("package", "keyword"),
                ("// c", "comment"),
                ("main", "function"),
                ("`x`", "string"),
                ("12", "number"),
            ],
        ),
        (
            "html",
            "<p class=\"x\">hi</p><!-- c -->\n",
            &[
                ("p ", "tag"),
                ("class", "attribute"),
                ("<!-- c -->", "comment"),
            ],
        ),
        (
            "java",
            "@Override class A { int f() { return g(\"x\"); } } // c\n",
            &[
                ("Override", "attribute"),
                ("class", "keyword"),
                ("A ", "type"),
                ("int", "type.builtin"),
                ("g(", "function"),
                ("\"x\"", "string"),
                ("// c", "comment"),
            ],
        ),
        (
            "javascript",
            "function f() { return 'x'; } // c\n",
            &[
                ("function", "keyword"),
                ("'x'", "string"),
                ("// c", "comment"),
            ],
        ),
        (
            "json",
            "{\"a\": 1, \"b\": true}\n",
            &[("1,", "number"), ("true", "constant")],
        ),
        (
            "markdown",
            "# Title\n\ntext\n",
            &[("Title", "markup.heading")],
        ),
        (
            "php",
            "<p>if</p><?php function f(int $a) { return 'x'; } # c\n",
            &[
                ("<?php", "tag"),
                ("function", "keyword"),
                ("f(", "function"),
                ("int", "type.builtin"),
                ("'x'", "string"),
                ("# c", "comment"),
            ],
        ),
        (
            "powershell",
            "function Get-X { $a = 'x' } # c\n",
            &[("function", "keyword"), ("# c", "comment")],
        ),
        (
            "python",
            "def f():\n    return \"x\"  # c\n",
            &[("def", "keyword"), ("\"x\"", "string"), ("# c", "comment")],
        ),
        (
            "toml",
            "[a]\nb = \"x\" # c\n",
            &[("\"x\"", "string"), ("# c", "comment")],
        ),
        (
            "tsx",
            "const a: number = <div />;\n",
            &[("const", "keyword"), ("number", "type")],
        ),
        (
            "typescript",
            "interface A { b: string }\n",
            &[("interface", "keyword"), ("string", "type")],
        ),
        (
            "xml",
            "<?xml version=\"1.0\"?><a b=\"c\"/><!-- c -->\n",
            &[("<!-- c -->", "comment")],
        ),
        (
            "yaml",
            "a: 'x' # c\n",
            &[("'x'", "string"), ("# c", "comment")],
        ),
        (
            "bash",
            "if true; then echo \"x\"; fi # c\n",
            &[("if", "keyword"), ("# c", "comment")],
        ),
    ];
    for (lang, src, want) in cases {
        let spans = colors(lang, src);
        for (needle, prefix) in *want {
            let got = name_at(src, &spans, needle);
            assert!(
                got.as_deref().is_some_and(|g| g.starts_with(prefix)),
                "{lang}: {needle:?} は {prefix} のはず。{got:?}\n{spans:?}"
            );
        }
        // 名前は装飾の名前のどれか (05 §5.3)
        for sp in &spans {
            assert!(STYLE_NAMES.contains(&&*sp.name), "{lang}: {}", sp.name);
        }
        // 重ならず、前から順
        for w in spans.windows(2) {
            assert!(w[0].range.end <= w[1].range.start, "{lang}");
        }
    }
}

#[test]
fn names_are_canonical() {
    use grammar::canonical;
    assert_eq!(
        canonical("keyword.control.conditional"),
        Some("keyword.control")
    );
    assert_eq!(canonical("keyword.function"), Some("keyword"));
    assert_eq!(canonical("punctuation.bracket"), Some("punctuation"));
    assert_eq!(canonical("function.method"), Some("function"));
    assert_eq!(canonical("text.title"), Some("markup.heading"));
    assert_eq!(canonical("boolean"), Some("constant.builtin"));
    assert_eq!(canonical("variable"), None);
    assert_eq!(canonical("_private"), None);
    assert_eq!(canonical("spell"), None);
}

#[test]
fn range_limits_spans() {
    let src = "fn a() {}\nfn b() {}\nfn c() {}\n";
    let t = Text::from_str(src);
    let mut e = Engine::new();
    let r = e
        .handle(SyntaxRequest::Update {
            doc: DocId(1),
            version: 1,
            language: "rust",
            text: t,
            changes: None,
            range: 10..20,
            lite: false,
        })
        .expect("結果");
    assert!(!r.spans.is_empty());
    assert!(
        r.spans
            .iter()
            .all(|s| s.range.start >= 10 && s.range.end <= 20)
    );
}

#[test]
fn close_drops_tree() {
    let mut e = Engine::new();
    let t = Text::from_str("fn a() {}");
    e.handle(update(1, 1, "rust", &t, None));
    assert_eq!(e.len(), 1);
    assert!(e.handle(SyntaxRequest::Close(DocId(1))).is_none());
    assert!(e.is_empty());
}

/// 1つの依頼で panic しても、次の依頼を続ける (ADR-0092)。
#[test]
fn a_panic_does_not_stop_the_thread() {
    let (tx, rx) = std::sync::mpsc::channel();
    let first = std::sync::atomic::AtomicBool::new(true);
    let h = spawn(Box::new(move |r| {
        assert!(
            !first.swap(false, std::sync::atomic::Ordering::SeqCst),
            "試験の panic"
        );
        if let ServiceEvent::Syntax(r) = r {
            let _ = tx.send(r.version);
        }
    }));
    let t = Text::from_str("fn a() {}");
    h.send(update(1, 1, "rust", &t, None));
    h.send(update(2, 2, "rust", &t, None));
    h.send(update(1, 3, "rust", &t, None));
    let wait = std::time::Duration::from_secs(20);
    // 1つ目の答えは失われるが、残りは届く
    let mut got = Vec::new();
    while got.last() != Some(&3) {
        got.push(rx.recv_timeout(wait).expect("続きの結果"));
    }
    assert!(!got.contains(&1), "{got:?}");
}

#[test]
fn timeout_reports() {
    let mut e = Engine::new();
    e.set_timeout(Duration::ZERO);
    let src = "fn a() { let x = 1; }\n".repeat(20_000);
    let t = Text::from_str(&src);
    let r = e.handle(update(1, 1, "rust", &t, None)).expect("結果");
    assert!(r.timed_out);
    assert!(r.spans.is_empty());
}

fn apply(text: &Text, edits: &[(usize, usize, String)]) -> (Text, ChangeSet) {
    let len = text.len_bytes();
    let mut es: Vec<Edit> = Vec::new();
    let mut last = 0;
    let mut sorted: Vec<_> = edits
        .iter()
        .map(|(a, b, s)| {
            let a = a % (len + 1);
            let b = (a + b % 8).min(len);
            (a, b, s.clone())
        })
        .collect();
    sorted.sort_by_key(|x| x.0);
    for (a, b, s) in sorted {
        let mut a = a.max(last);
        while !text.is_char_boundary(a) {
            a += 1;
        }
        let mut b = b.max(a);
        while !text.is_char_boundary(b) {
            b += 1;
        }
        if a > len || b > len {
            continue;
        }
        es.push(Edit::new(a..b, s));
        last = b;
    }
    let cs = ChangeSet::from_edits(text, Origin::User, es);
    let mut t = text.clone();
    cs.apply(&mut t);
    (t, cs)
}

fn has_error(lang: &str, text: &Text) -> bool {
    let cfg = grammar::config(lang).expect("ある");
    let mut p = Parser::new();
    p.set_language(&cfg.language).expect("文法");
    p.parse(text.to_string_lossless(), None)
        .is_none_or(|t| t.root_node().has_error())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// 差分で解析し直した色は、全体を解析し直した色と同じ (04 §9.4)。
    #[test]
    fn incremental_matches_full(
        steps in prop::collection::vec(
            prop::collection::vec((0usize..400, 0usize..8, "[a-z0-9 \\n;]{0,6}|\\{\\}|\\(\\)|\"[a-z]*\"|// [a-z]*\\n"), 1..4),
            1..6,
        )
    ) {
        let mut text = Text::from_str(
            "fn main() {\n    let s = \"hi\"; // c\n    if s.len() > 1 { return; }\n}\n",
        );
        let mut inc = Engine::new();
        inc.handle(update(1, 0, "rust", &text, None));
        for (v, edits) in steps.iter().enumerate() {
            let (t, cs) = apply(&text, edits);
            text = t;
            let a = inc.handle(update(1, v as u64 + 1, "rust", &text, Some(cs))).expect("結果");
            // 誤りを含む本文では、tree-sitter の立て直し方が差分と全体で変わりうるので比べない
            if !has_error("rust", &text) {
                let b = Engine::new().handle(update(1, 0, "rust", &text, None)).expect("結果");
                prop_assert_eq!(a.spans, b.spans);
            }
        }
    }

    /// 任意の本文で panic しない (落ちない)。
    #[test]
    fn any_text_does_not_panic(s in "\\PC{0,200}") {
        let t = Text::from_str(&s);
        for lang in LANGUAGES.iter().chain(LITE_LANGUAGES) {
            Engine::new().handle(update(1, 0, lang, &t, None));
        }
    }
}

/// 誤りのない編集を順に当て、差分の解析が全体の解析と同じになることを確かめる。
#[test]
fn incremental_valid_edits() {
    let mut text = Text::from_str("fn main() {\n    let s = \"hi\";\n}\n");
    let mut e = Engine::new();
    e.handle(update(1, 0, "rust", &text, None));
    let steps: &[(&str, &str)] = &[
        ("    let s", "    // note\n    let s"),
        ("\"hi\"", "\"hello\""),
        ("}\n", "}\n\nfn other(x: u32) -> u32 {\n    x + 1\n}\n"),
        ("// note\n", ""),
        ("x + 1", "x * 2 // twice"),
    ];
    for (v, (from, to)) in steps.iter().enumerate() {
        let s = text.to_string_lossless();
        let at = s.find(from).expect("ある");
        let cs = ChangeSet::from_edits(&text, Origin::User, [Edit::new(at..at + from.len(), *to)]);
        cs.apply(&mut text);
        assert!(!has_error("rust", &text), "{v}");
        let a = e
            .handle(update(1, v as u64 + 1, "rust", &text, Some(cs)))
            .expect("結果");
        let b = Engine::new()
            .handle(update(1, 0, "rust", &text, None))
            .expect("結果");
        assert_eq!(a.spans, b.spans, "{v}");
    }
    let s = text.to_string_lossless();
    let spans = e
        .handle(update(1, 9, "rust", &text, None))
        .expect("結果")
        .spans;
    assert_eq!(name_at(&s, &spans, "// twice").as_deref(), Some("comment"));
}

/// 1MB の Rust で、最初の色と、入力のたびの解析の時間を測る (09 §5)。
/// `cargo test -p evo-syntax --release -- --ignored --nocapture` で回す。
#[test]
#[ignore = "計測"]
fn measure_1mb() {
    let unit = "fn f(x: u32) -> u32 {\n    let s = \"text\"; // comment\n    x + 1\n}\n\n";
    let src = unit.repeat(1024 * 1024 / unit.len());
    let mut text = Text::from_str(&src);
    let rss = || {
        std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok())
            .map_or(0, |p| p * 4096)
    };
    let before = rss();
    let mut e = Engine::new();
    let t0 = Instant::now();
    let r = SyntaxRequest::Update {
        doc: DocId(1),
        version: 0,
        language: "rust",
        text: text.clone(),
        changes: None,
        range: 0..8000,
        lite: false,
    };
    let res = e.handle(r).expect("結果");
    assert!(!res.timed_out);
    println!("最初の色: {:?}", t0.elapsed());
    println!(
        "木のメモリ (RSS の増え、Linux だけ): {} KB",
        rss().saturating_sub(before) / 1024
    );
    let mid = src[src.len() / 2..].find("comment").expect("ある") + src.len() / 2;
    let mut worst = Duration::ZERO;
    for i in 0..50u64 {
        let at = mid + i as usize;
        let cs = ChangeSet::from_edits(&text, Origin::User, [Edit::new(at..at, "a")]);
        cs.apply(&mut text);
        let t = Instant::now();
        e.handle(SyntaxRequest::Update {
            doc: DocId(1),
            version: i + 1,
            language: "rust",
            text: text.clone(),
            changes: Some(cs),
            range: mid - 4000..mid + 4000,
            lite: false,
        });
        worst = worst.max(t.elapsed());
    }
    println!("入力のたび (最悪): {worst:?}");
    // 2つ目の文書の木 (解析の作業領域は使い回すので、増えた分がほぼ木の大きさ)
    let before2 = rss();
    e.handle(SyntaxRequest::Update {
        doc: DocId(2),
        version: 0,
        language: "rust",
        text: Text::from_str(&src),
        changes: None,
        range: 0..8000,
        lite: false,
    });
    println!("2つ目の木: {} KB", rss().saturating_sub(before2) / 1024);
}

/// Bash の外部スキャナーが ASCII でない文字で表の外を読んで落ちた入力 (「{」の直後の CJK 拡張 H の文字)。
#[test]
fn bash_survives_non_ascii_after_brace() {
    for s in [
        "{\u{30BFA}",
        "echo {\u{30BFA}..2}",
        "x={1..\u{30BFA}}",
        "{あ",
    ] {
        let t = Text::from_str(s);
        Engine::new().handle(update(1, 0, "bash", &t, None));
    }
}

/// `lite` の依頼は木を作らずに行ごとの字句解析で色を付け、木の文書と入れ替わる (04 §9.5)。
#[test]
fn lite_requests_use_line_lexer() {
    let src = "fn main() { let s = \"a\"; } // c\n";
    let t = Text::from_str(src);
    let mut e = Engine::new();
    let lite = |text: &Text, changes| SyntaxRequest::Update {
        doc: DocId(1),
        version: 1,
        language: "rust",
        text: text.clone(),
        changes,
        range: 0..text.len_bytes(),
        lite: true,
    };
    let r = e.handle(lite(&t, None)).expect("結果");
    assert!(!r.timed_out);
    assert_eq!(name_at(src, &r.spans, "fn").as_deref(), Some("keyword"));
    assert_eq!(name_at(src, &r.spans, "// c").as_deref(), Some("comment"));
    assert_eq!(e.len(), 1);
    // 変更を渡しても同じ文書として続く
    let (t2, cs) = apply(&t, &[(0, 0, "/* ".to_string())]);
    let r = e.handle(lite(&t2, Some(cs))).expect("結果");
    let s2 = t2.to_string_lossless();
    assert_eq!(name_at(&s2, &r.spans, "fn").as_deref(), Some("comment"));
    assert_eq!(e.len(), 1);
    // 木の依頼に戻すと簡易の文書は捨てる
    e.handle(update(1, 2, "rust", &t, None)).expect("結果");
    assert_eq!(e.len(), 1);
    e.handle(SyntaxRequest::Close(DocId(1)));
    assert!(e.is_empty());
}

/// fuzz で見つかった例: Bash で、文法が ASCII でない文字の途中の位置を読みに来る。
#[test]
fn bash_reads_inside_multibyte_char() {
    let src = "\0\0sc\n\r\\\r\u{FFFD}>";
    let _ = colors("bash", src);
    let _ = colors("bash", "a\r\\\r日本語 {\n");
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 5_000,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Bash は ASCII でない文字を隠して解析するので、隠した文字と記号を並べても止まらず、
    /// 色の範囲は文字の境目にある。
    #[test]
    fn bash_masked_text_never_panics(
        parts in prop::collection::vec(
            prop::sample::select(&[
                "\0", "s", "c", "\n", "\r", "\\", "\u{FFFD}", ">", "<", "{", "}", "$", "'", "\"",
                "#", "日本", "é", " ", "(", ")", "=", ";", "`",
            ][..]),
            0..30,
        ),
    ) {
        let src: String = parts.concat();
        for s in colors("bash", &src) {
            prop_assert!(src.is_char_boundary(s.range.start) && src.is_char_boundary(s.range.end));
        }
    }
}

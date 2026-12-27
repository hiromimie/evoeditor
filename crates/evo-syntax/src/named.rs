//! 名前で定義と使っている所を見つける (04 §11.3.4、ADR-0104)。

use evo_core::jobs::{Symbol, SymbolKind};
use evo_core::name_range;
use evo_core::names::{case_matters, has_dashes};
use evo_text::Text;
use tree_sitter::Tree;

fn same(language: &str, a: &str, b: &str) -> bool {
    if case_matters(language) {
        a == b
    } else {
        a.to_lowercase() == b.to_lowercase()
    }
}

/// シンボルの名前の、最後の部分 (`A::b` の `b`、`$x` の `x`、`"k"` の `k`)。
fn last_part(name: &str) -> &str {
    let tail = name.rsplit([':', '\\', '.']).next().unwrap_or(name).trim();
    tail.trim_matches(['$', '#', '~', '"', '\'', '`', '&', '*'])
}

/// 名前が `name` のシンボルの、名前の位置。
pub(crate) fn definitions(language: &str, text: &Text, list: &[Symbol], name: &str) -> Vec<usize> {
    list.iter()
        // `impl` の見出しなどは、名前の定義ではない
        .filter(|s| s.kind != SymbolKind::Other)
        .filter_map(|s| {
            let part = last_part(&s.name);
            if !same(language, part, name) {
                return None;
            }
            // 空白をまとめた名前では位置がずれることがあるので、本文と合うときだけ進める
            let at = s.pos + (part.as_ptr() as usize - s.name.as_ptr() as usize);
            let fits = at + part.len() <= text.len_bytes()
                && text.is_char_boundary(at)
                && text.is_char_boundary(at + part.len())
                && text.slice_to_string(at..at + part.len()) == part;
            Some(if fits { at } else { s.pos })
        })
        .collect()
}

/// 名前の全体が `name` と同じ所。
pub(crate) fn uses(language: &str, text: &Text, tree: Option<&Tree>, name: &str) -> Vec<usize> {
    let dashes = has_dashes(language);
    let mut out = Vec::new();
    let mut check = |at: usize| {
        let whole = name_range(text, &[], at, dashes) == Some(at..at + name.len());
        if whole && !tree.is_some_and(|t| in_prose(t, at..at + name.len())) {
            out.push(at);
        }
    };
    // 名前に改行はないので、行ごとに探す
    for line in 0..text.len_lines() {
        let start = text.line_start(line);
        let s = text.slice_to_string(start..text.line_end(line));
        if case_matters(language) {
            s.match_indices(name).for_each(|(i, _)| check(start + i));
        } else {
            // 小文字にすると長さが変わる文字があるので、同じ長さの所を元の本文で比べる
            for (i, _) in s.char_indices() {
                if s.get(i..i + name.len())
                    .is_some_and(|x| same(language, x, name))
                {
                    check(start + i);
                }
            }
        }
    }
    out
}

/// 文字列かコメントの中か。文字列に埋め込んだ式の中の名前は、式の節になるので当たらない。
fn in_prose(tree: &Tree, r: std::ops::Range<usize>) -> bool {
    tree.root_node()
        .descendant_for_byte_range(r.start, r.end)
        .is_some_and(|n| {
            let k = n.kind();
            [
                "string",
                "comment",
                "heredoc",
                "char_literal",
                "character",
                "regex",
            ]
            .iter()
            .any(|x| k.contains(x))
                || matches!(k, "text" | "jsx_text")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;

    fn lines(language: &'static str, src: &str, name: &str, definitions: bool) -> Vec<usize> {
        let t = Text::from_str(src);
        let found = Engine::new()
            .named(language, &t, name, definitions)
            .unwrap_or_else(|| panic!("{language}: 規則がない"));
        for &at in &found {
            let s = t.slice_to_string(at..at + name.len());
            assert!(same(language, &s, name), "{language}: {s} ≠ {name}");
        }
        found.into_iter().map(|p| t.line_of(p)).collect()
    }

    /// 言語の一覧は、シンボルの規則のある言語と同じ。
    #[test]
    fn the_language_list_matches_the_rules() {
        for id in crate::grammar::LANGUAGES {
            assert_eq!(
                crate::symbols::supported(id),
                evo_core::names::LANGUAGES.contains(id),
                "{id}"
            );
        }
        assert!(
            evo_core::names::LANGUAGES
                .iter()
                .all(|l| crate::symbols::supported(l))
        );
    }

    #[test]
    fn definitions_and_uses_of_each_language() {
        for (id, src, name, defs, uses) in [
            (
                "rust",
                "// foo\nfn foo() {}\nimpl A { fn b() { foo(); } }\nlet s = \"foo\";\nfoo2();\n",
                "foo",
                vec![1],
                vec![1, 2],
            ),
            (
                "python",
                "class Foo:\n    pass\nx = Foo() # Foo\ny = f\"{Foo} Foo\"\n",
                "Foo",
                vec![0],
                vec![0, 2, 3],
            ),
            (
                "javascript",
                "const f = () => 1\n`f ${f()}`\nf()\n",
                "f",
                vec![0],
                vec![0, 1, 2],
            ),
            (
                "typescript",
                "interface I { go(): void }\nclass C implements I { go() {} }\nlet i: I\n",
                "go",
                vec![0, 1],
                vec![0, 1],
            ),
            (
                "tsx",
                "function App() { return <a>App</a> }\nlet x = <App/>\n",
                "App",
                vec![0],
                vec![0, 1],
            ),
            (
                "go",
                "package p\nfunc Run() {}\nfunc main() { Run() }\n",
                "Run",
                vec![1],
                vec![1, 2],
            ),
            (
                "java",
                "class A { void go() {} }\nclass B { void x(A a) { a.go(); } }\n",
                "go",
                vec![0],
                vec![0, 1],
            ),
            (
                "c",
                "int f(void) { return 0; }\nint g(void) { return f(); } /* f */\n",
                "f",
                vec![0],
                vec![0, 1],
            ),
            (
                "cpp",
                "class A { void m(); };\nvoid A::m() {}\nvoid t(A a) { a.m(); }\n",
                "m",
                vec![1],
                vec![0, 1, 2],
            ),
            (
                "csharp",
                "class A { int P { get; set; } }\nclass B { int Q(A a) { return a.P; } }\n",
                "P",
                vec![0],
                vec![0, 1],
            ),
            (
                "php",
                "<?php\nclass A { public $total = 1; }\necho $a->total; // total\n",
                "total",
                vec![1],
                vec![1, 2],
            ),
            (
                "powershell",
                "function Get-Thing { 1 }\nget-thing | Get-ThingMore\n# Get-Thing\n",
                "Get-Thing",
                vec![0],
                vec![0, 1],
            ),
            (
                "bash",
                "my-run() { echo 1; }\nmy-run\nmy-run-all\necho \"my-run\" # my-run\n",
                "my-run",
                vec![0],
                vec![0, 1],
            ),
        ] {
            assert_eq!(lines(id, src, name, true), defs, "{id} の定義");
            assert_eq!(lines(id, src, name, false), uses, "{id} の使っている所");
        }
    }
}

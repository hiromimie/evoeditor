//! 構文の木から文書のシンボルを作る (v0.6.14。04 §11.3.1、ADR-0094)。
//!
//! 規則は言語ごとに持つ。`@name` が名前、ほかの捕まえた名前が種類で、付いた節がシンボルの全体。
//! `@body` があれば、節の頭からその前までを名前にする (`impl` の見出しなど)。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use evo_core::jobs::{MAX_SYMBOLS, Symbol, SymbolKind};
use evo_text::Text;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Query, QueryCursor, Tree};

use crate::{ceil_boundary, floor_boundary, grammar};

/// C と C++ に共通の規則。
const C: &str = r#"
(struct_specifier name: (_) @name body: (_)) @struct
(union_specifier name: (_) @name body: (_)) @struct
(enum_specifier name: (_) @name body: (_)) @enum
(enumerator name: (_) @name) @enum-member
(type_definition declarator: (type_identifier) @name) @type
(preproc_function_def name: (_) @name) @macro
(function_definition declarator: (function_declarator declarator: (_) @name)) @function
(function_definition declarator: (pointer_declarator declarator: (function_declarator declarator: (_) @name))) @function
"#;

const CPP: &str = r#"
(class_specifier name: (_) @name body: (_)) @class
(namespace_definition name: (_) @name) @module
(alias_declaration name: (_) @name) @type
(function_definition declarator: (reference_declarator (function_declarator declarator: (_) @name))) @function
"#;

const CSHARP: &str = r#"
(namespace_declaration name: (_) @name) @module
(class_declaration name: (_) @name) @class
(struct_declaration name: (_) @name) @struct
(record_declaration name: (_) @name) @class
(interface_declaration name: (_) @name) @interface
(enum_declaration name: (_) @name) @enum
(enum_member_declaration name: (_) @name) @enum-member
(delegate_declaration name: (_) @name) @type
(constructor_declaration name: (_) @name) @method
(method_declaration name: (_) @name) @method
(local_function_statement name: (_) @name) @function
(property_declaration name: (_) @name) @field
"#;

const GO: &str = r#"
(type_spec name: (_) @name type: (struct_type)) @struct
(type_spec name: (_) @name type: (interface_type)) @interface
(type_spec name: (_) @name type: [(type_identifier) (qualified_type) (map_type) (slice_type) (array_type) (pointer_type) (function_type) (channel_type) (generic_type)]) @type
(type_alias name: (_) @name) @type
(function_declaration name: (_) @name) @function
(method_declaration name: (_) @name) @method
(source_file (const_declaration (const_spec name: (_) @name) @constant))
(source_file (var_declaration (var_spec name: (_) @name) @variable))
(source_file (var_declaration (var_spec_list (var_spec name: (_) @name) @variable)))
"#;

const JAVA: &str = r#"
(class_declaration name: (_) @name) @class
(record_declaration name: (_) @name) @class
(interface_declaration name: (_) @name) @interface
(annotation_type_declaration name: (_) @name) @interface
(enum_declaration name: (_) @name) @enum
(enum_constant name: (_) @name) @enum-member
(constructor_declaration name: (_) @name) @method
(method_declaration name: (_) @name) @method
(field_declaration declarator: (variable_declarator name: (_) @name)) @field
"#;

/// JavaScript と TypeScript に共通の規則。
const JS: &str = r#"
(class_declaration name: (_) @name) @class
(method_definition name: (_) @name) @method
(function_declaration name: (_) @name) @function
(generator_function_declaration name: (_) @name) @function
(variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @function
(pair key: (_) @name value: [(arrow_function) (function_expression)]) @function
(program (lexical_declaration (variable_declarator name: (identifier) @name value: [(string) (number) (true) (false) (null) (array) (object) (template_string) (call_expression) (new_expression)]) @constant))
(program (export_statement (lexical_declaration (variable_declarator name: (identifier) @name value: [(string) (number) (true) (false) (null) (array) (object) (template_string) (call_expression) (new_expression)]) @constant)))
"#;

const JS_FIELD: &str = r#"
(field_definition property: (_) @name value: [(arrow_function) (function_expression)]) @method
"#;

const TS: &str = r#"
(abstract_class_declaration name: (_) @name) @class
(interface_declaration name: (_) @name) @interface
(enum_declaration name: (_) @name) @enum
(type_alias_declaration name: (_) @name) @type
(internal_module name: (_) @name) @module
(module name: (_) @name) @module
(function_signature name: (_) @name) @function
(method_signature name: (_) @name) @method
(abstract_method_signature name: (_) @name) @method
(public_field_definition name: (_) @name value: [(arrow_function) (function_expression)]) @method
"#;

const PHP: &str = r#"
(namespace_definition name: (_) @name) @module
(class_declaration name: (_) @name) @class
(interface_declaration name: (_) @name) @interface
(trait_declaration name: (_) @name) @interface
(enum_declaration name: (_) @name) @enum
(enum_case name: (_) @name) @enum-member
(function_definition name: (_) @name) @function
(method_declaration name: (_) @name) @method
(property_declaration (property_element name: (_) @name)) @field
(const_declaration (const_element . (name) @name)) @constant
"#;

const POWERSHELL: &str = r#"
(function_statement (function_name) @name) @function
(class_statement . (simple_name) @name) @class
(class_method_definition (simple_name) @name) @method
(enum_statement . (simple_name) @name) @enum
"#;

const PYTHON: &str = r#"
(class_definition name: (_) @name) @class
(function_definition name: (_) @name) @function
(module (expression_statement (assignment left: (identifier) @name) @variable))
"#;

const RUST: &str = r#"
(mod_item name: (_) @name) @module
(struct_item name: (_) @name) @struct
(union_item name: (_) @name) @struct
(enum_item name: (_) @name) @enum
(enum_variant name: (_) @name) @enum-member
(trait_item name: (_) @name) @interface
(impl_item body: (_) @body) @other
(function_item name: (_) @name) @function
(function_signature_item name: (_) @name) @function
(macro_definition name: (_) @name) @macro
(type_item name: (_) @name) @type
(const_item name: (_) @name) @constant
(static_item name: (_) @name) @constant
"#;

const BASH: &str = "(function_definition name: (_) @name) @function";

fn rules(language: &str) -> Option<Vec<&'static str>> {
    Some(match language {
        "bash" => vec![BASH],
        "c" => vec![C],
        "cpp" => vec![C, CPP],
        "csharp" => vec![CSHARP],
        "go" => vec![GO],
        "java" => vec![JAVA],
        "javascript" => vec![JS, JS_FIELD],
        "php" => vec![PHP],
        "powershell" => vec![POWERSHELL],
        "python" => vec![PYTHON],
        "rust" => vec![RUST],
        "tsx" | "typescript" => vec![JS, TS],
        _ => return None,
    })
}

/// 規則の種類の名前から。
fn kind(name: &str) -> Option<SymbolKind> {
    use SymbolKind::*;
    [
        Module, Class, Struct, Enum, EnumMember, Interface, Function, Method, Field, Constant,
        Variable, Type, Macro, Other,
    ]
    .into_iter()
    .find(|k| k.name() == name)
}

/// 組み立てた規則 (言語ごとに1回だけ組み立てる)。規則がない言語は `None`。
fn query(language: &'static str) -> Option<&'static Query> {
    static CACHE: OnceLock<Mutex<HashMap<&'static str, Option<&'static Query>>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *cache.entry(language).or_insert_with(|| {
        let src = rules(language)?.join("\n");
        match Query::new(&grammar::config(language)?.language, &src) {
            // 言語の数だけなので、捨てずに持つ
            Ok(q) => Some(&*Box::leak(Box::new(q))),
            Err(e) => {
                log::error!("シンボルの規則が正しくない ({language}): {e}");
                None
            }
        }
    })
}

/// 規則のある言語か。
pub(crate) fn supported(language: &'static str) -> bool {
    query(language).is_some()
}

/// 木からシンボルを集める (文書の順)。
pub(crate) fn collect(
    cursor: &mut QueryCursor,
    language: &'static str,
    tree: &Tree,
    text: &Text,
) -> Vec<Symbol> {
    let Some(q) = query(language) else {
        return Vec::new();
    };
    let names = q.capture_names();
    let provider = |node: tree_sitter::Node<'_>| {
        let r = node.byte_range();
        text.chunks(floor_boundary(text, r.start)..ceil_boundary(text, r.end))
            .map(str::as_bytes)
    };
    let span =
        |r: std::ops::Range<usize>| floor_boundary(text, r.start)..ceil_boundary(text, r.end);
    cursor.set_byte_range(0..usize::MAX);
    let mut out: Vec<Symbol> = Vec::new();
    let mut matches = cursor.matches(q, tree.root_node(), provider);
    while let Some(m) = matches.next() {
        let (mut name, mut body, mut whole) = (None, None, None);
        for c in m.captures() {
            let r = span(c.node.byte_range());
            match names[c.index as usize] {
                "name" => name = Some(r),
                "body" => body = Some(r.start),
                k => whole = kind(k).map(|k| (k, r)),
            }
        }
        let Some((kind, range)) = whole else {
            continue;
        };
        let name = match (name, body) {
            (Some(n), _) => n,
            (None, Some(b)) => range.start..b,
            _ => continue,
        };
        let label = text.slice_to_string(name.clone());
        out.push(Symbol {
            // 複数の行にわたる名前は1行にする
            name: label.split_whitespace().collect::<Vec<_>>().join(" "),
            kind,
            depth: 0,
            pos: name.start,
            range,
        });
        if out.len() >= MAX_SYMBOLS {
            break;
        }
    }
    out.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.end), s.pos));
    out.dedup_by(|b, a| a.pos == b.pos);
    // 範囲の入れ子から深さを決める
    let mut open: Vec<usize> = Vec::new();
    for s in &mut out {
        while open.pop_if(|end| *end <= s.range.start).is_some() {}
        s.depth = open.len();
        open.push(s.range.end);
    }
    // クラスや型の中の関数はメソッドにする
    let kinds: Vec<(usize, SymbolKind)> = out.iter().map(|s| (s.depth, s.kind)).collect();
    for (i, s) in out.iter_mut().enumerate() {
        if s.kind == SymbolKind::Function
            && let Some((_, k)) = kinds[..i].iter().rev().find(|(d, _)| *d < s.depth)
            && matches!(
                k,
                SymbolKind::Class
                    | SymbolKind::Struct
                    | SymbolKind::Interface
                    | SymbolKind::Enum
                    | SymbolKind::Other
            )
        {
            s.kind = SymbolKind::Method;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;

    fn run(language: &'static str, src: &str) -> Vec<String> {
        let mut e = Engine::new();
        e.symbols(language, &Text::from_str(src))
            .unwrap_or_else(|| panic!("{language}: シンボルがない"))
            .into_iter()
            .map(|s| format!("{}{} {}", "-".repeat(s.depth), s.kind.name(), s.name))
            .collect()
    }

    #[test]
    fn every_rule_compiles() {
        for id in grammar::LANGUAGES {
            if let Some(r) = rules(id) {
                let c = grammar::config(id).unwrap();
                for part in r {
                    if let Err(e) = Query::new(&c.language, part) {
                        panic!("{id}: {e}");
                    }
                }
            }
        }
    }

    #[test]
    fn symbols_of_each_language() {
        for (id, src, want) in [
            (
                "rust",
                "struct A { x: i32 }\nimpl<T> Foo\n  for A {\n    fn b() {}\n}\nfn c() {}\nenum E { X }\nmacro_rules! m { () => {} }\n",
                vec![
                    "struct A",
                    "other impl<T> Foo for A",
                    "-method b",
                    "function c",
                    "enum E",
                    "-enum-member X",
                    "macro m",
                ],
            ),
            (
                "python",
                "X = 1\nclass A:\n    def b(self):\n        def c(): pass\ndef d(): pass\n",
                vec![
                    "variable X",
                    "class A",
                    "-method b",
                    "--function c",
                    "function d",
                ],
            ),
            (
                "typescript",
                "interface I { a(): void }\nexport class C { m() {} f = () => 1 }\nenum E { A }\nconst g = () => { }\ntype T = string\n",
                vec![
                    "interface I",
                    "-method a",
                    "class C",
                    "-method m",
                    "-method f",
                    "enum E",
                    "function g",
                    "type T",
                ],
            ),
            (
                "tsx",
                "function App() { return <a/> }\n",
                vec!["function App"],
            ),
            (
                "javascript",
                "class C { m() {} }\nfunction f() {}\nconst o = { g: () => 1 }\n",
                vec![
                    "class C",
                    "-method m",
                    "function f",
                    "constant o",
                    "-function g",
                ],
            ),
            (
                "go",
                "package p\ntype S struct {}\ntype I interface {}\ntype N int\nfunc (s S) M() {}\nfunc F() {}\nconst K = 1\nvar v = 2\n",
                vec![
                    "struct S",
                    "interface I",
                    "type N",
                    "method M",
                    "function F",
                    "constant K",
                    "variable v",
                ],
            ),
            (
                "java",
                "class A { int x; A() {} void m() {} enum E { P } }\nrecord R(int a) {}\n",
                vec![
                    "class A",
                    "-field x",
                    "-method A",
                    "-method m",
                    "-enum E",
                    "--enum-member P",
                    "class R",
                ],
            ),
            (
                "c",
                "struct S { int a; };\ntypedef int T;\nint *f(void) { return 0; }\nint g(void) { return 0; }\nenum E { X };\n",
                vec![
                    "struct S",
                    "type T",
                    "function f",
                    "function g",
                    "enum E",
                    "-enum-member X",
                ],
            ),
            (
                "cpp",
                "namespace n { class A { void m() {} }; }\nvoid A::x() {}\nint& r() { static int i; return i; }\n",
                vec![
                    "module n",
                    "-class A",
                    "--method m",
                    "function A::x",
                    "function r",
                ],
            ),
            (
                "csharp",
                "namespace N { class A { public A() {} int P { get; set; } void M() {} } enum E { X } }\n",
                vec![
                    "module N",
                    "-class A",
                    "--method A",
                    "--field P",
                    "--method M",
                    "-enum E",
                    "--enum-member X",
                ],
            ),
            (
                "php",
                "<?php\nnamespace App;\nclass A { public $x; function m() {} }\nfunction f() {}\nenum E { case P; }\n",
                vec![
                    "module App",
                    "class A",
                    "-field $x",
                    "-method m",
                    "function f",
                    "enum E",
                    "-enum-member P",
                ],
            ),
            (
                "powershell",
                "function Get-X { }\nclass A { [void] M() { } }\n",
                vec!["function Get-X", "class A", "-method M"],
            ),
            (
                "bash",
                "f() { :; }\nfunction 日本 { :; }\n",
                vec!["function f", "function 日本"],
            ),
        ] {
            assert_eq!(run(id, src), want, "{id}");
        }
        assert!(
            Engine::new()
                .symbols("json", &Text::from_str("{}"))
                .is_none()
        );
    }
}

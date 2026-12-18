//! 構文の色付けが任意のバイト列で panic しない (04 §9.4、09 §3)。
#![no_main]

use evo_core::jobs::{DocId, SyntaxRequest};
use evo_text::Text;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Some((&sel, rest)) = data.split_first() else {
        return;
    };
    let langs = evo_syntax::LANGUAGES;
    let lang = langs[sel as usize % langs.len()];
    let text = Text::from_str(&String::from_utf8_lossy(rest));
    let mut e = evo_syntax::Engine::new();
    let len = text.len_bytes();
    let _ = e.handle(SyntaxRequest::Update {
        doc: DocId(1),
        version: 1,
        language: lang,
        text,
        changes: None,
        range: 0..len,
    });
});

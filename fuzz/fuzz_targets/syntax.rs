//! 構文の色付けが任意のバイト列で panic しない (04 §9.4、09 §3)。
#![no_main]

use evo_core::jobs::{DocId, SyntaxRequest};
use evo_text::Text;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Some((&sel, rest)) = data.split_first() else {
        return;
    };
    let trees = evo_syntax::LANGUAGES;
    let lites = evo_syntax::LITE_LANGUAGES;
    let i = (sel >> 1) as usize % (trees.len() + lites.len());
    let lang = *trees.iter().chain(lites).nth(i).expect("範囲の中");
    // 下の 1 ビットで、木の色付けと簡易の色付け (04 §9.5) を選ぶ
    let lite = sel & 1 == 1 || i >= trees.len();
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
        lite,
    });
});

//! 編集操作の列と、端末への出力の制御文字 (09 §3、ADR-0031)。
#![no_main]

#[path = "../../bins/evoeditor/tests/harness/mod.rs"]
mod harness;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    harness::edit_ops(data);
});

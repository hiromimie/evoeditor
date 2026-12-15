//! 文字コードの判定と読み込みと保存の往復 (09 §3)。
#![no_main]

#[path = "../../bins/evoeditor/tests/harness/mod.rs"]
mod harness;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    harness::roundtrip(data);
});

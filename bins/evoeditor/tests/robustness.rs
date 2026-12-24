//! 頑健さの性質テスト。fuzz (fuzz/) と同じ検査を、任意のバイト列で回す (09 §2.1、§3)。

mod harness;

use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn roundtrip_any_bytes(data in proptest::collection::vec(any::<u8>(), 0..400)) {
        harness::roundtrip(&data);
    }

    #[test]
    fn roundtrip_japanese_like(s in "[ -~あ-んア-ン一-龠\r\n\t]{0,200}", enc in 0usize..4) {
        // 日本語の文字コードで書いたバイト列も、元に戻る
        let label = ["shift_jis", "euc-jp", "utf-8", "utf-16le"][enc];
        let e = encoding_from(label);
        let (bytes, _, unmappable) = e.encode(&s);
        prop_assume!(!unmappable);
        let mut data = bytes.into_owned();
        if label == "utf-16le" {
            // encoding_rs は UTF-16 へ書かないので自分で作る
            data = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
            data.splice(0..0, [0xff, 0xfe]);
        }
        harness::roundtrip(&data);
    }

    #[test]
    fn edit_ops_any_bytes(data in proptest::collection::vec(any::<u8>(), 0..300)) {
        harness::edit_ops(&data);
    }
}

/// 前に落ちた入力。低い端末で入力欄を開くと、画面の外の行に全角の文字を書いて落ちていた。
#[test]
fn edit_ops_found_inputs() {
    harness::edit_ops(&[
        5, 33, 0, 0, 0, 52, 0, 0, 3, 2, 0, 0, 176, 155, 120, 157, 97, 65, 162, 0, 0, 162, 172, 84,
        17, 2, 187,
    ]);
}

#[test]
fn small_screens() {
    harness::small_screens();
}

fn encoding_from(label: &str) -> &'static encoding_rs::Encoding {
    encoding_rs::Encoding::for_label(label.as_bytes()).expect("知っているラベル")
}

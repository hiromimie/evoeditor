//! Windows の実行ファイルにアイコンが入っているか (06 §7、ADR-0107)。
#![cfg(all(windows, target_env = "msvc"))]

/// 全部の大きさの絵と、その一覧が、実行ファイルの中にある。
#[test]
fn executable_has_every_icon_size() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_evoeditor")).expect("実行ファイルを読む");
    let ico = include_bytes!("../evoeditor.ico");
    // リソースは 4 バイトの境目に置かれる
    let has = |part: &[u8]| {
        (0..exe.len())
            .step_by(4)
            .any(|i| exe[i..].starts_with(part))
    };
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    assert_eq!(count, 9);

    let mut group = ico[..6].to_vec();
    for (entry, id) in ico[6..].as_chunks::<16>().0.iter().zip(1..=count) {
        let at = |i: usize| u32::from_le_bytes(entry[i..i + 4].try_into().unwrap()) as usize;
        assert!(has(&ico[at(12)..at(12) + at(8)]), "{id} 枚目の絵がない");
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    assert!(has(&group), "絵の一覧がない");
}

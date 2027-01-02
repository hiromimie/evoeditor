//! 頑健さの検査。性質テスト (tests/robustness.rs) と fuzz (fuzz/) で同じものを使う (09 §2.1、§3)。
//!
//! どちらも任意のバイト列を受け取る。fuzz は libFuzzer が、性質テストは proptest が作る。

#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use evo_app::ui::{Capabilities, Host};
use evo_app::{App, AppOptions, Settings};
use evo_platform::{Dirs, FileSystem, Key, KeyMods, MouseButton, MouseKind, TermEvent};
use evo_testkit::FakeFs;
use evo_tui::{CellMeasure, Frontend, Lang};

/// 本文の材料にする、扱いの難しい文字。
const CHARS: &str = "aZ \t\n\r日本ｱ○é\u{0301}\u{200d}👨🇯🇵\u{fe0f}\u{1b}\u{7}\u{0}\u{7f}\u{85}\u{9b}\
    \u{202e}\u{2066}\u{200b}\u{2028}\u{feff}\u{fffd}\u{e000}\u{10ffff}[];\\(*.+?|^$";

fn pick(b: u8) -> char {
    let n = CHARS.chars().count();
    CHARS.chars().nth(b as usize % n).unwrap_or('a')
}

/// 読み込んで、何も変えずに保存すると元のバイト列に戻る (09 §2.1、04 §4)。
/// 読めないもの、往復できない文字があって読み取り専用になるものは対象外。
pub fn roundtrip(data: &[u8]) {
    let fs = FakeFs::new();
    fs.mkdir("C:/w");
    fs.mkdir("C:/m");
    let path = Path::new("C:/w/f.txt");
    fs.put(path, data);
    let Ok(l) = evo_app::load::load_simple(&fs, path, None) else {
        return;
    };
    if !l.is_faithful() {
        return;
    }
    let req = evo_app::SaveRequest {
        path: path.to_path_buf(),
        text: l.text,
        encoding: l.encoding,
        bom: l.bom,
        record: Some(l.record),
        overwrite_external: false,
        recreate_missing: false,
        clear_readonly: false,
        replace_existing: false,
        history: None,
    };
    if evo_app::save::save(&fs, &req, Path::new("C:/m")).is_err() {
        panic!("何も変えていない文書の保存に失敗した");
    }
    assert_eq!(
        fs.get(path).expect("ファイルがある"),
        data,
        "往復でバイト列が変わった ({:?})",
        req.encoding
    );
}

/// 端末への出力に、描画の列のほかの制御文字がないか。
fn assert_clean(out: &str) {
    let mut it = out.chars().peekable();
    while let Some(c) = it.next() {
        let u = c as u32;
        if c == '\u{1b}' {
            assert_eq!(it.peek(), Some(&'['), "ESC の後が CSI でない: {out:?}");
            continue;
        }
        assert!(
            !(u < 0x20 || u == 0x7f || (0x80..0xa0).contains(&u)),
            "制御文字 U+{u:04X} が端末へ出た"
        );
        assert!(
            !matches!(u, 0x202a..=0x202e | 0x2066..=0x2069 | 0x200e | 0x200f | 0x061c),
            "双方向テキストの制御文字 U+{u:04X} が端末へ出た"
        );
    }
}

/// 空の文書を開いたアプリ。
fn new_app() -> App {
    let fs = Arc::new(FakeFs::new());
    fs.mkdir("C:/app/evoeditor-config");
    fs.mkdir("C:/local");
    let dyn_fs: Arc<dyn FileSystem> = fs;
    let dirs = Dirs::at("C:/app/evoeditor-config", "C:/local");
    evo_app::prepare_dirs(dyn_fs.as_ref(), &dirs);
    let mut app = App::new(AppOptions {
        product: evo_app::Product::for_test(),
        fs: dyn_fs,
        dirs,
        settings: Settings::default(),
        binds: Vec::new(),
        warnings: Vec::new(),
        capabilities: Capabilities::default(),
        clock: Box::new(Instant::now),
        layout: None,
        commands: Vec::new(),
    });
    app.disable_job_threads();
    app
}

/// とても小さい端末で、既定のキーの画面 (入力欄、パレット、メニューなど) をどれも開き、全角の
/// 文字を入れる。panic しないことを確かめる。
pub fn small_screens() {
    let none = KeyMods::default();
    let shift = KeyMods {
        shift: true,
        ..none
    };
    let mut keys: Vec<Vec<(Key, KeyMods)>> = Vec::new();
    for c in 'a'..='z' {
        // Ctrl+Q は終わるので除く
        if c != 'q' {
            keys.push(vec![(Key::Char(c), KeyMods::CTRL)]);
        }
        for (c, m) in [(c, none), (c.to_ascii_uppercase(), shift)] {
            keys.push(vec![(Key::Char('k'), KeyMods::CTRL), (Key::Char(c), m)]);
        }
    }
    keys.extend((1..=12).map(|n| vec![(Key::F(n), none)]));
    for h in 1..=3 {
        for w in [5, 60] {
            for seq in &keys {
                let mut app = new_app();
                let mut fe = Frontend::new(Lang::Ja, CellMeasure::default(), w, h);
                assert_clean(&fe.render(&mut app));
                let mut evs: Vec<TermEvent> = seq
                    .iter()
                    .map(|(k, m)| TermEvent::Key(k.clone(), *m))
                    .collect();
                evs.push(TermEvent::Paste("日本語の文字".into()));
                evs.push(TermEvent::Key(Key::Down, none));
                evs.push(TermEvent::Key(Key::Enter, none));
                for e in evs {
                    let out = fe.map_input(e);
                    let _ = app.handle(out);
                    assert_clean(&fe.render(&mut app));
                }
            }
        }
    }
}

/// 端末のフロントエンドとアプリをつないで、バイト列を操作の列として流す。
/// panic しないこと、端末への出力に制御文字が出ないこと、undo をすべてすると空に戻ることを確かめる。
pub fn edit_ops(data: &[u8]) {
    let mut app = new_app();
    let mut fe = Frontend::new(Lang::Ja, CellMeasure::default(), 40, 12);
    let (mut w, mut h) = (40u16, 12u16);
    let none = KeyMods::default();
    let ctrl = KeyMods::CTRL;
    let mut i = 0;
    let next = |i: &mut usize| -> u8 {
        let b = data.get(*i).copied().unwrap_or(0);
        *i += 1;
        b
    };
    let mut steps = 0;
    assert_clean(&fe.render(&mut app));
    while i < data.len() && steps < 200 {
        steps += 1;
        let op = next(&mut i);
        let evs: Vec<TermEvent> = match op % 10 {
            0 => vec![TermEvent::Key(Key::Char(pick(next(&mut i))), none)],
            1 => {
                let n = next(&mut i) % 24;
                let s: String = (0..n).map(|_| pick(next(&mut i))).collect();
                vec![TermEvent::Paste(s)]
            }
            2 => {
                let k = match next(&mut i) % 10 {
                    0 => Key::Left,
                    1 => Key::Right,
                    2 => Key::Up,
                    3 => Key::Down,
                    4 => Key::Home,
                    5 => Key::End,
                    6 => Key::Backspace,
                    7 => Key::Delete,
                    8 => Key::Enter,
                    _ => Key::Tab,
                };
                let m = next(&mut i);
                let mods = KeyMods {
                    shift: m & 1 != 0,
                    ctrl: m & 2 != 0,
                    alt: false,
                };
                vec![TermEvent::Key(k, mods)]
            }
            3 => vec![TermEvent::Key(Key::Char('z'), ctrl)],
            4 => vec![TermEvent::Key(Key::Char('y'), ctrl)],
            5 => {
                let n = next(&mut i) % 6;
                let mut v = vec![TermEvent::Key(Key::Char('f'), ctrl)];
                v.extend((0..n).map(|_| TermEvent::Key(Key::Char(pick(next(&mut i))), none)));
                v.push(TermEvent::Key(Key::Enter, none));
                v.push(TermEvent::Key(Key::Esc, none));
                v.push(TermEvent::Key(Key::Esc, none));
                v
            }
            6 => {
                w = 5 + u16::from(next(&mut i)) % 100;
                h = 2 + u16::from(next(&mut i)) % 40;
                vec![TermEvent::Resize(w, h)]
            }
            7 => {
                let col = u16::from(next(&mut i)) % w;
                let row = u16::from(next(&mut i)) % h;
                let ev = |kind| TermEvent::Mouse {
                    kind,
                    button: MouseButton::Left,
                    mods: none,
                    col,
                    row,
                };
                vec![
                    ev(MouseKind::Press),
                    ev(MouseKind::Drag),
                    ev(MouseKind::Release),
                ]
            }
            8 => vec![
                TermEvent::Key(Key::Char('a'), ctrl),
                TermEvent::Key(Key::Char(pick(next(&mut i))), none),
            ],
            _ => {
                let k = if next(&mut i) % 2 == 0 { 10 } else { 1 };
                vec![
                    TermEvent::Key(Key::F(k), none),
                    TermEvent::Key(Key::Down, none),
                    TermEvent::Key(Key::Esc, none),
                ]
            }
        };
        let mut out = Vec::new();
        for e in evs {
            out.extend(fe.map_input(e));
        }
        let _ = app.handle(out);
        assert_clean(&fe.render(&mut app));
    }
    // undo をすべてすると空の文書に戻る
    for _ in 0..(steps * 30 + 10) {
        let mut out = fe.map_input(TermEvent::Key(Key::Char('z'), ctrl));
        out.extend(fe.map_input(TermEvent::Key(Key::Esc, none)));
        let _ = app.handle(out);
    }
    assert_clean(&fe.render(&mut app));
    let core = app.core();
    let text = core
        .document(core.main_document())
        .expect("主の文書がある")
        .text
        .to_string_lossless();
    assert_eq!(text, "", "undo をすべてしても空に戻らない");
}

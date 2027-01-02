//! 子のメニュー、画面の側の操作、欄の中を押す (05 §2.22、§2.23、ADR-0117)。

use std::time::Duration;

use evo_core::CoreEffect;
use evo_core::commands::{Context, Keymap, UserBinding};
use evo_core::jobs::JobKind;
use evo_core::menu::{FrontCommand, MenuGroupId, MenuPlace};
use evo_core::settings::Settings;
use evo_ui::{Effect, Event, KeyCode, MenuModel, Modifiers, PaletteModel, PointerKind, Value};

mod common;
use common::{H, job_of};

fn press(h: &mut H, code: KeyCode) {
    h.key(code, Modifiers::NONE);
}

fn menu(h: &H) -> MenuModel {
    h.core.shell().menu.expect("メニュー")
}

/// 選んでいる親と子の番号。
fn at(h: &H) -> (usize, usize, Option<Option<usize>>) {
    let m = menu(h);
    (m.open, m.selected, m.child.map(|c| c.selected))
}

fn index(i: usize, child: Option<usize>) -> Value {
    let int = |i: usize| Value::Int(i as i64);
    let mut v = vec![("index", int(i))];
    v.extend(child.map(|c| ("child", int(c))));
    Value::object(v)
}

/// 見出しの中の、子のある最初の項目。
fn first_sub(h: &H, group: usize) -> usize {
    let g = &menu(h).groups[group];
    g.items.iter().position(|i| !i.items.is_empty()).unwrap()
}

#[test]
fn every_item_is_reached_with_the_keyboard() {
    let mut h = H::new();
    press(&mut h, KeyCode::F(10));
    let groups = menu(&h).groups;
    for (g, group) in groups.iter().enumerate() {
        for (i, item) in group.items.iter().enumerate() {
            assert_eq!(at(&h), (g, i, None));
            if item.items.is_empty() {
                assert!(!item.command.is_empty());
            } else {
                assert!(item.command.is_empty() && item.key.is_none());
                press(&mut h, KeyCode::Right);
                for c in 0..item.items.len() {
                    assert_eq!(at(&h), (g, i, Some(Some(c))));
                    press(&mut h, KeyCode::Down);
                }
                // 端を越えると、子の中で回る
                assert_eq!(at(&h), (g, i, Some(Some(0))));
                press(&mut h, KeyCode::Left);
            }
            press(&mut h, KeyCode::Down);
        }
        // 子のない項目の → は、次の見出し
        assert!(group.items[0].items.is_empty());
        press(&mut h, KeyCode::Right);
    }
    assert_eq!(at(&h), (0, 0, None));
}

#[test]
fn escape_goes_back_one_step() {
    let mut h = H::new();
    press(&mut h, KeyCode::F(10));
    let sub = first_sub(&h, 0);
    for _ in 0..sub {
        press(&mut h, KeyCode::Down);
    }
    press(&mut h, KeyCode::Enter);
    assert_eq!(at(&h), (0, sub, Some(Some(0))));
    press(&mut h, KeyCode::Esc);
    assert_eq!(at(&h), (0, sub, None));
    // 子の中の → は次の見出し、頭文字はその見出しへ
    press(&mut h, KeyCode::Right);
    press(&mut h, KeyCode::Right);
    assert_eq!(at(&h), (1, 0, None));
    press(&mut h, KeyCode::Char('f'));
    assert_eq!(at(&h), (0, 0, None));
    press(&mut h, KeyCode::Esc);
    assert!(h.core.shell().menu.is_none());
    // F10 は、子の中からでも全部閉じる
    press(&mut h, KeyCode::F(10));
    h.cmd_args("menu.accept", index(sub, None));
    press(&mut h, KeyCode::F(10));
    assert!(h.core.shell().menu.is_none());
}

#[test]
fn the_mouse_picks_by_number() {
    let mut h = H::opened(Settings::default(), "a.txt", "abc\n");
    h.select(&[(0, 3)]);
    h.cmd_args("menu.open", index(1, None));
    let m = menu(&h);
    let (i, item) = (m.groups[1].items.iter().enumerate())
        .find(|(_, i)| i.items.iter().any(|c| c.command == "edit.to_uppercase"))
        .unwrap();
    // 選ぶだけなら動かさない。子は見せるだけで、キーは親に届く
    h.cmd_args("menu.select", index(i, None));
    assert_eq!(at(&h), (1, i, Some(None)));
    press(&mut h, KeyCode::Down);
    assert_eq!(at(&h), (1, i + 1, None));
    h.cmd_args("menu.select", index(i, None));
    press(&mut h, KeyCode::Right);
    assert_eq!(at(&h), (1, i, Some(Some(0))));
    let c = (item.items.iter())
        .position(|c| c.command == "edit.to_uppercase")
        .unwrap();
    h.cmd_args("menu.select", index(i, Some(c)));
    assert_eq!(at(&h), (1, i, Some(Some(c))));
    assert_eq!(h.text(), "abc\n");
    h.cmd_args("menu.accept", index(i, Some(c)));
    assert!(h.core.shell().menu.is_none());
    assert_eq!(h.text(), "ABC\n");
    // 大きすぎる番号は、終わりの項目にする
    h.cmd_args("menu.open", index(1, None));
    h.cmd_args("menu.select", index(99, Some(99)));
    assert_eq!(menu(&h).selected, m.groups[1].items.len() - 1);
}

fn palette(h: &H) -> PaletteModel {
    h.core.shell().palette.expect("操作の一覧")
}

#[test]
fn the_list_of_actions_has_submenus() {
    let mut h = H::opened(Settings::default(), "a.txt", "abc\n");
    h.key(KeyCode::F(10), Modifiers::SHIFT);
    let p = palette(&h);
    assert!(p.actions && p.child.is_none());
    let sub = p.items.iter().position(|i| !i.items.is_empty()).unwrap();
    assert!(p.items.iter().skip(1).any(|i| i.separator));
    h.cmd_args("palette.select", index(sub, None));
    assert_eq!(palette(&h).child.map(|c| c.selected), Some(None));
    press(&mut h, KeyCode::Right);
    press(&mut h, KeyCode::Up);
    let last = p.items[sub].items.len() - 1;
    assert_eq!(palette(&h).child.map(|c| c.selected), Some(Some(last)));
    press(&mut h, KeyCode::Esc);
    assert_eq!((palette(&h).selected, palette(&h).child), (sub, None));
    // 打つと、子の中も並べて絞り込む
    press(&mut h, KeyCode::Right);
    h.typ("h");
    let found = palette(&h);
    assert!(found.child.is_none());
    assert!(
        found
            .items
            .iter()
            .all(|i| i.items.is_empty() && !i.separator)
    );
    press(&mut h, KeyCode::Backspace);
    assert_eq!(palette(&h).items, p.items);
    press(&mut h, KeyCode::Esc);
    assert!(h.core.shell().palette.is_none());
    // 子の項目を動かす
    h.key(KeyCode::F(10), Modifiers::SHIFT);
    let c = (p.items[sub].items.iter())
        .position(|i| i.command == "diff.with_file")
        .unwrap();
    h.cmd_args("palette.accept", index(sub, Some(c)));
    let shell = h.core.shell();
    assert!(shell.palette.is_none() && shell.input.is_some());
    // いつものパレットには、子も区切り線もない
    press(&mut h, KeyCode::Esc);
    h.cmd("palette.open");
    let p = palette(&h);
    assert!(!p.actions && p.items.iter().all(|i| i.items.is_empty() && !i.separator));
}

fn front() -> Vec<FrontCommand> {
    vec![FrontCommand {
        id: "x.view.big_text".into(),
        menu: Some(MenuPlace {
            group: MenuGroupId::View,
            sub: None,
            before: None,
        }),
        keys: vec![
            ("ctrl+=".into(), Context::Editor),
            // もう使っているキーは替えない
            ("ctrl+s".into(), Context::Editor),
        ],
    }]
}

fn ran(out: &[CoreEffect]) -> usize {
    (out.iter())
        .filter(|e| matches!(e, CoreEffect::Ui(Effect::Command(id)) if id == "x.view.big_text"))
        .count()
}

#[test]
fn a_front_end_runs_its_own_commands() {
    let mut h = H::new();
    h.core.add_front_commands(front());
    let mut keys = Keymap::defaults();
    assert_eq!(keys.add_front(&front()), ["key=ctrl+s"]);
    h.core.set_keymap(keys.clone());
    assert_eq!(ran(&h.key(KeyCode::Char('='), Modifiers::CTRL)), 1);
    // メニューの決めた所に、キーといっしょに出る
    h.cmd_args("menu.open", index(3, None));
    let item = menu(&h).groups[3].items.last().unwrap().clone();
    assert_eq!(item.label.id, "cmd-x-view-big-text");
    assert_eq!(item.key.as_deref(), Some("Ctrl+="));
    press(&mut h, KeyCode::Up);
    assert_eq!(ran(&h.key(KeyCode::Enter, Modifiers::NONE)), 1);
    // パレットとキーの一覧
    h.cmd("palette.open");
    h.typ("big_text");
    assert_eq!(ran(&h.key(KeyCode::Enter, Modifiers::NONE)), 1);
    h.cmd("help.show");
    let help = h.core.shell().help.expect("ヘルプ");
    assert!(help.rows.iter().any(|r| r.command == "x.view.big_text"));
    // 利用者の割り当てで、外して、替えられる
    let bind = |key: &str, command: &str| UserBinding {
        key: key.into(),
        command: command.into(),
        when: None,
        args: Value::Null,
        os: Vec::new(),
    };
    let binds = [bind("ctrl+=", ""), bind("f9", "x.view.big_text")];
    assert!(keys.apply_user(h.core.registry(), &binds).is_empty());
    let mut h = H::new();
    h.core.add_front_commands(front());
    h.core.set_keymap(keys);
    assert_eq!(ran(&h.key(KeyCode::Char('='), Modifiers::CTRL)), 0);
    assert_eq!(ran(&h.key(KeyCode::F(9), Modifiers::NONE)), 1);
}

fn click(h: &mut H, kind: PointerKind, field: usize, pos: usize, mods: Modifiers) {
    h.ui(Event::FieldPointer {
        kind,
        field,
        pos,
        mods,
    });
}

/// 打てる欄と、カーソルか選択の範囲 (出している文字列のバイト)。
fn field(h: &H) -> (usize, std::ops::Range<usize>, usize) {
    let i = h.core.shell().input.expect("入力欄");
    let f = &i.fields[i.active];
    let sel = f.selection.clone().unwrap_or(f.cursor..f.cursor);
    (i.active, sel, f.cursor)
}

#[test]
fn clicks_inside_a_field_move_the_cursor() {
    use PointerKind::{Drag, Press};
    let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);
    let mut h = H::opened(Settings::default(), "a.txt", "x\n");
    let args = Value::object([
        ("query", Value::from("日本 ab\tc")),
        ("replacement", Value::from("new text")),
    ]);
    h.cmd_args("search.replace", args);
    // 出している形は `日本 ab^Ic`。文字の途中は、その文字の前
    for (pos, want) in [(0, 0), (3, 3), (4, 3), (9, 9), (10, 9), (11, 11), (99, 12)] {
        click(&mut h, Press, 0, pos, none);
        assert_eq!(field(&h), (0, want..want, want), "{pos}");
        h.now += Duration::from_secs(1);
    }
    // 引く、Shift で伸ばす
    click(&mut h, Press, 0, 3, none);
    click(&mut h, Drag, 0, 8, none);
    assert_eq!(field(&h), (0, 3..8, 8));
    click(&mut h, Drag, 0, 0, none);
    assert_eq!(field(&h), (0, 0..3, 0));
    h.now += Duration::from_secs(1);
    click(&mut h, Press, 0, 9, shift);
    assert_eq!(field(&h).1, 3..9);
    click(&mut h, Drag, 0, 12, shift);
    assert_eq!(field(&h).1, 3..12);
    // ほかの欄を押すと、そちらへ移る。2回で語、3回で全部
    click(&mut h, Press, 1, 5, none);
    assert_eq!(field(&h), (1, 5..5, 5));
    click(&mut h, Press, 1, 5, none);
    assert_eq!(field(&h).1, 4..8);
    click(&mut h, Drag, 1, 1, none);
    assert_eq!(field(&h), (1, 0..8, 0));
    click(&mut h, Press, 1, 5, none);
    assert_eq!(field(&h).1, 0..8);
    // ない欄と、引き始めていない欄は何もしない
    click(&mut h, Press, 7, 0, none);
    click(&mut h, Drag, 0, 0, none);
    assert_eq!(field(&h).1, 0..8);
    press(&mut h, KeyCode::Esc);
    // 本文の区画にいるときは届かない
    click(&mut h, Press, 0, 0, none);
    // パレットの欄
    h.cmd("palette.open");
    h.typ("save");
    click(&mut h, Press, 0, 2, none);
    h.typ("x");
    assert_eq!(palette(&h).query, "saxve");
}

/// OS の画面で選んだパスで決める。
#[test]
fn input_accept_takes_the_texts() {
    let mut h = H::opened(Settings::default(), "a.txt", "x\n");
    let path = common::path("b.txt").to_string_lossy().into_owned();
    for replace in [false, true] {
        h.cmd("file.save_as");
        let args = Value::object([
            ("texts", Value::Array(vec![path.as_str().into()])),
            ("replace", Value::Bool(replace)),
        ]);
        let out = h.cmd_args("input.accept", args);
        let job = job_of(&out, |k| matches!(k, JobKind::Save(_))).expect("保存");
        let JobKind::Save(r) = &job.kind else {
            unreachable!()
        };
        assert_eq!(r.path, common::path("b.txt"));
        assert_eq!(r.replace_existing, replace);
        assert!(h.core.shell().input.is_none());
        h = H::opened(Settings::default(), "a.txt", "x\n");
    }
}

/// 今の一致だけの置換は、どの欄にいてもできる。
#[test]
fn replace_one_works_from_either_field() {
    let mut h = H::opened(Settings::default(), "a.txt", "ab ab ab\n");
    let args = Value::object([
        ("query", Value::from("ab")),
        ("replacement", Value::from("X")),
    ]);
    h.cmd_args("search.replace", args);
    h.cmd("search.replace_one");
    assert_eq!(h.text(), "X ab ab\n");
    h.cmd("search.replace_one");
    assert_eq!(h.text(), "X X ab\n");
    assert!(h.core.shell().input.is_some());
}

/// 検索と置換を切り替えても、打った語は残る。
#[test]
fn switching_to_replace_keeps_the_typed_text() {
    let mut h = H::opened(Settings::default(), "a.txt", "word ab\n");
    h.cmd("search.find");
    h.typ("zz");
    let typed = |h: &H| h.core.shell().input.expect("欄").fields[0].text.clone();
    for id in ["search.replace", "search.find"] {
        h.cmd(id);
        assert_eq!(typed(&h), "zz", "{id}");
    }
    // 欄の中からも、本文と同じキーで切り替わる
    for (key, fields) in [('h', 2), ('f', 1)] {
        h.key(KeyCode::Char(key), Modifiers::CTRL);
        let input = h.core.shell().input.expect("欄");
        // 探す語はもうあるので、置換後の欄へ移る
        assert_eq!((input.fields.len(), input.active), (fields, fields - 1));
        assert_eq!(typed(&h), "zz");
    }
    press(&mut h, KeyCode::Esc);
    h.cmd("search.find");
    assert_ne!(typed(&h), "zz");
    press(&mut h, KeyCode::Esc);
    // ほかの入力では、打ちかけの文字を消さない
    h.cmd("cursor.goto_line");
    h.typ("12");
    for key in ['h', 'f'] {
        h.key(KeyCode::Char(key), Modifiers::CTRL);
        assert_eq!(typed(&h), "12");
    }
}

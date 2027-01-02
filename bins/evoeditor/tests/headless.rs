//! 端末なしで、アプリと TUI の描画と入力をつないで確かめる (09 §2 の画面の試験)。

use std::sync::Arc;
use std::time::Instant;

use evo_app::ui::{Capabilities, Host};
use evo_app::{App, AppOptions, Settings};
use evo_platform::{Dirs, FileSystem, Key, KeyMods, MouseButton, MouseKind, TermEvent};
use evo_testkit::FakeFs;
use evo_tui::screen::CursorState;
use evo_tui::{CellMeasure, Frontend, Lang};

struct Harness {
    app: App,
    fe: Frontend,
    fs: Arc<FakeFs>,
}

impl Harness {
    /// 本物のファイルシステムを使う (Git の試験。設定の場所は `base` の下)。
    fn os(base: &std::path::Path, w: u16, h: u16) -> Self {
        let dyn_fs: Arc<dyn FileSystem> = Arc::new(evo_platform::OsFs::new());
        let dirs = Dirs::at(base.join("config"), base.join("local"));
        evo_app::prepare_dirs(dyn_fs.as_ref(), &dirs);
        // Git の試験は、信頼したフォルダで行う (v0.5。信頼しなければ git を動かさない)
        let base_abs = std::path::absolute(base).unwrap();
        std::fs::write(
            base.join("config").join(evo_app::config::TRUST_FILE),
            evo_app::config::trust_toml(&[base_abs]),
        )
        .unwrap();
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
        app.set_language(&evo_tui::Translator::new(Lang::Ja));
        let fe = Frontend::new(Lang::Ja, CellMeasure::default(), w, h);
        let mut hs = Self {
            app,
            fe,
            fs: Arc::new(FakeFs::new()),
        };
        hs.render();
        hs
    }

    fn new(lang: Lang, w: u16, h: u16) -> Self {
        let fs = Arc::new(FakeFs::new());
        fs.mkdir("C:\\app\\evoeditor-config");
        fs.mkdir("C:\\local");
        fs.mkdir("C:\\work");
        Self::with_fs(lang, w, h, fs)
    }

    /// 同じファイルシステムで起動し直す (セッションの試験)。
    fn with_fs(lang: Lang, w: u16, h: u16, fs: Arc<FakeFs>) -> Self {
        let dyn_fs: Arc<dyn FileSystem> = fs.clone();
        let dirs = Dirs::at("C:\\app\\evoeditor-config", "C:\\local");
        evo_app::prepare_dirs(dyn_fs.as_ref(), &dirs);
        let mut app = App::new(AppOptions {
            product: evo_app::Product::for_test(),
            fs: dyn_fs,
            dirs,
            // 表示の言語は、実行ファイルと同じく Core にも伝える
            settings: Settings {
                ui_language: match lang {
                    Lang::Ja => evo_app::UiLanguage::Ja,
                    _ => evo_app::UiLanguage::En,
                },
                // 新しい文書の改行は Windows の既定 (CRLF) にそろえる (既定は OS で違う。ADR-0066)
                eol_default: evo_app::config::parse_config("[editor]\neol_default = \"crlf\"\n")
                    .0
                    .eol_default,
                ..Settings::default()
            },
            binds: Vec::new(),
            warnings: Vec::new(),
            capabilities: Capabilities::default(),
            clock: Box::new(Instant::now),
            layout: None,
            commands: Vec::new(),
        });
        app.disable_job_threads();
        app.set_language(&evo_tui::Translator::new(lang));
        let fe = Frontend::new(lang, CellMeasure::default(), w, h);
        let mut hs = Self { app, fe, fs };
        hs.render();
        hs
    }

    fn send(&mut self, evs: Vec<TermEvent>) {
        let mut out = Vec::new();
        for e in evs {
            out.extend(self.fe.map_input(e));
        }
        let _ = self.app.handle(out);
        self.render();
    }

    fn key(&mut self, k: Key, m: KeyMods) {
        self.send(vec![TermEvent::Key(k, m)]);
    }

    fn typ(&mut self, s: &str) {
        let evs = s
            .chars()
            .map(|c| TermEvent::Key(Key::Char(c), KeyMods::default()))
            .collect();
        self.send(evs);
    }

    fn render(&mut self) -> String {
        self.fe.render(&mut self.app)
    }

    fn row(&self, y: u16) -> String {
        self.fe.screen().unwrap().row_text(y)
    }

    fn all(&self) -> String {
        let s = self.fe.screen().unwrap();
        (0..s.height)
            .map(|y| s.row_text(y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn cursor(&self) -> CursorState {
        self.fe.screen().unwrap().cursor
    }
}

#[test]
fn typing_japanese_shows_text_and_cursor() {
    let mut h = Harness::new(Lang::Ja, 40, 8);
    h.typ("日本語abc");
    let row = h.row(0);
    assert!(row.contains("1  日本語abc"), "{row:?}");
    // 行番号の欄は 1 桁 + 2 = 3 列。日本語 3 文字 (6 列) と abc (3 列) の後ろ
    assert_eq!(h.cursor(), CursorState::Bar(3 + 9, 0));
    let status = h.row(7);
    assert!(status.contains("新規"), "{status:?}");
    assert!(status.contains("1 行 7 列"), "{status:?}");
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Left, KeyMods::default());
    assert_eq!(h.cursor(), CursorState::Bar(3 + 4, 0));
}

#[test]
fn control_chars_are_not_written_raw() {
    let mut h = Harness::new(Lang::En, 40, 6);
    h.send(vec![TermEvent::Paste("a\u{1b}[31mb\u{202e}c".into())]);
    let out = {
        h.fe.invalidate();
        h.render()
    };
    // 本文の ESC は記号に置き換わる。出力の ESC は描画の列だけ
    for part in out.split('\u{1b}').skip(1) {
        assert!(
            part.starts_with('[') || part.is_empty(),
            "unexpected escape: {part:?}"
        );
    }
    assert!(!out.contains('\u{202e}'));
    assert!(h.row(0).contains('a'), "{}", h.row(0));
}

/// コアが求める文言 (コマンドの名前と分類など) は、どれも日本語と英語にある。
#[test]
fn every_label_is_translated() {
    for lang in [Lang::Ja, Lang::En] {
        let h = Harness::new(lang, 40, 8);
        let tr = evo_tui::Translator::new(lang);
        let missing: Vec<_> = h
            .app
            .label_ids()
            .into_iter()
            .filter(|id| tr.id(id) == *id)
            .collect();
        assert!(missing.is_empty(), "{lang:?}: {missing:?}");
    }
}

#[test]
fn menu_and_help_are_drawn_from_registry() {
    let mut h = Harness::new(Lang::Ja, 60, 20);
    h.key(Key::F(10), KeyMods::default());
    let top = h.row(0);
    assert!(
        top.contains("ファイル") && top.contains("ヘルプ"),
        "{top:?}"
    );
    assert!(h.all().contains("保存"), "{}", h.all());
    h.key(Key::Esc, KeyMods::default());
    // ヘルプは Ctrl+K H (F1 はパレット。ADR-0078)
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Char('h'), KeyMods::default());
    let all = h.all();
    assert!(all.contains("キーの一覧"), "{all}");
    assert!(all.contains("ctrl+s") || all.contains("Ctrl+S"), "{all}");
}

/// どの広さでも、子のメニューの項目が全部、画面の中に読める形で出る (ADR-0117)。
#[test]
fn every_submenu_fits_on_the_screen() {
    let tr = evo_tui::Translator::new(Lang::Ja);
    for (w, rows) in [(80, 24), (40, 24)] {
        let mut h = Harness::new(Lang::Ja, w, rows);
        h.key(Key::F(10), KeyMods::default());
        let menu = h.app.shell().menu.unwrap();
        for g in &menu.groups {
            for item in &g.items {
                if !item.items.is_empty() {
                    h.key(Key::Enter, KeyMods::default());
                    let all = h.all();
                    if std::env::var_os("EVO_SHOW").is_some() {
                        eprintln!("{all}\n");
                    }
                    for sub in &item.items {
                        let label = tr.tr(&sub.label);
                        assert!(all.contains(&label), "{w} {label}:\n{all}");
                    }
                    // とても狭い画面では、親の行に重なることがある
                    let parent = tr.tr(&item.label);
                    assert!(w < 80 || all.contains(&parent), "{parent}:\n{all}");
                    h.key(Key::Left, KeyMods::default());
                }
                h.key(Key::Down, KeyMods::default());
            }
            h.key(Key::Left, KeyMods::default());
            h.key(Key::Right, KeyMods::default());
            h.key(Key::Right, KeyMods::default());
        }
    }
}

/// 子の項目をマウスで押すと、その操作が動く。親を押すと子が開く。
#[test]
fn submenus_open_and_run_with_the_mouse() {
    let mut h = Harness::new(Lang::Ja, 80, 24);
    h.typ("abc");
    h.key(Key::Char('a'), KeyMods::CTRL);
    let at = |h: &Harness, s: &str| {
        let y = (0..24).find(|y| h.row(*y).contains(s)).expect(s);
        let row = h.row(y);
        let before = &row[..row.find(s).unwrap()];
        (h.fe.screen().unwrap().text_width(before) + 1, y)
    };
    h.key(Key::F(10), KeyMods::default());
    h.key(Key::Char('e'), KeyMods::default());
    let (x, y) = at(&h, "文字の変換");
    click(&mut h, x, y);
    let (x, y) = at(&h, "大文字に");
    click(&mut h, x, y);
    assert!(h.app.shell().menu.is_none());
    assert!(h.all().contains("ABC"), "{}", h.all());
}

/// ヘルプの「バージョン情報」(v0.6.6。ADR-0085)。
#[test]
fn about_is_drawn_from_help_menu() {
    let mut h = Harness::new(Lang::Ja, 80, 24);
    h.app
        .set_about("evoeditor 9.8.7\n\nOS: Windows 11\n".into());
    h.key(Key::F(10), KeyMods::default());
    h.key(Key::Char('h'), KeyMods::default());
    assert!(h.all().contains("バージョン情報"), "{}", h.all());
    h.key(Key::Up, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    // 編集の領域の新しいタブに出る
    let all = h.all();
    for s in ["evoeditor 9.8.7", "OS: Windows 11", "読み取り専用"] {
        assert!(all.contains(s), "{s}: {all}");
    }
    assert!(h.row(0).contains("バージョン情報"), "{}", h.row(0));
}

#[test]
fn save_as_flow_writes_file() {
    let mut h = Harness::new(Lang::En, 60, 10);
    h.typ("hello");
    h.key(Key::Char('s'), KeyMods::CTRL);
    let all = h.all();
    assert!(all.contains("Save As"), "{all}");
    h.typ("C:\\work\\a.txt");
    h.key(Key::Enter, KeyMods::default());
    assert_eq!(h.fs.get_string("C:\\work\\a.txt").as_deref(), Some("hello"));
    let status = h.row(9);
    assert!(status.contains("a.txt"), "{status:?}");
    assert!(!status.contains("Modified"), "{status:?}");
}

#[test]
fn mouse_click_moves_cursor_and_resize_relayouts() {
    let mut h = Harness::new(Lang::En, 30, 6);
    h.typ("abcdef");
    h.send(vec![
        TermEvent::Mouse {
            kind: MouseKind::Press,
            button: MouseButton::Left,
            mods: KeyMods::default(),
            col: 3 + 2,
            row: 0,
        },
        TermEvent::Mouse {
            kind: MouseKind::Release,
            button: MouseButton::Left,
            mods: KeyMods::default(),
            col: 3 + 2,
            row: 0,
        },
    ]);
    assert_eq!(h.cursor(), CursorState::Bar(3 + 2, 0));
    h.send(vec![TermEvent::Resize(20, 4)]);
    assert_eq!(h.fe.screen().unwrap().width, 20);
    assert!(h.row(3).contains("Ln 1, Col 3"), "{}", h.row(3));
}

#[test]
fn gutter_widens_in_the_same_frame() {
    let mut h = Harness::new(Lang::En, 30, 6);
    // 行番号が 3 桁になる貼り付けの直後のフレームで、欄の幅と行番号がそろう
    let text: String = (1..=120).map(|i| format!("l{i}\n")).collect();
    h.send(vec![TermEvent::Paste(text)]);
    // 最後の空の行 (121 行目) の先頭
    let CursorState::Bar(x, y) = h.cursor() else {
        panic!("{:?}", h.cursor());
    };
    assert_eq!(x, 5, "{}", h.all());
    assert!(h.row(y).starts_with("121"), "{:?}", h.row(y));
}

fn click(h: &mut Harness, col: u16, row: u16) {
    let ev = |kind| TermEvent::Mouse {
        kind,
        button: MouseButton::Left,
        mods: KeyMods::default(),
        col,
        row,
    };
    h.send(vec![ev(MouseKind::Press), ev(MouseKind::Release)]);
}

#[test]
fn tabs_and_split_are_drawn() {
    use evo_app::ui::{CommandRequest, Event, Invoker};
    let mut h = Harness::new(Lang::En, 41, 8);
    h.typ("abc");
    // 1つ目のタブだけならタブの行は出さない
    assert!(h.row(0).contains("abc"), "{}", h.all());
    h.key(Key::Char('n'), KeyMods::CTRL);
    h.typ("xyz");
    let tabs = h.row(0);
    assert_eq!(tabs.matches("New").count(), 2, "{tabs:?}");
    assert!(tabs.contains('*'), "{tabs:?}");
    assert!(h.row(1).contains("xyz"), "{}", h.all());
    // 左右に分けると、新しい区画が右に出て前に出る
    let _ = h.app.handle(vec![Event::Command(CommandRequest::user(
        "view.split_right",
        Invoker::Palette,
    ))]);
    h.render();
    let row = h.row(1);
    assert_eq!(row.matches("xyz").count(), 2, "{}", h.all());
    assert!(row.contains('│'), "{row:?}");
    let CursorState::Bar(x, 1) = h.cursor() else {
        panic!("{:?}\n{}", h.cursor(), h.all());
    };
    assert!(x > 20, "{x}");
    // 左の区画を押すと、そちらが前に出る
    click(&mut h, 4, 1);
    let CursorState::Bar(x, 1) = h.cursor() else {
        panic!("{:?}\n{}", h.cursor(), h.all());
    };
    assert!(x < 20, "{x}");
    // 区画を閉じると、タブの行は2つのタブのために残る
    h.key(Key::F(6), KeyMods::default());
    let _ = h.app.handle(vec![Event::Command(CommandRequest::user(
        "view.close_pane",
        Invoker::Palette,
    ))]);
    h.render();
    assert!(!h.row(1).contains('│'), "{}", h.all());
    assert_eq!(h.row(0).matches("New").count(), 2, "{}", h.all());
}

#[test]
fn wrap_toggle_draws_rows_and_cursor() {
    let mut h = Harness::new(Lang::Ja, 12, 6);
    // Ctrl+K Z で折り返す (Alt のキーは既定にない。ADR-0080)
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Char('z'), KeyMods::default());
    // 行番号の欄 3 列、本文 9 列。句点は行頭に来ないので「え」と一緒に追い出す
    h.typ("あいうえ。かきく");
    assert!(h.row(0).starts_with("1  あいう"), "{}", h.all());
    assert!(!h.row(0).contains('え'), "{}", h.all());
    assert!(h.row(1).starts_with("   え。かき"), "{}", h.all());
    assert!(h.row(2).starts_with("   く"), "{}", h.all());
    assert_eq!(h.cursor(), CursorState::Bar(3 + 2, 2));
    // 押した位置にカーソルが来る
    click(&mut h, 3 + 4, 1);
    assert_eq!(h.cursor(), CursorState::Bar(3 + 4, 1));
}

#[test]
fn whitespace_is_shown_when_toggled() {
    use evo_app::ui::{CommandRequest, Event, Invoker};
    let mut h = Harness::new(Lang::En, 30, 6);
    h.send(vec![TermEvent::Paste("a b\t\u{3000}c\r\nd".into())]);
    assert!(h.row(0).starts_with("1  a b \u{3000}c"), "{:?}", h.row(0));
    let _ = h.app.handle(vec![Event::Command(CommandRequest::user(
        "view.toggle_whitespace",
        Invoker::Palette,
    ))]);
    h.render();
    let row = h.row(0);
    assert!(row.starts_with("1  a·b→□c↵"), "{row:?}");
    // 最後の行には改行がない
    assert!(!h.row(1).contains('↵'), "{}", h.row(1));
}

#[test]
fn palette_filters_and_runs_commands() {
    let mut h = Harness::new(Lang::En, 60, 12);
    let ctrl_shift = KeyMods {
        ctrl: true,
        shift: true,
        ..KeyMods::default()
    };
    h.key(Key::Char('p'), ctrl_shift);
    assert!(h.row(0).contains(">"), "{}", h.all());
    h.typ("splr");
    let all = h.all();
    assert!(h.row(1).contains("View: Split Right"), "{all}");
    // 全角で入れても同じ候補になる
    h.key(Key::Backspace, KeyMods::default());
    h.key(Key::Backspace, KeyMods::default());
    h.typ("ｌｒ");
    assert!(h.row(1).contains("View: Split Right"), "{}", h.all());
    h.key(Key::Enter, KeyMods::default());
    assert!(h.row(1).contains('│'), "{}", h.all());
    // 使ったコマンドは、空の入力で先頭に出る
    h.key(Key::Char('p'), ctrl_shift);
    assert!(h.row(1).contains("Split Right"), "{}", h.all());
    h.key(Key::Esc, KeyMods::default());
    assert!(!h.row(0).contains(">"), "{}", h.all());
}

#[test]
fn diff_is_drawn_side_by_side() {
    use evo_app::ui::{CommandRequest, Event, Invoker};
    let mut h = Harness::new(Lang::En, 41, 10);
    h.send(vec![TermEvent::Paste("one\ntwo\n".into())]);
    h.key(Key::Char('s'), KeyMods::CTRL);
    h.typ("C:\\work\\a.txt");
    h.key(Key::Enter, KeyMods::default());
    h.key(Key::Up, KeyMods::default());
    h.typ("2");
    let _ = h.app.handle(vec![Event::Command(CommandRequest::user(
        "diff.with_saved",
        Invoker::Palette,
    ))]);
    // ジョブの結果を待つ
    for _ in 0..100 {
        let _ = h.app.handle(Vec::new());
        h.render();
        if h.row(1).contains('│') {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let all = h.all();
    // 左に保存済み、右に今の本文。間に仕切り
    let row = h.row(2);
    assert!(
        row.contains("two") && row.contains("2two") && row.contains('│'),
        "{all}"
    );
    assert!(h.row(1).matches("one").count() == 2, "{all}");
}

#[test]
fn syntax_colors_are_drawn() {
    use evo_tui::screen::Color;
    let mut h = Harness::new(Lang::En, 60, 10);
    h.send(vec![TermEvent::Paste(
        "fn main() {\n    let s = \"hi\";\n}\n".into(),
    )]);
    h.key(Key::Char('s'), KeyMods::CTRL);
    h.typ("C:\\work\\a.rs");
    h.key(Key::Enter, KeyMods::default());
    // 色付けの結果を受ける
    for _ in 0..10 {
        let _ = h.app.handle(Vec::new());
        h.render();
    }
    let scr = h.fe.screen().unwrap();
    let row0 = scr.row_text(0);
    let x = row0.find("fn").unwrap() as u16;
    let kw = &scr.cell(x, 0).unwrap().style;
    assert_eq!(kw.fg, Color::Blue, "{row0:?}");
    assert!(kw.bold);
    let row1 = scr.row_text(1);
    let q = row1.find('"').unwrap() as u16;
    assert_eq!(scr.cell(q, 1).unwrap().style.fg, Color::Green, "{row1:?}");
    let status = h.row(9);
    assert!(status.contains("Rust"), "{status:?}");
    // 入力の直後も、前の色をずらして使う (色のない状態を挟まない)
    h.key(Key::Home, KeyMods::CTRL);
    h.typ("  ");
    let scr = h.fe.screen().unwrap();
    assert_eq!(scr.cell(x + 2, 0).unwrap().style.fg, Color::Blue);
}

#[test]
fn syntax_is_lite_for_documents_over_2mb() {
    use evo_tui::screen::Color;
    let mut h = Harness::new(Lang::En, 60, 10);
    // 2MB を超える Rust の本文は、木を作らずに簡易の色付けにする (ADR-0055、ADR-0058)
    let line = "fn f() {}\n";
    let text = line.repeat(2 * 1024 * 1024 / line.len() + 1);
    h.send(vec![TermEvent::Paste(text)]);
    h.key(Key::Home, KeyMods::CTRL);
    h.key(Key::Char('s'), KeyMods::CTRL);
    h.typ("C:\\work\\big.rs");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let scr = h.fe.screen().unwrap();
    let row0 = scr.row_text(0);
    let x = row0.find("fn").unwrap() as u16;
    assert_eq!(scr.cell(x, 0).unwrap().style.fg, Color::Blue, "{row0:?}");
    let status = h.row(9);
    assert!(status.contains("Rust (basic)"), "{status:?}");
}

impl Harness {
    /// ジョブの結果を受けて描き直す (同期で走るジョブの結果は次の入力で届く)。
    fn pump(&mut self) {
        for _ in 0..5 {
            let _ = self.app.handle(Vec::new());
            self.render();
        }
    }

    /// 信頼の確認が出ていれば「信頼しない」(Esc) を選ぶ (v0.5。`.git` のあるフォルダを開いたとき)。
    fn decline_trust(&mut self) -> bool {
        let asked = self
            .app
            .core()
            .shell()
            .confirm
            .is_some_and(|c| c.message.id == "confirm-trust");
        if asked {
            self.key(Key::Esc, KeyMods::default());
            self.pump();
        }
        asked
    }

    fn command(&mut self, id: &str, args: evo_app::ui::Value) {
        use evo_app::ui::{CommandRequest, Event, Invoker};
        let _ = self.app.handle(vec![Event::Command(
            CommandRequest::user(id, Invoker::Palette).with_args(args),
        )]);
        self.pump();
    }
}

/// 試験のパスを OS の書き方にする (Linux では `C:\\` を `/` に)。
/// ボリュームの一番上 (Linux では末尾の `/` を付けない)。
fn vol(p: &str) -> String {
    let v = wp(p);
    if v.len() > 1 {
        v.trim_end_matches('/').to_owned()
    } else {
        v
    }
}

fn wp(p: &str) -> String {
    if cfg!(windows) {
        p.to_owned()
    } else {
        p.replacen("C:", "", 1)
            .replacen("D:", "/d", 1)
            .replace('\\', "/")
    }
}

#[test]
fn file_tree_opens_folder_and_files() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 70, 12);
    h.fs.mkdir(wp("C:\\work\\proj\\src"));
    h.fs.mkdir(wp("C:\\work\\proj\\.git"));
    h.fs.put(wp("C:\\work\\proj\\src\\main.rs"), b"fn main() {}\n");
    h.fs.put(wp("C:\\work\\proj\\b10.txt"), b"ten\n");
    h.fs.put(wp("C:\\work\\proj\\b2.txt"), b"two\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\proj").as_str()))]),
    );
    assert!(h.decline_trust(), "信頼の確認が出る: {}", h.all());
    let all = h.all();
    assert!(h.row(0).contains("proj"), "{all}");
    // フォルダが先、数字は数の大きさで並ぶ。.git は隠す
    assert!(h.row(1).contains("▸ src"), "{all}");
    assert!(h.row(2).contains("b2.txt"), "{all}");
    assert!(h.row(3).contains("b10.txt"), "{all}");
    assert!(!all.contains(".git"), "{all}");
    // 展開して、中のファイルを開く
    h.key(Key::Right, KeyMods::default());
    h.pump();
    assert!(h.row(1).contains("▾ src"), "{}", h.all());
    assert!(h.row(2).contains("main.rs"), "{}", h.all());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("fn main()"), "{all}");
    assert!(h.row(11).contains("main.rs"), "{all}");
    // フォーカスは編集の区画に戻っている。文字は本文に入る
    h.typ("x");
    assert!(h.all().contains("xfn main()"), "{}", h.all());
    // Ctrl+B でツリーへ。もう一度で隠す
    h.key(Key::Char('b'), KeyMods::CTRL);
    h.key(Key::Char('b'), KeyMods::CTRL);
    assert!(!h.row(0).contains("proj"), "{}", h.all());
}

#[test]
fn file_tree_moves_to_parent_and_other_drive() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 70, 12);
    h.fs.put(wp("C:\\work\\proj\\a.txt"), b"a\n");
    h.fs.put(wp("C:\\work\\other.txt"), b"o\n");
    h.fs.put(wp("D:\\data\\d.txt"), b"d\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\proj").as_str()))]),
    );
    h.pump();
    assert!(h.row(0).contains("proj"), "{}", h.all());
    // Backspace で1つ上へ。それまでの根の行を選ぶ
    h.key(Key::Backspace, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(h.row(0).contains("work"), "{all}");
    assert!(all.contains("proj") && all.contains("other.txt"), "{all}");
    // Enter で選んだ行 (proj) を展開する
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("a.txt"), "{}", h.all());
    // Ctrl+K ↓ で選んだフォルダ (proj) を根にし、Ctrl+K ↑ で戻る
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Down, KeyMods::default());
    h.pump();
    assert!(h.row(0).contains("proj"), "{}", h.all());
    assert!(!h.all().contains("other.txt"), "{}", h.all());
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Up, KeyMods::default());
    h.pump();
    assert!(h.row(0).contains("work"), "{}", h.all());
    // Ctrl+K ↑ でも上へ
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Up, KeyMods::default());
    h.pump();
    assert!(h.row(0).contains(&wp("C:\\")), "{}", h.all());
    // 一番上ではドライブの一覧を出す。ラベルは後から読む
    h.fs.add_volume(vol("C:\\"), evo_platform::VolumeKind::Fixed, Some("System"));
    h.fs.add_volume(
        vol("D:\\"),
        evo_platform::VolumeKind::Removable,
        Some("USB"),
    );
    h.key(Key::Backspace, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(h.row(0).contains("Drives"), "{all}");
    assert!(h.row(1).contains("System (disk)"), "{all}");
    assert!(h.row(2).contains("USB (removable)"), "{all}");
    // 選んだドライブを根にする
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("data"), "{}", h.all());
    assert!(!h.row(0).contains("Drives"), "{}", h.all());
    // ツリーの中の Ctrl+O で別のドライブを根にする
    h.key(Key::Char('o'), KeyMods::CTRL);
    for _ in 0..10 {
        h.key(Key::Backspace, KeyMods::default());
    }
    h.typ(&wp("D:\\data"));
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(h.row(0).contains("data"), "{all}");
    assert!(all.contains("d.txt"), "{all}");
}

#[test]
fn file_tree_creates_and_renames() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 70, 12);
    h.fs.put(wp("C:\\work\\p\\a.txt"), b"a\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    // 開いてから名前を変えると、文書のパスも変わる
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.key(Key::Char('b'), KeyMods::CTRL);
    h.pump();
    // 拡張子の前までを選んで開くので、打った文字は名前だけを置き換える (05 §2.12)
    h.key(Key::F(2), KeyMods::default());
    h.typ("c");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.fs.get_string(wp("C:\\work\\p\\c.txt")).is_some());
    assert!(h.fs.get_string(wp("C:\\work\\p\\a.txt")).is_none());
    assert!(h.row(1).contains("c.txt"), "{}", h.all());
    assert!(h.row(11).contains("c.txt"), "{}", h.all());
    // 新しいファイル。同じ名前は作らない
    h.command("tree.new_file", Value::Null);
    h.typ("n.txt");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert_eq!(
        h.fs.get_string(wp("C:\\work\\p\\n.txt")).as_deref(),
        Some("")
    );
    assert!(h.row(11).contains("n.txt"), "{}", h.all());
    h.command("tree.new_file", Value::Null);
    h.typ("n.txt");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("already exists"), "{}", h.all());
}

#[test]
fn file_tree_moves_and_deletes() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 90, 12);
    h.fs.add_volume(vol("C:\\"), evo_platform::VolumeKind::Fixed, Some(""));
    h.fs.add_volume(vol("D:\\"), evo_platform::VolumeKind::Network, Some(""));
    h.fs.set_no_trash(vol("D:\\"));
    h.fs.put(wp("C:\\work\\p\\a.txt"), b"a\n");
    h.fs.mkdir(wp("C:\\work\\p\\sub"));
    h.fs.put(wp("C:\\work\\p\\z.txt"), b"z\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    // a.txt を開いてから、切り取って sub へ貼り付ける。文書のパスも付け替わる
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.key(Key::Char('b'), KeyMods::CTRL);
    h.pump();
    h.key(Key::Char('x'), KeyMods::CTRL);
    assert!(h.all().contains("Cut"), "{}", h.all());
    h.key(Key::Up, KeyMods::default());
    h.key(Key::Char('v'), KeyMods::CTRL);
    h.pump();
    assert!(
        h.fs.get(wp("C:\\work\\p\\sub\\a.txt")).is_some(),
        "{}",
        h.all()
    );
    assert!(h.fs.get(wp("C:\\work\\p\\a.txt")).is_none());
    h.command("tree.reveal_active", Value::Null);
    assert!(h.row(2).contains("a.txt"), "{}", h.all());
    // コピーして元のフォルダへ貼り付ける
    h.key(Key::Char('c'), KeyMods::CTRL);
    h.key(Key::End, KeyMods::default());
    h.key(Key::Char('v'), KeyMods::CTRL);
    h.pump();
    assert!(h.fs.get(wp("C:\\work\\p\\a.txt")).is_some(), "{}", h.all());
    // 削除はごみ箱へ。開いている文書のタブは残る
    h.key(Key::Home, KeyMods::default());
    h.key(Key::Delete, KeyMods::default());
    assert!(h.all().contains("to the trash?"), "{}", h.all());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert_eq!(
        h.fs.trashed(),
        [std::path::PathBuf::from(wp("C:\\work\\p\\sub"))],
        "{}",
        h.all()
    );
    // ごみ箱がない場所では、完全に消えることを確かめる
    h.fs.put(wp("D:\\x.txt"), b"x\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(vol("D:\\").as_str()))]),
    );
    h.key(Key::Delete, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("Delete it permanently?"), "{}", h.all());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.fs.get(wp("D:\\x.txt")).is_none(), "{}", h.all());
    assert!(h.all().contains("Deleted"), "{}", h.all());
}

#[test]
fn project_search_lists_and_opens_results() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 90, 14);
    h.fs.mkdir(wp("C:\\work\\p\\.git"));
    h.fs.put(wp("C:\\work\\p\\.gitignore"), b"out/\n");
    h.fs.put(
        wp("C:\\work\\p\\a.txt"),
        b"one\nneedle here\nthree needle\n",
    );
    h.fs.put(wp("C:\\work\\p\\src\\b.rs"), b"fn needle() {}\n");
    h.fs.put(wp("C:\\work\\p\\out\\c.txt"), b"needle\n");
    h.fs.put(wp("C:\\work\\p\\bin.dat"), b"needle\0\0\0");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    assert!(h.decline_trust(), "信頼の確認が出る: {}", h.all());
    // 開いている文書は保存前の本文で探す
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.typ("needle ");
    h.key(
        Key::Char('F'),
        KeyMods {
            shift: true,
            ctrl: true,
            alt: false,
        },
    );
    assert!(h.all().contains("Find in Project"), "{}", h.all());
    for _ in 0..10 {
        h.key(Key::Backspace, KeyMods::default());
    }
    h.typ("needle");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("a.txt (3)"), "{all}");
    assert!(all.contains("     1: needle one"), "{all}");
    assert!(all.contains("     3: three needle"), "{all}");
    assert!(all.contains(&format!("{} (1)", wp("src\\b.rs"))), "{all}");
    // .gitignore に当たるものとバイナリは探さない
    assert!(
        !all.contains("c.txt (") && !all.contains("bin.dat ("),
        "{all}"
    );
    assert!(all.contains("4 results in 2 files"), "{all}");
    // 結果の行で Enter を押すと、その位置を開く
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(h.row(13).contains("a.txt [Modified]"), "{all}");
    // 一致を選び (末尾がカーソル)、ファイルの中の一致を強調して数える (v0.4.8)
    assert!(all.contains("3/3  Ln 3, Col 13"), "{all}");
    // 除外するものも探す。ファイル名で絞る
    h.command("search.toggle_include_ignored", Value::Null);
    h.command(
        "search.in_project",
        Value::object([
            ("query", Value::from("needle")),
            ("files", Value::from("*.txt")),
        ]),
    );
    let all = h.all();
    assert!(all.contains("c.txt (1)") && !all.contains("b.rs"), "{all}");
    // 開いていないファイルは、読み終えてから位置へ動かす
    h.command(
        "search.in_project",
        Value::object([
            ("query", Value::from("needle(")),
            ("files", Value::from("*.rs")),
        ]),
    );
    assert!(h.all().contains("1 results in 1 files"), "{}", h.all());
    h.command("search.toggle_regex", Value::Null);
    h.command(
        "search.in_project",
        Value::object([
            ("query", Value::from(r"needle\(")),
            ("files", Value::from("*.rs")),
        ]),
    );
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.row(13).contains("b.rs"), "{}", h.all());
    assert!(h.row(13).contains("1/1  Ln 1, Col 11"), "{}", h.all());
}

#[test]
fn go_to_file_finds_and_opens() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 90, 14);
    h.fs.mkdir(wp("C:\\work\\p\\.git"));
    h.fs.put(wp("C:\\work\\p\\.gitignore"), b"out/\n");
    h.fs.put(wp("C:\\work\\p\\readme.md"), b"r\n");
    h.fs.put(wp("C:\\work\\p\\src\\main.rs"), b"fn main() {}\n");
    h.fs.put(wp("C:\\work\\p\\src\\deep\\mod.rs"), b"// mod\n");
    h.fs.put(wp("C:\\work\\p\\src\\lib.rs"), b"a\nbcd\n");
    h.fs.put(wp("C:\\work\\p\\out\\main.o"), b"x");
    // フォルダも名前のある文書もなければ使えない
    let ctrl = KeyMods {
        ctrl: true,
        ..KeyMods::default()
    };
    h.key(Key::Char('p'), ctrl);
    assert!(h.all().contains("Go to File"), "{}", h.all());
    h.key(Key::Esc, KeyMods::default());
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    assert!(h.decline_trust(), "信頼の確認が出る: {}", h.all());
    h.key(Key::Char('p'), ctrl);
    h.pump();
    let all = h.all();
    // .gitignore に当たるものと .git は出さない。フォルダは名前の後ろに薄く出す
    assert!(h.row(1).contains(".gitignore"), "{all}");
    assert!(all.contains(&format!("main.rs  {}", wp("src\\"))), "{all}");
    assert!(!all.contains("main.o") && !all.contains("HEAD"), "{all}");
    // あいまいに絞り込み、Enter で開く
    h.typ("mai");
    let all = h.all();
    assert!(
        h.row(1).contains("main.rs") && !h.row(2).contains("mod.rs"),
        "{all}"
    );
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.row(13).contains("main.rs"), "{}", h.all());
    assert!(h.all().contains("fn main() {}"), "{}", h.all());
    // 開いた後はツリーではなく文書に文字が入る
    h.typ("X");
    assert!(h.all().contains("Xfn main() {}"), "{}", h.all());
    h.key(Key::Char('z'), ctrl);
    // フォルダの名前でも絞れる。もう一度 Ctrl+P で閉じる
    h.key(Key::Char('p'), ctrl);
    h.pump();
    h.typ("deep");
    assert!(h.all().contains("mod.rs"), "{}", h.all());
    h.key(Key::Char('p'), ctrl);
    assert!(!h.all().contains("mod.rs"), "{}", h.all());
    // 後ろに `:行:桁` を付けると、開いてその位置へ移る (ADR-0062)
    h.key(Key::Char('p'), ctrl);
    h.pump();
    h.typ("lib:2:3");
    assert!(h.row(1).contains("lib.rs"), "{}", h.all());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.row(13).contains("lib.rs"), "{}", h.all());
    assert!(h.row(13).contains("Ln 2, Col 3"), "{}", h.all());
    // 開いているファイルでも移る
    h.key(Key::Char('p'), ctrl);
    h.pump();
    h.typ("main.rs:1:4");
    h.key(Key::Enter, KeyMods::default());
    assert!(h.row(13).contains("Ln 1, Col 4"), "{}", h.all());
}

#[test]
fn character_info_conversion_and_unencodable() {
    use evo_app::ui::{Event, PasteSource, Value};
    let mut h = Harness::new(Lang::En, 90, 12);
    let path = wp("C:\\work\\s.txt");
    // Shift_JIS の「abc ｶﾞ ＡＢ」
    h.fs.put(&path, b"abc \xb6\xde \x82\x60\x82\x61\n");
    h.command(
        "file.open",
        Value::object([
            ("path", Value::from(path.as_str())),
            ("encoding", Value::from("shift_jis")),
        ]),
    );
    // 選択がなければ変えない
    h.command("edit.to_halfwidth", Value::Null);
    assert!(
        h.all().contains("Select the text to convert."),
        "{}",
        h.all()
    );
    h.command("select.line_end", Value::Null);
    h.command("edit.to_fullwidth_katakana", Value::Null);
    h.command("edit.to_halfwidth", Value::Null);
    assert!(h.row(0).contains("abc ガ AB"), "{}", h.all());
    // 1回の undo で1つの変換を戻す
    h.command("edit.undo", Value::Null);
    assert!(h.row(0).contains("abc ガ ＡＢ"), "{}", h.all());
    h.command("select.line_end", Value::Null);
    h.command("edit.to_hiragana", Value::Null);
    assert!(h.row(0).contains("abc が ＡＢ"), "{}", h.all());
    // カーソル位置の文字の情報
    h.command("cursor.doc_start", Value::Null);
    h.command("view.char_info", Value::Null);
    assert!(
        h.all().contains("U+0061  Shift_JIS: 61  width 1"),
        "{}",
        h.all()
    );
    // 表せない文字へ移り、情報を見る
    h.command("cursor.line_end", Value::Null);
    h.command(
        "edit.insert_text",
        Value::object([("text", Value::from("😀"))]),
    );
    // 表せない文字には印 (下線) を付ける
    let screen = h.fe.screen().unwrap();
    assert!(screen.cell(14, 0).unwrap().style.underline, "{}", h.all());
    assert!(!screen.cell(3, 0).unwrap().style.underline);
    h.command("cursor.doc_start", Value::Null);
    h.command("search.next_unencodable", Value::Null);
    h.command("view.char_info", Value::Null);
    assert!(h.all().contains("U+1F600"), "{}", h.all());
    assert!(
        h.all().contains("not representable in Shift_JIS"),
        "{}",
        h.all()
    );
    // クリップボードと比べる
    h.command("diff.with_clipboard", Value::Null);
    let _ = h.app.handle(vec![Event::Paste {
        text: "abc\n".to_owned(),
        source: PasteSource::Clipboard,
    }]);
    h.pump();
    assert!(h.all().contains("compare with clipboard"), "{}", h.all());
}

#[test]
fn local_history_keeps_versions_before_save() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 90, 12);
    let path = wp("C:\\work\\h.txt");
    h.fs.put(&path, b"first\n");
    h.command(
        "file.open",
        Value::object([("path", Value::from(path.as_str()))]),
    );
    // 履歴がまだない
    h.command("file.history", Value::Null);
    assert!(h.all().contains("no local history yet"), "{}", h.all());
    h.command("cursor.doc_end", Value::Null);
    h.command(
        "edit.insert_text",
        Value::object([("text", Value::from("second\n"))]),
    );
    h.command("file.save", Value::Null);
    assert_eq!(h.fs.get(&path).unwrap(), b"first\nsecond\n");
    // 保存の前の版を選んで比べる
    h.command("file.history", Value::Null);
    assert!(h.all().contains("Version of"), "{}", h.all());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("compare with the version of"), "{all}");
    assert!(all.contains("second"), "{all}");
    // 秘密のファイルは残さない
    let key = wp("C:\\work\\id.pem");
    h.fs.put(&key, b"k\n");
    h.command(
        "file.open",
        Value::object([("path", Value::from(key.as_str()))]),
    );
    h.command(
        "edit.insert_text",
        Value::object([("text", Value::from("x"))]),
    );
    h.command("file.save", Value::Null);
    h.command("file.history", Value::Null);
    assert!(h.all().contains("no local history yet"), "{}", h.all());
}

#[test]
fn replace_in_project_after_review() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 100, 24);
    h.fs.mkdir(wp("C:\\work\\p"));
    let (a, b, c) = (
        wp("C:\\work\\p\\a.txt"),
        wp("C:\\work\\p\\b.txt"),
        wp("C:\\work\\p\\c.txt"),
    );
    h.fs.put(&a, b"foo a\n");
    h.fs.put(&b, b"x\r\nfoo b foo\r\n");
    h.fs.put(&c, b"foo c\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    h.command(
        "file.open",
        Value::object([("path", Value::from(a.as_str()))]),
    );
    // 検索の前は使えない
    h.command("search.replace_in_project", Value::Null);
    assert!(h.all().contains("after the project search"), "{}", h.all());
    h.command(
        "search.in_project",
        Value::object([("query", Value::from("foo"))]),
    );
    assert!(h.all().contains("3 files"), "{}", h.all());
    h.command("search.replace_in_project", Value::Null);
    h.typ("bar");
    h.key(Key::Enter, KeyMods::default());
    let all = h.all();
    assert!(all.contains("[x]") && all.contains("-> bar c"), "{all}");
    // c.txt の行を外す (見出し、[x] の行、-> の行、空の行が並ぶ)
    h.command(
        "cursor.goto_line",
        Value::object([("line", Value::from(10))]),
    );
    h.command("search.toggle_replace_line", Value::Null);
    assert!(h.all().contains("[ ]"), "{}", h.all());
    assert!(!h.all().contains("-> bar c"), "{}", h.all());
    // Ctrl+Enter が届かない端末のため、結果のタブでは Ctrl+D でも置換する (ADR-0066)
    h.command("tree.leave", Value::Null);
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.pump();
    let all = h.all();
    assert!(all.contains("Replaced 3 matches in 2 files"), "{all}");
    // 開いていないファイルは改行を保って保存し、外したファイルは変えない
    assert_eq!(h.fs.get(&b).unwrap(), b"x\r\nbar b bar\r\n");
    assert_eq!(h.fs.get(&c).unwrap(), b"foo c\n");
    // 開いているファイルは本文だけ変え、保存しない
    assert_eq!(h.fs.get(&a).unwrap(), b"foo a\n");
    h.command("tab.previous", Value::Null);
    assert!(h.all().contains("bar a"), "{}", h.all());
}

#[test]
fn line_operations_and_go_to_line() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 90, 12);
    let path = wp("C:\\work\\a.rs");
    h.fs.put(&path, b"a\nb\nc\n");
    h.command(
        "file.open",
        Value::object([("path", Value::from(path.as_str()))]),
    );
    let ctrl = KeyMods {
        ctrl: true,
        ..KeyMods::default()
    };
    // Ctrl+G で行番号を入れて移る (入力欄には今の行が入っている)
    h.key(Key::Char('g'), ctrl);
    assert!(h.all().contains("Line[:Column]"), "{}", h.all());
    h.key(Key::Backspace, KeyMods::default());
    h.typ("3");
    h.key(Key::Enter, KeyMods::default());
    assert!(h.all().contains("Ln 3, Col 1"), "{}", h.all());
    // 読めない入力は欄を閉じずに知らせる
    h.key(Key::Char('g'), ctrl);
    h.key(Key::Backspace, KeyMods::default());
    h.typ("x");
    h.key(Key::Enter, KeyMods::default());
    assert!(h.all().contains("Line[:Column]"), "{}", h.all());
    h.key(Key::Esc, KeyMods::default());
    // 行を上へ移す、下へ複製する、コメントにする
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Up, KeyMods::default());
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Char('d'), KeyMods::default());
    h.key(Key::Char('/'), ctrl);
    h.key(Key::Char('s'), ctrl);
    h.pump();
    assert_eq!(h.fs.get_string(&path).unwrap(), "a\nc\n// c\nb\n");
    assert!(h.all().contains("Ln 3, Col 4"), "{}", h.all());
    // 1回ずつ戻せる
    h.key(Key::Char('z'), ctrl);
    h.key(Key::Char('z'), ctrl);
    h.key(Key::Char('s'), ctrl);
    h.pump();
    assert_eq!(h.fs.get_string(&path).unwrap(), "a\nc\nb\n");
    // 最後の行 (改行なし) を上へ移しても、改行の有無は末尾に残る
    h.fs.put(&path, b"x\ny");
    h.command("file.reload", Value::Null);
    h.command(
        "cursor.goto_line",
        Value::object([("line", Value::from(2i64)), ("column", Value::from(2i64))]),
    );
    assert!(h.all().contains("Ln 2, Col 2"), "{}", h.all());
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Up, KeyMods::default());
    h.key(Key::Char('s'), ctrl);
    h.pump();
    assert_eq!(h.fs.get_string(&path).unwrap(), "y\nx");
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Char('d'), KeyMods::default());
    h.key(Key::Char('s'), ctrl);
    h.pump();
    assert_eq!(h.fs.get_string(&path).unwrap(), "x\ny\ny");
}

#[test]
fn session_is_restored_on_next_start() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 90, 12);
    let a = wp("C:\\work\\p\\a.txt");
    let b = wp("C:\\work\\p\\b.txt");
    let c = wp("C:\\work\\p\\c.txt");
    let body: String = (1..=50).map(|i| format!("line {i}\n")).collect();
    h.fs.put(&a, body.as_bytes());
    h.fs.put(&b, b"bee\n");
    h.fs.put(&c, b"sea\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    for p in [&a, &b, &c] {
        h.command(
            "file.open",
            Value::object([("path", Value::from(p.as_str()))]),
        );
    }
    // a.txt の 30 行目へ。名前のない文書は戻さない
    h.command("tab.next", Value::Null);
    h.command(
        "cursor.goto_line",
        Value::object([("line", Value::from(30i64)), ("column", Value::from(3i64))]),
    );
    h.command("view.toggle_wrap", Value::Null);
    h.command("file.new", Value::Null);
    h.command("tab.previous", Value::Null);
    h.command("app.quit", Value::Null);
    let saved =
        h.fs.get_string(h.app.dirs().local.join("session.toml"))
            .unwrap();
    assert!(
        saved.contains("a.txt") && saved.contains("line = 29"),
        "{saved}"
    );
    assert!(saved.contains("wrap = true"), "{saved}");
    // 次の起動: c.txt は消えた。前に出ていた a.txt だけを読み、b.txt は前に出したときに読む
    h.fs.remove(std::path::Path::new(&c)).unwrap();
    let fs = h.fs.clone();
    let mut h = Harness::with_fs(Lang::En, 90, 12, fs);
    h.app.restore_session();
    h.pump();
    let all = h.all();
    assert!(all.contains("Ln 30, Col 3"), "{all}");
    assert!(all.contains("line 30"), "{all}");
    assert!(all.contains("1 file(s) from the last session"), "{all}");
    assert!(all.contains("a.txt") && all.contains("b.txt"), "{all}");
    assert!(!all.contains("c.txt"), "{all}");
    assert_eq!(h.app.running_jobs(), 0);
    h.command("tab.next", Value::Null);
    assert!(h.all().contains("bee"), "{}", h.all());
}

#[test]
fn session_keeps_splits_and_skips_unreadable_file() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 90, 12);
    let a = wp("C:\\work\\a.txt");
    let b = wp("C:\\work\\b.txt");
    h.fs.put(&a, b"alpha\n");
    h.fs.put(&b, b"beta\n");
    h.command(
        "file.open",
        Value::object([("path", Value::from(a.as_str()))]),
    );
    h.command("view.split_right", Value::Null);
    h.command(
        "file.open",
        Value::object([("path", Value::from(b.as_str()))]),
    );
    h.command("app.quit", Value::Null);
    let path = h.app.dirs().local.join("session.toml");
    let saved = h.fs.get_string(&path).unwrap();
    assert!(
        saved.contains("horizontal") && saved.contains("focus = 1"),
        "{saved}"
    );
    let fs = h.fs.clone();
    let mut h2 = Harness::with_fs(Lang::En, 90, 12, fs.clone());
    h2.app.restore_session();
    h2.pump();
    let all = h2.all();
    assert!(all.contains("alpha") && all.contains("beta"), "{all}");
    assert!(all.contains("│"), "{all}");
    // 読めない session.toml は、知らせて戻さない
    fs.put(&path, b"version = 9\n");
    let mut h3 = Harness::with_fs(Lang::En, 90, 12, fs);
    h3.app.restore_session();
    h3.pump();
    let all = h3.all();
    assert!(all.contains("Could not read the last session"), "{all}");
    assert!(!all.contains("alpha"), "{all}");
}

#[test]
fn workspace_trust_is_saved_and_shown() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 90, 10);
    h.fs.put(wp("C:\\work\\p\\a.txt"), b"a\n");
    // フォルダを開くまでは出さない
    assert!(!h.all().contains("Restricted"), "{}", h.all());
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    h.pump();
    assert!(h.row(9).contains("[Restricted Mode]"), "{}", h.all());
    h.command("workspace.trust", Value::Null);
    h.pump();
    assert!(!h.row(9).contains("Restricted"), "{}", h.all());
    let saved =
        h.fs.get_string(std::path::Path::new("C:\\app\\evoeditor-config").join("trust.toml"))
            .unwrap_or_else(|| panic!("{}", h.all()));
    assert!(saved.contains("trusted"), "{saved}");
    let (list, _) = evo_app::config::parse_trust(&saved);
    assert_eq!(list, [std::path::PathBuf::from(wp("C:\\work\\p"))]);
    // 下のフォルダは親の信頼に含まれる
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p\\sub").as_str()))]),
    );
    h.pump();
    assert!(!h.row(9).contains("Restricted"), "{}", h.all());
    h.command("workspace.untrust", Value::Null);
    h.pump();
    assert!(h.all().contains("parent folder"), "{}", h.all());
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    h.command("workspace.untrust", Value::Null);
    h.pump();
    assert!(h.row(9).contains("[Restricted Mode]"), "{}", h.all());
    let saved =
        h.fs.get_string(std::path::Path::new("C:\\app\\evoeditor-config").join("trust.toml"))
            .unwrap();
    assert!(evo_app::config::parse_trust(&saved).0.is_empty(), "{saved}");
}

/// 外部の git で答え合わせをする (なければ試験を飛ばす)。
fn git(dir: &std::path::Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn git_marks_changes_stage_and_commit() {
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-git-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::path::absolute(&repo).unwrap();
    if git(&repo, &["init", "-q", "-b", "main"]).is_none() {
        return;
    }
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    std::fs::write(repo.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    std::fs::write(repo.join("a.txt"), "one\nTWO\nthree\n").unwrap();

    let mut h = Harness::os(&base, 90, 16);
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.command(
        "file.open",
        Value::object([(
            "path",
            Value::from(repo.join("a.txt").to_string_lossy().as_ref()),
        )]),
    );
    let all = h.all();
    // ブランチ名と、変えた行の印
    assert!(all.contains("git:main"), "{all}");
    assert!(all.contains("2~ TWO"), "{all}");
    // ツリーの印
    let row = all
        .lines()
        .find(|l| l.contains("a.txt"))
        .unwrap()
        .to_string();
    assert!(row.contains("M │"), "{row}");

    // 変更の一覧から Space でステージする
    h.command("git.changes", Value::Null);
    let all = h.all();
    assert!(all.contains("ステージしていない変更 (1)"), "{all}");
    assert!(all.contains("M  a.txt"), "{all}");
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char(' '), KeyMods::default());
    h.pump();
    assert_eq!(
        git(&repo, &["status", "--porcelain"]).unwrap(),
        "M  a.txt\n"
    );
    assert!(h.all().contains("ステージした変更 (1)"), "{}", h.all());

    // コミットのメッセージを書いて Ctrl+Enter
    h.command("git.commit", Value::Null);
    assert!(
        h.all().contains("# Ctrl+Enter か Ctrl+D でコミットします"),
        "{}",
        h.all()
    );
    h.typ("second");
    h.key(
        Key::Enter,
        KeyMods {
            ctrl: true,
            shift: false,
            alt: false,
        },
    );
    h.pump();
    assert_eq!(
        git(&repo, &["log", "--format=%s"]).unwrap(),
        "second\nfirst\n"
    );
    assert_eq!(git(&repo, &["status", "--porcelain"]).unwrap(), "");
    assert!(h.all().contains("コミットしました"), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn git_changes_full_width_space_stages_and_heading_tells() {
    // 変更の一覧: 全角の空白 (日本語入力がオン) でもステージする。見出しの行では知らせる
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-zenkaku-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::path::absolute(&repo).unwrap();
    if git(&repo, &["init", "-q", "-b", "main"]).is_none() {
        return;
    }
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    std::fs::write(repo.join("a.txt"), "ONE\n").unwrap();

    let mut h = Harness::os(&base, 90, 30);
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.command("git.changes", Value::Null);
    h.command("cursor.doc_start", Value::Null);
    // 1行目はキーの案内 (ADR-0077)
    assert!(h.all().contains("Space ステージ"), "{}", h.all());
    // 空の行では知らせる
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char(' '), KeyMods::default());
    h.pump();
    assert!(
        h.all().contains("ファイルの行を選んでください"),
        "{}",
        h.all()
    );
    for _ in 0..2 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Char('\u{3000}'), KeyMods::default());
    h.pump();
    assert_eq!(
        git(&repo, &["status", "--porcelain"]).unwrap(),
        "M  a.txt\n"
    );
    // 見出しの行の Space は、その見出しの下を全部外す、全部ステージする (v0.6。ADR-0074 の追記)
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char(' '), KeyMods::default());
    h.pump();
    assert_eq!(
        git(&repo, &["status", "--porcelain"]).unwrap(),
        " M a.txt\n"
    );
    h.command("cursor.doc_start", Value::Null);
    for _ in 0..3 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Char(' '), KeyMods::default());
    h.pump();
    assert_eq!(
        git(&repo, &["status", "--porcelain"]).unwrap(),
        "M  a.txt\n"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn git_merge_conflict_resolve_in_document_and_continue() {
    // v0.6.0 (ADR-0075、ADR-0076): ブランチの一覧からマージし、競合を文書の印で解いて続ける
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-merge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::path::absolute(&repo).unwrap();
    if git(&repo, &["init", "-q", "-b", "main"]).is_none() {
        return;
    }
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    std::fs::write(repo.join("a.txt"), "top\nmid\nend\n").unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    git(&repo, &["switch", "-q", "-c", "topic"]);
    std::fs::write(repo.join("a.txt"), "top\ntheirs\nend\n").unwrap();
    git(&repo, &["commit", "-q", "-am", "topic"]);
    git(&repo, &["switch", "-q", "main"]);
    std::fs::write(repo.join("a.txt"), "top\nours\nend\n").unwrap();
    git(&repo, &["commit", "-q", "-am", "main"]);

    let mut h = Harness::os(&base, 100, 30);
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    // ブランチの一覧: 手元の見出し、main、topic の順。状態表示のブランチの名前を押して開く
    h.pump();
    let status_row = 29;
    let row = h.fe.screen().unwrap().row_text(status_row);
    let at = row.find("git:main").expect("状態表示のブランチ");
    let col = h.fe.screen().unwrap().text_width(&row[..at]) + 1;
    h.send(vec![TermEvent::Mouse {
        kind: MouseKind::Press,
        button: MouseButton::Left,
        mods: KeyMods::default(),
        col,
        row: status_row,
    }]);
    h.pump();
    assert!(h.all().contains("topic"), "{}", h.all());
    h.command("cursor.doc_start", Value::Null);
    for _ in 0..3 {
        h.key(Key::Down, KeyMods::default());
    }
    // M: この行のブランチを、確かめてからマージする (ADR-0077)
    h.key(Key::Char('m'), KeyMods::default());
    h.pump();
    assert!(
        h.all().contains("topic を main へマージしますか"),
        "{}",
        h.all()
    );
    h.key(Key::Char('1'), KeyMods::default());
    h.pump();
    h.pump();
    assert!(
        h.all().contains("topic をマージしました") || h.all().contains("|MERGING"),
        "{}",
        h.all()
    );
    assert!(h.all().contains("|MERGING"), "{}", h.all());
    // 変更の一覧の「競合」の行から文書を開き、印の塊を取り込む側にする
    h.command("git.changes", Value::Null);
    h.pump();
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    // 競合のキーの案内は、カーソルが塊の中にあるときだけ出す
    h.command("cursor.doc_start", Value::Null);
    assert!(!h.all().contains("競合: Ctrl+K 1 今の側"), "{}", h.all());
    h.key(Key::F(7), KeyMods::default());
    assert!(h.all().contains("競合: Ctrl+K 1 今の側"), "{}", h.all());
    // Ctrl+K 2: 取り込む側を残す (ADR-0078)
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Char('2'), KeyMods::default());
    h.command("file.save", Value::Null);
    h.pump();
    assert_eq!(
        std::fs::read_to_string(repo.join("a.txt")).unwrap(),
        "top\ntheirs\nend\n"
    );
    // Space で解決済みにして、続ける (マージのメッセージでコミット)
    h.command("git.changes", Value::Null);
    h.pump();
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char(' '), KeyMods::default());
    h.pump();
    assert_eq!(
        git(&repo, &["status", "--porcelain"]).unwrap(),
        "M  a.txt\n"
    );
    h.command("git.continue", Value::Null);
    h.pump();
    h.command("git.commit_confirm", Value::Null);
    h.pump();
    let parents = git(&repo, &["log", "-1", "--format=%P"]).unwrap();
    assert_eq!(parents.split_whitespace().count(), 2, "{parents}");
    assert!(!h.all().contains("|MERGING"), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn git_diff_ignores_eol_conversion_by_autocrlf() {
    // core.autocrlf=true で、改行が LF のまま置いたファイルの差分は、変えた行だけになる
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-autocrlf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::path::absolute(&repo).unwrap();
    if git(&repo, &["init", "-q", "-b", "main"]).is_none() {
        return;
    }
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "true"),
    ] {
        git(&repo, &["config", k, v]);
    }
    let lines: String = (1..=6).map(|i| format!("l{i}\n")).collect();
    std::fs::write(repo.join("a.txt"), &lines).unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    std::fs::write(repo.join("a.txt"), lines.replace("l3\n", "L3\n")).unwrap();

    let mut h = Harness::os(&base, 90, 30);
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.command("git.changes", Value::Null);
    for _ in 0..4 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("index"), "{all}");
    assert!(all.contains("追加 1 行、削除 1 行"), "{all}");
    // ハンクのステージも、変えた行だけになる
    h.command("diff.next_hunk", Value::Null);
    h.command("git.stage_hunk", Value::Null);
    let cached = git(&repo, &["diff", "--cached", "--numstat"]).unwrap();
    assert_eq!(cached, "1\t1\ta.txt\n");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn git_stages_and_unstages_one_hunk() {
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-hunk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::path::absolute(&repo).unwrap();
    if git(&repo, &["init", "-q", "-b", "main"]).is_none() {
        return;
    }
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    let lines: String = (1..=12).map(|i| format!("l{i}\n")).collect();
    std::fs::write(repo.join("a.txt"), &lines).unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    let changed = lines.replace("l2\n", "L2\n").replace("l11\n", "L11\n");
    std::fs::write(repo.join("a.txt"), &changed).unwrap();

    let mut h = Harness::os(&base, 90, 30);
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.command("git.changes", Value::Null);
    // ステージしていない変更の a.txt で Enter: index と作業中の内容の差分
    for _ in 0..4 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("index"), "{}", h.all());
    // 最初のハンクだけをステージする
    h.command("diff.next_hunk", Value::Null);
    h.command("git.stage_hunk", Value::Null);
    let cached = git(&repo, &["diff", "--cached", "-U0"]).unwrap();
    assert!(cached.contains("+L2"), "{cached}");
    assert!(!cached.contains("L11"), "{cached}");
    let work = git(&repo, &["diff", "-U0"]).unwrap();
    assert!(work.contains("+L11") && !work.contains("L2"), "{work}");

    // HEAD と index の差分で取り消す
    h.command("view.close_diff", Value::Null);
    h.command("git.changes", Value::Null);
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.command("diff.next_hunk", Value::Null);
    h.command("git.unstage_hunk", Value::Null);
    assert_eq!(git(&repo, &["diff", "--cached"]).unwrap(), "");
    assert_eq!(
        std::fs::read_to_string(repo.join("a.txt")).unwrap(),
        changed
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn convert_folder_after_review() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 100, 24);
    h.fs.mkdir(wp("C:\\work\\p\\sub"));
    let sjis = |s: &str| encoding_rs::SHIFT_JIS.encode(s).0.into_owned();
    let text = "日本語のテキストです。漢字とかなを含みます。\r\n二行目もあります。\r\n".repeat(3);
    let (a, b, c, d) = (
        wp("C:\\work\\p\\a.txt"),
        wp("C:\\work\\p\\b.txt"),
        wp("C:\\work\\p\\sub\\c.txt"),
        wp("C:\\work\\p\\d.md"),
    );
    h.fs.put(&a, &sjis(&text));
    h.fs.put(&b, b"already\n");
    h.fs.put(&c, b"open\r\nfile\r\n");
    h.fs.put(&d, b"md\r\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    // 開いていて未保存の変更がある文書は飛ばす
    h.command(
        "file.open",
        Value::object([("path", Value::from(c.as_str()))]),
    );
    h.pump();
    h.command("tree.leave", Value::Null);
    h.typ("x");
    // ツリーを隠すと、ツリーの根が対象になる (1回目でツリーへ移り、2回目で隠す)
    h.command("tree.toggle", Value::Null);
    h.command("tree.toggle", Value::Null);
    h.command(
        "file.convert_folder",
        Value::object([
            ("encoding", Value::from("utf-8")),
            ("eol", Value::from("lf")),
            ("files", Value::from("*.txt")),
        ]),
    );
    h.pump();
    let all = h.all();
    assert!(
        all.contains("[x] a.txt  Shift_JIS CRLF -> UTF-8 LF"),
        "{all}"
    );
    assert!(
        all.contains(&format!("[x] {}  UTF-8 CRLF -> UTF-8 LF", wp("sub\\c.txt"))),
        "{all}"
    );
    // 目的どおりのファイルと、絞り込みに当たらないファイルは出さない
    assert!(!all.contains("b.txt") && !all.contains("d.md"), "{all}");
    assert!(all.contains("Review the files to convert"), "{all}");
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.pump();
    let all = h.all();
    // 飛ばしたファイルがあると、その知らせが出る (変えた数は下でファイルを見て確かめる)
    assert!(
        all.contains("sub/c.txt (modified)") || all.contains("sub\\c.txt (modified)"),
        "{all}"
    );
    assert_eq!(h.fs.get(&a).unwrap(), text.replace("\r\n", "\n").as_bytes());
    assert_eq!(h.fs.get(&d).unwrap(), b"md\r\n");
    assert_eq!(h.fs.get(&c).unwrap(), b"open\r\nfile\r\n");
    // 前の版はローカルの履歴に残る
    h.command(
        "file.open",
        Value::object([("path", Value::from(a.as_str()))]),
    );
    h.pump();
    h.command("file.history", Value::Null);
    h.pump();
    assert!(h.all().contains("Version of"), "{}", h.all());
    h.command("palette.cancel", Value::Null);
    // 表せない文字があるファイルは [!] にして変えない
    h.fs.put(&b, "emoji 😀\n".as_bytes());
    h.command(
        "file.convert_folder",
        Value::object([
            ("encoding", Value::from("shift_jis")),
            ("eol", Value::from("keep")),
            ("files", Value::from("b.txt")),
        ]),
    );
    h.pump();
    let all = h.all();
    assert!(all.contains("[!] b.txt  UTF-8 LF -> Shift_JIS ="), "{all}");
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.pump();
    assert!(
        h.all().contains("No files need to be converted"),
        "{}",
        h.all()
    );
    assert_eq!(h.fs.get(&b).unwrap(), "emoji 😀\n".as_bytes());
}

#[test]
fn secondary_cursors_are_drawn_and_counted() {
    let mut h = Harness::new(Lang::En, 60, 10);
    h.typ("ab ab");
    h.key(Key::Home, KeyMods::CTRL);
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.render();
    let row0 = h.row(0);
    let x0 = row0.find("ab ab").unwrap() as u16;
    let scr = h.fe.screen().unwrap();
    // 足した一致が主になる。主でないカーソル (1つ目の ab の後ろ) は見た目を変える
    assert!(scr.cell(x0 + 2, 0).unwrap().style.reverse, "{}", h.all());
    assert!(!scr.cell(x0 + 5, 0).unwrap().style.reverse);
    assert!(h.all().contains("2 cursors"), "{}", h.all());
    h.typ("c");
    assert!(h.row(0).contains("c c"), "{}", h.all());
}

#[test]
fn language_server_diagnostics_are_drawn() {
    use evo_app::ui::Value;
    use serde_json::json;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-lsp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::path::absolute(&dir).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "").unwrap();
    std::fs::write(dir.join("main.rs"), "fn main() {\n    let x = 1;\n}\n").unwrap();
    let mut h = Harness::os(&base, 60, 10);
    // 開いたら、2行目の x に警告、1行目にエラーを返す偽の言語サーバー
    let server = evo_testkit::FakeLanguageServer::standard(|m| {
        if m.get("method").and_then(|v| v.as_str()) == Some("textDocument/didOpen") {
            let uri = m["params"]["textDocument"]["uri"].clone();
            return Some(vec![json!({"jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {"uri": uri, "diagnostics": [
                    {"range": {"start": {"line": 1, "character": 8},
                               "end": {"line": 1, "character": 9}},
                     "severity": 2, "message": "unused variable"},
                    {"range": {"start": {"line": 0, "character": 3},
                               "end": {"line": 0, "character": 7}},
                     "severity": 1, "message": "bad name"}]}})]);
        }
        Some(Vec::new())
    });
    h.app.set_lsp_spawner(
        Arc::new(server.clone()),
        Arc::new(|name: &str| Some(std::path::PathBuf::from("/bin").join(name))),
    );
    h.command(
        "file.open",
        Value::object([(
            "path",
            Value::from(dir.join("main.rs").to_string_lossy().as_ref()),
        )]),
    );
    for _ in 0..200 {
        let _ = h.app.handle(Vec::new());
        h.render();
        if h.all().contains("E1 W1") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let all = h.all();
    assert!(all.contains("E1 W1"), "{all}");
    // 行番号の左の印と下線
    assert!(h.row(0).starts_with("E1 "), "{all}");
    assert!(h.row(1).starts_with("W2 "), "{all}");
    assert!(h.row(2).starts_with(" 3 "), "{all}");
    let scr = h.fe.screen().unwrap();
    let x = h.row(1).find('x').unwrap() as u16;
    assert!(scr.cell(x, 1).unwrap().style.underline, "{all}");
    // カーソルを診断に動かすと、その文を出す
    h.key(Key::F(8), KeyMods::default());
    assert!(h.all().contains("bad name"), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn completion_popup_is_drawn_and_accepted() {
    use evo_app::ui::Value;
    use serde_json::json;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-complete-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::path::absolute(&dir).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "").unwrap();
    std::fs::write(dir.join("main.rs"), "fn main() {\n    pr\n}\n").unwrap();
    let mut h = Harness::os(&base, 60, 12);
    let server = evo_testkit::FakeLanguageServer::standard(|m| {
        if m.get("method").and_then(|v| v.as_str()) == Some("textDocument/completion") {
            return Some(vec![
                json!({"jsonrpc": "2.0", "id": m["id"].clone(), "result": [
                {"label": "println!", "detail": "macro", "insertText": "println!()"},
                {"label": "print!", "detail": "macro"}]}),
            ]);
        }
        Some(Vec::new())
    });
    h.app.set_lsp_spawner(
        Arc::new(server.clone()),
        Arc::new(|name: &str| Some(std::path::PathBuf::from("/bin").join(name))),
    );
    h.command(
        "file.open",
        Value::object([(
            "path",
            Value::from(dir.join("main.rs").to_string_lossy().as_ref()),
        )]),
    );
    // 言語サーバーが動くまで待つ
    for _ in 0..200 {
        let _ = h.app.handle(Vec::new());
        h.render();
        if server
            .received()
            .iter()
            .any(|m| m["method"] == "textDocument/didOpen")
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.key(Key::Down, KeyMods::default());
    h.key(Key::End, KeyMods::default());
    let ctrl = KeyMods {
        ctrl: true,
        ..KeyMods::default()
    };
    h.key(Key::Char(' '), ctrl);
    for _ in 0..200 {
        let _ = h.app.handle(Vec::new());
        h.render();
        if h.all().contains("println!") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let all = h.all();
    // カーソルの下の行に一覧を出す。補足は右に寄せる
    assert!(h.row(2).contains("print!"), "{all}");
    assert!(h.row(3).contains("println!"), "{all}");
    assert!(h.row(2).contains("macro"), "{all}");
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.render();
    assert!(h.row(1).contains("println!()"), "{}", h.all());
    assert!(!h.row(2).contains("print!"), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn git_keyboard_only_keys_menu_and_discard() {
    // v0.6.0 (ADR-0077): 入口のキー、一覧の文字のキー、Alt+G のメニュー、薄く出す Git のコマンド、
    // 捨てるの行の種類ごとの扱い
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-gitkeys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::path::absolute(&repo).unwrap();
    if git(&repo, &["init", "-q", "-b", "main"]).is_none() {
        return;
    }
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    // a.txt はステージだけに変更、b.txt は新しく足してステージ
    std::fs::write(repo.join("a.txt"), "ONE\n").unwrap();
    std::fs::write(repo.join("b.txt"), "new\n").unwrap();
    git(&repo, &["add", "a.txt", "b.txt"]);

    let mut h = Harness::os(&base, 100, 30);
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.pump();
    // 文書から捨てる: 作業ツリーに変更がなくステージだけなら、ステージも捨てるかを尋ねる
    h.command(
        "file.open",
        Value::object([(
            "path",
            Value::from(repo.join("a.txt").to_string_lossy().as_ref()),
        )]),
    );
    h.pump();
    h.command("git.discard", Value::Null);
    h.pump();
    assert!(h.all().contains("のステージを外して"), "{}", h.all());
    h.key(Key::Esc, KeyMods::default());

    // Ctrl+Shift+G で変更の一覧
    h.key(
        Key::Char('G'),
        KeyMods {
            ctrl: true,
            shift: true,
            ..KeyMods::default()
        },
    );
    h.pump();
    assert!(h.all().contains("Space ステージ"), "{}", h.all());
    // 新しく足したファイルの行で D: ごみ箱へ送るかを尋ねる
    h.command("cursor.doc_start", Value::Null);
    for _ in 0..3 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Char('d'), KeyMods::default());
    h.pump();
    assert!(h.all().contains("新しく足した b.txt"), "{}", h.all());
    h.key(Key::Esc, KeyMods::default());
    // Caps Lock の大文字 U も、全部外すとして効く
    h.key(Key::Char('U'), KeyMods::default());
    h.pump();
    h.pump();
    let st = git(&repo, &["status", "--porcelain"]).unwrap();
    assert!(st.contains(" M a.txt") && st.contains("?? b.txt"), "{st}");

    // F10 の後に G で Git のメニュー。区切り線と「その他」(ADR-0080)
    h.key(Key::F(10), KeyMods::default());
    h.key(Key::Char('g'), KeyMods::default());
    let all = h.all();
    assert!(all.contains("その他の Git の操作"), "{all}");
    assert!(all.contains("───"), "{all}");
    h.key(Key::Esc, KeyMods::default());
    // 日本語入力の全角の Ｇ も同じ (ADR-0078)
    h.key(Key::F(10), KeyMods::default());
    h.key(Key::Char('Ｇ'), KeyMods::default());
    assert!(h.all().contains("その他の Git の操作"), "{}", h.all());
    h.key(Key::Esc, KeyMods::default());

    // 進行中の操作がないときの「続ける」は、パレットに薄く出て、選ぶとわけを知らせる
    h.command("palette.open", Value::Null);
    h.typ("進行中の操作を続ける");
    assert!(h.all().contains("進行中の操作を続ける"), "{}", h.all());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(
        h.all().contains("進行中のマージなどはありません"),
        "{}",
        h.all()
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn git_history_compare_blame_and_lines() {
    // v0.6.1: 履歴の一覧、絞り込み、コミットの中身、過去の版と比べる、範囲の比較、blame、
    // 空白を無視、行単位のステージ、過去のコミットへ切り替える
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-gitlog-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::path::absolute(&repo).unwrap();
    if git(&repo, &["init", "-q", "-b", "main"]).is_none() {
        return;
    }
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    std::fs::write(repo.join("a.txt"), "l1\nl2\nl3\nl4\nl5\n").unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    std::fs::write(repo.join("a.txt"), "l1\nl2\nl3\nl4 four\nl5\n").unwrap();
    git(&repo, &["commit", "-q", "-am", "second"]);
    let first = git(&repo, &["rev-parse", "--short=7", "HEAD~1"]).unwrap();
    let first = first.trim();

    let mut h = Harness::os(&base, 120, 30);
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.pump();

    // 履歴の一覧: グラフ、ref の名前、件名。1行目にキーの案内
    h.command("git.log", Value::Null);
    h.pump();
    let all = h.all();
    assert!(all.contains("Enter 開く"), "{all}");
    assert!(all.contains("履歴 (2)"), "{all}");
    assert!(all.contains("(HEAD -> main) second"), "{all}");
    assert!(all.contains(&format!("* {first}")), "{all}");
    // 絞り込み (/。どの一覧でも探す・絞り込むのキー。ADR-0089): メッセージの語
    h.key(Key::Char('/'), KeyMods::default());
    h.typ("FIRST");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("履歴 (1)  [絞り込み: \"FIRST\"]"), "{all}");
    assert!(!all.contains("second"), "{all}");
    // コミットの行で Enter: コミットの中身
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains(&format!("コミット {first}")), "{all}");
    assert!(all.contains("A  a.txt"), "{all}");

    // 範囲の比較: 1つ目の欄に A..B
    h.command("git.compare_revisions", Value::Null);
    h.typ("HEAD~1..HEAD");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("比べる HEAD~1..HEAD"), "{all}");
    assert!(all.contains("M  a.txt"), "{all}");

    // 文書を開き、過去の版と比べる
    std::fs::write(repo.join("a.txt"), "l1\nL2\nl3\nl4 four\nl5   \n").unwrap();
    h.command(
        "file.open",
        Value::object([(
            "path",
            Value::from(repo.join("a.txt").to_string_lossy().as_ref()),
        )]),
    );
    h.pump();
    h.command("git.diff_with_revision", Value::Null);
    h.typ("~1");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("a.txt (HEAD~1 と今の文書)"), "{all}");
    assert!(all.contains("l4 four"), "{all}");
    // 空白を無視: 行末の空白だけの l5 は変更に数えない
    h.command("diff.toggle_ignore_whitespace", Value::Null);
    h.pump();
    let all = h.all();
    assert!(all.contains("(空白を無視)"), "{all}");
    h.command("view.close_diff", Value::Null);

    // blame: 行番号の左に短いハッシュ、日付、作者。未コミットの行
    h.command("git.blame", Value::Null);
    h.pump();
    let all = h.all();
    assert!(all.contains(&format!("{first} ")), "{all}");
    assert!(all.contains("Tester"), "{all}");
    assert!(all.contains("未コミット"), "{all}");
    // カーソルの行 (1行目) のコミットの件名を状態表示に出す
    assert!(all.contains(&format!("{first} first")), "{all}");
    h.command("git.blame", Value::Null);
    h.pump();
    assert!(!h.all().contains("未コミット"), "{}", h.all());

    // 行単位のステージ: index と作業中の差分で、L2 の追加の行だけ
    h.command("git.changes", Value::Null);
    h.pump();
    h.command("cursor.doc_start", Value::Null);
    for _ in 0..4 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.command("diff.next_hunk", Value::Null);
    // ハンクの頭は削除の行 (l2)。1行下の追加の行 (L2) を選ぶ
    h.key(Key::Down, KeyMods::default());
    h.command("git.stage_lines", Value::Null);
    h.pump();
    let cached = git(&repo, &["diff", "--cached", "-U0"]).unwrap();
    assert!(cached.contains("+L2"), "{cached}");
    assert!(!cached.contains("-l2"), "{cached}");
    assert!(!cached.contains("l5"), "{cached}");
    git(&repo, &["reset", "-q"]);
    git(&repo, &["checkout", "--", "a.txt"]);
    h.command("view.close_diff", Value::Null);
    h.pump();

    // 過去のコミットへ切り替える: 履歴の行で C、確認で切り替える
    h.command("git.log", Value::Null);
    h.pump();
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char('c'), KeyMods::default());
    h.pump();
    assert!(h.all().contains("切り離した HEAD"), "{}", h.all());
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.pump();
    assert_eq!(
        git(&repo, &["rev-parse", "--short=7", "HEAD"])
            .unwrap()
            .trim(),
        first
    );
    // ブランチにいない (切り離した HEAD)
    let on_branch = std::process::Command::new("git")
        .args(["symbolic-ref", "-q", "HEAD"])
        .current_dir(&repo)
        .status()
        .unwrap()
        .success();
    assert!(!on_branch);
    assert!(h.all().contains(&format!("git:{first}")), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn git_tags_remotes_identity_init_clone_and_submodule() {
    // v0.6.2: タグ、remote、名前とメール、init、clone、サブモジュール (ADR-0081)
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-gitrepo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let base = std::path::absolute(&base).unwrap();
    let bare = base.join("origin.git");
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    if git(&base, &["init", "-q", "--bare", "-b", "main", "origin.git"]).is_none() {
        return;
    }
    git(&repo, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);

    // 一時フォルダのパスが長い OS (macOS) でも、一覧の行の終わりまで見えるように広くする
    let mut h = Harness::os(&base, 200, 30);
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.pump();

    // remote を足す: 資格情報の入った URL は断る
    h.command("git.remote_add", Value::Null);
    h.key(Key::Tab, KeyMods::default());
    h.typ("https://u:secret@example.invalid/r.git");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("パスワードやトークン"), "{}", h.all());
    clear_field(&mut h);
    h.typ(&bare.to_string_lossy());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let remotes = git(&repo, &["remote", "-v"]).unwrap();
    assert!(remotes.contains("origin"), "{remotes}");
    git(&repo, &["push", "-q", "origin", "main"]);

    // remote の一覧: 1行目に案内、F ですべてから fetch、F2 で名前を変える
    h.command("git.remotes", Value::Null);
    h.pump();
    let all = h.all();
    assert!(all.contains("N 足す"), "{all}");
    assert!(all.contains("origin.git"), "{all}");
    h.key(Key::Char('f'), KeyMods::default());
    h.pump();
    assert!(
        h.all().contains("すべての remote から fetch しました"),
        "{}",
        h.all()
    );
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::F(2), KeyMods::default());
    clear_field(&mut h);
    h.typ("up");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let remotes = git(&repo, &["remote"]).unwrap();
    assert_eq!(remotes.trim(), "up");
    assert!(h.all().contains("  up  "), "{}", h.all());

    // タグ: N で注釈付きのタグを作り、H で push、Delete で消す
    h.command("git.tags", Value::Null);
    h.pump();
    assert!(h.all().contains("タグ (@ は注釈付き) (0)"), "{}", h.all());
    h.key(Key::Char('n'), KeyMods::default());
    h.typ("v1");
    h.key(Key::Tab, KeyMods::default());
    h.typ("release one");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("@ v1"), "{all}");
    assert!(all.contains("release one"), "{all}");
    assert_eq!(git(&repo, &["cat-file", "-t", "v1"]).unwrap().trim(), "tag");
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char('h'), KeyMods::default());
    h.pump();
    let remote_tags = git(&bare, &["tag"]).unwrap();
    assert_eq!(remote_tags.trim(), "v1");
    // remote から消す (確認の枠の既定は「やめる」)
    h.command("git.tag_delete_remote", Value::Null);
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert_eq!(git(&bare, &["tag"]).unwrap().trim(), "");
    h.key(Key::Delete, KeyMods::default());
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert_eq!(git(&repo, &["tag"]).unwrap().trim(), "");
    assert!(h.all().contains("タグ (@ は注釈付き) (0)"), "{}", h.all());

    // 名前とメール: 今の値が入っている。このリポジトリだけに設定する
    h.command("git.set_identity", Value::Null);
    h.pump();
    assert!(h.all().contains("Tester"), "{}", h.all());
    clear_field(&mut h);
    h.typ("Tester Two");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("このリポジトリだけ"), "{}", h.all());
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert_eq!(
        git(&repo, &["config", "--local", "user.name"])
            .unwrap()
            .trim(),
        "Tester Two"
    );

    // init: リポジトリの中では断る。外のフォルダを開いて init する
    h.command("git.init", Value::Null);
    h.pump();
    assert!(h.all().contains("もうリポジトリ"), "{}", h.all());
    // 対象はツリーで選んでいるフォルダ (ADR-0081)
    let fresh = base.join("fresh");
    std::fs::create_dir_all(fresh.join("sub")).unwrap();
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(fresh.to_string_lossy().as_ref()))]),
    );
    h.pump();
    if !h.all().contains(" fresh") {
        h.command("tree.toggle", Value::Null);
    }
    // ツリーの最初の行 (sub) を選んでいる
    h.command("git.init", Value::Null);
    assert!(h.all().contains("sub"), "{}", h.all());
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.pump();
    assert!(!fresh.join(".git").exists());
    let fresh = fresh.join("sub");
    assert!(fresh.join(".git").is_dir(), "{}", h.all());
    assert!(h.all().contains("リポジトリにしました"), "{}", h.all());

    // clone: 置く場所の既定は、根がリポジトリならその親
    h.command("git.clone", Value::Null);
    h.typ(&bare.to_string_lossy());
    h.key(Key::Tab, KeyMods::default());
    h.key(Key::Tab, KeyMods::default());
    h.typ("cl");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.pump();
    let cl = fresh.parent().unwrap().join("cl");
    // Windows の git は core.autocrlf で改行を CRLF にして取り出すことがある
    assert_eq!(
        std::fs::read_to_string(cl.join("a.txt"))
            .unwrap()
            .replace("\r\n", "\n"),
        "one\n"
    );
    assert!(h.all().contains("clone しました"), "{}", h.all());

    // サブモジュール: 印 S、変更の一覧の種類 S、Enter でそのフォルダを根にする
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["-c", "protocol.file.allow=always", "submodule", "add", "-q"])
        .arg(&bare)
        .arg("lib")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    git(&repo, &["commit", "-q", "-m", "sub"]);
    std::fs::write(repo.join("lib").join("a.txt"), "changed\n").unwrap();
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.pump();
    h.command("git.changes", Value::Null);
    h.pump();
    let all = h.all();
    assert!(all.contains("S  lib"), "{all}");
    assert!(all.contains("S*"), "{all}");
    h.command("cursor.doc_start", Value::Null);
    // 「変更」の見出しの次の行
    for _ in 0..4 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.pump();
    assert!(
        h.all().contains("サブモジュール lib を開きました"),
        "{}",
        h.all()
    );
    assert!(h.all().contains("git:lib:"), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn git_cherry_pick_revert_reset_and_rebase() {
    // v0.6.3: cherry-pick、revert、直前のコミットの取り消し、reset、rebase、対話の rebase (ADR-0082)
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-gitrewrite-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let base = std::path::absolute(&base).unwrap();
    let bare = base.join("origin.git");
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    if git(&base, &["init", "-q", "--bare", "-b", "main", "origin.git"]).is_none() {
        return;
    }
    git(&repo, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    let commit = |name: &str, msg: &str| {
        std::fs::write(repo.join(name), format!("{msg}\n")).unwrap();
        git(&repo, &["add", name]);
        git(&repo, &["commit", "-q", "-m", msg]);
    };
    commit("a.txt", "first");
    git(&repo, &["remote", "add", "origin", &bare.to_string_lossy()]);
    git(&repo, &["push", "-q", "-u", "origin", "main"]);
    git(&repo, &["switch", "-q", "-c", "feature"]);
    commit("f.txt", "feat");
    let feat = git(&repo, &["rev-parse", "--short=7", "HEAD"]).unwrap();
    let feat = feat.trim().to_owned();
    git(&repo, &["switch", "-q", "main"]);
    commit("b.txt", "second");
    commit("c.txt", "third");
    commit("d.txt", "fourth");
    let subjects = || git(&repo, &["log", "--format=%s"]).unwrap();

    let mut h = Harness::os(&base, 120, 30);
    h.app.set_self_exe(env!("CARGO_BIN_EXE_evoeditor").into());
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(repo.to_string_lossy().as_ref()))]),
    );
    h.pump();

    // cherry-pick: 入力欄でコミットを入れる
    h.command("git.cherry_pick", Value::Null);
    h.typ(&feat);
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("コミットを取り込みました"), "{}", h.all());
    assert!(repo.join("f.txt").exists());
    assert!(subjects().starts_with("feat\n"), "{}", subjects());

    // revert: 履歴の一番上の行で V
    h.command("git.log", Value::Null);
    h.pump();
    // 案内の行に入りきらない操作も、? の一覧にある (ADR-0089)
    h.key(Key::Char('?'), KeyMods::default());
    h.typ("cherry");
    assert!(h.all().contains("cherry-pick"), "{}", h.all());
    h.key(Key::Esc, KeyMods::default());
    // 使わない文字や、日本語入力のままの文字は、そのわけを知らせる (v0.6.4)
    h.key(Key::Char('い'), KeyMods::default());
    assert!(
        h.all().contains("日本語入力がオンのようです"),
        "{}",
        h.all()
    );
    h.key(Key::Char('q'), KeyMods::default());
    assert!(
        h.all().contains("「Q」はこの一覧では使いません"),
        "{}",
        h.all()
    );
    // 開いたときのカーソルは、最初のコミットの行にある
    h.key(Key::Char('v'), KeyMods::default());
    h.pump();
    assert!(h.all().contains("コミットを打ち消しました"), "{}", h.all());
    assert!(!repo.join("f.txt").exists());

    // 直前のコミットを取り消す: push していなければ確かめずに soft で戻す
    h.command("git.undo_last_commit", Value::Null);
    h.pump();
    assert!(
        h.all().contains("直前のコミットを取り消しました"),
        "{}",
        h.all()
    );
    assert!(subjects().starts_with("feat\n"), "{}", subjects());
    let staged = git(&repo, &["diff", "--cached", "--name-only"]).unwrap();
    assert_eq!(staged.trim(), "f.txt");

    // reset: 履歴の2行目で X、確認の枠で hard (捨てる変更はローカルの履歴に残す)
    git(&repo, &["reset", "-q", "--hard"]);
    std::fs::write(repo.join("a.txt"), "dirty\n").unwrap();
    h.command("git.log", Value::Null);
    h.pump();
    h.command("cursor.doc_start", Value::Null);
    for _ in 0..3 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Char('x'), KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("まで戻します"), "{all}");
    assert!(all.contains("soft"), "{all}");
    // 既定は「やめる」。1つ左が hard
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("戻しました"), "{}", h.all());
    assert!(subjects().starts_with("fourth\n"), "{}", subjects());
    assert_eq!(
        std::fs::read_to_string(repo.join("a.txt")).unwrap(),
        "first\n"
    );
    assert!(!repo.join("f.txt").exists());
    let mut kept = false;
    let mut stack = vec![base.join("local")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if std::fs::read_to_string(&p).is_ok_and(|t| t == "dirty\n") {
                kept = true;
            }
        }
    }
    assert!(kept, "捨てた変更がローカルの履歴にない");

    // reset mixed: 履歴の一覧の外では、入力欄で版を入れる。外れた変更は残る
    h.command(
        "file.open",
        Value::object([(
            "path",
            Value::from(repo.join("a.txt").to_string_lossy().as_ref()),
        )]),
    );
    h.pump();
    h.command("git.reset", Value::Null);
    h.typ("HEAD~1");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Left, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(subjects().starts_with("third\n"), "{}", subjects());
    let st = git(&repo, &["status", "--porcelain"]).unwrap();
    assert!(st.contains("?? d.txt"), "{st}");
    git(&repo, &["add", "d.txt"]);
    git(&repo, &["commit", "-q", "-m", "fourth"]);

    // rebase: ブランチの枠で feature を選ぶ
    h.command("git.rebase", Value::Null);
    h.pump();
    h.typ("feature");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    h.pump();
    assert!(h.all().contains("rebase しました"), "{}", h.all());
    assert_eq!(subjects(), "fourth\nthird\nsecond\nfeat\nfirst\n");

    // 対話の rebase: 履歴の feat の行で I。予定の一覧を文字のキーで直して Ctrl+D (ADR-0083)
    h.command("git.log", Value::Null);
    h.pump();
    h.command("cursor.doc_start", Value::Null);
    for _ in 0..5 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Char('i'), KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("S まとめる"), "{all}");
    assert!(all.contains("3 件 → 3 件"), "{all}");
    // カーソルは最初の予定の行。いちばん上は上とまとめられない
    h.key(Key::Char('s'), KeyMods::default());
    assert!(h.all().contains("上とまとめられません"), "{}", h.all());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char('s'), KeyMods::default());
    let all = h.all();
    assert!(all.contains("3 件 → 2 件"), "{all}");
    assert!(all.contains("└ まとめる"), "{all}");
    // 全角の英字 (日本語入力のまま) でも効く。Ctrl+Z で戻す
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char('Ｄ'), KeyMods::default());
    assert!(h.all().contains("3 件 → 1 件"), "{}", h.all());
    h.key(Key::Char('z'), KeyMods::CTRL);
    assert!(h.all().contains("3 件 → 2 件"), "{}", h.all());
    // 並べ替え: Shift+↑ で上へ、Shift+↓ で戻す
    let shift = KeyMods {
        shift: true,
        ..KeyMods::default()
    };
    h.key(Key::Up, shift);
    let all = h.all();
    let (third, fourth) = (all.find("third").unwrap(), all.find("fourth").unwrap());
    assert!(fourth < third, "{all}");
    h.key(Key::Down, shift);
    // R: その場で件名を直す
    h.key(Key::Char('r'), KeyMods::default());
    clear_field(&mut h);
    h.typ("fourth fixed");
    h.key(Key::Enter, KeyMods::default());
    assert!(h.all().contains("→ 「fourth fixed」"), "{}", h.all());
    // Ctrl+D: 結果を見せて確かめてから始める。件名は止まったところで自動で直して続ける
    h.key(Key::Char('d'), KeyMods::CTRL);
    assert!(
        h.all()
            .contains("3 件のコミットを 2 件にして rebase します"),
        "{}",
        h.all()
    );
    h.key(Key::Char('1'), KeyMods::default());
    h.pump();
    h.pump();
    h.pump();
    assert!(h.all().contains("rebase しました"), "{}", h.all());
    assert!(!repo.join(".git").join("rebase-merge").exists());
    let log = subjects();
    assert_eq!(log, "fourth fixed\nsecond\nfeat\nfirst\n", "{log}");
    let body = git(&repo, &["log", "-1", "--format=%B", "HEAD~1"]).unwrap();
    assert!(body.contains("third"), "{body}");
    for f in ["b.txt", "c.txt", "d.txt", "f.txt"] {
        assert!(repo.join(f).exists(), "{f}");
    }

    // push 済みのコミットを取り消すときは確かめる (既定は「やめる」)
    git(&repo, &["push", "-q", "-f", "origin", "main"]);
    h.command("git.undo_last_commit", Value::Null);
    h.pump();
    assert!(h.all().contains("push 済み"), "{}", h.all());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(subjects().starts_with("fourth fixed\n"), "{}", subjects());
    let _ = std::fs::remove_dir_all(&base);
}

/// 入力欄の今の欄を空にする。
/// v0.6.7 の試験の準備: `base` と、設定を済ませた空のリポジトリ `base/repo`。
fn more_repo(name: &str) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("repo")).unwrap();
    // Windows の一時フォルダは短い名前 (`RUNNER~1`) のことがある。git は長い名前で返すので、
    // 信頼したフォルダと比べられるように、先に長い名前にそろえる
    let base = std::fs::canonicalize(&base).unwrap();
    let base = match base.to_string_lossy().strip_prefix(r"\\?\") {
        Some(rest) => std::path::PathBuf::from(rest),
        None => base.clone(),
    };
    let repo = base.join("repo");
    git(&repo, &["init", "-q", "-b", "main"])?;
    for (k, v) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&repo, &["config", k, v]);
    }
    Some((base, repo))
}

fn more_commit(repo: &std::path::Path, name: &str, text: &str, msg: &str) {
    let p = repo.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", msg]);
}

fn open_folder(h: &mut Harness, dir: &std::path::Path) {
    use evo_app::ui::Value;
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(dir.to_string_lossy().as_ref()))]),
    );
    h.pump();
}

/// 確認の枠で、既定の「やめる」から左へ `n` 個動いて選ぶ。
fn choose_left(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.key(Key::Left, KeyMods::default());
    }
    h.key(Key::Enter, KeyMods::default());
    h.pump();
}

/// reflog、作業ツリー、二分探索 (v0.6.7。ADR-0086)。
#[test]
fn git_reflog_worktrees_and_bisect() {
    use evo_app::ui::Value;
    let Some((base, repo)) = more_repo("gitmore") else {
        return;
    };
    for i in 0..=8 {
        more_commit(&repo, "n.txt", &format!("{i}\n"), &format!("c{i}"));
    }
    more_commit(&repo, "lost.txt", "x\n", "lost");
    git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
    // 一時フォルダのパスが長い OS (macOS) でも、一覧の行の終わりまで見えるように広くする
    let mut h = Harness::os(&base, 200, 30);
    open_folder(&mut h, &repo);

    // reflog: 消えたコミットの行で N を押して、ブランチとして戻す
    h.command("git.reflog", Value::Null);
    h.pump();
    let all = h.all();
    assert!(all.contains("HEAD の動いた記録 (11)"), "{all}");
    assert!(all.contains("HEAD@{1}"), "{all}");
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char('n'), KeyMods::default());
    h.typ("rescued");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(repo.join("lost.txt").exists(), "{}", h.all());
    git(&repo, &["switch", "-q", "main"]);

    // 作業ツリー: 空のフォルダの欄なら、リポジトリの隣に作る
    h.command("git.worktrees", Value::Null);
    h.pump();
    assert!(h.all().contains("(* は今の場所) (1)"), "{}", h.all());
    h.key(Key::Char('n'), KeyMods::default());
    h.typ("feat/x");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let wt = base.join("repo-feat-x");
    assert!(wt.join("n.txt").exists(), "{}", h.all());
    assert!(h.all().contains("ツリーで開きますか"), "{}", h.all());
    choose_left(&mut h, 0);
    assert!(h.all().contains("feat/x"), "{}", h.all());
    // 今の作業ツリーは消せない
    h.key(Key::Delete, KeyMods::default());
    assert!(h.all().contains("元の作業ツリーには"), "{}", h.all());
    // 開くと、そのブランチになる。ブランチの名前は元の `.git` から分かる
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("git:feat/x"), "{}", h.all());
    open_folder(&mut h, &repo);
    // 変更が残っていれば、件数を見せて尋ねる
    std::fs::write(wt.join("new.txt"), "x\n").unwrap();
    h.command("git.worktrees", Value::Null);
    h.pump();
    h.command("cursor.doc_start", Value::Null);
    for _ in 0..3 {
        h.key(Key::Down, KeyMods::default());
    }
    h.key(Key::Char('l'), KeyMods::default());
    h.pump();
    assert!(h.all().contains("[ロック中]"), "{}", h.all());
    h.key(Key::Delete, KeyMods::default());
    assert!(h.all().contains("ロックしているので"), "{}", h.all());
    h.key(Key::Char('l'), KeyMods::default());
    h.pump();
    h.key(Key::Delete, KeyMods::default());
    h.pump();
    let all = h.all();
    assert!(all.contains("変更が 1 件あります"), "{all}");
    assert!(all.contains("new.txt"), "{all}");
    choose_left(&mut h, 1);
    if h.all().contains("ごみ箱へ送れない場所") {
        // ごみ箱のない環境では、変更があるうちは git にも消させない
        choose_left(&mut h, 1);
        assert!(h.all().contains("消していません"), "{}", h.all());
        std::fs::remove_dir_all(&wt).unwrap();
        h.command("git.worktree_prune", Value::Null);
        h.pump();
    }
    assert!(!wt.exists(), "{}", h.all());
    let list = git(&repo, &["worktree", "list"]).unwrap();
    assert_eq!(list.lines().count(), 1, "{list}");

    // 二分探索: c6 から悪いことにする
    h.command("git.bisect", Value::Null);
    h.pump();
    assert!(h.all().contains("二分探索はしていません"), "{}", h.all());
    h.key(Key::Char('n'), KeyMods::default());
    h.typ("HEAD~8");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("|BISECTING"), "{}", h.all());
    assert!(h.all().contains("原因の候補"), "{}", h.all());
    // 続けるは、印を付けるように案内する
    h.command("git.continue", Value::Null);
    h.pump();
    assert!(h.all().contains("良いか悪いか"), "{}", h.all());
    for _ in 0..5 {
        if h.all().contains("原因のコミットは") {
            break;
        }
        let n = std::fs::read_to_string(repo.join("n.txt")).unwrap();
        let bad = n.trim().parse::<u32>().unwrap() >= 6;
        h.key(Key::Char(if bad { 'b' } else { 'g' }), KeyMods::default());
        h.pump();
    }
    let c6 = git(&repo, &["rev-parse", "--short=7", "main~2"]).unwrap();
    assert!(
        h.all().contains(&format!("原因のコミットは {}", c6.trim())),
        "{}",
        h.all()
    );
    choose_left(&mut h, 1);
    assert!(h.all().contains("二分探索を終えて"), "{}", h.all());
    assert!(!h.all().contains("|BISECTING"), "{}", h.all());
    assert_eq!(
        git(&repo, &["branch", "--show-current"]).unwrap().trim(),
        "main"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// パッチを作る、当てる (v0.6.7。ADR-0086)。
#[test]
fn git_patches() {
    use evo_app::ui::Value;
    let Some((base, repo)) = more_repo("gitpatch") else {
        return;
    };
    more_commit(&repo, "a.txt", "one\ntwo\nthree\n", "first");
    more_commit(&repo, "a.txt", "one\nTWO\nthree\n", "second");
    let mut h = Harness::os(&base, 160, 30);
    open_folder(&mut h, &repo);

    // 履歴の行で E: そのコミットをパッチにする
    let out = base.join("out");
    h.command("git.log", Value::Null);
    h.pump();
    h.key(Key::Char('e'), KeyMods::default());
    h.key(Key::Tab, KeyMods::default());
    clear_field(&mut h);
    clear_field(&mut h);
    h.typ(&out.to_string_lossy());
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("パッチを 1 件作りました"), "{}", h.all());
    let patch = out.join("0001-second.patch");
    assert!(patch.exists());

    // コミットとして当てる
    git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
    let apply = |h: &mut Harness, p: &std::path::Path| {
        h.command("git.patch_apply", Value::Null);
        h.typ(&p.to_string_lossy());
        h.key(Key::Enter, KeyMods::default());
        h.pump();
    };
    h.command("git.changes", Value::Null);
    h.pump();
    apply(&mut h, &patch);
    let all = h.all();
    assert!(all.contains("コミット 1 件、ファイル 1 件"), "{all}");
    choose_left(&mut h, 2);
    assert!(h.all().contains("コミットとして当てました"), "{}", h.all());
    let subjects = || git(&repo, &["log", "--format=%s"]).unwrap();
    assert_eq!(subjects(), "second\nfirst\n");

    // 競合したら状態表示に出し、「中止」で元に戻る
    git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
    more_commit(&repo, "a.txt", "one\nother\nthree\n", "other");
    apply(&mut h, &patch);
    choose_left(&mut h, 2);
    assert!(h.all().contains("|AM 1/1"), "{}", h.all());
    h.command("git.abort", Value::Null);
    choose_left(&mut h, 1);
    assert!(!h.all().contains("|AM"), "{}", h.all());
    assert_eq!(subjects(), "other\nfirst\n");

    // 変更だけ: 当たらなければ何も変えず、3方向を尋ねる
    apply(&mut h, &patch);
    choose_left(&mut h, 1);
    assert!(h.all().contains("3方向で当てますか"), "{}", h.all());
    choose_left(&mut h, 0);
    assert_eq!(git(&repo, &["status", "--porcelain"]).unwrap(), "");

    // 手元の変更をパッチにして、捨てた後に当てる
    std::fs::write(repo.join("a.txt"), "one\nother\nTHREE\n").unwrap();
    h.command("git.stage_all", Value::Null);
    h.pump();
    h.command("git.patch_from_changes", Value::Null);
    h.pump();
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    let file = base.join("repo-changes.patch");
    assert!(file.exists(), "{}", h.all());
    // もうあるファイルには書かない
    h.command("git.patch_from_changes", Value::Null);
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("同じ名前のファイル"), "{}", h.all());
    git(&repo, &["reset", "-q", "--hard"]);
    apply(&mut h, &file);
    choose_left(&mut h, 1);
    assert!(h.all().contains("変更を当てました"), "{}", h.all());
    assert_eq!(
        std::fs::read_to_string(repo.join("a.txt")).unwrap(),
        "one\nother\nTHREE\n"
    );
    // パッチでないファイル
    apply(&mut h, &repo.join("a.txt"));
    assert!(h.all().contains("パッチとして読めません"), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

/// 部分的な clone と sparse checkout (v0.6.7。ADR-0086)。
#[test]
fn git_partial_clone_and_sparse_checkout() {
    use evo_app::ui::Value;
    let Some((base, repo)) = more_repo("gitsparse") else {
        return;
    };
    git(&repo, &["config", "uploadpack.allowFilter", "true"]);
    for f in ["root.txt", "a/x/1.txt", "a/y/2.txt", "b/3.txt"] {
        more_commit(&repo, f, "x\n", f);
    }
    more_commit(&repo, ".gitignore", ".env\n", "ignore");
    let mut h = Harness::os(&base, 160, 30);
    open_folder(&mut h, &repo);

    let path = repo.to_string_lossy().replace('\\', "/");
    let url = format!(
        "file://{}{path}",
        if path.starts_with('/') { "" } else { "/" }
    );
    h.command("git.clone_partial", Value::Null);
    h.typ(&url);
    h.key(Key::Tab, KeyMods::default());
    h.key(Key::Tab, KeyMods::default());
    h.typ("part");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(h.all().contains("どこまで取ってきますか"), "{}", h.all());
    choose_left(&mut h, 1);
    h.pump();
    let part = base.join("part");
    assert!(part.join("root.txt").exists(), "{}", h.all());
    assert!(!part.join("a").exists());
    assert!(h.all().contains("一番上のファイルだけ"), "{}", h.all());

    // 取り出すフォルダを選ぶ: a を開いて、a/y だけに印を付ける
    h.command("git.sparse", Value::Null);
    h.pump();
    let all = h.all();
    assert!(all.contains("一部だけを取り出しています"), "{all}");
    assert!(all.contains("[ ] ▸ a/"), "{all}");
    h.key(Key::Enter, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Char(' '), KeyMods::default());
    let all = h.all();
    assert!(all.contains("[-] ▾ a/"), "{all}");
    assert!(all.contains("[x]     y/"), "{all}");
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.pump();
    assert!(h.all().contains("1 件と、その上"), "{}", h.all());
    choose_left(&mut h, 1);
    assert!(part.join("a/y/2.txt").exists(), "{}", h.all());
    assert!(!part.join("a/x").exists() && !part.join("b").exists());

    // 外すフォルダに無視されたファイルがあれば、確認の枠で知らせる
    std::fs::write(part.join("a/y/.env"), "secret\n").unwrap();
    h.command("git.sparse", Value::Null);
    h.pump();
    h.key(Key::Char(' '), KeyMods::default());
    h.key(Key::Char(' '), KeyMods::default());
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.pump();
    let all = h.all();
    assert!(all.contains("無視しているファイルが 1 件"), "{all}");
    assert!(all.contains(".env"), "{all}");
    choose_left(&mut h, 0);
    assert!(part.join("a/y/2.txt").exists());

    // 全部に戻す
    h.key(Key::Char('x'), KeyMods::default());
    choose_left(&mut h, 1);
    assert!(part.join("b/3.txt").exists(), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

/// Git LFS (v0.6.7。ADR-0086)。git-lfs がなければ、案内だけを確かめる。
#[test]
fn git_lfs_patterns_and_files() {
    use evo_app::ui::Value;
    let Some((base, repo)) = more_repo("gitlfs") else {
        return;
    };
    more_commit(&repo, "a.txt", "one\n", "first");
    let has_lfs = std::process::Command::new("git")
        .args(["lfs", "version"])
        .output()
        .is_ok_and(|o| o.status.success());
    let mut h = Harness::os(&base, 160, 30);
    open_folder(&mut h, &repo);
    h.command("git.lfs", Value::Null);
    h.pump();
    if !has_lfs {
        assert!(h.all().contains("git-lfs が見つかりません"), "{}", h.all());
        return;
    }
    assert!(
        h.all().contains("LFS で扱うファイルの形 (0)"),
        "{}",
        h.all()
    );
    h.key(Key::Char('i'), KeyMods::default());
    h.pump();
    h.key(Key::Char('t'), KeyMods::default());
    h.typ("*.bin");
    h.key(Key::Enter, KeyMods::default());
    h.pump();
    assert!(
        h.all().contains("LFS で扱うファイルの形 (1)"),
        "{}",
        h.all()
    );
    more_commit(&repo, "日本.bin", &"x".repeat(2000), "bin");
    h.command("git.lfs", Value::Null);
    h.pump();
    let all = h.all();
    assert!(all.contains("日本.bin"), "{all}");
    assert!(all.contains("2.0 KB"), "{all}");
    // 形の行で Delete
    h.command("cursor.doc_start", Value::Null);
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.key(Key::Delete, KeyMods::default());
    choose_left(&mut h, 1);
    assert!(
        h.all().contains("LFS で扱うファイルの形 (0)"),
        "{}",
        h.all()
    );
    let _ = std::fs::remove_dir_all(&base);
}

fn clear_field(h: &mut Harness) {
    for _ in 0..80 {
        h.key(Key::Backspace, KeyMods::default());
    }
}

/// ツリーのキーの案内、文脈メニュー、見出し「ツリー」(v0.6.5。ADR-0084)。
#[test]
fn file_tree_hint_and_context_menu() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::Ja, 80, 30);
    h.fs.put(wp("C:\\work\\proj\\a.txt"), b"a\n");
    h.fs.put(wp("C:\\work\\proj\\.env"), b"x\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\proj").as_str()))]),
    );
    h.pump();
    let all = h.all();
    // 区画の一番下にキーの案内
    assert!(all.contains("? メニュー"), "{all}");
    assert!(all.contains(".env"), "{all}");
    // フォーカスがあれば見出しと選んでいる行を反転、なければ選んでいる行は下線 (16 色)
    let look = |h: &Harness| {
        let s = h.fe.screen().unwrap();
        [(28, 0), (28, 1)].map(|(x, y)| {
            let st = s.cell(x, y).unwrap().style;
            (st.reverse, st.underline)
        })
    };
    assert_eq!(look(&h), [(true, false), (true, false)]);
    h.key(Key::Esc, KeyMods::default());
    assert_eq!(look(&h), [(false, false), (false, true)]);
    h.command("tree.toggle", Value::Null);
    // 隠しファイルを隠す
    h.command("tree.toggle_hidden", Value::Null);
    h.pump();
    assert!(!h.all().contains(".env"), "{}", h.all());
    // 文脈メニュー
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Char('.'), KeyMods::default());
    let all = h.all();
    assert!(all.contains("その他") && !all.contains("複製"), "{all}");
    // 子は、その項目の下に開く (ADR-0117)
    h.key(Key::Up, KeyMods::default());
    h.key(Key::Right, KeyMods::default());
    let all = h.all();
    assert!(all.contains("複製"), "{all}");
    if std::env::var_os("EVO_SHOW").is_some() {
        eprintln!("{all}");
    }
    h.key(Key::Esc, KeyMods::default());
    // メニューの見出し「ツリー」
    h.key(Key::F(10), KeyMods::default());
    h.key(Key::Char('t'), KeyMods::default());
    let all = h.all();
    assert!(all.contains("ツリー(T)"), "{all}");
    assert!(all.contains("根のフォルダ"), "{all}");
    if std::env::var_os("EVO_SHOW").is_some() {
        eprintln!("{all}");
    }
}

// ---- v0.6.8 (ADR-0087) ----

fn mouse(kind: MouseKind, col: u16, row: u16) -> TermEvent {
    TermEvent::Mouse {
        kind,
        button: MouseButton::Left,
        mods: KeyMods::default(),
        col,
        row,
    }
}

#[test]
fn tab_key_follows_editorconfig_on_disk() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::Ja, 60, 8);
    h.fs.put(
        wp("C:\\work\\.editorconfig"),
        b"root = true\n[*.txt]\nindent_style = space\nindent_size = 2\n",
    );
    h.fs.put(
        wp("C:\\work\\p\\.editorconfig"),
        b"[docs/**.txt]\nindent_size = 3\n",
    );
    for (name, want) in [("p\\docs\\a.txt", "   x\n"), ("p\\a.txt", "  x\n")] {
        let path = wp(&format!("C:\\work\\{name}"));
        h.fs.put(&path, b"x\n");
        h.command(
            "file.open",
            Value::object([("path", Value::from(path.as_str()))]),
        );
        h.key(Key::Tab, KeyMods::default());
        h.command("file.save", Value::Null);
        assert_eq!(h.fs.get_string(&path).as_deref(), Some(want), "{name}");
    }
}

#[test]
fn wheel_scrolls_help_and_palette() {
    let mut h = Harness::new(Lang::Ja, 60, 12);
    let wheel = |down| TermEvent::Scroll {
        lines: if down { 3 } else { -3 },
        col: 10,
        row: 5,
        cols: 0,
    };
    h.command("help.show", evo_app::ui::Value::Null);
    assert!(h.app.core().shell().help.is_some());
    let first = h.all();
    h.send(vec![wheel(true)]);
    let second = h.all();
    assert_ne!(first, second);
    h.send(vec![wheel(false)]);
    assert_eq!(h.all(), first);
    // 終わりで止まる (行き過ぎた分だけ戻りが遅れることはない)
    for _ in 0..300 {
        h.send(vec![wheel(true)]);
    }
    let last = h.all();
    h.send(vec![wheel(true)]);
    assert_eq!(h.all(), last);
    h.send(vec![wheel(false)]);
    assert_ne!(h.all(), last);
    h.key(Key::Esc, KeyMods::default());
    assert!(h.app.core().shell().help.is_none());
    // パレット: 候補の選択を送る
    h.key(Key::F(1), KeyMods::default());
    let sel = |h: &Harness| h.app.core().shell().palette.unwrap().selected;
    let from = sel(&h);
    h.send(vec![wheel(true)]);
    assert!(sel(&h) > from);
}

#[test]
fn drag_past_the_pane_and_release_on_the_status_row() {
    use evo_app::ui::{Event, PointerKind};
    let mut h = Harness::new(Lang::En, 30, 6);
    let text: String = (1..=30).map(|i| format!("l{i}\n")).collect();
    h.send(vec![TermEvent::Paste(text)]);
    h.key(Key::Home, KeyMods::CTRL);
    // 状態表示の行 (5行目) は、編集の区画 (0〜4) の1行下
    let overflow = |h: &mut Harness, e: TermEvent| {
        h.fe.map_input(e).into_iter().find_map(|e| match e {
            Event::Pointer(p) => Some((p.kind, p.overflow)),
            _ => None,
        })
    };
    h.send(vec![mouse(MouseKind::Press, 4, 2)]);
    let e = mouse(MouseKind::Drag, 4, 3);
    assert_eq!(overflow(&mut h, e), Some((PointerKind::Drag, 0)));
    let e = mouse(MouseKind::Drag, 4, 5);
    assert_eq!(overflow(&mut h, e), Some((PointerKind::Drag, 1)));
    // 画面の一番上まで引いたら、上へ出たとみなす
    let e = mouse(MouseKind::Drag, 4, 0);
    assert_eq!(overflow(&mut h, e), Some((PointerKind::Drag, -1)));
    // 状態表示の上で離しても、選択を終える
    let e = mouse(MouseKind::Release, 4, 5);
    assert_eq!(overflow(&mut h, e), Some((PointerKind::Release, 0)));
}

#[test]
fn hidden_notices_and_input_selection_are_drawn() {
    use evo_app::ui::{Message, Notice};
    let mut h = Harness::new(Lang::Ja, 70, 10);
    for id in ["tui-legacy-console", "notice-other-process"] {
        h.app.notify(Notice::warning(Message::new(id)));
    }
    h.pump();
    assert!(h.all().contains("(ほか 1 件: Ctrl+K W)"), "{}", h.all());
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Char('w'), KeyMods::default());
    let all = h.all();
    assert!(all.contains("警告"), "{all}");
    h.key(Key::Esc, KeyMods::default());
    // 入力欄は場面ごとの見出しで、選んだ文字の地の色が変わる
    h.key(Key::Char('g'), KeyMods::CTRL);
    let all = h.all();
    assert!(all.contains("行番号で移動"), "{all}");
    let selected = |h: &Harness| {
        h.app.core().shell().input.unwrap().fields[0]
            .selection
            .clone()
    };
    assert_eq!(selected(&h), Some(0..1));
    let drawn = |h: &mut Harness| {
        h.fe.invalidate();
        h.render()
    };
    let before = drawn(&mut h);
    h.key(Key::End, KeyMods::default());
    assert_eq!(selected(&h), None);
    // 文字は同じで、色だけが変わる
    assert_eq!(h.all(), all);
    assert_ne!(drawn(&mut h), before);
}

// ---- v0.6.9 (ADR-0088)

fn arg(name: &str, v: impl Into<evo_app::ui::Value>) -> evo_app::ui::Value {
    evo_app::ui::Value::object([(name, v.into())])
}

const NO: KeyMods = KeyMods {
    shift: false,
    ctrl: false,
    alt: false,
};

impl Harness {
    /// `C:\\work` にファイルを置いて開く。
    fn open(&mut self, name: &str, text: &str) -> String {
        let path = wp(&format!("C:\\work\\{name}"));
        self.fs.put(&path, text.as_bytes());
        self.reopen(&path);
        path
    }

    fn reopen(&mut self, path: &str) {
        self.command("file.open", arg("path", path));
        self.pump();
    }

    /// Ctrl+K に続けて押す。
    fn chord(&mut self, k: Key, m: KeyMods) {
        self.key(Key::Char('k'), KeyMods::CTRL);
        self.key(k, m);
        self.pump();
    }

    fn run(&mut self, id: &str) {
        self.command(id, evo_app::ui::Value::Null);
    }

    fn text(&self) -> String {
        let c = self.app.core();
        c.document(c.main_document())
            .unwrap()
            .text
            .to_string_lossless()
    }

    /// 前に出ているタブの名前。
    fn title(&self) -> String {
        self.app
            .core()
            .document(self.app.core().main_document())
            .unwrap()
            .path
            .as_ref()
            .map_or_default(|p| p.file_name().unwrap().to_string_lossy().into_owned())
    }

    /// 画面で `s` が始まる桁と行。
    fn find(&self, s: &str) -> (u16, u16) {
        let scr = self.fe.screen().unwrap();
        for y in 0..scr.height {
            let row = scr.row_text(y);
            if let Some(i) = row.find(s) {
                return (scr.text_width(&row[..i]), y);
            }
        }
        panic!("{s} がない:\n{}", self.all());
    }

    fn click_on(&mut self, s: &str) {
        let (x, y) = self.find(s);
        click(self, x, y);
        self.pump();
    }

    /// 押して、動かして、離す。
    fn drag(&mut self, from: (u16, u16), to: (u16, u16)) {
        self.send(vec![mouse(MouseKind::Press, from.0, from.1)]);
        self.send(vec![mouse(MouseKind::Drag, to.0, to.1)]);
        self.send(vec![mouse(MouseKind::Release, to.0, to.1)]);
        self.pump();
    }

    fn field(&self, i: usize) -> String {
        self.app.core().shell().input.expect("入力欄").fields[i]
            .text
            .clone()
    }

    fn caret(&self) -> (u16, u16) {
        match self.cursor() {
            CursorState::Bar(x, y) => (x, y),
            c => panic!("{c:?}\n{}", self.all()),
        }
    }

    fn notice(&self, s: &str) -> bool {
        self.all().contains(s)
    }
}

#[test]
fn home_and_end_stop_at_the_wrapped_row_first() {
    let mut h = Harness::new(Lang::En, 24, 8);
    h.open("a.txt", &format!("  {}\n", "abcdefgh ".repeat(5)));
    let top = h.caret();
    h.chord(Key::Char('z'), NO);
    h.key(Key::Down, NO);
    let row = h.caret().1;
    assert!(row > top.1, "{}", h.all());
    h.key(Key::Right, NO);
    h.key(Key::Right, NO);
    // 1回目は画面の行、2回目は論理行
    h.key(Key::Home, NO);
    assert_eq!(h.caret().1, row);
    let start = h.caret().0;
    h.key(Key::End, NO);
    assert_eq!(h.caret().1, row);
    assert!(h.caret().0 > start);
    h.key(Key::End, NO);
    assert!(h.caret().1 > row, "{}", h.all());
    // 論理行の頭では、字下げの後ろと行の頭を行き来する
    for _ in 0..2 {
        h.key(Key::Home, NO);
    }
    assert_eq!(h.caret(), (top.0 + 2, top.1), "{}", h.all());
    h.key(Key::Home, NO);
    assert_eq!(h.caret(), top);
}

#[test]
fn palette_input_can_be_edited_in_the_middle() {
    let mut h = Harness::new(Lang::En, 60, 14);
    h.key(Key::F(1), NO);
    let input = |h: &Harness| h.app.core().shell().palette.unwrap().query;
    h.typ("open folder");
    h.key(Key::Left, KeyMods::CTRL);
    h.typ("a ");
    assert_eq!(input(&h), "open a folder");
    h.key(Key::Backspace, KeyMods::CTRL);
    assert_eq!(input(&h), "open folder");
    h.key(Key::Home, KeyMods::SHIFT);
    assert_eq!(
        h.app.core().shell().palette.unwrap().selection,
        Some(0..5),
        "{}",
        h.all()
    );
    h.key(Key::Delete, NO);
    assert_eq!(input(&h), "folder");
    h.key(Key::Char('a'), KeyMods::CTRL);
    h.send(vec![TermEvent::Paste("go to line".into())]);
    assert_eq!(input(&h), "go to line");
    h.chord(Key::Backspace, NO);
    assert_eq!(input(&h), "go to ");
}

#[test]
fn matching_bracket_is_drawn_and_jumped_to() {
    let mut h = Harness::new(Lang::En, 60, 8);
    h.open("a.txt", "f(a, [b])\nx「い（ろ）」\n");
    let left = h.caret().0;
    h.key(Key::Right, NO);
    h.chord(Key::Char(']'), NO);
    assert_eq!(h.caret().0, left + 8);
    // 両方の括弧に色が付く
    let bold = |h: &Harness, x: u16| h.fe.screen().unwrap().cell(x, 0).unwrap().style.bold;
    assert!(bold(&h, left + 1) && bold(&h, left + 8));
    assert!(!bold(&h, left + 5));
    h.chord(Key::Char(']'), NO);
    assert_eq!(h.caret().0, left + 1);
    h.key(Key::Home, NO);
    h.chord(Key::Char(']'), NO);
    assert!(h.notice("no matching bracket"), "{}", h.all());
}

#[test]
fn save_tidies_only_when_turned_on() {
    let mut h = Harness::new(Lang::En, 70, 8);
    let p = h.open("a.txt", "a  \r\nb\t\r\nc");
    h.typ("x");
    h.run("file.save");
    assert_eq!(h.fs.get_string(&p).as_deref(), Some("xa  \r\nb\t\r\nc"));
    // 設定を画面の中で保存すると、すぐ効く (06 §6.5)
    h.run("settings.open");
    h.pump();
    h.key(Key::Char('a'), KeyMods::CTRL);
    h.send(vec![TermEvent::Paste(
        "version = 1\n[editor]\ntrim_trailing_whitespace = true\ninsert_final_newline = true\n"
            .into(),
    )]);
    h.run("file.save");
    h.pump();
    assert!(h.notice("Settings applied."), "{}", h.all());
    h.reopen(&p);
    h.typ("y");
    h.run("file.save");
    assert_eq!(h.fs.get_string(&p).as_deref(), Some("xya\r\nb\r\nc\r\n"));
    // 整えた分は1回で戻る
    h.run("edit.undo");
    assert_eq!(h.text(), "xya  \r\nb\t\r\nc");
}

#[test]
fn settings_are_applied_and_restart_is_told() {
    let mut h = Harness::new(Lang::En, 80, 10);
    // 見た目の差し替えと、表示の言語の決め直しを頼まれる (起動のときと同じ言語にする)
    let called = Arc::new(std::sync::Mutex::new(0));
    let c = called.clone();
    h.app.set_settings_hook(Box::new(move |s| {
        *c.lock().unwrap() += 1;
        s.ui_language = evo_app::UiLanguage::En;
        Vec::new()
    }));
    h.open("a.txt", "a\n");
    h.run("settings.open");
    h.pump();
    let config = h
        .app
        .core()
        .document(h.app.core().main_document())
        .unwrap()
        .path
        .clone()
        .unwrap();
    let write = |h: &mut Harness, text: &str| {
        h.key(Key::Char('a'), KeyMods::CTRL);
        h.send(vec![TermEvent::Paste(text.into())]);
        h.run("file.save");
        h.pump();
    };
    write(
        &mut h,
        "version = 1\n[display]\nwrap = true\n[syntax]\nenabled = false\n",
    );
    assert!(
        h.notice("Restart evoeditor to apply syntax.enabled"),
        "{}",
        h.all()
    );
    assert!(h.app.core().settings().wrap);
    // 読めない書き方なら、今の設定のまま
    write(&mut h, "version = 1\n[display\n");
    assert!(!h.notice("Settings applied"), "{}", h.all());
    assert!(h.app.core().settings().wrap);
    assert_eq!(*called.lock().unwrap(), 1);
    // 外で書き換えたら、読み直しのコマンドで効く
    h.fs.put(config, b"version = 1\n[display]\nwrap = false\n");
    h.pump();
    assert!(h.app.core().settings().wrap);
    h.run("settings.reload");
    h.pump();
    assert!(!h.app.core().settings().wrap);
    assert_eq!(*called.lock().unwrap(), 2);
}

#[test]
fn own_snippets_work_right_after_saving_the_file() {
    let mut h = Harness::new(Lang::En, 90, 24);
    h.open("a.rs", "// x\n");
    h.run("snippet.edit");
    h.pump();
    // ファイルがなければ、書き方の例を入れた未保存の文書
    assert!(h.text().contains("prefix = \"todo\""), "{}", h.text());
    h.run("file.save");
    h.pump();
    assert!(h.notice("Settings applied"), "{}", h.all());
    h.run("tab.close");
    h.key(Key::End, KeyMods::CTRL);
    // 一覧から選ぶ
    h.key(Key::Char('k'), KeyMods::CTRL);
    h.key(Key::Char('S'), KeyMods::SHIFT);
    assert!(h.all().contains("fn ${1:name}($2) {"), "{}", h.all());
    h.typ("fn");
    h.key(Key::Enter, NO);
    assert!(h.all().contains("Tab for next (1/3)"), "{}", h.all());
    h.typ("run");
    h.key(Key::Tab, NO);
    h.typ("x: u8");
    h.key(Key::Tab, NO);
    h.typ("y");
    assert_eq!(h.text(), "// x\nfn run(x: u8) {\n\ty\n}");
    // 打って補完からも入る
    h.key(Key::End, KeyMods::CTRL);
    h.typ(" todo");
    assert!(h.all().contains("Snippet TODO"), "{}", h.all());
    h.key(Key::Tab, NO);
    h.typ("me");
    h.key(Key::Tab, NO);
    assert!(h.text().ends_with(" TODO(me): "), "{}", h.text());
}

#[test]
fn path_field_completes_with_tab() {
    let mut h = Harness::new(Lang::En, 70, 14);
    h.open("alpha.txt", "one\n");
    h.fs.put(wp("C:\\work\\alphabet.txt"), b"two\n");
    h.fs.put(wp("C:\\work\\beta\\inner.txt"), b"three\n");
    h.key(Key::Char('o'), KeyMods::CTRL);
    let base = h.field(0);
    let sep = std::path::MAIN_SEPARATOR;
    assert!(base.ends_with(sep), "{base}");
    // 2つに合う: 共通の所まで補い、候補を並べる
    h.typ("al");
    h.key(Key::Tab, NO);
    h.pump();
    assert_eq!(h.field(0), format!("{base}alpha"));
    assert!(h.notice(" alpha.txt  alphabet.txt"), "{}", h.all());
    h.key(Key::Down, NO);
    assert!(h.field(0).ends_with(".txt"), "{}", h.field(0));
    // 1つに合うフォルダ: 区切りまで付け、その中へ続けられる
    h.key(Key::Char('a'), KeyMods::CTRL);
    h.typ(&format!("{base}b"));
    h.key(Key::Tab, NO);
    h.pump();
    assert_eq!(h.field(0), format!("{base}beta{sep}"));
    h.key(Key::Tab, NO);
    h.pump();
    assert_eq!(h.field(0), format!("{base}beta{sep}inner.txt"));
    h.key(Key::Enter, NO);
    h.pump();
    assert_eq!(h.text(), "three\n");
}

#[test]
fn search_takes_the_word_and_recalls_terms() {
    let mut h = Harness::new(Lang::En, 70, 10);
    h.open("a.txt", "alpha beta\n\nalpha gamma\n");
    h.key(Key::Char('f'), KeyMods::CTRL);
    assert_eq!(h.field(0), "alpha");
    h.key(Key::Enter, NO);
    h.key(Key::Char('a'), KeyMods::CTRL);
    h.typ("gamma");
    h.key(Key::Enter, NO);
    // ↑ で前の語、↓ で打ちかけへ戻る
    h.typ("x");
    h.key(Key::Up, NO);
    assert_eq!(h.field(0), "gamma");
    h.key(Key::Up, NO);
    assert_eq!(h.field(0), "alpha");
    h.key(Key::Down, NO);
    h.key(Key::Down, NO);
    assert_eq!(h.field(0), "gammax");
    h.key(Key::Esc, NO);
    // 単語のない所では、前に探した語 (打って閉じたものも覚える)
    h.command("cursor.goto_line", arg("line", 2i64));
    if h.app.core().shell().input.is_some() {
        h.typ("2");
        h.key(Key::Enter, NO);
    }
    h.key(Key::Char('f'), KeyMods::CTRL);
    assert_eq!(h.field(0), "gammax", "{}", h.all());
}

#[test]
fn replace_only_inside_the_selection() {
    let mut h = Harness::new(Lang::En, 80, 12);
    h.open("a.txt", "x x\nx\nx x\nx\n");
    h.key(Key::Down, NO);
    h.key(Key::Down, KeyMods::SHIFT);
    h.key(Key::Right, KeyMods::SHIFT);
    // 2行目と、3行目の1つ目の x
    h.key(Key::Char('h'), KeyMods::CTRL);
    h.key(Key::Char('a'), KeyMods::CTRL);
    h.typ("x");
    h.pump();
    assert!(h.notice("/2"), "{}", h.all());
    h.key(Key::Tab, NO);
    h.typ("yy");
    h.run("search.replace_all");
    h.pump();
    assert_eq!(h.text(), "x x\nyy\nyy x\nx\n");
    h.run("edit.undo");
    // 欄で切り替えると、全体になる
    h.chord(Key::Char('s'), NO);
    h.pump();
    assert!(h.notice("/6"), "{}", h.all());
    h.key(Key::Esc, NO);
    // 選択がなければ切り替えられない
    h.key(Key::Home, NO);
    h.run("search.toggle_in_selection");
    assert!(h.notice("Select a range first"), "{}", h.all());
}

#[test]
fn project_search_without_a_folder() {
    let mut h = Harness::new(Lang::En, 80, 14);
    h.run("search.in_project");
    assert!(h.app.core().shell().input.is_none(), "{}", h.all());
    h.open("a.txt", "needle one\n");
    h.fs.put(wp("C:\\work\\sub\\b.txt"), b"needle two\n");
    h.chord(Key::Char('f'), NO);
    assert_eq!(h.field(0), "needle");
    h.key(Key::Enter, NO);
    h.pump();
    let all = h.all();
    assert!(
        all.contains("needle one") && all.contains("needle two"),
        "{all}"
    );
}

#[test]
fn closed_tabs_recent_files_save_all_and_close_others() {
    let mut h = Harness::new(Lang::En, 80, 14);
    let a = h.open("a.txt", "1\n2\n3\n");
    h.key(Key::Down, NO);
    h.key(Key::Down, NO);
    let at = h.caret();
    h.open("b.txt", "b\n");
    h.open("c.txt", "c\n");
    // 閉じた順の逆に開き直し、カーソルの位置も戻す
    h.key(Key::Char('w'), KeyMods::CTRL);
    h.reopen(&a);
    h.key(Key::Char('w'), KeyMods::CTRL);
    h.chord(Key::Char('T'), KeyMods::SHIFT);
    assert_eq!(h.title(), "a.txt");
    assert_eq!(h.caret().0, at.0);
    assert_eq!(h.app.core().shell().panes.len(), 1);
    h.chord(Key::Char('T'), KeyMods::SHIFT);
    assert_eq!(h.title(), "c.txt");
    h.chord(Key::Char('T'), KeyMods::SHIFT);
    assert!(h.notice("no closed tab"), "{}", h.all());
    // すべて保存。名前のない文書は残る
    h.typ("C");
    h.reopen(&a);
    h.typ("A");
    h.key(Key::Char('n'), KeyMods::CTRL);
    h.typ("new");
    h.chord(Key::Char('a'), NO);
    h.pump();
    assert!(h.notice("Saved 2 file(s). 1 remain"), "{}", h.all());
    assert!(h.fs.get_string(&a).unwrap().contains('A'));
    assert_eq!(
        h.fs.get_string(wp("C:\\work\\c.txt")).as_deref(),
        Some("Cc\n")
    );
    // ほかのタブを閉じる: 未保存のものは尋ねる
    h.reopen(&a);
    h.chord(Key::Char('o'), NO);
    assert!(h.app.core().shell().confirm.is_some(), "{}", h.all());
    h.key(Key::Esc, NO);
    // やめたら、尋ねていた文書が前に出たままになる
    assert!(h.app.core().shell().panes[0].tabs.len() > 1);
    assert_eq!(h.title(), "");
    h.reopen(&a);
    h.chord(Key::Char('o'), NO);
    let confirm = h.app.core().shell().confirm.unwrap();
    let discard = confirm
        .choices
        .iter()
        .position(|c| c.0.id.contains("discard"))
        .unwrap_or_else(|| panic!("{confirm:?}"));
    h.command("confirm.accept", arg("index", discard as i64));
    assert_eq!(h.app.core().shell().panes[0].tabs.len(), 1);
    assert_eq!(h.title(), "a.txt");
    // 最近のファイル: 今のファイルは後ろ。絞って開く
    h.chord(Key::Char('r'), NO);
    let items = h.app.core().shell().palette.unwrap().items;
    let names: Vec<String> = items.iter().map(|i| format!("{:?}", i.label)).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(
        names[0].contains("c.txt") && names[2].contains("a.txt"),
        "{names:?}"
    );
    h.typ("b");
    h.key(Key::Enter, NO);
    h.pump();
    assert_eq!(h.title(), "b.txt");
    // なくなっていたら、知らせて外す
    h.chord(Key::Char('o'), NO);
    h.fs.remove(std::path::Path::new(&wp("C:\\work\\c.txt")))
        .unwrap();
    h.chord(Key::Char('r'), NO);
    h.typ("c.txt");
    h.key(Key::Enter, NO);
    h.pump();
    assert!(h.notice("no longer exists"), "{}", h.all());
    assert_eq!(h.title(), "b.txt");
    assert_eq!(h.app.core().shell().panes[0].tabs.len(), 1);
    // 次の起動でも残る
    h.run("app.quit");
    let mut h = Harness::with_fs(Lang::En, 80, 14, h.fs.clone());
    h.chord(Key::Char('r'), NO);
    let items = h.app.core().shell().palette.unwrap().items;
    assert_eq!(items.len(), 2, "{items:?}");
}

#[test]
fn panes_are_resized_by_key_and_mouse() {
    let mut h = Harness::new(Lang::En, 81, 20);
    h.open("a.txt", "abc\n");
    let sep = |h: &Harness| h.find("│").0;
    h.run("view.split_right");
    assert_eq!(sep(&h), 40);
    // 前に出ているのは右の区画
    h.chord(Key::Char('.'), NO);
    assert_eq!(sep(&h), 36);
    h.chord(Key::Char(','), NO);
    h.chord(Key::Char(','), NO);
    assert_eq!(sep(&h), 44);
    h.drag((44, 5), (20, 7));
    assert_eq!(sep(&h), 20);
    // 端までは狭められない
    h.drag((20, 5), (0, 5));
    assert_eq!(sep(&h), 8);
    // 上下: 下の区画のタブの行を引く
    h.run("view.split_down");
    let tab_rows = |h: &Harness| {
        (1..19)
            .filter(|y| h.row(*y).contains("a.txt"))
            .collect::<Vec<_>>()
    };
    let y = tab_rows(&h)[0];
    h.drag((78, y), (78, y + 4));
    assert_eq!(tab_rows(&h), [y + 4], "{}", h.all());
    h.chord(Key::PageUp, NO);
    assert_eq!(tab_rows(&h), [y + 3], "{}", h.all());
    h.chord(Key::Char('='), NO);
    assert_eq!(sep(&h), 40);
    assert_eq!(tab_rows(&h), [y]);
    // 上下に分けていない向きは知らせる
    h.run("view.close_pane");
    h.chord(Key::PageUp, NO);
    assert!(h.notice("no split in this direction"), "{}", h.all());
    // 大きさは次の起動で戻る
    h.drag((40, 5), (24, 5));
    h.run("app.quit");
    let mut h = Harness::with_fs(Lang::En, 81, 20, h.fs.clone());
    h.app.restore_session();
    h.pump();
    assert_eq!(sep(&h), 24, "{}", h.all());
}

#[test]
fn tabs_menu_palette_confirm_and_status_are_clicked() {
    let mut h = Harness::new(Lang::En, 60, 14);
    for n in [
        "one", "two", "three", "four", "five", "six", "seven", "eight",
    ] {
        h.open(&format!("{n}.txt"), &format!("{n}\n"));
    }
    // 入りきらない左のタブの数を出し、押すと隣の隠れたタブへ移る
    let row = h.row(0);
    assert!(row.starts_with('‹'), "{row}");
    assert!(row.contains("eight.txt"), "{row}");
    let hidden: usize = row[3..4].parse().unwrap();
    h.click_on("‹");
    let names = [
        "one", "two", "three", "four", "five", "six", "seven", "eight",
    ];
    assert_eq!(h.title(), format!("{}.txt", names[hidden - 1]));
    assert!(h.row(0).contains('›'), "{}", h.row(0));
    h.click_on("›");
    assert!(h.title().starts_with(names[hidden]) || h.title().ends_with(".txt"));
    h.run("tab.next");
    let other = names
        .iter()
        .find(|n| {
            let t = format!("{n}.txt");
            t != h.title() && h.row(0).contains(&format!(" {t}"))
        })
        .unwrap();
    h.click_on(&format!("{other}.txt"));
    assert_eq!(h.title(), format!("{other}.txt"));
    // メニュー: 見出し、項目、外
    h.run("menu.open");
    h.click_on("Edit");
    assert_eq!(h.app.core().shell().menu.unwrap().open, 1, "{}", h.all());
    h.click_on("Select All");
    assert!(h.app.core().shell().menu.is_none());
    h.key(Key::Delete, NO);
    assert_eq!(h.text(), "");
    h.run("edit.undo");
    h.run("menu.open");
    h.click_on("Help");
    click(&mut h, 1, 12);
    assert!(h.app.core().shell().menu.is_none());
    assert!(h.app.core().shell().input.is_none(), "{}", h.all());
    // パレット: 外で閉じ、項目で使う
    h.key(Key::F(1), NO);
    click(&mut h, 0, 12);
    assert!(h.app.core().shell().palette.is_none());
    h.key(Key::F(1), NO);
    h.typ("About");
    click(&mut h, 20, 1);
    h.pump();
    assert!(h.app.core().shell().palette.is_none());
    assert!(h.title().is_empty());
    h.key(Key::Char('w'), KeyMods::CTRL);
    // 状態表示
    h.click_on("UTF-8");
    let items = h.app.core().shell().palette.unwrap().items;
    assert_eq!(items.len(), 2, "{items:?}");
    h.click_on("Reopen");
    assert!(h.app.core().shell().input.is_some() || h.app.core().shell().palette.is_some());
    h.key(Key::Esc, NO);
    h.click_on("LF");
    let confirm = h.app.core().shell().confirm.unwrap();
    // CRLF、LF、CR、新しい改行だけ、やめる (ADR-0100)
    assert_eq!(confirm.choices.len(), 5, "{confirm:?}");
    h.key(Key::Esc, NO);
    // 確認: 外は何もしない。選択肢を押すとそれを選ぶ
    h.typ("z");
    h.key(Key::Char('w'), KeyMods::CTRL);
    assert!(h.app.core().shell().confirm.is_some());
    click(&mut h, 30, 5);
    assert!(h.app.core().shell().confirm.is_some());
    let n = h.app.core().shell().panes[0].tabs.len();
    h.click_on("Don't Save");
    assert!(h.app.core().shell().confirm.is_none(), "{}", h.all());
    assert_eq!(h.app.core().shell().panes[0].tabs.len(), n - 1);
}

#[test]
fn scrollbar_and_tree_border_are_dragged() {
    let mut h = Harness::new(Lang::En, 60, 21);
    let text: String = (1..=400).map(|i| format!("line{i}\n")).collect();
    h.open("a.txt", &text);
    let first = |h: &Harness| -> u32 {
        let r = h.row(0);
        let i = r.find("line").unwrap_or_else(|| panic!("{}", h.all()));
        r[i + 4..].split(' ').next().unwrap().parse().unwrap()
    };
    assert_eq!(first(&h), 1);
    let x = 59;
    // つまみの上を押しただけでは動かない
    click(&mut h, x, 0);
    assert_eq!(first(&h), 1);
    // 外を押すとそこへ、引くとついて動く。カーソルは動かない
    click(&mut h, x, 10);
    let mid = first(&h);
    assert!((180..240).contains(&mid), "{mid}");
    h.drag((x, 10), (x, 100));
    assert!(first(&h) > 370, "{}", first(&h));
    h.drag((x, 19), (x, 0));
    assert_eq!(first(&h), 1);
    assert_eq!(h.caret().1, 0);
    // ツリーの境目
    h.command("file.open_folder", arg("path", wp("C:\\work").as_str()));
    h.decline_trust();
    let sep = |h: &Harness| h.find("│").0;
    let w = sep(&h);
    h.drag((w, 6), (w - 6, 6));
    assert_eq!(sep(&h), w - 6, "{}", h.all());
}

#[test]
fn current_line_is_shaded_and_light_theme_is_applied() {
    let mut h = Harness::new(Lang::En, 40, 8);
    h.open("a.txt", "abc\ndef\n");
    h.fe.set_theme(
        Arc::new(evo_tui::theme::Theme::builtin()),
        evo_app::ui::ColorDepth::TrueColor,
    );
    h.render();
    let bg = |h: &Harness, y: u16| h.fe.screen().unwrap().cell(20, y).unwrap().style.bg;
    assert_ne!(bg(&h, 0), bg(&h, 1));
    h.key(Key::Down, NO);
    let shaded = bg(&h, 1);
    assert_ne!(bg(&h, 0), shaded);
    // 選択があるときは示さない
    h.key(Key::Right, KeyMods::SHIFT);
    assert_eq!(bg(&h, 0), bg(&h, 1));
    h.key(Key::Left, NO);
    // 明るい配色
    let (theme, w) = evo_tui::theme::Theme::build("light", &[]);
    assert!(w.is_empty(), "{w:?}");
    h.fe.set_theme(Arc::new(theme), evo_app::ui::ColorDepth::TrueColor);
    h.render();
    assert_ne!(bg(&h, 1), shaded);
}

#[test]
fn git_without_a_folder_uses_the_files_repository() {
    let base = std::env::var_os("EVO_TMP")
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from)
        .join(format!("evo-git-single-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    if git(&repo, &["init", "-q"]).is_none() {
        eprintln!("git がないので省く");
        return;
    }
    std::fs::write(repo.join("sub").join("a.txt"), "one\n").unwrap();
    let mut h = Harness::os(&base, 80, 14);
    h.command(
        "file.open",
        arg("path", &*repo.join("sub").join("a.txt").to_string_lossy()),
    );
    h.pump();
    // 開いただけでは Git を探さない
    assert!(!h.notice("git:"), "{}", h.all());
    h.chord(Key::Char('g'), NO);
    for _ in 0..5 {
        h.pump();
    }
    let path = format!("?  sub{}a.txt", std::path::MAIN_SEPARATOR);
    assert!(h.notice(&path), "{}", h.all());
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn ctrl_b_opens_the_current_directory_without_asking() {
    let mut h = Harness::new(Lang::Ja, 80, 12);
    h.fs.put(wp("C:\\work\\proj\\inside.txt"), b"x\n");
    h.fs.put(wp("C:\\else\\a.txt"), b"a\n");
    h.command("file.open", arg("path", wp("C:\\else\\a.txt").as_str()));
    h.pump();
    // カレントディレクトリが分からないときは、尋ねる
    h.key(Key::Char('b'), KeyMods::CTRL);
    assert!(h.all().contains("パス"), "{}", h.all());
    h.key(Key::Esc, NO);
    // 分かれば、尋ねずに開いてフォーカスを移す
    h.app.set_working_dir(wp("C:\\work\\proj").into());
    h.key(Key::Char('b'), KeyMods::CTRL);
    h.pump();
    let all = h.all();
    assert!(all.contains("inside.txt"), "{all}");
    assert!(!all.contains("パス"), "{all}");
    h.key(Key::Enter, NO);
    h.pump();
    assert!(h.title().contains("inside.txt"), "{}", h.title());
    // もう一度で隠す
    h.command("tree.toggle", evo_app::ui::Value::Null);
    h.command("tree.toggle", evo_app::ui::Value::Null);
    assert!(!h.all().contains("Ctrl+K . メニュー"), "{}", h.all());
}

/// 配色を選ぶ枠: 選んでいる間だけ見せ、Esc で戻し、Enter で決めて設定に書く (05 §5.6、ADR-0089)。
#[test]
fn theme_pick_previews_and_saves() {
    use evo_app::ui::Value;
    use std::sync::Mutex;
    let none = KeyMods::default();
    let mut h = Harness::new(Lang::Ja, 90, 24);
    let conf = Dirs::at("C:\\app\\evoeditor-config", "C:\\local").config;
    let file = conf.join(evo_app::config::CONFIG_FILE);
    h.fs.put(
        &file,
        "[display]\r\n# 昼\r\nline_numbers = true\r\n".as_bytes(),
    );
    h.fs.mkdir(conf.join("themes"));
    h.fs.put(conf.join("themes").join("mine.toml"), b"version = 1\n");
    h.command("settings.reload", Value::Null);
    let shown = Arc::new(Mutex::new(Vec::<String>::new()));
    let s2 = shown.clone();
    h.app.set_theme_hook(Box::new(move |n| {
        s2.lock().unwrap().push(n.to_owned());
        Vec::new()
    }));
    let take = || std::mem::take(&mut *shown.lock().unwrap());

    // Ctrl+K Y。今の配色の行から始まり、動かすと見せる
    let ctrl = KeyMods { ctrl: true, ..none };
    h.key(Key::Char('k'), ctrl);
    h.key(Key::Char('y'), none);
    let all = h.all();
    assert!(all.contains("default  暗い・紫 (既定)"), "{all}");
    assert!(all.contains("mine  themes フォルダのテーマ"), "{all}");
    assert!(all.contains("使用中"), "{all}");
    assert!(take().is_empty());
    h.key(Key::Down, none);
    assert_eq!(take(), ["midnight"]);
    h.key(Key::Esc, none);
    assert_eq!(take(), ["default"]);
    let kept = "[display]\r\n# 昼\r\nline_numbers = true\r\n";
    assert_eq!(h.fs.get_string(&file).unwrap(), kept);

    // 説明の言葉でも絞れる。Enter で決める
    h.key(Key::Char('k'), ctrl);
    h.key(Key::Char('y'), none);
    h.typ("紙");
    assert_eq!(take(), ["paper"]);
    h.key(Key::Enter, none);
    assert!(take().is_empty());
    assert!(h.all().contains("配色を「paper」にしました"), "{}", h.all());
    assert_eq!(
        h.fs.get_string(&file).unwrap(),
        "[display]\r\ntheme = \"paper\"\r\n# 昼\r\nline_numbers = true\r\n"
    );

    // 名前を渡せば枠を出さない。知らない名前では変えない
    h.command(
        "view.set_theme",
        Value::object([("theme", Value::from("mine"))]),
    );
    assert_eq!(take(), ["mine"]);
    h.command(
        "view.set_theme",
        Value::object([("theme", Value::from("x"))]),
    );
    assert!(take().is_empty());
    assert!(
        h.all().contains("テーマ「x」が見つかりません"),
        "{}",
        h.all()
    );

    // 書けなくても、この起動の間は選んだ配色で動き、そのことを知らせる
    h.fs.put(&file, b"[display\n");
    h.command(
        "view.set_theme",
        Value::object([("theme", Value::from("mist"))]),
    );
    assert_eq!(take(), ["mist"]);
    assert!(h.all().contains("設定に書けませんでした"), "{}", h.all());
    assert_eq!(h.fs.get_string(&file).unwrap(), "[display\n");
}

/// どの一覧でも同じキー: ? 操作の一覧、F5 更新、Esc 閉じる (05 §3.6、ADR-0089)。
#[test]
fn list_keys_are_common() {
    use evo_app::ui::Value;
    let none = KeyMods::default();
    let mut h = Harness::new(Lang::Ja, 90, 24);
    h.fs.mkdir(wp("C:\\work\\p"));
    h.fs.put(wp("C:\\work\\p\\a.txt"), b"needle\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    h.pump();
    h.command(
        "search.in_project",
        Value::object([("query", Value::from("needle"))]),
    );
    h.pump();
    assert!(h.all().contains("a.txt (1)"), "{}", h.all());
    // F5: 同じ条件で探し直す
    h.fs.put(wp("C:\\work\\p\\b.txt"), b"needle\n");
    h.key(Key::F(5), none);
    h.pump();
    assert!(h.all().contains("b.txt (1)"), "{}", h.all());
    // ? (日本語入力のままの全角でも): 操作の一覧。Esc は枠だけを閉じる
    for c in ['?', '？'] {
        h.key(Key::Char(c), none);
        let all = h.all();
        assert!(all.contains("一覧を更新"), "{all}");
        assert!(all.contains("一覧を閉じる"), "{all}");
        h.key(Key::Esc, none);
        assert!(!h.all().contains("一覧を閉じる"), "{}", h.all());
        assert!(h.all().contains("b.txt (1)"), "{}", h.all());
    }
    // Esc: 強調や選択があれば先に消し、なければタブを閉じる
    for _ in 0..2 {
        h.key(Key::Esc, none);
    }
    assert!(!h.all().contains("b.txt (1)"), "{}", h.all());
}

/// フォーカスの塗りは、いまキーが届く所だけにある (05 §5.5、ADR-0089)。
#[test]
fn focus_fill_is_in_one_place() {
    use evo_app::ui::Value;
    let none = KeyMods::default();
    let mut h = Harness::new(Lang::Ja, 90, 24);
    h.fe.set_theme(
        Arc::new(evo_tui::theme::Theme::builtin()),
        evo_app::ui::ColorDepth::TrueColor,
    );
    h.fs.mkdir(wp("C:\\work\\p"));
    h.fs.put(wp("C:\\work\\p\\a.txt"), b"needle\n");
    h.command(
        "file.open_folder",
        Value::object([("path", Value::from(wp("C:\\work\\p").as_str()))]),
    );
    h.pump();
    let focus = evo_tui::theme::Theme::builtin()
        .lookup("list.current")
        .and_then(|s| s.bg)
        .unwrap();
    // 塗りのある行の番号と、その左端の桁
    let filled = |h: &Harness| -> Vec<(u16, u16)> {
        let s = h.fe.screen().unwrap();
        (0..s.height)
            .filter_map(|y| {
                (0..s.width)
                    .find(|x| s.cell(*x, y).unwrap().style.bg == focus)
                    .map(|x| (y, x))
            })
            .collect()
    };
    // ツリー: 選んでいる行だけ
    assert_eq!(filled(&h), [(1, 0)], "{}", h.all());
    // 面: フォーカスのある側だけが手前の面になる (05 §5.5)
    let theme = evo_tui::theme::Theme::builtin();
    let bg = |n: &str| theme.lookup(n).and_then(|s| s.bg).unwrap();
    let (front, back) = (bg("ui.text"), bg("ui.text.inactive"));
    // ツリーと編集の区画の、何もない行の地 (地の色を決めていないセルは `ui.text` で出る)
    let surfaces = |h: &Harness| {
        let s = h.fe.screen().unwrap();
        [5, 60].map(|x| match s.cell(x, 10).unwrap().style.bg {
            evo_tui::screen::Color::Default => front,
            c => c,
        })
    };
    assert_eq!(surfaces(&h), [front, back]);
    h.key(Key::F(6), none);
    assert_eq!(surfaces(&h), [back, front]);
    // 重なった部品では、面は変わらない (検索の欄は、見ている行を隠さない)
    h.command("search.find", Value::Null);
    assert_eq!(surfaces(&h), [back, front]);
    h.key(Key::Esc, none);
    h.key(Key::F(6), none);
    assert_eq!(surfaces(&h), [front, back]);
    // 一覧: タブの名前と選んでいる行。ツリーは塗らない
    h.command(
        "search.in_project",
        Value::object([("query", Value::from("needle"))]),
    );
    h.pump();
    let list = filled(&h);
    assert_eq!(list.len(), 2, "{list:?}\n{}", h.all());
    assert!(list.iter().all(|(_, x)| *x >= 30), "{list:?}\n{}", h.all());
    // 枠を重ねると、枠の選んでいる行だけ
    h.key(Key::Char('?'), none);
    assert_eq!(filled(&h).len(), 1, "{}", h.all());
}

fn open_file(h: &mut Harness, p: &std::path::Path) {
    use evo_app::ui::Value;
    h.command(
        "file.open",
        Value::object([("path", Value::from(p.to_string_lossy().as_ref()))]),
    );
    h.pump();
}

/// BOM のある文書でも、blame の1行目を「まだコミットしていない」にしない (ADR-0092)。
#[test]
fn git_blame_keeps_the_bom() {
    use evo_app::ui::Value;
    let Some((base, repo)) = more_repo("bom-blame") else {
        return;
    };
    more_commit(&repo, "b.txt", "\u{feff}one\ntwo\n", "first");
    let mut h = Harness::os(&base, 120, 12);
    open_folder(&mut h, &repo);
    open_file(&mut h, &repo.join("b.txt"));
    h.command("git.blame", Value::Null);
    h.pump();
    let all = h.all();
    // 同じコミットが続く行は、最初の行にだけ出る
    let line = all.lines().find(|l| l.contains(" one")).unwrap_or_default();
    assert!(line.contains("Tester"), "{all}");
    drop(h);
    let _ = std::fs::remove_dir_all(&base);
}

/// コミットすると、開いている履歴にも出る (ADR-0092)。
#[test]
fn git_log_shows_a_new_commit() {
    use evo_app::ui::Value;
    let Some((base, repo)) = more_repo("log-commit") else {
        return;
    };
    more_commit(&repo, "b.txt", "one\n", "first");
    std::fs::write(repo.join("b.txt"), "two\n").unwrap();
    git(&repo, &["add", "-A"]);
    let mut h = Harness::os(&base, 120, 14);
    open_folder(&mut h, &repo);
    h.command("git.log", Value::Null);
    h.pump();
    h.command("git.commit", Value::Null);
    h.pump();
    h.typ("second-msg");
    h.command("git.commit_confirm", Value::Null);
    h.pump();
    h.command("git.log", Value::Null);
    let all = h.all();
    assert!(all.contains("second-msg") && all.contains("first"), "{all}");
    drop(h);
    let _ = std::fs::remove_dir_all(&base);
}

/// まとめて名前の変更の一覧とコミットのメッセージでも、`view.actions` にその場所の操作が出る
/// (ADR-0092)。
#[test]
fn actions_in_the_rename_list_and_the_commit_message() {
    use evo_app::ui::Value;
    let Some((base, repo)) = more_repo("place-actions") else {
        return;
    };
    more_commit(&repo, "a.txt", "one\n", "first");
    more_commit(&repo, "b.txt", "one\n", "second");
    let mut h = Harness::os(&base, 100, 30);
    open_folder(&mut h, &repo);
    h.command("git.commit", Value::Null);
    h.pump();
    h.command("view.actions", Value::Null);
    assert!(
        h.all().contains("このメッセージでコミットする"),
        "{}",
        h.all()
    );
    h.key(Key::Esc, KeyMods::default());
    h.key(Key::F(6), KeyMods::default());
    h.key(Key::Down, KeyMods::default());
    h.command("tree.mark_all", Value::Null);
    h.key(Key::F(2), KeyMods::default());
    h.pump();
    h.command("view.actions", Value::Null);
    assert!(
        h.all().contains("まとめて名前を変える: 確定"),
        "{}",
        h.all()
    );
    drop(h);
    let _ = std::fs::remove_dir_all(&base);
}

/// 入力を読むスレッドが落ちたら、操作できないまま残らずに、失敗として終わる (ADR-0092)。
/// 端末は呼ぶ側が戻す。
#[test]
fn a_panic_while_reading_input_ends_the_run() {
    struct Input;
    impl evo_platform::TermInput for Input {
        fn read(&mut self, _: std::time::Duration) -> std::io::Result<Vec<TermEvent>> {
            panic!("試験の panic")
        }
    }
    struct Term;
    impl evo_platform::Terminal for Term {
        fn size(&self) -> std::io::Result<(u16, u16)> {
            Ok((80, 24))
        }
        fn take_input(&mut self) -> Option<Box<dyn evo_platform::TermInput>> {
            Some(Box::new(Input))
        }
        fn write_all(&mut self, _: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn restore(&mut self) {}
        fn is_supported_terminal(&self) -> bool {
            true
        }
    }
    struct Clip;
    impl evo_platform::Clipboard for Clip {
        fn get(&mut self) -> Option<String> {
            None
        }
        fn set(&mut self, _: &str) -> bool {
            true
        }
    }
    let mut h = Harness::new(Lang::Ja, 80, 24);
    let tui = evo_tui::Tui::new(evo_tui::TuiOptions {
        lang: Lang::Ja,
        measure: CellMeasure::default(),
        theme: Arc::new(evo_tui::theme::Theme::builtin()),
        colors: evo_app::ui::ColorDepth::TrueColor,
    });
    let r = tui.run(&mut h.app, &mut Term, &mut Clip, App::next_deadline);
    assert!(r.is_err());
}

// ---- コードを書く基本 (v0.6.14。ADR-0094) ----

#[test]
fn folds_are_drawn_and_clicked() {
    let mut h = Harness::new(Lang::Ja, 60, 10);
    h.open("a.rs", "fn a() {\n    あ;\n}\nend\n");
    // カーソルの行で閉じられるなら、行番号と本文の間に印を出す
    assert!(h.row(0).contains("1 ▾fn a() {"), "{}", h.all());
    h.chord(Key::Char('['), NO);
    assert!(h.row(0).contains("1 ▸fn a() { ⋯ +1"), "{}", h.all());
    assert!(h.row(1).contains("3  }"), "{}", h.all());
    // 行の終わりのカーソルは、隠した行の数の前に出る
    h.key(Key::End, NO);
    let (x, _) = h.find(" ⋯");
    assert_eq!(h.caret(), (x, 0));
    // 印を押すと開き、もう一度押すと閉じる。カーソルは動かない
    h.key(Key::Down, NO);
    let caret = h.caret();
    assert_eq!(caret.1, 1);
    let (x, y) = h.find("▸");
    click(&mut h, x, y);
    h.pump();
    assert!(h.row(1).contains("あ;"), "{}", h.all());
    assert_eq!(h.caret().1, 2);
    h.key(Key::Home, KeyMods::CTRL);
    h.pump();
    h.click_on("▾");
    assert!(h.row(1).contains("3  }"), "{}", h.all());
    h.chord(Key::Char('9'), NO);
    assert!(h.row(1).contains("あ;"), "{}", h.all());
    h.chord(Key::Char('0'), NO);
    assert!(h.row(1).contains("3  }"), "{}", h.all());
}

#[test]
fn column_selection_is_drawn_and_dragged() {
    let mut h = Harness::new(Lang::Ja, 60, 10);
    h.open("a.txt", "あいう\nabcdef\nx\n漢字だ\n");
    let left = h.caret().0;
    // 選んだ所。行の右の外の色と違う桁
    let picked = |h: &Harness| -> Vec<String> {
        let scr = h.fe.screen().unwrap();
        let style = |y: u16, x: u16| scr.cell(left + x, y).unwrap().style;
        (0..4)
            .map(|y| {
                (0..6)
                    .map(|x| {
                        let (s, plain) = (style(y, x), style(y, 9));
                        let same = s.bg == plain.bg && s.reverse == plain.reverse;
                        if same { '.' } else { '#' }
                    })
                    .collect()
            })
            .collect()
    };
    h.key(Key::Right, NO);
    h.chord(Key::Char('v'), NO);
    assert!(h.notice("矩形選択"), "{}", h.all());
    h.key(Key::Right, NO);
    for _ in 0..3 {
        h.key(Key::Down, NO);
    }
    h.pump();
    assert_eq!(
        picked(&h),
        // 主でないカーソルは、後ろの文字に出る (主の行は最後)
        ["..####", "..###.", "......", "..##.."],
        "{}",
        h.all()
    );
    assert!(h.notice("3 か所"), "{}", h.all());
    h.key(Key::Esc, NO);
    h.pump();
    assert!(!h.notice("か所"), "{}", h.all());
    // Alt を押しながら引く。本文の右の外でも、桁はポインタの所になる
    let alt = |kind, x, y| match mouse(kind, x, y) {
        TermEvent::Mouse {
            kind,
            button,
            col,
            row,
            ..
        } => TermEvent::Mouse {
            kind,
            button,
            mods: KeyMods { alt: true, ..NO },
            col,
            row,
        },
        e => e,
    };
    h.send(vec![alt(MouseKind::Press, left + 1, 1)]);
    h.send(vec![alt(MouseKind::Drag, left + 4, 2)]);
    h.send(vec![alt(MouseKind::Drag, left + 4, 3)]);
    h.send(vec![alt(MouseKind::Release, left + 4, 3)]);
    h.pump();
    assert_eq!(picked(&h)[1], ".####.", "{}", h.all());
    // 打つと、各行に入る。左の境目にかかった「漢」は入る
    h.typ("-");
    assert_eq!(h.text(), "あいう\na-ef\nx-\n-だ\n");
}

#[test]
fn symbols_are_picked_from_headings() {
    let mut h = Harness::new(Lang::Ja, 60, 14);
    h.open("a.md", "# 概要\n\n## 使い方\n本文\n");
    h.chord(Key::Char('n'), NO);
    assert!(h.notice("概要") && h.notice("  使い方"), "{}", h.all());
    h.typ("使い");
    h.key(Key::Enter, NO);
    h.pump();
    assert_eq!(h.caret().1, 2);
}

/// 整形、修正の提案、引数の案内を、キーから画面まで通す。
#[test]
fn language_server_coding_features_are_drawn() {
    use evo_app::ui::Value;
    use serde_json::{Value as Json, json};
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-coding-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::path::absolute(&dir).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "").unwrap();
    std::fs::write(dir.join("main.rs"), "\r\n\r\nx  =  1;\r\n").unwrap();
    let mut h = Harness::os(&base, 60, 12);
    let r = |l: u32, a: u32, b: u32| json!({"start": {"line": l, "character": a}, "end": {"line": l, "character": b}});
    let server = evo_testkit::FakeLanguageServer::new(Arc::new(move |m: &Json| {
        let result = match m.get("method").and_then(|v| v.as_str()) {
            Some("initialize") => json!({"capabilities": {
                "textDocumentSync": 2,
                "documentFormattingProvider": true,
                "codeActionProvider": true,
                "signatureHelpProvider": {"triggerCharacters": ["("]}}}),
            Some("textDocument/formatting") => json!([
                {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 9, "character": 0}},
                 "newText": "\n\nx = 1;\n"}]),
            Some("textDocument/signatureHelp") => json!({"signatures": [
                {"label": "add(左: i32, 右: i32)", "parameters": [{"label": "左: i32"}, {"label": "右: i32"}]}],
                "activeParameter": 0}),
            Some("textDocument/codeAction") => {
                let uri = m["params"]["textDocument"]["uri"]
                    .as_str()
                    .unwrap_or_default();
                json!([{"title": "x を y にする", "kind": "quickfix",
                    "edit": {"changes": {uri: [{"range": r(2, 0, 1), "newText": "y"}]}}}])
            }
            _ => return Some(Vec::new()),
        };
        Some(vec![
            json!({"jsonrpc": "2.0", "id": m["id"], "result": result}),
        ])
    }));
    h.app.set_lsp_spawner(
        Arc::new(server.clone()),
        Arc::new(|name: &str| Some(std::path::PathBuf::from("/bin").join(name))),
    );
    h.command(
        "file.open",
        Value::object([(
            "path",
            Value::from(dir.join("main.rs").to_string_lossy().as_ref()),
        )]),
    );
    let wait = |h: &mut Harness, f: &dyn Fn(&Harness) -> bool| {
        for _ in 0..300 {
            let _ = h.app.handle(Vec::new());
            h.render();
            if f(h) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("来ない:\n{}", h.all());
    };
    wait(&mut h, &|_| {
        server
            .received()
            .iter()
            .any(|m| m["method"] == "textDocument/didOpen")
    });
    // 本文を送った後で、準備ができたことが届く。届くまで、言語の名前に「…」が付く
    wait(&mut h, &|h| !h.notice("Rust…"));
    // 整形しても、改行は文書のまま
    h.chord(Key::Char('e'), NO);
    wait(&mut h, &|h| h.text() == "\r\n\r\nx = 1;\r\n");
    // 提案を選んで当てる
    h.key(Key::Down, NO);
    h.key(Key::Down, NO);
    h.chord(Key::Char('c'), NO);
    wait(&mut h, &|h| h.notice("x を y にする"));
    h.key(Key::Enter, NO);
    wait(&mut h, &|h| h.text() == "\r\n\r\ny = 1;\r\n");
    // 引数の案内は、カーソルの上の行に出し、今の引数を目立たせる
    h.key(Key::End, NO);
    h.typ("(");
    wait(&mut h, &|h| h.notice("add("));
    assert!(h.row(1).contains("add(左: i32, 右: i32)"), "{}", h.all());
    let (x, y) = h.find("左:");
    let scr = h.fe.screen().unwrap();
    let style = |x: u16| scr.cell(x, y).unwrap().style;
    assert_ne!(style(x), style(x - 1));
    h.key(Key::Esc, NO);
    h.render();
    assert!(!h.notice("add("), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

// ---- 日本語と文字コードの強み (v0.6.15。ADR-0095) ----

/// Shift_JIS のバイト列にする。
fn sjis(s: &str) -> Vec<u8> {
    encoding_rs::SHIFT_JIS.encode(s).0.into_owned()
}

const SHIFT: KeyMods = KeyMods { shift: true, ..NO };

/// 列をそろえて見て、1つのセルだけを直す。ほかの所のバイト列は変わらない。
#[test]
fn csv_is_drawn_as_table_and_only_the_edited_cell_changes() {
    let mut h = Harness::new(Lang::Ja, 72, 12);
    let path = wp("C:\\work\\名簿.csv");
    // 囲みの要らない `"`、空白、CRLF と LF の混ざり、終わりの改行なし
    let src = "名前,\"住所\", 数\r\n山田太郎,東京都,1\n林,\"大阪府,\r\n北区\",20\r\n森,京都";
    h.fs.put(&path, &sjis(src));
    h.reopen(&path);
    let rows = |h: &Harness| -> Vec<String> { (0..5).map(|y| h.row(y)).collect() };
    let drawn = rows(&h);
    let want = [
        "1  名前     │\"住所\"   │ 数",
        "2  山田太郎 │東京都   │1",
        "3  林       │\"大阪府,",
        "4             北区\"   │20",
        "5  森       │京都",
    ];
    for (d, w) in drawn.iter().zip(want) {
        assert_eq!(d.trim_end(), w, "{}", h.all());
    }
    assert!(h.notice("列 1/3 名前 (合わない行 1)"), "{}", h.all());
    // 続きの行の手前の空きを押すと、行の頭に入る。中身を押すと、その文字に入る
    click(&mut h, 5, 3);
    assert_eq!(h.caret(), (14, 3), "{}", h.all());
    click(&mut h, 16, 3);
    assert_eq!(h.caret(), (16, 3), "{}", h.all());
    h.key(Key::Home, KeyMods::CTRL);
    // Tab で隣、Enter で下のセルを選ぶ。区切りの文字は、囲みを足して入る
    h.key(Key::Tab, NO);
    h.key(Key::Enter, NO);
    h.typ("a,b");
    h.key(Key::Char('s'), KeyMods::CTRL);
    h.pump();
    let saved = h.fs.get(&path).unwrap();
    assert_eq!(saved, sjis(&src.replace("東京都", "\"a,b\"")));
    // 戻すと、元のバイト列になる
    while h.text() != src {
        let before = h.text();
        h.key(Key::Char('z'), KeyMods::CTRL);
        assert_ne!(h.text(), before, "戻しきれない");
    }
    // 列の数が合わない行へ
    h.key(Key::F(7), NO);
    assert_eq!(h.caret().1, 4, "{}", h.all());
    assert!(
        h.notice("この行は 2 列です (ほかの行は 3 列)。"),
        "{}",
        h.all()
    );
    // 普通の表示に戻す
    h.chord(Key::Char('v'), SHIFT);
    assert!(h.row(1).contains("山田太郎,東京都,1"), "{}", h.all());
}

#[test]
fn csv_heading_stays_on_top_while_scrolling() {
    let mut h = Harness::new(Lang::Ja, 60, 10);
    let body: String = (1..=50).map(|i| format!("{i},あ{i}\n")).collect();
    h.open("a.csv", &format!("番号,名前\n{body}"));
    h.key(Key::End, KeyMods::CTRL);
    h.pump();
    assert!(h.row(0).contains("番号 │名前"), "{}", h.all());
    assert!(h.notice("50   │あ50"), "{}", h.all());
    // カーソルが見出しの下に隠れない
    for _ in 0..30 {
        h.key(Key::Up, NO);
        h.pump();
        assert!(h.caret().1 >= 1, "{}", h.all());
    }
    // 押した所の行にカーソルが入る。見出しの行を押すと、先頭の行へ行く
    let (x, y) = h.find("│あ25");
    click(&mut h, x + 1, y);
    h.pump();
    assert!(h.notice("26 行"), "{}", h.all());
    h.click_on("番号 │");
    assert!(h.notice("1 行 1 列"), "{}", h.all());
    for _ in 0..3 {
        h.key(Key::Up, NO);
    }
    h.pump();
    assert!(h.row(1).contains("1    │あ1"), "{}", h.all());
}

/// 条件に合う行を、文字コードと表の表示を引き継いだ新しいタブに抜き出す。
#[test]
fn lines_are_extracted_and_duplicates_removed() {
    let mut h = Harness::new(Lang::Ja, 90, 12);
    let path = wp("C:\\work\\名簿.csv");
    let src = "名前,住所\r\n林,\"大阪府,\r\n北区\"\r\n森,京都\r\n林,\"大阪府,\r\n北区\"\r\n";
    h.fs.put(&path, &sjis(src));
    h.reopen(&path);
    h.chord(Key::Char('f'), SHIFT);
    assert!(h.notice("行の抜き出し"), "{}", h.all());
    assert!(h.notice("[  合わない行]"), "{}", h.all());
    h.chord(Key::Char('a'), KeyMods::CTRL);
    clear_field(&mut h);
    h.typ("大阪");
    h.chord(Key::Char('n'), NO);
    h.key(Key::Enter, NO);
    h.pump();
    assert_eq!(h.text(), "名前,住所\r\n森,京都\r\n");
    assert!(h.notice("1 行を抜き出しました。"), "{}", h.all());
    assert!(h.notice("森   │京都"), "{}", h.all());
    assert!(h.notice("Shift_JIS  CRLF"), "{}", h.all());
    // 元の文書は変わらない (欄で「すべて置換」のキーを押しても)。重複は、囲みの中の改行も含めた1行で比べる
    h.reopen(&path);
    assert_eq!(h.text(), src);
    h.chord(Key::Char('x'), SHIFT);
    assert_eq!(
        h.text(),
        "名前,住所\r\n林,\"大阪府,\r\n北区\"\r\n森,京都\r\n"
    );
    assert!(h.notice("重複した行を 1 行消しました。"), "{}", h.all());
    h.key(Key::Char('z'), KeyMods::CTRL);
    assert_eq!(h.text(), src);
}

/// 点検の一覧で選んで直し、調べ直した結果を見る。
#[test]
fn characters_are_checked_and_fixed_from_the_list() {
    let mut h = Harness::new(Lang::Ja, 90, 20);
    let src = "か\u{3099}ぎ ｱｲ ①\r\nエレベー夕ー\r\n";
    h.open("b.txt", src);
    h.chord(Key::Char('c'), SHIFT);
    assert!(h.notice("文字の点検: b.txt"), "{}", h.all());
    assert!(h.notice("見つかった文字: 4"), "{}", h.all());
    assert!(
        h.notice("[x] 1:4  ｱｲ U+FF71 U+FF72 → アイ U+30A2 U+30A4"),
        "{}",
        h.all()
    );
    // 半角カナは直さない。似た字は印を付けて直す
    let row = |h: &Harness, s: &str| h.find(s).1;
    let go = |h: &mut Harness, s: &str| {
        for _ in 0..20 {
            let (at, to) = (h.caret().1, row(h, s));
            match at.cmp(&to) {
                std::cmp::Ordering::Less => h.key(Key::Down, NO),
                std::cmp::Ordering::Greater => h.key(Key::Up, NO),
                std::cmp::Ordering::Equal => return,
            }
        }
        panic!("{s} へ行けない:\n{}", h.all());
    };
    go(&mut h, "半角カナ");
    h.key(Key::Char(' '), NO);
    assert!(h.notice("[ ] 1:4  ｱｲ"), "{}", h.all());
    go(&mut h, "2:5");
    h.key(Key::Char(' '), NO);
    assert!(h.notice("[x] 2:5  夕"), "{}", h.all());
    // その場所を開いて戻る
    h.key(Key::Enter, NO);
    h.pump();
    assert_eq!(h.text(), src);
    assert_eq!(h.caret().1, 2, "{}", h.all());
    h.chord(Key::Char('c'), SHIFT);
    // 同じ場所から戻ると、付けた印は残っている
    assert!(h.notice("見つかった文字: 4  直す文字: 2"), "{}", h.all());
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.pump();
    assert!(h.notice("2 か所の文字を直しました。"), "{}", h.all());
    assert!(h.notice("見つかった文字: 2"), "{}", h.all());
    h.key(Key::Esc, NO);
    h.pump();
    assert_eq!(h.text(), "がぎ ｱｲ ①\r\nエレベーター\r\n");
    h.key(Key::Char('z'), KeyMods::CTRL);
    assert_eq!(h.text(), src);
}

// ---- 端末で動く強み (v0.6.16。ADR-0096) ----

/// 試験用のフォルダを作る (`EVO_TMP` の下。なければ OS の一時フォルダ)。
fn temp_base(name: &str) -> std::path::PathBuf {
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-headless-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for d in ["w", "config", "local"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    std::path::absolute(&base).unwrap()
}

/// 例から `tasks.toml` を作り、選んで動かし、F4 で移り、範囲をコマンドに通す。
#[test]
fn tasks_run_and_f4_opens_the_place() {
    let base = temp_base("task");
    let w = base.join("w");
    std::fs::write(w.join("a.txt"), "1\n2\n3\n").unwrap();
    let mut h = Harness::os(&base, 100, 30);
    h.command("file.open_folder", arg("path", w.to_str().unwrap()));
    h.command("file.open", arg("path", w.join("a.txt").to_str().unwrap()));
    // 設定のファイルがなければ、例が入る。保存すると `.evoeditor` もできる
    h.run("task.edit");
    assert!(h.text().contains("[[task]]"), "{}", h.all());
    h.key(Key::Char('s'), KeyMods::CTRL);
    h.pump();
    let toml = w.join(".evoeditor").join("tasks.toml");
    assert!(std::fs::read_to_string(&toml).unwrap().contains("[[task]]"));
    std::fs::write(
        &toml,
        "[[task]]\nname = \"調べる\"\ncommand = \"echo a.txt:3:1&& exit 2\"\n",
    )
    .unwrap();
    // メニューから
    h.key(Key::F(10), NO);
    h.key(Key::Char('r'), NO);
    assert!(h.notice("タスクを動かす"), "{}", h.all());
    h.key(Key::Enter, NO);
    h.pump();
    assert!(h.notice("調べる"), "{}", h.all());
    h.key(Key::Enter, NO);
    h.pump();
    for s in [
        "タスクの出力: 調べる",
        "a.txt:3:1",
        "[終了コード 2 ·",
        "次の場所",
    ] {
        assert!(h.notice(s), "{s}: {}", h.all());
    }
    h.key(Key::F(4), NO);
    h.pump();
    assert_eq!(h.title(), "a.txt");
    assert_eq!(h.text(), "1\n2\n3\n");
    h.chord(Key::Char('o'), SHIFT);
    assert!(h.notice("[終了コード 2 ·"), "{}", h.all());
    h.key(Key::Enter, NO);
    h.pump();
    assert_eq!(h.title(), "a.txt");
    // 本文の全体を並べ替える
    h.chord(Key::Char('p'), SHIFT);
    h.typ(if cfg!(windows) { "sort /r" } else { "sort -r" });
    h.key(Key::Enter, NO);
    h.pump();
    assert_eq!(h.text(), "3\n2\n1\n", "{}", h.all());
    h.key(Key::Char('z'), KeyMods::CTRL);
    assert_eq!(h.text(), "1\n2\n3\n");
    let _ = std::fs::remove_dir_all(&base);
}

/// Shift_JIS のログに書き足された行が、文字化けせずに出る。やめると編集できる。
#[test]
fn a_shift_jis_log_is_followed() {
    use std::io::Write;
    let base = temp_base("follow");
    let log = base.join("w").join("a.log");
    std::fs::write(
        &log,
        b"\x8bN\x93\xae\x82\xb5\x82\xdc\x82\xb5\x82\xbd\x81B\n",
    )
    .unwrap();
    let mut h = Harness::os(&base, 60, 10);
    let _ = h.app.handle(vec![App::follow_event(&log, None, false)]);
    h.pump();
    assert!(h.notice("起動しました。"), "{}", h.all());
    assert!(h.notice("Shift_JIS"), "{}", h.all());
    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    f.write_all(b"\x95\x5c\x8e\xa6\x82\xcc\x8f\x80\x94\xf5\x82\xaa\x82\xc5\x82\xab\x82\xdc\x82\xb5\x82\xbd\x81B\n").unwrap();
    drop(f);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !h.notice("表示の準備ができました。") {
        assert!(std::time::Instant::now() < end, "{}", h.all());
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.pump();
    }
    assert!(h.notice("末尾を追っています"), "{}", h.all());
    h.typ("x");
    assert!(!h.text().contains('x'));
    h.chord(Key::Char('l'), SHIFT);
    h.typ("x");
    assert!(h.text().contains('x'), "{}", h.all());
    let _ = std::fs::remove_dir_all(&base);
}

/// 標準入力を、名前のない未保存の文書として開く。
#[test]
fn stdin_is_opened_as_an_unnamed_document() {
    let mut h = Harness::new(Lang::Ja, 60, 10);
    h.app
        .set_stdin(Box::new(std::io::Cursor::new("管から\n届いた\n")));
    let _ = h.app.handle(vec![App::stdin_event(None, false)]);
    h.pump();
    assert_eq!(h.text(), "管から\n届いた\n");
    h.key(Key::Char('q'), KeyMods::CTRL);
    h.pump();
    assert!(h.app.core().shell().confirm.is_some(), "{}", h.all());
}

/// 全体の置換は、確かめている間に別の語を探しても、一覧に出した一致を置き換える (ADR-0105)。
#[test]
fn project_replace_uses_the_listed_query() {
    use evo_app::ui::Value;
    let mut h = Harness::new(Lang::En, 100, 24);
    h.fs.mkdir(wp("C:\\work\\p"));
    let b = wp("C:\\work\\p\\b.txt");
    h.fs.put(&b, b"foo boo\n");
    h.command("file.open_folder", arg("path", wp("C:\\work\\p").as_str()));
    h.command("search.in_project", arg("query", "foo"));
    h.command("search.replace_in_project", Value::Null);
    h.typ("bar");
    h.key(Key::Enter, NO);
    h.key(Key::Char('f'), KeyMods::CTRL);
    h.key(Key::Char('a'), KeyMods::CTRL);
    h.typ("o");
    h.key(Key::Esc, NO);
    h.pump();
    h.key(Key::Char('d'), KeyMods::CTRL);
    h.pump();
    assert_eq!(
        h.fs.get_string(&b).as_deref(),
        Some("bar boo\n"),
        "{}",
        h.all()
    );
}

/// `.gitignore` に足す行は、記号のある名前でもそのファイルだけに当たる。開いている `.gitignore` の
/// 終わりが多バイト文字でも足せる (ADR-0105)。
#[test]
fn git_ignore_escapes_names() {
    use evo_app::ui::Value;
    let base = std::env::var_os("EVO_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-ignore-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let repo = base.join("repo");
    for d in ["repo", "config", "local"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    if git(&repo, &["init", "-q", "-b", "main"]).is_none() {
        return;
    }
    for f in ["[x].txt", "x.txt", "n.txt"] {
        std::fs::write(repo.join(f), "x").unwrap();
    }
    let path = |p: &std::path::Path| arg("path", p.to_str().unwrap());
    let accept = || Value::object([("index", Value::Int(0))]);
    let mut h = Harness::os(&base, 90, 16);
    h.command("file.open_folder", path(&repo));
    h.command("file.open", path(&repo.join("[x].txt")));
    h.command("git.ignore", Value::Null);
    h.command("confirm.accept", accept());
    h.pump();
    let ignore = repo.join(".gitignore");
    let status = git(&repo, &["status", "--porcelain"]).unwrap();
    assert!(!status.contains("[x].txt"), "{status}");
    assert!(status.contains("?? x.txt"), "{status}");
    // 開いている .gitignore には、編集として足す
    std::fs::write(&ignore, "# あ").unwrap();
    let mut h = Harness::os(&base, 90, 16);
    h.command("file.open_folder", path(&repo));
    h.command("file.open", path(&ignore));
    h.command("file.open", path(&repo.join("n.txt")));
    h.pump();
    // ツリーから本文へ戻る
    h.key(Key::Esc, NO);
    h.command("git.ignore", Value::Null);
    h.command("confirm.accept", accept());
    h.pump();
    h.command("file.open", path(&ignore));
    let text = h.text();
    // 足す改行は OS の既定 (Windows は CRLF)
    assert_eq!(text.lines().collect::<Vec<_>>(), ["# あ", "/n.txt"]);
    let _ = std::fs::remove_dir_all(&base);
}

//! 見た目 (テーマ、文字の幅) の取り替えの試験 (05 §2.2、§5.6、ADR-0114)。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use evo_app::ui::{Capabilities, ColorDepth, CommandRequest, Event, Host, Invoker, ViewRequest};
use evo_app::{App, AppOptions, Settings};
use evo_core::LayoutQuery;
use evo_platform::Dirs;
use evo_testkit::FakeFs;
use evo_text::layout::{CellMeasure, Measure};

fn dir(name: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }).join(name)
}

fn options(fs: &FakeFs) -> AppOptions {
    fs.mkdir(dir("config"));
    fs.mkdir(dir("local"));
    AppOptions {
        product: evo_app::Product::for_test(),
        fs: Arc::new(fs.clone()),
        dirs: Dirs::at(dir("config"), dir("local")),
        settings: Settings::default(),
        binds: Vec::new(),
        warnings: Vec::new(),
        capabilities: Capabilities::default(),
        clock: Box::new(Instant::now),
        layout: None,
        commands: Vec::new(),
    }
}

fn run(app: &mut App, id: &str) {
    let _ = app.handle(vec![Event::Command(CommandRequest::user(
        id,
        Invoker::Palette,
    ))]);
}

/// 桁の何倍かで数える計測。
struct Wide(u32);

impl Measure for Wide {
    fn width(&self, s: &str) -> u32 {
        CellMeasure::default().width(s) * self.0
    }
}

impl LayoutQuery for Wide {
    fn measure(&self) -> &dyn Measure {
        self
    }
}

/// 渡した測り方で数え、作り直すと、覚えていた幅も新しくなる。
#[test]
fn a_frontend_can_bring_its_own_measure() {
    let unit = Arc::new(AtomicU32::new(8));
    let unit2 = unit.clone();
    let mut app = App::new(AppOptions {
        layout: Some(Box::new(move |_| {
            Box::new(Wide(unit2.load(Ordering::Relaxed)))
        })),
        ..options(&FakeFs::new())
    });
    // 長い行は、桁の目印を覚える
    let _ = app.handle(vec![Event::Paste {
        text: format!("a\tあ{}", "x".repeat(10_000)),
        source: evo_app::ui::PasteSource::Bracketed,
    }]);
    run(&mut app, "cursor.line_start");
    let widths = |app: &mut App| {
        let view = app.shell().editor;
        let v = app.view(&ViewRequest { view, rows: 1 });
        let s = &v.lines[0].segments;
        s.iter().map(|s| s.width).sum::<u32>()
    };
    let _ = app.handle(vec![Event::Resize {
        pane: None,
        rows: 1,
        width: 80,
    }]);
    // 画面の幅 80 に、1桁 8 の文字を並べる: `a`、タブ (32 まで)、`あ`、`x` 4つ
    assert_eq!(widths(&mut app), 80);
    run(&mut app, "cursor.line_end");
    unit.store(20, Ordering::Relaxed);
    app.reset_layout();
    run(&mut app, "cursor.line_start");
    assert_eq!(widths(&mut app), 80);
    run(&mut app, "cursor.line_end");
    let _ = app.handle(vec![Event::Key(evo_app::ui::KeyEvent::char('!'))]);
    let view = app.shell().editor;
    let v = app.view(&ViewRequest { view, rows: 1 });
    let end = v.lines[0].start_col + 80;
    // 行の終わりが見えている: 全体の幅は (4 + 2 + 10,000 + 1) 桁
    assert!((10_007 * 20..=10_007 * 20 + 80).contains(&end), "{end}");
}

/// 設定を読み直すと、テーマと幅が一緒に届く。
#[test]
fn the_look_follows_the_settings() {
    let fs = FakeFs::new();
    let mut app = App::new(options(&fs));
    let look = evo_app::look::Look {
        lang: evo_i18n::Lang::Ja,
        theme: Arc::new(evo_theme::Theme::terminal()),
        colors: ColorDepth::TrueColor,
        measure: CellMeasure::default(),
    };
    let got = Arc::new(Mutex::new(Vec::new()));
    let got2 = got.clone();
    app.follow_look(&look, move |l, _| got2.lock().unwrap().push(l));
    fs.put(
        dir("config").join("config.toml"),
        b"[ui]\nlanguage = \"en\"\n[display]\ntheme = \"light\"\nambiguous_width = \"wide\"\n",
    );
    run(&mut app, "settings.reload");
    let got = got.lock().unwrap();
    let l = got.last().expect("見た目が届く");
    assert!(l.measure.ambiguous_wide);
    assert_eq!(l.lang, evo_i18n::Lang::En);
    assert_ne!(l.theme.base(), look.theme.base());
}

/// 読み直した設定も届く。テーマを選んだだけなら、見た目だけ (ADR-0116)。
#[test]
fn the_settings_come_with_the_look_when_they_are_read_again() {
    let fs = FakeFs::new();
    let mut app = App::new(options(&fs));
    let look = evo_app::look::Look {
        lang: evo_i18n::Lang::Ja,
        theme: Arc::new(evo_theme::Theme::terminal()),
        colors: ColorDepth::TrueColor,
        measure: CellMeasure::default(),
    };
    let got = Arc::new(Mutex::new(Vec::new()));
    let got2 = got.clone();
    app.follow_look(&look, move |l, s| {
        let size = s.map(|s| s.pro.len());
        got2.lock().unwrap().push((l.theme.base(), size));
    });
    fs.put(
        dir("config").join("config.toml"),
        b"[display]\ntheme = \"light\"\n[pro.gui]\nsize = 12\n",
    );
    run(&mut app, "settings.reload");
    let _ = app.handle(vec![Event::Command(
        CommandRequest::user("view.set_theme", Invoker::External).with_args(
            evo_app::ui::Value::object([("theme", evo_app::ui::Value::from("default"))]),
        ),
    )]);
    let got = got.lock().unwrap();
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!((got[0].1, got[1].1), (Some(1), None));
    assert_ne!(got[0].0, got[1].0, "選んだテーマになる");
}

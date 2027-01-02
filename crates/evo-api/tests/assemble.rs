//! evo-api だけを使って、画素で測る画面を組み立てる試験 (09 §3、ADR-0116)。
//! ここで使うものが足りなければ、窓口に足す。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use evo_api::app::about::{self, Build};
use evo_api::app::cli::{self, Launch};
use evo_api::app::look::Look;
use evo_api::app::startup::{OpenArgs, Startup};
use evo_api::app::{App, Product, Settings};
use evo_api::front::i18n::Translator;
use evo_api::front::layout::{CellMeasure, LayoutQuery, Measure};
use evo_api::front::parts::{Gaps, Rect, pos_at, pump, split};
use evo_api::front::platform::{Dirs, FileSystem};
use evo_api::front::ui::{
    Capabilities, ColorDepth, CommandRequest, Event, Host, Invoker, KeyCode, KeyEvent, Modifiers,
    PointerButton, PointerEvent, PointerKind, Value, ViewRequest,
};
use evo_testkit::FakeFs;

const PRODUCT: Product = Product {
    name: "my-editor",
    version: "1.2.3",
    homepage: "https://example.invalid/",
    latest_url: "https://example.invalid/latest",
    releases_page: "https://example.invalid/releases",
    public_key: None,
    github_client_id: "test-client",
    github_secret: "my-editor:github.com",
    github_token_env: "MY_EDITOR_GITHUB_TOKEN",
};

const BUILD: Build = Build {
    commit: "0123456789",
    modified: false,
    profile: "debug",
    target: "test",
    rustc: "1.101.0",
    license: "MIT",
    repository: None,
};

/// 半角を 9 画素、全角を 18 画素で測る、フォントの代わり。
struct Font;

impl Measure for Font {
    fn width(&self, s: &str) -> u32 {
        CellMeasure::default().width(s) * 9
    }
}

impl LayoutQuery for Font {
    fn measure(&self) -> &dyn Measure {
        self
    }
}

fn dir(name: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }).join(name)
}

struct Window {
    app: App,
    look: Look,
    /// 本文の置き場所
    text: Rect,
    clipboard: Option<String>,
}

const ROW: u32 = 20;

impl Window {
    fn open(fs: &FakeFs, file: &Path) -> Self {
        let args = OpenArgs {
            files: vec![file.to_path_buf()],
            ..OpenArgs::default()
        };
        let dirs = Dirs::at(dir("config"), dir("local"));
        let fs: Arc<dyn FileSystem> = Arc::new(fs.clone());
        let mut startup = Startup::load(PRODUCT, fs, dirs.clone(), args);
        startup.layout = Some(Box::new(|_: &Settings| Box::new(Font)));
        let look = startup.look(ColorDepth::TrueColor);
        // Capabilities は #[non_exhaustive] なので、外のクレートからは作った後に変える
        #[allow(clippy::field_reassign_with_default)]
        let capabilities = {
            let mut c = Capabilities::default();
            c.colors = look.colors;
            c
        };
        let (mut app, first) = startup.into_app(capabilities, Box::new(Instant::now));
        let tr = Translator::new(look.lang);
        app.set_language(&tr);
        app.set_about(about::text(&tr, &PRODUCT, &BUILD, &[], &dirs));
        app.start(first);
        let mut w = Self {
            app,
            look,
            text: Rect::default(),
            clipboard: None,
        };
        w.send(Vec::new());
        w.arrange();
        w
    }

    /// 窓の大きさから区画を置き、本文の大きさを知らせる。
    fn arrange(&mut self) {
        let shell = self.app.shell();
        let area = Rect {
            x: 0,
            y: 0,
            w: 900,
            h: 400,
        };
        let gaps = Gaps {
            across: 1,
            down: 1,
            grab: 6,
            min: 80,
        };
        let placed = split(&shell.layout, area, &gaps);
        self.text = placed.panes[0].1;
        self.send(vec![Event::Resize {
            pane: None,
            rows: self.text.h / ROW,
            width: self.text.w,
        }]);
    }

    fn send(&mut self, mut events: Vec<Event>) -> bool {
        let clip = &mut self.clipboard;
        pump(&mut self.app, &mut events, |_| clip.take()).redraw
    }

    fn command(&mut self, id: &str, args: Value) {
        self.send(vec![Event::Command(
            CommandRequest::user(id, Invoker::Palette).with_args(args),
        )]);
    }

    /// 裏の仕事の結果を待つ。
    fn wait(&mut self, done: impl Fn(&mut App) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(&mut self.app) {
            assert!(Instant::now() < end, "終わらない");
            std::thread::sleep(Duration::from_millis(5));
            self.send(Vec::new());
        }
    }

    /// 画素の位置を右クリックする。
    fn right_click(&mut self, x: u32, y: u32) {
        let view = self.app.shell().editor;
        let model = self.app.view(&ViewRequest {
            view,
            rows: self.text.h / ROW,
        });
        let line = &model.lines[((y - self.text.y) / ROW) as usize];
        let pos = pos_at(line, x - self.text.x, &|s| Font.width(s));
        self.send(vec![Event::Pointer(PointerEvent {
            kind: PointerKind::Press,
            button: PointerButton::Right,
            mods: Modifiers::NONE,
            view,
            pos,
            overflow: 0,
            col: None,
        })]);
    }
}

fn first_line(app: &mut App) -> String {
    let view = app.shell().editor;
    let model = app.view(&ViewRequest { view, rows: 1 });
    let line = model.lines.first();
    line.map_or_default(|l| l.segments.iter().map(|s| s.text.as_str()).collect())
}

#[test]
fn a_window_can_be_built_from_the_api_alone() {
    let fs = FakeFs::new();
    for d in ["config", "local", "work"] {
        fs.mkdir(dir(d));
    }
    let conf = dir("config").join("config.toml");
    fs.put(&conf, b"[ui]\nlanguage = \"ja\"\n[pro.gui]\nsize = 12\n");
    let file = dir("work").join("a.txt");
    fs.put(&file, "日本語 abc\n".as_bytes());
    let mut w = Window::open(&fs, &file);
    w.wait(|app| first_line(app) == "日本語 abc");

    // 画素の幅で数えている: 全角3つ (54) と空白 (9) の次が `a`
    let (x, y) = (w.text.x, w.text.y);
    w.right_click(x + 54 + 9 + 2, y);
    let menu = w.app.shell().palette.expect("操作の一覧");
    assert!(menu.items.iter().any(|i| i.command == "edit.paste"));
    w.send(vec![Event::Key(KeyEvent::new(
        KeyCode::Esc,
        Modifiers::NONE,
    ))]);
    w.clipboard = Some("貼".into());
    w.command("edit.paste", Value::Null);
    assert_eq!(first_line(&mut w.app), "日本語 貼abc");

    // 設定を読み直すと、見た目と、この画面だけの設定が届く
    let got = Arc::new(Mutex::new(Vec::<(bool, String)>::new()));
    let (to, old) = (got.clone(), w.look.theme.clone());
    w.app.follow_look(&w.look, move |look, settings| {
        let pro = settings.map_or_default(|s| format!("{:?}", s.pro));
        let changed = look.theme.base() != old.base();
        to.lock().unwrap().push((changed, pro));
    });
    fs.put(
        &conf,
        b"[display]\ntheme = \"light\"\n[pro.gui]\nsize = 14\n",
    );
    w.command("settings.reload", Value::Null);
    let got = got.lock().unwrap();
    let (changed, pro) = got.last().expect("届く");
    assert!(changed);
    assert!(pro.contains("14"), "{pro}");
}

/// 画面を出さない呼び出しは、この窓口だけで終わり、続けて開くときは開くものを返す。
#[test]
fn the_command_line_is_shared() {
    let Launch { open, .. } = cli::launch(&PRODUCT, &[], ["a.txt".into()]).expect("画面を出す");
    assert_eq!(open.files, [PathBuf::from("a.txt")]);
    assert!(cli::launch(&PRODUCT, &[], ["--version".into()]).is_err());
}

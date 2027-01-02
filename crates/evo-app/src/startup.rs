//! 起動の手順のうち、画面の作りによらない部分 (04 §8.2、ADR-0109)。
//!
//! 実行ファイルは、[`Startup::load`] で設定を読み、[`Startup::look`] で見た目を決め、[`Startup::into_app`] で
//! [`App`] を作り、画面の用意ができたら [`App::start`] で復旧からファイルを開くまでを行う。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use evo_core::commands::UserBinding;
use evo_core::menu::FrontCommand;
use evo_platform::{Dirs, FileSystem};
use evo_ui::{Capabilities, Host as _, Message};

use crate::{
    App, AppOptions, Clock, LayoutFactory, Product, Settings, config, prepare_dirs, split_goto,
};

/// 起動のときに開くもの (04 §8.1)。
#[derive(Debug, Clone, Default)]
pub struct OpenArgs {
    /// ファイルとフォルダ (渡された順。`ファイル:行[:桁]` も)
    pub files: Vec<PathBuf>,
    /// 標準入力 (`-`) を開く位置。これより前に渡したファイルの数 (04 §8.9)
    pub stdin: Option<usize>,
    /// ファイルの末尾を追う (04 §5.7)
    pub follow: bool,
    /// 判定をせずに使う文字コード
    pub encoding: Option<String>,
}

/// 引数のファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileArg {
    path: PathBuf,
    /// 開いた後に動かす行と桁 (どちらも1から)
    goto: Option<(usize, Option<usize>)>,
}

/// 引数を `ファイル:行[:桁]` として読む (04 §8.1)。その名前のものがあれば、名前として扱う。
fn file_arg(arg: &Path, exists: &dyn Fn(&Path) -> bool) -> FileArg {
    let whole = FileArg {
        path: arg.to_path_buf(),
        goto: None,
    };
    let Some(s) = arg.to_str() else {
        return whole;
    };
    let (name, goto) = split_goto(s);
    // Windows の `C:10` は、ドライブ C の今のフォルダの `10`
    let drive = cfg!(windows) && name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic();
    if goto.is_none() || name.is_empty() || drive || exists(arg) {
        return whole;
    }
    FileArg {
        path: PathBuf::from(name),
        goto,
    }
}

/// 設定を読み終えて、[`App`] を作る前のもの。
pub struct Startup {
    /// 設定。`ui_language` は、[`Startup::look`] で OS の言語も見て決め直す
    pub settings: Settings,
    /// 起動の後に知らせる警告
    pub warnings: Vec<Message>,
    /// 文字の幅の測り方を設定から作る関数。`None` なら端末のセルの幅 (ADR-0114)
    pub layout: Option<LayoutFactory>,
    /// 画面の側が自分で行う操作 (05 §2.22)
    pub commands: Vec<FrontCommand>,
    product: Product,
    pub(crate) fs: Arc<dyn FileSystem>,
    pub(crate) dirs: Dirs,
    binds: Vec<UserBinding>,
    files: Vec<FileArg>,
    args: OpenArgs,
}

impl std::fmt::Debug for Startup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Startup")
            .field("dirs", &self.dirs)
            .field("args", &self.args)
            .finish_non_exhaustive()
    }
}

impl Startup {
    /// 設定の場所を確かめ、設定と、開くフォルダの設定を読む (04 §8.2 の手順 4)。
    pub fn load(product: Product, fs: Arc<dyn FileSystem>, dirs: Dirs, args: OpenArgs) -> Self {
        let writable = prepare_dirs(fs.as_ref(), &dirs);
        let (mut settings, binds, mut warnings) =
            config::load_from(fs.as_ref(), &dirs.config, product.name, writable);
        // 今のフォルダからの相対のパスは、絶対のパスにしてから開く (スワップや同じファイルの判定、
        // 残ったファイルの検索が、起動した場所によらないように)
        let files: Vec<FileArg> = args
            .files
            .iter()
            .map(|p| {
                let mut a = file_arg(p, &|p| fs.exists(p));
                if let Ok(p) = std::path::absolute(&a.path) {
                    a.path = p;
                }
                a
            })
            .collect();
        // ワークスペースの設定 (06 §6.5)。引数の最初のフォルダを根にする
        if let Some(root) = files.iter().map(|a| &a.path).find(|p| is_dir(&*fs, p)) {
            let (trust, _) = config::read_trust(fs.as_ref(), &dirs.config);
            let trusted = config::is_trusted(&trust, root);
            let (s, w) = config::apply_workspace(fs.as_ref(), root, settings, trusted);
            settings = s;
            warnings.extend(w);
        }
        Self {
            settings,
            warnings,
            layout: None,
            commands: Vec::new(),
            product,
            fs,
            dirs,
            binds,
            files,
            args,
        }
    }

    /// PC ごとの場所にログを書き始める (04 §8.2 の手順 5)。書けなければ、起動の後に知らせる。
    pub fn start_log(&mut self) {
        let dir = self.dirs.logs();
        if let Err(e) = crate::logger::init(&dir) {
            self.warnings.push(
                Message::new("notice-open-failed")
                    .arg("path", dir.display().to_string())
                    .arg("reason", e.to_string()),
            );
        }
        log::info!("{} {} を起動", self.product.name, self.product.version);
    }

    /// [`App`] と、[`App::start`] に渡すものを作る。
    pub fn into_app(self, capabilities: Capabilities, clock: Clock) -> (App, FirstOpen) {
        let first = FirstOpen {
            expire_days: self.settings.swap_expire_days,
            restore: self.settings.session_restore
                && self.files.is_empty()
                && self.args.stdin.is_none(),
            files: self.files,
            args: self.args,
        };
        let app = App::new(AppOptions {
            product: self.product,
            fs: self.fs,
            dirs: self.dirs,
            settings: self.settings,
            binds: self.binds,
            warnings: self.warnings,
            capabilities,
            clock,
            layout: self.layout,
            commands: self.commands,
        });
        (app, first)
    }
}

/// 復旧の後に開くもの。
#[derive(Debug)]
pub struct FirstOpen {
    expire_days: u64,
    /// 前回のタブを戻す
    restore: bool,
    files: Vec<FileArg>,
    args: OpenArgs,
}

fn is_dir(fs: &dyn FileSystem, p: &Path) -> bool {
    fs.metadata(p).is_ok_and(|m| m.is_dir)
}

impl App {
    /// 復旧の候補を探し、前回のタブを戻し、引数のものを開く (04 §8.2 の手順 6 と 7)。
    /// 標準入力を開くときは、先に [`App::set_stdin`] で渡しておく。
    pub fn start(&mut self, first: FirstOpen) {
        self.startup_recovery(first.expire_days);
        // 引数がなければ、前回のセッションを戻す (04 §8.7)
        if first.restore {
            self.restore_session();
        }
        // すべてをタブで開き、最初のファイルを前に出す (04 §8.1、05 §2.5.3)
        let OpenArgs {
            stdin,
            follow,
            ref encoding,
            ..
        } = first.args;
        let encoding = encoding.as_deref();
        let mut events = Vec::new();
        for (i, a) in first.files.iter().enumerate() {
            if stdin == Some(i) {
                events.push(Self::stdin_event(encoding, i > 0));
            }
            let background = !events.is_empty();
            events.push(if follow && !is_dir(self.fs.as_ref(), &a.path) {
                Self::follow_event(&a.path, encoding, background)
            } else {
                Self::open_event(&a.path, encoding, background, a.goto)
            });
        }
        if stdin == Some(first.files.len()) {
            events.push(Self::stdin_event(encoding, !first.files.is_empty()));
        }
        let _ = self.handle(events);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_ui::{CommandRequest, Event, Invoker, KeyCode, KeyEvent, Modifiers, Value};

    #[test]
    fn file_and_line() {
        let none = |_: &Path| false;
        let arg = |s: &str| {
            let a = file_arg(Path::new(s), &none);
            (a.path.to_string_lossy().into_owned(), a.goto)
        };
        assert_eq!(arg("a.txt"), ("a.txt".into(), None));
        assert_eq!(arg("a.txt:12"), ("a.txt".into(), Some((12, None))));
        assert_eq!(arg("d/a.txt:12:3"), ("d/a.txt".into(), Some((12, Some(3)))));
        assert_eq!(arg("a.txt:0"), ("a.txt:0".into(), None));
        assert_eq!(arg("a.txt:x"), ("a.txt:x".into(), None));
        assert_eq!(arg(":12"), (":12".into(), None));
        if cfg!(windows) {
            assert_eq!(arg("C:10"), ("C:10".into(), None));
            assert_eq!(arg("C:\\a.txt:10"), ("C:\\a.txt".into(), Some((10, None))));
        }
        // その名前のファイルがあれば、名前として扱う
        let a = file_arg(Path::new("a.txt:12"), &|_| true);
        assert_eq!((a.path, a.goto), (PathBuf::from("a.txt:12"), None));
    }

    fn base(name: &str) -> PathBuf {
        Path::new(if cfg!(windows) { "C:\\" } else { "/" }).join(name)
    }

    fn fs() -> evo_testkit::FakeFs {
        let fs = evo_testkit::FakeFs::new();
        for d in ["config", "local", "w"] {
            fs.mkdir(base(d));
        }
        for n in ["a.txt", "b.txt", "c.txt"] {
            fs.put(base("w").join(n), format!("{n}\n2\n3\n").as_bytes());
        }
        fs
    }

    fn load(fs: &evo_testkit::FakeFs, args: OpenArgs) -> Startup {
        let dirs = Dirs::at(base("config"), base("local"));
        Startup::load(Product::for_test(), Arc::new(fs.clone()), dirs, args)
    }

    /// 画面を開かずに起動を終える。
    fn run(s: Startup, stdin: &'static str) -> App {
        let (mut app, first) =
            s.into_app(Capabilities::default(), Box::new(std::time::Instant::now));
        app.disable_job_threads();
        if !stdin.is_empty() {
            app.set_stdin(Box::new(stdin.as_bytes()));
        }
        app.start(first);
        for _ in 0..20 {
            let _ = app.handle(Vec::new());
        }
        app
    }

    fn tabs(app: &mut App) -> Vec<String> {
        app.shell()
            .panes
            .iter()
            .flat_map(|p| p.tabs.iter().map(|t| t.title.clone().unwrap_or_default()))
            .collect()
    }

    fn text(app: &App) -> String {
        let core = app.core();
        core.document(core.main_document())
            .unwrap()
            .text
            .to_string_lossless()
    }

    fn files(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|n| base("w").join(n)).collect()
    }

    /// 引数のファイルと標準入力を、渡した順のタブで開き、最初のものを前に出す。
    #[test]
    fn opens_the_arguments_in_order() {
        let fs = fs();
        let s = load(
            &fs,
            OpenArgs {
                files: files(&["a.txt:2", "b.txt"]),
                stdin: Some(1),
                ..Default::default()
            },
        );
        let mut app = run(s, "管から\n");
        let t = tabs(&mut app);
        assert_eq!(t.len(), 3, "{t:?}");
        assert_eq!((t[0].as_str(), t[2].as_str()), ("a.txt", "b.txt"));
        assert_eq!(text(&app), "a.txt\n2\n3\n");
        let view = app.core().view_state(app.core().active_view()).unwrap();
        assert_eq!(view.selection.primary().head, "a.txt\n".len());
    }

    /// 引数の最初のフォルダの設定を重ねる。信頼していないので、git の設定は使わない。
    #[test]
    fn reads_the_settings_of_the_folder() {
        let fs = fs();
        fs.put(
            base("config").join(config::CONFIG_FILE),
            b"[editor]\ntab_width = 3\ninsert_spaces = true\n",
        );
        fs.put(
            config::workspace_config_path(&base("w")),
            b"[editor]\ntab_width = 5\n[git]\npath = \"x\"\n",
        );
        let s = load(&fs, OpenArgs::default());
        assert_eq!((s.settings.tab_width, s.warnings.len()), (3, 0));
        let s = load(
            &fs,
            OpenArgs {
                files: vec![base("w").join("a.txt"), base("w")],
                ..Default::default()
            },
        );
        assert_eq!((s.settings.tab_width, s.settings.insert_spaces), (5, true));
        assert_eq!(s.warnings.len(), 1, "{:?}", s.warnings);
        assert!(app_root(&run(s, "")).is_some_and(|r| r == base("w")));
    }

    fn app_root(app: &App) -> Option<PathBuf> {
        app.core().workspace_root()
    }

    /// 前回のタブは、引数も標準入力もなく、設定が真のときだけ戻す。
    #[test]
    fn restores_the_session_only_without_arguments() {
        let fs = fs();
        let args = |names: &[&str]| OpenArgs {
            files: files(names),
            ..Default::default()
        };
        let mut app = run(load(&fs, args(&["a.txt", "b.txt"])), "");
        let _ = app.handle(vec![evo_ui::Event::Command(evo_ui::CommandRequest::user(
            "app.quit",
            evo_ui::Invoker::Palette,
        ))]);
        assert!(fs.get(base("local").join("session.toml")).is_some());
        assert_eq!(tabs(&mut run(load(&fs, args(&[])), "")), ["a.txt", "b.txt"]);
        assert_eq!(tabs(&mut run(load(&fs, args(&["c.txt"])), "")), ["c.txt"]);
        let stdin = OpenArgs {
            stdin: Some(0),
            ..Default::default()
        };
        assert_eq!(tabs(&mut run(load(&fs, stdin), "x")).len(), 1);
        fs.put(
            base("config").join(config::CONFIG_FILE),
            b"[session]\nrestore = false\n",
        );
        let t = tabs(&mut run(load(&fs, args(&[])), ""));
        assert!(!t.iter().any(|n| n == "a.txt"), "{t:?}");
    }

    /// 残ったスワップがあれば、ファイルを開くだけの起動でも、復元するかを尋ねる。
    #[test]
    fn asks_about_leftover_swaps() {
        let fs = fs();
        let swap = Dirs::at(base("config"), base("local")).swap();
        fs.mkdir(&swap);
        let ask = |fs: &evo_testkit::FakeFs| {
            let args = OpenArgs {
                files: files(&["a.txt"]),
                ..Default::default()
            };
            run(load(fs, args), "")
                .shell()
                .confirm
                .map(|c| c.message.id)
        };
        assert_eq!(ask(&fs), None);
        let gone = evo_platform::ProcessIdentity {
            pid: u32::MAX - 5,
            created: 1,
        };
        let swap = swap.join(crate::swap::swap_name("x", gone));
        fs.put(
            &swap,
            b"evoeditor-swap 1\npid=4294967290\ncreated=1\nversion=2\npath=\nencoding=utf-8\ncodes=\nbom=0\nhash=\n\nlost",
        );
        // 期限切れにしない
        fs.set_modified(&swap, u64::MAX);
        assert!(ask(&fs).is_some());
    }

    /// `pro.*` の値は、ユーザーの設定のものだけが、警告なしで実行ファイルに届く (06 §6.4)。
    #[test]
    fn pro_settings_reach_the_executable() {
        let fs = fs();
        let conf = base("config").join(config::CONFIG_FILE);
        fs.put(&conf, b"[pro.gui]\nfont = \"A\"\nsize = 12\n");
        fs.put(
            config::workspace_config_path(&base("w")),
            b"[pro.gui]\nfont = \"evil\"\n[pro.extra]\nx = 1\n",
        );
        fs.put(
            base("config").join(config::TRUST_FILE),
            config::trust_toml(&[base("w")]).as_bytes(),
        );
        let s = load(
            &fs,
            OpenArgs {
                files: vec![base("w")],
                ..Default::default()
            },
        );
        assert!(s.warnings.is_empty(), "{:?}", s.warnings);
        let font = |s: &Settings| s.pro["gui"].get("font").cloned();
        assert_eq!(font(&s.settings), Some("A".into()));
        assert_eq!(s.settings.pro["gui"].get("size"), Some(&12.into()));
        assert_eq!(s.settings.pro.len(), 1);
        // 読み直したときは、新しい値が設定のフックに届く
        let mut app = run(s, "");
        let (tx, rx) = std::sync::mpsc::channel();
        app.set_settings_hook(Box::new(move |s| {
            let _ = tx.send(s.pro.clone());
            Vec::new()
        }));
        fs.put(&conf, b"[pro.gui]\nfont = \"B\"\n");
        app.reload_settings(false);
        assert_eq!(rx.recv().unwrap()["gui"].get("font"), Some(&"B".into()));
        let _ = app.handle(Vec::new());
        assert_eq!(font(app.core().settings()), Some("B".into()));
        // 画面から変えたときも同じ。ほかの行は変えず、反映したことは知らせない (ADR-0118)
        let _ = app.handle(vec![]);
        app.change_setting("pro.gui.font", Some(&"C".into()))
            .unwrap();
        assert_eq!(fs.get(&conf).unwrap(), b"[pro.gui]\nfont = \"C\"\n");
        assert_eq!(rx.recv().unwrap()["gui"].get("font"), Some(&"C".into()));
        app.change_setting("editor.tab_width", Some(&2.into()))
            .unwrap();
        let before = app.shell().notice;
        let _ = app.handle(Vec::new());
        assert_eq!(app.core().settings().tab_width, 2);
        assert_eq!(app.shell().notice, before);
        app.change_setting("editor.tab_width", None).unwrap();
        let _ = app.handle(Vec::new());
        assert_eq!(app.core().settings().tab_width, 4);
        // 配色の試し見は、設定を変えない
        let (tx, seen) = std::sync::mpsc::channel();
        app.set_theme_hook(Box::new(move |name| {
            let _ = tx.send(name.to_owned());
            Vec::new()
        }));
        let kept = fs.get(&conf);
        app.preview_theme(Some("light"));
        app.preview_theme(None);
        assert_eq!(seen.try_iter().collect::<Vec<_>>(), ["light", "default"]);
        assert_eq!(fs.get(&conf), kept);
        // 受けない値と知らないキーでは、ファイルを変えない
        let kept = fs.get(&conf);
        for (key, value) in [
            ("editor.tab_width", Value::Int(99)),
            ("editor.tab", 1.into()),
        ] {
            assert!(app.change_setting(key, Some(&value)).is_err());
        }
        assert_eq!(fs.get(&conf), kept);
        // タブで編集の途中なら書かない
        let run = |id: &str| Event::Command(CommandRequest::user(id, Invoker::Palette));
        for ev in [
            run("settings.open"),
            Event::Key(KeyEvent::new(KeyCode::Esc, Modifiers::NONE)),
            Event::Key(KeyEvent::char('#')),
        ] {
            let _ = app.handle(vec![ev]);
            for _ in 0..20 {
                let _ = app.handle(Vec::new());
            }
        }
        let problem = app.settings_state().problem.unwrap();
        let e = app.change_setting("editor.tab_width", Some(&2.into()));
        assert_eq!(
            (problem.id.as_str(), e),
            ("setting-unsaved", Err(problem.clone()))
        );
        assert_eq!(fs.get(&conf), kept);
        // 表でない値は使わない
        let (s, w) = config::parse_config("pro = 1\n");
        assert!(s.pro.is_empty() && w.is_empty());
    }
}

//! evoeditor の `Host` の実装と、ジョブ・スワップ・タイマーの実行 (02 §3、ADR-0035)。
//!
//! Core は I/O を持たない。ここで Core の出したサービス向けの効果を実行し、結果を
//! イベントとして Core に返す。フロントエンド (evo-tui) は `Host` だけを見る。

pub mod about;
pub mod cli;
pub mod config;
pub mod convert;
pub mod git;
pub mod github;
pub mod history;
pub mod jobs;
pub mod load;
pub mod logger;
pub mod look;
pub mod lsp;
mod options;
mod product;
pub mod project;
pub mod recent;
pub mod recovery;
mod rewrite;
mod runner;
pub mod save;
pub mod session;
mod snippetlist;
pub mod startup;
pub mod stdin;
pub mod swap;
pub mod tail;
mod tasklist;
pub mod update;
pub mod util;

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use evo_core::commands::{Keymap, Registry, UserBinding};
use evo_core::jobs::{FileChange, JobId, ServiceEffect, ServiceEvent, SyntaxRequest, TimerId};
use evo_core::{Core, CoreEffect, CoreEvent, Env};
use evo_platform::{Dirs, FileSystem, ProcessIdentity};
use evo_ui::{
    Capabilities, CommandRequest, Effect, Event, Host, Invoker, Message, Notice, ShellModel, Value,
    ViewModel, ViewRequest, Waker,
};

pub use options::{SettingItem, SettingKind, SettingStart, SettingsState};
pub use product::Product;

pub use evo_core::commands::Context;
pub use evo_core::encoding::TextEncoding;
pub use evo_core::jobs::{LoadRequest, SaveRequest};
pub use evo_core::menu::{FrontCommand, MenuGroupId, MenuPlace};
pub use evo_core::sanitize::sanitize;
pub use evo_core::settings::{AmbiguousWidth, Settings, UiLanguage};
pub use evo_core::split_goto;
pub use evo_core::themes::BUILTIN_THEMES;
/// 文字の幅の測り方 ([`LayoutFactory`] が返すもの) と、端末のセルの幅で測るもの。
pub use evo_core::{CellLayout, LayoutQuery};
/// 境界の型 (実行ファイルが evo-ui に直接依存しないように)。
pub use evo_ui as ui;

/// 時計 (試験では手で進める)。
pub type Clock = Box<dyn Fn() -> Instant + Send>;

/// 起動に要るもの。
pub struct AppOptions {
    /// 製品の情報
    pub product: Product,
    /// ファイルシステム
    pub fs: Arc<dyn FileSystem>,
    /// 置き場所
    pub dirs: Dirs,
    /// 設定
    pub settings: Settings,
    /// 利用者のキー割り当て
    pub binds: Vec<UserBinding>,
    /// 設定を読んだときの警告
    pub warnings: Vec<Message>,
    /// フロントエンドの能力
    pub capabilities: Capabilities,
    /// 時計
    pub clock: Clock,
    /// 文字の幅の測り方を設定から作る関数。`None` なら端末のセルの幅 (05 §2.2、ADR-0114)
    pub layout: Option<LayoutFactory>,
    /// 画面の側が自分で行う操作 (05 §2.22)
    pub commands: Vec<FrontCommand>,
}

/// 文字の幅の測り方を、設定から作る関数。起動のときと、設定を読み直したときと、
/// [`App::reset_layout`] で呼ぶ。
pub type LayoutFactory = Box<dyn FnMut(&Settings) -> Box<dyn LayoutQuery + Send> + Send>;

/// 既定のキーに、画面の側の操作のキーと、利用者の割り当てを重ねる。
fn make_keymap(
    registry: &Registry,
    commands: &[FrontCommand],
    binds: &[UserBinding],
    warnings: &mut Vec<Message>,
) -> Keymap {
    let mut keymap = Keymap::defaults();
    let mut bad = keymap.add_front(commands);
    bad.extend(keymap.apply_user(registry, binds));
    let warn = |w| Message::new("config-bad-binding").arg("what", w);
    warnings.extend(bad.into_iter().map(warn));
    keymap
}

fn cell_layout(settings: &Settings) -> Box<dyn LayoutQuery + Send> {
    Box::new(CellLayout(settings.cell_measure()))
}

impl std::fmt::Debug for AppOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppOptions")
            .field("dirs", &self.dirs)
            .finish()
    }
}

#[derive(Default)]
struct WakerSlot(Mutex<Option<Arc<dyn Waker>>>);

impl WakerSlot {
    fn wake(&self) {
        if let Some(w) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            w.notify();
        }
    }
}

/// 読み直した設定を、フロントエンドの側 (テーマ、文字の幅、表示の言語) に当てる関数。
/// 返すのは警告。
pub type SettingsHook = Box<dyn FnMut(&mut Settings) -> Vec<Message> + Send>;

/// 選んだテーマ (選んでいる途中の試し見も) を、フロントエンドの側に当てる関数 (05 §5.6)。
/// 返すのは警告。
pub type ThemeHook = Box<dyn FnMut(&str) -> Vec<Message> + Send>;

/// `Host` の実装。
pub struct App {
    product: Product,
    core: Core,
    layout: Box<dyn LayoutQuery + Send>,
    layout_factory: Option<LayoutFactory>,
    commands: Vec<FrontCommand>,
    fs: Arc<dyn FileSystem>,
    dirs: Dirs,
    me: ProcessIdentity,
    marks: Arc<swap::OpenMarks>,
    tx: Sender<ServiceEvent>,
    rx: Receiver<ServiceEvent>,
    waker: Arc<WakerSlot>,
    timers: BinaryHeap<Reverse<(Instant, TimerId)>>,
    cancels: HashMap<JobId, Arc<AtomicBool>>,
    swap: swap::SwapHandle,
    clock: Clock,
    jobs_enabled: bool,
    /// ファイルの監視 (04 §5.6)。最初の依頼で作る
    watcher: Option<Box<dyn evo_platform::Watcher>>,
    watcher_tried: bool,
    /// 構文の色付けのスレッド (04 §9)。最初の依頼で起こす
    syntax: Option<evo_syntax::SyntaxHandle>,
    /// 試験 (`disable_job_threads`) では、色付けをその場で行う
    syntax_inline: Option<Box<evo_syntax::Engine>>,
    /// PC の git (v0.5。ADR-0069)
    git: Arc<jobs::GitSlot>,
    /// 更新 (v0.5。ADR-0070)
    update: Arc<update::UpdateService>,
    /// GitHub のサインイン (v0.5。ADR-0071)
    github: Arc<github::GithubService>,
    /// evoeditor 自身の実行ファイル (対話の rebase で git から呼ばせる。v0.6.3)
    self_exe: Option<std::path::PathBuf>,
    /// 言語サーバーの係 (v0.5。最初の依頼で起こす)
    lsp: Option<lsp::LspHandle>,
    /// 言語サーバーを起こす手段と、実行ファイルを探す関数 (試験では差し替える)
    lsp_spawner: Arc<dyn evo_platform::ProcessSpawner>,
    lsp_resolve: lsp::Resolver,
    /// タスクと外部コマンドを起こす手段 (v0.6.16)
    runner: Arc<dyn evo_platform::ProcessSpawner>,
    /// 標準入力 (v0.6.16。起動の引数に `-` があるときだけ)
    stdin: stdin::StdinSlot,
    /// 試験でブラウザーで開こうとした URL
    opened_urls: Vec<String>,
    /// 設定を読み直したときに呼ぶ (v0.6.9。06 §6.5)
    on_settings: Option<SettingsHook>,
    on_theme: Option<ThemeHook>,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App").field("dirs", &self.dirs).finish()
    }
}

impl App {
    /// 作る。スワップのスレッドを起こす。
    pub fn new(opts: AppOptions) -> Self {
        let mut warnings = opts.warnings;
        let mut layout_factory = opts.layout;
        let layout = match layout_factory.as_mut() {
            Some(f) => f(&opts.settings),
            None => cell_layout(&opts.settings),
        };
        let git = Arc::new(jobs::GitSlot::new(
            opts.settings.git_path.clone(),
            Arc::new(evo_platform::OsProcessSpawner::new()),
        ));
        let update = Arc::new(update::UpdateService::new(
            opts.product,
            std::env::current_exe().ok(),
            opts.dirs.local.join("update-checked"),
        ));
        let github = Arc::new(github::GithubService::new(
            opts.product,
            evo_platform::os_secret_store(),
            std::env::current_exe().ok(),
        ));
        let mut core = Core::new(opts.settings, Keymap::default(), opts.capabilities);
        core.add_front_commands(opts.commands.clone());
        let keymap = make_keymap(core.registry(), &opts.commands, &opts.binds, &mut warnings);
        core.set_keymap(keymap);
        core.set_product(opts.product.name, opts.product.version);
        core.schedule_update_check((opts.clock)());
        core.set_home_dir(
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(std::path::PathBuf::from),
        );
        core.set_config_dir(opts.dirs.config.clone());
        core.set_user_themes(config::user_themes(opts.fs.as_ref(), &opts.dirs.config));
        // 信頼の一覧 (06 §6.6)
        let (trust, w) = config::read_trust(opts.fs.as_ref(), &opts.dirs.config);
        core.set_trust_list(trust);
        warnings.extend(w);
        // よく使うフォルダと最近のフォルダ、OS のファイラーを出せるか (v0.6.5)
        let (marks, folders, w) = config::read_bookmarks(opts.fs.as_ref(), &opts.dirs.config);
        core.set_places(marks, folders);
        core.set_desktop(evo_platform::filer::has_desktop());
        if core.settings().session_recent_files > 0 {
            core.set_recent_files(recent::read_recent(opts.fs.as_ref(), &opts.dirs.local));
        }
        warnings.extend(w);
        let (tx, rx) = std::sync::mpsc::channel();
        let waker = Arc::new(WakerSlot::default());
        let me = ProcessIdentity::current();
        let w2 = waker.clone();
        let swap = swap::spawn(
            opts.fs.clone(),
            opts.dirs.swap(),
            me,
            tx.clone(),
            Arc::new(move || w2.wake()),
        );
        for w in warnings {
            let _ = tx.send(ServiceEvent::Notice(Notice::warning(w)));
        }
        Self {
            product: opts.product,
            core,
            layout,
            layout_factory,
            commands: opts.commands,
            fs: opts.fs,
            marks: Arc::new(swap::OpenMarks::new(opts.dirs.swap(), me)),
            dirs: opts.dirs,
            me,
            tx,
            rx,
            waker,
            timers: BinaryHeap::new(),
            cancels: HashMap::new(),
            swap,
            clock: opts.clock,
            jobs_enabled: true,
            watcher: None,
            watcher_tried: false,
            syntax: None,
            syntax_inline: None,
            git,
            update,
            github,
            self_exe: std::env::current_exe().ok(),
            lsp: None,
            lsp_spawner: Arc::new(evo_platform::OsProcessSpawner::new()),
            lsp_resolve: lsp::path_resolver(),
            runner: Arc::new(evo_platform::OsProcessSpawner::new()),
            stdin: Default::default(),
            opened_urls: Vec::new(),
            on_settings: None,
            on_theme: None,
        }
    }

    /// 設定を読み直したときに呼ぶ関数を渡す (v0.6.9。06 §6.5)。
    pub fn set_settings_hook(&mut self, hook: SettingsHook) {
        self.on_settings = Some(hook);
    }

    /// テーマを選んだときに呼ぶ関数を渡す (v0.6.10。05 §5.6)。
    pub fn set_theme_hook(&mut self, hook: ThemeHook) {
        self.on_theme = Some(hook);
    }

    /// 文字の幅の測り方を作り直す。フォントや拡大率を変えたときに呼ぶ。
    pub fn reset_layout(&mut self) {
        let settings = self.core.settings().clone();
        self.make_layout(&settings);
    }

    fn make_layout(&mut self, settings: &Settings) {
        let Some(f) = self.layout_factory.as_mut() else {
            // 曖昧幅の設定は表示の設定にも入っているので、覚えた幅は Core が捨てる
            self.layout = cell_layout(settings);
            return;
        };
        self.layout = f(settings);
        self.core.layout_changed(&Env {
            layout: self.layout.as_ref(),
            now: (self.clock)(),
        });
    }

    /// 選んだテーマを `config.toml` に書く。書けなくても、この起動の間は選んだテーマで動く。
    fn save_theme(&mut self, name: &str) {
        let (fs, dir) = (self.fs.as_ref(), &self.dirs.config);
        let n = match config::write_theme(fs, dir, self.product.name, name) {
            Err(m) => Notice::warning(m),
            // 開いているフォルダの設定が勝つので、次に開いたときは元に戻る
            Ok(())
                if self.core.workspace_root().is_some_and(|r| {
                    config::workspace_theme(fs, &r).is_some_and(|t| t != name)
                }) =>
            {
                Notice::warning(Message::new("notice-theme-workspace").arg("theme", name))
            }
            Ok(()) => Notice::info(Message::new("notice-theme-set").arg("theme", name)),
        };
        self.notify(n);
    }

    /// 設定、キー割り当て、テーマを読み直して Core に渡す。`quiet` なら、反映したことを知らせない。
    fn reload_settings(&mut self, quiet: bool) {
        let root = self.root();
        let r = config::reload(
            self.fs.as_ref(),
            &self.dirs.config,
            root.as_ref().map(|(p, t)| (p.as_path(), *t)),
        );
        let (mut settings, binds, mut warnings) = match r {
            Ok(x) => x,
            Err(bad) => {
                // 今の設定のまま動く
                for m in bad {
                    self.notify(Notice::error(m));
                }
                return;
            }
        };
        if let Some(h) = self.on_settings.as_mut() {
            warnings.extend(h(&mut settings));
        }
        let keymap = make_keymap(self.core.registry(), &self.commands, &binds, &mut warnings);
        self.make_layout(&settings);
        let _ = self
            .tx
            .send(ServiceEvent::Settings(Box::new(evo_core::Reloaded {
                settings,
                keymap,
                themes: config::user_themes(self.fs.as_ref(), &self.dirs.config),
                warnings,
                quiet,
            })));
        self.waker.wake();
    }

    /// ループを起こす手段を渡す。
    pub fn set_waker(&self, waker: Arc<dyn Waker>) {
        *self.waker.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
    }

    /// 次のタイマーの時刻。ループはこの時刻までに `handle` を呼ぶ。
    pub fn next_deadline(&self) -> Option<Instant> {
        self.timers.peek().map(|Reverse((at, _))| *at)
    }

    /// スワップのスレッドへの窓口 (閉じるときに書き終えるのを待つ。06 §6.2)。
    pub fn swap_handle(&self) -> swap::SwapHandle {
        self.swap.clone()
    }

    /// 未保存の文書があるか。
    pub fn has_unsaved(&self) -> bool {
        self.core.has_unsaved()
    }

    /// Core (試験と問い合わせ用)。
    pub fn core(&self) -> &Core {
        &self.core
    }

    /// ヘルプの最後に出す行 (設定の場所など)。
    pub fn set_help_footer(&mut self, footer: Vec<Message>) {
        self.core.set_help_footer(footer);
    }

    /// バージョン情報の本文 (`help.about`。05 §2.11)。
    pub fn set_about(&mut self, text: String) {
        self.core.set_about(text);
    }

    /// 訳してほしい文言 ID (パレットで絞り込むコマンドと分類の名前)。
    pub fn label_ids(&self) -> Vec<String> {
        self.core.label_ids()
    }

    /// 起動したときのカレントディレクトリを渡す (05 §2.7)。
    pub fn set_working_dir(&mut self, dir: PathBuf) {
        self.core.set_working_dir(dir);
    }

    /// 置き場所。
    pub fn dirs(&self) -> &Dirs {
        &self.dirs
    }

    /// 起動時の復旧の候補を探して Core に渡す (04 §8.2 の手順 4 と 6)。
    pub fn startup_recovery(&mut self, expire_days: u64) {
        let fs = self.fs.clone();
        swap::release_open_marks(fs.as_ref(), &self.dirs.swap(), self.me);
        let mut items = recovery::scan_leftovers(fs.as_ref(), &self.dirs.config, None);
        items.extend(recovery::scan_markers(fs.as_ref(), &self.dirs.markers()));
        let (swaps, notices) = recovery::scan_swaps(fs.as_ref(), &self.dirs.swap(), expire_days);
        items.extend(swaps);
        for n in notices {
            let _ = self.tx.send(ServiceEvent::Notice(n));
        }
        if !items.is_empty() {
            let _ = self.tx.send(ServiceEvent::Recovery(items));
        }
    }

    /// 前回のセッションを戻す (04 §8.7)。起動の引数にファイルもフォルダもなく、
    /// `session.restore` が真のときに、復旧の後で呼ぶ。
    pub fn restore_session(&mut self) {
        let fs = self.fs.clone();
        let (s, missing) = match session::read_session(fs.as_ref(), &self.dirs.local) {
            Ok(Some(x)) => x,
            Ok(None) => return,
            Err(m) => {
                self.notify(Notice::warning(m));
                return;
            }
        };
        let _ = self
            .tx
            .send(ServiceEvent::RestoreSession(Box::new(s), missing));
    }

    /// 終わるときに、このプロセスが開いている印を消す (ADR-0044)。
    pub fn release_open_marks(&self) {
        swap::release_open_marks(self.fs.as_ref(), &self.dirs.swap(), self.me);
    }

    /// 引数のファイルを開く要求を作る (04 §8.1)。
    /// `background` なら、前に出さずに区画の最後のタブとして開く (2つ目以降のファイル)。
    /// `goto` は、開いた後に動かす行と桁 (どちらも1から。04 §8.1)。
    pub fn open_event(
        path: &Path,
        encoding: Option<&str>,
        background: bool,
        goto: Option<(usize, Option<usize>)>,
    ) -> Event {
        let mut args = vec![("path", Value::String(path.to_string_lossy().into_owned()))];
        if let Some(e) = encoding {
            args.push(("encoding", Value::String(e.to_owned())));
        }
        if background {
            args.push(("background", Value::Bool(true)));
        }
        if let Some((line, column)) = goto {
            args.push(("line", Value::Int(i64::try_from(line).unwrap_or(i64::MAX))));
            if let Some(c) = column {
                args.push(("column", Value::Int(i64::try_from(c).unwrap_or(i64::MAX))));
            }
        }
        Event::Command(
            CommandRequest::user("file.open", Invoker::External).with_args(Value::object(args)),
        )
    }

    /// 標準入力を渡す。[`App::stdin_event`] で開いたときに、1回だけ読む (04 §8.9)。
    pub fn set_stdin(&self, input: Box<dyn std::io::Read + Send>) {
        *self.stdin.lock().unwrap_or_else(|e| e.into_inner()) = Some(input);
    }

    /// 標準入力を開く要求を作る (04 §8.9)。
    pub fn stdin_event(encoding: Option<&str>, background: bool) -> Event {
        let mut args = vec![("stdin", Value::Bool(true))];
        if let Some(e) = encoding {
            args.push(("encoding", Value::String(e.to_owned())));
        }
        if background {
            args.push(("background", Value::Bool(true)));
        }
        Event::Command(
            CommandRequest::user("file.open", Invoker::External).with_args(Value::object(args)),
        )
    }

    /// ファイルの末尾を追う要求を作る (04 §5.7)。
    pub fn follow_event(path: &Path, encoding: Option<&str>, background: bool) -> Event {
        let mut args = vec![
            ("path", Value::String(path.to_string_lossy().into_owned())),
            ("follow", Value::Bool(true)),
        ];
        if let Some(e) = encoding {
            args.push(("encoding", Value::String(e.to_owned())));
        }
        if background {
            args.push(("background", Value::Bool(true)));
        }
        Event::Command(
            CommandRequest::user("file.open", Invoker::External).with_args(Value::object(args)),
        )
    }

    /// 知らせを入れる (起動時の警告など)。
    pub fn notify(&self, notice: Notice) {
        let _ = self.tx.send(ServiceEvent::Notice(notice));
    }

    /// 走っているジョブの数 (ベンチマークで、読み込みの後の目印づくりを待つのに使う)。
    #[doc(hidden)]
    pub fn running_jobs(&self) -> usize {
        self.cancels.len()
    }

    /// 試験用: 言語サーバーを起こす手段と、実行ファイルを探す関数を差し替える。
    #[doc(hidden)]
    pub fn set_lsp_spawner(
        &mut self,
        spawner: Arc<dyn evo_platform::ProcessSpawner>,
        resolve: lsp::Resolver,
    ) {
        self.lsp = None;
        self.lsp_spawner = spawner;
        self.lsp_resolve = resolve;
    }

    /// 試験用: ブラウザーで開こうとした URL。
    #[doc(hidden)]
    pub fn opened_urls(&self) -> &[String] {
        &self.opened_urls
    }

    /// 試験用: ジョブをスレッドで走らせずに、`take_jobs` で取り出せるようにする。
    #[doc(hidden)]
    pub fn disable_job_threads(&mut self) {
        self.jobs_enabled = false;
    }

    /// 試験用: git から呼ばせる evoeditor 自身の実行ファイルを差し替える (v0.6.3)。
    #[doc(hidden)]
    pub fn set_self_exe(&mut self, exe: std::path::PathBuf) {
        self.self_exe = Some(exe);
    }

    fn job_env(&self) -> jobs::JobEnv {
        let w = self.waker.clone();
        jobs::JobEnv {
            fs: self.fs.clone(),
            markers: self.dirs.markers(),
            marks: self.marks.clone(),
            history: self.dirs.local.join("history"),
            config: self.dirs.config.clone(),
            global_ignores: self.jobs_enabled,
            git: self.git.clone(),
            update: self.update.clone(),
            github: self.github.clone(),
            self_exe: self.self_exe.clone(),
            runner: self.runner.clone(),
            stdin: self.stdin.clone(),
            me: self.me,
            tx: self.tx.clone(),
            wake: Arc::new(move || w.wake()),
        }
    }

    fn feed(&mut self, ev: CoreEvent, out: &mut Vec<Effect>) {
        let now = (self.clock)();
        let effects = {
            let env = Env {
                layout: self.layout.as_ref(),
                now,
            };
            self.core.handle(ev, &env)
        };
        for e in effects {
            match e {
                CoreEffect::Ui(u) => out.push(u),
                CoreEffect::Service(s) => self.service(s),
                _ => {}
            }
        }
    }

    /// 監視するフォルダを置き換える。通知はシェルの通知として Core に渡す (04 §5.6)。
    /// 試験 (`disable_job_threads`) では監視しない。
    fn watch(&mut self, dirs: &[PathBuf]) {
        if !self.jobs_enabled {
            return;
        }
        if self.watcher.is_none() && !self.watcher_tried {
            self.watcher_tried = true;
            let tx = self.tx.clone();
            let w = self.waker.clone();
            let notify = move |ev: evo_platform::WatchEvent| {
                let kind = match ev.kind {
                    evo_platform::WatchKind::Changed => FileChange::Changed,
                    evo_platform::WatchKind::Removed => FileChange::Removed,
                    evo_platform::WatchKind::Renamed => FileChange::Renamed,
                    evo_platform::WatchKind::Overflow => FileChange::Overflow,
                };
                if tx
                    .send(ServiceEvent::FileChanged {
                        path: ev.path,
                        kind,
                    })
                    .is_ok()
                {
                    w.wake();
                }
            };
            self.watcher = evo_platform::os_watcher(Box::new(move |ev| {
                util::guarded("ファイルの監視", || notify(ev));
            }));
        }
        if let Some(w) = self.watcher.as_mut() {
            w.set_dirs(dirs);
        }
    }

    /// 構文の色付けの依頼を渡す。
    fn syntax(&mut self, req: SyntaxRequest) {
        if !self.jobs_enabled {
            let e = self.syntax_inline.get_or_insert_with(Default::default);
            if let Some(r) = e.answer(req) {
                let _ = self.tx.send(r);
            }
            return;
        }
        let h = self.syntax.get_or_insert_with(|| {
            let tx = self.tx.clone();
            let w = self.waker.clone();
            evo_syntax::spawn(Box::new(move |r| {
                if tx.send(r).is_ok() {
                    w.wake();
                }
            }))
        });
        h.send(req);
    }

    fn service(&mut self, s: ServiceEffect) {
        match s {
            ServiceEffect::Job(req) => {
                let cancel = Arc::new(AtomicBool::new(false));
                self.cancels.insert(req.id, cancel.clone());
                let env = self.job_env();
                if self.jobs_enabled {
                    jobs::spawn(env, req, cancel);
                } else {
                    let outcome = jobs::run_guarded(&env, &req, &cancel);
                    let _ = self.tx.send(ServiceEvent::JobDone {
                        id: req.id,
                        doc: req.doc,
                        version: req.version,
                        outcome,
                    });
                }
            }
            ServiceEffect::CancelJob(id) => {
                if let Some(c) = self.cancels.remove(&id) {
                    c.store(true, Ordering::Relaxed);
                }
            }
            ServiceEffect::Timer { id, at } => self.timers.push(Reverse((at, id))),
            ServiceEffect::Swap(req) => self.swap.send(req),
            ServiceEffect::DocClosed(doc) => {
                self.marks.release(self.fs.as_ref(), doc);
                if self.jobs_enabled {
                    evo_platform::trim_memory_soon();
                }
            }
            ServiceEffect::DocMoved { doc, path } => {
                self.marks.moved(self.fs.as_ref(), doc, &path);
            }
            ServiceEffect::Recovery(action) => {
                if let Some(n) = recovery::execute(self.fs.as_ref(), &action) {
                    let _ = self.tx.send(ServiceEvent::Notice(n));
                }
            }
            ServiceEffect::Watch(dirs) => self.watch(&dirs),
            ServiceEffect::Syntax(req) => self.syntax(req),
            ServiceEffect::Lsp(req) => {
                if self.lsp.is_none() {
                    if matches!(req, evo_core::jobs::LspRequest::Shutdown) {
                        return;
                    }
                    let w = self.waker.clone();
                    self.lsp = Some(lsp::LspHandle::spawn(
                        self.product,
                        self.lsp_spawner.clone(),
                        self.lsp_resolve.clone(),
                        self.fs.clone(),
                        self.tx.clone(),
                        Arc::new(move || w.wake()),
                    ));
                }
                if let Some(h) = &self.lsp {
                    h.send(req);
                }
            }
            ServiceEffect::OpenUrl(url) => {
                if !self.jobs_enabled {
                    self.opened_urls.push(url);
                } else if let Err(e) = evo_platform::open_url(&url) {
                    self.notify(Notice::error(
                        Message::new("notice-open-url-failed")
                            .arg("url", evo_core::sanitize::sanitize(&url))
                            .arg("reason", e.to_string()),
                    ));
                }
            }
            ServiceEffect::OpenPath { path, reveal } => {
                // 試験 (ジョブを動かさない) では OS のアプリを出さない
                let r = if !self.jobs_enabled {
                    Ok(())
                } else if reveal {
                    evo_platform::filer::reveal_path(&path)
                } else {
                    evo_platform::filer::open_path(&path)
                };
                if let Err(e) = r {
                    self.notify(Notice::error(
                        Message::new("notice-tree-open-os-failed")
                            .arg(
                                "path",
                                evo_core::sanitize::sanitize(&path.to_string_lossy()),
                            )
                            .arg("reason", e.to_string()),
                    ));
                }
            }
            ServiceEffect::ReloadConfig => self.reload_settings(false),
            ServiceEffect::ShowTheme(name) => {
                let warnings = self.on_theme.as_mut().map(|h| h(&name));
                for w in warnings.unwrap_or_default() {
                    self.notify(Notice::warning(w));
                }
            }
            ServiceEffect::SaveTheme(name) => self.save_theme(&name),
            ServiceEffect::SaveRecentFiles {
                opened,
                gone,
                limit,
            } => {
                // 終了の直前なので、その場で書く (04 §8.8)。書けなくても終了は止めない
                if let Err(e) =
                    recent::update_recent(self.fs.as_ref(), &self.dirs.local, &opened, &gone, limit)
                {
                    log::warn!("最近のファイルを書けない: {e}");
                }
            }
            ServiceEffect::SaveSession(s) => {
                // 終了の直前なので、その場で書く (04 §8.7)。書けなくても終了は止めない
                if let Err(e) = session::write_session(self.fs.as_ref(), &self.dirs.local, &s) {
                    log::warn!("セッションを書けない: {e}");
                }
            }
            _ => {}
        }
    }
}

impl Host for App {
    fn handle(&mut self, events: Vec<Event>) -> Vec<Effect> {
        let mut out = Vec::new();
        // ジョブの結果とシェルの通知を先に入れる
        while let Ok(ev) = self.rx.try_recv() {
            if let ServiceEvent::JobDone { id, .. } = &ev {
                self.cancels.remove(id);
            }
            // 閉じた後に読み終えた文書の印は、だれも消さないのでここで消す
            if let ServiceEvent::JobDone { doc, .. } = &ev
                && self.core.document(*doc).is_none()
            {
                self.marks.release(self.fs.as_ref(), *doc);
            }
            self.feed(CoreEvent::Service(ev), &mut out);
        }
        let now = (self.clock)();
        while let Some(Reverse((at, id))) = self.timers.peek().copied() {
            if at > now {
                break;
            }
            self.timers.pop();
            self.feed(CoreEvent::Service(ServiceEvent::Timer(id)), &mut out);
        }
        for e in events {
            self.feed(CoreEvent::Ui(e), &mut out);
        }
        // 試験でジョブをその場で走らせたときの結果
        if !self.jobs_enabled {
            while let Ok(ev) = self.rx.try_recv() {
                self.feed(CoreEvent::Service(ev), &mut out);
            }
        }
        merge_redraws(out)
    }

    fn view(&mut self, request: &ViewRequest) -> ViewModel {
        let env = Env {
            layout: self.layout.as_ref(),
            now: (self.clock)(),
        };
        self.core.view(request, &env)
    }

    fn shell(&mut self) -> ShellModel {
        self.core.shell()
    }

    fn text(
        &self,
        view: evo_ui::ViewId,
        range: std::ops::Range<usize>,
    ) -> Option<evo_ui::TextSlice> {
        self.core.text(view, range)
    }
}

/// 再描画の効果を1つにまとめる。
fn merge_redraws(effects: Vec<Effect>) -> Vec<Effect> {
    let mut out = Vec::with_capacity(effects.len());
    let mut redraw: Option<Vec<evo_ui::ViewId>> = None;
    for e in effects {
        match e {
            Effect::Redraw(v) => {
                redraw = Some(match redraw {
                    None => v,
                    Some(prev) if prev.is_empty() || v.is_empty() => Vec::new(),
                    Some(mut prev) => {
                        for x in v {
                            if !prev.contains(&x) {
                                prev.push(x);
                            }
                        }
                        prev
                    }
                });
            }
            other => out.push(other),
        }
    }
    if let Some(r) = redraw {
        out.push(Effect::Redraw(r));
    }
    out
}

/// 起動時の置き場所の準備 (04 §8.2 の手順 4 と 5)。設定の場所に書けるかを返す。
pub fn prepare_dirs(fs: &dyn FileSystem, dirs: &Dirs) -> bool {
    let writable = evo_platform::is_writable_dir(fs, &dirs.config);
    let _ = fs.create_dir_all(&dirs.local, true);
    let _ = fs.create_dir_all(&dirs.swap(), true);
    let _ = fs.create_dir_all(&dirs.markers(), true);
    writable
}

/// 閉じるときに、渡し済みのスワップを書き終えるまで待つ上限 (06 §6.2)。
pub const CLOSE_WAIT: Duration = Duration::from_secs(3);

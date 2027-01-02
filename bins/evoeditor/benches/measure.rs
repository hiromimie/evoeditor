//! 速度とメモリの実測 (09 §5、ADR-0026、ADR-0039)。
//!
//! `cargo bench -p evoeditor --bench measure` で回す。場面ごとに自分を子プロセスとして
//! 起こし、メモリの最大値が場面どうしで混ざらないようにする。生成するファイルは
//! `EVO_TMP` (なければ OS の一時フォルダ) の下の `bench\` に置く (ADR-0042)。
//! 1GB の場面は `--1gb` を付けたときだけ回す。フォルダ、Git、全体の検索の場面は、
//! このリポジトリ自身を開いて測る (v0.4.1。09 §5)。

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use evo_app::ui::{
    Capabilities, Event, Host, KeyCode, KeyEvent, Modifiers, PointerButton, PointerEvent,
    PointerKind, ShellModel, StatusItem, ViewModel, ViewRequest, Waker,
};
use evo_app::{App, AppOptions, Settings};
use evo_platform::{Dirs, FileSystem, OsFs};
use evo_tui::{CellMeasure, Frontend, Lang};

const MB: usize = 1024 * 1024;

fn work_dir() -> PathBuf {
    let base = std::env::var_os("EVO_TMP").map_or_else(std::env::temp_dir, PathBuf::from);
    let d = base.join("bench");
    std::fs::create_dir_all(&d).expect("作業用のフォルダを作れる");
    d
}

/// 日本語と ASCII の混ざった行を `size` バイトほど書く。`lines` が偽なら1行にする。
fn generate(path: &Path, size: usize, lines: bool) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() as usize >= size) {
        return;
    }
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("作れる"));
    let unit_lines = "日本語のテキストと ASCII text が混ざった行です。0123456789 abcdefghij\r\n";
    let unit_one = "日本語のテキストと ASCII text が混ざった行です。0123456789 abcdefghij ";
    let unit = if lines { unit_lines } else { unit_one };
    let mut written = 0;
    let mut i = 0usize;
    while written < size {
        // 改行の混在も少し入れる
        let u = if lines && i.is_multiple_of(97) {
            unit_lines.trim_end_matches("\r\n").to_owned() + "\n"
        } else {
            unit.to_owned()
        };
        f.write_all(u.as_bytes()).expect("書ける");
        written += u.len();
        i += 1;
    }
    f.flush().expect("書ける");
}

/// 12 行に1つ `needle` の入る行を `size` バイトほど書く (100MB で一致が上限の 100,000 件)。
fn generate_needles(path: &Path, size: usize) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() as usize >= size) {
        return;
    }
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("作れる"));
    let line = "日本語のテキストと ASCII text が混ざった行です。0123456789 abcdefghij\n";
    let (mut written, mut i) = (0, 0usize);
    while written < size {
        if i.is_multiple_of(12) {
            f.write_all(b"needle ").expect("書ける");
            written += 7;
        }
        f.write_all(line.as_bytes()).expect("書ける");
        written += line.len();
        i += 1;
    }
    f.flush().expect("書ける");
}

/// 引数が1つのコマンド。
fn command_with(id: &str, name: &'static str, value: &str) -> Event {
    let v = evo_app::ui::Value::from(value);
    command(id, evo_app::ui::Value::object([(name, v)]))
}

/// 簡易の色付けの測定用に、Rust か JSON のそれらしい本文を `size` バイトほど書く。
fn generate_code(path: &Path, size: usize, json: bool) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() as usize >= size) {
        return;
    }
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("作れる"));
    let mut written = 0;
    let mut i = 0usize;
    if json {
        f.write_all(b"[\n").expect("書ける");
    }
    while written < size {
        let l = if json {
            format!(
                "  {{\"id\": {i}, \"name\": \"日本語 {i}\", \"ok\": true, \"tags\": [\"a\", \"b\"], \"v\": 1.5e3}},\n"
            )
        } else {
            format!(
                "/// 説明 {i}\npub fn f{i}(x: u32) -> String {{ /* c */ let s = \"日本語 {i}\\n\"; format!(\"{{s}}{{x}}\") }}\n"
            )
        };
        f.write_all(l.as_bytes()).expect("書ける");
        written += l.len();
        i += 1;
    }
    if json {
        f.write_all(b"  {}\n]\n").expect("書ける");
    }
    f.flush().expect("書ける");
}

struct ChanWaker(Mutex<mpsc::Sender<()>>);

impl Waker for ChanWaker {
    fn notify(&self) {
        let _ = self.0.lock().map(|s| s.send(()));
    }
}

struct Run {
    app: App,
    fe: Frontend,
    rx: mpsc::Receiver<()>,
}

impl Run {
    fn new() -> Self {
        Self::with(Settings::default())
    }

    fn with(settings: Settings) -> Self {
        Self::trusting(settings, &[])
    }

    /// `trusted` のフォルダを信頼してから起こす (v0.5 から Git と言語サーバーは信頼の後。ADR-0069)。
    fn trusting(settings: Settings, trusted: &[PathBuf]) -> Self {
        let dir = work_dir().join("dirs");
        let fs: Arc<dyn FileSystem> = Arc::new(OsFs::new());
        let dirs = Dirs::at(dir.join("evoeditor-config"), dir.join("local"));
        evo_app::prepare_dirs(fs.as_ref(), &dirs);
        std::fs::write(
            dirs.config.join(evo_app::config::TRUST_FILE),
            evo_app::config::trust_toml(trusted),
        )
        .expect("信頼の一覧を書ける");
        let app = App::new(AppOptions {
            product: evo_app::Product::for_test(),
            fs,
            dirs,
            settings,
            binds: Vec::new(),
            warnings: Vec::new(),
            capabilities: Capabilities::default(),
            clock: Box::new(Instant::now),
            layout: None,
            commands: Vec::new(),
        });
        let (tx, rx) = mpsc::channel();
        app.set_waker(Arc::new(ChanWaker(Mutex::new(tx))));
        let fe = Frontend::new(Lang::Ja, CellMeasure::default(), 120, 40);
        Self { app, fe, rx }
    }

    /// 大きな画面 (240桁×90行) で、ファイルを開いて裏の仕事が終わるまで待つ (v0.6.31)。
    fn big_screen(settings: Settings, path: &Path) -> Self {
        let mut r = Self::with(settings);
        r.fe = Frontend::new(Lang::Ja, CellMeasure::default(), 240, 90);
        let _ = r.app.handle(vec![open(path)]);
        r.until_loaded();
        r.until_idle();
        r.frame();
        r
    }

    /// 引数のないコマンドを1つ。
    fn run(&mut self, id: &str) {
        let _ = self.app.handle(vec![command(id, evo_app::ui::Value::Null)]);
    }

    fn frame(&mut self) -> usize {
        self.fe.render(&mut self.app).len()
    }

    fn shell(&mut self) -> ShellModel {
        self.app.shell()
    }

    fn view(&mut self) -> ViewModel {
        let editor = self.app.shell().editor;
        self.app.view(&ViewRequest {
            view: editor,
            rows: 38,
        })
    }

    fn loading(&mut self) -> bool {
        self.shell()
            .status
            .iter()
            .any(|s| matches!(s, StatusItem::Loading { .. }))
    }

    /// 本文の最初の行が出るまで回す。
    fn until_text(&mut self) {
        loop {
            let _ = self.app.handle(Vec::new());
            let vm = self.view();
            if vm.lines.first().is_some_and(|l| !l.segments.is_empty()) {
                return;
            }
            let _ = self.rx.recv_timeout(Duration::from_millis(50));
        }
    }

    /// 読み込みが終わるまで回す。
    fn until_loaded(&mut self) {
        loop {
            let _ = self.app.handle(Vec::new());
            if !self.loading() {
                return;
            }
            let _ = self.rx.recv_timeout(Duration::from_millis(50));
        }
    }

    /// 読み込みの後のジョブ (長い行の目印づくり。ADR-0033) が終わるまで待つ。
    fn until_idle(&mut self) {
        loop {
            let _ = self.app.handle(Vec::new());
            if self.app.running_jobs() == 0 {
                return;
            }
            let _ = self.rx.recv_timeout(Duration::from_millis(50));
        }
    }
}

fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}

fn mem() -> String {
    match evo_platform::memory_usage() {
        Some((peak, commit)) => format!(
            "最大 {:.1} MB / コミット {:.1} MB",
            peak as f64 / MB as f64,
            commit as f64 / MB as f64
        ),
        None => "測れない".to_owned(),
    }
}

fn key(c: char) -> Event {
    Event::Key(KeyEvent::new(KeyCode::Char(c), Modifiers::NONE))
}

fn open(path: &Path) -> Event {
    App::open_event(path, None, false, None)
}

/// コマンドを送る。
fn command(id: &str, args: evo_app::ui::Value) -> Event {
    use evo_app::ui::{CommandRequest, Invoker};
    Event::Command(CommandRequest::user(id, Invoker::Palette).with_args(args))
}

/// このリポジトリの一番上 (Git のリポジトリとして開く。v0.4.1、09 §5)。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("bins/evoeditor の2つ上")
        .to_path_buf()
}

/// フォルダを開いて、ツリーと Git の状態が出そろうまで回す。30 秒で出そろわなければ偽。
fn open_repo(r: &mut Run) -> bool {
    let root = repo_root();
    let _ = r.app.handle(vec![command(
        "file.open_folder",
        evo_app::ui::Value::object([(
            "path",
            evo_app::ui::Value::from(root.to_string_lossy().as_ref()),
        )]),
    )]);
    let limit = Instant::now() + Duration::from_secs(30);
    loop {
        let _ = r.app.handle(Vec::new());
        let branch = r
            .shell()
            .status
            .iter()
            .any(|s| matches!(s, StatusItem::Branch(_)));
        if branch && r.app.running_jobs() == 0 {
            return true;
        }
        if Instant::now() > limit {
            return false;
        }
        let _ = r.rx.recv_timeout(Duration::from_millis(50));
    }
}

/// 中ほどへ移って1文字入れ、次の表示モデルが出るまでの時間。
fn edit_middle(r: &mut Run, size: usize) -> (Duration, Duration) {
    let view = r.shell().editor;
    let p = |kind| {
        Event::Pointer(PointerEvent {
            kind,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
            view,
            pos: size / 2,
            overflow: 0,
            col: None,
        })
    };
    let t = Instant::now();
    let _ = r
        .app
        .handle(vec![p(PointerKind::Press), p(PointerKind::Release)]);
    let _ = r.view();
    let jump = t.elapsed();
    // 何回か入れて最も遅いものを取る
    let mut worst = Duration::ZERO;
    for _ in 0..20 {
        let t = Instant::now();
        let _ = r.app.handle(vec![key('x')]);
        let _ = r.view();
        worst = worst.max(t.elapsed());
    }
    (jump, worst)
}

/// 変化のない1画面と、1文字の入力から画面までの平均。
fn frame_and_typing(r: &mut Run, n: u32) -> (Duration, Duration) {
    r.frame();
    let t = Instant::now();
    for _ in 0..n {
        r.frame();
    }
    let idle = t.elapsed() / n;
    let t = Instant::now();
    for _ in 0..n {
        let _ = r.app.handle(vec![key('y')]);
        r.frame();
    }
    (idle, t.elapsed() / n)
}

/// 1行ずつのスクロールから画面までの平均。
fn scrolling(r: &mut Run, n: u32) -> Duration {
    let view = r.shell().editor;
    let t = Instant::now();
    for _ in 0..n {
        let amount = evo_app::ui::ScrollAmount::Lines(1);
        let _ = r.app.handle(vec![Event::Scroll { view, amount }]);
        r.frame();
    }
    t.elapsed() / n
}

/// 試験用の偽の言語サーバーが診断を 1,000 件出す文書の終わりで、入力から画面まで (v0.5.1)。
fn lsp_diags(dir: &Path) {
    use serde_json::{Value as Json, json};
    const DIAGS: usize = 1000;
    let proj = std::path::absolute(dir.join("lsp-proj")).expect("絶対のパス");
    std::fs::create_dir_all(&proj).expect("作れる");
    std::fs::write(proj.join("Cargo.toml"), "").expect("書ける");
    let mut src = String::new();
    for i in 0..DIAGS * 2 {
        src.push_str(&format!("fn f{i}() {{ let unused_{i} = 1; }}\n"));
    }
    let file = proj.join("main.rs");
    std::fs::write(&file, &src).expect("書ける");
    let diags = move || -> Vec<Json> {
        (0..DIAGS)
            .map(|i| {
                let l = i * 2;
                json!({"range": {"start": {"line": l, "character": 15},
                                 "end": {"line": l, "character": 30}},
                       "severity": 2, "message": "unused variable"})
            })
            .collect()
    };
    let server = evo_testkit::FakeLanguageServer::standard(move |m| {
        let method = m.get("method").and_then(Json::as_str);
        if matches!(
            method,
            Some("textDocument/didOpen" | "textDocument/didChange")
        ) {
            let uri = m["params"]["textDocument"]["uri"].clone();
            return Some(vec![json!({"jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {"uri": uri, "diagnostics": diags()}})]);
        }
        Some(Vec::new())
    });
    let mut r = Run::trusting(Settings::default(), std::slice::from_ref(&proj));
    r.app.set_lsp_spawner(
        Arc::new(server),
        Arc::new(|name: &str| Some(PathBuf::from("/bin").join(name))),
    );
    let _ = r.app.handle(vec![open(&file)]);
    r.until_loaded();
    let limit = Instant::now() + Duration::from_secs(30);
    loop {
        let _ = r.app.handle(Vec::new());
        let shown = r.view().lines.iter().any(|l| l.gutter.diag.is_some());
        if shown {
            break;
        }
        assert!(Instant::now() < limit, "診断が 30 秒で出ない");
        let _ = r.rx.recv_timeout(Duration::from_millis(20));
    }
    let _ = r
        .app
        .handle(vec![command("cursor.doc_end", evo_app::ui::Value::Null)]);
    let (idle, typing) = frame_and_typing(&mut r, 20);
    println!(
        "| 診断 {DIAGS} 件の文書の終わり (偽の言語サーバー) | 変化のない1画面 {} / 1文字から画面まで {} | {} |",
        ms(idle),
        ms(typing),
        mem()
    );
}

/// 候補を 10,000 件返す偽の言語サーバーで、続けて打ったとき、打ち始めから目的の候補が出るまで
/// (v0.6.13、ADR-0093)。
fn lsp_complete(dir: &Path) {
    use serde_json::json;
    const ITEMS: usize = 10_000;
    const WORD: &str = "item_";
    let proj = std::path::absolute(dir.join("lsp-comp")).expect("絶対のパス");
    std::fs::create_dir_all(&proj).expect("作れる");
    std::fs::write(proj.join("Cargo.toml"), "").expect("書ける");
    let file = proj.join("main.rs");
    std::fs::write(&file, "\n").expect("書ける");
    let body: Vec<serde_json::Value> = (0..ITEMS)
        .map(|i| {
            json!({"label": format!("item_{i:05}"), "kind": 3, "detail": "fn(&self) -> usize",
                   "documentation": {"kind": "markdown", "value": "x".repeat(200)}})
        })
        .collect();
    let server = evo_testkit::FakeLanguageServer::standard(move |m| {
        if m["method"] == "textDocument/didOpen" {
            let at = json!({"line": 0, "character": 0});
            return Some(vec![json!({"jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {"uri": m["params"]["textDocument"]["uri"],
                    "diagnostics": [{"range": {"start": at, "end": at}, "message": "ready"}]}})]);
        }
        if m["method"] != "textDocument/completion" {
            return Some(Vec::new());
        }
        Some(vec![json!({"jsonrpc": "2.0", "id": m["id"],
            "result": {"isIncomplete": false, "items": body}})])
    });
    let mut r = Run::trusting(Settings::default(), std::slice::from_ref(&proj));
    r.app.set_lsp_spawner(
        Arc::new(server),
        Arc::new(|name: &str| Some(PathBuf::from("/bin").join(name))),
    );
    let _ = r.app.handle(vec![open(&file)]);
    r.until_loaded();
    // 起動が済むのを、診断の印で待つ
    let limit = Instant::now() + Duration::from_secs(30);
    loop {
        let _ = r.app.handle(Vec::new());
        if r.view().lines.iter().any(|l| l.gutter.diag.is_some()) {
            break;
        }
        assert!(Instant::now() < limit, "言語サーバーが 30 秒で起きない");
        let _ = r.rx.recv_timeout(Duration::from_millis(20));
    }
    // 80ms ごとに1文字打つ
    let start = Instant::now();
    let limit = start + Duration::from_secs(30);
    let mut typed = 0;
    let shown = loop {
        let _ = r.app.handle(Vec::new());
        if r.app.shell().popup.is_some() {
            break start.elapsed();
        }
        assert!(Instant::now() < limit, "候補が 30 秒で出ない");
        let next = start + Duration::from_millis(80) * typed as u32;
        if typed < WORD.len() && Instant::now() >= next {
            let _ = r.app.handle(vec![key(char::from(WORD.as_bytes()[typed]))]);
            typed += 1;
        }
        let _ = r.rx.recv_timeout(Duration::from_millis(1));
    };
    r.frame();
    println!(
        "| 補完の候補 {ITEMS} 件 (偽の言語サーバー、80ms ごとに打つ) | 打ち始めから一覧まで {} ({typed} 文字目) | {} |",
        ms(shown),
        mem()
    );
}

fn scenario(name: &str) {
    let dir = work_dir();
    match name {
        "empty" => {
            let t = Instant::now();
            let mut r = Run::new();
            let _ = r.view();
            let vm_t = t.elapsed();
            r.frame();
            let first = t.elapsed();
            println!(
                "| 空の文書で起動 | 表示モデル {} / 最初の画面 {} | {} |",
                ms(vm_t),
                ms(first),
                mem()
            );
        }
        "1mb" => {
            let p = dir.join("1mb.txt");
            generate(&p, MB, true);
            let t = Instant::now();
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_text();
            let vm_t = t.elapsed();
            r.frame();
            let first = t.elapsed();
            r.until_loaded();
            let all = t.elapsed();
            println!(
                "| 1MB を開く | 表示モデル {} / 最初の画面 {} / 読み終わり {} | {} |",
                ms(vm_t),
                ms(first),
                ms(all),
                mem()
            );
        }
        "100mb" => {
            let p = dir.join("100mb.txt");
            generate(&p, 100 * MB, true);
            let t = Instant::now();
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_text();
            r.frame();
            let first = t.elapsed();
            r.until_loaded();
            let all = t.elapsed();
            let (jump, worst) = edit_middle(&mut r, 100 * MB);
            let t2 = Instant::now();
            r.frame();
            let draw = t2.elapsed();
            println!(
                "| 100MB (行あり) | 最初の画面 {} / 読み終わり {} / 中ほどへ {} / 入力から表示モデル (最悪) {} / 端末への書き出し {} | {} |",
                ms(first),
                ms(all),
                ms(jump),
                ms(worst),
                ms(draw),
                mem()
            );
        }
        "100mb-1line" => {
            let p = dir.join("100mb-1line.txt");
            generate(&p, 100 * MB, false);
            let t = Instant::now();
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_text();
            r.frame();
            let first = t.elapsed();
            r.until_loaded();
            let all = t.elapsed();
            r.until_idle();
            let marks = t.elapsed();
            let (jump, worst) = edit_middle(&mut r, 100 * MB);
            println!(
                "| 100MB が1行 | 最初の画面 {} / 読み終わり {} / 目印ができるまで {} / 中ほどへ {} / 入力から表示モデル (最悪) {} | {} |",
                ms(first),
                ms(all),
                ms(marks),
                ms(jump),
                ms(worst),
                mem()
            );
        }
        "100mb-1line-wrap" => {
            let p = dir.join("100mb-1line.txt");
            generate(&p, 100 * MB, false);
            let mut r = Run::with(Settings {
                wrap: true,
                ..Settings::default()
            });
            let _ = r.app.handle(vec![open(&p)]);
            r.until_text();
            r.frame();
            r.until_loaded();
            r.until_idle();
            let (jump, worst) = edit_middle(&mut r, 100 * MB);
            let t = Instant::now();
            for _ in 0..20 {
                let _ = r.app.handle(vec![Event::Key(KeyEvent::new(
                    KeyCode::PageUp,
                    Modifiers::NONE,
                ))]);
                let _ = r.view();
            }
            let page = t.elapsed() / 20;
            println!(
                "| 100MB が1行 (折り返す) | 中ほどへ {} / 入力から表示モデル (最悪) {} / Page Up (平均) {} | {} |",
                ms(jump),
                ms(worst),
                ms(page),
                mem()
            );
        }
        "1gb" => {
            let p = dir.join("1gb.txt");
            generate(&p, 1024 * MB, true);
            let t = Instant::now();
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_text();
            r.frame();
            let first = t.elapsed();
            r.until_loaded();
            let all = t.elapsed();
            println!(
                "| 1GB (行あり) | 最初の画面 {} / 読み終わり {} | {} |",
                ms(first),
                ms(all),
                mem()
            );
        }
        "long-edit" => {
            let mut r = Run::new();
            let mut samples = Vec::new();
            for round in 0..30 {
                for _ in 0..2000 {
                    let _ = r.app.handle(vec![key('a')]);
                }
                let _ = r.app.handle(vec![Event::Paste {
                    text: "貼り付けた日本語\n".repeat(200),
                    source: evo_app::ui::PasteSource::Bracketed,
                }]);
                for _ in 0..500 {
                    let _ = r.app.handle(vec![Event::Key(KeyEvent::new(
                        KeyCode::Char('z'),
                        Modifiers::CTRL,
                    ))]);
                }
                r.frame();
                if round % 10 == 9 {
                    samples.push(evo_platform::memory_usage().map_or(0, |(_, c)| c / MB as u64));
                }
            }
            println!(
                "| 長い編集 (入力、貼り付け、undo を繰り返す) | コミットの推移 {:?} MB | {} |",
                samples,
                mem()
            );
        }
        "folder-git" => {
            let t = Instant::now();
            let mut r = Run::trusting(Settings::default(), &[repo_root()]);
            assert!(open_repo(&mut r), "30 秒で出そろわない");
            let ready = t.elapsed();
            r.frame();
            println!(
                "| フォルダを開く (ツリーと Git。このリポジトリ) | 状態が出そろうまで {} | {} |",
                ms(ready),
                mem()
            );
        }
        "syntax-1mb" => {
            let p = dir.join("1mb.rs");
            if !p.exists() {
                let mut f = std::io::BufWriter::new(std::fs::File::create(&p).expect("作れる"));
                let mut i = 0usize;
                let mut written = 0;
                while written < MB {
                    let l = format!("fn f{i}() {{ let s = \"日本語 {i}\"; }}\n");
                    f.write_all(l.as_bytes()).expect("書ける");
                    written += l.len();
                    i += 1;
                }
                f.flush().expect("書ける");
            }
            let t = Instant::now();
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            let limit = Instant::now() + Duration::from_secs(30);
            loop {
                let _ = r.app.handle(Vec::new());
                let colored = r
                    .view()
                    .lines
                    .iter()
                    .any(|l| l.segments.iter().any(|s| !s.decorations.is_empty()));
                if colored || Instant::now() > limit {
                    break;
                }
                let _ = r.rx.recv_timeout(Duration::from_millis(20));
            }
            let first = t.elapsed();
            r.frame();
            println!(
                "| 1MB の Rust を開く (色付け) | 最初の色まで {} | {} |",
                ms(first),
                mem()
            );
        }
        "lite-10mb-rs" | "lite-10mb-json" | "lite-10mb-rs-off" | "lite-10mb-json-off" => {
            // 簡易の色付け (v0.4.2、04 §9.5、ADR-0058)。色付けを裏のスレッドでなくその場で
            // 走らせ、入力のたびの時間に色を求める時間を含める。`-off` は色付けをしない比べ用
            let json = name.contains("json");
            let p = dir.join(if json {
                "lite-10mb.json"
            } else {
                "lite-10mb.rs"
            });
            generate_code(&p, 10 * MB - 512 * 1024, json);
            let settings = Settings {
                syntax_enabled: !name.ends_with("-off"),
                ..Settings::default()
            };
            let t = Instant::now();
            let mut r = Run::with(settings);
            r.app.disable_job_threads();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            let _ = r.view();
            let first = t.elapsed();
            let colored = r
                .view()
                .lines
                .iter()
                .any(|l| l.segments.iter().any(|s| !s.decorations.is_empty()));
            let size = std::fs::metadata(&p).map_or(0, |m| m.len() as usize);
            let (jump, worst) = edit_middle(&mut r, size);
            r.frame();
            println!(
                "| 10MB の {} を開く (簡易の色付け{}) | 最初の色まで {}、中ほどへ移る {}、中ほどの入力のたび 最大 {} | {} |",
                if json { "JSON" } else { "Rust" },
                if !name.ends_with("-off") {
                    if colored { "" } else { "、色なし!" }
                } else {
                    "なし"
                },
                ms(first),
                ms(jump),
                ms(worst),
                mem()
            );
        }
        "project-search" => {
            let mut r = Run::trusting(Settings::default(), &[repo_root()]);
            assert!(open_repo(&mut r), "30 秒で出そろわない");
            let t = Instant::now();
            let _ = r.app.handle(vec![command(
                "search.in_project",
                evo_app::ui::Value::object([("query", evo_app::ui::Value::from("fn"))]),
            )]);
            r.until_idle();
            let done = t.elapsed();
            r.frame();
            println!(
                "| プロジェクト全体の検索 (このリポジトリで fn) | 終わるまで {} | {} |",
                ms(done),
                mem()
            );
        }
        "frame-1mb" => {
            let p = dir.join("1mb.txt");
            generate(&p, MB, true);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            let (idle, typing) = frame_and_typing(&mut r, 50);
            println!(
                "| 1MB の画面 | 変化のない1画面 {} / 1文字から画面まで {} | {} |",
                ms(idle),
                ms(typing),
                mem()
            );
        }
        "multicursor-10k" => {
            let p = dir.join("1mb.txt");
            generate(&p, MB, true);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            // 先頭の「日本語」を選び、一致をすべて選ぶ (上限の1万個になる。04 §2.2)
            let shift = Modifiers {
                shift: true,
                ..Modifiers::NONE
            };
            let mut evs = vec![command("cursor.doc_start", evo_app::ui::Value::Null)];
            for _ in 0..3 {
                evs.push(Event::Key(KeyEvent::new(KeyCode::Right, shift)));
            }
            let _ = r.app.handle(evs);
            let t = Instant::now();
            let _ = r.app.handle(vec![command(
                "selection.select_all_matches",
                evo_app::ui::Value::Null,
            )]);
            let _ = r.view();
            let select = t.elapsed();
            let n = r.view().cursors.len();
            let (idle, typing) = frame_and_typing(&mut r, 10);
            println!(
                "| カーソル {n} 個 (1MB) | 全部選ぶ {} / 変化のない1画面 {} / 1文字から画面まで {} | {} |",
                ms(select),
                ms(idle),
                ms(typing),
                mem()
            );
        }
        "lsp-diags" => lsp_diags(&dir),
        "lsp-complete" => lsp_complete(&dir),
        "search-100mb" => {
            let p = dir.join("needle100.txt");
            generate_needles(&p, 100 * MB);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            let t = Instant::now();
            let _ = r
                .app
                .handle(vec![command_with("search.find", "query", "needle")]);
            r.until_idle();
            let count = t.elapsed();
            let _ = r
                .app
                .handle(vec![command("cursor.doc_end", evo_app::ui::Value::Null)]);
            let t = Instant::now();
            let _ = r
                .app
                .handle(vec![command("search.previous", evo_app::ui::Value::Null)]);
            println!(
                "| 100MB の検索 (一致 100,000 件) | 数え終わるまで {} / 終わりから前の一致へ {} | {} |",
                ms(count),
                ms(t.elapsed()),
                mem()
            );
        }
        "swap-100mb" => {
            let p = dir.join("100mb.txt");
            generate(&p, 100 * MB, true);
            // 大きい文書のスワップは間を空けて書く (既定は 30 秒)。待たずに書かせる
            let mut r = Run::with(Settings {
                swap_delay_ms: 10,
                swap_large_interval_s: 0,
                ..Settings::default()
            });
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            let before = mem();
            let _ = r.app.handle(vec![key('x')]);
            std::thread::sleep(Duration::from_millis(50));
            let _ = r.app.handle(Vec::new());
            let t = Instant::now();
            r.app.swap_handle().wait_idle(Duration::from_secs(60));
            println!(
                "| 100MB のスワップ | 書き終わるまで {} | 書く前 {before} / 後 {} |",
                ms(t.elapsed()),
                mem()
            );
        }
        "finder-50k" => {
            let root = dir.join("many50k");
            for d in 0..200 {
                let q = root.join(format!("module-{d:03}")).join("src");
                if q.exists() {
                    continue;
                }
                std::fs::create_dir_all(&q).expect("作れる");
                for i in 0..250 {
                    std::fs::write(q.join(format!("some_component_file_{i:03}.rs")), b"")
                        .expect("書ける");
                }
            }
            let mut r = Run::new();
            let _ = r.app.handle(vec![command_with(
                "file.open_folder",
                "path",
                &root.to_string_lossy(),
            )]);
            r.until_idle();
            let before = mem();
            let t = Instant::now();
            let _ = r
                .app
                .handle(vec![command("file.find", evo_app::ui::Value::Null)]);
            r.until_idle();
            r.frame();
            let list = t.elapsed();
            let t = Instant::now();
            for _ in 0..5 {
                r.frame();
            }
            let idle = t.elapsed() / 5;
            let mut worst = Duration::ZERO;
            for c in ['c', 'o', 'm'] {
                let t = Instant::now();
                let _ = r.app.handle(vec![key(c)]);
                r.frame();
                worst = worst.max(t.elapsed());
            }
            println!(
                "| ファイル名で開く (5万件) | 集め終わるまで {} / 変化のない1画面 {} / 1文字から画面まで {} | 開く前 {before} / 後 {} |",
                ms(list),
                ms(idle),
                ms(worst),
                mem()
            );
        }
        "tabs-200" => {
            let root = dir.join("tabs");
            let mut r = Run::new();
            for i in 0..200 {
                // 同じ名前のファイルが 20 のフォルダにある
                let d = root.join(format!("d{:02}", i % 20));
                std::fs::create_dir_all(&d).expect("作れる");
                let p = d.join(format!("file{:02}.txt", i / 20));
                std::fs::write(&p, "abc\n").expect("書ける");
                let _ = r.app.handle(vec![open(&p)]);
                r.until_loaded();
            }
            r.until_idle();
            let (idle, typing) = frame_and_typing(&mut r, 20);
            println!(
                "| タブ 200 個 | 変化のない1画面 {} / 1文字から画面まで {} | {} |",
                ms(idle),
                ms(typing),
                mem()
            );
        }
        "diff-50mb" => {
            let (a, b) = (dir.join("diff-a.txt"), dir.join("diff-b.txt"));
            for (path, odd) in [(&a, false), (&b, true)] {
                let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("作れる"));
                for i in 0..50 * MB / 80 {
                    let mark = if odd && i % 1000 == 500 { "*" } else { "" };
                    writeln!(
                        f,
                        "{i:08}{mark} 日本語のテキストと ASCII text が混ざった行です。0123456789"
                    )
                    .expect("書ける");
                }
            }
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&b)]);
            r.until_loaded();
            r.until_idle();
            let before = mem();
            let t = Instant::now();
            let _ = r.app.handle(vec![command_with(
                "diff.with_file",
                "path",
                &a.to_string_lossy(),
            )]);
            r.until_idle();
            r.frame();
            println!(
                "| 50MB の差分 (1,000 行に1行が違う) | 出るまで {} | 開く前 {before} / 後 {} |",
                ms(t.elapsed()),
                mem()
            );
        }
        "reload-100mb" => {
            let p = dir.join("reload100.txt");
            let _ = std::fs::remove_file(&p);
            generate(&p, 100 * MB, true);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            let before = mem();
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&p)
                .expect("開ける");
            f.write_all("足した行\n".as_bytes()).expect("書ける");
            drop(f);
            let t = Instant::now();
            let _ = r
                .app
                .handle(vec![command("file.reload", evo_app::ui::Value::Null)]);
            r.until_idle();
            r.frame();
            println!(
                "| 100MB の読み直し (1行だけ増えた) | 終わるまで {} | 読み直す前 {before} / 後 {} |",
                ms(t.elapsed()),
                mem()
            );
        }
        "upper-100mb" => {
            let p = dir.join("100mb.txt");
            generate(&p, 100 * MB, true);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            let t = Instant::now();
            for id in ["edit.select_all", "edit.to_uppercase"] {
                let _ = r.app.handle(vec![command(id, evo_app::ui::Value::Null)]);
            }
            r.until_idle();
            r.frame();
            println!(
                "| 100MB をすべて大文字に | 終わるまで {} | {} |",
                ms(t.elapsed()),
                mem()
            );
        }
        "markdown-8mb" => {
            let p = dir.join("notes.md");
            let mut f = std::io::BufWriter::new(std::fs::File::create(&p).expect("作れる"));
            for i in 0..8 * MB / 110 {
                writeln!(
                    f,
                    "## 見出し {i}\n\n本文の行です。ASCII text 0123456789 abcdefghij と日本語。\n"
                )
                .expect("書ける");
            }
            drop(f);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            r.frame();
            let t = Instant::now();
            for _ in 0..5 {
                r.frame();
            }
            let idle = t.elapsed() / 5;
            let mut run = |ids: &[&str]| {
                let t = Instant::now();
                for id in ids {
                    let _ = r.app.handle(vec![command(id, evo_app::ui::Value::Null)]);
                }
                r.frame();
                t.elapsed()
            };
            let all = run(&["view.fold_all"]);
            let down = run(&["cursor.down"]);
            let (_, typing) = frame_and_typing(&mut r, 5);
            println!(
                "| 8MB の Markdown (見出しの行) | 変化のない1画面 {} / すべて折りたたむ {} / その後の1行下へ {} / その後の1文字から画面まで {} | {} |",
                ms(idle),
                ms(all),
                ms(down),
                ms(typing),
                mem()
            );
        }
        "find-miss-100mb" => {
            let p = dir.join("100mb.txt");
            generate(&p, 100 * MB, true);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            let _ = r
                .app
                .handle(vec![command("search.find", evo_app::ui::Value::Null)]);
            let mut worst = Duration::ZERO;
            for c in ['z', 'z', 'q', 'x'] {
                let t = Instant::now();
                let _ = r.app.handle(vec![key(c)]);
                r.frame();
                worst = worst.max(t.elapsed());
            }
            println!(
                "| 100MB で見つからない語を打つ | 1文字から画面まで (最悪) {} | {} |",
                ms(worst),
                mem()
            );
        }
        // 大きな画面と大きな選択 (v0.6.31、ADR-0114)
        "big-screen" | "big-screen-wrap" => {
            let wrap = name.ends_with("-wrap");
            let p = dir.join(if wrap { "wrap-1mb.txt" } else { "big-1mb.rs" });
            if wrap {
                // 1行が 3,000 文字ほど
                let line = "日本語のテキストと ASCII text が混ざった行です。0123456789 ".repeat(60);
                let text = format!("{line}\n").repeat(MB / line.len());
                std::fs::write(&p, text).expect("書ける");
            } else {
                generate_code(&p, MB, false);
            }
            let settings = Settings {
                wrap,
                ..Settings::default()
            };
            let mut r = Run::big_screen(settings, &p);
            let (idle, typing) = frame_and_typing(&mut r, 50);
            let scroll = scrolling(&mut r, 50);
            println!(
                "| 240桁×90行の画面 ({}) | 変化のない1画面 {} / 1行のスクロールから画面まで {} / 1文字から画面まで {} | {} |",
                if wrap {
                    "長い行の折り返し"
                } else {
                    "1MB の Rust"
                },
                ms(idle),
                ms(scroll),
                ms(typing),
                mem()
            );
        }
        "big-screen-menus" => {
            let p = dir.join("big-1mb.rs");
            generate_code(&p, MB, false);
            let mut r = Run::big_screen(Settings::default(), &p);
            let mut times = Vec::new();
            for (id, close) in [
                ("menu.open", "menu.close"),
                ("palette.open", "palette.cancel"),
                ("help.show", "help.close"),
            ] {
                r.run(id);
                r.frame();
                let t = Instant::now();
                for _ in 0..20 {
                    r.frame();
                }
                times.push(ms(t.elapsed() / 20));
                r.run(close);
            }
            println!(
                "| 240桁×90行の画面で開いたまま | メニュー {} / パレット {} / ヘルプ {} | {} |",
                times[0],
                times[1],
                times[2],
                mem()
            );
        }
        "lines-8mb" => {
            let p = dir.join("lines-8mb.txt");
            generate(&p, 8 * MB, true);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            let times: Vec<String> = [
                "edit.indent",
                "edit.outdent",
                "edit.sort_lines_ascending",
                "edit.to_uppercase",
                "edit.remove_duplicate_lines",
            ]
            .iter()
            .map(|id| {
                r.run("edit.select_all");
                let t = Instant::now();
                r.run(id);
                let took = t.elapsed();
                r.until_idle();
                ms(took)
            })
            .collect();
            println!(
                "| 8MB を全選択して行の操作 | 字下げ {} / 字下げを戻す {} / 並べ替え {} / 大文字に {} / 重複行の削除 {} | {} |",
                times[0],
                times[1],
                times[2],
                times[3],
                times[4],
                mem()
            );
        }
        "paste-50mb" => {
            let p = dir.join("50mb.txt");
            generate(&p, 50 * MB, true);
            let text = std::fs::read_to_string(&p).expect("読める");
            let mut r = Run::new();
            let _ = r.view();
            let before = mem();
            let t = Instant::now();
            let _ = r.app.handle(vec![Event::Paste {
                text,
                source: evo_app::ui::PasteSource::Clipboard,
            }]);
            r.frame();
            println!(
                "| 50MB の貼り付け | 画面まで {} | 貼る前 {before} / 後 {} |",
                ms(t.elapsed()),
                mem()
            );
        }
        "copy-100mb" => {
            let p = dir.join("100mb.txt");
            generate(&p, 100 * MB, true);
            let mut r = Run::new();
            let _ = r.app.handle(vec![open(&p)]);
            r.until_loaded();
            r.until_idle();
            r.run("edit.select_all");
            let before = mem();
            let t = Instant::now();
            r.run("edit.copy");
            println!(
                "| 100MB の全選択のコピー | 終わるまで {} | 前 {before} / 後 {} |",
                ms(t.elapsed()),
                mem()
            );
        }
        "close-2mb" => {
            // 色付けの木 (04 §9.4) を作らせてから閉じる
            let p = dir.join("close-2mb.rs");
            generate_code(&p, 1900 * 1024, false);
            let mut r = Run::big_screen(Settings::default(), &p);
            std::thread::sleep(Duration::from_millis(1500));
            r.until_idle();
            r.frame();
            let before = mem();
            r.run("tab.close");
            r.until_idle();
            std::thread::sleep(Duration::from_millis(500));
            println!(
                "| 1.9MB の Rust を開いて閉じる | - | 閉じる前 {before} / 後 {} |",
                mem()
            );
        }
        other => panic!("知らない場面: {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == "--scenario") {
        scenario(&args[pos + 1]);
        return;
    }
    let mut list = vec![
        "empty",
        "1mb",
        "100mb",
        "100mb-1line",
        "100mb-1line-wrap",
        "long-edit",
        "folder-git",
        "syntax-1mb",
        "project-search",
        "frame-1mb",
        "multicursor-10k",
        "lsp-diags",
        "lsp-complete",
        "search-100mb",
        "swap-100mb",
        "finder-50k",
        "tabs-200",
        "diff-50mb",
        "reload-100mb",
        "upper-100mb",
        "markdown-8mb",
        "find-miss-100mb",
        "lite-10mb-rs",
        "lite-10mb-rs-off",
        "lite-10mb-json",
        "big-screen",
        "big-screen-wrap",
        "big-screen-menus",
        "lines-8mb",
        "paste-50mb",
        "copy-100mb",
        "close-2mb",
    ];
    if args.iter().any(|a| a == "--1gb") {
        list.push("1gb");
    }
    let exe = std::env::current_exe().expect("自分のパス");
    println!("| 場面 | 時間 | メモリ |");
    println!("|---|---|---|");
    for s in list {
        let out = std::process::Command::new(&exe)
            .args(["--scenario", s])
            .output()
            .expect("子プロセスを起こせる");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().find(|l| l.starts_with('|'));
        match line {
            Some(l) => println!("{l}"),
            None => println!(
                "| {s} | 失敗 | {} |",
                String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .last()
                    .unwrap_or("")
            ),
        }
    }
}

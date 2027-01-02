//! evoeditor の実行ファイル。組み立てだけを行う (02 §1.1)。起動の順序は 04 §8.2。

mod product;

use std::io::Write as _;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use evo_app::App;
use evo_app::about::{self, Build};
use evo_app::cli::{self, Launch};
use evo_app::startup::Startup;
use evo_app::ui::{Capabilities, Message, Notice};
use evo_platform::{FileSystem, OsClipboard, OsFs};
use evo_tui::{Tui, TuiOptions};

use product::PRODUCT;

/// 実行ファイルを作ったときの情報 (build.rs が集める)。
const BUILD: Build = Build {
    commit: env!("EVO_COMMIT"),
    modified: !env!("EVO_DIRTY").is_empty(),
    profile: env!("EVO_PROFILE"),
    target: env!("EVO_TARGET"),
    rustc: env!("EVO_RUSTC"),
    license: env!("CARGO_PKG_LICENSE"),
    repository: Some(env!("CARGO_PKG_REPOSITORY")),
};

fn main() -> ExitCode {
    // 1. 引数。画面を出さない呼び出しは、ここで終わる
    let launch = match cli::launch(&PRODUCT, &[], std::env::args_os().skip(1)) {
        Ok(l) => l,
        Err(code) => return code,
    };
    match run(launch) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}: {e}", PRODUCT.name);
            ExitCode::FAILURE
        }
    }
}

/// 端末で使える色の数 (05 §8)。`COLORTERM` と Windows Terminal で 24ビット色を使う。
fn color_depth() -> evo_app::ui::ColorDepth {
    use evo_app::ui::ColorDepth;
    let var = |k: &str| std::env::var(k).unwrap_or_default().to_ascii_lowercase();
    let ct = var("COLORTERM");
    if ct == "truecolor" || ct == "24bit" || std::env::var_os("WT_SESSION").is_some() {
        ColorDepth::TrueColor
    } else if var("TERM").contains("256color") {
        ColorDepth::Ansi256
    } else {
        ColorDepth::Ansi16
    }
}

fn run(launch: Launch) -> std::io::Result<()> {
    let Launch { dirs, open, log } = launch;
    let fs: Arc<dyn FileSystem> = Arc::new(OsFs::new());
    // 4. 設定の場所と設定。引数の最初のフォルダの設定も重ねる
    let has_stdin = open.stdin.is_some();
    let mut startup = Startup::load(PRODUCT, fs, dirs.clone(), open);

    // 5. ログ (--log のときだけ)
    if log {
        startup.start_log();
    }

    // 表示の言語、テーマ (05 §5.3)、文字の幅
    let colors = color_depth();
    let look = startup.look(colors);
    // Capabilities は #[non_exhaustive] なので、外のクレートからは作った後に変える
    #[allow(clippy::field_reassign_with_default)]
    let capabilities = {
        let mut c = Capabilities::default();
        c.colors = colors;
        c
    };
    let (mut app, first) = startup.into_app(capabilities, Box::new(Instant::now));
    app.set_help_footer(vec![
        Message::new("tui-help-config").arg("path", dirs.config.display().to_string()),
    ]);
    let tr = evo_tui::Translator::new(look.lang);
    let screen = [about::terminal_row(&tr, colors)];
    app.set_about(about::text(&tr, &PRODUCT, &BUILD, &screen, &dirs));
    app.set_language(&tr);
    // フォルダを開いていないときに Ctrl+B で開くフォルダ (05 §2.7)
    if let Ok(d) = std::env::current_dir() {
        app.set_working_dir(d);
    }

    // 2. panic のフックと、コンソールを閉じる処理 (渡し済みのスワップを書き終えるのを待つ)
    let swap = app.swap_handle();
    let swap2 = swap.clone();
    let default_hook = std::panic::take_hook();
    let main_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        // ジョブと長く動くスレッドが落ちても、画面は続ける (ADR-0090、ADR-0092)。
        // 端末を閉じず、標準エラーにも書かない
        let t = std::thread::current();
        if t.id() != main_thread {
            log::error!("panic ({}): {info}", t.name().unwrap_or("?"));
            return;
        }
        swap2.wait_idle(evo_app::CLOSE_WAIT);
        let mut out = std::io::stdout();
        let _ = out.write_all(evo_platform::LEAVE_SEQ.as_bytes());
        let _ = out.flush();
        log::error!("panic: {info}");
        default_hook(info);
    }));
    let swap3 = swap.clone();
    evo_platform::set_close_handler(Box::new(move || {
        swap3.wait_idle(evo_app::CLOSE_WAIT);
    }));

    // 3. 端末
    let mut term = evo_platform::open_terminal()?;
    if !term.is_supported_terminal() {
        app.notify(Notice::warning(Message::new("tui-legacy-console")));
    }

    // 6 と 7. 復旧、前回のタブ、引数のファイル
    if has_stdin {
        app.set_stdin(Box::new(std::io::stdin()));
    }
    app.start(first);

    // 8. 画面
    let tui = Tui::new(TuiOptions {
        lang: look.lang,
        measure: look.measure,
        theme: look.theme.clone(),
        colors,
    });
    app.set_waker(tui.waker());
    // 設定を読み直したり、画面からテーマを選んだりしたら、次に描くときに替える (06 §6.5、05 §5.6)
    let slot = tui.appearance();
    app.follow_look(&look, move |l, _| {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(evo_tui::Appearance {
            theme: l.theme,
            colors: l.colors,
            measure: l.measure,
        });
    });
    let mut clipboard = OsClipboard::new();
    let result = tui.run(&mut app, term.as_mut(), &mut clipboard, App::next_deadline);
    swap.wait_idle(evo_app::CLOSE_WAIT);
    app.release_open_marks();
    term.restore();
    log::info!("終了");
    result
}

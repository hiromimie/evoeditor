//! evoeditor の実行ファイル。組み立てだけを行う (02 §1.1)。起動の順序は 04 §8.2。

mod about;
mod product;

use std::ffi::OsString;
use std::io::{IsTerminal as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use evo_app::startup::{OpenArgs, Startup};
use evo_app::ui::{Capabilities, Message, Notice};
use evo_app::{App, TextEncoding, UiLanguage};
use evo_platform::{Dirs, FileSystem, OsClipboard, OsFs};
use evo_tui::{CellMeasure, Lang, Tui, TuiOptions};

use product::PRODUCT;

/// コマンドラインの引数 (04 §8.1)。
#[derive(Debug, Default)]
struct Args {
    files: Vec<PathBuf>,
    /// 標準入力 (`-`) を開く位置。これより前に渡したファイルの数 (04 §8.9)
    stdin: Option<usize>,
    /// ファイルの末尾を追う (04 §5.7)
    follow: bool,
    encoding: Option<String>,
    version: bool,
    help: bool,
    log: bool,
    update: bool,
    /// 今効いているキーの割り当てを出す (ADR-0078)
    keys: bool,
    /// git から資格情報の仕組みとして呼ばれた (操作の名前。06 §6.10)
    git_credential: Option<String>,
    /// git から対話の rebase の予定のエディタとして呼ばれた (写す元。04 §10.7.6)
    git_sequence_editor: Option<PathBuf>,
}

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    use lexopt::prelude::*;
    let mut p = lexopt::Parser::from_args(args);
    let mut a = Args::default();
    while let Some(arg) = p.next().map_err(|e| e.to_string())? {
        match arg {
            Long("version") | Short('V') => a.version = true,
            Long("help") | Short('h') => a.help = true,
            Long("log") => a.log = true,
            Long("update") => a.update = true,
            Long("keys") => a.keys = true,
            Long("follow") => a.follow = true,
            Long("git-credential") => {
                let v = p.value().map_err(|e| e.to_string())?;
                a.git_credential = Some(v.to_string_lossy().into_owned());
            }
            Long("git-sequence-editor") => {
                let v = p.value().map_err(|e| e.to_string())?;
                a.git_sequence_editor = Some(PathBuf::from(v));
            }
            Long("encoding") => {
                let v = p.value().map_err(|e| e.to_string())?;
                a.encoding = Some(v.to_string_lossy().into_owned());
            }
            Value(v) if v == "-" => a.stdin = a.stdin.or(Some(a.files.len())),
            Value(v) => a.files.push(PathBuf::from(v)),
            other => return Err(other.unexpected().to_string()),
        }
    }
    Ok(a)
}

fn ui_lang(setting: &UiLanguage) -> Lang {
    match setting {
        UiLanguage::Ja => Lang::Ja,
        UiLanguage::En => Lang::En,
        _ => Lang::from_tag(evo_platform::system_language().as_deref()),
    }
}

fn usage(tr_ja: bool, config: &str) -> String {
    if tr_ja {
        format!(
            "evoeditor {ver}\n\n使い方: evoeditor [オプション] [ファイル[:行[:桁]] | -]...\n\n\
             -                    標準入力を開く (例: git log | evoeditor -)\n\n\
             オプション:\n  --encoding <名前>  判定をせず、この文字コードで開く (shift_jis、euc-jp、utf-16le など)\n  \
             --follow           ファイルの末尾を追う (ログなど)\n  \
             --log              PC ごとの場所にログを書く\n  --update           新しい版を確かめて更新する\n  --keys             今効いているキーの割り当てを出す\n  --version          版と設定の場所を出す\n  \
             --help             この説明を出す\n\n設定の場所: {config}\n",
            ver = env!("CARGO_PKG_VERSION")
        )
    } else {
        format!(
            "evoeditor {ver}\n\nUsage: evoeditor [options] [file[:line[:column]] | -]...\n\n\
             -                    Open standard input (for example: git log | evoeditor -)\n\n\
             Options:\n  --encoding <name>  Open with this encoding without detection (shift_jis, euc-jp, utf-16le, ...)\n  \
             --follow           Follow the end of the files (logs and so on)\n  \
             --log              Write a log to the per-PC folder\n  --update           Check for a new version and update\n  --keys             Print the key bindings in effect\n  --version          Print the version and the settings folder\n  \
             --help             Print this help\n\nSettings folder: {config}\n",
            ver = env!("CARGO_PKG_VERSION")
        )
    }
}

fn main() -> ExitCode {
    let lang = Lang::from_tag(evo_platform::system_language().as_deref());
    let ja = lang == Lang::Ja;
    let dirs = Dirs::detect(PRODUCT.name);
    let config_shown = dirs
        .as_ref()
        .map(|d| d.config.display().to_string())
        .unwrap_or_default();

    // 1. 引数
    let args = match parse_args(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            if ja {
                eprintln!(
                    "evoeditor: 引数が正しくありません: {e}\n`evoeditor --help` で使い方を見られます。"
                );
            } else {
                eprintln!("evoeditor: invalid argument: {e}\nRun `evoeditor --help` for usage.");
            }
            return ExitCode::from(2);
        }
    };
    if let Some(op) = &args.git_credential {
        return git_credential(op);
    }
    if let Some(src) = &args.git_sequence_editor {
        return git_sequence_editor(src, args.files.first());
    }
    if args.help {
        print!("{}", usage(ja, &config_shown));
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!("evoeditor {}", env!("CARGO_PKG_VERSION"));
        if ja {
            println!("設定の場所: {config_shown}");
        } else {
            println!("Settings folder: {config_shown}");
        }
        return ExitCode::SUCCESS;
    }
    if args.update {
        return update_cli(lang, dirs.as_ref());
    }
    if args.keys {
        let listing = match &dirs {
            Some(d) => evo_app::config::keymap_listing(&OsFs::new(), &d.config),
            None => evo_app::config::keymap_listing(&OsFs::new(), std::path::Path::new("")),
        };
        print!("{listing}");
        return ExitCode::SUCCESS;
    }
    if let Some(name) = &args.encoding
        && TextEncoding::from_label(name).is_none()
    {
        if ja {
            eprintln!("evoeditor: 知らない文字コードです: {name}");
        } else {
            eprintln!("evoeditor: unknown encoding: {name}");
        }
        return ExitCode::from(2);
    }
    if args.stdin.is_some() && std::io::stdin().is_terminal() {
        if ja {
            eprintln!(
                "evoeditor: `-` は標準入力を開きますが、何もつながっていません。\n例: git log | evoeditor -"
            );
        } else {
            eprintln!(
                "evoeditor: `-` opens standard input, but nothing is connected to it.\nFor example: git log | evoeditor -"
            );
        }
        return ExitCode::from(2);
    }
    let Some(dirs) = dirs else {
        eprintln!("evoeditor: cannot find the executable folder");
        return ExitCode::FAILURE;
    };
    match run(args, dirs) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("evoeditor: {e}");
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

/// `evoeditor --git-credential <操作>` (06 §6.10)。git が資格情報を尋ねたときに答える。
fn git_credential(op: &str) -> ExitCode {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let token = std::env::var(PRODUCT.github_token_env).ok();
    let store = evo_platform::os_secret_store();
    match evo_app::github::credential_helper(
        &PRODUCT,
        op,
        &mut stdin.lock(),
        &mut stdout.lock(),
        token,
        store.as_ref(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// `evoeditor --git-sequence-editor <元> <予定のファイル>` (04 §10.7.6)。evoeditor で直した
/// 対話の rebase の予定を、git の予定のファイルに写すだけ (画面は出さない)。
fn git_sequence_editor(src: &std::path::Path, dest: Option<&PathBuf>) -> ExitCode {
    let Some(dest) = dest else {
        return ExitCode::FAILURE;
    };
    match std::fs::read(src).and_then(|b| std::fs::write(dest, b)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// `evoeditor --update` (06 §6.9)。画面を開かずに確かめ、y/N で尋ねて更新する。
fn update_cli(lang: Lang, dirs: Option<&Dirs>) -> ExitCode {
    use evo_app::update::UpdateService;
    let tr = evo_tui::Translator::new(lang);
    let state = dirs.map_or_else(
        || std::env::temp_dir().join("evoeditor-update-checked"),
        |d| d.local.join("update-checked"),
    );
    let svc = UpdateService::new(PRODUCT, std::env::current_exe().ok(), state);
    println!("{}", tr.tr(&Message::new("status-update-checking")));
    let found = match svc.run_check(false, std::time::SystemTime::now()) {
        Ok(Some(f)) => f,
        Ok(None) => {
            println!(
                "{}",
                tr.tr(&Message::new("notice-update-latest")
                    .arg("version", format!("v{}", env!("CARGO_PKG_VERSION"))))
            );
            return ExitCode::SUCCESS;
        }
        Err(m) => {
            eprintln!("{}", tr.tr(&m));
            return ExitCode::FAILURE;
        }
    };
    let tag = evo_app::sanitize(&found.tag);
    for line in found.notes.lines().take(10) {
        println!("  {}", evo_app::sanitize(line.trim_end()));
    }
    // deb か rpm で入れたときは、入れ直し方を示すだけにする (ADR-0091)
    if let Some(command) = &found.package_command {
        println!(
            "{}",
            tr.tr(&Message::new("confirm-update-package")
                .arg("current", format!("v{}", env!("CARGO_PKG_VERSION")))
                .arg("version", tag))
        );
        println!("  {command}");
        println!("{}", evo_app::sanitize(&found.page));
        return ExitCode::SUCCESS;
    }
    print!(
        "{} [y/N] ",
        tr.tr(&Message::new("confirm-update")
            .arg("current", format!("v{}", env!("CARGO_PKG_VERSION")))
            .arg("version", tag))
    );
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err()
        || !matches!(answer.trim(), "y" | "Y" | "yes" | "Yes")
    {
        return ExitCode::SUCCESS;
    }
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut last = 0u64;
    let mut progress = |done: u64, total: Option<u64>| {
        // 1MB ごとに出す
        if done / 1_048_576 != last / 1_048_576 || total == Some(done) {
            last = done;
            let p = match total {
                Some(t) => format!(
                    "{:.1} / {:.1} MB",
                    done as f64 / 1_048_576.0,
                    t as f64 / 1_048_576.0
                ),
                None => format!("{:.1} MB", done as f64 / 1_048_576.0),
            };
            print!(
                "\r{}",
                tr.tr(&Message::new("status-update-downloading").arg("progress", p))
            );
            let _ = std::io::stdout().flush();
        }
    };
    match svc.run_install(&found.tag, &mut progress, &cancel) {
        Ok(tag) => {
            println!();
            println!(
                "{}",
                tr.tr(&Message::new("notice-update-done").arg("version", evo_app::sanitize(&tag)))
            );
            ExitCode::SUCCESS
        }
        Err(m) => {
            println!();
            eprintln!("{}", tr.tr(&m));
            ExitCode::FAILURE
        }
    }
}

/// 読んだテーマを組み立てる。16色しか使えない端末では、地の色の違いが黒にまとまるので、
/// 24ビット色の組み込みの代わりに terminal を下に置く (ADR-0059、ADR-0088)。
fn build_theme(
    chain: &evo_app::config::ThemeChain,
    colors: evo_app::ui::ColorDepth,
) -> (evo_tui::theme::Theme, Vec<Message>) {
    let base = if colors == evo_app::ui::ColorDepth::Ansi16 {
        evo_tui::theme::TERMINAL_THEME
    } else {
        chain.base.as_str()
    };
    evo_tui::theme::Theme::build(base, &chain.chain)
}

fn run(args: Args, dirs: Dirs) -> std::io::Result<()> {
    let fs: Arc<dyn FileSystem> = Arc::new(OsFs::new());
    // 前の更新の残り (`.old`、`.new`) を消す (06 §6.9)
    if let Ok(exe) = std::env::current_exe() {
        evo_app::update::cleanup(&exe);
    }

    // 4. 設定の場所と設定。引数の最初のフォルダの設定も重ねる
    let has_stdin = args.stdin.is_some();
    let mut startup = Startup::load(
        PRODUCT,
        fs.clone(),
        dirs.clone(),
        OpenArgs {
            files: args.files,
            stdin: args.stdin,
            follow: args.follow,
            encoding: args.encoding,
        },
    );

    // 5. ログ (--log のときだけ)
    if args.log
        && let Err(e) = evo_app::logger::init(&dirs.logs())
    {
        startup.warnings.push(
            Message::new("notice-open-failed")
                .arg("path", dirs.logs().display().to_string())
                .arg("reason", e.to_string()),
        );
    }
    log::info!("evoeditor {} を起動", env!("CARGO_PKG_VERSION"));

    let lang = ui_lang(&startup.settings.ui_language);
    // コアが自分で作る文言 (状態表示の「(簡易)」。04 §9.5) のために、OS の言語に決めたものを渡す
    startup.settings.ui_language = match lang {
        Lang::Ja => UiLanguage::Ja,
        _ => UiLanguage::En,
    };
    let measure = CellMeasure {
        ambiguous_wide: startup.settings.ambiguous_width == evo_app::AmbiguousWidth::Wide,
    };
    // テーマ (05 §5.3)。読めなければ警告して組み込みの default を使う
    let colors = color_depth();
    let (chain, w) =
        evo_app::config::theme_chain(fs.as_ref(), &dirs.config, &startup.settings.theme);
    startup.warnings.extend(w);
    let (theme, w) = build_theme(&chain, colors);
    startup.warnings.extend(w);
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
    let tr = evo_tui::Translator::new(lang);
    app.set_about(about::text(&tr, &dirs, colors));
    // パレットの絞り込みは、今の表示の言語の名前で行う
    let labels = app
        .label_ids()
        .into_iter()
        .map(|id| {
            let t = tr.id(&id);
            (id, t)
        })
        .collect();
    app.set_labels(labels);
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
        lang,
        measure,
        theme: Arc::new(theme),
        colors,
    });
    app.set_waker(tui.waker());
    // 設定を読み直したら、テーマと文字の幅を替える (06 §6.5)
    let slot = tui.appearance();
    let (fs2, config) = (fs.clone(), dirs.config.clone());
    // 画面からテーマを選んだとき (選んでいる途中の試し見も。05 §5.6)
    let (slot3, fs3, config3) = (slot.clone(), fs.clone(), dirs.config.clone());
    let now = Arc::new(std::sync::Mutex::new(measure));
    let now2 = now.clone();
    app.set_theme_hook(Box::new(move |name| {
        let (chain, mut w) = evo_app::config::theme_chain(fs3.as_ref(), &config3, name);
        let (theme, w2) = build_theme(&chain, colors);
        w.extend(w2);
        *slot3.lock().unwrap_or_else(|e| e.into_inner()) = Some(evo_tui::Appearance {
            theme: Arc::new(theme),
            colors,
            measure: *now2.lock().unwrap_or_else(|e| e.into_inner()),
        });
        w
    }));
    app.set_settings_hook(Box::new(move |s| {
        s.ui_language = match ui_lang(&s.ui_language) {
            Lang::Ja => UiLanguage::Ja,
            _ => UiLanguage::En,
        };
        let measure = CellMeasure {
            ambiguous_wide: s.ambiguous_width == evo_app::AmbiguousWidth::Wide,
        };
        *now.lock().unwrap_or_else(|e| e.into_inner()) = measure;
        let (chain, mut w) = evo_app::config::theme_chain(fs2.as_ref(), &config, &s.theme);
        let (theme, w2) = build_theme(&chain, colors);
        w.extend(w2);
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(evo_tui::Appearance {
            theme: Arc::new(theme),
            colors,
            measure,
        });
        w
    }));
    let mut clipboard = OsClipboard::new();
    let result = tui.run(&mut app, term.as_mut(), &mut clipboard, App::next_deadline);
    swap.wait_idle(evo_app::CLOSE_WAIT);
    app.release_open_marks();
    term.restore();
    log::info!("終了");
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(v: &[&str]) -> Result<Args, String> {
        parse_args(v.iter().map(OsString::from))
    }

    /// 選ぶ枠に並ぶ組み込みのテーマは、色のある組み込みのテーマと同じ (05 §5.3)。
    #[test]
    fn theme_names_match() {
        assert!(evo_tui::theme::Theme::builtin_names().eq(evo_app::BUILTIN_THEMES.iter().copied()));
        let tr = evo_tui::Translator::new(Lang::Ja);
        for n in evo_app::BUILTIN_THEMES {
            let id = format!("theme-about-{n}");
            assert_ne!(tr.id(&id), id);
        }
    }

    #[test]
    fn args() {
        let a = parse(&["--encoding", "shift_jis", "a.txt", "--log"]).unwrap();
        assert_eq!(a.encoding.as_deref(), Some("shift_jis"));
        assert_eq!(a.files, vec![PathBuf::from("a.txt")]);
        assert!(a.log);
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&["--encoding"]).is_err());
        assert!(parse(&["--version"]).unwrap().version);
        assert!(parse(&["--keys"]).unwrap().keys);
        assert!(parse(&["--follow", "a.log"]).unwrap().follow);
        // 標準入力は最初の1つだけ。渡した順を保つ
        let a = parse(&["a", "-", "b", "-"]).unwrap();
        assert_eq!((a.stdin, a.files.len()), (Some(1), 2));
        let a = parse(&["./-"]).unwrap();
        assert_eq!((a.stdin, a.files.len()), (None, 1));
        assert_eq!(
            parse(&["--git-credential", "get"])
                .unwrap()
                .git_credential
                .as_deref(),
            Some("get")
        );
        let a = parse(&["--git-sequence-editor", "a", "b"]).unwrap();
        assert_eq!(a.git_sequence_editor, Some(PathBuf::from("a")));
        assert_eq!(a.files, vec![PathBuf::from("b")]);
    }
}

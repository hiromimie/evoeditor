//! 起動の引数と、画面を出さずに終わる呼び出し (04 §8.1、ADR-0116)。
//!
//! 実行ファイルは [`launch`] を呼び、画面を出すときだけ [`Launch`] を受け取る。どの製品でも同じ
//! 引数を受ける。文に出る名前と版は [`Product`] から入れる。

use std::ffi::OsString;
use std::io::{BufRead, IsTerminal as _, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use evo_i18n::{Lang, Translator};
use evo_platform::{Dirs, OsFs};
use evo_ui::Message;

use crate::startup::OpenArgs;
use crate::{FrontCommand, Product, TextEncoding, config, sanitize};

/// 画面を出すときに、実行ファイルが受け取るもの。
#[derive(Debug, Clone)]
pub struct Launch {
    /// 設定と PC ごとの場所
    pub dirs: Dirs,
    /// 開くもの
    pub open: OpenArgs,
    /// ログを書くか (`--log`)
    pub log: bool,
}

/// 引数が正しくないときの終了コード。
const BAD_USAGE: u8 = 2;
/// ほかの失敗の終了コード。
const FAILED: u8 = 1;

/// 引数を読み、画面を出さない呼び出しならここで済ませて、終了コードを `Err` で返す。
/// `args` には実行ファイルの名前を除いたものを、`commands` には画面の側の操作を渡す (`--keys` に並べる)。
pub fn launch(
    product: &Product,
    commands: &[FrontCommand],
    args: impl IntoIterator<Item = OsString>,
) -> Result<Launch, ExitCode> {
    let lang = Lang::from_tag(evo_platform::system_language().as_deref());
    let mut cli = Cli {
        product,
        commands,
        lang,
        dirs: Dirs::detect(product.name),
        stdin_is_terminal: std::io::stdin().is_terminal(),
        input: &mut std::io::stdin().lock(),
        out: &mut std::io::stdout().lock(),
        err: &mut std::io::stderr().lock(),
    };
    let l = cli.run(args)?;
    // 前の更新の残り (`.old`、`.new`) を消す (06 §6.9)
    if let Ok(exe) = std::env::current_exe() {
        crate::update::cleanup(&exe);
    }
    Ok(l)
}

/// コマンドラインの引数。
#[derive(Debug, Default)]
struct Args {
    open: OpenArgs,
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

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Args, lexopt::Error> {
    use lexopt::prelude::*;
    let mut p = lexopt::Parser::from_args(args);
    let mut a = Args::default();
    while let Some(arg) = p.next()? {
        match arg {
            Long("version") | Short('V') => a.version = true,
            Long("help") | Short('h') => a.help = true,
            Long("log") => a.log = true,
            Long("update") => a.update = true,
            Long("keys") => a.keys = true,
            Long("follow") => a.open.follow = true,
            Long("git-credential") => {
                a.git_credential = Some(p.value()?.to_string_lossy().into_owned());
            }
            Long("git-sequence-editor") => a.git_sequence_editor = Some(p.value()?.into()),
            Long("encoding") => {
                a.open.encoding = Some(p.value()?.to_string_lossy().into_owned());
            }
            Value(v) if v == "-" => a.open.stdin = a.open.stdin.or(Some(a.open.files.len())),
            Value(v) => a.open.files.push(v.into()),
            other => return Err(other.unexpected()),
        }
    }
    Ok(a)
}

fn usage(product: &Product, lang: Lang, config: &str) -> String {
    let (name, ver) = (product.name, product.version);
    match lang {
        Lang::Ja => format!(
            "{name} {ver}\n\n使い方: {name} [オプション] [ファイル[:行[:桁]] | -]...\n\n\
             -                    標準入力を開く (例: git log | {name} -)\n\n\
             オプション:\n  --encoding <名前>  判定をせず、この文字コードで開く (shift_jis、euc-jp、utf-16le など)\n  \
             --follow           ファイルの末尾を追う (ログなど)\n  \
             --log              PC ごとの場所にログを書く\n  --update           新しい版を確かめて更新する\n  --keys             今効いているキーの割り当てを出す\n  --version          版と設定の場所を出す\n  \
             --help             この説明を出す\n\n設定の場所: {config}\n"
        ),
        Lang::En => format!(
            "{name} {ver}\n\nUsage: {name} [options] [file[:line[:column]] | -]...\n\n\
             -                    Open standard input (for example: git log | {name} -)\n\n\
             Options:\n  --encoding <name>  Open with this encoding without detection (shift_jis, euc-jp, utf-16le, ...)\n  \
             --follow           Follow the end of the files (logs and so on)\n  \
             --log              Write a log to the per-PC folder\n  --update           Check for a new version and update\n  --keys             Print the key bindings in effect\n  --version          Print the version and the settings folder\n  \
             --help             Print this help\n\nSettings folder: {config}\n"
        ),
    }
}

/// 引数を処理する所。出力の先を差し替えて試せるように、標準の入出力を外から渡す。
/// 出力の失敗 (相手が先に閉じた管など) は無視する。
struct Cli<'a> {
    product: &'a Product,
    commands: &'a [FrontCommand],
    lang: Lang,
    dirs: Option<Dirs>,
    stdin_is_terminal: bool,
    input: &'a mut dyn BufRead,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
}

impl Cli<'_> {
    fn say(&mut self, line: &str) {
        let _ = writeln!(self.out, "{line}");
    }

    /// 誤りを、製品の名前を付けて出す。
    fn complain(&mut self, ja: &str, en: &str) {
        let text = if self.lang == Lang::Ja { ja } else { en };
        let _ = writeln!(self.err, "{}: {text}", self.product.name);
    }

    fn run(&mut self, args: impl IntoIterator<Item = OsString>) -> Result<Launch, ExitCode> {
        self.dispatch(args).map_err(ExitCode::from)
    }

    fn dispatch(&mut self, args: impl IntoIterator<Item = OsString>) -> Result<Launch, u8> {
        let name = self.product.name;
        let args = match parse_args(args) {
            Ok(a) => a,
            Err(e) => {
                self.complain(
                    &format!("引数が正しくありません: {e}\n`{name} --help` で使い方を見られます。"),
                    &format!("invalid argument: {e}\nRun `{name} --help` for usage."),
                );
                return Err(BAD_USAGE);
            }
        };
        if let Some(op) = &args.git_credential {
            return Err(self.git_credential(op));
        }
        if let Some(src) = &args.git_sequence_editor {
            return Err(git_sequence_editor(src, args.open.files.first()));
        }
        let config = self
            .dirs
            .as_ref()
            .map_or_default(|d| d.config.display().to_string());
        if args.help {
            let text = usage(self.product, self.lang, &config);
            let _ = self.out.write_all(text.as_bytes());
            return Err(0);
        }
        if args.version {
            self.say(&format!("{name} {}", self.product.version));
            self.say(&match self.lang {
                Lang::Ja => format!("設定の場所: {config}"),
                Lang::En => format!("Settings folder: {config}"),
            });
            return Err(0);
        }
        if args.update {
            return Err(self.update());
        }
        if args.keys {
            let dir = self.dirs.as_ref().map_or(Path::new(""), |d| &d.config);
            let listing = config::keymap_listing(&OsFs::new(), dir, self.commands);
            let _ = self.out.write_all(listing.as_bytes());
            return Err(0);
        }
        if let Some(e) = &args.open.encoding
            && TextEncoding::from_label(e).is_none()
        {
            self.complain(
                &format!("知らない文字コードです: {e}"),
                &format!("unknown encoding: {e}"),
            );
            return Err(BAD_USAGE);
        }
        if args.open.stdin.is_some() && self.stdin_is_terminal {
            self.complain(
                &format!(
                    "`-` は標準入力を開きますが、何もつながっていません。\n例: git log | {name} -"
                ),
                &format!(
                    "`-` opens standard input, but nothing is connected to it.\nFor example: git log | {name} -"
                ),
            );
            return Err(BAD_USAGE);
        }
        let Some(dirs) = self.dirs.clone() else {
            let text = "cannot find the executable folder";
            self.complain(text, text);
            return Err(FAILED);
        };
        Ok(Launch {
            dirs,
            open: args.open,
            log: args.log,
        })
    }

    /// `--git-credential <操作>` (06 §6.10)。git が資格情報を尋ねたときに答える。
    fn git_credential(&mut self, op: &str) -> u8 {
        let token = std::env::var(self.product.github_token_env).ok();
        let store = evo_platform::os_secret_store();
        match crate::github::credential_helper(
            self.product,
            op,
            &mut self.input,
            &mut self.out,
            token,
            store.as_ref(),
        ) {
            Ok(()) => 0,
            Err(_) => FAILED,
        }
    }

    /// `--update` (06 §6.9)。画面を開かずに確かめ、y/N で尋ねて更新する。
    fn update(&mut self) -> u8 {
        let tr = Translator::new(self.lang);
        let product = *self.product;
        let current = format!("v{}", product.version);
        let state = self.dirs.as_ref().map_or_else(
            || std::env::temp_dir().join(format!("{}-update-checked", product.name)),
            |d| d.local.join("update-checked"),
        );
        let svc = crate::update::UpdateService::new(product, std::env::current_exe().ok(), state);
        self.say(&tr.id("status-update-checking"));
        let found = match svc.run_check(false, std::time::SystemTime::now()) {
            Ok(Some(f)) => f,
            Ok(None) => {
                self.say(&tr.tr(&Message::new("notice-update-latest").arg("version", current)));
                return 0;
            }
            Err(m) => {
                let _ = writeln!(self.err, "{}", tr.tr(&m));
                return FAILED;
            }
        };
        let tag = sanitize(&found.tag);
        for line in found.notes.lines().take(10) {
            self.say(&format!("  {}", sanitize(line.trim_end())));
        }
        let ask = |id: &str| {
            tr.tr(&Message::new(id)
                .arg("current", current.as_str())
                .arg("version", tag.as_str()))
        };
        // deb か rpm で入れたときは、入れ直し方を示すだけにする (ADR-0091)
        if let Some(command) = &found.package_command {
            self.say(&ask("confirm-update-package"));
            self.say(&format!("  {command}"));
            self.say(&sanitize(&found.page));
            return 0;
        }
        let _ = write!(self.out, "{} [y/N] ", ask("confirm-update"));
        let _ = self.out.flush();
        let mut answer = String::new();
        if self.input.read_line(&mut answer).is_err()
            || !matches!(answer.trim(), "y" | "Y" | "yes" | "Yes")
        {
            return 0;
        }
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut last = 0u64;
        let out = &mut *self.out;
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
                let m = Message::new("status-update-downloading").arg("progress", p);
                let _ = write!(out, "\r{}", tr.tr(&m));
                let _ = out.flush();
            }
        };
        let done = svc.run_install(&found.tag, &mut progress, &cancel);
        self.say("");
        match done {
            Ok(tag) => {
                let m = Message::new("notice-update-done").arg("version", sanitize(&tag));
                self.say(&tr.tr(&m));
                0
            }
            Err(m) => {
                let _ = writeln!(self.err, "{}", tr.tr(&m));
                FAILED
            }
        }
    }
}

/// `--git-sequence-editor <元> <予定のファイル>` (04 §10.7.6)。エディタで直した対話の rebase の
/// 予定を、git の予定のファイルに写すだけ (画面は出さない)。
fn git_sequence_editor(src: &Path, dest: Option<&PathBuf>) -> u8 {
    let Some(dest) = dest else {
        return FAILED;
    };
    match std::fs::read(src).and_then(|b| std::fs::write(dest, b)) {
        Ok(()) => 0,
        Err(_) => FAILED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(v: &[&str]) -> Result<Args, lexopt::Error> {
        parse_args(v.iter().map(OsString::from))
    }

    #[test]
    fn args() {
        let a = parse(&["--encoding", "shift_jis", "a.txt", "--log"]).unwrap();
        assert_eq!(a.open.encoding.as_deref(), Some("shift_jis"));
        assert_eq!(a.open.files, vec![PathBuf::from("a.txt")]);
        assert!(a.log);
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&["--encoding"]).is_err());
        assert!(parse(&["--version"]).unwrap().version);
        assert!(parse(&["--keys"]).unwrap().keys);
        assert!(parse(&["--follow", "a.log"]).unwrap().open.follow);
        // 標準入力は最初の1つだけ。渡した順を保つ
        let a = parse(&["a", "-", "b", "-"]).unwrap();
        assert_eq!((a.open.stdin, a.open.files.len()), (Some(1), 2));
        let a = parse(&["./-"]).unwrap();
        assert_eq!((a.open.stdin, a.open.files.len()), (None, 1));
        assert_eq!(
            parse(&["--git-credential", "get"])
                .unwrap()
                .git_credential
                .as_deref(),
            Some("get")
        );
        let a = parse(&["--git-sequence-editor", "a", "b"]).unwrap();
        assert_eq!(a.git_sequence_editor, Some(PathBuf::from("a")));
        assert_eq!(a.open.files, vec![PathBuf::from("b")]);
    }

    /// 呼び出した結果 (終了コードか、画面に渡すもの) と、標準出力と標準エラー出力。
    fn call(
        product: &Product,
        lang: Lang,
        terminal: bool,
        args: &[&str],
    ) -> (Result<Launch, u8>, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let r = Cli {
            product,
            commands: &[],
            lang,
            dirs: Some(Dirs::at("conf", "state")),
            stdin_is_terminal: terminal,
            input: &mut &b""[..],
            out: &mut out,
            err: &mut err,
        }
        .dispatch(args.iter().map(OsString::from));
        let text = |v| String::from_utf8(v).unwrap();
        (r, text(out), text(err))
    }

    /// どの文の名前も、渡した製品のものになる。
    #[test]
    fn texts_name_the_product() {
        let other = Product {
            name: "other",
            version: "9.8.7",
            ..Product::for_test()
        };
        for lang in [Lang::Ja, Lang::En] {
            for (args, code) in [
                (&["--help"][..], 0),
                (&["--version"], 0),
                (&["--nope"], 2),
                (&["--encoding", "nope"], 2),
                (&["-"], 2),
            ] {
                let (r, out, err) = call(&other, lang, true, args);
                assert_eq!(r.unwrap_err(), code, "{args:?}");
                // 読めたことの答えは標準出力へ、誤りは標準エラー出力へ
                let (text, none) = if code == 0 { (out, err) } else { (err, out) };
                assert!(none.is_empty(), "{none}");
                assert!(text.starts_with("other"), "{text}");
                assert!(!text.contains("evoeditor"), "{text}");
                assert_eq!(code == 0, text.contains("other 9.8.7"), "{text}");
                assert_eq!(code == 0, text.contains("conf\n"), "{text}");
            }
        }
    }

    /// 無償版で出る文は、前の版から変わらない。
    #[test]
    fn free_texts_are_unchanged() {
        let p = Product {
            version: "1.2.3",
            ..Product::for_test()
        };
        let ja = call(&p, Lang::Ja, true, &["-"]).2;
        assert_eq!(
            ja,
            "evoeditor: `-` は標準入力を開きますが、何もつながっていません。\n例: git log | evoeditor -\n"
        );
        let en = call(&p, Lang::En, true, &["--nope"]).2;
        assert_eq!(
            en,
            "evoeditor: invalid argument: invalid option '--nope'\nRun `evoeditor --help` for usage.\n"
        );
        let v = call(&p, Lang::En, true, &["--version"]).1;
        assert_eq!(v, "evoeditor 1.2.3\nSettings folder: conf\n");
        let help = call(&p, Lang::Ja, true, &["-h"]).1;
        assert!(help.starts_with("evoeditor 1.2.3\n\n使い方: evoeditor [オプション] "));
        assert!(help.ends_with("\n\n設定の場所: conf\n"));
    }

    #[test]
    fn opening_files_goes_on_to_the_screen() {
        let p = Product::for_test();
        let (r, out, err) = call(&p, Lang::En, false, &["a.txt", "-", "--log", "--follow"]);
        let l = r.unwrap();
        assert!(l.log && l.open.follow);
        assert_eq!((l.open.files.len(), l.open.stdin), (1, Some(1)));
        assert_eq!(l.dirs, Dirs::at("conf", "state"));
        assert!(out.is_empty() && err.is_empty());
    }
}

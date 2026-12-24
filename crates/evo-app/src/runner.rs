//! シェルでコマンドを動かす (v0.6.16。06 §6.3.1、04 §2.6、§12、ADR-0096)。
//!
//! 外部コマンドに通すジョブと、タスクを動かすジョブが使う。

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use evo_core::LONG_LINE_BYTES;
use evo_core::encoding::{decode_all, detect};
use evo_core::filter::{FilterFailure, FilterRequest, ShellCommand};
use evo_core::locate::{Target, places};
use evo_core::output::{last_overwrite, strip_escapes};
use evo_core::tasks::{TaskChunk, TaskEnd, TaskSpec};
use evo_platform::{ChildProcess, FileSystem, ProcessCommand, ProcessSpawner};
use evo_text::Eol;

/// 1回に読む量。
const CHUNK: usize = 64 << 10;
/// 止めるように言われたかを見る間隔。
const TICK: Duration = Duration::from_millis(20);
/// 子が終わった後も孫が管を持ち続けるとき、出力の途絶えを待つ時間。
const LINGER: Duration = Duration::from_millis(500);
/// 外部コマンドの出力の上限 (範囲を合わせて)。
const FILTER_MAX: usize = 10 << 20;
/// 覚えておく標準エラー出力の量。
const STDERR_MAX: usize = 8 << 10;
/// 文字コードの判定に使う量。
const DETECT_MAX: usize = 1 << 20;

/// 出力をまとめて送る間隔と量。
const SEND_EVERY: Duration = Duration::from_millis(100);
const SEND_BYTES: usize = 64 << 10;
/// 受け取られていない出力の数の上限。超えたら、子を待たせる。
const UNREAD_MAX: usize = 16;
/// 受け取られるのを待つ時間の上限 (画面が止まっていても、いつかは進める)。
const UNREAD_WAIT: Duration = Duration::from_secs(2);
/// あるかを確かめたパスを覚える数。
const KNOWN_MAX: usize = 10_000;

/// シェルに渡す形にする (06 §6.3.1)。
fn shell_command(s: &ShellCommand, merge_output: bool) -> ProcessCommand {
    let mut cmd = if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let system = Path::new(&root).join("System32");
        let shell = system.join("cmd.exe");
        let mut cmd = ProcessCommand::new(&shell);
        // cmd.exe は、起きたときのコンソールの文字コードで `echo` などを出す。先に UTF-8 に変えて
        // から、もう1つの cmd.exe で動かす。コマンドは環境変数で渡し、`!` で展開する (展開した
        // 中身は読み直されないので、記号や引用符が1つ目の cmd.exe に解釈されない)。
        // /s は、いちばん外の引用符だけを外す
        let mut line = OsString::from("/v:on /d /s /c \"\"");
        line.push(system.join("chcp.com"));
        line.push("\" 65001 >nul & \"");
        line.push(&shell);
        line.push("\" /v:off /d /s /c \"!EVO_COMMAND!\"\"");
        cmd.raw_args = Some(line);
        cmd.env.push(("EVO_COMMAND".into(), (&s.command).into()));
        // 名前だけのコマンドを、作業フォルダから探さない (NFR-307)
        cmd.env
            .push(("NoDefaultCurrentDirectoryInExePath".into(), "1".into()));
        cmd
    } else {
        ProcessCommand::new("/bin/sh").arg("-c").arg(&s.command)
    };
    if let Some(f) = &s.file {
        cmd.env.push(("EVO_FILE".into(), f.into()));
    }
    cmd.merge_output = merge_output;
    cmd.tree = true;
    cmd.cwd(&s.dir)
}

/// 子から届いたもの。
enum Output {
    Out(Vec<u8>),
    Err(Vec<u8>),
}

/// 管を読んで渡すスレッドを起こす。
fn pipe_reader(
    pipe: Option<Box<dyn Read + Send>>,
    tx: SyncSender<Output>,
    wrap: fn(Vec<u8>) -> Output,
) -> std::io::Result<()> {
    let Some(mut pipe) = pipe else {
        return Ok(());
    };
    std::thread::Builder::new()
        .name(crate::jobs::helper_name("pipe", 0))
        .spawn(move || {
            let mut buf = vec![0u8; CHUNK];
            loop {
                match pipe.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) if tx.send(wrap(buf[..n].to_vec())).is_ok() => {}
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    _ => return,
                }
            }
        })
        .map(drop)
}

/// 子の終わり方。
enum Ended {
    /// 終了コード
    Exit(Option<i32>),
    /// `cancel` が立ったので止めた
    Cancelled,
    /// 受け取る側がやめた
    Refused,
}

/// 子が終わるまで、届いたものを `take` に渡す。何も届かないときも、ときどき `None` を渡す。
/// `take` が偽を返したら止める。戻ったときには、孫も含めて止まっている。
fn drive(
    mut child: Box<dyn ChildProcess>,
    input: Vec<u8>,
    cancel: &AtomicBool,
    take: &mut dyn FnMut(Option<Output>) -> bool,
) -> std::io::Result<Ended> {
    let (tx, rx) = sync_channel(4);
    pipe_reader(child.take_stdout(), tx.clone(), Output::Out)?;
    pipe_reader(child.take_stderr(), tx, Output::Err)?;
    if let Some(mut stdin) = child.take_stdin()
        && !input.is_empty()
    {
        std::thread::Builder::new()
            .name(crate::jobs::helper_name("pipe", 1))
            // 読まずに終わるコマンドもあるので、書けなくても構わない
            .spawn(move || stdin.write_all(&input))?;
    }
    let mut exit: Option<Option<i32>> = None;
    let mut last = Instant::now();
    let mut open = true;
    loop {
        if cancel.load(Ordering::Relaxed) {
            child.kill()?;
            return Ok(Ended::Cancelled);
        }
        let got = if open {
            match rx.recv_timeout(TICK) {
                Ok(o) => {
                    last = Instant::now();
                    Some(o)
                }
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    open = false;
                    None
                }
            }
        } else {
            std::thread::sleep(TICK);
            None
        };
        let idle = got.is_none();
        if !take(got) {
            child.kill()?;
            return Ok(Ended::Refused);
        }
        if exit.is_none() {
            exit = child.try_wait()?;
            if exit.is_some() {
                last = Instant::now();
            }
        }
        if let Some(code) = exit
            && (!open || (idle && last.elapsed() >= LINGER))
        {
            child.kill()?;
            return Ok(Ended::Exit(code));
        }
    }
}

/// 出力を文字にする。正しい UTF-8 ならそのまま、違えば判定で決める。
fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(e) => {
            // 初めの方が ASCII だけでも決められるように、ASCII でない所から見る
            let from = e.valid_up_to();
            let to = bytes.len().min(from + DETECT_MAX);
            decode_all(detect(&bytes[from..to], to == bytes.len()).encoding, bytes).0
        }
    }
}

/// 範囲を1つずつコマンドに通す (04 §2.6)。`None` は、止めた。
pub(crate) fn filter(
    spawner: &dyn ProcessSpawner,
    req: &FilterRequest,
    cancel: &AtomicBool,
) -> Option<Result<Vec<String>, FilterFailure>> {
    let cmd = shell_command(&req.shell, false);
    let mut out = Vec::with_capacity(req.parts.len());
    let mut total = 0usize;
    for r in &req.parts {
        let given = req.text.slice_to_string(r.clone());
        match filter_one(spawner, &cmd, &given, FILTER_MAX - total, cancel) {
            Ok(Some(bytes)) => {
                total += bytes.len();
                out.push(fit(&decode(&bytes), &given, req.eol));
            }
            Ok(None) => return None,
            Err(e) => return Some(Err(e)),
        }
    }
    Some(Ok(out))
}

fn filter_one(
    spawner: &dyn ProcessSpawner,
    cmd: &ProcessCommand,
    given: &str,
    max: usize,
    cancel: &AtomicBool,
) -> Result<Option<Vec<u8>>, FilterFailure> {
    let start = |e: std::io::Error| FilterFailure::Start(e.to_string());
    let native = if cfg!(windows) { Eol::CrLf } else { Eol::Lf };
    let input = native.normalize(given).into_bytes();
    let child = spawner.spawn(cmd).map_err(start)?;
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let ended = drive(child, input, cancel, &mut |o| {
        match o {
            Some(Output::Out(b)) => out.extend_from_slice(&b),
            Some(Output::Err(b)) => {
                let room = STDERR_MAX.saturating_sub(err.len());
                err.extend_from_slice(&b[..b.len().min(room)]);
            }
            None => {}
        }
        out.len() <= max
    })
    .map_err(start)?;
    match ended {
        Ended::Cancelled => Ok(None),
        Ended::Refused => Err(FilterFailure::TooLarge),
        Ended::Exit(Some(0)) => Ok(Some(out)),
        Ended::Exit(code) => {
            let text = decode(&err);
            let text = strip_escapes(&text);
            let first = text.lines().map(str::trim).find(|l| !l.is_empty());
            Err(FilterFailure::Exit {
                code,
                stderr: first.unwrap_or_default().to_owned(),
            })
        }
    }
}

/// 出力の改行と、最後の改行を、渡した範囲に合わせる。
fn fit(out: &str, given: &str, eol: Eol) -> String {
    let out = Eol::Lf.normalize(&strip_escapes(out));
    let ends = given.ends_with(['\n', '\r']);
    let out = match out.strip_suffix('\n') {
        Some(body) if !ends => body.to_owned(),
        None if ends && !out.is_empty() => out + "\n",
        _ => out,
    };
    eol.normalize(&out)
}

/// 出力の行から、移る先を探す (04 §12.4)。
struct Locator<'a> {
    fs: &'a dyn FileSystem,
    /// 相対のパスを探すフォルダ (タスクを動かしたフォルダ、開いたフォルダ)
    bases: [&'a Path; 2],
    /// 確かめたパス
    known: HashMap<String, Option<PathBuf>>,
}

impl Locator<'_> {
    fn find(&mut self, line: &str) -> Option<Target> {
        places(line).into_iter().find_map(|p| {
            Some(Target {
                path: self.resolve(p.path)?,
                line: p.line,
                column: p.column,
            })
        })
    }

    /// 実際にあるファイルなら、絶対のパス。
    fn resolve(&mut self, text: &str) -> Option<PathBuf> {
        if let Some(k) = self.known.get(text) {
            return k.clone();
        }
        let found = self.look(text);
        if self.known.len() >= KNOWN_MAX {
            self.known.clear();
        }
        self.known.insert(text.to_owned(), found.clone());
        found
    }

    fn look(&self, text: &str) -> Option<PathBuf> {
        let path = match text.strip_prefix("file://") {
            // Windows の `file:///C:/...`
            Some(p) if cfg!(windows) => p.trim_start_matches('/'),
            Some(p) => p,
            None => text,
        };
        // 出力に書いてあるだけのサーバーへは、つなぎに行かない
        let remote = |p: &str| {
            cfg!(windows) && p.starts_with(['\\', '/']) && p[1..].starts_with(['\\', '/'])
        };
        if path.is_empty() || remote(path) {
            return None;
        }
        self.bases.iter().find_map(|base| {
            let p = evo_core::paths::from_input(path, Some(base));
            if cfg!(windows) && evo_platform::fs::is_reserved_name(&p) {
                return None;
            }
            let m = self.fs.metadata(&p).ok()?;
            (!m.is_dir).then_some(p)
        })
    }
}

/// UTF-8 でない行の文字コードを決める。1行だけでは短くて見分けにくいので、それまでの行も合わせて見る。
#[derive(Default)]
struct Guess {
    sample: Vec<u8>,
}

impl Guess {
    fn decode(&mut self, bytes: &[u8]) -> String {
        const SAMPLE_MAX: usize = 4 << 10;
        if let Ok(s) = std::str::from_utf8(bytes) {
            return s.to_owned();
        }
        if self.sample.len() < SAMPLE_MAX {
            let room = SAMPLE_MAX - self.sample.len();
            self.sample
                .extend_from_slice(&bytes[..bytes.len().min(room)]);
            self.sample.push(b'\n');
        }
        match decode_all(detect(&self.sample, false).encoding, bytes) {
            (s, None) => s,
            // ほかの行と違う文字コード
            _ => decode(bytes),
        }
    }
}

/// 届いたバイト列を行に分け、送る形にためる。
struct Lines<'a> {
    locator: Locator<'a>,
    guess: Guess,
    /// 終わっていない行
    rest: Vec<u8>,
    /// 前に送ってから、終わっていない行が変わった
    touched: bool,
    text: String,
    rows: usize,
    targets: Vec<(usize, Target)>,
}

impl Lines<'_> {
    fn push(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let room = LONG_LINE_BYTES.saturating_sub(self.rest.len()).max(1);
            let look = &bytes[..bytes.len().min(room)];
            self.touched = true;
            match look.iter().position(|b| *b == b'\n') {
                Some(i) => {
                    self.rest.extend_from_slice(&bytes[..i]);
                    bytes = &bytes[i + 1..];
                    self.end_line();
                }
                None => {
                    self.rest.extend_from_slice(look);
                    bytes = &bytes[look.len()..];
                    if self.rest.len() >= LONG_LINE_BYTES {
                        self.break_line();
                    }
                }
            }
        }
    }

    /// 長すぎる行を、文字の境目で切る。
    fn break_line(&mut self) {
        // UTF-8 の文字の途中なら、その文字は次の行に回す
        let keep = match std::str::from_utf8(&self.rest) {
            Err(e) if e.error_len().is_none() => self.rest.len() - e.valid_up_to(),
            _ => 0,
        };
        let next = self.rest.split_off(self.rest.len() - keep);
        self.end_line();
        self.rest = next;
    }

    fn end_line(&mut self) {
        let raw = std::mem::take(&mut self.rest);
        let line = shown(&self.guess.decode(&raw));
        if let Some(t) = self.locator.find(&line) {
            self.targets.push((self.rows, t));
        }
        self.text.push_str(&line);
        self.text.push('\n');
        self.rows += 1;
    }

    /// ためた分を取り出す。送るものがなければ `None`。
    fn take(&mut self, ticket: &Arc<()>) -> Option<TaskChunk> {
        if !std::mem::take(&mut self.touched) {
            return None;
        }
        self.rows = 0;
        Some(TaskChunk {
            text: std::mem::take(&mut self.text),
            tail: shown(&decode(&self.rest)),
            targets: std::mem::take(&mut self.targets),
            ticket: ticket.clone(),
        })
    }
}

/// 1行を、画面に出す文字にする。
fn shown(line: &str) -> String {
    let line = strip_escapes(line);
    // UTF-16 などと判定した行に、改行が残らないようにする
    last_overwrite(&line).replace('\n', " ")
}

/// タスクを動かす (04 §12.2)。出力は `send` で送る。
pub(crate) fn run_task(
    fs: &dyn FileSystem,
    spawner: &dyn ProcessSpawner,
    spec: &TaskSpec,
    cancel: &AtomicBool,
    send: &dyn Fn(TaskChunk),
) -> TaskEnd {
    let began = Instant::now();
    let mut lines = Lines {
        locator: Locator {
            fs,
            bases: [&spec.shell.dir, &spec.root],
            known: HashMap::new(),
        },
        guess: Guess::default(),
        rest: Vec::new(),
        touched: false,
        text: String::new(),
        rows: 0,
        targets: Vec::new(),
    };
    let ticket = Arc::new(());
    let mut sent = Instant::now();
    let ended = spawner
        .spawn(&shell_command(&spec.shell, true))
        .and_then(|child| {
            drive(child, Vec::new(), cancel, &mut |o| {
                if let Some(Output::Out(b) | Output::Err(b)) = o {
                    lines.push(&b);
                }
                if lines.text.len() >= SEND_BYTES || sent.elapsed() >= SEND_EVERY {
                    sent = Instant::now();
                    if let Some(c) = lines.take(&ticket) {
                        wait_read(&ticket, cancel);
                        send(c);
                    }
                }
                true
            })
        });
    if !lines.rest.is_empty() {
        lines.touched = true;
        lines.end_line();
    }
    if let Some(c) = lines.take(&ticket) {
        send(c);
    }
    let elapsed = began.elapsed();
    let (code, stopped, error) = match ended {
        Ok(Ended::Exit(code)) => (code, false, None),
        Ok(_) => (None, true, None),
        Err(e) => (None, false, Some(e.to_string())),
    };
    TaskEnd {
        code,
        stopped,
        error,
        elapsed,
    }
}

/// 送った出力が受け取られるのを待つ。待っている間は管を読まないので、子も待つ。
fn wait_read(ticket: &Arc<()>, cancel: &AtomicBool) {
    let began = Instant::now();
    while Arc::strong_count(ticket) > UNREAD_MAX
        && began.elapsed() < UNREAD_WAIT
        && !cancel.load(Ordering::Relaxed)
    {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use evo_core::encoding::{TextEncoding, encode_all};
    use evo_platform::OsProcessSpawner;
    use evo_testkit::FakeFs;
    use evo_text::Text;

    fn shell(command: &str) -> ShellCommand {
        ShellCommand {
            command: command.into(),
            dir: std::env::temp_dir(),
            file: Some("今のファイル.txt".into()),
        }
    }

    fn pass(command: &str, text: &str, eol: Eol) -> Option<Result<Vec<String>, FilterFailure>> {
        let req = FilterRequest {
            shell: shell(command),
            text: Text::from_str(text),
            parts: std::iter::once(0..text.len()).collect(),
            eol,
        };
        filter(&OsProcessSpawner::new(), &req, &AtomicBool::new(false))
    }

    fn one(command: &str, text: &str, eol: Eol) -> String {
        let mut r = pass(command, text, eol)
            .expect("止めていない")
            .expect("成功");
        r.remove(0)
    }

    /// 最後の改行と、文書の改行に合わせる。
    #[test]
    fn a_filter_keeps_the_line_ends_of_the_text() {
        assert_eq!(one("sort", "b\na", Eol::Lf), "a\nb");
        assert_eq!(one("sort", "b\na\n", Eol::Lf), "a\nb\n");
        assert_eq!(one("sort", "b\r\na\r\n", Eol::CrLf), "a\r\nb\r\n");
        // 引用符とつなぎの記号は、シェルがそのまま読む
        assert_eq!(one("echo x y&& echo z", "", Eol::Lf).trim_end(), "x y\nz");
        let quoted = one("echo \"a & b | c\"&& echo !d!^%", "", Eol::Lf);
        if cfg!(windows) {
            assert_eq!(quoted.trim_end(), "\"a & b | c\"\n!d!%");
        } else {
            assert_eq!(quoted.trim_end(), "a & b | c\n!d!^%");
        }
    }

    #[test]
    fn japanese_goes_in_and_out_as_utf8() {
        if !cfg!(windows) {
            assert_eq!(one("cat", "日本語", Eol::Lf), "日本語");
        }
        let echo = if cfg!(windows) {
            "echo %EVO_FILE%"
        } else {
            "echo \"$EVO_FILE\""
        };
        assert_eq!(one(echo, "x", Eol::Lf), "今のファイル.txt");
    }

    #[test]
    fn a_failing_filter_tells_the_code_and_the_first_error_line() {
        let r = pass("echo bad>&2&& exit 3", "x", Eol::Lf);
        let Some(Err(FilterFailure::Exit { code, stderr })) = r else {
            panic!("{r:?}");
        };
        assert_eq!((code, stderr.as_str()), (Some(3), "bad"));
    }

    #[test]
    fn too_much_output_and_a_stop_end_the_command() {
        let spawner = OsProcessSpawner::new();
        let cmd = shell_command(&shell("echo 0123456789"), false);
        let r = filter_one(&spawner, &cmd, "", 5, &AtomicBool::new(false));
        assert_eq!(r, Err(FilterFailure::TooLarge));
        let wait = if cfg!(windows) {
            "ping -n 30 127.0.0.1 >nul"
        } else {
            "sleep 30"
        };
        let began = Instant::now();
        let cmd = shell_command(&shell(wait), false);
        let r = filter_one(&spawner, &cmd, "", 5, &AtomicBool::new(true));
        assert_eq!(r, Ok(None));
        assert!(began.elapsed() < Duration::from_secs(15));
    }

    #[test]
    fn output_that_is_not_utf8_is_decoded() {
        let text = "ファイルが見つかりません。\n";
        let sjis = TextEncoding::from_label("shift_jis").expect("知っている");
        let bytes = encode_all(&Text::from_str(text), sjis, false).expect("表せる");
        assert_eq!(decode(&bytes), text);
        assert_eq!(decode(text.as_bytes()), text);
    }

    fn lines<'a>(fs: &'a FakeFs, dir: &'a Path) -> Lines<'a> {
        Lines {
            locator: Locator {
                fs,
                bases: [dir, dir],
                known: HashMap::new(),
            },
            guess: Guess::default(),
            rest: Vec::new(),
            touched: false,
            text: String::new(),
            rows: 0,
            targets: Vec::new(),
        }
    }

    #[test]
    fn lines_are_split_and_only_real_files_become_places() {
        let dir = PathBuf::from(if cfg!(windows) { "C:\\w" } else { "/w" });
        let fs = FakeFs::new();
        fs.mkdir(dir.join("src"));
        fs.put(dir.join("src/a.rs"), b"");
        let ticket = Arc::new(());
        let mut l = lines(&fs, &dir);
        l.push(b"\x1b[31merror\x1b[0m\r\n  --> src/a.rs:3:5\r\nno.rs:1\n10%\r20");
        let c = l.take(&ticket).expect("送る");
        assert_eq!(c.text, "error\n  --> src/a.rs:3:5\nno.rs:1\n");
        assert_eq!(c.tail, "20");
        let t = Target {
            path: dir.join("src/a.rs"),
            line: 3,
            column: Some(5),
        };
        assert_eq!(c.targets, [(1, t)]);
        assert!(l.take(&ticket).is_none(), "変わっていなければ送らない");
        // 長すぎる行は、文字の境目で分ける
        let mut l = lines(&fs, &dir);
        l.push("あ".repeat(LONG_LINE_BYTES / 3 + 10).as_bytes());
        l.push(b"\n");
        let c = l.take(&ticket).expect("送る");
        assert_eq!(c.text.lines().count(), 2);
        assert!(!c.text.contains('\u{fffd}'));
    }

    #[test]
    fn a_task_sends_its_output_in_order_and_the_exit_code() {
        let fs = FakeFs::new();
        let spec = |command: &str| TaskSpec {
            name: "t".into(),
            shell: shell(command),
            root: std::env::temp_dir(),
        };
        let run = |command: &str, cancel: &AtomicBool| {
            let got = Mutex::new((String::new(), String::new()));
            let spawner = OsProcessSpawner::new();
            let end = run_task(&fs, &spawner, &spec(command), cancel, &|c| {
                let mut g = got.lock().unwrap();
                g.0.push_str(&c.text);
                g.1 = c.tail;
            });
            let (text, tail) = got.into_inner().unwrap();
            (end, text, tail)
        };
        let go = AtomicBool::new(false);
        let (end, text, tail) = run("echo one&& echo two>&2&& echo three&& exit 4", &go);
        assert_eq!((end.code, end.stopped, end.error), (Some(4), false, None));
        let got: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(got, ["one", "two", "three"]);
        assert_eq!(tail, "");
        // 終わりの改行がなくても、最後の行まで送る
        if !cfg!(windows) {
            assert_eq!(run("printf 'a\\nb'", &go).1, "a\nb\n");
        }
        let (end, ..) = run("echo x", &AtomicBool::new(true));
        assert_eq!((end.code, end.stopped), (None, true));
    }
}

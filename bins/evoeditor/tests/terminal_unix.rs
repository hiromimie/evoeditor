//! 疑似端末で実行ファイルを動かす試験 (Linux と macOS。09 §6、ADR-0101)。
//! 端末からの入力、画面、保存、置き場所、終わり方が、OS の本物の部品でつながることを確かめる。
#![cfg(unix)]

use std::ffi::OsStr;
use std::num::NonZeroU16;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use evo_platform::Pty;

const EXE: &str = env!("CARGO_BIN_EXE_evoeditor");
const LIMIT: Duration = Duration::from_secs(20);

/// 試験ごとのホーム。終わりに消す。
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let base = std::env::var_os("EVO_TMP").map_or_else(std::env::temp_dir, PathBuf::from);
        let root = base.join(format!("evo-tty-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("work")).unwrap();
        let cfg = root.join(".config/evoeditor");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("config.toml"),
            "[ui]\nlanguage = \"ja\"\n\n[swap]\ndelay_ms = 100\n",
        )
        .unwrap();
        Self(root)
    }

    fn work(&self, name: &str) -> PathBuf {
        self.0.join("work").join(name)
    }

    fn state(&self) -> PathBuf {
        self.0.join(".local/state/evoeditor")
    }

    fn spawn(&self, program: &str, args: &[&str]) -> Term {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let none = OsStr::new("");
        let env = [
            ("HOME", self.0.as_os_str()),
            ("TERM", OsStr::new("xterm-256color")),
            ("XDG_CONFIG_HOME", none),
            ("XDG_STATE_HOME", none),
            ("XDG_CACHE_HOME", none),
            // OS のクリップボードに触らない
            ("DISPLAY", none),
            ("WAYLAND_DISPLAY", none),
            ("SSH_CONNECTION", OsStr::new("1 2 3 4")),
        ];
        let cwd = self.0.join("work");
        let pty = Pty::spawn(Path::new(program), &args, Some(&cwd), &env, 80, 24).unwrap();
        let n = |v| NonZeroU16::new(v).unwrap();
        Term {
            pty,
            parser: vt100::Parser::new(n(24), n(80), 0),
            seen: 0,
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Term {
    pty: Pty,
    parser: vt100::Parser,
    seen: usize,
}

impl Term {
    fn screen(&mut self) -> String {
        let new = self.pty.output_from(self.seen);
        // 端末の種類の問い合わせに答える (キーの拡張は使えないと伝わる)
        if new.windows(3).any(|w| w == b"\x1b[c") {
            self.pty.write(b"\x1b[?62c").unwrap();
        }
        self.parser.process(&new);
        self.seen += new.len();
        self.parser.screen().contents()
    }

    fn wait_for(&mut self, text: &str) {
        let deadline = Instant::now() + LIMIT;
        loop {
            let s = self.screen();
            if s.contains(text) {
                return;
            }
            assert!(Instant::now() < deadline, "画面に「{text}」が出ない:\n{s}");
            self.pty.wait_output(self.seen, Duration::from_millis(100));
        }
    }

    fn send(&mut self, s: &str) {
        self.pty.write(s.as_bytes()).unwrap();
    }

    fn exit(&mut self) -> Option<u32> {
        let r = self.pty.wait(LIMIT);
        self.screen();
        r
    }
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !f() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

const CTRL_Q: &str = "\x11";
const CTRL_S: &str = "\x13";

/// 日本語を打って保存し、終わると端末が元に戻る。設定と PC ごとの場所はホームの下にできる。
#[test]
fn types_saves_and_restores_the_terminal() {
    let h = Home::new("save");
    std::fs::write(h.work("メモ.txt"), "abc\n").unwrap();
    let mut t = h.spawn(EXE, &["メモ.txt"]);
    t.wait_for("abc");
    t.send("日本語が😀");
    t.wait_for("日本語が😀abc");
    // 貼り付けは1回の編集で入る
    t.send("\x1b[200~貼り付け\x1b[201~");
    t.wait_for("日本語が😀貼り付けabc");
    t.pty.resize(100, 30).unwrap();
    t.send(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(
        std::fs::read_to_string(h.work("メモ.txt")).unwrap(),
        "日本語が😀貼り付けabc\n"
    );
    t.send(CTRL_Q);
    assert_eq!(t.exit(), Some(0));
    let raw = String::from_utf8_lossy(&t.pty.output()).into_owned();
    let enter = raw.find("\x1b[?1049h").expect("代替画面に入る");
    let leave = raw.rfind("\x1b[?1049l").expect("代替画面から出る");
    assert!(enter < leave);
    let mode = std::fs::metadata(h.state().join("swap"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
    // 保存の途中のファイルを残さない
    assert_eq!(std::fs::read_dir(h.0.join("work")).unwrap().count(), 1);
}

/// ウィンドウの大きさを変えたのと同時に打ったキーも、次のキーを待たずに届く (ADR-0105)。
#[test]
fn keys_typed_while_resizing_arrive() {
    let h = Home::new("resize");
    std::fs::write(h.work("a.txt"), "abc\n").unwrap();
    let mut t = h.spawn(EXE, &["a.txt"]);
    t.wait_for("abc");
    for i in 1..=40 {
        t.pty.resize(80 - (i % 2), 24).unwrap();
        t.send("x");
        t.wait_for(&format!("{}abc", "x".repeat(i.into())));
    }
}

/// 標準入力が管でも、キーは端末から届く。
#[test]
fn piped_input_still_takes_keys() {
    let h = Home::new("pipe");
    let line = format!("printf 'かきくけこ\\n' | '{EXE}' -");
    let mut t = h.spawn("/bin/sh", &["-c", &line]);
    t.wait_for("かきくけこ");
    t.send("あ");
    t.wait_for("あかきくけこ");
    t.send(CTRL_Q);
    t.wait_for("保存しない");
    let s = t.screen();
    let at = s.find(":保存しない").expect("選択肢がある");
    let digit = s[..at].chars().last().unwrap().to_string();
    t.send(&digit);
    assert_eq!(t.exit(), Some(0));
}

/// 端末のウィンドウを閉じても強制終了しても、次の起動で復元できる。動いている間は、
/// 2つ目の evoeditor が同じファイルを読み取り専用で開く。
#[test]
fn swap_survives_closing_and_killing() {
    for close in [true, false] {
        let h = Home::new(if close { "hup" } else { "kill" });
        std::fs::write(h.work("a.txt"), "abc\n").unwrap();
        let mut t = h.spawn(EXE, &["a.txt"]);
        t.wait_for("abc");
        t.send("未保存");
        t.wait_for("未保存abc");
        let swapped = || {
            std::fs::read_dir(h.state().join("swap"))
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "swp"))
                .filter_map(|e| std::fs::read(e.path()).ok())
                .any(|b| String::from_utf8_lossy(&b).contains("未保存"))
        };
        wait_until("スワップが書かれない", swapped);
        let mut second = h.spawn(EXE, &["a.txt"]);
        second.wait_for("読み取り専用");
        drop(second);
        if close {
            t.pty.close_console();
            assert_eq!(t.exit(), Some(128 + 1));
        } else {
            t.pty.kill();
            assert!(t.exit().is_some());
        }
        let mut t = h.spawn(EXE, &["a.txt"]);
        t.wait_for("復元");
    }
}

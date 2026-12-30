//! 疑似コンソール (ConPTY) で実行ファイルを動かす試験の道具 (09 §6、docs/manual-checks.md)。
//!
//! 実行ファイルを試験ごとの一時フォルダに写し (設定の場所が実行ファイルの隣なので)、
//! `LOCALAPPDATA` もその下に向ける。画面は vt100 で組み立てて調べる。

#![allow(dead_code)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use evo_platform::Pty;

/// 試験ごとの作業フォルダ。終わりに消す。
pub struct Sandbox {
    pub root: PathBuf,
    pub exe: PathBuf,
}

impl Sandbox {
    pub fn new(name: &str) -> Self {
        let base = std::env::var_os("EVO_TMP").map_or_else(std::env::temp_dir, PathBuf::from);
        let root = base
            .join("pty")
            .join(format!("{name}-{}", std::process::id()));
        // EVO_TMP の区切りが混ざっていても、アプリが表示する形にそろえる
        let root = PathBuf::from(root.display().to_string().replace('/', "\\"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("app")).expect("作業フォルダを作れる");
        std::fs::create_dir_all(root.join("local")).expect("作業フォルダを作れる");
        std::fs::create_dir_all(root.join("work")).expect("作業フォルダを作れる");
        let exe = root.join("app").join("evoeditor.exe");
        std::fs::copy(env!("CARGO_BIN_EXE_evoeditor"), &exe).expect("実行ファイルを写せる");
        // 表示は日本語に固定する
        let cfg = root.join("app").join("evoeditor-config");
        std::fs::create_dir_all(&cfg).expect("設定の場所を作れる");
        std::fs::write(
            cfg.join("config.toml"),
            "[ui]\nlanguage = \"ja\"\n\n[swap]\ndelay_ms = 100\n",
        )
        .expect("設定を書ける");
        Self { root, exe }
    }

    pub fn work(&self, name: &str) -> PathBuf {
        self.root.join("work").join(name)
    }

    pub fn config_dir(&self) -> PathBuf {
        self.root.join("app").join("evoeditor-config")
    }

    pub fn local_dir(&self) -> PathBuf {
        self.root.join("local").join("evoeditor")
    }

    /// `text` を含むスワップが書かれるまで待つ。遅い機械でも、決まった時間の待ちに頼らない。
    pub fn wait_swap(&self, text: &str) {
        let dir = self.local_dir().join("swap");
        let written = || {
            std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| {
                    e.path().extension().is_some_and(|x| x == "swp")
                        && std::fs::read(e.path())
                            .is_ok_and(|b| b.windows(text.len()).any(|w| w == text.as_bytes()))
                })
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !written() {
            assert!(
                Instant::now() < deadline,
                "スワップに「{text}」が書かれない"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// 実行ファイルを起こす。
    pub fn spawn(&self, args: &[&str]) -> Term {
        self.spawn_size(args, 80, 24)
    }

    pub fn spawn_size(&self, args: &[&str], cols: u16, rows: u16) -> Term {
        self.spawn_program(&self.exe, args, cols, rows)
    }

    /// `src` の中身を標準入力の管につないで起こす (`type src | evoeditor args`)。
    pub fn spawn_piped(&self, src: &str, args: &str) -> Term {
        let line = format!("@type {src}| \"{}\" {args}\r\n", self.exe.display());
        std::fs::write(self.work("run.cmd"), line).expect("バッチファイルを書ける");
        let root = std::env::var_os("SystemRoot").expect("Windows の場所");
        let cmd = Path::new(&root).join("System32").join("cmd.exe");
        self.spawn_program(&cmd, &["/d", "/c", ".\\run.cmd"], 80, 24)
    }

    fn spawn_program(&self, program: &Path, args: &[&str], cols: u16, rows: u16) -> Term {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let local = self.root.join("local");
        let pty = Pty::spawn(
            program,
            &args,
            Some(&self.root.join("work")),
            &[("LOCALAPPDATA", local.as_os_str())],
            cols,
            rows,
        )
        .expect("疑似コンソールで起動できる");
        let mut t = Term {
            pty,
            parser: vt100::Parser::new(nz(rows), nz(cols), 0),
            seen: 0,
        };
        // conhost は最初にカーソルの位置を尋ねることがあるので答える
        t.settle(Duration::from_millis(300));
        t
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// 疑似コンソールの端末の側。
pub struct Term {
    pub pty: Pty,
    pub parser: vt100::Parser,
    seen: usize,
}

impl Term {
    /// 届いた出力を画面に反映する。
    pub fn pump(&mut self) {
        let new = self.pty.output_from(self.seen);
        if !new.is_empty() {
            let new = &new[..];
            // カーソル位置の問い合わせに答える
            if new.windows(4).any(|w| w == b"\x1b[6n") {
                let _ = self.pty.write(b"\x1b[1;1R");
            }
            self.parser.process(new);
            self.seen += new.len();
        }
    }

    /// 出力が止まるまで待つ。
    pub fn settle(&mut self, quiet: Duration) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let before = self.pty.output_len();
            self.pty.wait_output(before, quiet);
            self.pump();
            if self.pty.output_len() == before || Instant::now() > deadline {
                break;
            }
        }
    }

    /// 入力を送って、出力が落ち着くまで待つ。
    pub fn send(&mut self, bytes: &[u8]) {
        self.pty.write(bytes).expect("入力を送れる");
        self.settle(Duration::from_millis(150));
    }

    pub fn send_str(&mut self, s: &str) {
        self.send(s.as_bytes());
    }

    /// 画面の文字 (行ごと)。
    pub fn screen(&mut self) -> String {
        self.pump();
        self.parser.screen().contents()
    }

    /// 端末の大きさを変える。
    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.pty.resize(cols, rows).expect("大きさを変えられる");
        self.parser.screen_mut().set_size(nz(rows), nz(cols));
        self.settle(Duration::from_millis(200));
    }

    /// キーを押して離す。
    pub fn key(&mut self, k: K) {
        self.send(w32_tap(k.0, k.1, k.2, k.3).as_bytes());
    }

    /// 文字の列を、キーを持たない文字として送る (IME で確定した文字が届く形)。
    pub fn type_text(&mut self, s: &str) {
        let mut seq = String::new();
        for u in s.encode_utf16() {
            seq += &w32_tap(0, 0, u32::from(u), 0);
        }
        self.send(seq.as_bytes());
    }

    /// 貼り付け (bracketed paste)。
    pub fn paste(&mut self, s: &str) {
        let mut b = b"\x1b[200~".to_vec();
        b.extend_from_slice(s.as_bytes());
        b.extend_from_slice(b"\x1b[201~");
        self.send(&b);
    }

    /// 確かめる画面で、`label` の選択肢の数字を押す。
    pub fn choose(&mut self, label: &str) {
        let pat = format!(":{label} ");
        // 描き直しの途中の画面を読まないよう、選択肢が出るまで待つ (Windows の release で1度落ちた)
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut screen = self.screen();
        while !screen.contains(&pat) && Instant::now() < deadline {
            self.pty
                .wait_output(self.pty.output_len(), Duration::from_millis(200));
            screen = self.screen();
        }
        let at = screen
            .find(&pat)
            .unwrap_or_else(|| panic!("選択肢「{label}」がない:\n{screen}"));
        let digit = screen[..at].chars().last().expect("数字がある");
        self.send(digit.to_string().as_bytes());
    }

    /// 画面の行の右の空白を落としてつないだもの (折り返した文を探すため)。
    pub fn joined(&mut self) -> String {
        self.screen()
            .lines()
            .map(str::trim)
            .collect::<Vec<_>>()
            .concat()
    }

    pub fn row(&mut self, y: u16) -> String {
        self.pump();
        let (_, cols) = self.parser.screen().size();
        self.parser
            .screen()
            .rows(0, cols.get())
            .nth(y as usize)
            .unwrap_or_default()
    }

    pub fn last_row(&mut self) -> String {
        let (rows, _) = self.parser.screen().size();
        self.row(rows.get() - 1)
    }

    pub fn cursor(&mut self) -> (u16, u16) {
        self.pump();
        let (r, c) = self.parser.screen().cursor_position();
        (c, r)
    }

    /// 画面に `text` が出るまで待つ。出なければ画面を添えて失敗する。
    pub fn wait_for(&mut self, text: &str) {
        self.wait_for_within(text, Duration::from_secs(10));
    }

    /// 一番上の行に `text` が出る (`shown` が偽なら消える) まで待つ。
    /// 遅い機械では、キーを送った後の出力が、落ち着いたと見なす時間より後に始まることがある。
    #[track_caller]
    pub fn wait_top(&mut self, text: &str, shown: bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.row(0).contains(text) != shown {
            assert!(
                Instant::now() < deadline,
                "一番上の行の「{text}」が変わらない (出るはず: {shown}):\n{}",
                self.screen()
            );
            self.pty
                .wait_output(self.pty.output_len(), Duration::from_millis(200));
        }
    }

    /// `wait_for` の待つ時間を決めるもの。
    pub fn wait_for_within(&mut self, text: &str, limit: Duration) {
        let deadline = Instant::now() + limit;
        loop {
            if self.screen().contains(text) || self.joined().contains(text) {
                return;
            }
            if Instant::now() > deadline {
                panic!("画面に「{text}」が出ない:\n{}", self.screen());
            }
            self.pty
                .wait_output(self.pty.output_len(), Duration::from_millis(200));
        }
    }

    /// 終了を待つ。
    pub fn wait_exit(&mut self) -> Option<u32> {
        let r = self.pty.wait(Duration::from_secs(10));
        self.settle(Duration::from_millis(100));
        r
    }

    /// これまでの生の出力。
    pub fn raw(&self) -> Vec<u8> {
        self.pty.output()
    }
}

/// win32-input-mode のキーの列 (`CSI Vk;Sc;Uc;Kd;Cs;Rc _`)。
pub fn w32(vk: u16, sc: u16, uc: u32, down: bool, cs: u32) -> String {
    format!("\x1b[{vk};{sc};{uc};{};{cs};1_", u8::from(down))
}

/// win32-input-mode で、押して離す。
pub fn w32_tap(vk: u16, sc: u16, uc: u32, cs: u32) -> String {
    w32(vk, sc, uc, true, cs) + &w32(vk, sc, uc, false, cs)
}

/// キー (仮想キー、スキャンコード、文字、修飾キーの状態)。
#[derive(Debug, Clone, Copy)]
pub struct K(pub u16, pub u16, pub u32, pub u32);

pub const ESC: K = K(0x1B, 0x01, 0x1B, 0);
pub const ENTER: K = K(0x0D, 0x1C, 0x0D, 0);
pub const BACKSPACE: K = K(0x08, 0x0E, 0x08, 0);
pub const F1: K = K(0x70, 0x3B, 0, 0);
pub const F10: K = K(0x79, 0x44, 0, 0);
pub const ALT: K = K(0x12, 0x38, 0, LEFT_ALT);
pub const CTRL_Q: K = ctrl(0x51, 0x10);
pub const CTRL_S: K = ctrl(0x53, 0x1F);
pub const CTRL_SHIFT_S: K = K(0x53, 0x1F, 0x13, LEFT_CTRL | SHIFT);
pub const CTRL_H: K = ctrl(0x48, 0x23);
pub const CTRL_K: K = ctrl(0x4B, 0x25);
pub const KEY_H: K = K(0x48, 0x23, 0x68, 0);
pub const CTRL_Z: K = ctrl(0x5A, 0x2C);
pub const CTRL_A: K = ctrl(0x41, 0x1E);
pub const CTRL_C: K = ctrl(0x43, 0x2E);
pub const CTRL_V: K = ctrl(0x56, 0x2F);
pub const CTRL_X: K = ctrl(0x58, 0x2D);

const fn ctrl(vk: u16, sc: u16) -> K {
    K(vk, sc, (vk - 0x40) as u32, LEFT_CTRL)
}

pub const LEFT_ALT: u32 = 0x02;
pub const LEFT_CTRL: u32 = 0x08;
pub const SHIFT: u32 = 0x10;

pub fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap_or_default()
}

fn nz(v: u16) -> std::num::NonZeroU16 {
    std::num::NonZeroU16::new(v.max(1)).expect("1 以上")
}

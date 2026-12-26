//! 疑似端末で子プロセスを動かす (Linux と macOS)。試験のためだけに使う (機能 `pty`)。
//!
//! 使い方は Windows の `win::pty` と同じ。

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// 受け取った出力。
#[derive(Debug, Default)]
struct Output {
    bytes: Vec<u8>,
    closed: bool,
}

/// 疑似端末で動く子プロセス。
#[derive(Debug)]
pub struct Pty {
    child: Mutex<Child>,
    master: File,
    /// 子の側。持っている間は、子が終わった後も出力を最後まで読める (macOS は閉じると捨てる)
    slave: Option<OwnedFd>,
    output: Arc<(Mutex<Output>, Condvar)>,
}

fn size(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

impl Pty {
    /// `program` を引数 `args` で、`cols` × `rows` の疑似端末で起動する。
    /// `env` は今の環境に足す (同じ名前なら置き換え、空なら消す)。
    pub fn spawn(
        program: &Path,
        args: &[&OsStr],
        cwd: Option<&Path>,
        env: &[(&str, &OsStr)],
        cols: u16,
        rows: u16,
    ) -> io::Result<Pty> {
        let (mut m, mut s) = (-1, -1);
        let mut ws = size(cols, rows);
        // SAFETY: 2つの番号の置き場所と、大きさを渡す。名前と端末の設定は渡さなくてよい。
        let r = unsafe {
            libc::openpty(
                &mut m,
                &mut s,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut ws,
            )
        };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openpty が開いた番号で、ここから持つ。
        let (master, slave) = unsafe { (File::from_raw_fd(m), OwnedFd::from_raw_fd(s)) };
        for fd in [m, s] {
            // SAFETY: 開いている番号。子に残さないようにする。
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
        let mut c = Command::new(program);
        c.args(args)
            .stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave.try_clone()?);
        if let Some(d) = cwd {
            c.current_dir(d);
        }
        for (k, v) in env {
            if v.is_empty() {
                c.env_remove(k);
            } else {
                c.env(k, v);
            }
        }
        // SAFETY: 呼ぶのは、fork の後に呼んでよい関数だけ。
        unsafe {
            c.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = c.spawn()?;
        let output = Arc::new((Mutex::new(Output::default()), Condvar::new()));
        let (o2, mut from) = (output.clone(), master.try_clone()?);
        std::thread::Builder::new()
            .name("pty-output".into())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    let n = from.read(&mut buf).unwrap_or(0);
                    let (m, cv) = &*o2;
                    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
                    g.bytes.extend_from_slice(&buf[..n]);
                    g.closed = n == 0;
                    cv.notify_all();
                    if n == 0 {
                        break;
                    }
                }
            })?;
        Ok(Pty {
            child: Mutex::new(child),
            master,
            slave: Some(slave),
            output,
        })
    }

    fn child(&self) -> std::sync::MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn out(&self) -> std::sync::MutexGuard<'_, Output> {
        self.output.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 子のプロセス番号。
    pub fn pid(&self) -> u32 {
        self.child().id()
    }

    /// 子へ入力を送る。
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.master.write_all(bytes)
    }

    /// これまでに受け取った出力の写し。
    pub fn output(&self) -> Vec<u8> {
        self.out().bytes.clone()
    }

    /// 受け取った出力のうち、`from` バイト目からの写し。
    pub fn output_from(&self, from: usize) -> Vec<u8> {
        self.out()
            .bytes
            .get(from..)
            .map(<[u8]>::to_vec)
            .unwrap_or_default()
    }

    /// 受け取った出力の長さ。
    pub fn output_len(&self) -> usize {
        self.out().bytes.len()
    }

    /// 出力の長さが `len` を超えるか、`timeout` たつまで待つ。
    pub fn wait_output(&self, len: usize, timeout: Duration) {
        let _ = self
            .output
            .1
            .wait_timeout_while(self.out(), timeout, |o| o.bytes.len() <= len && !o.closed);
    }

    /// 疑似端末の大きさを変える。
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = size(cols, rows);
        // SAFETY: 開いている番号と、呼び出しの間生きている大きさ。
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &raw const ws) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// 終わるまで待つ。終わればその終了コード (シグナルで止まったら 128 + 番号)。
    pub fn wait(&self, timeout: Duration) -> Option<u32> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(Some(s)) = self.child().try_wait() {
                let code = s.code().or_else(|| s.signal().map(|n| 128 + n));
                return Some(code.unwrap_or(-1) as u32);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// 強制終了する (異常終了の試験)。
    pub fn kill(&self) {
        let _ = self.child().kill();
    }

    /// 端末のウィンドウを閉じたときと同じ通知 (SIGHUP) を送る。
    pub fn close_console(&mut self) {
        if let Ok(pid) = libc::pid_t::try_from(self.pid())
            && self.wait(Duration::ZERO).is_none()
        {
            // SAFETY: 自分で起こし、まだ終わりを受け取っていない子にだけ送る。
            unsafe { libc::kill(pid, libc::SIGHUP) };
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if self.wait(Duration::ZERO).is_none() {
            self.kill();
            let _ = self.child().wait();
        }
        self.slave = None;
    }
}

//! 疑似コンソール (ConPTY) で子プロセスを動かす。試験のためだけに使う (機能 `pty`)。
//!
//! 端末の側に立って、子に VT の入力を送り、子の画面の出力 (conhost が描き直した VT の列) を受け取る。

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;

use super::wide;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION,
    STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

/// 受け取った出力。
#[derive(Debug, Default)]
struct Output {
    bytes: Vec<u8>,
    closed: bool,
}

/// 疑似コンソールで動く子プロセス。
#[derive(Debug)]
pub struct Pty {
    hpc: HPCON,
    process: HANDLE,
    pid: u32,
    input: Option<File>,
    output: Arc<(Mutex<Output>, Condvar)>,
}

// SAFETY: ハンドルはどのスレッドから使ってもよい。
unsafe impl Send for Pty {}

impl Pty {
    /// `program` を引数 `args` で、`cols` × `rows` の疑似コンソールで起動する。
    /// `env` は今の環境に足す (同じ名前なら置き換える)。
    pub fn spawn(
        program: &Path,
        args: &[&OsStr],
        cwd: Option<&Path>,
        env: &[(&str, &OsStr)],
        cols: u16,
        rows: u16,
    ) -> io::Result<Pty> {
        // 管: 子の入力 (こちらが書く) と、子の出力 (こちらが読む)
        let (mut in_read, mut in_write, mut out_read, mut out_write) = (
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        // SAFETY: 4つのハンドルの置き場所を渡す。
        unsafe {
            if CreatePipe(&mut in_read, &mut in_write, std::ptr::null(), 0) == 0
                || CreatePipe(&mut out_read, &mut out_write, std::ptr::null(), 0) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let mut hpc: HPCON = 0;
        let size = COORD {
            X: cols as i16,
            Y: rows as i16,
        };
        // SAFETY: 管の読み口と書き口を渡す。疑似コンソールが複製して持つ。
        let hr = unsafe { CreatePseudoConsole(size, in_read, out_write, 0, &mut hpc) };
        // SAFETY: 疑似コンソールが持ったので、こちらの分は閉じる。
        unsafe {
            CloseHandle(in_read);
            CloseHandle(out_write);
        }
        if hr < 0 {
            // SAFETY: 作った管を閉じる。
            unsafe {
                CloseHandle(in_write);
                CloseHandle(out_read);
            }
            return Err(io::Error::other(format!("CreatePseudoConsole: {hr:#x}")));
        }

        // 属性の一覧に疑似コンソールを入れる
        let mut attr_size = 0usize;
        // SAFETY: 大きさを問い合わせる呼び出し (失敗が正常)。
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut attr_size) };
        let mut attr_buf = vec![0u8; attr_size];
        let attrs = attr_buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
        // SAFETY: 問い合わせた大きさの領域を渡す。
        if unsafe { InitializeProcThreadAttributeList(attrs, 1, 0, &mut attr_size) } == 0 {
            // SAFETY: 作った疑似コンソールと管を閉じる。
            unsafe {
                ClosePseudoConsole(hpc);
                CloseHandle(in_write);
                CloseHandle(out_read);
            }
            return Err(io::Error::last_os_error());
        }
        // SAFETY: 値は疑似コンソールのハンドルそのもの (ポインタの大きさ)。
        let ok = unsafe {
            UpdateProcThreadAttribute(
                attrs,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                hpc as *const core::ffi::c_void,
                std::mem::size_of::<HPCON>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        let result = if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Self::create_process(program, args, cwd, env, attrs)
        };
        // SAFETY: 初期化した一覧を片付ける。
        unsafe { DeleteProcThreadAttributeList(attrs) };
        let (process, pid) = match result {
            Ok(v) => v,
            Err(e) => {
                // SAFETY: 作った疑似コンソールと管を閉じる。
                unsafe {
                    ClosePseudoConsole(hpc);
                    CloseHandle(in_write);
                    CloseHandle(out_read);
                }
                return Err(e);
            }
        };

        // SAFETY: 管の書き口と読み口は、ここから File が持つ。
        let input = unsafe { File::from_raw_handle(in_write) };
        // SAFETY: 同上。
        let mut out_file = unsafe { File::from_raw_handle(out_read) };
        let output = Arc::new((Mutex::new(Output::default()), Condvar::new()));
        let o2 = output.clone();
        std::thread::Builder::new()
            .name("pty-output".into())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    let n = out_file.read(&mut buf).unwrap_or(0);
                    let (m, cv) = &*o2;
                    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
                    if n == 0 {
                        g.closed = true;
                        cv.notify_all();
                        break;
                    }
                    g.bytes.extend_from_slice(&buf[..n]);
                    cv.notify_all();
                }
            })?;
        Ok(Pty {
            hpc,
            process,
            pid,
            input: Some(input),
            output,
        })
    }

    fn create_process(
        program: &Path,
        args: &[&OsStr],
        cwd: Option<&Path>,
        env: &[(&str, &OsStr)],
        attrs: LPPROC_THREAD_ATTRIBUTE_LIST,
    ) -> io::Result<(HANDLE, u32)> {
        let mut cmd = format!("\"{}\"", program.display());
        for a in args {
            cmd.push_str(" \"");
            cmd.push_str(&a.to_string_lossy());
            cmd.push('"');
        }
        let mut cmd_w = wide(OsStr::new(&cmd));
        // 環境: 今の環境に足して、UTF-16 の「名前=値\0…\0」の並びにする
        let mut vars: Vec<(String, std::ffi::OsString)> = std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v)))
            .filter(|(k, _)| !env.iter().any(|(n, _)| n.eq_ignore_ascii_case(k)))
            .collect();
        for (n, v) in env {
            vars.push(((*n).to_owned(), (*v).to_owned()));
        }
        vars.sort_by_key(|(k, _)| k.to_ascii_uppercase());
        let mut env_block: Vec<u16> = Vec::new();
        for (k, v) in &vars {
            let mut s = std::ffi::OsString::from(k);
            s.push("=");
            s.push(v);
            env_block.extend(s.encode_wide());
            env_block.push(0);
        }
        env_block.push(0);
        let cwd_w = cwd.map(|c| wide(c.as_os_str()));
        // SAFETY: STARTUPINFOEXW は全部 0 で始めてよい構造体。
        let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.lpAttributeList = attrs;
        // SAFETY: 同上。
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: 文字列はどれも 0 で終わり、呼び出しの間だけ使われる。
        let ok = unsafe {
            CreateProcessW(
                std::ptr::null(),
                cmd_w.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                env_block.as_ptr() as *const core::ffi::c_void,
                cwd_w.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                &si.StartupInfo,
                &mut pi,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: スレッドのハンドルは使わない。
        unsafe { CloseHandle(pi.hThread) };
        Ok((pi.hProcess, pi.dwProcessId))
    }

    /// 子のプロセス番号。
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// 子へ入力を送る (端末から届く VT の列)。
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self.input.as_mut() {
            Some(f) => {
                f.write_all(bytes)?;
                f.flush()
            }
            None => Err(io::Error::other("入力は閉じた")),
        }
    }

    /// これまでに受け取った出力の写し。
    pub fn output(&self) -> Vec<u8> {
        let (m, _) = &*self.output;
        m.lock().unwrap_or_else(|e| e.into_inner()).bytes.clone()
    }

    /// 受け取った出力のうち、`from` バイト目からの写し。
    pub fn output_from(&self, from: usize) -> Vec<u8> {
        let (m, _) = &*self.output;
        let g = m.lock().unwrap_or_else(|e| e.into_inner());
        g.bytes.get(from..).map(<[u8]>::to_vec).unwrap_or_default()
    }

    /// 受け取った出力の長さ。
    pub fn output_len(&self) -> usize {
        let (m, _) = &*self.output;
        m.lock().unwrap_or_else(|e| e.into_inner()).bytes.len()
    }

    /// 出力の長さが `len` を超えるか、`timeout` たつまで待つ。
    pub fn wait_output(&self, len: usize, timeout: Duration) {
        let (m, cv) = &*self.output;
        let deadline = Instant::now() + timeout;
        let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
        while g.bytes.len() <= len && !g.closed {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            g = cv
                .wait_timeout(g, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// 疑似コンソールの大きさを変える。
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let size = COORD {
            X: cols as i16,
            Y: rows as i16,
        };
        // SAFETY: 持っている疑似コンソールのハンドル。
        let hr = unsafe { ResizePseudoConsole(self.hpc, size) };
        if hr < 0 {
            return Err(io::Error::other(format!("ResizePseudoConsole: {hr:#x}")));
        }
        Ok(())
    }

    /// 終わるまで待つ。終わればその終了コード。
    pub fn wait(&self, timeout: Duration) -> Option<u32> {
        let ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: 持っているプロセスのハンドル。
        if unsafe { WaitForSingleObject(self.process, ms) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        // SAFETY: 同上。
        unsafe { GetExitCodeProcess(self.process, &mut code) };
        Some(code)
    }

    /// 強制終了する (異常終了の試験)。
    pub fn kill(&self) {
        // SAFETY: 持っているプロセスのハンドル。
        unsafe { TerminateProcess(self.process, 99) };
    }

    /// 疑似コンソールを閉じる (端末のウィンドウを閉じるのと同じ。子には閉じる通知が届く)。
    pub fn close_console(&mut self) {
        if self.hpc != 0 {
            // SAFETY: 持っている疑似コンソールのハンドル。一度だけ閉じる。
            unsafe { ClosePseudoConsole(self.hpc) };
            self.hpc = 0;
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if self.wait(Duration::ZERO).is_none() {
            self.kill();
        }
        self.input = None;
        self.close_console();
        // SAFETY: 持っているプロセスのハンドルを一度だけ閉じる。
        unsafe { CloseHandle(self.process) };
    }
}

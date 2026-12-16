//! Windows のコンソール (06 §4)。VT の入力を自前で解釈する (ADR-0034)。

use std::io;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, WriteFile,
};
use windows_sys::Win32::System::Console::{
    CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, DISABLE_NEWLINE_AUTO_RETURN, ENABLE_EXTENDED_FLAGS,
    ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
    ENABLE_WINDOW_INPUT, GetConsoleCP, GetConsoleMode, GetConsoleOutputCP,
    GetConsoleScreenBufferInfo, GetStdHandle, INPUT_RECORD, KEY_EVENT, ReadConsoleInputW,
    STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCP, SetConsoleMode, SetConsoleOutputCP,
    WINDOW_BUFFER_SIZE_EVENT,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;

use crate::terminal::{ENTER_SEQ, LEAVE_SEQ, TermEvent, TermInput, Terminal};
use crate::vt::VtParser;

/// ESC の後に続きを待つ時間。
const ESC_WAIT: Duration = Duration::from_millis(30);

#[derive(Debug, Clone, Copy)]
struct Saved {
    in_mode: CONSOLE_MODE,
    out_mode: CONSOLE_MODE,
    in_cp: u32,
    out_cp: u32,
}

/// Windows のコンソール。
#[derive(Debug)]
pub(crate) struct WinTerminal {
    input: isize,
    output: isize,
    saved: Option<Saved>,
    taken: bool,
}

/// 標準の入出力のハンドル。コンソールでなければ (リダイレクトや、引き継ぎのない子プロセス)、
/// 付いているコンソールを `CONIN$` / `CONOUT$` で開き直す。
fn std_handle(which: u32) -> io::Result<HANDLE> {
    // SAFETY: GetStdHandle は引数を読むだけ。
    let h = unsafe { GetStdHandle(which) };
    if !h.is_null() && h != INVALID_HANDLE_VALUE && get_mode(h).is_ok() {
        return Ok(h);
    }
    let name = if which == STD_INPUT_HANDLE {
        "CONIN$"
    } else {
        "CONOUT$"
    };
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: 名前は 0 で終わる。ほかの引数は値だけ。開いたハンドルはプロセスの終わりまで使う。
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(io::Error::other("no console"));
    }
    Ok(h)
}

fn get_mode(h: HANDLE) -> io::Result<CONSOLE_MODE> {
    let mut m: CONSOLE_MODE = 0;
    // SAFETY: h はコンソールのハンドル。m は呼び出しの間だけ書かれる。
    if unsafe { GetConsoleMode(h, &mut m) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(m)
}

fn set_mode(h: HANDLE, m: CONSOLE_MODE) -> io::Result<()> {
    // SAFETY: h はコンソールのハンドル。
    if unsafe { SetConsoleMode(h, m) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn window_size(out: HANDLE) -> io::Result<(u16, u16)> {
    let mut info: CONSOLE_SCREEN_BUFFER_INFO = Default::default();
    // SAFETY: out はコンソールの出力のハンドル。info は呼び出しの間だけ書かれる。
    if unsafe { GetConsoleScreenBufferInfo(out, &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let w = info.srWindow.Right - info.srWindow.Left + 1;
    let h = info.srWindow.Bottom - info.srWindow.Top + 1;
    Ok((w.max(1) as u16, h.max(1) as u16))
}

impl WinTerminal {
    /// モードを記録してから設定する (06 §4.1)。
    pub(crate) fn open() -> io::Result<Self> {
        let input = std_handle(STD_INPUT_HANDLE)?;
        let output = std_handle(STD_OUTPUT_HANDLE)?;
        let saved = Saved {
            in_mode: get_mode(input)?,
            out_mode: get_mode(output)?,
            // SAFETY: 引数のない問い合わせ。
            in_cp: unsafe { GetConsoleCP() },
            // SAFETY: 引数のない問い合わせ。
            out_cp: unsafe { GetConsoleOutputCP() },
        };
        let mut t = Self {
            input: input as isize,
            output: output as isize,
            saved: Some(saved),
            taken: false,
        };
        // Ctrl+C はキーとして受け取る (ENABLE_PROCESSED_INPUT を外す)。行の入力とエコーも外す。
        // 簡易編集モードを外し、マウスを端末の VT の列で受け取る。
        set_mode(
            input,
            ENABLE_VIRTUAL_TERMINAL_INPUT | ENABLE_WINDOW_INPUT | ENABLE_EXTENDED_FLAGS,
        )?;
        set_mode(
            output,
            ENABLE_PROCESSED_OUTPUT
                | ENABLE_VIRTUAL_TERMINAL_PROCESSING
                | DISABLE_NEWLINE_AUTO_RETURN,
        )
        .or_else(|_| {
            set_mode(
                output,
                ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            )
        })?;
        // SAFETY: コードページの設定。失敗しても続ける。
        unsafe {
            SetConsoleOutputCP(65001);
            SetConsoleCP(65001);
        }
        t.write_all(ENTER_SEQ.as_bytes())?;
        Ok(t)
    }
}

impl Terminal for WinTerminal {
    fn size(&self) -> io::Result<(u16, u16)> {
        window_size(self.output as HANDLE)
    }

    fn take_input(&mut self) -> Option<Box<dyn TermInput>> {
        if self.taken {
            return None;
        }
        self.taken = true;
        Some(Box::new(WinInput {
            input: self.input,
            output: self.output,
            parser: VtParser::new(),
            high: None,
        }))
    }

    fn write_all(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        // 標準出力がリダイレクトされていても、コンソールへ書く
        while !bytes.is_empty() {
            let chunk = bytes.len().min(1 << 20);
            let mut written = 0u32;
            // SAFETY: output はコンソールの出力のハンドル。bytes の長さまでを読ませる。
            let ok = unsafe {
                WriteFile(
                    self.output as HANDLE,
                    bytes.as_ptr(),
                    chunk as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            if written == 0 {
                return Err(io::Error::from(io::ErrorKind::WriteZero));
            }
            bytes = &bytes[written as usize..];
        }
        Ok(())
    }

    fn restore(&mut self) {
        let Some(s) = self.saved.take() else {
            return;
        };
        let _ = self.write_all(LEAVE_SEQ.as_bytes());
        let _ = set_mode(self.input as HANDLE, s.in_mode);
        let _ = set_mode(self.output as HANDLE, s.out_mode);
        // SAFETY: 記録したコードページへ戻す。
        unsafe {
            SetConsoleOutputCP(s.out_cp);
            SetConsoleCP(s.in_cp);
        }
    }

    fn is_supported_terminal(&self) -> bool {
        // 疑似コンソール (ConPTY) の上で動く端末 (Windows Terminal など) では、コンソールの
        // ウィンドウは見えない疑似のもので、クラス名が違う。従来のコンソールだけを外す (ADR-0025)
        std::env::var_os("WT_SESSION").is_some() || !is_legacy_console_window()
    }
}

/// コンソールのウィンドウが従来のコンソール (conhost) のものか。
fn is_legacy_console_window() -> bool {
    use windows_sys::Win32::System::Console::GetConsoleWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;
    // SAFETY: 引数のない問い合わせ。
    let hwnd = unsafe { GetConsoleWindow() };
    if hwnd.is_null() {
        return false;
    }
    let mut buf = [0u16; 64];
    // SAFETY: hwnd はコンソールのウィンドウ。buf の長さを渡し、書かれた長さだけを読む。
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    let name = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    name == "ConsoleWindowClass"
}

impl Drop for WinTerminal {
    fn drop(&mut self) {
        self.restore();
    }
}

/// 入力の読み手。
#[derive(Debug)]
struct WinInput {
    input: isize,
    output: isize,
    parser: VtParser,
    high: Option<u16>,
}

impl WinInput {
    /// 待って、届いたレコードを読む。届かなければ偽。
    fn read_records(&mut self, timeout: Duration, out: &mut Vec<TermEvent>) -> io::Result<bool> {
        let h = self.input as HANDLE;
        let ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: h はコンソールの入力のハンドル。
        let w = unsafe { WaitForSingleObject(h, ms) };
        if w != WAIT_OBJECT_0 {
            return Ok(false);
        }
        let mut recs: [INPUT_RECORD; 128] = [Default::default(); 128];
        let mut n = 0u32;
        // SAFETY: recs の長さを正しく渡している。n は呼び出しの間だけ書かれる。
        if unsafe { ReadConsoleInputW(h, recs.as_mut_ptr(), recs.len() as u32, &mut n) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut units: Vec<u16> = Vec::new();
        let mut resized = false;
        for r in &recs[..n as usize] {
            match u32::from(r.EventType) {
                KEY_EVENT => {
                    // SAFETY: EventType が KEY_EVENT なので KeyEvent が有効。
                    let k = unsafe { r.Event.KeyEvent };
                    if k.bKeyDown == 0 {
                        continue;
                    }
                    // SAFETY: VT の入力では文字は UnicodeChar に入る。
                    let c = unsafe { k.uChar.UnicodeChar };
                    if c == 0 {
                        continue;
                    }
                    for _ in 0..k.wRepeatCount.max(1) {
                        units.push(c);
                    }
                }
                WINDOW_BUFFER_SIZE_EVENT => resized = true,
                _ => {}
            }
        }
        if !units.is_empty() {
            let s = self.decode(&units);
            self.parser.feed(&s, out);
        }
        if resized && let Ok((w, h)) = window_size(self.output as HANDLE) {
            out.push(TermEvent::Resize(w, h));
        }
        Ok(true)
    }

    /// UTF-16 を文字列にする。塊の境目で切れたサロゲートは持ち越す。
    fn decode(&mut self, units: &[u16]) -> String {
        let mut v: Vec<u16> = Vec::with_capacity(units.len() + 1);
        if let Some(h) = self.high.take() {
            v.push(h);
        }
        v.extend_from_slice(units);
        if let Some(&last) = v.last()
            && (0xD800..0xDC00).contains(&last)
        {
            self.high = v.pop();
        }
        String::from_utf16_lossy(&v)
    }
}

// SAFETY: コンソールのハンドルはスレッドをまたいで使ってよい。値として持つだけ。
unsafe impl Send for WinInput {}

impl TermInput for WinInput {
    fn read(&mut self, timeout: Duration) -> io::Result<Vec<TermEvent>> {
        let mut out = Vec::new();
        let start = Instant::now();
        let mut wait = timeout;
        loop {
            let got = self.read_records(wait, &mut out)?;
            if self.parser.pending() {
                // ESC の続きを少しだけ待つ
                if !self.read_records(ESC_WAIT, &mut out)? {
                    self.parser.flush(&mut out);
                }
            }
            if !out.is_empty() || !got {
                return Ok(out);
            }
            wait = timeout.saturating_sub(start.elapsed());
            if wait.is_zero() {
                return Ok(out);
            }
        }
    }
}

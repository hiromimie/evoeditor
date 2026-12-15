//! プロセスの識別と、終了の通知 (06 §6.2、04 §6)。

use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, STILL_ACTIVE};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::core::BOOL;

fn creation_time(h: windows_sys::Win32::Foundation::HANDLE) -> Option<u64> {
    let mut c = FILETIME::default();
    let mut e = FILETIME::default();
    let mut k = FILETIME::default();
    let mut u = FILETIME::default();
    // SAFETY: h はプロセスのハンドル。4つの FILETIME は呼び出しの間だけ書かれる。
    if unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) } == 0 {
        return None;
    }
    Some((u64::from(c.dwHighDateTime) << 32) | u64::from(c.dwLowDateTime))
}

pub(crate) fn current() -> (u32, u64) {
    // SAFETY: 引数のない問い合わせ。疑似ハンドルは閉じなくてよい。
    let (pid, h) = unsafe { (GetCurrentProcessId(), GetCurrentProcess()) };
    (pid, creation_time(h).unwrap_or(0))
}

pub(crate) fn is_alive(pid: u32, created: u64) -> bool {
    // SAFETY: 問い合わせだけの権限で開き、必ず閉じる。
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let running = GetExitCodeProcess(h, &mut code) != 0 && code == STILL_ACTIVE as u32;
        let same = creation_time(h) == Some(created);
        CloseHandle(h);
        running && same
    }
}

static HANDLER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

unsafe extern "system" fn on_ctrl(kind: u32) -> BOOL {
    match kind {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => 1,
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => {
            if let Some(f) = HANDLER.get() {
                f();
            }
            0
        }
        _ => 0,
    }
}

pub(crate) fn set_close_handler(f: Box<dyn Fn() + Send + Sync>) -> bool {
    if HANDLER.set(f).is_err() {
        return false;
    }
    // SAFETY: on_ctrl は 'static な関数。
    unsafe { SetConsoleCtrlHandler(Some(on_ctrl), 1) != 0 }
}

/// (ワーキングセットの最大値、今のコミットの大きさ) をバイトで返す。
pub(crate) fn memory() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: 疑似ハンドルと、大きさを入れた構造体を渡す。構造体は呼び出しの間だけ書かれる。
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    (ok != 0).then_some((c.PeakWorkingSetSize as u64, c.PagefileUsage as u64))
}

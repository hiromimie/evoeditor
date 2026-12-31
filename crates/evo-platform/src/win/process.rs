//! プロセスの識別と、終了の通知 (06 §6.2、04 §6)。

use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::ChildExt;
use std::process::Child;
use std::sync::OnceLock;

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, STILL_ACTIVE};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::SystemInformation::{OSVERSIONINFOEXW, OSVERSIONINFOW};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, ResumeThread,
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

/// 止めたまま起こした子 (`CREATE_SUSPENDED`) を動かす。
pub(crate) fn resume(child: &Child) -> io::Result<()> {
    // SAFETY: 主スレッドのハンドルは child が持ち、呼び出しの間は閉じない。
    if unsafe { ResumeThread(child.main_thread_handle().as_raw_handle()) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(())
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

/// `wProductType` が、サーバーではない Windows (ワークステーション) を示す値。
const VER_NT_WORKSTATION: u8 = 1;

/// `Windows 11 (10.0.26100)` の形。`GetVersionExW` は互換の設定で古い版を答えることがあるので使わない。
pub(crate) fn os_version() -> Option<String> {
    let mut v = OSVERSIONINFOEXW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOEXW>() as u32,
        ..Default::default()
    };
    // SAFETY: 大きさを入れた OSVERSIONINFOEXW を渡す。この API はどちらの構造体も受ける。
    // 呼び出しの間だけ書かれる。
    if unsafe { RtlGetVersion((&raw mut v).cast::<OSVERSIONINFOW>()) } != 0 {
        return None;
    }
    let (major, minor, build) = (v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber);
    // Windows 11 も番号は 10.0 のままで、ビルドの番号で見分ける
    let name = if v.wProductType != VER_NT_WORKSTATION {
        "Windows Server"
    } else if major == 10 && build >= 22000 {
        "Windows 11"
    } else if major == 10 {
        "Windows 10"
    } else {
        "Windows"
    };
    Some(format!("{name} ({major}.{minor}.{build})"))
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

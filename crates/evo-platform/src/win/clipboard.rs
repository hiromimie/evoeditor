//! Windows のクリップボード (06 §5)。

use std::time::Duration;

use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

/// 開く。ほかのアプリ (クリップボードの履歴など、変更のたびに中身を読むもの) が開いていれば、
/// 短い間隔で 2 秒ほどやり直す。
fn open() -> bool {
    for i in 0..40u64 {
        // SAFETY: 持ち主の窓なしで開く。
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis((5 * (i + 1)).min(60)));
    }
    false
}

struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: open() に成功したときだけ作る。
        unsafe { CloseClipboard() };
    }
}

pub(crate) fn get() -> Option<String> {
    if !open() {
        return None;
    }
    let _g = Guard;
    // SAFETY: クリップボードを開いている。
    let h = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT)) };
    if h.is_null() {
        return Some(String::new());
    }
    // SAFETY: h は CF_UNICODETEXT のメモリ。ロックしている間だけ読む。
    unsafe {
        let p = GlobalLock(h) as *const u16;
        if p.is_null() {
            return None;
        }
        // ほかのアプリが終わりの 0 を付け忘れていても、渡された領域の外は読まない (06 §5)
        let units = std::slice::from_raw_parts(p, GlobalSize(h) / 2);
        let len = units.iter().position(|u| *u == 0).unwrap_or(units.len());
        let s = String::from_utf16_lossy(&units[..len]);
        GlobalUnlock(h);
        Some(s)
    }
}

pub(crate) fn set(text: &str) -> bool {
    let units = super::wide(text.as_ref());
    if !open() {
        return false;
    }
    let _g = Guard;
    // SAFETY: 確保したメモリへ units を写し、所有権をクリップボードへ渡す。失敗したら解放する。
    unsafe {
        if EmptyClipboard() == 0 {
            return false;
        }
        let mem = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if mem.is_null() {
            return false;
        }
        let p = GlobalLock(mem) as *mut u16;
        if p.is_null() {
            GlobalFree(mem);
            return false;
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
        GlobalUnlock(mem);
        if SetClipboardData(u32::from(CF_UNICODETEXT), mem as HANDLE).is_null() {
            GlobalFree(mem);
            return false;
        }
    }
    true
}

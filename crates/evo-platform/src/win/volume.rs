//! ドライブの一覧、ラベル、ごみ箱 (06 §6.7、ADR-0056)。

use std::ffi::OsString;
use std::hash::{Hash, Hasher};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, GetVolumePathNameW,
};
use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows_sys::Win32::System::WindowsProgramming::{
    DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOTE, DRIVE_REMOVABLE,
};
use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
    SHFileOperationW,
};

use super::wide;
use crate::fs::{FsError, FsErrorKind, FsResult};
use crate::volume::{Volume, VolumeKind};

fn kind_of(root_w: &[u16]) -> VolumeKind {
    // SAFETY: root_w は NUL で終わる UTF-16 の列。
    match unsafe { GetDriveTypeW(root_w.as_ptr()) } {
        DRIVE_FIXED => VolumeKind::Fixed,
        DRIVE_REMOVABLE => VolumeKind::Removable,
        DRIVE_REMOTE => VolumeKind::Network,
        DRIVE_CDROM => VolumeKind::Optical,
        DRIVE_RAMDISK => VolumeKind::Ram,
        _ => VolumeKind::Unknown,
    }
}

pub(crate) fn list() -> Vec<Volume> {
    // SAFETY: 引数のない呼び出し。
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = char::from(b'A' + i as u8);
        let root = format!("{letter}:\\");
        let kind = kind_of(&wide(root.as_ref()));
        out.push(Volume {
            root: PathBuf::from(root),
            kind,
        });
    }
    out
}

/// 中身のないドライブでエラーの窓を出さないようにして呼ぶ。
fn quiet<T>(f: impl FnOnce() -> T) -> T {
    let mut old = 0u32;
    // SAFETY: old は呼び出しの間だけ書かれる。
    unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut old) };
    let r = f();
    // SAFETY: 元の設定に戻す。
    unsafe { SetThreadErrorMode(old, std::ptr::null_mut()) };
    r
}

pub(crate) fn label(root: &Path) -> Option<String> {
    let w = wide(root.as_os_str());
    let mut name = [0u16; 261];
    let ok = quiet(|| {
        // SAFETY: name の長さを正しく渡している。使わない出力は null。
        unsafe {
            GetVolumeInformationW(
                w.as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        }
    });
    if ok == 0 {
        return None;
    }
    let n = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Some(String::from_utf16_lossy(&name[..n]))
}

/// パスのボリュームの一番上 (`C:\` など)。
fn volume_root(path: &Path) -> Option<Vec<u16>> {
    let abs = std::path::absolute(path).ok()?;
    let w = wide(abs.as_os_str());
    let mut buf = [0u16; 1024];
    // SAFETY: w は NUL で終わる。buf の長さを正しく渡している。
    let ok =
        quiet(|| unsafe { GetVolumePathNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) });
    if ok == 0 {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let mut v = buf[..n].to_vec();
    v.push(0);
    Some(v)
}

pub(crate) fn can_trash(path: &Path) -> bool {
    volume_root(path).is_some_and(|r| kind_of(&r) == VolumeKind::Fixed)
}

pub(crate) fn volume_id(path: &Path) -> Option<u64> {
    let r = volume_root(path)?;
    let s = OsString::from_wide(&r[..r.len() - 1])
        .to_string_lossy()
        .to_lowercase();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    Some(h.finish())
}

pub(crate) fn trash(path: &Path) -> FsResult<()> {
    // SHFileOperationW は `\\?\` の形を受けないので、普通の絶対パスで渡す。
    // 列は NUL を2つ続けて終える。
    let abs = std::path::absolute(path)?;
    let mut from = wide(abs.as_os_str());
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: op の各ポインタは呼び出しの間有効 (from は NUL を2つで終わる)。
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted != 0 {
        return Err(FsError {
            kind: FsErrorKind::Other,
            code: Some(r),
            message: format!("SHFileOperationW: {r:#x}"),
        });
    }
    Ok(())
}

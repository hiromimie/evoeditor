//! ファイルの Win32 API (06 §3)。

use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, COPY_FILE_FAIL_IF_EXISTS, CopyFileExW, CreateDirectoryW,
    EncryptFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_ENCRYPTED, FILE_ATTRIBUTE_READONLY,
    FILE_ID_INFO, FILE_REMOTE_PROTOCOL_INFO, FileIdInfo, FileRemoteProtocolInfo,
    GetFileInformationByHandle, GetFileInformationByHandleEx, GetVolumeInformationByHandleW,
    LPPROGRESS_ROUTINE_CALLBACK_REASON, MOVEFILE_COPY_ALLOWED, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MoveFileExW, PROGRESS_CANCEL, PROGRESS_CONTINUE,
    REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW,
};

use super::wide_path;
use crate::fs::{FsError, FsErrorKind, FsResult, Meta};

fn last_error() -> FsError {
    FsError::from_io(&std::io::Error::last_os_error())
}

/// ハンドルからメタデータを取る。
pub(crate) fn handle_meta(file: &std::fs::File) -> FsResult<Meta> {
    let h = file.as_raw_handle() as HANDLE;
    let mut info: BY_HANDLE_FILE_INFORMATION = Default::default();
    // SAFETY: h は file が持つ有効なハンドル。info は呼び出しの間だけ書かれる。
    if unsafe { GetFileInformationByHandle(h, &mut info) } == 0 {
        return Err(last_error());
    }
    let (fs_name, remote) = volume_fs_name(h);
    let coarse = matches!(
        fs_name.as_str(),
        "FAT" | "FAT32" | "exFAT" | "FAT12" | "FAT16"
    );
    let reliable_id = !remote && matches!(fs_name.as_str(), "NTFS" | "ReFS");
    let file_id = if reliable_id {
        let mut id: FILE_ID_INFO = Default::default();
        // SAFETY: id の大きさを正しく渡している。h は有効。
        let ok = unsafe {
            GetFileInformationByHandleEx(
                h,
                FileIdInfo,
                (&raw mut id).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if ok != 0 {
            Some((
                id.VolumeSerialNumber,
                u128::from_le_bytes(id.FileId.Identifier),
            ))
        } else {
            let idx = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
            Some((u64::from(info.dwVolumeSerialNumber), u128::from(idx)))
        }
    } else {
        None
    };
    let modified = (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
        | u64::from(info.ftLastWriteTime.dwLowDateTime);
    Ok(Meta {
        size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        modified: Some(modified),
        file_id,
        links: info.nNumberOfLinks,
        readonly: info.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0,
        is_dir: info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0,
        encrypted: info.dwFileAttributes & FILE_ATTRIBUTE_ENCRYPTED != 0,
        coarse_time: coarse,
    })
}

/// ファイルシステムの名前と、リモートか。
fn volume_fs_name(h: HANDLE) -> (String, bool) {
    let mut name = [0u16; 64];
    let mut serial = 0u32;
    let mut maxlen = 0u32;
    let mut flags = 0u32;
    // SAFETY: バッファの長さを正しく渡している。h は有効。
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            h,
            std::ptr::null_mut(),
            0,
            &mut serial,
            &mut maxlen,
            &mut flags,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if ok == 0 {
        return (String::new(), true);
    }
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let mut remote: FILE_REMOTE_PROTOCOL_INFO = Default::default();
    // SAFETY: remote の大きさを正しく渡している。ローカルのファイルでは失敗する。
    let is_remote = unsafe {
        GetFileInformationByHandleEx(
            h,
            FileRemoteProtocolInfo,
            (&raw mut remote).cast(),
            size_of::<FILE_REMOTE_PROTOCOL_INFO>() as u32,
        )
    } != 0;
    (String::from_utf16_lossy(&name[..len]), is_remote)
}

/// `ReplaceFileW`。バックアップ名を必ず渡す (04 §5.1 の手順 5)。
pub(crate) fn replace_file(target: &Path, replacement: &Path, backup: &Path) -> FsResult<()> {
    let t = wide_path(target);
    let r = wide_path(replacement);
    let b = wide_path(backup);
    // SAFETY: 3つのパスは NUL で終わる UTF-16 で、呼び出しの間生きている。
    let ok = unsafe {
        ReplaceFileW(
            t.as_ptr(),
            r.as_ptr(),
            b.as_ptr(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 { Err(last_error()) } else { Ok(()) }
}

/// `MoveFileExW`。
pub(crate) fn move_file(from: &Path, to: &Path, overwrite: bool) -> FsResult<()> {
    let f = wide_path(from);
    let t = wide_path(to);
    let mut flags = MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH;
    if overwrite {
        flags |= MOVEFILE_REPLACE_EXISTING;
    }
    // SAFETY: パスは NUL で終わる UTF-16 で、呼び出しの間生きている。
    let ok = unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), flags) };
    if ok == 0 { Err(last_error()) } else { Ok(()) }
}

/// `copy_file` の通知に渡すもの。
struct CopyWatch<'a> {
    progress: &'a mut dyn FnMut(u64) -> bool,
    stopped: bool,
}

/// `CopyFileExW` の通知。
unsafe extern "system" fn copy_step(
    _total: i64,
    done: i64,
    _stream_size: i64,
    _stream_done: i64,
    _stream: u32,
    _reason: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _source: HANDLE,
    _dest: HANDLE,
    data: *const c_void,
) -> u32 {
    // SAFETY: data は copy_file が渡した CopyWatch で、CopyFileExW が戻るまで生きている。
    // 通知は CopyFileExW を呼んだスレッドで1つずつ来るので、同時に借りることはない。
    let watch = unsafe { &mut *data.cast_mut().cast::<CopyWatch<'_>>() };
    // 落ちたまま OS の関数を越えないよう、ここで止める
    let go = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        (watch.progress)(done.max(0) as u64)
    }))
    .unwrap_or(false);
    if go {
        PROGRESS_CONTINUE
    } else {
        watch.stopped = true;
        PROGRESS_CANCEL
    }
}

/// 進み具合を知らせながらコピーする (`CopyFileExW`)。やめると、OS が書きかけを消す。
pub(crate) fn copy_file(
    from: &Path,
    to: &Path,
    progress: &mut dyn FnMut(u64) -> bool,
) -> FsResult<()> {
    let f = wide_path(from);
    let t = wide_path(to);
    let mut watch = CopyWatch {
        progress,
        stopped: false,
    };
    // SAFETY: パスは NUL で終わる UTF-16。watch は呼び出しの間生きていて、copy_step だけが使う。
    let ok = unsafe {
        CopyFileExW(
            f.as_ptr(),
            t.as_ptr(),
            Some(copy_step),
            (&raw mut watch).cast_const().cast(),
            std::ptr::null_mut(),
            COPY_FILE_FAIL_IF_EXISTS,
        )
    };
    if ok != 0 {
        Ok(())
    } else if watch.stopped {
        Err(FsError::new(FsErrorKind::Cancelled))
    } else {
        Err(last_error())
    }
}

/// フォルダを作る。`private` なら継承を切り、本人だけが使える DACL にする (ADR-0030)。
pub(crate) fn create_dir(path: &Path, private: bool) -> FsResult<()> {
    let p = wide_path(path);
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    if private {
        // 保護した DACL: 所有者 (OW) と SYSTEM だけに、フォルダとファイルへ継承する全権
        let sddl: Vec<u16> = "D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: sddl は NUL で終わる。sd は成功したら LocalFree で解放する。
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(last_error());
        }
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    // SAFETY: p は NUL で終わる。sa と sd は呼び出しの間生きている。
    let ok = unsafe { CreateDirectoryW(p.as_ptr(), if private { &sa } else { std::ptr::null() }) };
    let err = if ok == 0 { Some(last_error()) } else { None };
    if !sd.is_null() {
        // SAFETY: sd は ConvertStringSecurityDescriptorToSecurityDescriptorW が確保した。
        unsafe { LocalFree(sd as HLOCAL) };
    }
    match err {
        Some(e) if e.kind == crate::fs::FsErrorKind::Exists => Ok(()),
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// EFS で暗号化する。
pub(crate) fn encrypt(path: &Path) -> FsResult<()> {
    let p = wide_path(path);
    // SAFETY: p は NUL で終わる。
    let ok = unsafe { EncryptFileW(p.as_ptr()) };
    if ok == 0 { Err(last_error()) } else { Ok(()) }
}

/// ローカルの固定ドライブ (または RAM ディスク) の上のパスか (監視できる場所。04 §5.6)。
/// UNC のパス (ネットワーク、WSL) と、ネットワーク、取り外せる、CD のドライブは偽。
pub(crate) fn local_fixed_drive(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    // GetDriveTypeW の値 (WindowsProgramming の DRIVE_FIXED、DRIVE_RAMDISK)
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_RAMDISK: u32 = 6;
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let letter = match abs.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(l) | Prefix::VerbatimDisk(l) => l,
            _ => return false,
        },
        _ => return false,
    };
    let root = super::wide(std::ffi::OsStr::new(&format!("{}:\\", letter as char)));
    // SAFETY: root は NUL で終わる UTF-16 の列で、呼び出しの間は生きている。
    let t = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) };
    t == DRIVE_FIXED || t == DRIVE_RAMDISK
}

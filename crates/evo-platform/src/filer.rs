//! ファイラーとしてのツリーの OS 連携 (v0.6.5。05 §2.7.1、ADR-0084)。
//!
//! OS のファイラーで示す、既定のアプリで開く、ファイルの詳しい情報、地方時の差。
//! 実行ファイルとスクリプトは開かない。

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// 開かずに断る拡張子 (小文字、`.` なし)。どの OS でも断る。
const LAUNCHABLE: &[&str] = &[
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "msi",
    "msp",
    "msc",
    "scr",
    "cpl",
    "lnk",
    "url",
    "hta",
    "jar",
    "reg",
    "pif",
    "application",
    "appref-ms",
    "sh",
    "command",
    "desktop",
    "app",
    "appimage",
    "run",
    // macOS: 端末やほかのアプリの中で動くもの、別の場所を開くもの
    "tool",
    "terminal",
    "workflow",
    "action",
    "scpt",
    "scptd",
    "pkg",
    "mpkg",
    "prefpane",
    "webloc",
    "inetloc",
    "fileloc",
];

/// 画面のある環境か (OS のファイラーやアプリを出せるか)。SSH の中は偽。
/// Linux などは `DISPLAY` か `WAYLAND_DISPLAY` がなければ偽。
pub fn has_desktop() -> bool {
    desktop_from(
        |k| std::env::var_os(k),
        cfg!(any(windows, target_os = "macos")),
    )
}

/// `has_desktop` の中身 (試験のため環境変数を渡す)。`native` は Windows か macOS。
pub fn desktop_from(get: impl Fn(&str) -> Option<OsString>, native: bool) -> bool {
    let set = |k: &str| get(k).is_some_and(|v| !v.is_empty());
    if set("SSH_CONNECTION") || set("SSH_CLIENT") || set("SSH_TTY") {
        return false;
    }
    native || set("DISPLAY") || set("WAYLAND_DISPLAY")
}

/// 実行ファイルかスクリプトか (開かずに断る)。Windows は PATHEXT の拡張子も、
/// Windows 以外は実行の属性があるファイルも含める。
pub fn is_launchable(path: &Path) -> bool {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !ext.is_empty() && LAUNCHABLE.contains(&ext.as_str()) {
        return true;
    }
    #[cfg(windows)]
    {
        if let Some(list) = std::env::var_os("PATHEXT") {
            let list = list.to_string_lossy().to_lowercase();
            if !ext.is_empty() && list.split(';').any(|x| x.trim_start_matches('.') == ext) {
                return true;
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
}

/// 既定のアプリで開く。実行ファイルとスクリプトは断る。
pub fn open_path(path: &Path) -> io::Result<()> {
    if is_launchable(path) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "executables and scripts are not opened",
        ));
    }
    imp::open(path)
}

/// OS のファイラーで、その項目を選んだ形で開く (Linux はフォルダを開く)。
pub fn reveal_path(path: &Path) -> io::Result<()> {
    imp::reveal(path)
}

/// 地方時と UTC の差 (秒)。分からなければ 0。
pub fn local_offset_secs() -> i64 {
    imp::offset()
}

/// ファイルの詳しい情報 (`tree.info`)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    /// フォルダか (リンクはたどった先で決める)
    pub is_dir: bool,
    /// 大きさ
    pub size: u64,
    /// 作った日時 (UNIX 時刻の秒)
    pub created: Option<i64>,
    /// 変えた日時 (UNIX 時刻の秒)
    pub modified: Option<i64>,
    /// 読み取り専用
    pub readonly: bool,
    /// OS の隠し属性 (名前の `.` は含めない)
    pub hidden: bool,
    /// リンクなら、その先
    pub link: Option<PathBuf>,
    /// クラウドだけにある (開くとダウンロードされる)
    pub offline: bool,
}

/// ファイルの詳しい情報を読む。
pub fn details(path: &Path) -> io::Result<Details> {
    let lmeta = std::fs::symlink_metadata(path)?;
    let link = if lmeta.file_type().is_symlink() {
        Some(std::fs::read_link(path).unwrap_or_default())
    } else {
        None
    };
    let meta = std::fs::metadata(path).unwrap_or_else(|_| lmeta.clone());
    let secs = |t: io::Result<std::time::SystemTime>| {
        t.ok()
            .map(|t| match t.duration_since(std::time::UNIX_EPOCH) {
                Ok(d) => d.as_secs() as i64,
                Err(e) => -(e.duration().as_secs() as i64),
            })
    };
    #[cfg(windows)]
    let (hidden, offline) = {
        use std::os::windows::fs::MetadataExt;
        let a = lmeta.file_attributes();
        (a & 0x2 != 0, a & (0x1000 | 0x4_0000 | 0x40_0000) != 0)
    };
    #[cfg(target_os = "macos")]
    let (hidden, offline) = crate::mac::flags(&lmeta);
    #[cfg(not(any(windows, target_os = "macos")))]
    let (hidden, offline) = (false, false);
    Ok(Details {
        is_dir: meta.is_dir(),
        size: if meta.is_dir() { 0 } else { meta.len() },
        created: secs(meta.created()),
        modified: secs(meta.modified()),
        readonly: meta.permissions().readonly(),
        hidden,
        link,
        offline,
    })
}

/// フォルダの中を数える (`tree.info`)。リンクはたどらない。`stop` が真を返したらやめる。
/// (ファイルの数、フォルダの数、合計の大きさ、上限で止めたか)。
pub fn count_dir(dir: &Path, limit: u64, stop: &dyn Fn() -> bool) -> (u64, u64, u64, bool) {
    let (mut files, mut dirs, mut bytes) = (0u64, 0u64, 0u64);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            if stop() || files + dirs >= limit {
                return (files, dirs, bytes, true);
            }
            let Ok(ft) = e.file_type() else {
                continue;
            };
            if ft.is_dir() {
                dirs += 1;
                stack.push(e.path());
            } else {
                files += 1;
                if ft.is_file() {
                    bytes += e.metadata().map_or(0, |m| m.len());
                }
            }
        }
    }
    (files, dirs, bytes, false)
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::path::Path;

    pub(super) fn open(path: &Path) -> io::Result<()> {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let verb = crate::win::wide(std::ffi::OsStr::new("open"));
        let file = crate::win::wide(path.as_os_str());
        // SAFETY: 文字列は NUL で終わる UTF-16 で、呼び出しの間生きている。親の窓はない
        let r = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if r as usize <= 32 {
            return Err(io::Error::other(format!(
                "ShellExecuteW failed ({})",
                r as usize
            )));
        }
        Ok(())
    }

    pub(super) fn reveal(path: &Path) -> io::Result<()> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        let windir = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("windir"))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "SystemRoot is not set"))?;
        let explorer = Path::new(&windir).join("explorer.exe");
        let p = path.to_string_lossy();
        if p.contains('"') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad path"));
        }
        let child = Command::new(explorer)
            .raw_arg(format!("/select,\"{p}\""))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        crate::reap(child);
        Ok(())
    }

    pub(super) fn offset() -> i64 {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
        let now = crate::fs::now_file_time();
        let utc = FILETIME {
            dwLowDateTime: now as u32,
            dwHighDateTime: (now >> 32) as u32,
        };
        let mut local = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        // SAFETY: どちらも有効な FILETIME を指す
        if unsafe { FileTimeToLocalFileTime(&utc, &mut local) } == 0 {
            return 0;
        }
        let l = (u64::from(local.dwHighDateTime) << 32) | u64::from(local.dwLowDateTime);
        (l as i64 - now as i64) / 10_000_000
    }
}

#[cfg(not(windows))]
mod imp {
    use std::ffi::OsStr;
    use std::io;
    use std::path::Path;
    use std::process::{Command, Stdio};

    fn run(program: &str, args: &[&OsStr]) -> io::Result<()> {
        let program = crate::find_program(OsStr::new(program), std::env::var_os("PATH").as_deref())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, format!("{program} not found"))
            })?;
        let child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        crate::reap(child);
        Ok(())
    }

    pub(super) fn open(path: &Path) -> io::Result<()> {
        if cfg!(target_os = "macos") {
            run("open", &[OsStr::new("--"), path.as_os_str()])
        } else {
            run("xdg-open", &[path.as_os_str()])
        }
    }

    pub(super) fn reveal(path: &Path) -> io::Result<()> {
        if cfg!(target_os = "macos") {
            run(
                "open",
                &[OsStr::new("-R"), OsStr::new("--"), path.as_os_str()],
            )
        } else {
            let dir = if path.is_dir() {
                path
            } else {
                path.parent().unwrap_or(path)
            };
            run("xdg-open", &[dir.as_os_str()])
        }
    }

    pub(super) fn offset() -> i64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()) as libc::time_t;
        // SAFETY: tm は書き込み先として有効で、localtime_r はスレッドで安全
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&now, &mut tm).is_null() {
                return 0;
            }
            tm.tm_gmtoff
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_needs_display_and_no_ssh() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(a, _)| *a == k)
                    .map(|(_, v)| OsString::from(v))
            }
        };
        assert!(desktop_from(env(&[]), true));
        assert!(!desktop_from(env(&[("SSH_CONNECTION", "1 2 3 4")]), true));
        assert!(!desktop_from(env(&[]), false));
        assert!(desktop_from(
            env(&[("WAYLAND_DISPLAY", "wayland-0")]),
            false
        ));
        assert!(!desktop_from(
            env(&[("DISPLAY", ":0"), ("SSH_CLIENT", "x")]),
            false
        ));
    }

    #[test]
    fn scripts_are_not_opened() {
        assert!(is_launchable(Path::new("a/setup.EXE")));
        assert!(is_launchable(Path::new("run.ps1")));
        assert!(is_launchable(Path::new("x.lnk")));
        assert!(!is_launchable(Path::new("no-such-dir/readme.md")));
        assert!(open_path(Path::new("evil.bat")).is_err());
    }
}

//! URL をブラウザーで開く (v0.5。リリースのページ、GitHub のサインインのページ)。
//!
//! 開くのは `https://` の URL だけ。Windows はシェルに渡し、Linux は `xdg-open` を使う。

use std::io;

/// URL を既定のブラウザーで開く。`https://` で始まらない URL は断る。
pub fn open_url(url: &str) -> io::Result<()> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_control() || c == ' ') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only https URLs can be opened",
        ));
    }
    imp(url)
}

#[cfg(windows)]
fn imp(url: &str) -> io::Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb = crate::win::wide(std::ffi::OsStr::new("open"));
    let file = crate::win::wide(std::ffi::OsStr::new(url));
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
    // 32 以下は失敗 (ShellExecuteW の決まり)
    if r as usize <= 32 {
        return Err(io::Error::other(format!(
            "ShellExecuteW failed ({})",
            r as usize
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn imp(url: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};
    let program = crate::find_program(
        std::ffi::OsStr::new(if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        }),
        std::env::var_os("PATH").as_deref(),
    )
    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no command to open a URL"))?;
    let child = Command::new(program)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    crate::reap(child);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_is_opened() {
        assert!(open_url("http://example.com").is_err());
        assert!(open_url("file:///etc/passwd").is_err());
        assert!(open_url("https://a b").is_err());
        assert!(open_url("https://a\nb").is_err());
    }
}

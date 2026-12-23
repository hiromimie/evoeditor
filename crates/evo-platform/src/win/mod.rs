//! Windows の実装。`unsafe` はこの中だけに置き、すべてに `// SAFETY:` を付ける。

pub(crate) mod clipboard;
pub(crate) mod console;
pub(crate) mod fs;
pub(crate) mod job;
pub(crate) mod process;
#[cfg(feature = "pty")]
pub mod pty;
pub(crate) mod secret;
pub(crate) mod volume;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

/// NUL で終わる UTF-16 の列。
#[expect(clippy::disallowed_methods, reason = "ここが変換の1か所")]
pub(crate) fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// API に渡すパス。長いパスを扱えるよう `\\?\` の形にする (06 §3.1)。
pub(crate) fn wide_path(p: &Path) -> Vec<u16> {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let s = abs.as_os_str().to_string_lossy();
    if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
        return wide(abs.as_os_str());
    }
    let v = if let Some(rest) = s.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{rest}")
    } else {
        format!(r"\\?\{s}")
    };
    wide(OsStr::new(&v))
}

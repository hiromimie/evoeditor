//! Windows 以外の OS の処理 (06 §9.2)。プロセス、終了の通知、クリップボード、ファイルシステム。

use std::io::{self, Write};
use std::path::Path;

// ---- プロセス ----

/// `/proc/<pid>/stat` の起動時刻 (22 番目の値。起動からのクロック数)。
#[cfg(target_os = "linux")]
fn start_time(pid: u32) -> Option<u64> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // 2 番目の値 (名前) は括弧に入り、空白や括弧を含みうるので、最後の ')' の後から数える
    let rest = &s[s.rfind(')')? + 1..];
    rest.split_ascii_whitespace().nth(19)?.parse().ok()
}

#[cfg(target_os = "macos")]
use crate::mac::start_time;

/// 起動時刻の分からない OS。
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn start_time(pid: u32) -> Option<u64> {
    (pid == std::process::id()).then_some(0)
}

/// (番号、起動時刻)。
pub(crate) fn current() -> (u32, u64) {
    let pid = std::process::id();
    (pid, start_time(pid).unwrap_or(0))
}

/// まだ動いているか。番号が再利用されていても、起動時刻が違えば偽。
pub(crate) fn is_alive(pid: u32, created: u64) -> bool {
    start_time(pid) == Some(created)
}

/// 空いたメモリを OS へ返す。
#[cfg(target_env = "gnu")]
pub(crate) fn trim_memory() {
    // SAFETY: 引数は残す量だけで、使っている領域には触れない。どのスレッドから呼んでもよい。
    unsafe {
        libc::malloc_trim(0);
    }
}

/// (常駐の最大値 VmHWM、匿名の常駐 RssAnon) をバイトで返す。Windows のワーキングセットの最大値と
/// コミットの大きさに当たる値。
pub(crate) fn memory() -> Option<(u64, u64)> {
    #[cfg(target_os = "linux")]
    {
        let s = std::fs::read_to_string("/proc/self/status").ok()?;
        let field = |name: &str| -> Option<u64> {
            let line = s.lines().find(|l| l.starts_with(name))?;
            let kb: u64 = line[name.len()..]
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse()
                .ok()?;
            Some(kb * 1024)
        };
        Some((field("VmHWM:")?, field("RssAnon:")?))
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac::memory()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// `Ubuntu 24.04 LTS (Linux 6.8.0)`、`macOS 15.5 (Darwin 24.5.0)` の形。
pub(crate) fn os_version() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok()?;
        let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let name = release
            .lines()
            .find_map(|l| l.strip_prefix("PRETTY_NAME="))
            .map(|v| v.trim_matches(['"', '\'']))
            .filter(|v| !v.is_empty())
            .unwrap_or("Linux");
        Some(format!("{name} (Linux {})", kernel.trim()))
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac::os_version()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        Some(std::env::consts::OS.to_owned())
    }
}

/// 先に何もないときだけ名前を変える。確かめてから変えるまでの間に、ほかのプロセスが作ったものを
/// 黙って置き換えないよう、できるところではカーネルに任せる (06 §9.2)。
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
        let (f, t) = (c(from)?, c(to)?);
        // SAFETY: どちらも NUL で終わる文字列で、呼び出しの間は生きている。
        let r = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD,
                f.as_ptr(),
                libc::AT_FDCWD,
                t.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        // 対応していないカーネルとファイルシステムでは、確かめてから変える
        if !matches!(
            e.raw_os_error(),
            Some(libc::ENOSYS | libc::EINVAL | libc::EPERM | libc::ENOTSUP)
        ) {
            return Err(e);
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(r) = crate::mac::rename_excl(from, to) {
        return r;
    }
    if to.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to)
}

/// プロセスグループ `pgid` の全体に SIGKILL を送る (06 §9.2。子プロセスを止める)。
pub(crate) fn kill_group(pgid: u32) {
    let Ok(pgid) = libc::pid_t::try_from(pgid) else {
        return;
    };
    if pgid <= 1 {
        return;
    }
    // SAFETY: 負の番号はプロセスグループを表す。自分で起こした子のグループにだけ送る。
    unsafe { libc::kill(-pgid, libc::SIGKILL) };
}

/// SIGHUP と SIGTERM を受けたら `f` を呼び、端末を戻して終わる (06 §9.2)。
pub(crate) fn set_close_handler(f: Box<dyn Fn() + Send + Sync>) -> bool {
    use signal_hook::consts::{SIGHUP, SIGTERM};
    let Ok(mut signals) = signal_hook::iterator::Signals::new([SIGHUP, SIGTERM]) else {
        return false;
    };
    std::thread::Builder::new()
        .name("evo-signal".into())
        .spawn(move || {
            if let Some(sig) = signals.forever().next() {
                f();
                // SIGHUP では端末はもうないが、書いても害はない
                let mut out = io::stdout();
                let _ = out.write_all(crate::terminal::LEAVE_SEQ.as_bytes());
                let _ = out.flush();
                let _ = crossterm::terminal::disable_raw_mode();
                std::process::exit(128 + sig);
            }
        })
        .is_ok()
}

// ---- クリップボード ----

/// OSC 52 で送る上限 (base64 にした後のバイト数)。多くの端末はこれより大きいものを捨てる。
const OSC52_MAX: usize = 1 << 20;

/// Linux と macOS のクリップボード。画面があれば arboard、なければ OSC 52 とエディタの中の写し
/// (06 §9.2)。macOS は、SSH の中なら手元の端末へ OSC 52 で送る (06 §9.3)。
#[derive(Default)]
pub(crate) struct Clip {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    os: Option<arboard::Clipboard>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    tried: bool,
    mem: Option<String>,
}

impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clip")
    }
}

/// OS のクリップボードを使えるか。
#[cfg(target_os = "linux")]
fn has_display() -> bool {
    ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
}

/// SSH の中では、相手の Mac ではなく手元の端末のクリップボードに入れる。
#[cfg(target_os = "macos")]
fn has_display() -> bool {
    crate::filer::has_desktop()
}

impl Clip {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn os(&mut self) -> Option<&mut arboard::Clipboard> {
        if !self.tried {
            self.tried = true;
            if has_display() {
                self.os = arboard::Clipboard::new().ok();
            }
        }
        self.os.as_mut()
    }

    pub(crate) fn get(&mut self) -> Option<String> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(c) = self.os()
            && let Ok(s) = c.get_text()
        {
            return Some(s);
        }
        self.mem.clone()
    }

    pub(crate) fn set(&mut self, text: &str) -> bool {
        self.mem = Some(text.to_owned());
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(c) = self.os()
            && c.set_text(text).is_ok()
        {
            return true;
        }
        // 画面がない (SSH など): 端末に OSC 52 で頼む。届いたかは分からないので、写しがあれば真
        let b64 = base64(text.as_bytes());
        if b64.len() <= OSC52_MAX {
            let mut out = io::stdout().lock();
            let _ = write!(out, "\u{1b}]52;c;{b64}\u{7}");
            let _ = out.flush();
        }
        true
    }
}

/// base64 (RFC 4648、パディングあり)。
pub(crate) fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= c.len() {
                out.push(T[((n >> shift) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// ---- ファイルシステム ----

/// ネットワークや利用者空間のファイルシステムか (`statfs` の種類。06 §9.2)。
pub(crate) fn is_network_fs(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: 0 で埋めた statfs は有効な値。c は NUL で終わる文字列で、呼び出しの間生きている。
        let mut s: libc::statfs = unsafe { std::mem::zeroed() };
        // SAFETY: 上のとおり。s は呼び出しの間だけ書かれる。
        if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
            return false;
        }
        #[allow(clippy::unnecessary_cast)]
        let kind = s.f_type as u64 & 0xFFFF_FFFF;
        matches!(
            kind,
            0x6969 // NFS
                | 0x517B // SMB
                | 0xFE53_4D42 // SMB2
                | 0xFF53_4D42 // CIFS
                | 0x6573_5546 // FUSE (sshfs など)
                | 0x0102_1997 // 9P (WSL の /mnt/c など)
                | 0x5346_414F // AFS
                | 0x00C3_6400 // Ceph
                | 0x7375_7245 // Coda
                | 0x564C // NCP
        )
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac::is_network_fs(path)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = path;
        false
    }
}

/// 置き換える前に、元のファイルのパーミッションと所有者を新しいファイルへ写す。
/// 所有者は変えられないことが多い (root でないとき) ので、失敗しても続ける。
pub(crate) fn copy_mode_owner(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(from)?;
    let file = std::fs::OpenOptions::new().write(true).open(to)?;
    if std::os::unix::fs::fchown(&file, Some(m.uid()), Some(m.gid())).is_err() {
        // ほかの人のファイルでも、自分のいるグループなら、グループだけは写せる
        let _ = std::os::unix::fs::fchown(&file, None, Some(m.gid()));
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac::copy_attributes(from, to);
        crate::mac::copy_created(&m, &file);
    }
    // 所有者を変えると setuid などが落ちるので、パーミッションは後で付ける
    file.set_permissions(m.permissions())
}

/// フォルダを fsync する (名前の変更を確かにディスクへ書く)。
pub(crate) fn sync_dir(path: &Path) {
    if let Some(dir) = path.parent() {
        let dir = if dir.is_empty() { Path::new(".") } else { dir };
        if let Ok(f) = std::fs::File::open(dir) {
            let _ = sync_file(&f);
        }
    }
}

/// ファイルをディスクまで書く。
pub(crate) fn sync_file(file: &std::fs::File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        crate::mac::full_sync(file)
    }
    #[cfg(not(target_os = "macos"))]
    {
        file.sync_all()
    }
}

/// 本人だけが読み書きできるようにする (ファイル 0600、フォルダ 0700)。
pub(crate) fn make_private(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if path.is_dir() { 0o700 } else { 0o600 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 先にあるものは置き換えない。
    #[test]
    fn rename_new_keeps_what_is_there() {
        let dir = std::env::temp_dir().join(format!("evo-rename-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let e = super::rename_new(&a, &b).unwrap_err();
        let kept = std::fs::read_to_string(&b).unwrap();
        let moved = super::rename_new(&a, &c);
        let new = std::fs::read_to_string(&c);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(kept, "b");
        assert!(moved.is_ok());
        assert_eq!(new.unwrap(), "a");
    }

    #[test]
    fn base64_matches_rfc() {
        for (a, b) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(a.as_bytes()), b);
        }
    }

    #[test]
    fn identity_uses_start_time() {
        let (pid, created) = current();
        assert!(created > 0);
        assert!(is_alive(pid, created));
        assert!(!is_alive(pid, created + 1));
        assert!(memory().is_some_and(|(peak, anon)| peak > 0 && anon > 0));
    }

    #[test]
    fn local_tmp_is_not_network() {
        assert!(!is_network_fs(&std::env::temp_dir()));
    }

    #[test]
    fn private_modes() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::var_os("EVO_TMP")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("evo-private-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a");
        std::fs::write(&f, b"x").unwrap();
        make_private(&f).unwrap();
        make_private(&dir).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&f), 0o600);
        assert_eq!(mode(&dir), 0o700);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

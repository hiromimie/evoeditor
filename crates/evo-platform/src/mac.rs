//! macOS だけの処理 (06 §9.3、ADR-0101)。プロセスの情報、ファイルの同期と属性、ボリューム、
//! キーチェーン。

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use crate::volume::{Volume, VolumeKind};

fn cstr(p: &Path) -> io::Result<CString> {
    Ok(CString::new(p.as_os_str().as_bytes())?)
}

// ---- プロセス ----

/// プロセスの起動時刻 (UNIX 時刻のマイクロ秒)。
pub(crate) fn start_time(pid: u32) -> Option<u64> {
    let pid = c_int::try_from(pid).ok()?;
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as c_int;
    // SAFETY: 0 で埋めた proc_bsdinfo は有効な値。
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // SAFETY: info は size バイトの書き込み先として、呼び出しの間生きている。
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut info).cast::<c_void>(),
            size,
        )
    };
    (n == size).then(|| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
}

/// (常駐の最大値、メモリの使用量)。使用量はアクティビティモニタの「メモリ」と同じ値。
pub(crate) fn memory() -> Option<(u64, u64)> {
    // SAFETY: 0 で埋めた rusage は有効な値。
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: r は書き込み先として有効。
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut r) } != 0 {
        return None;
    }
    // SAFETY: 0 で埋めた rusage_info_v2 は有効な値。
    let mut i: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    let pid = c_int::try_from(std::process::id()).ok()?;
    // SAFETY: V2 を頼むと rusage_info_v2 の大きさだけ書かれる。i はその大きさがある。
    let ok = unsafe {
        libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V2,
            (&raw mut i).cast::<libc::rusage_info_t>(),
        )
    };
    // macOS の ru_maxrss はバイト (Linux は KB)
    (ok == 0).then_some((r.ru_maxrss as u64, i.ri_phys_footprint))
}

fn sysctl_text(name: &CStr) -> Option<String> {
    let mut buf = [0u8; 128];
    let mut len = buf.len();
    // SAFETY: name は NUL で終わる文字列。buf は len バイトの書き込み先。
    let r = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast::<c_void>(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 {
        return None;
    }
    let s = CStr::from_bytes_until_nul(&buf).ok()?.to_str().ok()?;
    (!s.is_empty()).then(|| s.to_owned())
}

/// `macOS 15.5 (Darwin 24.5.0)` の形。
pub(crate) fn os_version() -> Option<String> {
    let darwin = sysctl_text(c"kern.osrelease")?;
    Some(match sysctl_text(c"kern.osproductversion") {
        Some(v) => format!("macOS {v} (Darwin {darwin})"),
        None => format!("macOS (Darwin {darwin})"),
    })
}

/// コマンドライン・デベロッパツールの身代わり (`/usr/bin/git` など) で、中身が入っていないものか。
///
/// 入っていないときに動かすと、OS がインストールを勧める画面を出す。利用者が頼んでいないのに
/// 出さないよう、見つからなかったことにする。
pub(crate) fn is_empty_shim(program: &Path) -> bool {
    const SHIMS: &[&str] = &["git", "clangd", "sourcekit-lsp", "python3", "swift"];
    program.parent() == Some(Path::new("/usr/bin"))
        && SHIMS
            .iter()
            .any(|s| program.file_name() == Some(s.as_ref()))
        && ![
            "/var/db/xcode_select_link",
            "/Library/Developer/CommandLineTools",
            "/Applications/Xcode.app/Contents/Developer",
        ]
        .iter()
        .any(|p| Path::new(p).exists())
}

// ---- ファイル ----

/// ディスクまで書く。SMB や exFAT など `F_FULLFSYNC` を使えない所では、普通の `fsync` にする。
pub(crate) fn full_sync(file: &File) -> io::Result<()> {
    if file.sync_all().is_ok() {
        return Ok(());
    }
    // SAFETY: file は開いている。
    if unsafe { libc::fsync(file.as_raw_fd()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// 拡張属性 (Finder のタグなど) と ACL を写す。使えないファイルシステムもあるので、失敗しても続ける。
pub(crate) fn copy_attributes(from: &Path, to: &Path) {
    let (Ok(f), Ok(t)) = (cstr(from), cstr(to)) else {
        return;
    };
    // SAFETY: どちらも NUL で終わる文字列。状態の置き場所は渡さなくてよい。
    let r = unsafe {
        libc::copyfile(
            f.as_ptr(),
            t.as_ptr(),
            std::ptr::null_mut(),
            libc::COPYFILE_XATTR | libc::COPYFILE_ACL,
        )
    };
    if r != 0 {
        log::info!("拡張属性を写せない: {}", io::Error::last_os_error());
    }
}

/// 作った日時を写す。
pub(crate) fn copy_created(from: &std::fs::Metadata, to: &File) {
    use std::os::macos::fs::FileTimesExt;
    if let Ok(t) = from.created() {
        let _ = to.set_times(std::fs::FileTimes::new().set_created(t));
    }
}

/// 先に何もないときだけ名前を変える。使えないファイルシステムでは `None`。
pub(crate) fn rename_excl(from: &Path, to: &Path) -> Option<io::Result<()>> {
    let (f, t) = match (cstr(from), cstr(to)) {
        (Ok(f), Ok(t)) => (f, t),
        (Err(e), _) | (_, Err(e)) => return Some(Err(e)),
    };
    // SAFETY: どちらも NUL で終わる文字列で、呼び出しの間は生きている。
    if unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) } == 0 {
        return Some(Ok(()));
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        // 大文字と小文字、濁点の書き方だけを変えるときは、同じものがぶつかる
        Some(libc::EEXIST) if same_name_entry(from, to) => Some(std::fs::rename(from, to)),
        Some(libc::ENOTSUP | libc::EINVAL | libc::ENOSYS) => None,
        _ => Some(Err(e)),
    }
}

/// 同じフォルダの同じものを、違う書き方で指しているか。
fn same_name_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |p: &Path| p.symlink_metadata().ok().map(|m| (m.dev(), m.ino()));
    if a.parent() != b.parent() || id(a).is_none() || id(a) != id(b) {
        return false;
    }
    // 別の名前のハードリンクなら、フォルダに両方の名前がある
    let (Some(dir), Some(name)) = (a.parent(), b.file_name()) else {
        return false;
    };
    std::fs::read_dir(dir).is_ok_and(|mut d| !d.any(|e| e.is_ok_and(|e| e.file_name() == name)))
}

/// OS の隠し属性と、中身がクラウドだけにあるか (開くとダウンロードされる)。
pub(crate) fn flags(m: &std::fs::Metadata) -> (bool, bool) {
    use std::os::macos::fs::MetadataExt;
    /// `sys/stat.h` の SF_DATALESS
    const DATALESS: u32 = 0x4000_0000;
    let f = m.st_flags();
    (f & libc::UF_HIDDEN != 0, f & DATALESS != 0)
}

// ---- ボリューム ----

fn text(raw: &[c_char]) -> Vec<u8> {
    raw.iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect()
}

fn is_remote(s: &libc::statfs) -> bool {
    let kind = text(&s.f_fstypename);
    s.f_flags & libc::MNT_LOCAL as u32 == 0
        || kind.windows(4).any(|w| w.eq_ignore_ascii_case(b"fuse"))
}

fn statfs(path: &Path) -> Option<libc::statfs> {
    let c = cstr(path).ok()?;
    // SAFETY: 0 で埋めた statfs は有効な値。
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: c は NUL で終わる文字列。s は呼び出しの間だけ書かれる。
    (unsafe { libc::statfs(c.as_ptr(), &mut s) } == 0).then_some(s)
}

/// ネットワークか、利用者空間のファイルシステムか。
pub(crate) fn is_network_fs(path: &Path) -> bool {
    statfs(path).is_some_and(|s| is_remote(&s))
}

/// ごみ箱へ送れる場所か。ネットワークと、書けないボリュームでは送れない。
pub(crate) fn can_trash(existing: &Path) -> bool {
    statfs(existing).is_some_and(|s| !is_remote(&s) && s.f_flags & libc::MNT_RDONLY as u32 == 0)
}

/// `/Volumes` の下の、Finder に出るボリューム。
pub(crate) fn volumes() -> Vec<Volume> {
    // SAFETY: 数だけを尋ねる呼び出し。
    let n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    let Ok(n) = usize::try_from(n) else {
        return Vec::new();
    };
    // 尋ねた後に増えることがあるので、少し多めに取る
    let mut list: Vec<libc::statfs> = Vec::with_capacity(n + 8);
    let bytes = (list.capacity() * std::mem::size_of::<libc::statfs>()) as c_int;
    // SAFETY: list には bytes バイトの場所がある。
    let n = unsafe { libc::getfsstat(list.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    let Ok(n) = usize::try_from(n) else {
        return Vec::new();
    };
    // SAFETY: 先頭の n 個は getfsstat が書いた。
    unsafe { list.set_len(n.min(list.capacity())) };
    list.iter()
        .filter(|s| s.f_flags & libc::MNT_DONTBROWSE as u32 == 0)
        .filter_map(|s| {
            let dir = text(&s.f_mntonname);
            if !dir.starts_with(b"/Volumes/") {
                return None;
            }
            let kind = if is_remote(s) {
                VolumeKind::Network
            } else if matches!(text(&s.f_fstypename).as_slice(), b"cd9660" | b"udf") {
                VolumeKind::Optical
            } else {
                VolumeKind::Removable
            };
            let root = PathBuf::from(std::ffi::OsString::from_vec(dir));
            Some(Volume { root, kind })
        })
        .collect()
}

/// ごみ箱へ送る。Finder に頼むと許可を求める画面が出るので、OS の API を直接使う。
pub(crate) fn trash(path: &Path) -> Result<(), trash::Error> {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    let mut c = trash::TrashContext::default();
    c.set_delete_method(DeleteMethod::NsFileManager);
    c.delete(path)
}

// ---- キーチェーン ----

/// ログインのキーチェーン (06 §6.10)。
#[derive(Debug)]
pub(crate) struct Keychain;

/// 項目のアカウントの名前 (サービスの名前は `evoeditor:github.com` の形)。
const ACCOUNT: &str = "evoeditor";
/// `errSecItemNotFound`
const NOT_FOUND: i32 = -25300;

fn secret_error(e: &security_framework::base::Error) -> io::Error {
    // 使えないキーチェーン (ない、鍵がかかっている、画面を出せない、断られた) は、起動の間だけ持つ
    let kind = match e.code() {
        // errSecNotAvailable、errSecNoDefaultKeychain、errSecInteractionNotAllowed、
        // errSecAuthFailed、errSecUserCanceled、errSecMissingEntitlement
        -25291 | -25307 | -25308 | -25293 | -128 | -34018 => io::ErrorKind::Unsupported,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, e.to_string())
}

impl crate::secret::SecretStore for Keychain {
    fn get(&self, name: &str) -> io::Result<Option<String>> {
        use security_framework::passwords::{PasswordOptions, generic_password};
        match generic_password(PasswordOptions::new_generic_password(name, ACCOUNT)) {
            Ok(b) => String::from_utf8(b)
                .map(Some)
                .map_err(|_| io::ErrorKind::InvalidData.into()),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(secret_error(&e)),
        }
    }

    fn set(&self, name: &str, secret: &str) -> io::Result<()> {
        security_framework::passwords::set_generic_password(name, ACCOUNT, secret.as_bytes())
            .map_err(|e| secret_error(&e))
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        match security_framework::passwords::delete_generic_password(name, ACCOUNT) {
            Err(e) if e.code() != NOT_FOUND => Err(secret_error(&e)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::{FileSystem, OsFs};

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::var_os("EVO_TMP")
                .map_or_else(std::env::temp_dir, PathBuf::from)
                .join(format!("evo-mac-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 利用者のクリップボード、ごみ箱、キーチェーンに触る試験を動かすか (CI だけで動かす)。
    fn desktop_tests() -> bool {
        std::env::var_os("EVO_DESKTOP_TESTS").is_some()
    }

    fn xattr(args: &[&str], file: &Path) -> String {
        let out = std::process::Command::new("/usr/bin/xattr")
            .args(args)
            .arg(file)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// 保存で置き換えても、Finder のタグなどの拡張属性と、作った日時が残る。
    #[test]
    fn replace_keeps_attributes_and_the_created_time() {
        let d = Dir::new("attr");
        let (a, t, b) = (d.0.join("a"), d.0.join("t"), d.0.join("b"));
        std::fs::write(&a, b"old").unwrap();
        xattr(&["-w", "dev.evoeditor.test", "tag"], &a);
        let created = std::fs::metadata(&a).unwrap().created().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let mut h = OsFs.create_private(&t).unwrap();
        h.write_all(b"new").unwrap();
        h.flush().unwrap();
        drop(h);
        OsFs.replace(&a, &t, &b).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"new");
        assert_eq!(xattr(&["-p", "dev.evoeditor.test"], &a), "tag");
        assert_eq!(std::fs::metadata(&a).unwrap().created().unwrap(), created);
    }

    /// 大文字と小文字だけ、濁点の書き方だけを変えられ、別のファイルは置き換えない。
    #[test]
    fn renames_that_only_change_the_spelling() {
        let d = Dir::new("case");
        let names = || -> Vec<String> {
            std::fs::read_dir(&d.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        };
        std::fs::write(d.0.join("readme"), b"x").unwrap();
        OsFs.rename(&d.0.join("readme"), &d.0.join("README"), false)
            .unwrap();
        assert_eq!(names(), ["README"]);
        std::fs::write(d.0.join("other"), b"y").unwrap();
        let e = OsFs
            .rename(&d.0.join("other"), &d.0.join("README"), false)
            .unwrap_err();
        assert_eq!(e.kind, crate::FsErrorKind::Exists);
        assert_eq!(std::fs::read(d.0.join("README")).unwrap(), b"x");
    }

    #[test]
    fn hidden_flag_is_seen() {
        let d = Dir::new("hidden");
        let f = d.0.join("a");
        std::fs::write(&f, b"").unwrap();
        assert!(!OsFs.list_dir(&d.0).unwrap()[0].hidden);
        let ok = std::process::Command::new("/usr/bin/chflags")
            .arg("hidden")
            .arg(&f)
            .status()
            .unwrap();
        assert!(ok.success());
        assert!(OsFs.list_dir(&d.0).unwrap()[0].hidden);
    }

    #[test]
    fn versions_and_volumes() {
        let v = os_version().unwrap();
        assert!(v.starts_with("macOS 1") || v.starts_with("macOS 2"), "{v}");
        assert!(v.contains("(Darwin "), "{v}");
        let list = crate::volume::list();
        assert_eq!(list[0].root, Path::new("/"));
        assert!(!is_network_fs(Path::new("/")));
        assert!(!is_empty_shim(Path::new("/opt/homebrew/bin/git")));
    }

    #[test]
    fn clipboard_goes_through_the_system() {
        if !desktop_tests() {
            return;
        }
        use crate::Clipboard;
        let mut c = crate::OsClipboard::new();
        assert!(c.set("日本語\r\nが😀"));
        let out = std::process::Command::new("/usr/bin/pbpaste")
            .env("LC_CTYPE", "UTF-8")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "日本語\nが😀");
        // ほかのアプリが書いたものを読む
        assert_eq!(
            crate::OsClipboard::new().get().as_deref(),
            Some("日本語\nが😀")
        );
    }

    #[test]
    fn trash_moves_to_the_home_trash() {
        if !desktop_tests() {
            return;
        }
        // ホームと同じボリュームに置く
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let name = format!("evo-trash-ごみ-{}.txt", std::process::id());
        let f = home.join(&name);
        std::fs::write(&f, b"x").unwrap();
        assert!(OsFs.can_trash(&f));
        OsFs.trash(&f).unwrap();
        assert!(!f.exists());
        let _ = std::fs::remove_file(home.join(".Trash").join(&name));
    }

    #[test]
    fn keychain_keeps_and_deletes() {
        if !desktop_tests() {
            return;
        }
        use crate::SecretStore;
        let name = format!("evoeditor:test-{}", std::process::id());
        let k = Keychain;
        assert_eq!(k.get(&name).unwrap(), None);
        k.set(&name, "x").unwrap();
        k.set(&name, "秘密").unwrap();
        assert_eq!(k.get(&name).unwrap().as_deref(), Some("秘密"));
        k.delete(&name).unwrap();
        k.delete(&name).unwrap();
        assert_eq!(k.get(&name).unwrap(), None);
    }
}

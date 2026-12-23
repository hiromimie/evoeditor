//! ファイルシステム (06 §2、§3)。
//!
//! 基本の操作だけを持つ。保存と読み込みの手順は evo-app が、この trait の操作を組み合わせて
//! 行う (04 §5)。evo-testkit の偽物で、操作ごとに失敗を注入できる (09 §2.3)。

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// フォルダの中の1つの項目 (ファイルツリー。05 §2.7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// 名前
    pub name: String,
    /// フォルダか (リンクはたどった先で決める)
    pub is_dir: bool,
    /// シンボリックリンクかジャンクション
    pub is_link: bool,
    /// クラウドだけにあるファイル (開くとダウンロードされる。06 §3.2)
    pub offline: bool,
    /// OS の隠し属性 (Windows の FILE_ATTRIBUTE_HIDDEN。名前の `.` は含めない。v0.6.5)
    pub hidden: bool,
}

/// ファイル ID (ボリュームのシリアル番号と ID)。
pub type FileId = (u64, u128);

/// メタデータ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Meta {
    /// 大きさ
    pub size: u64,
    /// 更新時刻 (Windows では 1601 年からの 100 ナノ秒)
    pub modified: Option<u64>,
    /// ファイル ID。信用できないファイルシステムでは `None` (ADR-0044)
    pub file_id: Option<FileId>,
    /// ハードリンクの数
    pub links: u32,
    /// 読み取り専用の属性
    pub readonly: bool,
    /// フォルダ
    pub is_dir: bool,
    /// EFS で暗号化されている
    pub encrypted: bool,
    /// 時刻の精度が粗いファイルシステム (FAT など)
    pub coarse_time: bool,
}

/// 失敗の種類 (04 §5.3 の表の行に対応する)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FsErrorKind {
    /// ない
    NotFound,
    /// 権限がない
    AccessDenied,
    /// ほかのプログラムが使っている
    Sharing,
    /// 空き容量の不足
    DiskFull,
    /// フォルダだった
    IsDirectory,
    /// すでにある
    Exists,
    /// パスが長すぎる、名前が不正
    BadPath,
    /// 予約名 (`CON` など)
    ReservedName,
    /// 置き換え: 元のファイルを消せなかった (元のまま)
    ReplaceUnableToRemove,
    /// 置き換え: 一時ファイルを移せなかった (両方とも元の名前のまま)
    ReplaceUnableToMove,
    /// 置き換え: 元のファイルはバックアップの名前に移り、一時ファイルは元の名前のまま
    ReplaceUnableToMove2,
    /// 途中でやめた (`copy_with`)
    Cancelled,
    /// そのほか
    Other,
}

/// 失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsError {
    /// 種類
    pub kind: FsErrorKind,
    /// OS のエラーコード
    pub code: Option<i32>,
    /// OS のエラー文 (表示の前に制御文字を除く)
    pub message: String,
}

impl FsError {
    /// 作る。
    pub fn new(kind: FsErrorKind) -> Self {
        Self {
            kind,
            code: None,
            message: String::new(),
        }
    }

    /// io::Error から作る。
    pub fn from_io(e: &io::Error) -> Self {
        let code = e.raw_os_error();
        let kind = match code {
            Some(2 | 3 | 15 | 53 | 67) => FsErrorKind::NotFound,
            Some(5 | 19) => FsErrorKind::AccessDenied,
            Some(32 | 33) => FsErrorKind::Sharing,
            Some(39 | 112) => FsErrorKind::DiskFull,
            Some(80 | 183) => FsErrorKind::Exists,
            Some(123 | 161 | 206) => FsErrorKind::BadPath,
            Some(1175) => FsErrorKind::ReplaceUnableToRemove,
            Some(1176) => FsErrorKind::ReplaceUnableToMove,
            Some(1177) => FsErrorKind::ReplaceUnableToMove2,
            Some(267) => FsErrorKind::IsDirectory,
            _ => match e.kind() {
                io::ErrorKind::NotFound => FsErrorKind::NotFound,
                io::ErrorKind::PermissionDenied => FsErrorKind::AccessDenied,
                io::ErrorKind::AlreadyExists => FsErrorKind::Exists,
                io::ErrorKind::IsADirectory => FsErrorKind::IsDirectory,
                io::ErrorKind::StorageFull => FsErrorKind::DiskFull,
                _ => FsErrorKind::Other,
            },
        };
        Self {
            kind,
            code,
            message: e.to_string(),
        }
    }
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.message.is_empty() {
            write!(f, "{:?}", self.kind)
        } else {
            f.write_str(&self.message)
        }
    }
}

impl std::error::Error for FsError {}

impl From<io::Error> for FsError {
    fn from(e: io::Error) -> Self {
        Self::from_io(&e)
    }
}

/// 結果。
pub type FsResult<T> = Result<T, FsError>;

/// 読むためのハンドル。
pub trait ReadHandle: Send {
    /// 読む。0 なら終わり。
    fn read(&mut self, buf: &mut [u8]) -> FsResult<usize>;
    /// ハンドル経由のメタデータ。
    fn meta(&self) -> FsResult<Meta>;
}

/// 書くためのハンドル。
pub trait WriteHandle: Send {
    /// すべて書く。
    fn write_all(&mut self, buf: &[u8]) -> FsResult<()>;
    /// ディスクへ書き出す (`FlushFileBuffers`)。
    fn flush(&mut self) -> FsResult<()>;
    /// 長さを今の位置に合わせる (`SetEndOfFile`)。
    fn truncate_here(&mut self) -> FsResult<()>;
    /// ハンドル経由のメタデータ。
    fn meta(&self) -> FsResult<Meta>;
}

/// ファイルシステム。
pub trait FileSystem: Send + Sync {
    /// 読むために開く (共有モードはすべて許す。06 §3.2)。
    fn open_read(&self, path: &Path) -> FsResult<Box<dyn ReadHandle>>;
    /// 既存のファイルを、切り詰めずに書くために開く (直接書く。04 §5.2)。
    fn open_write(&self, path: &Path) -> FsResult<Box<dyn WriteHandle>>;
    /// 新しく作る。あれば失敗する。
    fn create_new(&self, path: &Path) -> FsResult<Box<dyn WriteHandle>>;
    /// メタデータ (リンクをたどる)。
    fn metadata(&self, path: &Path) -> FsResult<Meta>;
    /// あるか。
    fn exists(&self, path: &Path) -> bool {
        self.metadata(path).is_ok()
    }
    /// `target` を `replacement` で置き換え、元を `backup` に退避する (`ReplaceFileW`)。
    fn replace(&self, target: &Path, replacement: &Path, backup: &Path) -> FsResult<()>;
    /// 名前を変える。`overwrite` が偽ならあるときに失敗する。
    fn rename(&self, from: &Path, to: &Path, overwrite: bool) -> FsResult<()>;
    /// コピーする。
    fn copy(&self, from: &Path, to: &Path) -> FsResult<()>;
    /// 進み具合を知らせながらコピーする (06 §6.7、ADR-0090)。`progress` には写したバイト数を渡し、
    /// 偽が返ったら書きかけを消して `Cancelled` で終わる。`to` があれば `Exists` で失敗する。
    fn copy_with(
        &self,
        from: &Path,
        to: &Path,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> FsResult<()> {
        if !progress(0) {
            return Err(FsError::new(FsErrorKind::Cancelled));
        }
        if self.exists(to) {
            return Err(FsError::new(FsErrorKind::Exists));
        }
        self.copy(from, to)
    }
    /// 消す。
    fn remove(&self, path: &Path) -> FsResult<()>;
    /// フォルダを作る。`private` なら本人だけが使える権限にする (ADR-0030)。
    fn create_dir_all(&self, path: &Path, private: bool) -> FsResult<()>;
    /// フォルダの中のファイル (フォルダを除く)。
    fn list_files(&self, dir: &Path) -> FsResult<Vec<PathBuf>>;
    /// フォルダの中の項目 (フォルダを含む。再帰しない。並びは決まらない)。
    /// 中身は開かず、属性だけを見る (06 §3.2)。
    fn list_dir(&self, dir: &Path) -> FsResult<Vec<DirEntry>>;
    /// 読み取り専用の属性を変える。
    fn set_readonly(&self, path: &Path, readonly: bool) -> FsResult<()>;
    /// 実体のパス (シンボリックリンクとジャンクションをたどる)。
    fn final_path(&self, path: &Path) -> FsResult<PathBuf>;
    /// EFS で暗号化する。対応しなければ何もしない。
    fn encrypt(&self, path: &Path) -> FsResult<()>;
    /// 本人だけが読み書きできるようにする (Linux のスワップのファイル 0600。06 §9.2)。
    fn make_private(&self, path: &Path) -> FsResult<()> {
        let _ = path;
        Ok(())
    }
    /// 中身ごと完全に消す (ファイルならそのファイル)。
    fn remove_all(&self, path: &Path) -> FsResult<()> {
        self.remove(path)
    }
    /// ごみ箱へ送れる場所か (06 §6.7)。
    fn can_trash(&self, path: &Path) -> bool {
        let _ = path;
        false
    }
    /// ごみ箱へ送る (フォルダは中身ごと)。
    fn trash(&self, path: &Path) -> FsResult<()> {
        let _ = path;
        Err(FsError::new(FsErrorKind::Other))
    }
    /// ボリュームの識別。同じ値なら名前の変更で動かせる。分からなければ `None`。
    fn volume_id(&self, path: &Path) -> Option<u64> {
        let _ = path;
        None
    }
    /// ドライブとマウントの一覧 (ラベルは読まない)。
    fn volumes(&self) -> Vec<crate::volume::Volume> {
        Vec::new()
    }
    /// ドライブのラベル。中身がないか読めなければ `None`。
    fn volume_label(&self, root: &Path) -> Option<String> {
        let _ = root;
        None
    }
}

/// 予約名か、末尾が点か空白の名前か (06 §3.1)。
pub fn is_reserved_name(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if name.ends_with('.') || name.ends_with(' ') {
        return true;
    }
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper.len() == 4
        && matches!(upper.chars().nth(3), Some('1'..='9' | '¹' | '²' | '³')))
}

/// 本物のファイルシステム。
#[derive(Debug, Default, Clone, Copy)]
pub struct OsFs;

impl OsFs {
    /// 作る。
    pub fn new() -> Self {
        Self
    }
}

#[derive(Debug)]
struct OsFile {
    file: std::fs::File,
}

impl ReadHandle for OsFile {
    fn read(&mut self, buf: &mut [u8]) -> FsResult<usize> {
        use std::io::Read;
        loop {
            match self.file.read(buf) {
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }

    fn meta(&self) -> FsResult<Meta> {
        file_meta(&self.file)
    }
}

impl WriteHandle for OsFile {
    fn write_all(&mut self, buf: &[u8]) -> FsResult<()> {
        use std::io::Write;
        Ok(self.file.write_all(buf)?)
    }

    fn flush(&mut self) -> FsResult<()> {
        Ok(self.file.sync_all()?)
    }

    fn truncate_here(&mut self) -> FsResult<()> {
        use std::io::Seek;
        let pos = self.file.stream_position()?;
        Ok(self.file.set_len(pos)?)
    }

    fn meta(&self) -> FsResult<Meta> {
        file_meta(&self.file)
    }
}

fn check_reserved(path: &Path) -> FsResult<()> {
    if cfg!(windows) && is_reserved_name(path) {
        return Err(FsError::new(FsErrorKind::ReservedName));
    }
    Ok(())
}

impl FileSystem for OsFs {
    fn open_read(&self, path: &Path) -> FsResult<Box<dyn ReadHandle>> {
        check_reserved(path)?;
        let mut o = std::fs::OpenOptions::new();
        o.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            o.share_mode(7);
        }
        let file = match o.open(path) {
            Ok(f) => f,
            // Windows はフォルダをファイルとして開くと「アクセスが拒否されました」を返す
            // (FILE_FLAG_BACKUP_SEMANTICS がないため)。相手がフォルダなら、権限の
            // 問題ではなく「フォルダだった」として返す (04 §8.3)
            Err(e) => {
                if std::fs::metadata(path).is_ok_and(|m| m.is_dir()) {
                    return Err(FsError::new(FsErrorKind::IsDirectory));
                }
                return Err(e.into());
            }
        };
        if file.metadata()?.is_dir() {
            return Err(FsError::new(FsErrorKind::IsDirectory));
        }
        Ok(Box::new(OsFile { file }))
    }

    fn open_write(&self, path: &Path) -> FsResult<Box<dyn WriteHandle>> {
        check_reserved(path)?;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            o.share_mode(1);
        }
        Ok(Box::new(OsFile {
            file: o.open(path)?,
        }))
    }

    fn create_new(&self, path: &Path) -> FsResult<Box<dyn WriteHandle>> {
        check_reserved(path)?;
        let file = std::fs::OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .open(path)?;
        Ok(Box::new(OsFile { file }))
    }

    fn metadata(&self, path: &Path) -> FsResult<Meta> {
        let mut o = std::fs::OpenOptions::new();
        o.read(false).write(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_READ_ATTRIBUTES、フォルダも開けるよう FILE_FLAG_BACKUP_SEMANTICS
            o.access_mode(0x80).share_mode(7).custom_flags(0x0200_0000);
        }
        #[cfg(not(windows))]
        {
            o.read(true);
        }
        let file = o.open(path)?;
        file_meta(&file)
    }

    fn replace(&self, target: &Path, replacement: &Path, backup: &Path) -> FsResult<()> {
        #[cfg(windows)]
        {
            crate::win::fs::replace_file(target, replacement, backup)
        }
        #[cfg(not(windows))]
        {
            if !target.exists() {
                return Err(FsError::new(FsErrorKind::NotFound));
            }
            // 元のパーミッションと所有者を引き継ぐ (06 §9.2)
            crate::unix_sys::copy_mode_owner(target, replacement)?;
            // 旧版はハードリンクで残す。リンクを作れないファイルシステムでは写す
            if std::fs::hard_link(target, backup).is_err() {
                std::fs::copy(target, backup)?;
            }
            std::fs::rename(replacement, target)?;
            crate::unix_sys::sync_dir(target);
            Ok(())
        }
    }

    fn rename(&self, from: &Path, to: &Path, overwrite: bool) -> FsResult<()> {
        check_reserved(to)?;
        #[cfg(windows)]
        {
            crate::win::fs::move_file(from, to, overwrite)
        }
        #[cfg(not(windows))]
        {
            if !overwrite && to.exists() {
                return Err(FsError::new(FsErrorKind::Exists));
            }
            std::fs::rename(from, to)?;
            crate::unix_sys::sync_dir(to);
            Ok(())
        }
    }

    fn copy(&self, from: &Path, to: &Path) -> FsResult<()> {
        std::fs::copy(from, to)?;
        Ok(())
    }

    fn copy_with(
        &self,
        from: &Path,
        to: &Path,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> FsResult<()> {
        #[cfg(windows)]
        {
            crate::win::fs::copy_file(from, to, progress)
        }
        #[cfg(not(windows))]
        {
            copy_in_parts(from, to, progress)
        }
    }

    fn remove(&self, path: &Path) -> FsResult<()> {
        Ok(std::fs::remove_file(path)?)
    }

    fn create_dir_all(&self, path: &Path, private: bool) -> FsResult<()> {
        if path.is_dir() {
            return Ok(());
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        #[cfg(windows)]
        {
            crate::win::fs::create_dir(path, private)
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::DirBuilderExt;
            // 本人だけのフォルダは 0700 (06 §9.2)
            let mode = if private { 0o700 } else { 0o777 };
            match std::fs::DirBuilder::new().mode(mode).create(path) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
                r => Ok(r?),
            }
        }
    }

    fn list_files(&self, dir: &Path) -> FsResult<Vec<PathBuf>> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            if e.file_type()?.is_file() {
                out.push(e.path());
            }
        }
        out.sort();
        Ok(out)
    }

    fn list_dir(&self, dir: &Path) -> FsResult<Vec<DirEntry>> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let ft = e.file_type()?;
            let is_link = ft.is_symlink();
            // リンクは先をたどって決める (先がなければファイルとして出す)
            let is_dir = if is_link {
                std::fs::metadata(e.path()).is_ok_and(|m| m.is_dir())
            } else {
                ft.is_dir()
            };
            #[cfg(windows)]
            let offline = {
                use std::os::windows::fs::MetadataExt;
                // FILE_ATTRIBUTE_OFFLINE、RECALL_ON_OPEN、RECALL_ON_DATA_ACCESS
                e.metadata()
                    .is_ok_and(|m| m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0)
            };
            #[cfg(not(windows))]
            let offline = false;
            #[cfg(windows)]
            let hidden = {
                use std::os::windows::fs::MetadataExt;
                // FILE_ATTRIBUTE_HIDDEN
                e.metadata().is_ok_and(|m| m.file_attributes() & 0x2 != 0)
            };
            #[cfg(not(windows))]
            let hidden = false;
            out.push(DirEntry {
                name: e.file_name().to_string_lossy().into_owned(),
                is_dir,
                is_link,
                offline,
                hidden,
            });
        }
        Ok(out)
    }

    fn set_readonly(&self, path: &Path, readonly: bool) -> FsResult<()> {
        let mut p = std::fs::metadata(path)?.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(readonly);
        Ok(std::fs::set_permissions(path, p)?)
    }

    fn final_path(&self, path: &Path) -> FsResult<PathBuf> {
        let p = std::fs::canonicalize(path)?;
        Ok(strip_verbatim(&p))
    }

    fn encrypt(&self, path: &Path) -> FsResult<()> {
        #[cfg(windows)]
        {
            crate::win::fs::encrypt(path)
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            Ok(())
        }
    }

    fn make_private(&self, path: &Path) -> FsResult<()> {
        #[cfg(not(windows))]
        {
            Ok(crate::unix_sys::make_private(path)?)
        }
        #[cfg(windows)]
        {
            // 置き場所のフォルダの DACL で守る (04 §6)
            let _ = path;
            Ok(())
        }
    }

    fn remove_all(&self, path: &Path) -> FsResult<()> {
        crate::volume::remove_all(path)
    }

    fn can_trash(&self, path: &Path) -> bool {
        crate::volume::can_trash(path)
    }

    fn trash(&self, path: &Path) -> FsResult<()> {
        crate::volume::trash(path)
    }

    fn volume_id(&self, path: &Path) -> Option<u64> {
        crate::volume::volume_id(path)
    }

    fn volumes(&self) -> Vec<crate::volume::Volume> {
        crate::volume::list()
    }

    fn volume_label(&self, root: &Path) -> Option<String> {
        crate::volume::label(root)
    }
}

/// 今の時刻を `Meta::modified` と同じ単位で返す。
pub fn now_file_time() -> u64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let units = since.as_secs() * 10_000_000 + u64::from(since.subsec_nanos()) / 100;
    if cfg!(windows) {
        // 1601 年からの 100 ナノ秒
        units + 11_644_473_600 * 10_000_000
    } else {
        units
    }
}

/// `\\?\` の形を、利用者に見せる形へ戻す。
pub fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

fn file_meta(file: &std::fs::File) -> FsResult<Meta> {
    #[cfg(windows)]
    {
        crate::win::fs::handle_meta(file)
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata()?;
        Ok(Meta {
            size: m.len(),
            modified: Some((m.mtime() as u64) * 10_000_000 + (m.mtime_nsec() as u64) / 100),
            file_id: Some((m.dev(), u128::from(m.ino()))),
            links: m.nlink() as u32,
            readonly: m.permissions().readonly(),
            is_dir: m.is_dir(),
            encrypted: false,
            coarse_time: false,
        })
    }
}

/// 1回に写す大きさ。この切れ目で進み具合を知らせ、やめるかを見る。
#[cfg(not(windows))]
const COPY_PART: u64 = 8 * 1024 * 1024;

/// 少しずつコピーする。権限も写す。
#[cfg(not(windows))]
fn copy_in_parts(from: &Path, to: &Path, progress: &mut dyn FnMut(u64) -> bool) -> FsResult<()> {
    use std::io::Read;
    let src = std::fs::File::open(from)?;
    let mut dst = std::fs::File::create_new(to)?;
    let mut run = || -> FsResult<()> {
        let mut done = 0;
        loop {
            if !progress(done) {
                return Err(FsError::new(FsErrorKind::Cancelled));
            }
            let n = io::copy(&mut (&src).take(COPY_PART), &mut dst)?;
            if n == 0 {
                break;
            }
            done += n;
        }
        dst.set_permissions(src.metadata()?.permissions())?;
        Ok(())
    };
    // ここで作ったファイルなので、途中で終わったら消してよい
    run().inspect_err(|_| {
        let _ = std::fs::remove_file(to);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 進み具合を知らせ、やめたら書きかけを残さず、先にあるものには触らない。
    #[test]
    fn copy_with_reports_and_stops() {
        let dir = std::env::var_os("EVO_TMP")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(format!("evo-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.bin"), dir.join("b.bin"));
        let body = vec![7u8; 20 * 1024 * 1024];
        std::fs::write(&a, &body).unwrap();
        let fs = OsFs;
        let mut seen = Vec::new();
        fs.copy_with(&a, &b, &mut |n| {
            seen.push(n);
            true
        })
        .unwrap();
        assert!(std::fs::read(&b).unwrap() == body);
        assert!(seen.len() > 2, "{seen:?}");
        assert!(seen.is_sorted());
        let e = fs.copy_with(&a, &b, &mut |_| true).unwrap_err();
        assert_eq!(e.kind, FsErrorKind::Exists);
        assert!(b.exists());
        std::fs::remove_file(&b).unwrap();
        let e = fs.copy_with(&a, &b, &mut |n| n == 0).unwrap_err();
        assert_eq!(e.kind, FsErrorKind::Cancelled);
        assert!(!b.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reserved_names() {
        for n in ["CON", "con.txt", "NUL", "COM1", "lpt9.log", "a.", "b "] {
            assert!(is_reserved_name(Path::new(n)), "{n}");
        }
        for n in ["CONX", "COM0", "a.txt", "console"] {
            assert!(!is_reserved_name(Path::new(n)), "{n}");
        }
    }

    #[test]
    fn verbatim() {
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\C:\a\b")),
            PathBuf::from(r"C:\a\b")
        );
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\UNC\srv\s\a")),
            PathBuf::from(r"\\srv\s\a")
        );
    }

    #[test]
    fn open_read_on_folder_is_directory() {
        // Windows はフォルダを開くと「アクセスが拒否されました」を返すが、
        // 権限の問題ではなくフォルダとして返す
        let base = std::env::var_os("EVO_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("evo-platform-dir-{}", std::process::id()));
        let fs = OsFs::new();
        fs.create_dir_all(&base, false).unwrap();
        let e = fs.open_read(&base).err().expect("フォルダは開けない");
        assert_eq!(e.kind, FsErrorKind::IsDirectory);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn os_fs_roundtrip() {
        let base = std::env::var_os("EVO_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("evo-platform-fs-{}", std::process::id()));
        let fs = OsFs::new();
        fs.create_dir_all(&base, true).unwrap();
        let a = base.join("a.txt");
        let t = base.join("a.tmp");
        let b = base.join("a.bak");
        let mut w = fs.create_new(&a).unwrap();
        w.write_all(b"old").unwrap();
        w.flush().unwrap();
        drop(w);
        assert!(fs.create_new(&a).is_err());
        let m1 = fs.metadata(&a).unwrap();
        assert_eq!(m1.size, 3);
        assert_eq!(m1.links, 1);
        let mut w = fs.create_new(&t).unwrap();
        w.write_all(b"new!").unwrap();
        w.flush().unwrap();
        drop(w);
        fs.replace(&a, &t, &b).unwrap();
        let mut r = fs.open_read(&a).unwrap();
        let mut buf = [0u8; 16];
        let n = r.read(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"new!");
        drop(r);
        assert!(fs.exists(&b));
        assert!(!fs.exists(&t));
        let m2 = fs.metadata(&a).unwrap();
        if m1.file_id.is_some() {
            assert_ne!(m1.file_id, m2.file_id, "置き換えで ID が変わる");
        }
        let e = fs.replace(&base.join("none"), &b, &t).unwrap_err();
        assert_eq!(e.kind, FsErrorKind::NotFound);
        assert_eq!(fs.list_files(&base).unwrap().len(), 2);
        // 直接書く
        let mut w = fs.open_write(&a).unwrap();
        w.write_all(b"xy").unwrap();
        w.truncate_here().unwrap();
        w.flush().unwrap();
        drop(w);
        assert_eq!(fs.metadata(&a).unwrap().size, 2);
        fs.set_readonly(&a, true).unwrap();
        assert!(fs.metadata(&a).unwrap().readonly);
        fs.set_readonly(&a, false).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }
}

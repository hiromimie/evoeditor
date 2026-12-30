//! 更新の確認と更新 (v0.5。06 §6.9、ADR-0070)。
//!
//! GitHub の最新のリリースを調べ、新しい版があれば、その OS 向けの配布物と `SHA256SUMS` と
//! `SHA256SUMS.minisig` を落とす。署名とハッシュを確かめてから、exe を入れ替える。
//! exe の横の `evoeditor-config` には触れない。動いているエディタは前の版のまま続ける。
//! Windows のインストーラーで入れたときは、新しいインストーラーを動かす ([`setup`])。

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use evo_platform::HttpClient;

use crate::Product;

mod package;
mod service;
mod setup;
pub use package::PackageKind;
pub use service::{UpdateService, message};
use sha2::Digest;

/// 配布物に入っていて、exe と一緒に置き換える添付のファイル。
const ATTACHMENTS: &[&str] = &[
    "LICENSE-MIT",
    "LICENSE-APACHE",
    "THIRD-PARTY-NOTICES",
    "README.md",
];

/// 版 (major, minor, patch)。
pub type Version = (u64, u64, u64);

/// `v0.5.0` や `0.5.0` を読む。プレリリース (`-` の後) は読まない。
pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim().trim_start_matches('v');
    if s.contains('-') || s.contains('+') {
        return None;
    }
    let mut it = s.split('.');
    let v = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    it.next().is_none().then_some(v)
}

/// 落とす物。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// ファイルの名前
    pub name: String,
    /// 落とす URL
    pub url: String,
}

/// 最新のリリース。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// タグ (`v0.5.1`)
    pub tag: String,
    /// 版
    pub version: Version,
    /// リリースノート
    pub notes: String,
    /// リリースのページ
    pub page: String,
    /// この OS 向けの配布物
    pub archive: Option<Asset>,
    /// Windows のインストーラー (v0.6.28 から。ADR-0110)
    pub setup: Option<Asset>,
    /// `SHA256SUMS`
    pub sums: Option<Asset>,
    /// `SHA256SUMS.minisig`
    pub signature: Option<Asset>,
}

/// 更新の失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// 通信できない (理由)
    Network(String),
    /// 応答が読めない
    BadResponse(String),
    /// この OS 向けの配布物がない
    NoAsset,
    /// 署名がない、署名の鍵がない
    NotSigned,
    /// 署名が合わない
    BadSignature,
    /// ハッシュが合わない
    BadHash,
    /// 配布物の中に exe がない、変なパスがある
    BadArchive(String),
    /// exe のフォルダに書けない
    NotWritable(PathBuf),
    /// deb か rpm で入れたので、自分では入れ替えない (入れ直すコマンド)
    Packaged(String),
    /// 入れ替えに失敗した (元に戻した)
    Replace(String),
    /// 止めた
    Cancelled,
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpdateError::Network(s) => write!(f, "network error: {s}"),
            UpdateError::BadResponse(s) => write!(f, "unexpected response: {s}"),
            UpdateError::NoAsset => f.write_str("no package for this OS"),
            UpdateError::NotSigned => f.write_str("the release is not signed"),
            UpdateError::BadSignature => f.write_str("the signature does not match"),
            UpdateError::BadHash => f.write_str("the SHA-256 does not match"),
            UpdateError::BadArchive(s) => write!(f, "bad package: {s}"),
            UpdateError::NotWritable(p) => write!(f, "cannot write to {}", p.display()),
            UpdateError::Packaged(c) => write!(f, "installed from a package; use: {c}"),
            UpdateError::Replace(s) => write!(f, "could not replace the program: {s}"),
            UpdateError::Cancelled => f.write_str("cancelled"),
        }
    }
}

/// この OS 向けの配布物の名前の終わり。
fn archive_suffix() -> &'static str {
    if cfg!(windows) {
        "-x86_64-pc-windows-msvc.zip"
    } else if cfg!(target_os = "macos") {
        "-aarch64-apple-darwin.tar.gz"
    } else {
        "-x86_64-unknown-linux-musl.tar.gz"
    }
}

/// Windows のインストーラーの名前の終わり。
const SETUP_SUFFIX: &str = "-x86_64-pc-windows-msvc-setup.exe";

/// exe の名前。`name` は製品の名前。
fn exe_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn headers() -> [(&'static str, &'static str); 2] {
    [
        ("Accept", "application/vnd.github+json"),
        ("X-GitHub-Api-Version", "2022-11-28"),
    ]
}

/// API の応答を読む。`name` は製品の名前。
pub fn parse_release(body: &[u8], name: &str) -> Result<Release, UpdateError> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| UpdateError::BadResponse(e.to_string()))?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let tag = s("tag_name");
    let version = parse_version(&tag).ok_or_else(|| UpdateError::BadResponse(tag.clone()))?;
    let archive_name = format!("{name}-{tag}{}", archive_suffix());
    let setup_name = format!("{name}-{tag}{SETUP_SUFFIX}");
    let mut archive = None;
    let mut setup = None;
    let mut sums = None;
    let mut signature = None;
    for a in v
        .get("assets")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
    {
        let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
        let url = a
            .get("browser_download_url")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        if !url.starts_with("https://") {
            continue;
        }
        let asset = Some(Asset {
            name: name.to_string(),
            url: url.to_string(),
        });
        if name == "SHA256SUMS" {
            sums = asset;
        } else if name == "SHA256SUMS.minisig" {
            signature = asset;
        } else if name == archive_name {
            archive = asset;
        } else if name == setup_name {
            setup = asset;
        }
    }
    let page = s("html_url");
    Ok(Release {
        tag,
        version,
        notes: s("body"),
        page: if page.starts_with("https://") {
            page
        } else {
            String::new()
        },
        archive,
        setup,
        sums,
        signature,
    })
}

/// 最新のリリースを調べる。今の版より新しければ `Some`。
pub fn check(
    http: &dyn HttpClient,
    product: &Product,
    current: &str,
) -> Result<Option<Release>, UpdateError> {
    let r = http
        .get(product.latest_url, &headers())
        .map_err(|e| UpdateError::Network(e.to_string()))?;
    if r.status == 404 {
        return Ok(None); // リリースがまだない
    }
    if r.status != 200 {
        return Err(UpdateError::BadResponse(format!("HTTP {}", r.status)));
    }
    let rel = parse_release(&r.body, product.name)?;
    let cur = parse_version(current).unwrap_or((0, 0, 0));
    Ok((rel.version > cur).then_some(rel))
}

/// 落とす大きさの上限 (配布物は 20MB ほど)。
const DOWNLOAD_MAX: usize = 256 * 1024 * 1024;

/// 上限まで溜める。
struct Capped {
    buf: Vec<u8>,
    max: usize,
}

impl std::io::Write for Capped {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.buf.len() + data.len() > self.max {
            return Err(std::io::Error::other("too large"));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn fetch(
    http: &dyn HttpClient,
    url: &str,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<Vec<u8>, UpdateError> {
    let mut out = Capped {
        buf: Vec::new(),
        max: DOWNLOAD_MAX,
    };
    let status = http
        .download(
            url,
            &[("Accept", "application/octet-stream")],
            &mut out,
            progress,
            cancel,
        )
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::Interrupted {
                UpdateError::Cancelled
            } else {
                UpdateError::Network(e.to_string())
            }
        })?;
    if status != 200 {
        return Err(UpdateError::BadResponse(format!("HTTP {status}")));
    }
    Ok(out.buf)
}

/// `SHA256SUMS` の署名を確かめる。
pub fn verify_signature(key: &str, sums: &[u8], sig: &[u8]) -> Result<(), UpdateError> {
    let pk = minisign_verify::PublicKey::from_base64(key.trim())
        .or_else(|_| minisign_verify::PublicKey::decode(key.trim()))
        .map_err(|_| UpdateError::NotSigned)?;
    let sig = std::str::from_utf8(sig).map_err(|_| UpdateError::BadSignature)?;
    let sig = minisign_verify::Signature::decode(sig).map_err(|_| UpdateError::BadSignature)?;
    pk.verify(sums, &sig, false)
        .map_err(|_| UpdateError::BadSignature)
}

/// `SHA256SUMS` の `name` の行のハッシュと比べる。
pub fn verify_hash(sums: &[u8], name: &str, data: &[u8]) -> Result<(), UpdateError> {
    let want = String::from_utf8_lossy(sums)
        .lines()
        .find_map(|l| {
            let (h, n) = l.split_once(char::is_whitespace)?;
            (n.trim().trim_start_matches('*') == name).then(|| h.trim().to_ascii_lowercase())
        })
        .ok_or(UpdateError::BadHash)?;
    let got = sha2::Sha256::digest(data);
    let got: String = got.iter().map(|b| format!("{b:02x}")).collect();
    if got == want {
        Ok(())
    } else {
        Err(UpdateError::BadHash)
    }
}

/// 配布物から取り出したもの (exe と添付のファイル)。
#[derive(Debug, Default)]
pub struct Unpacked {
    /// exe の中身
    pub exe: Vec<u8>,
    /// 添付のファイル (名前、中身)
    pub attachments: Vec<(String, Vec<u8>)>,
}

/// 配布物の中のパスを、一番上のフォルダを除いた名前にする。変なパスは断る。
fn inner_name(path: &str) -> Result<Option<String>, UpdateError> {
    let p = path.replace('\\', "/");
    if p.starts_with('/') || p.contains(':') || p.split('/').any(|c| c == "..") {
        return Err(UpdateError::BadArchive(path.to_string()));
    }
    let mut parts = p.split('/').filter(|c| !c.is_empty() && *c != ".");
    let _top = parts.next();
    let rest: Vec<&str> = parts.collect();
    Ok((rest.len() == 1).then(|| rest[0].to_string()))
}

fn take(u: &mut Unpacked, exe: &str, name: &str, data: Vec<u8>) {
    if name == exe {
        u.exe = data;
    } else if ATTACHMENTS.contains(&name) {
        u.attachments.push((name.to_string(), data));
    }
}

/// zip を開く。`exe` は中の実行ファイルの名前。
pub fn unpack_zip(data: &[u8], exe: &str) -> Result<Unpacked, UpdateError> {
    let bad = |e: zip::result::ZipError| UpdateError::BadArchive(e.to_string());
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(bad)?;
    let mut u = Unpacked::default();
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(bad)?;
        if f.is_dir() {
            continue;
        }
        let Some(name) = inner_name(&f.name().map_err(bad)?)? else {
            continue;
        };
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)
            .map_err(|e| UpdateError::BadArchive(e.to_string()))?;
        take(&mut u, exe, &name, buf);
    }
    if u.exe.is_empty() {
        return Err(UpdateError::BadArchive(format!("no {exe}")));
    }
    Ok(u)
}

/// tar.gz を開く。`exe` は中の実行ファイルの名前。
pub fn unpack_tar_gz(data: &[u8], exe: &str) -> Result<Unpacked, UpdateError> {
    let bad = |e: std::io::Error| UpdateError::BadArchive(e.to_string());
    let mut a = tar::Archive::new(flate2::read::GzDecoder::new(data));
    let mut u = Unpacked::default();
    for e in a.entries().map_err(bad)? {
        let mut e = e.map_err(bad)?;
        if !e.header().entry_type().is_file() {
            continue;
        }
        let path = e.path().map_err(bad)?.to_string_lossy().into_owned();
        let Some(name) = inner_name(&path)? else {
            continue;
        };
        let mut buf = Vec::new();
        e.read_to_end(&mut buf).map_err(bad)?;
        take(&mut u, exe, &name, buf);
    }
    if u.exe.is_empty() {
        return Err(UpdateError::BadArchive(format!("no {exe}")));
    }
    Ok(u)
}

/// exe のフォルダに書けるか確かめる。
pub fn check_writable(exe: &Path) -> Result<(), UpdateError> {
    let dir = exe
        .parent()
        .ok_or(UpdateError::NotWritable(exe.to_path_buf()))?;
    let probe = dir.join(format!(".evoeditor-update-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(_) => Err(UpdateError::NotWritable(dir.to_path_buf())),
    }
}

fn with_ext(exe: &Path, ext: &str) -> PathBuf {
    let mut s = exe.as_os_str().to_os_string();
    s.push(ext);
    PathBuf::from(s)
}

/// exe を入れ替える (06 §6.9)。途中で失敗したら元に戻す。
pub fn replace_exe(exe: &Path, new: &[u8]) -> Result<(), UpdateError> {
    let fail = |e: std::io::Error| UpdateError::Replace(e.to_string());
    let tmp = with_ext(exe, ".new");
    let old = with_ext(exe, ".old");
    {
        let mut f = std::fs::File::create(&tmp).map_err(fail)?;
        f.write_all(new).map_err(fail)?;
        f.sync_all().map_err(fail)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(exe)
            .map(|m| m.permissions().mode())
            .unwrap_or(0o755);
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode)).map_err(fail)?;
    }
    if cfg!(windows) {
        // 動いている exe は上書きできないが、名前は変えられる
        let _ = std::fs::remove_file(&old);
        std::fs::rename(exe, &old).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            fail(e)
        })?;
        if let Err(e) = std::fs::rename(&tmp, exe) {
            let _ = std::fs::rename(&old, exe);
            let _ = std::fs::remove_file(&tmp);
            return Err(fail(e));
        }
    } else if let Err(e) = std::fs::rename(&tmp, exe) {
        let _ = std::fs::remove_file(&tmp);
        return Err(fail(e));
    }
    Ok(())
}

/// 添付のファイルを書く (同じフォルダに書いてから名前を変える)。
fn write_attachments(dir: &Path, files: &[(String, Vec<u8>)]) {
    for (name, data) in files {
        let target = dir.join(name);
        let tmp = dir.join(format!("{name}.new"));
        if std::fs::write(&tmp, data).is_ok() && std::fs::rename(&tmp, &target).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// 起動したときに、前の更新の残り (`.old`、`.new`) を消す。
pub fn cleanup(exe: &Path) {
    for ext in [".old", ".new"] {
        let p = with_ext(exe, ext);
        if p.exists() {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// 署名のある `SHA256SUMS` と突き合わせながら、`asset` を落とす。
fn fetch_verified(
    http: &dyn HttpClient,
    rel: &Release,
    asset: &Asset,
    key: Option<&str>,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<Vec<u8>, UpdateError> {
    let key = key.ok_or(UpdateError::NotSigned)?;
    let (Some(sums), Some(sig)) = (&rel.sums, &rel.signature) else {
        return Err(UpdateError::NotSigned);
    };
    let mut quiet = |_: u64, _: Option<u64>| {};
    let sums_data = fetch(http, &sums.url, &mut quiet, cancel)?;
    let sig_data = fetch(http, &sig.url, &mut quiet, cancel)?;
    verify_signature(key, &sums_data, &sig_data)?;
    let data = fetch(http, &asset.url, progress, cancel)?;
    verify_hash(&sums_data, &asset.name, &data)?;
    Ok(data)
}

/// 更新する: 落として、確かめて、入れ替える。
pub fn install(
    http: &dyn HttpClient,
    product: &Product,
    rel: &Release,
    exe: &Path,
    key: Option<&str>,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<(), UpdateError> {
    if let Some(kind) = PackageKind::of(exe, product.name) {
        return Err(UpdateError::Packaged(
            kind.command(product.name, rel.version),
        ));
    }
    if key.is_none() {
        return Err(UpdateError::NotSigned);
    }
    check_writable(exe)?;
    let archive = rel.archive.as_ref().ok_or(UpdateError::NoAsset)?;
    let data = fetch_verified(http, rel, archive, key, progress, cancel)?;
    let inner = exe_name(product.name);
    let unpacked = if archive.name.ends_with(".zip") {
        unpack_zip(&data, &inner)?
    } else {
        unpack_tar_gz(&data, &inner)?
    };
    replace_exe(exe, &unpacked.exe)?;
    if let Some(dir) = exe.parent() {
        write_attachments(dir, &unpacked.attachments);
    }
    Ok(())
}

#[cfg(test)]
mod tests;

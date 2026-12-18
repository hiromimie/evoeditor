//! スワップ (04 §6、ADR-0027、ADR-0030、ADR-0044)。
//!
//! 書き込みと削除は1本のスレッドが届いた順に行う。ファイル名は元のパスのハッシュと
//! プロセスの識別子で作り、パスを平文で名前に出さない。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use evo_core::encoding::TextEncoding;
use evo_core::jobs::{DocId, ServiceEvent, SwapMeta, SwapRequest};
use evo_platform::{ContentHasher, FileSystem, ProcessIdentity};
use evo_text::Text;

use crate::util::{random_hex, write_atomic};

/// スワップの拡張子。
pub const SWAP_EXT: &str = "swp";

/// 「このプロセスが開いている」印の拡張子 (中身は空。ADR-0044)。
pub const OPEN_EXT: &str = "open";

/// パスからスワップの名前の頭を作る (大文字と小文字を区別しない)。
pub fn path_key(path: &Path) -> String {
    let s = path.to_string_lossy().to_lowercase();
    format!("{:016x}", ContentHasher::hash(s.as_bytes()))
}

/// スワップのファイル名。
pub fn swap_name(key: &str, me: ProcessIdentity) -> String {
    format!("{key}-{}-{}.{SWAP_EXT}", me.pid, me.created)
}

/// ファイル名から、頭とプロセスの識別子を読む。
pub fn parse_swap_name(path: &Path) -> Option<(String, ProcessIdentity)> {
    if path.extension()?.to_str()? != SWAP_EXT {
        return None;
    }
    parse_owned_name(path)
}

/// スワップか開いている印のファイル名から、頭とプロセスの識別子を読む。
fn parse_owned_name(path: &Path) -> Option<(String, ProcessIdentity)> {
    let stem = path.file_stem()?.to_str()?;
    let mut it = stem.rsplitn(3, '-');
    let created = it.next()?.parse().ok()?;
    let pid = it.next()?.parse().ok()?;
    let key = it.next()?.to_owned();
    Some((key, ProcessIdentity { pid, created }))
}

/// スワップの中身を作る。
pub fn encode_swap(meta: &SwapMeta, version: u64, text: &Text, me: ProcessIdentity) -> Vec<u8> {
    let mut out = format!(
        "evoeditor-swap 1\npid={}\ncreated={}\nversion={version}\npath={}\nencoding={}\nbom={}\nhash={}\n\n",
        me.pid,
        me.created,
        meta.path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        meta.encoding.name(),
        u8::from(meta.bom),
        meta.original_hash
            .map(|h| format!("{h:016x}"))
            .unwrap_or_default(),
    )
    .into_bytes();
    out.reserve(text.len_bytes());
    for c in text.chunks(0..text.len_bytes()) {
        out.extend_from_slice(c.as_bytes());
    }
    out
}

/// 読んだスワップ。
#[derive(Debug, Clone)]
pub struct SwapFile {
    /// 記録
    pub meta: SwapMeta,
    /// 書いたプロセス
    pub owner: ProcessIdentity,
    /// 本文
    pub text: Text,
}

/// スワップの中身を読む。
pub fn decode_swap(bytes: &[u8]) -> Option<SwapFile> {
    let split = bytes.windows(2).position(|w| w == b"\n\n")?;
    let head = std::str::from_utf8(&bytes[..split]).ok()?;
    let body = std::str::from_utf8(&bytes[split + 2..]).ok()?;
    let mut lines = head.lines();
    if lines.next()? != "evoeditor-swap 1" {
        return None;
    }
    let mut kv = HashMap::new();
    for l in lines {
        let (k, v) = l.split_once('=')?;
        kv.insert(k, v);
    }
    let path = kv.get("path").filter(|p| !p.is_empty()).map(PathBuf::from);
    let encoding = TextEncoding::from_label(kv.get("encoding")?)?;
    Some(SwapFile {
        meta: SwapMeta {
            path,
            encoding,
            bom: kv.get("bom") == Some(&"1"),
            original_hash: kv.get("hash").and_then(|h| u64::from_str_radix(h, 16).ok()),
        },
        owner: ProcessIdentity {
            pid: kv.get("pid")?.parse().ok()?,
            created: kv.get("created")?.parse().ok()?,
        },
        text: Text::from_str(body),
    })
}

/// 依頼の数を数え、閉じるときに書き終えるのを待てるようにする (06 §6.2)。
#[derive(Debug, Default)]
pub struct Pending {
    count: Mutex<usize>,
    idle: Condvar,
}

impl Pending {
    fn add(&self) {
        *self.count.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    }

    fn done(&self) {
        let mut c = self.count.lock().unwrap_or_else(|e| e.into_inner());
        *c = c.saturating_sub(1);
        if *c == 0 {
            self.idle.notify_all();
        }
    }

    /// 渡し済みの依頼を書き終えるまで待つ (上限つき)。
    pub fn wait_idle(&self, limit: Duration) {
        let c = self.count.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self.idle.wait_timeout_while(c, limit, |c| *c > 0);
    }
}

/// スワップのスレッドへの窓口。
#[derive(Debug, Clone)]
pub struct SwapHandle {
    tx: Sender<SwapRequest>,
    pending: Arc<Pending>,
}

impl SwapHandle {
    /// 依頼する。
    pub fn send(&self, req: SwapRequest) {
        self.pending.add();
        if self.tx.send(req).is_err() {
            self.pending.done();
        }
    }

    /// 書き終えるまで待つ。
    pub fn wait_idle(&self, limit: Duration) {
        self.pending.wait_idle(limit);
    }
}

struct Written {
    file: PathBuf,
    version: u64,
}

/// スワップのスレッドを起こす。
pub fn spawn(
    fs: Arc<dyn FileSystem>,
    dir: PathBuf,
    me: ProcessIdentity,
    events: Sender<ServiceEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> SwapHandle {
    let (tx, rx) = std::sync::mpsc::channel::<SwapRequest>();
    let pending = Arc::new(Pending::default());
    let p2 = pending.clone();
    std::thread::Builder::new()
        .name("evo-swap".into())
        .spawn(move || run(fs.as_ref(), &dir, me, &rx, &events, wake.as_ref(), &p2))
        .expect("スワップのスレッドを起こせる");
    SwapHandle { tx, pending }
}

fn run(
    fs: &dyn FileSystem,
    dir: &Path,
    me: ProcessIdentity,
    rx: &Receiver<SwapRequest>,
    events: &Sender<ServiceEvent>,
    wake: &(dyn Fn() + Send + Sync),
    pending: &Pending,
) {
    let mut written: HashMap<DocId, Written> = HashMap::new();
    let mut untitled: HashMap<DocId, String> = HashMap::new();
    let mut last_ok: HashMap<DocId, bool> = HashMap::new();
    while let Ok(req) = rx.recv() {
        match req {
            SwapRequest::Write {
                doc,
                version,
                text,
                meta,
            } => {
                let key = match &meta.path {
                    Some(p) => path_key(p),
                    None => untitled
                        .entry(doc)
                        .or_insert_with(|| format!("untitled{}", &random_hex()[..8]))
                        .clone(),
                };
                let file = dir.join(swap_name(&key, me));
                let encrypt = meta
                    .path
                    .as_ref()
                    .and_then(|p| fs.metadata(p).ok())
                    .is_some_and(|m| m.encrypted);
                let bytes = encode_swap(&meta, version, &text, me);
                let ok = fs.create_dir_all(dir, true).is_ok()
                    && write_atomic(fs, &file, &bytes, encrypt, true).is_ok();
                if ok {
                    if let Some(old) = written.get(&doc)
                        && old.file != file
                    {
                        let _ = fs.remove(&old.file);
                    }
                    written.insert(doc, Written { file, version });
                }
                if last_ok.insert(doc, ok) != Some(ok) {
                    let _ = events.send(ServiceEvent::SwapStatus { doc, ok });
                    wake();
                }
            }
            SwapRequest::Delete { doc, up_to } => {
                if let Some(w) = written.get(&doc)
                    && w.version <= up_to
                {
                    let _ = fs.remove(&w.file);
                    written.remove(&doc);
                }
            }
            _ => {}
        }
        pending.done();
    }
}

/// ほかの生きているプロセスが、同じパスを開いているか (スワップか開いている印がある。ADR-0044)。
pub fn open_elsewhere(fs: &dyn FileSystem, dir: &Path, path: &Path, me: ProcessIdentity) -> bool {
    let key = path_key(path);
    let Ok(files) = fs.list_files(dir) else {
        return false;
    };
    files.iter().any(|f| {
        parse_owned_name(f).is_some_and(|(k, owner)| k == key && owner != me && owner.is_alive())
    })
}

/// このプロセスがパスを開いた印を置く。前に開いていたファイルの印は消す (v0.1 は1つの文書だけを開く)。
pub fn mark_open(fs: &dyn FileSystem, dir: &Path, path: &Path, me: ProcessIdentity) {
    release_open_marks(fs, dir, me);
    let name = format!("{}-{}-{}.{OPEN_EXT}", path_key(path), me.pid, me.created);
    if fs.create_dir_all(dir, true).is_ok() {
        let _ = write_atomic(fs, &dir.join(name), b"", false, true);
    }
}

/// このプロセスの開いている印と、終わったプロセスの印を消す。
pub fn release_open_marks(fs: &dyn FileSystem, dir: &Path, me: ProcessIdentity) {
    let Ok(files) = fs.list_files(dir) else {
        return;
    };
    for f in files {
        if f.extension().and_then(|e| e.to_str()) != Some(OPEN_EXT) {
            continue;
        }
        if let Some((_, owner)) = parse_owned_name(&f)
            && (owner == me || !owner.is_alive())
        {
            let _ = fs.remove(&f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_roundtrip() {
        let me = ProcessIdentity {
            pid: 12,
            created: 345,
        };
        let meta = SwapMeta {
            path: Some(PathBuf::from(r"C:\a\日本.txt")),
            encoding: TextEncoding::from_label("shift_jis").unwrap(),
            bom: false,
            original_hash: Some(0xabc),
        };
        let text = Text::from_str("x\r\n\n\ny");
        let b = encode_swap(&meta, 7, &text, me);
        let f = decode_swap(&b).unwrap();
        assert_eq!(f.meta, meta);
        assert_eq!(f.owner, me);
        assert_eq!(f.text.to_string_lossless(), "x\r\n\n\ny");
        let name = dir_name(&meta, me);
        let (k, o) = parse_swap_name(Path::new(&name)).unwrap();
        assert_eq!(k, path_key(meta.path.as_ref().unwrap()));
        assert_eq!(o, me);
        assert!(!name.contains("日本"));
    }

    fn dir_name(meta: &SwapMeta, me: ProcessIdentity) -> String {
        swap_name(&path_key(meta.path.as_ref().unwrap()), me)
    }

    #[test]
    fn key_ignores_case() {
        assert_eq!(
            path_key(Path::new(r"C:\A\B.txt")),
            path_key(Path::new(r"c:\a\b.TXT"))
        );
    }
}

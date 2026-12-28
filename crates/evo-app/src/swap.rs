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
use evo_platform::{ContentHasher, FileSystem, FsResult, ProcessIdentity, WriteHandle};
use evo_text::Text;

use crate::util::{guarded, random_hex, write_atomic, write_atomic_with};

/// スワップの拡張子。
pub const SWAP_EXT: &str = "swp";

/// 「このプロセスが開いている」印の拡張子 (中身は空。ADR-0044)。
pub const OPEN_EXT: &str = "open";

/// パスからスワップの名前の頭を作る。同じファイルを指す書き方の違いは、OS に合わせてならす。
pub fn path_key(path: &Path) -> String {
    let key = evo_core::paths::key(path);
    let s = key.to_string_lossy();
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

/// 見出しのパスの行。パスに改行があれば逃がし、別の名前で書く (見出しは改行で区切るため)。
fn path_line(path: &str) -> String {
    if !path.contains(['\n', '\r']) {
        return format!("path={path}");
    }
    let p = path
        .replace('\\', r"\\")
        .replace('\n', r"\n")
        .replace('\r', r"\r");
    format!("path-escaped={p}")
}

/// `path_line` で逃がしたパスを戻す。
fn unescape_path(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        out.push(match c {
            '\\' => match it.next()? {
                '\\' => '\\',
                'n' => '\n',
                'r' => '\r',
                _ => return None,
            },
            c => c,
        });
    }
    Some(out)
}

/// スワップの中身を書く。本文は塊のまま順に書き、全体の写しを作らない (04 §6、ADR-0092)。
pub fn write_swap(
    out: &mut dyn WriteHandle,
    meta: &SwapMeta,
    version: u64,
    text: &Text,
    me: ProcessIdentity,
) -> FsResult<()> {
    /// まとめて書く大きさ (塊は 1KB ほどなので、1つずつ書くと呼び出しが多すぎる)。
    const PART: usize = 1 << 18;
    let mut buf = format!(
        "evoeditor-swap 1\npid={}\ncreated={}\nversion={version}\n{}\nencoding={}\ncodes={}\nbom={}\nhash={}\n\n",
        me.pid,
        me.created,
        meta.path
            .as_ref()
            .map_or_else(|| "path=".into(), |p| path_line(&p.to_string_lossy())),
        meta.encoding.name(),
        meta.encoding.codes_text(),
        u8::from(meta.bom),
        meta.original_hash
            .map(|h| format!("{h:016x}"))
            .unwrap_or_default(),
    )
    .into_bytes();
    for c in text.chunks(0..text.len_bytes()) {
        buf.extend_from_slice(c.as_bytes());
        if buf.len() >= PART {
            out.write_all(&buf)?;
            buf.clear();
        }
    }
    out.write_all(&buf)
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
    let path = match kv.get("path-escaped") {
        Some(p) => Some(PathBuf::from(unescape_path(p)?)),
        None => kv.get("path").filter(|p| !p.is_empty()).map(PathBuf::from),
    };
    let encoding = TextEncoding::from_label(kv.get("encoding")?)?
        .with_codes_text(kv.get("codes").unwrap_or(&""));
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
    let mut writer = Writer {
        fs,
        dir,
        me,
        written: HashMap::new(),
        untitled: HashMap::new(),
    };
    let mut last_ok: HashMap<DocId, bool> = HashMap::new();
    while let Ok(req) = rx.recv() {
        match req {
            SwapRequest::Write {
                doc,
                version,
                text,
                meta,
            } => {
                let ok = guarded("スワップ", || writer.write(doc, version, &text, &meta))
                    .unwrap_or(false);
                if last_ok.insert(doc, ok) != Some(ok) {
                    let _ = events.send(ServiceEvent::SwapStatus { doc, ok });
                    wake();
                }
            }
            SwapRequest::Delete { doc, up_to } => {
                guarded("スワップ", || writer.delete(doc, up_to));
            }
            _ => {}
        }
        // 書けなくても数える。数え残すと、終わるときに待ち続ける
        pending.done();
    }
}

/// スワップを書く側の持ち物。
struct Writer<'a> {
    fs: &'a dyn FileSystem,
    dir: &'a Path,
    me: ProcessIdentity,
    written: HashMap<DocId, Written>,
    /// 名前のない文書の、名前の頭
    untitled: HashMap<DocId, String>,
}

impl Writer<'_> {
    /// 書く。書けたら真。
    fn write(&mut self, doc: DocId, version: u64, text: &Text, meta: &SwapMeta) -> bool {
        let (fs, me) = (self.fs, self.me);
        let key = match &meta.path {
            Some(p) => path_key(p),
            None => self
                .untitled
                .entry(doc)
                .or_insert_with(|| format!("untitled{}", &random_hex()[..8]))
                .clone(),
        };
        let file = self.dir.join(swap_name(&key, me));
        let encrypt = meta
            .path
            .as_ref()
            .and_then(|p| fs.metadata(p).ok())
            .is_some_and(|m| m.encrypted);
        let ok = fs.create_dir_all(self.dir, true).is_ok()
            && write_atomic_with(fs, &file, encrypt, true, |h| {
                write_swap(h, meta, version, text, me)
            })
            .is_ok();
        if ok {
            if let Some(old) = self.written.get(&doc)
                && old.file != file
            {
                let _ = fs.remove(&old.file);
            }
            self.written.insert(doc, Written { file, version });
        }
        ok
    }

    /// `up_to` 版までのスワップを消す。
    fn delete(&mut self, doc: DocId, up_to: u64) {
        if let Some(w) = self.written.get(&doc)
            && w.version <= up_to
        {
            let _ = self.fs.remove(&w.file);
            self.written.remove(&doc);
        }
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

/// このプロセスがファイルを開いている印 (ADR-0044)。開いている文書ごとに1つ置く。
#[derive(Debug)]
pub struct OpenMarks {
    dir: PathBuf,
    me: ProcessIdentity,
    /// 文書と、置いた印のパスの頭
    held: Mutex<HashMap<DocId, String>>,
}

impl OpenMarks {
    /// 作る。`dir` はスワップの置き場所。
    pub fn new(dir: PathBuf, me: ProcessIdentity) -> Self {
        Self {
            dir,
            me,
            held: Mutex::default(),
        }
    }

    /// ほかの生きているプロセスが、同じパスを開いているか。
    pub fn elsewhere(&self, fs: &dyn FileSystem, path: &Path) -> bool {
        open_elsewhere(fs, &self.dir, path, self.me)
    }

    fn file(&self, key: &str) -> PathBuf {
        let me = self.me;
        self.dir
            .join(format!("{key}-{}-{}.{OPEN_EXT}", me.pid, me.created))
    }

    /// 文書がパスを開いた印を置く。同じ文書が前に置いた別のパスの印は消す。
    pub fn mark(&self, fs: &dyn FileSystem, doc: DocId, path: &Path) {
        let key = path_key(path);
        // 置くのと消すのが入れ替わらないよう、書き終えるまで放さない
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if held.get(&doc) == Some(&key) {
            return;
        }
        if fs.create_dir_all(&self.dir, true).is_ok() {
            let _ = write_atomic(fs, &self.file(&key), b"", false, true);
        }
        let old = held.insert(doc, key);
        self.drop_unused(fs, &held, old);
    }

    /// 文書のファイルの場所が変わった。印を置いていれば、新しいパスの印に替える。
    pub fn moved(&self, fs: &dyn FileSystem, doc: DocId, path: &Path) {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let marked = held.contains_key(&doc);
        drop(held);
        if marked {
            self.mark(fs, doc, path);
        }
    }

    /// 文書を閉じた。
    pub fn release(&self, fs: &dyn FileSystem, doc: DocId) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let old = held.remove(&doc);
        self.drop_unused(fs, &held, old);
    }

    /// どの文書も使わなくなった印を消す。
    fn drop_unused(&self, fs: &dyn FileSystem, held: &HashMap<DocId, String>, old: Option<String>) {
        if let Some(k) = old
            && !held.values().any(|h| *h == k)
        {
            let _ = fs.remove(&self.file(&k));
        }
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
            encoding: TextEncoding::from_label("shift_jis")
                .unwrap()
                .with_codes_text("9ad9=eee0"),
            bom: false,
            original_hash: Some(0xabc),
        };
        let text = Text::from_str("x\r\n\n\ny");
        let fs = evo_testkit::FakeFs::new();
        let file = Path::new(if cfg!(windows) { "C:\\s.swp" } else { "/s.swp" });
        fs.mkdir(file.parent().unwrap());
        let mut h = fs.create_new(file).unwrap();
        write_swap(h.as_mut(), &meta, 7, &text, me).unwrap();
        let f = decode_swap(&fs.get(file).unwrap()).unwrap();
        assert_eq!(f.meta, meta);
        assert_eq!(f.meta.encoding.codes_text(), "9ad9=eee0");
        assert_eq!(f.owner, me);
        assert_eq!(f.text.to_string_lossless(), "x\r\n\n\ny");
        let name = dir_name(&meta, me);
        let (k, o) = parse_swap_name(Path::new(&name)).unwrap();
        assert_eq!(k, path_key(meta.path.as_ref().unwrap()));
        assert_eq!(o, me);
        assert!(!name.contains("日本"));
    }

    /// パスに改行があっても、見出しと本文を取り違えない。
    #[test]
    fn swap_keeps_a_path_with_newlines() {
        let me = ProcessIdentity { pid: 1, created: 2 };
        let fs = evo_testkit::FakeFs::new();
        let file = Path::new(if cfg!(windows) { "C:\\s.swp" } else { "/s.swp" });
        fs.mkdir(file.parent().unwrap());
        for p in ["/w/a\n\nhash=1\nb.txt", "/w/a\\n\r", r"/w/a\nb"] {
            let meta = SwapMeta {
                path: Some(PathBuf::from(p)),
                encoding: TextEncoding::Utf8,
                bom: true,
                original_hash: None,
            };
            let _ = fs.remove(file);
            let mut h = fs.create_new(file).unwrap();
            write_swap(h.as_mut(), &meta, 1, &Text::from_str("本文\n\n"), me).unwrap();
            drop(h);
            let f = decode_swap(&fs.get(file).unwrap()).unwrap();
            assert_eq!(f.meta, meta);
            assert_eq!(f.text.to_string_lossless(), "本文\n\n");
        }
    }

    fn dir_name(meta: &SwapMeta, me: ProcessIdentity) -> String {
        swap_name(&path_key(meta.path.as_ref().unwrap()), me)
    }

    #[test]
    fn key_follows_the_case_rule_of_the_os() {
        assert_eq!(
            path_key(Path::new(r"C:\A\B.txt")) == path_key(Path::new(r"c:\a\b.TXT")),
            cfg!(any(windows, target_os = "macos"))
        );
    }

    /// 印は開いている文書の数だけ残り、閉じた分だけ消える (ADR-0092)。
    #[test]
    fn each_document_keeps_its_own_mark() {
        let fs = evo_testkit::FakeFs::new();
        let root = PathBuf::from(if cfg!(windows) { "C:\\s" } else { "/s" });
        let at = |n: &str| root.join(n);
        let marks = OpenMarks::new(at("swap"), ProcessIdentity { pid: 1, created: 2 });
        let count = || fs.names_in(at("swap")).len();
        let has = |p: &str| {
            let key = path_key(&at(p));
            fs.names_in(at("swap")).iter().any(|n| n.starts_with(&key))
        };
        marks.mark(&fs, DocId(1), &at("a"));
        marks.mark(&fs, DocId(2), &at("b"));
        assert!(has("a") && has("b"));
        // 名前を付けて保存した
        marks.mark(&fs, DocId(2), &at("c"));
        assert!(has("a") && !has("b") && has("c"));
        // 同じファイルを2つの文書で開いた
        marks.mark(&fs, DocId(3), &at("a"));
        marks.release(&fs, DocId(1));
        assert!(has("a"));
        marks.release(&fs, DocId(3));
        marks.release(&fs, DocId(3));
        assert_eq!((has("a"), count()), (false, 1));
    }

    /// 1つの依頼で panic しても、次の依頼を続け、待つ側を止めたままにしない (ADR-0092)。
    #[test]
    fn a_panic_does_not_stop_the_thread() {
        use evo_testkit::Op;
        let fs = Arc::new(evo_testkit::FakeFs::new());
        let dir = PathBuf::from(if cfg!(windows) { "C:\\s" } else { "/s" });
        let me = ProcessIdentity { pid: 1, created: 2 };
        let (tx, rx) = std::sync::mpsc::channel();
        let h = spawn(fs.clone(), dir.clone(), me, tx, Arc::new(|| {}));
        let write = |version| SwapRequest::Write {
            doc: DocId(1),
            version,
            text: Text::from_str("abc"),
            meta: SwapMeta {
                path: None,
                encoding: TextEncoding::Utf8,
                bom: false,
                original_hash: None,
            },
        };
        fs.before(Op::CreateNew, "", |_| panic!("試験の panic"));
        let limit = Duration::from_secs(20);
        let started = std::time::Instant::now();
        h.send(write(1));
        h.wait_idle(limit);
        h.send(write(2));
        h.wait_idle(limit);
        assert!(started.elapsed() < limit);
        let ok: Vec<bool> = rx
            .try_iter()
            .filter_map(|e| match e {
                ServiceEvent::SwapStatus { ok, .. } => Some(ok),
                _ => None,
            })
            .collect();
        assert_eq!(ok, [false, true]);
        assert!(fs.names_in(&dir).iter().any(|n| n.ends_with(".swp")));
    }
}

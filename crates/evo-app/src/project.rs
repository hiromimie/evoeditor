//! プロジェクト全体の検索のジョブ (04 §7.2、FR-204)。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use evo_core::jobs::{
    FileHits, Hit, JobOutcome, JobRequest, ListFiles, NameHits, NameSearch, ProjectReplace,
    ProjectSearch, ProjectSummary, ServiceEvent,
};
use evo_core::paths::key;
use evo_core::search::{SearchQuery, Searcher};
use evo_core::{language, names};
use evo_platform::FileSystem;
use evo_text::Text;
use evo_workspace::{FileFilter, IgnoreRules, walk_files};

use crate::jobs::{JobEnv, helper_name};
use crate::load::{load_simple, load_simple_from, read_full};

/// 結果の行に出す、一致の前の最大の文字数。
const BEFORE: usize = 40;
/// 結果の行に出す最大の文字数。
const PREVIEW: usize = 200;
/// 途中の結果を送る間隔。
const BATCH_EVERY: Duration = Duration::from_millis(150);

/// 探すスレッドの数の上限 (04 §7.2、ADR-0090)。
const MAX_WORKERS: usize = 8;
/// 一覧を集める側が、探す側より先に進んでよいファイルの数。
const AHEAD: usize = 1024;
/// 次のファイルのために持っておく、読む場所の大きさの上限 (バイト)。
const KEEP_BUF: usize = 1 << 20;
/// 言語を決めるために見る、1行目の長さの上限 (バイト)。
const FIRST_LINE: usize = 256;

/// 1つのファイルを探した結果。
struct Found {
    path: PathBuf,
    /// 出す行と、その行の最初の一致がファイルの中で何番目か
    hits: Vec<(usize, Hit)>,
    /// 一致の数。`None` は飛ばした (大きすぎるか、テキストでない)
    count: Option<usize>,
}

/// 探す。途中の結果は `ServiceEvent::Partial` で送り、終わりの集計を返す。
///
/// 一覧を集めるスレッドと、読んで探す何本かのスレッドに分け、呼んだスレッドが結果を一覧の
/// 順に並べ直す。件数の上限も一覧の順に数えるので、1本で探したときと同じ結果になる。
pub fn search(
    env: &JobEnv,
    req: &JobRequest,
    p: &ProjectSearch,
    cancel: &AtomicBool,
) -> JobOutcome {
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_WORKERS);
    search_with(env, req, p, cancel, workers)
}

fn search_with(
    env: &JobEnv,
    req: &JobRequest,
    p: &ProjectSearch,
    cancel: &AtomicBool,
    workers: usize,
) -> JobOutcome {
    let fs = env.fs.as_ref();
    let mut sum = ProjectSummary::default();
    let searcher = match p.query.compile(p.cache_bytes) {
        Ok(s) => s,
        Err(e) => {
            sum.error = Some(e.0);
            return JobOutcome::ProjectDone(sum);
        }
    };
    let filter = match FileFilter::new(&p.root, &p.files) {
        Ok(f) => f,
        Err(e) => {
            sum.error = Some(e);
            return JobOutcome::ProjectDone(sum);
        }
    };
    let rules = (!p.include_ignored).then(|| IgnoreRules::for_dir(fs, &p.root, env.global_ignores));
    let open: HashMap<PathBuf, &Text> = p.open.iter().map(|(o, t)| (key(o), t)).collect();
    // 上限に達したら立てる。取り消しと合わせて、どのスレッドも次のファイルの前に見る
    let enough = AtomicBool::new(false);
    let halted = || enough.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed);

    let send = |batch: &mut Vec<FileHits>| {
        if batch.is_empty() {
            return;
        }
        let _ = env.tx.send(ServiceEvent::Partial {
            id: req.id,
            outcome: JobOutcome::ProjectHits(std::mem::take(batch)),
        });
        (env.wake)();
    };
    let mut batch: Vec<FileHits> = Vec::new();
    let mut last = Instant::now();
    let mut total = 0usize;
    in_parallel(
        workers,
        &halted,
        |found| {
            walk_files(fs, &p.root, &p.exclude, rules, &mut |path| {
                !filter.accepts(path) || found(path)
            });
        },
        Vec::new,
        |buf, path| search_file(fs, p, &searcher, &open, path, buf),
        |found| {
            if let Some(f) = found
                && !sum.capped
            {
                if let Some(count) = f.count {
                    sum.files += 1;
                    let left = p.cap - total;
                    let hits: Vec<Hit> = f
                        .hits
                        .into_iter()
                        .take_while(|(first, _)| *first < left)
                        .map(|(_, h)| h)
                        .collect();
                    total += count.min(left);
                    if !hits.is_empty() {
                        batch.push(FileHits { path: f.path, hits });
                    }
                    if total >= p.cap {
                        sum.capped = true;
                        enough.store(true, Ordering::Relaxed);
                    }
                } else {
                    sum.skipped += 1;
                }
            }
            if last.elapsed() >= BATCH_EVERY {
                send(&mut batch);
                last = Instant::now();
            }
        },
    );
    send(&mut batch);
    sum.stopped = !sum.capped && cancel.load(Ordering::Relaxed);
    JobOutcome::ProjectDone(sum)
}

/// ファイルの一覧を集めるスレッドと、1つずつ調べる `workers` 本のスレッドを動かし、結果を一覧の順に
/// `each` へ渡す。`each` は呼んだスレッドで動き、結果がなくても `BATCH_EVERY` ごとに `None` で呼ぶ。
/// `init` は、調べるスレッドごとに持つものを作る。
fn in_parallel<S, T: Send>(
    workers: usize,
    halted: &(dyn Fn() -> bool + Sync),
    list: impl FnOnce(&mut dyn FnMut(&Path) -> bool) + Send,
    init: impl Fn() -> S + Sync,
    work: impl Fn(&mut S, PathBuf) -> T + Sync,
    mut each: impl FnMut(Option<T>),
) {
    std::thread::scope(|s| {
        let (path_tx, path_rx) = mpsc::sync_channel::<(usize, PathBuf)>(AHEAD);
        let (found_tx, found_rx) = mpsc::channel::<(usize, T)>();
        // 探すスレッドがすべて終わったら受け口が消え、一覧を集める側も止まるように、
        // 受け口は探すスレッドだけが持つ
        let path_rx = Arc::new(Mutex::new(path_rx));
        let (init, work) = (&init, &work);
        for n in 0..workers.max(1) {
            let (path_rx, found_tx) = (path_rx.clone(), found_tx.clone());
            let r = std::thread::Builder::new()
                .name(helper_name("search", n))
                .spawn_scoped(s, move || {
                    let mut own = init();
                    loop {
                        let next = path_rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok((i, path)) = next else {
                            return;
                        };
                        // 止まるときも、一覧を集める側を待たせないよう受け取り続ける
                        if !halted() {
                            let _ = found_tx.send((i, work(&mut own, path)));
                        }
                    }
                });
            // 1本でも動けば続ける
            if let Err(e) = r {
                assert!(n > 0, "検索のスレッドを起こせない: {e}");
                break;
            }
        }
        drop((path_rx, found_tx));
        std::thread::Builder::new()
            .name(helper_name("search-list", 0))
            .spawn_scoped(s, move || {
                let mut i = 0;
                list(&mut |path| {
                    if halted() {
                        return false;
                    }
                    i += 1;
                    path_tx.send((i - 1, path.to_path_buf())).is_ok()
                });
            })
            .expect("検索のスレッドを起こせない");

        // 前のファイルの結果を待っているもの
        let mut waiting: BTreeMap<usize, T> = BTreeMap::new();
        let mut next = 0usize;
        loop {
            match found_rx.recv_timeout(BATCH_EVERY) {
                Ok((i, f)) => {
                    waiting.insert(i, f);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => each(None),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            while let Some(f) = waiting.remove(&next) {
                next += 1;
                each(Some(f));
            }
        }
    });
}

/// 定義か使っている所を名前で探す (04 §11.3.4、ADR-0104)。
pub fn find_name(env: &JobEnv, p: &NameSearch, cancel: &AtomicBool) -> JobOutcome {
    let fs = env.fs.as_ref();
    let query = SearchQuery {
        pattern: p.name.clone(),
        case_sensitive: names::case_matters(p.language),
        ..Default::default()
    };
    // 名前だけの検索なので、組み立てに失敗しない
    let Ok(searcher) = query.compile(p.cache_bytes) else {
        return JobOutcome::Names(NameHits::default());
    };
    let open: HashMap<PathBuf, &Text> = p.open.iter().map(|(o, t)| (key(o), t)).collect();
    let rules = IgnoreRules::for_dir(fs, &p.root, env.global_ignores);
    let enough = AtomicBool::new(false);
    let halted = || enough.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed);
    let current = key(&p.path);
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_WORKERS);
    let mut found: Vec<FileHits> = Vec::new();
    let mut total = 0usize;
    in_parallel(
        workers,
        &halted,
        |visit| {
            // 今の文書は、フォルダの外にあっても、無視のルールに当たっても探す
            if !visit(&p.path) {
                return;
            }
            walk_files(fs, &p.root, &p.exclude, Some(rules), &mut |path| {
                key(path) == current || !may_be_family(path, p.language) || visit(path)
            });
        },
        || (evo_syntax::Engine::new(), Vec::new()),
        |(engine, buf), path| {
            let text = match open.get(&key(&path)) {
                Some(t) => (*t).clone(),
                None => match read_if(fs, &path, p.max_file, &searcher, buf) {
                    Scanned::Text(t) => t,
                    Scanned::NoMatch | Scanned::Skipped => return None,
                },
            };
            let language = if key(&path) == current {
                p.language
            } else {
                let mut end = text.line_end(0).min(FIRST_LINE);
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                let first = text.slice_to_string(0..end);
                language::detect(Some(&path), Some(&first))
                    .map(|l| l.id)
                    .filter(|l| names::same_family(l, p.language))?
            };
            if text.len_bytes() as u64 > p.max_file || searcher.find_from(&text, 0).is_none() {
                return None;
            }
            let hits: Vec<Hit> = engine
                .named(language, &text, &p.name, p.definitions)?
                .into_iter()
                .map(|at| {
                    let line = text.line_of(at);
                    let column = at - text.line_start(line);
                    Hit {
                        line,
                        column,
                        preview: preview(&text, line, column),
                    }
                })
                .collect();
            (!hits.is_empty()).then_some(FileHits { path, hits })
        },
        |f| {
            if let Some(mut f) = f.flatten()
                && total < p.cap
            {
                f.hits.truncate(p.cap - total);
                total += f.hits.len();
                found.push(f);
                if total >= p.cap {
                    enough.store(true, Ordering::Relaxed);
                }
            }
        },
    );
    if cancel.load(Ordering::Relaxed) {
        return JobOutcome::Cancelled;
    }
    sort_by_nearness(&mut found, &p.path);
    JobOutcome::Names(NameHits {
        root: p.root.clone(),
        files: found,
        capped: total >= p.cap,
    })
}

/// `language` と名前を使い合う言語のファイルかもしれないか。拡張子がなければ、1行目を読むまで決めない。
fn may_be_family(path: &Path, language: &str) -> bool {
    match language::detect(Some(path), None) {
        Some(l) => names::same_family(l.id, language),
        None => path.extension().is_none(),
    }
}

/// 今の文書、同じフォルダ、パスの共通する部分が長いファイル、の順に並べる。
fn sort_by_nearness(files: &mut [FileHits], current: &Path) {
    let dir = |p: &Path| p.parent().map_or_default(key);
    let (here, home) = (key(current), dir(current));
    let common = |d: &Path| {
        d.components()
            .zip(home.components())
            .take_while(|(a, b)| a == b)
            .count()
    };
    files.sort_by_cached_key(|f| {
        let d = dir(&f.path);
        (
            key(&f.path) != here,
            d != home,
            std::cmp::Reverse(common(&d)),
            f.path.clone(),
        )
    });
}

/// 1つのファイルを読んで探す。開いている文書は、保存前の本文で探す。
fn search_file(
    fs: &dyn FileSystem,
    p: &ProjectSearch,
    searcher: &Searcher,
    open: &HashMap<PathBuf, &Text>,
    path: PathBuf,
    buf: &mut Vec<u8>,
) -> Found {
    let opened = (!open.is_empty())
        .then(|| open.get(&key(&path)))
        .flatten()
        .map(|t| (*t).clone());
    let none = |path, count| Found {
        path,
        hits: Vec::new(),
        count,
    };
    let text = match opened {
        Some(t) => t,
        None => match read_if(fs, &path, p.max_file, searcher, buf) {
            Scanned::Text(t) => t,
            Scanned::NoMatch => return none(path, Some(0)),
            Scanned::Skipped => return none(path, None),
        },
    };
    let m = searcher.find_all(&text, p.cap);
    let mut hits = Vec::new();
    let mut prev_line = usize::MAX;
    for (i, r) in m.ranges.iter().enumerate() {
        let line = text.line_of(r.start);
        if line == prev_line {
            continue; // 1行に1件だけ出す
        }
        prev_line = line;
        let column = r.start - text.line_start(line);
        hits.push((
            i,
            Hit {
                line,
                column,
                preview: preview(&text, line, column),
            },
        ));
    }
    Found {
        path,
        hits,
        count: Some(m.ranges.len()),
    }
}

/// ファイル名で開くための一覧を集める (05 §3.2.3)。途中の結果は `ServiceEvent::Partial` で送る。
/// .gitignore などと `tree.exclude` に当たるものは外す。
pub fn list_files(
    env: &JobEnv,
    req: &JobRequest,
    l: &ListFiles,
    cancel: &AtomicBool,
) -> JobOutcome {
    let fs = env.fs.as_ref();
    let rules = IgnoreRules::for_dir(fs, &l.root, env.global_ignores);
    let mut batch: Vec<std::path::PathBuf> = Vec::new();
    let mut last = Instant::now();
    let mut total = 0usize;
    let mut capped = false;
    let send = |batch: &mut Vec<std::path::PathBuf>| {
        if batch.is_empty() {
            return;
        }
        let _ = env.tx.send(ServiceEvent::Partial {
            id: req.id,
            outcome: JobOutcome::FileList(std::mem::take(batch)),
        });
        (env.wake)();
    };
    walk_files(fs, &l.root, &l.exclude, Some(rules), &mut |path| {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        if total >= l.cap {
            capped = true;
            return false;
        }
        if let Some(rel) = evo_core::paths::relative(path, &l.root) {
            batch.push(rel);
            total += 1;
        }
        if last.elapsed() >= BATCH_EVERY {
            send(&mut batch);
            last = Instant::now();
        }
        true
    });
    send(&mut batch);
    JobOutcome::FileListDone(capped)
}

/// 全体検索で読んだ結果。
enum Scanned {
    /// 一致があるかもしれないので、文字に直した本文
    Text(Text),
    /// 文字に直すまでもなく、一致がない
    NoMatch,
    /// 大きすぎるか、読めないか、テキストでない
    Skipped,
}

/// ファイルを読む。バイトのまま一致がないと言い切れるなら、文字に直さない (04 §7.2、ADR-0104)。
/// `buf` は使い回す置き場。
fn read_if(
    fs: &dyn FileSystem,
    path: &Path,
    max: u64,
    searcher: &Searcher,
    buf: &mut Vec<u8>,
) -> Scanned {
    let mut scan = || {
        let mut h = fs.open_read(path).ok()?;
        let meta = h.meta().ok()?;
        if meta.is_dir || meta.size > max {
            return None;
        }
        if searcher.can_filter() {
            let size = usize::try_from(meta.size).ok()?;
            // 読んでいる間に伸びたことが分かるように、1バイト多く読む
            buf.resize(size + 1, 0);
            let n = read_full(h.as_mut(), buf).ok()?;
            if n == size && !searcher.may_match(&buf[..n]) {
                return Some(Scanned::NoMatch);
            }
            h.seek(0).ok()?;
        }
        load_simple_from(h, path, None)
            .ok()
            .map(|l| Scanned::Text(l.text))
    };
    let found = scan();
    // 大きいファイルの分の場所を、次のファイルのために持ち続けない
    if buf.capacity() > KEEP_BUF {
        *buf = Vec::new();
    }
    found.unwrap_or(Scanned::Skipped)
}

/// 結果の行に出す、行の中身。一致の前は `BEFORE` 文字までにし、全体を `PREVIEW` 文字までにする。
fn preview(text: &Text, line: usize, column: usize) -> String {
    let start = text.line_start(line);
    let end = text.line_end(line);
    let s = text.slice_to_string(start..end);
    let col = column.min(s.len());
    let col = (0..=col)
        .rev()
        .find(|&i| s.is_char_boundary(i))
        .unwrap_or(0);
    let before: Vec<char> = s[..col].chars().collect();
    let skip = before.len().saturating_sub(BEFORE);
    let head: String = before[skip..].iter().collect();
    let head = if skip > 0 { format!("…{head}") } else { head };
    let tail: String = s[col..].chars().take(PREVIEW).collect();
    let out = format!("{head}{tail}");
    out.trim_start().to_string()
}

/// プロジェクト全体の置換で、開いていないファイルを書き換えて保存する (v0.4.8。ADR-0065)。
/// 文字コード、BOM、改行は開いたときのまま保ち、保存は今の手順 (04 §5.1) で行う。
pub fn replace_in_files(env: &JobEnv, p: &ProjectReplace, cancel: &AtomicBool) -> JobOutcome {
    use evo_core::jobs::{ReplaceSkip, ReplaceSummary};
    let fs = env.fs.as_ref();
    let mut sum = ReplaceSummary::default();
    let searcher = match (p.files.is_empty(), p.query.compile(p.cache_bytes)) {
        (true, _) => None,
        (false, Ok(s)) => Some(s),
        (false, Err(_)) => return JobOutcome::Replaced(sum),
    };
    for (path, lines) in p.files.iter().filter(|_| searcher.is_some()) {
        let Some(searcher) = &searcher else {
            break;
        };
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let l = match load_simple(fs, path, None) {
            Ok(l) if l.is_faithful() => l,
            _ => {
                sum.skipped.push((path.clone(), ReplaceSkip::Unreadable));
                continue;
            }
        };
        let eol = l.eols.dominant(p.default_eol);
        let Some((cs, n)) =
            searcher.replace_on_lines(&l.text, &p.replacement, eol, lines, usize::MAX / 2)
        else {
            sum.skipped.push((path.clone(), ReplaceSkip::Changed));
            continue;
        };
        let mut text = l.text.clone();
        cs.apply(&mut text);
        save_replaced(env, p.history, path, &l, text, n, &mut sum);
    }
    // 範囲を決めた置き換え (名前の変更。v0.5)。範囲の中身が変わっていたら飛ばす
    for ex in &p.exact {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let l = match load_simple(fs, &ex.path, None) {
            Ok(l) if l.is_faithful() => l,
            _ => {
                sum.skipped.push((ex.path.clone(), ReplaceSkip::Unreadable));
                continue;
            }
        };
        let eol = l.eols.dominant(p.default_eol);
        let new: Vec<String> = ex
            .edits
            .iter()
            .map(|(_, _, s)| evo_core::edits::with_eol(s, eol))
            .collect();
        let Some(cs) = evo_core::edits::checked_change(
            &l.text,
            evo_text::Origin::Lsp,
            ex.edits
                .iter()
                .zip(&new)
                .map(|((r, old, _), s)| (r.clone(), old.as_str(), s.as_str())),
        ) else {
            sum.skipped.push((ex.path.clone(), ReplaceSkip::Changed));
            continue;
        };
        let mut text = l.text.clone();
        cs.apply(&mut text);
        save_replaced(env, p.history, &ex.path, &l, text, ex.edits.len(), &mut sum);
    }
    JobOutcome::Replaced(sum)
}

/// 置き換えた本文を保存の手順で書き、前の版をローカルの履歴に残す (ADR-0065)。
fn save_replaced(
    env: &JobEnv,
    history: Option<evo_core::jobs::HistoryLimits>,
    path: &Path,
    l: &evo_core::jobs::Loaded,
    text: evo_text::Text,
    n: usize,
    sum: &mut evo_core::jobs::ReplaceSummary,
) {
    use evo_core::jobs::{ReplaceSkip, SaveFailKind, SaveRequest};
    let fs = env.fs.as_ref();
    let req = SaveRequest {
        path: path.to_path_buf(),
        text,
        encoding: l.encoding,
        bom: l.bom,
        record: Some(l.record),
        overwrite_external: false,
        recreate_missing: false,
        clear_readonly: false,
        replace_existing: false,
        history,
    };
    // 表せない文字は、履歴に写す前に確かめる
    if req.encoding.is_legacy()
        && evo_core::chars::find_unencodable_from(&req.text, req.encoding, 0, &|| false).is_some()
    {
        sum.skipped
            .push((path.to_path_buf(), ReplaceSkip::Unencodable));
        return;
    }
    if let Some(limits) = history {
        let _ = crate::history::keep(fs, &env.history, path, limits, crate::history::now_ms());
    }
    match crate::save::save(fs, &req, &env.markers) {
        Ok(_) => {
            sum.files += 1;
            sum.replaced += n;
        }
        Err(f) => {
            let why = match f.kind {
                SaveFailKind::Unencodable(_) => ReplaceSkip::Unencodable,
                SaveFailKind::ReadOnlyFile => ReplaceSkip::ReadOnly,
                SaveFailKind::ExternalChanged => ReplaceSkip::Changed,
                _ => ReplaceSkip::Failed,
            };
            sum.skipped.push((path.to_path_buf(), why));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_core::jobs::{DocId, JobId, JobKind};
    use evo_testkit::{FakeFs, Op};

    fn root() -> PathBuf {
        PathBuf::from(if cfg!(windows) { r"C:\w" } else { "/w" })
    }

    /// 60 個のファイル (3つごとに一致なし、7つごとにテキストでない) と、本文が違う開いている文書。
    fn setup() -> (JobEnv, mpsc::Receiver<ServiceEvent>, FakeFs, JobRequest) {
        let fs = FakeFs::new();
        for i in 0..60 {
            let p = root().join(format!("d{}", i % 4)).join(format!("f{i}.txt"));
            let body: &[u8] = match (i % 7, i % 3) {
                (0, _) => b"\0\0\0\0",
                (_, 0) => b"none",
                _ => b"x x\nx\n",
            };
            fs.put(p, body);
        }
        let app = crate::App::new(crate::AppOptions {
            product: crate::Product::for_test(),
            fs: Arc::new(fs.clone()),
            dirs: evo_platform::Dirs::at(root().join("c"), root().join("l")),
            settings: Default::default(),
            binds: Vec::new(),
            warnings: Vec::new(),
            capabilities: Default::default(),
            clock: Box::new(Instant::now),
            layout: None,
            commands: Vec::new(),
        });
        let (tx, rx) = mpsc::channel();
        let mut env = app.job_env();
        env.tx = tx;
        env.global_ignores = false;
        let req = JobRequest {
            id: JobId(1),
            doc: DocId(1),
            version: 0,
            kind: JobKind::SearchProject(Box::new(ProjectSearch {
                root: root(),
                query: SearchQuery {
                    pattern: "x".into(),
                    ..Default::default()
                },
                files: String::new(),
                include_ignored: false,
                exclude: Vec::new(),
                open: vec![(
                    root().join("d0").join("f4.txt"),
                    Text::from_str("x\n\nx\nx x\n"),
                )],
                cache_bytes: 1 << 20,
                cap: 10_000,
                max_file: 1 << 20,
            })),
        };
        (env, rx, fs, req)
    }

    fn params(req: &JobRequest, cap: usize) -> ProjectSearch {
        let JobKind::SearchProject(p) = &req.kind else {
            unreachable!()
        };
        ProjectSearch {
            cap,
            ..(**p).clone()
        }
    }

    fn collected(rx: &mpsc::Receiver<ServiceEvent>) -> Vec<FileHits> {
        rx.try_iter()
            .flat_map(|e| match e {
                ServiceEvent::Partial {
                    outcome: JobOutcome::ProjectHits(h),
                    ..
                } => h,
                e => panic!("{e:?}"),
            })
            .collect()
    }

    #[test]
    fn many_workers_give_the_same_result_as_one() {
        let (env, rx, _fs, req) = setup();
        let go = AtomicBool::new(false);
        for cap in [1, 2, 3, 7, 50, 10_000] {
            let p = params(&req, cap);
            let run = |n| {
                let JobOutcome::ProjectDone(sum) = search_with(&env, &req, &p, &go, n) else {
                    panic!("結果の種類が違う");
                };
                (format!("{sum:?}"), format!("{:?}", collected(&rx)), sum)
            };
            let one = run(1);
            assert_eq!(one.2.capped, cap < 10_000, "上限 {cap}");
            for n in [2, 8] {
                let many = run(n);
                assert_eq!((&many.0, &many.1), (&one.0, &one.1), "上限 {cap}、{n} 本");
            }
        }
        // 開いている文書は、保存前の本文で探す
        let p = params(&req, 10_000);
        let _ = search_with(&env, &req, &p, &go, 4);
        let all = collected(&rx);
        let open = all.iter().find(|f| f.path.ends_with("f4.txt")).unwrap();
        assert_eq!(
            open.hits.iter().map(|h| h.line).collect::<Vec<_>>(),
            [0, 2, 3]
        );
    }

    /// バイトのまま先に外しても、全部を文字に直して探したときと結果が同じ (ADR-0104)。
    /// 正規表現の検索は先に外さないので、同じ語をその形でも探して比べる。
    #[test]
    fn leaving_files_out_early_changes_nothing() {
        use evo_core::encoding::{TextEncoding, encode_all};
        let (env, rx, fs, req) = setup();
        let mut names = Vec::new();
        for (i, body) in [
            "the quick brown fox\r\n",
            "日本語の文です。task ﾃｽﾄ\r\n",
            "TASK 表示 ソース 能力\r\n",
            "ここに答えはない\r\n",
            "漢字だけの長い文章を続ける",
            "",
        ]
        .into_iter()
        .enumerate()
        {
            for enc in [
                "UTF-8",
                "UTF-16LE",
                "UTF-16BE",
                "Shift_JIS",
                "EUC-JP",
                "ISO-2022-JP",
            ] {
                let e = TextEncoding::from_label(enc).expect(enc);
                for bom in [false, true] {
                    if bom && !e.supports_bom() {
                        continue;
                    }
                    if let Ok(out) = encode_all(&Text::from_str(body), e, bom) {
                        let p = root().join("e").join(format!("{enc}{bom}{i}.txt"));
                        fs.put(&p, &out);
                        names.push(p);
                    }
                }
            }
        }
        assert!(names.len() > 40);
        // k と s は、この2つの文字にも合う
        for (n, body) in ["ta\u{17F}\u{212A} あ", "é ta\u{17F}k"].iter().enumerate() {
            fs.put(
                root().join("e").join(format!("fold{n}.txt")),
                body.as_bytes(),
            );
        }
        fs.put(root().join("e").join("latin.txt"), b"caf\xe9 task\r\n");
        fs.put(
            root().join("e").join("nul.txt"),
            b"task\0\0 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        );
        let go = AtomicBool::new(false);
        let mut found = 0;
        for pattern in [
            "task",
            "quick",
            "x",
            "zz",
            "日本",
            "ない",
            "ſ",
            "K",
            "é",
            "ﾃｽﾄ",
            "f",
        ] {
            for (case_sensitive, whole_word) in
                [(false, false), (true, false), (false, true), (true, true)]
            {
                let run = |regex| {
                    let mut p = params(&req, 10_000);
                    p.query = SearchQuery {
                        pattern: pattern.into(),
                        case_sensitive,
                        whole_word,
                        regex,
                        width_insensitive: false,
                    };
                    let s = p.query.compile(1 << 20).unwrap();
                    assert!(!regex || !s.can_filter());
                    let JobOutcome::ProjectDone(sum) = search_with(&env, &req, &p, &go, 2) else {
                        panic!("結果の種類が違う");
                    };
                    let hits = collected(&rx);
                    (hits.len(), format!("{sum:?} {hits:?}"))
                };
                let (quick, full) = (run(false), run(true));
                assert_eq!(quick, full, "{pattern} {case_sensitive} {whole_word}");
                found += quick.0;
            }
        }
        assert!(found > 100, "{found}");
    }

    fn names(env: &JobEnv, p: &NameSearch) -> (Vec<String>, bool) {
        let JobOutcome::Names(n) = find_name(env, p, &AtomicBool::new(false)) else {
            panic!("結果の種類が違う");
        };
        let list = n
            .files
            .iter()
            .flat_map(|f| {
                let name = evo_core::paths::relative(&f.path, &root()).unwrap_or(f.path.clone());
                let name = name.to_string_lossy().replace('\\', "/");
                f.hits
                    .iter()
                    .map(move |h| format!("{name}:{}:{}", h.line, h.column))
            })
            .collect();
        (list, n.capped)
    }

    /// 近いファイルから並べ、同じ言語の組だけを、無視のルールに従って探す (04 §11.3.4)。
    #[test]
    fn finds_definitions_and_uses_by_name() {
        let (env, _rx, fs, _req) = setup();
        let put = |p: &str, s: &str| fs.put(root().join(p), s.as_bytes());
        put("a/b/main.ts", "import { go } from './x'\ngo()\n");
        put("a/b/x.js", "export function go() {} // go\n");
        put("a/z.tsx", "function go() { return <b>go</b> }\n");
        put("other/y.ts", "class K { go() {} }\n");
        put("a/b/go.py", "def go(): pass\n");
        put("node_modules/n.js", "function go() {}\n");
        put("skip/s.js", "function go() {}\n");
        put(".gitignore", "skip/\n");
        put("a/b/big.js", &"function go() {}\n".repeat(1000));
        let mut p = NameSearch {
            root: root(),
            path: root().join("a").join("b").join("main.ts"),
            language: "typescript",
            name: "go".into(),
            definitions: true,
            exclude: vec!["node_modules".into()],
            open: Vec::new(),
            cache_bytes: 1 << 20,
            cap: 10_000,
            max_file: 10_000,
        };
        let (list, capped) = names(&env, &p);
        assert_eq!(list, ["a/b/x.js:0:16", "a/z.tsx:0:9", "other/y.ts:0:10"]);
        assert!(!capped);
        p.definitions = false;
        assert_eq!(
            names(&env, &p).0,
            [
                "a/b/main.ts:0:9",
                "a/b/main.ts:1:0",
                "a/b/x.js:0:16",
                "a/z.tsx:0:9",
                "other/y.ts:0:10"
            ]
        );
        p.cap = 2;
        let (list, capped) = names(&env, &p);
        assert!(list.len() == 2 && capped);
        // 開いている文書は、保存前の本文で探す。フォルダの外の今の文書も探す
        p.cap = 10_000;
        p.path = root().parent().unwrap().join("out.js");
        p.language = "javascript";
        p.open = vec![
            (p.path.clone(), Text::from_str("\n\ngo()")),
            (root().join("a/b/x.js"), Text::from_str("stop()")),
        ];
        let (list, _) = names(&env, &p);
        assert!(list[0].ends_with("out.js:2:0"), "{list:?}");
        assert!(!list.iter().any(|l| l.contains("x.js")));
        assert_eq!(list.len(), 5);
        // 拡張子のないファイルは1行目で決め、大文字と小文字を区別しない言語もある
        put("run", "#!/bin/bash\nmy-run() { :; }\n");
        put("m.ps1", "function Get-Thing {}\n");
        p.definitions = true;
        for (path, language, name, want) in [
            ("a.sh", "bash", "my-run", "run:1:0"),
            ("b.ps1", "powershell", "get-thing", "m.ps1:0:9"),
        ] {
            p.open.clear();
            p.path = root().join(path);
            (p.language, p.name) = (language, name.into());
            assert_eq!(names(&env, &p).0, [want]);
        }
        std::assert_matches!(
            find_name(&env, &p, &AtomicBool::new(true)),
            JobOutcome::Cancelled
        );
    }

    #[test]
    fn stops_and_survives_a_crash() {
        let (env, rx, fs, req) = setup();
        let p = params(&req, 10_000);
        // 止めたら、残りを待たずに終わる
        let JobOutcome::ProjectDone(sum) = search(&env, &req, &p, &AtomicBool::new(true)) else {
            panic!("結果の種類が違う");
        };
        assert!(sum.stopped && sum.files == 0);
        // 1本が落ちても固まらず、失敗を返す
        fs.before(Op::OpenRead, "f5.txt", |_| panic!("試験"));
        let r = crate::jobs::run_guarded(&env, &req, &AtomicBool::new(false));
        std::assert_matches!(r, JobOutcome::ProjectDone(s) if s.error.is_some());
        drop(rx);
    }

    /// 名前の変更で閉じたファイルに入れる改行は、そのファイルの改行にそろえる。
    #[test]
    fn exact_edits_use_the_line_ends_of_the_file() {
        let (env, _rx, fs, _) = setup();
        let path = root().join("r.rs");
        fs.put(&path, b"fn old() {}\r\n");
        let p = ProjectReplace {
            files: Vec::new(),
            query: Default::default(),
            replacement: String::new(),
            cache_bytes: 1 << 20,
            default_eol: evo_text::Eol::Lf,
            history: None,
            exact: vec![evo_core::jobs::ExactEdits {
                path: path.clone(),
                edits: vec![(3..6, "old".into(), "a\nb".into())],
            }],
        };
        replace_in_files(&env, &p, &AtomicBool::new(false));
        assert_eq!(fs.get(&path).unwrap(), b"fn a\r\nb() {}\r\n");
    }
}

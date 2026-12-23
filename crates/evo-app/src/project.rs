//! プロジェクト全体の検索のジョブ (04 §7.2、FR-204)。

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use evo_core::jobs::{
    FileHits, Hit, JobOutcome, JobRequest, ListFiles, ProjectReplace, ProjectSearch,
    ProjectSummary, ServiceEvent,
};
use evo_core::paths::key;
use evo_core::search::Searcher;
use evo_platform::FileSystem;
use evo_text::Text;
use evo_workspace::{FileFilter, IgnoreRules, walk_files};

use crate::jobs::{JobEnv, helper_name};
use crate::load::load_simple;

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

    std::thread::scope(|s| {
        let (path_tx, path_rx) = mpsc::sync_channel::<(usize, PathBuf)>(AHEAD);
        let (found_tx, found_rx) = mpsc::channel::<(usize, Found)>();
        // 探すスレッドがすべて終わったら受け口が消え、一覧を集める側も止まるように、
        // 受け口は探すスレッドだけが持つ
        let path_rx = Arc::new(Mutex::new(path_rx));
        let (searcher, open, filter, halted) = (&searcher, &open, &filter, &halted);
        for n in 0..workers.max(1) {
            let (path_rx, found_tx) = (path_rx.clone(), found_tx.clone());
            let r = std::thread::Builder::new()
                .name(helper_name("search", n))
                .spawn_scoped(s, move || {
                    loop {
                        let next = path_rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok((i, path)) = next else {
                            return;
                        };
                        // 止まるときも、一覧を集める側を待たせないよう受け取り続ける
                        if !halted() {
                            let _ = found_tx.send((i, search_file(fs, p, searcher, open, path)));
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
                walk_files(fs, &p.root, &p.exclude, rules, &mut |path| {
                    if halted() {
                        return false;
                    }
                    if !filter.accepts(path) {
                        return true;
                    }
                    i += 1;
                    path_tx.send((i - 1, path.to_path_buf())).is_ok()
                });
            })
            .expect("検索のスレッドを起こせない");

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
        // 前のファイルの結果を待っているもの
        let mut waiting: BTreeMap<usize, Found> = BTreeMap::new();
        let mut next = 0usize;
        loop {
            match found_rx.recv_timeout(BATCH_EVERY) {
                Ok((i, f)) => {
                    waiting.insert(i, f);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            while let Some(f) = waiting.remove(&next) {
                next += 1;
                if sum.capped {
                    continue;
                }
                let Some(count) = f.count else {
                    sum.skipped += 1;
                    continue;
                };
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
            }
            if last.elapsed() >= BATCH_EVERY {
                send(&mut batch);
                last = Instant::now();
            }
        }
        send(&mut batch);
        sum.stopped = !sum.capped && cancel.load(Ordering::Relaxed);
    });
    JobOutcome::ProjectDone(sum)
}

/// 1つのファイルを読んで探す。開いている文書は、保存前の本文で探す。
fn search_file(
    fs: &dyn FileSystem,
    p: &ProjectSearch,
    searcher: &Searcher,
    open: &HashMap<PathBuf, &Text>,
    path: PathBuf,
) -> Found {
    let opened = (!open.is_empty())
        .then(|| open.get(&key(&path)))
        .flatten()
        .map(|t| (*t).clone());
    let Some(text) = opened.or_else(|| read(fs, &path, p.max_file)) else {
        return Found {
            path,
            hits: Vec::new(),
            count: None,
        };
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

/// ファイルを読む。大きすぎるか、テキストでなければ `None`。
fn read(fs: &dyn FileSystem, path: &std::path::Path, max: u64) -> Option<Text> {
    let meta = fs.metadata(path).ok()?;
    if meta.size > max {
        return None;
    }
    load_simple(fs, path, None).ok().map(|l| l.text)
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
            Ok(l) if l.roundtrip_error.is_none() => l,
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
            Ok(l) if l.roundtrip_error.is_none() => l,
            _ => {
                sum.skipped.push((ex.path.clone(), ReplaceSkip::Unreadable));
                continue;
            }
        };
        let Some(cs) = evo_core::edits::checked_change(
            &l.text,
            evo_text::Origin::Lsp,
            ex.edits
                .iter()
                .map(|(r, old, new)| (r.clone(), old.as_str(), new.as_str())),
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
    path: &std::path::Path,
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
    if matches!(req.encoding, evo_core::encoding::TextEncoding::Legacy(_))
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
    use evo_core::search::SearchQuery;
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
            fs: Arc::new(fs.clone()),
            dirs: evo_platform::Dirs::at(root().join("c"), root().join("l")),
            settings: Default::default(),
            binds: Vec::new(),
            warnings: Vec::new(),
            capabilities: Default::default(),
            clock: Box::new(Instant::now),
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
        assert!(matches!(r, JobOutcome::ProjectDone(s) if s.error.is_some()));
        drop(rx);
    }
}

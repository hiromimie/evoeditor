//! プロジェクト全体の検索のジョブ (04 §7.2、FR-204)。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use evo_core::jobs::{
    FileHits, Hit, JobOutcome, JobRequest, ListFiles, ProjectReplace, ProjectSearch,
    ProjectSummary, ServiceEvent,
};
use evo_platform::FileSystem;
use evo_text::Text;
use evo_workspace::{FileFilter, IgnoreRules, walk_files};

use crate::jobs::JobEnv;
use crate::load::load_simple;

/// 結果の行に出す、一致の前の最大の文字数。
const BEFORE: usize = 40;
/// 結果の行に出す最大の文字数。
const PREVIEW: usize = 200;
/// 途中の結果を送る間隔。
const BATCH_EVERY: Duration = Duration::from_millis(150);

/// 探す。途中の結果は `ServiceEvent::Partial` で送り、終わりの集計を返す。
pub fn search(
    env: &JobEnv,
    req: &JobRequest,
    p: &ProjectSearch,
    cancel: &AtomicBool,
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
    let mut batch: Vec<FileHits> = Vec::new();
    let mut last = Instant::now();
    let mut total = 0usize;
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
    walk_files(fs, &p.root, &p.exclude, rules, &mut |path| {
        if cancel.load(Ordering::Relaxed) {
            sum.stopped = true;
            return false;
        }
        if !filter.accepts(path) {
            return true;
        }
        let open = p
            .open
            .iter()
            .find(|(o, _)| o == path)
            .map(|(_, t)| t.clone());
        let text = match open {
            Some(t) => t,
            None => match read(fs, path, p.max_file) {
                Some(t) => t,
                None => {
                    sum.skipped += 1;
                    return true;
                }
            },
        };
        sum.files += 1;
        let left = p.cap - total;
        let m = searcher.find_all(&text, left);
        if !m.ranges.is_empty() {
            let mut hits = Vec::new();
            let mut prev_line = usize::MAX;
            for r in &m.ranges {
                let line = text.line_of(r.start);
                if line == prev_line {
                    continue; // 1行に1件だけ出す
                }
                prev_line = line;
                let start = text.line_start(line);
                hits.push(Hit {
                    line,
                    column: r.start - start,
                    preview: preview(&text, line, r.start - start),
                });
            }
            total += m.ranges.len();
            batch.push(FileHits {
                path: path.to_path_buf(),
                hits,
            });
        }
        if total >= p.cap || m.capped {
            sum.capped = true;
            return false;
        }
        if last.elapsed() >= BATCH_EVERY {
            send(&mut batch);
            last = Instant::now();
        }
        true
    });
    send(&mut batch);
    JobOutcome::ProjectDone(sum)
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
        if let Ok(rel) = path.strip_prefix(&l.root) {
            batch.push(rel.to_path_buf());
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

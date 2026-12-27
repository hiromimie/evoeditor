//! フォルダ単位の文字コードと改行の一括変換のジョブ (v0.4.10。ADR-0067)。

use std::sync::atomic::{AtomicBool, Ordering};

use evo_core::jobs::{
    ConvertItem, ConvertTarget, FolderConvert, FolderScan, JobOutcome, Loaded, ReplaceSkip,
    ReplaceSummary, SaveFailKind, SaveRequest, ScanSummary,
};
use evo_text::Text;
use evo_workspace::{FileFilter, IgnoreRules, walk_files};

use crate::jobs::JobEnv;
use crate::load::load_simple;

/// 読んだファイルを目的に変える必要があるか。
fn needs(l: &Loaded, t: ConvertTarget) -> bool {
    let enc = t
        .encoding
        .is_some_and(|(e, bom)| e != l.encoding || bom != l.bom);
    let eol = t
        .eol
        .is_some_and(|e| l.eols.total() > 0 && (l.eols.is_mixed() || l.eols.dominant(e) != e));
    enc || eol
}

/// 新しい文字コードで表せない文字があるか。
fn unencodable(text: &Text, t: ConvertTarget, cancel: &AtomicBool) -> bool {
    match t.encoding {
        Some((enc, _)) if enc.is_legacy() => {
            evo_core::chars::find_unencodable_from(text, enc, 0, &|| cancel.load(Ordering::Relaxed))
                .is_some()
        }
        _ => false,
    }
}

/// 変える必要があるファイルを調べる。
pub fn scan(env: &JobEnv, p: &FolderScan, cancel: &AtomicBool) -> JobOutcome {
    let fs = env.fs.as_ref();
    let mut sum = ScanSummary::default();
    let mut items = Vec::new();
    let filter = match FileFilter::new(&p.root, &p.files) {
        Ok(f) => f,
        Err(e) => {
            sum.error = Some(e);
            return JobOutcome::FolderScanned(items, sum);
        }
    };
    let rules = IgnoreRules::for_dir(fs, &p.root, env.global_ignores);
    walk_files(fs, &p.root, &p.exclude, Some(rules), &mut |path| {
        if cancel.load(Ordering::Relaxed) {
            sum.stopped = true;
            return false;
        }
        if !filter.accepts(path) {
            return true;
        }
        if !fs.metadata(path).is_ok_and(|m| m.size <= p.max_file) {
            sum.skipped += 1;
            return true;
        }
        let l = match load_simple(fs, path, None) {
            Ok(l) if l.is_faithful() => l,
            _ => {
                sum.skipped += 1;
                return true;
            }
        };
        sum.files += 1;
        if !needs(&l, p.target) {
            return true;
        }
        items.push(ConvertItem {
            path: path.to_path_buf(),
            encoding: l.encoding,
            bom: l.bom,
            eol: (l.eols.total() > 0).then(|| l.eols.dominant(evo_text::Eol::Lf)),
            mixed: l.eols.is_mixed(),
            unencodable: unencodable(&l.text, p.target, cancel),
            record: l.record,
        });
        if items.len() >= p.cap {
            sum.capped = true;
            return false;
        }
        true
    });
    JobOutcome::FolderScanned(items, sum)
}

/// 開いていないファイルを書き換える。文字コードと改行のほかは変えず、保存は今の手順 (04 §5.1) で行う。
pub fn convert(env: &JobEnv, p: &FolderConvert, cancel: &AtomicBool) -> JobOutcome {
    let fs = env.fs.as_ref();
    let mut sum = ReplaceSummary::default();
    for (path, record) in &p.files {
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
        if l.record.hash != record.hash {
            // 調べた後に変わった
            sum.skipped.push((path.clone(), ReplaceSkip::Changed));
            continue;
        }
        if unencodable(&l.text, p.target, cancel) {
            sum.skipped.push((path.clone(), ReplaceSkip::Unencodable));
            continue;
        }
        let mut text = l.text.clone();
        if let Some(eol) = p.target.eol
            && let Some(cs) = evo_core::convert::unify_eol(&text, eol)
        {
            cs.apply(&mut text);
        }
        let (encoding, bom) = match p.target.encoding {
            Some((enc, bom)) => (l.encoding.changed_to(enc), bom),
            None => (l.encoding, l.bom),
        };
        let req = SaveRequest {
            path: path.clone(),
            text,
            encoding,
            bom,
            record: Some(l.record),
            overwrite_external: false,
            recreate_missing: false,
            clear_readonly: false,
            replace_existing: false,
            history: p.history,
        };
        if let Some(limits) = p.history {
            let _ = crate::history::keep(fs, &env.history, path, limits, crate::history::now_ms());
        }
        match crate::save::save(fs, &req, &env.markers) {
            Ok(_) => sum.files += 1,
            Err(f) => {
                let why = match f.kind {
                    SaveFailKind::Unencodable(_) => ReplaceSkip::Unencodable,
                    SaveFailKind::ReadOnlyFile => ReplaceSkip::ReadOnly,
                    SaveFailKind::ExternalChanged => ReplaceSkip::Changed,
                    _ => ReplaceSkip::Failed,
                };
                sum.skipped.push((path.clone(), why));
            }
        }
    }
    JobOutcome::Replaced(sum)
}

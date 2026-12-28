//! フォルダ単位の文字コードと改行の一括変換 (v0.4.10。ADR-0067)。
//!
//! ツリーで選んだフォルダの下を裏のジョブで調べ、変える必要があるファイルを結果のタブに並べる。
//! 利用者が確かめてから、開いていないファイルは保存の手順で書き換え、開いている文書は
//! 文字コードと改行を変えて保存する。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use evo_text::{ChangeSet, Edit, Eol, Origin, Text};
use evo_ui::{InputKind, Message, Value};

use crate::core::{Core, Env, JobPurpose};
use crate::document::DocRole;
use crate::encoding::TextEncoding;
use crate::jobs::{
    ConvertItem, ConvertTarget, FolderConvert, FolderScan, JobId, JobKind, JobOutcome, ReplaceSkip,
    ReplaceSummary, ScanSummary,
};
use crate::paths::{relative, same};
use crate::project::{PROJECT_MAX_FILE, PROJECT_REPLACE_MAX_FILES, Results};
use crate::sanitize::sanitize;
use crate::ui::{Field, InputPurpose, InputState};

/// 「変えない」を表す入力の値。
pub(crate) const KEEP: &str = "keep";
/// 改行の欄の候補。
const EOL_CANDIDATES: [&str; 3] = [KEEP, "crlf", "lf"];

/// 結果のタブに出す、一括変換の一覧。
#[derive(Debug, Clone, Default)]
pub(crate) struct ConvertList {
    /// 対象のフォルダ
    pub folder: PathBuf,
    /// ファイル名の絞り込み
    pub files: String,
    /// 目的
    pub target: ConvertTarget,
    /// 変える必要があるファイル
    pub items: Vec<ConvertItem>,
    /// 外したファイル (`items` の番号)
    pub excluded: HashSet<usize>,
    /// 調べ終えたときの集計 (調べている間は `None`)
    pub summary: Option<ScanSummary>,
    /// 変換の後の調べ直し (調べ終えても知らせない)
    pub again: bool,
}

impl ConvertList {
    /// 一覧の本文。行ごとの行き先 (ファイルの先頭) と、行ごとのファイルの番号も返す。
    pub(crate) fn build(
        &self,
        targets: &mut Vec<Option<(PathBuf, usize, usize)>>,
        rows: &mut Vec<Option<usize>>,
    ) -> String {
        let mut out = String::new();
        let to = describe(self.target.encoding, self.target.eol);
        for (i, it) in self.items.iter().enumerate() {
            let rel = relative(&it.path, &self.folder).unwrap_or_else(|| it.path.clone());
            let mark = if it.unencodable {
                "[!]"
            } else if self.excluded.contains(&i) {
                "[ ]"
            } else {
                "[x]"
            };
            let eol = if it.mixed {
                Some("mixed")
            } else {
                it.eol.map(Eol::name)
            };
            let from = describe_from(it.encoding, it.bom, eol);
            out.push_str(&format!(
                "{mark} {}  {from} -> {to}\n",
                sanitize(&rel.to_string_lossy())
            ));
            targets.push(Some((it.path.clone(), 0, 0)));
            rows.push(Some(i));
        }
        out
    }

    /// 見出し。
    pub(crate) fn title(&self, root: Option<&Path>) -> Message {
        let state = match &self.summary {
            None => "running",
            Some(s) if s.error.is_some() => "error",
            Some(s) if s.stopped => "stopped",
            Some(s) if s.capped => "capped",
            Some(_) => "done",
        };
        let folder = root
            .and_then(|r| relative(&self.folder, r))
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| {
                self.folder
                    .file_name()
                    .map_or_else(|| self.folder.clone(), PathBuf::from)
            });
        Message::new("convert-results-title")
            .arg("folder", sanitize(&folder.to_string_lossy()))
            .arg("files", self.chosen().count() as u64)
            .arg("state", state)
    }

    /// 変えるファイル (外したものと表せない文字があるものを除く)。
    pub(crate) fn chosen(&self) -> impl Iterator<Item = &ConvertItem> {
        self.items
            .iter()
            .enumerate()
            .filter(|(i, it)| !it.unencodable && !self.excluded.contains(i))
            .map(|(_, it)| it)
    }
}

/// 文字コードと BOM、改行を「UTF-8 (BOM) CRLF」の形にする。
fn describe_from(enc: TextEncoding, bom: bool, eol: Option<&str>) -> String {
    let mut s = enc.name().to_string();
    if bom {
        s.push_str(" (BOM)");
    }
    if let Some(e) = eol {
        s.push(' ');
        s.push_str(&e.to_ascii_uppercase());
    }
    s
}

/// 目的を「UTF-8 LF」の形にする。変えないものは `=` で示す。
fn describe(enc: Option<(TextEncoding, bool)>, eol: Option<Eol>) -> String {
    let e = match enc {
        Some((enc, bom)) => describe_from(enc, bom, None),
        None => "=".into(),
    };
    let l = eol.map_or("=".to_string(), |e| e.name().to_ascii_uppercase());
    format!("{e} {l}")
}

/// 改行をすべて `eol` にそろえる変更 (変えるところがなければ `None`)。
pub fn unify_eol(text: &Text, eol: Eol) -> Option<ChangeSet> {
    let mut edits = Vec::new();
    for line in 0..text.len_lines() {
        if let Some(e) = text.line_eol(line)
            && e != eol
        {
            edits.push(Edit::new(
                text.line_end(line)..text.line_end_with_eol(line),
                eol.as_str(),
            ));
        }
    }
    (!edits.is_empty()).then(|| ChangeSet::from_edits(text, Origin::User, edits))
}

/// 入力の文字コードの値を読む。`keep` か空なら `Some(None)`、読めなければ `None`。
fn parse_encoding(s: &str) -> Option<Option<(TextEncoding, bool)>> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case(KEEP) {
        return Some(None);
    }
    let (enc, bom) = TextEncoding::parse_with_bom(s)?;
    Some(Some((enc, bom.unwrap_or(false) && enc.supports_bom())))
}

/// 入力の改行の値を読む。
fn parse_eol(s: &str) -> Option<Option<Eol>> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case(KEEP) {
        return Some(None);
    }
    Eol::from_name(&s.to_ascii_lowercase()).map(Some)
}

/// 改行の欄の候補。
pub(crate) fn eol_candidates(prefix: &str, cycling: bool) -> Vec<String> {
    let p = prefix.trim().to_ascii_lowercase();
    EOL_CANDIDATES
        .iter()
        .filter(|c| cycling || c.starts_with(&p))
        .map(|c| (*c).to_string())
        .collect()
}

impl Core {
    /// `file.convert_folder`。対象のフォルダを決め、目的を尋ねる。
    pub(crate) fn cmd_convert_folder(&mut self, args: &Value) {
        let folder = if self.tree_shown() {
            self.tree_target_dir()
        } else {
            self.tree_root().map(PathBuf::from)
        };
        let Some(folder) = folder else {
            self.info("notice-project-no-folder");
            return;
        };
        let get = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
        if let (Some(e), Some(l)) = (get("encoding"), get("eol")) {
            let files = get("files").unwrap_or_default();
            self.convert_folder_accept(folder, &e, &l, files);
            return;
        }
        let mut input = InputState::new(
            InputKind::Encoding,
            InputPurpose::ConvertFolder(folder),
            vec![
                Field::new("input-convert-encoding", "utf-8".into()),
                Field::new("input-convert-eol", KEEP.into()),
                Field::new("input-files", self.project.files.clone()),
            ],
        );
        input.active = 0;
        self.open_input(input);
    }

    /// 入力欄の確定。値が読めなければ欄に誤りを出す。
    pub(crate) fn convert_folder_accept(
        &mut self,
        folder: PathBuf,
        encoding: &str,
        eol: &str,
        files: String,
    ) {
        let (Some(enc), Some(eol_v)) = (parse_encoding(encoding), parse_eol(eol)) else {
            let bad = if parse_encoding(encoding).is_none() {
                encoding
            } else {
                eol
            };
            if let Some(i) = self.input.as_mut() {
                i.error = Some(sanitize(bad.trim()));
                self.redraw = true;
            } else {
                self.warn(Message::new("notice-unknown-encoding").arg("name", sanitize(bad)));
            }
            return;
        };
        if enc.is_none() && eol_v.is_none() {
            self.info("notice-convert-nothing-to-do");
            return;
        }
        self.input = None;
        self.project.files = files.clone();
        self.start_convert_scan(ConvertList {
            folder,
            files,
            target: ConvertTarget {
                encoding: enc,
                eol: eol_v,
            },
            ..Default::default()
        });
    }

    /// 調べるジョブを出し、結果のタブを一覧にする。
    fn start_convert_scan(&mut self, list: ConvertList) {
        if let Some(j) = self.project.job.take() {
            self.cancel_job(j);
        }
        let req = FolderScan {
            root: list.folder.clone(),
            files: list.files.clone(),
            exclude: self.settings.tree_exclude.clone(),
            max_file: PROJECT_MAX_FILE,
            cap: PROJECT_REPLACE_MAX_FILES * 10,
            target: list.target,
        };
        let root = self.tree_root().map(PathBuf::from).unwrap_or_default();
        let doc = self.results_tab(Results::for_convert(root, list));
        let job = self.start_job(
            doc,
            JobKind::ScanFolder(Box::new(req)),
            JobPurpose::ConvertScan,
        );
        self.project.job = Some(job);
        self.redraw = true;
    }

    /// 調べ終えた。
    pub(crate) fn convert_scanned(&mut self, id: JobId, outcome: JobOutcome) {
        if self.project.job != Some(id) {
            return;
        }
        self.project.job = None;
        let JobOutcome::FolderScanned(items, summary) = outcome else {
            return;
        };
        let Some(doc) = self.project.doc.filter(|d| self.docs.contains_key(d)) else {
            return;
        };
        if let Some(e) = &summary.error {
            self.notify(evo_ui::Notice::error(
                Message::new("input-pattern-error").arg("error", sanitize(e)),
            ));
        }
        let none = items.is_empty() && summary.error.is_none();
        let bad = items.iter().filter(|i| i.unencodable).count();
        let mut again = false;
        self.update_convert(doc, |l| {
            l.items = items;
            l.summary = Some(summary);
            again = l.again;
        });
        if again {
            // 変換の結果の知らせを残す
        } else if none {
            self.info("notice-convert-none");
        } else {
            self.notice_info(Message::new("notice-convert-review").arg("unencodable", bad as u64));
        }
    }

    /// 結果のタブの一覧を変えて、本文を作り直す。
    fn update_convert(&mut self, doc: crate::jobs::DocId, f: impl FnOnce(&mut ConvertList)) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let DocRole::Results(mut r) = std::mem::take(&mut d.role) else {
            return;
        };
        if let Some(l) = r.convert_mut() {
            f(l);
        }
        self.set_results(doc, *r);
    }

    /// 今の結果のタブが一括変換の一覧か。
    pub(crate) fn is_convert_list(&self) -> bool {
        matches!(&self.cur_doc().role, DocRole::Results(r) if r.is_convert())
    }

    /// Space。今の行のファイルを外すか戻す。
    pub(crate) fn toggle_convert_line(&mut self) {
        let doc = self.cur_doc().id;
        let line = self
            .cur_doc()
            .text
            .line_of(self.cur_view().selection.primary().head);
        let DocRole::Results(r) = &self.cur_doc().role else {
            return;
        };
        let Some(i) = r.row(line) else {
            return;
        };
        self.update_convert(doc, |l| {
            if l.items.get(i).is_some_and(|it| !it.unencodable) && !l.excluded.remove(&i) {
                l.excluded.insert(i);
            }
        });
        let pos = self.docs[&doc].text.line_start(line);
        self.cur_view_mut().selection = evo_text::Selection::point(pos);
    }

    /// Esc。調べている間は止め、そうでなければ一覧のタブを閉じる。
    pub(crate) fn cancel_convert(&mut self) {
        if let Some(j) = self.project.job {
            self.emit(crate::jobs::ServiceEffect::CancelJob(j));
            return;
        }
        let Some(doc) = self.project.doc else {
            return;
        };
        let views: Vec<_> = self
            .views
            .values()
            .filter(|v| v.doc == doc)
            .map(|v| v.id)
            .collect();
        for v in views {
            self.close_view(v);
        }
    }

    /// Ctrl+Enter、Ctrl+D。確かめた変換を行う。
    pub(crate) fn apply_convert(&mut self, env: &Env<'_>) {
        let Some(doc) = self.project.doc.filter(|d| self.docs.contains_key(d)) else {
            return;
        };
        let DocRole::Results(r) = &self.docs[&doc].role else {
            return;
        };
        let Some(list) = r.convert() else {
            return;
        };
        if list.summary.is_none() {
            self.info("notice-convert-not-ready");
            return;
        }
        let chosen: Vec<ConvertItem> = list.chosen().cloned().collect();
        let target = list.target;
        if chosen.is_empty() {
            self.info("notice-convert-none");
            return;
        }
        if chosen.len() > PROJECT_REPLACE_MAX_FILES {
            self.notice_info(
                Message::new("notice-project-replace-too-many")
                    .arg("max", PROJECT_REPLACE_MAX_FILES as u64),
            );
            return;
        }
        let mut summary = ReplaceSummary::default();
        let mut closed = Vec::new();
        for it in chosen {
            let open = self
                .docs
                .values()
                .find(|d| d.is_normal() && d.path.as_deref().is_some_and(|p| same(p, &it.path)))
                .map(|d| d.id);
            let Some(id) = open else {
                closed.push((it.path, it.record));
                continue;
            };
            match self.convert_open_doc(id, target, env) {
                Ok(()) => summary.files += 1,
                Err(why) => summary.skipped.push((it.path, why)),
            }
        }
        if closed.is_empty() {
            self.folder_converted(summary, ReplaceSummary::default());
            return;
        }
        let req = FolderConvert {
            files: closed,
            target,
            history: self
                .settings
                .history_enabled
                .then_some(crate::jobs::HistoryLimits {
                    max_versions: self.settings.history_max_versions,
                    max_total: self.settings.history_max_total,
                }),
        };
        self.start_job(
            doc,
            JobKind::ConvertFiles(Box::new(req)),
            JobPurpose::FolderConvert(Box::new(summary)),
        );
        self.redraw = true;
    }

    /// 開いている文書の文字コードと改行を変えて保存する。
    fn convert_open_doc(
        &mut self,
        id: crate::jobs::DocId,
        target: ConvertTarget,
        env: &Env<'_>,
    ) -> Result<(), ReplaceSkip> {
        let d = &self.docs[&id];
        if d.is_modified() {
            return Err(ReplaceSkip::Modified);
        }
        if !d.is_editable() || d.is_loading() {
            return Err(ReplaceSkip::ReadOnly);
        }
        if let Some((enc, _)) = target.encoding
            && crate::chars::may_be_unencodable(enc)
            && crate::chars::find_unencodable_from(&d.text, enc, 0, &|| false).is_some()
        {
            return Err(ReplaceSkip::Unencodable);
        }
        let old = self.target.replace(id);
        if let Some(eol) = target.eol {
            let text = self.main().text.clone();
            if let Some(cs) = unify_eol(&text, eol) {
                let sel = self.main_selection().map(&cs);
                self.main_mut().history.seal();
                // 改行だけを変える1回の編集 (undo 1回で戻せる。ADR-0048)
                self.apply_change(cs, sel, crate::history::GroupKind::Other, env);
                self.main_mut().history.seal();
            }
            let d = self.main_mut();
            d.eol = eol;
            d.eol_mixed = false;
        }
        if let Some((enc, bom)) = target.encoding {
            let d = self.main_mut();
            d.encoding = d.encoding.changed_to(enc);
            d.bom = bom;
        }
        // 変えるのは文字コードと改行だけなので、保存のときの整形はしない
        match self
            .main()
            .path
            .clone()
            .filter(|_| self.main().saving.is_none())
        {
            Some(path) => self.save_now(path, None, env),
            None => self.cmd_save(None, env),
        }
        self.target = old;
        Ok(())
    }

    /// 変換が終わった。結果を知らせ、残りを調べ直す。
    pub(crate) fn folder_converted(&mut self, open: ReplaceSummary, closed: ReplaceSummary) {
        let files = open.files + closed.files;
        let skipped: Vec<(PathBuf, ReplaceSkip)> =
            open.skipped.into_iter().chain(closed.skipped).collect();
        self.notify(evo_ui::Notice::info(
            Message::new("notice-folder-converted").arg("files", files as u64),
        ));
        self.notify_skipped(&skipped);
        self.project.convert_again = true;
        self.convert_rescan();
    }

    /// 変換の後で、一覧のタブがあれば、残りを調べ直す。開いている文書を書き終える前に調べると、
    /// 変えたファイルがまた並ぶので、保存が済むのを待つ。
    pub(crate) fn convert_rescan(&mut self) {
        if !self.project.convert_again || self.docs.values().any(|d| d.saving.is_some()) {
            return;
        }
        self.project.convert_again = false;
        let again = self
            .project
            .doc
            .and_then(|d| self.docs.get(&d))
            .and_then(|d| match &d.role {
                DocRole::Results(r) => r.convert().cloned(),
                _ => None,
            });
        if let Some(l) = again {
            self.start_convert_scan(ConvertList {
                folder: l.folder,
                files: l.files,
                target: l.target,
                again: true,
                ..Default::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unify_and_parse() {
        let t = Text::from_str("a\r\nb\nc\rd");
        let cs = unify_eol(&t, Eol::Lf).unwrap();
        let mut t2 = t.clone();
        cs.apply(&mut t2);
        assert_eq!(t2.slice_to_string(0..t2.len_bytes()), "a\nb\nc\nd");
        assert!(unify_eol(&t2, Eol::Lf).is_none());
        assert_eq!(parse_encoding("keep"), Some(None));
        assert_eq!(parse_eol(""), Some(None));
        assert_eq!(parse_eol("CRLF"), Some(Some(Eol::CrLf)));
        assert_eq!(parse_eol("x"), None);
        assert!(matches!(parse_encoding("utf-8-bom"), Some(Some((_, true)))));
        assert_eq!(parse_encoding("nope"), None);
        assert_eq!(describe(Some((TextEncoding::Utf8, false)), None), "UTF-8 =");
    }
}

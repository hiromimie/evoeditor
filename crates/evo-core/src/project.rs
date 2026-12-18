//! プロジェクト全体の検索 (04 §7.2、FR-204、ADR-0056)。
//!
//! 開いたフォルダ (ツリーの根) の下を裏のジョブで探し、結果を読み取り専用の結果のタブに出す。
//! 途中の結果は届いたものから足していく。Enter で一致の位置を開く。

use std::path::PathBuf;

use evo_text::Selection;
use evo_ui::{InputKind, Message, Value, ViewId};

use crate::core::{Core, Env, JobPurpose};
use crate::document::{DocRole, ReadOnly};
use crate::jobs::{DocId, FileHits, JobId, JobKind, JobOutcome, ProjectSearch, ProjectSummary};
use crate::paths::{relative, within};
use crate::sanitize::sanitize;
use crate::ui::{Field, InputPurpose, InputState};

/// 一致の数の上限 (04 §7.2)。
pub const PROJECT_CAP: usize = 10_000;
/// 探すファイルの大きさの上限 (ADR-0055 の 2MB と同じ)。
pub const PROJECT_MAX_FILE: u64 = 2 * 1024 * 1024;

/// プロジェクト全体の検索の状態 (タブをまたいで共有)。
#[derive(Debug, Clone, Default)]
pub(crate) struct ProjectState {
    /// ファイル名の絞り込み (前回の値)
    pub files: String,
    /// .gitignore などに当たるものも探す
    pub include_ignored: bool,
    /// 走っているジョブ
    pub job: Option<JobId>,
    /// 結果のタブの文書
    pub doc: Option<DocId>,
}

/// 結果のタブの中身。
#[derive(Debug, Clone, Default)]
pub struct Results {
    /// 探したフォルダ
    root: PathBuf,
    /// 探した文字列
    pattern: String,
    /// ファイルごとの一致
    files: Vec<FileHits>,
    /// 行ごとの行き先 (ファイルのパス、行、列)。見出しの行はファイルの先頭
    targets: Vec<Option<(PathBuf, usize, usize)>>,
    /// 一致の数
    count: usize,
    /// 終わったときの集計 (走っている間は `None`)
    summary: Option<ProjectSummary>,
}

impl Results {
    /// 本文と行き先を作る。
    fn build(&mut self) -> String {
        let mut out = String::new();
        self.targets.clear();
        for f in &self.files {
            let rel = relative(&f.path, &self.root).unwrap_or_else(|| f.path.clone());
            out.push_str(&sanitize(&rel.to_string_lossy()));
            out.push_str(&format!(" ({})\n", f.hits.len()));
            self.targets.push(Some((f.path.clone(), 0, 0)));
            for h in &f.hits {
                let text: String = sanitize(&h.preview.replace('\t', " "));
                out.push_str(&format!("{:>6}: {text}\n", h.line + 1));
                self.targets.push(Some((f.path.clone(), h.line, h.column)));
            }
            out.push('\n');
            self.targets.push(None);
        }
        out
    }

    /// 見出し (タブと状態の表示)。
    fn title(&self) -> Message {
        let state = match &self.summary {
            None => "running",
            Some(s) if s.error.is_some() => "error",
            Some(s) if s.stopped => "stopped",
            Some(s) if s.capped => "capped",
            Some(_) => "done",
        };
        Message::new("project-results-title")
            .arg("pattern", sanitize(&self.pattern))
            .arg("count", self.count as u64)
            .arg("files", self.files.len() as u64)
            .arg("state", state)
    }
}

impl Core {
    /// `search.in_project`。条件の入力欄を出す。
    pub(crate) fn cmd_search_in_project(&mut self, args: &Value) {
        if self.tree_root().is_none() {
            self.info("notice-project-no-folder");
            return;
        }
        if let Some(q) = args.get("query").and_then(Value::as_str) {
            self.search.query.pattern = q.to_string();
        }
        if let Some(f) = args.get("files").and_then(Value::as_str) {
            self.project.files = f.to_string();
        }
        if args.get("query").is_some() {
            self.start_project_search();
            return;
        }
        // 1行の中の選択があれば、それを検索の文字列にする
        let sel = self.cur_view().selection.primary();
        if !sel.is_empty() {
            let text = &self.cur_doc().text;
            if text.line_of(sel.start()) == text.line_of(sel.end())
                && sel.end() - sel.start() < 1000
            {
                self.search.query.pattern = text.slice_to_string(sel.as_std());
            }
        }
        self.open_input(InputState::new(
            InputKind::ProjectFind,
            InputPurpose::ProjectFind,
            vec![
                Field::new("input-find", self.search.query.pattern.clone()),
                Field::new("input-files", self.project.files.clone()),
            ],
        ));
    }

    /// 入力欄の確定。
    pub(crate) fn project_accept(&mut self, pattern: String, files: String) {
        if pattern.is_empty() {
            return;
        }
        self.input = None;
        self.search.query.pattern = pattern;
        self.search.searcher = None;
        self.project.files = files;
        self.start_project_search();
    }

    /// `search.toggle_include_ignored`。
    pub(crate) fn toggle_include_ignored(&mut self) {
        self.project.include_ignored ^= true;
        self.redraw = true;
    }

    fn start_project_search(&mut self) {
        let Some(root) = self.tree_root().map(PathBuf::from) else {
            return;
        };
        if let Some(j) = self.project.job.take() {
            self.cancel_job(j);
        }
        let open = self
            .docs
            .values()
            .filter(|d| !d.is_results() && !d.is_diff())
            .filter_map(|d| {
                let p = d.path.as_ref()?;
                (within(p, &root) && !d.is_loading()).then(|| (p.clone(), d.text.clone()))
            })
            .collect();
        let req = ProjectSearch {
            root: root.clone(),
            query: self.search.query.clone(),
            files: self.project.files.clone(),
            include_ignored: self.project.include_ignored,
            exclude: self.settings.tree_exclude.clone(),
            open,
            cache_bytes: self.settings.cache_regex_bytes as usize,
            cap: PROJECT_CAP,
            max_file: PROJECT_MAX_FILE,
        };
        let results = Results {
            root,
            pattern: self.search.query.pattern.clone(),
            ..Default::default()
        };
        let doc = self.results_tab(results);
        let job = self.start_job(
            doc,
            JobKind::SearchProject(Box::new(req)),
            JobPurpose::Project,
        );
        self.project.job = Some(job);
        self.redraw = true;
    }

    /// 結果のタブを出す (前の結果のタブがあれば中身を入れ替える)。
    fn results_tab(&mut self, results: Results) -> DocId {
        let existing = self
            .project
            .doc
            .filter(|d| self.docs.get(d).is_some_and(|d| d.is_results()));
        let doc = match existing {
            Some(d) => d,
            None => {
                let d = self.new_document();
                let vid = ViewId(self.alloc());
                let mut view = self.new_view(vid, d);
                view.wrap = false;
                self.views.insert(vid, view);
                self.open_tab(vid);
                d
            }
        };
        if let Some(vid) = self.views.values().find(|v| v.doc == doc).map(|v| v.id) {
            self.show_view(vid);
            if let Some(v) = self.views.get_mut(&vid) {
                v.selection = Selection::point(0);
                v.scroll_line = 0;
            }
        }
        self.project.doc = Some(doc);
        self.set_results(doc, results);
        doc
    }

    fn set_results(&mut self, doc: DocId, mut results: Results) {
        let text = results.build();
        let title = results.title();
        if let Some(d) = self.docs.get_mut(&doc) {
            d.set_text(evo_text::Text::from_str(&text));
            d.version += 1;
            d.read_only = Some(ReadOnly::Results);
            d.title = Some(title);
            d.role = DocRole::Results(Box::new(results));
        }
        // カーソルを本文の中に収める
        let len = self.docs.get(&doc).map_or(0, |d| d.text.len_bytes());
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            let p = v.selection.primary().head.min(len);
            if p != v.selection.primary().head {
                v.selection = Selection::point(p);
            }
        }
        self.redraw = true;
    }

    /// ジョブの途中の結果と終わり。
    pub(crate) fn project_outcome(&mut self, id: JobId, outcome: JobOutcome) {
        if self.project.job != Some(id) {
            return;
        }
        let Some(doc) = self.project.doc.filter(|d| self.docs.contains_key(d)) else {
            // 結果のタブを閉じた
            self.cancel_job(id);
            self.project.job = None;
            return;
        };
        let Some(d) = self.docs.get_mut(&doc).filter(|d| d.is_results()) else {
            return;
        };
        let DocRole::Results(mut r) = std::mem::take(&mut d.role) else {
            return;
        };
        match outcome {
            JobOutcome::ProjectHits(batch) => {
                r.count += batch.iter().map(|f| f.hits.len()).sum::<usize>();
                r.files.extend(batch);
            }
            JobOutcome::ProjectDone(s) => {
                self.project.job = None;
                if let Some(e) = &s.error {
                    self.notify(evo_ui::Notice::error(
                        Message::new("input-pattern-error").arg("error", sanitize(e)),
                    ));
                }
                r.summary = Some(s);
            }
            _ => {}
        }
        self.set_results(doc, *r);
    }

    /// `search.cancel_project`。止めても、それまでの結果は残す。
    pub(crate) fn cancel_project(&mut self) {
        if let Some(j) = self.project.job {
            // 結果の集計を受け取るため、目的は残して止める
            self.emit(crate::jobs::ServiceEffect::CancelJob(j));
        }
    }

    /// `search.open_result`。結果のタブの今の行の一致の位置を開く。
    pub(crate) fn open_result(&mut self, env: &Env<'_>) {
        let doc = self.cur_doc();
        let DocRole::Results(r) = &doc.role else {
            return;
        };
        let line = doc.text.line_of(self.cur_view().selection.primary().head);
        let Some(Some((path, l, c))) = r.targets.get(line).cloned() else {
            return;
        };
        self.open_at(path, l, c, env);
    }

    /// ファイルを開き、行と列 (行の中のバイト) へ動かす。読み込み中なら読み終えてから動かす。
    pub(crate) fn open_at(&mut self, path: PathBuf, line: usize, column: usize, env: &Env<'_>) {
        self.request_open(path, None, false, env);
        let d = self.main_mut();
        if d.is_loading() {
            d.pending_goto = Some((line, column));
        } else {
            self.goto_line_column(line, column, env);
        }
    }

    /// 前のタブの文書で、行と列へ動かす。
    pub(crate) fn goto_line_column(&mut self, line: usize, column: usize, env: &Env<'_>) {
        let text = &self.main().text;
        let l = line.min(text.len_lines().saturating_sub(1));
        let pos = (text.line_start(l) + column).min(text.line_end(l));
        let pos = crate::core::snap(text, pos);
        self.cur_view_mut().selection = Selection::point(pos);
        self.ensure_visible(env);
        self.redraw = true;
    }
}

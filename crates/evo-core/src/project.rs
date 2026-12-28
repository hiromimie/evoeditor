//! プロジェクト全体の検索 (04 §7.2、FR-204、ADR-0056)。
//!
//! 開いたフォルダ (ツリーの根) の下を裏のジョブで探し、結果を読み取り専用の結果のタブに出す。
//! 途中の結果は届いたものから足していく。Enter で一致の位置を開く。

use std::path::PathBuf;

use evo_text::{Range, Selection};
use evo_ui::{InputKind, Message, Value, ViewId};

use crate::core::{Core, Env, JobPurpose};
use crate::document::{DocRole, ReadOnly};
use crate::jobs::{
    DocId, FileHits, JobId, JobKind, JobOutcome, ProjectReplace, ProjectSearch, ProjectSummary,
    ReplaceSkip, ReplaceSummary,
};
use crate::paths::{relative, same, within};
use crate::sanitize::sanitize;
use crate::search::SearchQuery;
use crate::ui::{Field, InputPurpose, InputState};

/// 一致の数の上限 (04 §7.2)。
pub const PROJECT_CAP: usize = 10_000;
/// プロジェクト全体の置換で書き換えるファイルの数の上限 (ADR-0065)。
pub const PROJECT_REPLACE_MAX_FILES: usize = 1_000;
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
    /// 開いている文書の保存を待って、一括の変換の一覧を調べ直す
    pub convert_again: bool,
}

/// 結果のタブの中身。
#[derive(Debug, Clone, Default)]
pub struct Results {
    /// 探したフォルダ
    root: PathBuf,
    /// 探した条件。後で検索の条件を変えても、見せた一致のとおりに置き換える (04 §7)
    query: SearchQuery,
    /// ファイルごとの一致
    files: Vec<FileHits>,
    /// 行ごとの行き先 (ファイルのパス、行、列)。見出しの行はファイルの先頭
    targets: Vec<Option<(PathBuf, usize, usize)>>,
    /// 一致の数
    count: usize,
    /// 終わったときの集計 (走っている間は `None`)
    summary: Option<ProjectSummary>,
    /// 置換の確認中なら、その案 (v0.4.8。ADR-0065)
    replace: Option<ReplacePlan>,
    /// 行ごとの一致 (ファイルの番号、一致の番号)。見出しと空の行は `None`
    items: Vec<Option<(usize, usize)>>,
    /// フォルダの一括変換の一覧なら、その中身 (v0.4.10。ADR-0067)
    convert: Option<Box<crate::convert::ConvertList>>,
    /// 一括変換の一覧の、行ごとのファイルの番号
    rows: Vec<Option<usize>>,
    /// 決まった見出し (診断の一覧など。v0.5)
    fixed_title: Option<Message>,
    /// 診断の一覧か (F5 で求め直せる。v0.6.17)
    diagnostics: bool,
    /// 名前の変更の編集 (v0.5。`files` と同じ順)
    rename: Option<Vec<crate::jobs::LspFileEdit>>,
    /// 編集を当てた後に動かす、言語サーバーのコマンド (v0.6.14)
    after: Option<crate::lspcode::AfterEdit>,
}

/// プロジェクト全体の置換の案。
#[derive(Debug, Clone, Default)]
struct ReplacePlan {
    /// 置換の文字列
    replacement: String,
    /// 外した一致 (ファイルの番号、一致の番号)
    excluded: std::collections::HashSet<(usize, usize)>,
    /// 置き換えた後の行 (ファイルの番号、一致の番号ごと)
    after: Vec<Vec<String>>,
}

impl Results {
    /// フォルダの一括変換の一覧 (v0.4.10)。
    pub(crate) fn for_convert(root: PathBuf, list: crate::convert::ConvertList) -> Self {
        Self {
            root,
            convert: Some(Box::new(list)),
            ..Default::default()
        }
    }

    /// 決まった見出しの一覧 (v0.5)。
    pub(crate) fn for_list(root: PathBuf, title: Message, files: Vec<FileHits>) -> Self {
        let count = files.iter().map(|f| f.hits.len()).sum();
        Self {
            root,
            files,
            count,
            summary: Some(ProjectSummary::default()),
            fixed_title: Some(title),
            ..Default::default()
        }
    }

    /// 診断の一覧 (04 §11.3.3)。
    pub(crate) fn for_diagnostics(root: PathBuf, title: Message, files: Vec<FileHits>) -> Self {
        Self {
            diagnostics: true,
            ..Self::for_list(root, title, files)
        }
    }

    pub(crate) fn is_diagnostics(&self) -> bool {
        self.diagnostics
    }

    /// 名前の変更の確認の一覧 (v0.5。04 §11.3)。置換の確認と同じ形で出す。
    pub(crate) fn for_rename(
        root: PathBuf,
        title: Message,
        name: String,
        edits: Vec<crate::jobs::LspFileEdit>,
        after_edit: Option<crate::lspcode::AfterEdit>,
    ) -> Self {
        let files: Vec<FileHits> = edits
            .iter()
            .map(|f| FileHits {
                path: f.path.clone(),
                hits: f
                    .edits
                    .iter()
                    .map(|e| crate::jobs::Hit {
                        line: e.line,
                        column: e.column,
                        preview: e.before.clone(),
                    })
                    .collect(),
            })
            .collect();
        let after = edits
            .iter()
            .map(|f| f.edits.iter().map(|e| e.after.clone()).collect())
            .collect();
        let mut r = Self::for_list(root, title, files);
        r.replace = Some(ReplacePlan {
            replacement: name,
            excluded: Default::default(),
            after,
        });
        r.rename = Some(edits);
        r.after = after_edit;
        r
    }

    /// F5 で探し直せるか (決まった一覧と、確認の途中のものは探し直さない。05 §3.6)。
    pub(crate) fn can_refresh(&self) -> bool {
        self.fixed_title.is_none() && self.convert.is_none() && self.replace.is_none()
    }

    /// 置換や名前の変更の確認の途中か。
    pub(crate) fn is_review(&self) -> bool {
        self.replace.is_some() || self.convert.is_some()
    }

    /// 一括変換の一覧か。
    pub(crate) fn is_convert(&self) -> bool {
        self.convert.is_some()
    }

    pub(crate) fn convert(&self) -> Option<&crate::convert::ConvertList> {
        self.convert.as_deref()
    }

    pub(crate) fn convert_mut(&mut self) -> Option<&mut crate::convert::ConvertList> {
        self.convert.as_deref_mut()
    }

    /// 一括変換の一覧の、行のファイルの番号。
    pub(crate) fn row(&self, line: usize) -> Option<usize> {
        self.rows.get(line).copied().flatten()
    }

    /// 本文と行き先を作る。
    fn build(&mut self) -> String {
        let mut out = String::new();
        self.targets.clear();
        self.items.clear();
        self.rows.clear();
        if let Some(list) = &self.convert {
            return list.build(&mut self.targets, &mut self.rows);
        }
        for (fi, f) in self.files.iter().enumerate() {
            let rel = relative(&f.path, &self.root).unwrap_or_else(|| f.path.clone());
            out.push_str(&sanitize(&rel.to_string_lossy()));
            out.push_str(&format!(" ({})\n", f.hits.len()));
            self.targets.push(Some((f.path.clone(), 0, 0)));
            self.items.push(None);
            for (hi, h) in f.hits.iter().enumerate() {
                let text: String = sanitize(&h.preview.replace('\t', " "));
                let target = Some((f.path.clone(), h.line, h.column));
                match &self.replace {
                    None => out.push_str(&format!("{:>6}: {text}\n", h.line + 1)),
                    Some(plan) => {
                        // 置換の確認: 外した行は [ ]、置き換える行は [x] と、置き換えた後の行
                        let on = !plan.excluded.contains(&(fi, hi));
                        let mark = if on { "[x]" } else { "[ ]" };
                        out.push_str(&format!("{mark}{:>6}: {text}\n", h.line + 1));
                        if on {
                            let after = plan
                                .after
                                .get(fi)
                                .and_then(|v| v.get(hi))
                                .map(|s| sanitize(&s.replace('\t', " ")))
                                .unwrap_or_default();
                            out.push_str(&format!("     -> {after}\n"));
                            self.targets.push(target.clone());
                            self.items.push(Some((fi, hi)));
                        }
                    }
                }
                self.targets.push(target);
                self.items.push(Some((fi, hi)));
            }
            out.push('\n');
            self.targets.push(None);
            self.items.push(None);
        }
        out
    }

    /// 見出し (タブと状態の表示)。
    fn title(&self) -> Message {
        if let Some(t) = &self.fixed_title {
            return t.clone();
        }
        if let Some(list) = &self.convert {
            return list.title(Some(&self.root));
        }
        let state = match &self.summary {
            None => "running",
            Some(s) if s.error.is_some() => "error",
            Some(s) if s.stopped => "stopped",
            Some(s) if s.capped => "capped",
            Some(_) => "done",
        };
        Message::new("project-results-title")
            .arg("pattern", sanitize(&self.query.pattern))
            .arg("count", self.count as u64)
            .arg("files", self.files.len() as u64)
            .arg("state", state)
    }
}

impl Core {
    /// `search.in_project`。条件の入力欄を出す。
    /// 全体検索と Git の根 (04 §7.2、§10.1)。開いたフォルダ、なければ今のファイルのフォルダ、
    /// 検索の結果を見ているときはその検索の根。
    pub(crate) fn work_root(&self) -> Option<PathBuf> {
        if let Some(r) = self.tree_root() {
            return Some(r.to_path_buf());
        }
        let d = self.main();
        if let DocRole::Results(r) = &d.role {
            return Some(r.root.clone()).filter(|p| !p.as_os_str().is_empty());
        }
        if let DocRole::Task(t) = &d.role {
            return Some(t.root.clone());
        }
        d.path
            .as_ref()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .or_else(|| self.git.root.clone())
    }

    pub(crate) fn cmd_search_in_project(&mut self, args: &Value) {
        if self.work_root().is_none() {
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
            self.start_project_search(self.search.query.clone());
            return;
        }
        if let Some(r) = self.search_seed() {
            self.search.query.pattern = self.cur_doc().text.slice_to_string(r.as_std());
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
        self.remember_search();
        self.project.files = files;
        self.start_project_search(self.search.query.clone());
    }

    /// `search.toggle_include_ignored`。
    pub(crate) fn toggle_include_ignored(&mut self) {
        self.project.include_ignored ^= true;
        self.redraw = true;
    }

    /// 結果のタブで、同じ文字列を今の条件で探し直す (05 §3.6)。
    pub(crate) fn project_search_again(&mut self) {
        let DocRole::Results(r) = &self.cur_doc().role else {
            return;
        };
        let pattern = r.query.pattern.clone();
        if pattern.is_empty() {
            return;
        }
        self.search.query.pattern = pattern;
        self.search.searcher = None;
        self.start_project_search(self.search.query.clone());
    }

    fn start_project_search(&mut self, query: SearchQuery) {
        let Some(root) = self.work_root() else {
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
            query: query.clone(),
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
            query,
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
    pub(crate) fn results_tab(&mut self, results: Results) -> DocId {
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
        // ツリーから探しても、ほかの一覧と同じように編集の領域にフォーカスを移す (ADR-0089)
        self.tree_unfocus();
        self.project.doc = Some(doc);
        self.set_results(doc, results);
        doc
    }

    pub(crate) fn set_results(&mut self, doc: DocId, mut results: Results) {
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
        if self.name_search_stop() {
            self.info("notice-name-stopped");
            return;
        }
        if self.project_is_convert() {
            self.cancel_convert();
            return;
        }
        if self.project.job.is_none()
            && let Some(doc) = self.project.doc
            && let Some(d) = self.docs.get_mut(&doc)
            && let DocRole::Results(r) = &mut d.role
            && r.replace.is_some()
        {
            // 置換の確認をやめる
            r.replace = None;
            let DocRole::Results(r) = std::mem::take(&mut d.role) else {
                return;
            };
            self.set_results(doc, *r);
            return;
        }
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
        // 診断や参照の一覧では、前に探した語を選ばない
        let query = (!r.query.pattern.is_empty()).then(|| r.query.clone());
        self.nav_push();
        self.open_at(path, l, c, query, env);
    }

    /// ファイルを開き、行と列 (行の中のバイト) へ動かす。読み込み中なら読み終えてから動かす。
    /// `query` があれば、その条件の一致を選ぶ。
    pub(crate) fn open_at(
        &mut self,
        path: PathBuf,
        line: usize,
        column: usize,
        query: Option<SearchQuery>,
        env: &Env<'_>,
    ) {
        self.request_open(path, None, false, env);
        let d = self.main_mut();
        if d.is_loading() {
            d.pending_goto = Some((line, column));
            d.pending_match = query;
        } else {
            self.goto_line_column(line, column, env);
            if let Some(q) = query {
                self.select_result_match(q, env);
            }
        }
    }

    /// 結果のタブから開いた位置の一致を選び、ファイルの中のほかの一致も強調する
    /// (ファイル内の検索と同じ。Esc で消える。v0.4.8)。
    pub(crate) fn select_result_match(&mut self, query: SearchQuery, env: &Env<'_>) {
        let cache = self.settings.cache_regex_bytes as usize;
        let Ok(s) = query.compile(cache) else {
            return;
        };
        // 次の一致へ進むのも、この条件で行う
        self.search.query = query;
        let text = self.cur_doc().text.clone();
        let pos = self.cur_view().selection.primary().head;
        let found = s
            .find_from(&text, pos)
            .filter(|r| r.start == pos && r.end > r.start);
        self.set_searcher(s);
        let v = self.cur_view_mut();
        v.search_highlight = true;
        v.search_origin = None;
        if let Some(r) = found {
            v.selection = Selection::single(Range::new(r.start, r.end));
        }
        self.ensure_visible(env);
        self.recount();
        self.redraw = true;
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

    // ---- プロジェクト全体の置換 (v0.4.8。ADR-0065) ----

    /// `search.replace_in_project`。置き換える文字列を尋ねる。
    pub(crate) fn cmd_replace_in_project(&mut self) {
        let ready = matches!(&self.cur_doc().role,
            DocRole::Results(r) if r.summary.is_some() && r.fixed_title.is_none());
        if !ready || self.project.job.is_some() {
            self.info("notice-project-replace-not-ready");
            return;
        }
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::ProjectReplace,
            vec![Field::new(
                "input-replace-with",
                self.search.replacement.clone(),
            )],
        ));
    }

    /// 置き換える文字列が決まった。結果のタブを確認の形にする。
    pub(crate) fn project_replace_plan(&mut self, replacement: String) {
        let Some(doc) = self.project.doc.filter(|d| self.docs.contains_key(d)) else {
            return;
        };
        let DocRole::Results(r) = &self.docs[&doc].role else {
            return;
        };
        let Ok(searcher) = r.query.compile(self.settings.cache_regex_bytes as usize) else {
            return;
        };
        self.search.replacement = replacement.clone();
        self.remember_replacement();
        let Some(d) = self.docs.get_mut(&doc).filter(|d| d.is_results()) else {
            return;
        };
        let DocRole::Results(mut r) = std::mem::take(&mut d.role) else {
            return;
        };
        let after = r
            .files
            .iter()
            .map(|f| {
                f.hits
                    .iter()
                    .map(|h| {
                        let t = evo_text::Text::from_str(&h.preview);
                        match searcher.replace_all(&t, &replacement, evo_text::Eol::Lf, 10_000) {
                            Ok((cs, _)) => {
                                let mut t = t.clone();
                                cs.apply(&mut t);
                                t.slice_to_string(0..t.len_bytes())
                            }
                            Err(_) => h.preview.clone(),
                        }
                    })
                    .collect()
            })
            .collect();
        r.replace = Some(ReplacePlan {
            replacement,
            excluded: Default::default(),
            after,
        });
        self.set_results(doc, *r);
        self.info("notice-project-replace-review");
    }

    /// `search.toggle_replace_line`。今の行の一致を置換に入れるか外すかを切り替える。
    pub(crate) fn toggle_replace_line(&mut self) {
        if self.is_convert_list() {
            self.toggle_convert_line();
            return;
        }
        let doc = self.cur_doc().id;
        let line = self
            .cur_doc()
            .text
            .line_of(self.cur_view().selection.primary().head);
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let DocRole::Results(r) = &mut d.role else {
            return;
        };
        let (Some(plan), Some(Some(item))) = (r.replace.as_mut(), r.items.get(line).copied())
        else {
            return;
        };
        if !plan.excluded.remove(&item) {
            plan.excluded.insert(item);
        }
        let DocRole::Results(r) = std::mem::take(&mut d.role) else {
            return;
        };
        self.set_results(doc, *r);
        // 同じ一致の行にカーソルを置く
        if let Some(DocRole::Results(r)) = self.docs.get(&doc).map(|d| &d.role)
            && let Some(l) = r.items.iter().position(|x| *x == Some(item))
        {
            let pos = self.docs[&doc].text.line_start(l);
            self.cur_view_mut().selection = Selection::point(pos);
        }
    }

    /// `search.replace_in_project_apply`。確認した置換を行う。
    pub(crate) fn apply_project_replace(&mut self, env: &Env<'_>) {
        if self.project_is_convert() {
            self.apply_convert(env);
            return;
        }
        let Some(doc) = self.project.doc.filter(|d| self.docs.contains_key(d)) else {
            return;
        };
        let DocRole::Results(r) = &self.docs[&doc].role else {
            return;
        };
        let Some(plan) = &r.replace else {
            self.info("notice-project-replace-not-ready");
            return;
        };
        if let Some(edits) = &r.rename {
            // 名前の変更 (v0.5)。外した行を除く
            let files: Vec<crate::jobs::LspFileEdit> = edits
                .iter()
                .enumerate()
                .map(|(fi, f)| crate::jobs::LspFileEdit {
                    path: f.path.clone(),
                    doc: f.doc,
                    edits: f
                        .edits
                        .iter()
                        .enumerate()
                        .filter(|(hi, _)| !plan.excluded.contains(&(fi, *hi)))
                        .map(|(_, e)| e.clone())
                        .collect(),
                })
                .collect();
            if let Some(d) = self.docs.get_mut(&doc)
                && let DocRole::Results(r) = &mut d.role
            {
                r.replace = None;
                r.rename = None;
                self.q.code.after = r.after.take();
            }
            if let Some(DocRole::Results(r)) =
                self.docs.get_mut(&doc).map(|d| std::mem::take(&mut d.role))
            {
                self.set_results(doc, *r);
            }
            self.apply_lsp_rename(files, env);
            return;
        }
        // ファイルごとに、置き換える行
        let mut files: Vec<(PathBuf, Vec<usize>)> = Vec::new();
        for (fi, f) in r.files.iter().enumerate() {
            let mut lines: Vec<usize> = f
                .hits
                .iter()
                .enumerate()
                .filter(|(hi, _)| !plan.excluded.contains(&(fi, *hi)))
                .map(|(_, h)| h.line)
                .collect();
            lines.sort_unstable();
            lines.dedup();
            if !lines.is_empty() {
                files.push((f.path.clone(), lines));
            }
        }
        if files.len() > PROJECT_REPLACE_MAX_FILES {
            self.notice_info(
                Message::new("notice-project-replace-too-many")
                    .arg("max", PROJECT_REPLACE_MAX_FILES as u64),
            );
            return;
        }
        let replacement = plan.replacement.clone();
        let query = r.query.clone();
        let Ok(searcher) = query.compile(self.settings.cache_regex_bytes as usize) else {
            return;
        };
        // 開いている文書は本文だけを書き換える (保存しない。文書ごとに1回の undo)
        let mut summary = ReplaceSummary::default();
        let mut closed = Vec::new();
        for (path, lines) in files {
            let open = self
                .docs
                .values()
                .find(|d| d.is_normal() && d.path.as_deref().is_some_and(|p| same(p, &path)))
                .map(|d| d.id);
            let Some(id) = open else {
                closed.push((path, lines));
                continue;
            };
            if !self.docs[&id].is_editable() {
                summary.skipped.push((path, ReplaceSkip::ReadOnly));
                continue;
            }
            let (text, eol) = (self.docs[&id].text.clone(), self.docs[&id].eol);
            let Some((cs, n)) =
                searcher.replace_on_lines(&text, &replacement, eol, &lines, usize::MAX / 2)
            else {
                summary.skipped.push((path, ReplaceSkip::Changed));
                continue;
            };
            let old = self.target.replace(id);
            let sel = self.main_selection().map(&cs);
            self.main_mut().history.seal();
            self.apply_change(cs, sel, crate::history::GroupKind::Other, env);
            self.main_mut().history.seal();
            self.target = old;
            summary.files += 1;
            summary.replaced += n;
        }
        if let Some(d) = self.docs.get_mut(&doc)
            && let DocRole::Results(r) = &mut d.role
        {
            r.replace = None;
        }
        if closed.is_empty() {
            self.project_replaced(summary, ReplaceSummary::default());
            return;
        }
        let req = ProjectReplace {
            files: closed,
            query,
            replacement,
            cache_bytes: self.settings.cache_regex_bytes as usize,
            default_eol: self.settings.eol_default,
            history: self
                .settings
                .history_enabled
                .then_some(crate::jobs::HistoryLimits {
                    max_versions: self.settings.history_max_versions,
                    max_total: self.settings.history_max_total,
                }),
            exact: Vec::new(),
        };
        self.start_job(
            doc,
            JobKind::ReplaceInFiles(Box::new(req)),
            JobPurpose::ProjectReplace(Box::new(summary)),
        );
        self.redraw = true;
    }

    /// 置換が終わった。結果を知らせ、検索をし直す。
    pub(crate) fn project_replaced(&mut self, open: ReplaceSummary, closed: ReplaceSummary) {
        let files = open.files + closed.files;
        let replaced = open.replaced + closed.replaced;
        let skipped: Vec<(PathBuf, ReplaceSkip)> =
            open.skipped.into_iter().chain(closed.skipped).collect();
        self.notify(evo_ui::Notice::info(
            Message::new("notice-project-replaced")
                .arg("replaced", replaced as u64)
                .arg("files", files as u64),
        ));
        self.notify_skipped(&skipped);
        let query = match self.project.doc.and_then(|d| self.docs.get(&d)) {
            Some(d) if let DocRole::Results(r) = &d.role => r.query.clone(),
            _ => self.search.query.clone(),
        };
        self.start_project_search(query);
    }

    /// 結果のタブが一括変換の一覧か (v0.4.10)。
    pub(crate) fn project_is_convert(&self) -> bool {
        self.project
            .doc
            .and_then(|d| self.docs.get(&d))
            .is_some_and(|d| matches!(&d.role, DocRole::Results(r) if r.is_convert()))
    }

    /// 飛ばしたファイルを知らせる (先頭の3つの名前と理由)。
    pub(crate) fn notify_skipped(&mut self, skipped: &[(PathBuf, ReplaceSkip)]) {
        if skipped.is_empty() {
            return;
        }
        let root = self.tree_root().map(PathBuf::from);
        let names: Vec<String> = skipped
            .iter()
            .take(3)
            .map(|(p, why)| {
                let rel = root
                    .as_deref()
                    .and_then(|r| relative(p, r))
                    .unwrap_or_else(|| p.clone());
                let why = match why {
                    ReplaceSkip::Changed => "changed",
                    ReplaceSkip::Unencodable => "unencodable",
                    ReplaceSkip::ReadOnly => "readonly",
                    ReplaceSkip::Unreadable => "unreadable",
                    ReplaceSkip::Modified => "modified",
                    ReplaceSkip::Failed => "failed",
                };
                format!("{} ({why})", sanitize(&rel.to_string_lossy()))
            })
            .collect();
        self.notify(evo_ui::Notice::warning(
            Message::new("notice-project-replace-skipped")
                .arg("count", skipped.len() as u64)
                .arg("names", names.join(", ")),
        ));
    }
}

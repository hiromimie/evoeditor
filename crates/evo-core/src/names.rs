//! 言語サーバーがない文書で、定義と使っている所を名前で探す (04 §11.3.4、ADR-0104)。
//!
//! 探すのは裏のジョブ (evo-app)。ここでは、探す名前を決め、届いた答えの出し方を決める。

use std::path::PathBuf;

use evo_text::Text;
use evo_ui::{Message, Notice, StatusItem};

use crate::core::{Core, Env, JobPurpose};
use crate::document::{DocRole, DocState};
use crate::jobs::{DocId, JobId, JobKind, JobOutcome, LspServerState, NameHits, NameSearch};
use crate::occurrences::name_range;
use crate::paths::within;
use crate::project::{PROJECT_CAP, PROJECT_MAX_FILE, Results};
use crate::sanitize::sanitize;

/// シンボルの規則のある言語 (evo-syntax の規則と同じ。04 §11.3.1)。
pub const LANGUAGES: &[&str] = &[
    "bash",
    "c",
    "cpp",
    "csharp",
    "go",
    "java",
    "javascript",
    "php",
    "powershell",
    "python",
    "rust",
    "tsx",
    "typescript",
];

/// 互いに名前を使い合う言語か。
pub fn same_family(a: &str, b: &str) -> bool {
    let family = |l: &str| match l {
        "c" | "cpp" => 1,
        "javascript" | "typescript" | "tsx" => 2,
        _ => 0,
    };
    a == b || family(a) != 0 && family(a) == family(b)
}

/// `-` でつながる名前がある言語か (`Get-Item` など)。
pub fn has_dashes(language: &str) -> bool {
    matches!(language, "powershell" | "bash")
}

/// 名前の大文字と小文字を区別する言語か。
pub fn case_matters(language: &str) -> bool {
    language != "powershell"
}

/// 走っている探し物。
#[derive(Debug, Clone)]
pub(crate) struct NameRun {
    job: JobId,
    doc: DocId,
    version: u64,
    pos: usize,
    name: String,
    definitions: bool,
    /// 言語サーバーを使わないわけ (`untrusted` か `none`)
    why: &'static str,
}

impl Core {
    /// 言語サーバーの代わりに、名前で探す文書か。
    pub(crate) fn finds_by_name(&self) -> bool {
        let v = self.cur_view();
        let Some(d) = self.docs.get(&v.doc).filter(|_| v.source.is_none()) else {
            return false;
        };
        let served = d
            .lsp
            .as_ref()
            .is_some_and(|l| l.state != LspServerState::Stopped);
        !served
            && matches!(d.role, DocRole::Normal)
            && matches!(d.state, DocState::Ready)
            && d.deferred.is_none()
            && d.path.is_some()
            && d.language.is_some_and(|l| LANGUAGES.contains(&l.id))
            && d.text.len_bytes() as u64 <= PROJECT_MAX_FILE
    }

    /// カーソルの所に、定義や使っている所を尋ねられる名前があるか。
    pub(crate) fn name_here(&self) -> bool {
        let (v, d) = (self.cur_view(), self.cur_doc());
        let dashes = d.language.is_some_and(|l| has_dashes(l.id));
        let pos = v.selection.primary().head.min(d.text.len_bytes());
        name_range(&d.text, &d.syntax.spans, pos, dashes).is_some()
    }

    /// 定義か使っている所を、名前で探し始める。言語サーバーを使う文書なら `false`。
    pub(crate) fn name_search(&mut self, definitions: bool) -> bool {
        if !self.finds_by_name() {
            return false;
        }
        let pos = self.cur_view().selection.primary().head;
        let d = &self.docs[&self.cur_view().doc];
        let (doc, version, language) = (d.id, d.version, d.language.expect("言語がある").id);
        let path = d.path.clone().expect("パスがある");
        let Some(name) = name_range(&d.text, &d.syntax.spans, pos, has_dashes(language))
            .map(|r| d.text.slice_to_string(r))
        else {
            self.info("notice-name-none-here");
            return true;
        };
        // 開いたフォルダの外の文書なら、その文書のフォルダの下
        let root = self
            .tree_root()
            .filter(|r| within(&path, r))
            .or(path.parent())
            .map_or_default(PathBuf::from);
        let open = self
            .docs
            .values()
            .filter(|d| !d.is_results() && !d.is_diff() && !d.is_loading())
            .filter_map(|d| {
                let p = d.path.as_ref()?;
                (d.id == doc || within(p, &root)).then(|| (p.clone(), d.text.clone()))
            })
            .collect();
        let why = if path.parent().is_some_and(|p| self.trusted_now(p)) {
            "none"
        } else {
            "untrusted"
        };
        self.name_search_stop();
        let req = NameSearch {
            root,
            path,
            language,
            name: name.clone(),
            definitions,
            exclude: self.settings.tree_exclude.clone(),
            open,
            cache_bytes: self.settings.cache_regex_bytes as usize,
            cap: PROJECT_CAP,
            max_file: PROJECT_MAX_FILE,
        };
        let job = self.start_job(doc, JobKind::FindName(Box::new(req)), JobPurpose::FindName);
        self.names = Some(NameRun {
            job,
            doc,
            version,
            pos,
            name,
            definitions,
            why,
        });
        self.redraw = true;
        true
    }

    /// 走っている探し物を止める。止めたら `true`。
    pub(crate) fn name_search_stop(&mut self) -> bool {
        let Some(run) = self.names.take() else {
            return false;
        };
        self.cancel_job(run.job);
        self.redraw = true;
        true
    }

    /// 探し終わった。
    pub(crate) fn names_found(&mut self, id: JobId, outcome: JobOutcome, env: &Env<'_>) {
        let Some(run) = self.names.take_if(|r| r.job == id) else {
            return;
        };
        self.redraw = true;
        let JobOutcome::Names(found) = outcome else {
            return;
        };
        if self.docs.get(&run.doc).map(|d| d.version) != Some(run.version) {
            self.info("notice-name-stale");
            return;
        }
        let text = |id: &str| Message::new(id).arg("name", sanitize(&run.name));
        let count: usize = found.files.iter().map(|f| f.hits.len()).sum();
        if count == 0 {
            let id = if run.definitions {
                "notice-name-no-definition"
            } else {
                "notice-name-no-references"
            };
            let key = self.first_key("lsp.references");
            self.notify(Notice::info(text(id).arg("key", key)));
            return;
        }
        if run.definitions && count == 1 {
            self.name_jump(&run, &found, env);
            return;
        }
        let title = if run.definitions {
            "name-definitions-title"
        } else {
            "name-references-title"
        };
        let title = text(title)
            .arg("count", count as u64)
            .arg("files", found.files.len() as u64)
            .arg("capped", if found.capped { "yes" } else { "no" });
        self.nav_push_at(run.doc, run.pos);
        self.results_tab(Results::for_list(found.root, title, found.files));
        self.notify(Notice::info(
            text("notice-name-searched").arg("why", run.why),
        ));
    }

    /// ただ1つの定義へ移る。
    fn name_jump(&mut self, run: &NameRun, found: &NameHits, env: &Env<'_>) {
        let (f, hit) = (&found.files[0], &found.files[0].hits[0]);
        let message = |id: &str| Message::new(id).arg("name", sanitize(&run.name));
        let d = &self.docs[&run.doc];
        let at = |t: &Text| t.line_start(hit.line.min(t.len_lines() - 1)) + hit.column;
        let here = d
            .path
            .as_ref()
            .is_some_and(|p| crate::paths::same(p, &f.path))
            && (at(&d.text)..=at(&d.text) + run.name.len()).contains(&run.pos);
        if here {
            let key = self.first_key("lsp.references");
            self.notify(Notice::info(message("notice-name-here").arg("key", key)));
            return;
        }
        self.nav_push_at(run.doc, run.pos);
        self.jump_to(f.path.clone(), hit.line, hit.column, env);
        self.notify(Notice::info(
            message("notice-name-searched").arg("why", run.why),
        ));
    }

    /// 探している間の状態表示。
    pub(crate) fn name_status(&self) -> Option<StatusItem> {
        let run = self
            .names
            .as_ref()
            .filter(|r| self.jobs.contains_key(&r.job))?;
        Some(StatusItem::Job(
            Message::new("status-name-searching").arg("name", sanitize(&run.name)),
        ))
    }
}

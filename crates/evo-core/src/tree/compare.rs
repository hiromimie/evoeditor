//! ツリーで比べる (v0.6.5。05 §2.7.1、ADR-0084)。
//!
//! 印の付いた2つのファイルは差分のビューで、2つのフォルダは一覧のタブ (文脈
//! `folder_compare`) で比べる。フォルダの比較は読むだけで、ファイルを書き換えない。

use std::path::{Path, PathBuf};

use evo_ui::Message;

use super::TreeJob;
use crate::commands::Context;
use crate::core::{Core, Env, JobPurpose};
use crate::document::{DocRole, ReadOnly};
use crate::jobs::{DocId, FolderComparison, FolderDiff, JobId, JobKind};
use crate::paths::same;
use crate::sanitize::sanitize;

/// フォルダの比較で数える件数の上限 (両方の和)。
const FOLDER_LIMIT: usize = 100_000;

/// フォルダ同士を比べた一覧のタブ (v0.6.5)。
#[derive(Debug, Clone)]
pub(crate) struct FolderCompareList {
    left: PathBuf,
    right: PathBuf,
    items: Vec<(PathBuf, FolderDiff)>,
    /// 行ごとの項目の番号 (見出しと案内の行は `None`)
    rows: Vec<Option<usize>>,
    /// 「同じ」も出す
    show_same: bool,
    stopped: bool,
    /// 比べているジョブ
    pub(crate) job: Option<JobId>,
}

impl Core {
    /// `tree.compare` (Ctrl+K =)。
    pub(crate) fn tree_compare(&mut self, env: &Env<'_>) {
        let marked = self.tree.as_ref().is_some_and(|t| !t.marks.is_empty());
        let targets = self.tree_targets();
        if marked {
            if targets.len() != 2 {
                self.info("notice-tree-compare-two");
                return;
            }
            let dirs: Vec<bool> = targets.iter().map(|p| self.tree_is_dir(p)).collect();
            match (dirs[0], dirs[1]) {
                (false, false) => self.compare_files(&targets[0], &targets[1], env),
                (true, true) => self.start_folder_compare(&targets[0], &targets[1]),
                _ => self.info("notice-tree-compare-mixed"),
            }
            return;
        }
        // 印がなければ、前に出ている文書と選んでいる行のファイル
        let Some((path, false)) = self.tree_selected() else {
            self.info("notice-tree-compare-two");
            return;
        };
        let main = self.main();
        let ok = main.path.as_deref().is_some_and(|p| !same(p, &path))
            && !main.is_diff()
            && matches!(main.role, DocRole::Normal);
        if !ok {
            self.info("notice-tree-compare-two");
            return;
        }
        if let Some(t) = self.tree.as_mut() {
            t.focused = false;
        }
        self.start_diff_file(path);
    }

    /// 読んだフォルダの中身から、フォルダかを見る。
    fn tree_is_dir(&self, p: &Path) -> bool {
        let Some(t) = self.tree.as_ref() else {
            return false;
        };
        let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else {
            return true; // ドライブの一番上
        };
        t.listing(parent).is_some_and(|l| {
            l.entries
                .iter()
                .any(|e| e.is_dir && std::ffi::OsStr::new(&e.name) == name)
        })
    }

    /// 2つのファイルを比べる (左は古い側)。右のファイルを開き、読めたら左と比べる。
    pub(crate) fn compare_files(&mut self, left: &Path, right: &Path, env: &Env<'_>) {
        if let Some(t) = self.tree.as_mut() {
            t.focused = false;
        }
        let open = self
            .views
            .values()
            .find(|v| {
                v.source.is_none()
                    && self.docs[&v.doc]
                        .path
                        .as_deref()
                        .is_some_and(|p| same(p, right))
                    && !self.docs[&v.doc].is_loading()
            })
            .map(|v| v.id);
        if let Some(vid) = open {
            self.show_view(vid);
            self.start_diff_file(left.to_path_buf());
            return;
        }
        self.filer.compare_after = Some((right.to_path_buf(), left.to_path_buf()));
        self.request_open(right.to_path_buf(), None, false, env);
    }

    /// 文書を読み終えた。比べる途中なら比べる。
    pub(crate) fn tree_compare_loaded(&mut self) {
        let Some((right, left)) = self.filer.compare_after.clone() else {
            return;
        };
        if !self.main().path.as_deref().is_some_and(|p| same(p, &right)) {
            return;
        }
        self.filer.compare_after = None;
        self.start_diff_file(left);
    }

    // ---- フォルダ ----

    /// フォルダの比較の一覧のタブを開いて比べ始める。
    pub(crate) fn start_folder_compare(&mut self, left: &Path, right: &Path) {
        let existing = self
            .docs
            .values()
            .find(|d| {
                matches!(&d.role, DocRole::FolderCompare(l)
                    if same(&l.left, left) && same(&l.right, right))
            })
            .map(|d| d.id);
        let doc = self.git_tab(existing);
        let show_same = match self.docs.get(&doc).map(|d| &d.role) {
            Some(DocRole::FolderCompare(l)) => l.show_same,
            _ => false,
        };
        if let Some(d) = self.docs.get_mut(&doc) {
            d.read_only = Some(ReadOnly::FolderCompare);
            d.title = Some(folder_title(left, right));
            d.role = DocRole::FolderCompare(Box::new(FolderCompareList {
                left: left.to_path_buf(),
                right: right.to_path_buf(),
                items: Vec::new(),
                rows: Vec::new(),
                show_same,
                stopped: false,
                job: None,
            }));
        }
        self.folder_compare_run(doc);
    }

    fn folder_compare_run(&mut self, doc: DocId) {
        let Some(DocRole::FolderCompare(l)) = self.docs.get(&doc).map(|d| &d.role) else {
            return;
        };
        let (left, right, old) = (l.left.clone(), l.right.clone(), l.job);
        if let Some(j) = old {
            self.cancel_job(j);
        }
        let exclude = self.settings.tree_exclude.clone();
        // .gitignore などに当たるものは比べない (05 §2.7.1)
        let with_ignored = false;
        let id = self.start_job(
            doc,
            JobKind::CompareFolders {
                left,
                right,
                exclude,
                with_ignored,
                limit: FOLDER_LIMIT,
            },
            JobPurpose::Tree(TreeJob::FolderCompare(doc)),
        );
        if let Some(d) = self.docs.get_mut(&doc)
            && let DocRole::FolderCompare(l) = &mut d.role
        {
            l.job = Some(id);
        }
        self.folder_compare_fill(doc);
    }

    /// 比べ終えた。
    pub(crate) fn folder_compare_done(
        &mut self,
        doc: DocId,
        r: Result<Box<FolderComparison>, String>,
    ) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let DocRole::FolderCompare(l) = &mut d.role else {
            return;
        };
        l.job = None;
        match r {
            Ok(c) => {
                l.items = c.items;
                l.stopped = c.stopped;
                if c.stopped {
                    self.notify(evo_ui::Notice::info(
                        Message::new("notice-tree-compare-stopped")
                            .arg("count", FOLDER_LIMIT as u64),
                    ));
                }
            }
            Err(e) => {
                self.notify(evo_ui::Notice::error(
                    Message::new("notice-tree-compare-failed").arg("reason", sanitize(&e)),
                ));
            }
        }
        self.folder_compare_fill(doc);
    }

    /// 一覧のタブの本文を作り直す。
    fn folder_compare_fill(&mut self, doc: DocId) {
        let hint = self.git_list_hint(Context::FolderCompare);
        let label = |c: &Core, id: &str| c.label(id);
        let Some(DocRole::FolderCompare(l)) = self.docs.get(&doc).map(|d| &d.role) else {
            return;
        };
        let mut out = format!("{hint}\n");
        let mut rows = vec![None];
        let count = |k: FolderDiff| l.items.iter().filter(|(_, d)| *d == k).count();
        out.push_str(&format!(
            "{}: {}\n{}: {}\n",
            label(self, "tree-compare-left"),
            sanitize(&l.left.to_string_lossy()),
            label(self, "tree-compare-right"),
            sanitize(&l.right.to_string_lossy()),
        ));
        rows.extend([None, None]);
        if l.job.is_some() {
            out.push_str(&label(self, "tree-compare-running"));
            out.push('\n');
            rows.push(None);
        } else {
            out.push_str(&format!(
                "{} {}  {} {}  {} {}  {} {}{}\n",
                label(self, "tree-compare-differ"),
                count(FolderDiff::Differ),
                label(self, "tree-compare-left-only"),
                count(FolderDiff::LeftOnly),
                label(self, "tree-compare-right-only"),
                count(FolderDiff::RightOnly),
                label(self, "tree-compare-same"),
                count(FolderDiff::Same),
                if l.show_same {
                    String::new()
                } else {
                    format!(" ({})", label(self, "tree-compare-same-hidden"))
                }
            ));
            rows.push(None);
            for (i, (p, k)) in l.items.iter().enumerate() {
                if *k == FolderDiff::Same && !l.show_same {
                    continue;
                }
                let kind = label(
                    self,
                    match k {
                        FolderDiff::LeftOnly => "tree-compare-left-only",
                        FolderDiff::RightOnly => "tree-compare-right-only",
                        FolderDiff::Differ => "tree-compare-differ",
                        FolderDiff::Same => "tree-compare-same",
                    },
                );
                out.push_str(&format!("  {kind}  {}\n", sanitize(&p.to_string_lossy())));
                rows.push(Some(i));
            }
        }
        let old_lines = self.list_lines(doc);
        if let Some(d) = self.docs.get_mut(&doc) {
            d.set_text(evo_text::Text::from_str(&out));
            d.version += 1;
            if let DocRole::FolderCompare(l) = &mut d.role {
                l.rows = rows;
            }
        }
        self.keep_list_lines(doc, &old_lines);
        // カーソルが見出しにあれば、最初の項目の行へ
        let first = match self.docs.get(&doc).map(|d| &d.role) {
            Some(DocRole::FolderCompare(l)) => l.rows.iter().position(Option::is_some),
            _ => None,
        };
        if let Some(first) = first {
            let start = self.docs[&doc].text.line_start(first);
            let views: Vec<_> = self
                .views
                .values()
                .filter(|v| v.doc == doc && v.source.is_none())
                .map(|v| v.id)
                .collect();
            for vid in views {
                if let Some(v) = self.views.get_mut(&vid) {
                    let line = self.docs[&doc].text.line_of(v.selection.primary().head);
                    if line < first {
                        v.selection = evo_text::Selection::point(start);
                    }
                }
            }
        }
        self.redraw = true;
    }

    /// 一覧の文脈 (05 §3.5)。
    pub(crate) fn folder_compare_context(&self) -> Option<Context> {
        matches!(self.cur_doc().role, DocRole::FolderCompare(_)).then_some(Context::FolderCompare)
    }

    /// カーソルのある行の項目 (左のパス、右のパス、結果)。
    fn folder_compare_row(&self) -> Option<(PathBuf, PathBuf, FolderDiff)> {
        let doc = self.cur_doc();
        let DocRole::FolderCompare(l) = &doc.role else {
            return None;
        };
        let line = doc.text.line_of(self.cur_view().selection.primary().head);
        let i = l.rows.get(line).copied().flatten()?;
        let (rel, k) = l.items.get(i)?;
        Some((l.left.join(rel), l.right.join(rel), *k))
    }

    /// `tree.compare_open` (Enter): 違うものは差分のビュー、片方だけのものは開く。
    pub(crate) fn folder_compare_open(&mut self, env: &Env<'_>) {
        let Some((left, right, k)) = self.folder_compare_row() else {
            if self.folder_compare_context().is_some() {
                self.info("notice-git-pick-file");
            }
            return;
        };
        match k {
            FolderDiff::LeftOnly => self.request_open(left, None, false, env),
            FolderDiff::RightOnly => self.request_open(right, None, false, env),
            FolderDiff::Differ | FolderDiff::Same => self.compare_files(&left, &right, env),
        }
    }

    /// `tree.compare_toggle_same` (H)。
    pub(crate) fn folder_compare_toggle_same(&mut self) {
        let doc = self.cur_doc().id;
        if let Some(d) = self.docs.get_mut(&doc)
            && let DocRole::FolderCompare(l) = &mut d.role
        {
            l.show_same = !l.show_same;
        } else {
            return;
        }
        self.folder_compare_fill(doc);
    }

    /// `tree.compare_refresh` (F5、R)。
    pub(crate) fn folder_compare_refresh(&mut self) {
        let doc = self.cur_doc().id;
        if matches!(self.cur_doc().role, DocRole::FolderCompare(_)) {
            self.folder_compare_run(doc);
        }
    }

    /// `tree.compare_stop` (Esc): 比べている途中ならやめる。
    pub(crate) fn folder_compare_stop(&mut self) {
        let doc = self.cur_doc().id;
        let job = match &self.cur_doc().role {
            DocRole::FolderCompare(l) => l.job,
            _ => return,
        };
        let Some(j) = job else {
            return;
        };
        self.cancel_job(j);
        if let Some(d) = self.docs.get_mut(&doc)
            && let DocRole::FolderCompare(l) = &mut d.role
        {
            l.job = None;
        }
        self.info("notice-tree-compare-cancelled");
        self.folder_compare_fill(doc);
    }
}

/// 見出し (「比べる: 左 ↔ 右」)。
fn folder_title(left: &Path, right: &Path) -> Message {
    let name = |p: &Path| {
        sanitize(
            &p.file_name()
                .map_or_else(|| p.to_string_lossy(), |n| n.to_string_lossy()),
        )
    };
    Message::new("title-folder-compare")
        .arg("left", name(left))
        .arg("right", name(right))
}

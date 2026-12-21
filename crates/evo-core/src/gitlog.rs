//! v0.6.1 の履歴を見る操作 (04 §10.7.4、§10.7.8、05 §2.8.1、ADR-0074)。
//!
//! 履歴の一覧 (グラフ、ファイルの履歴、絞り込み、続きを読む)、過去のコミットへ切り替える、
//! 過去の版と比べる、範囲の比較。git を動かすのは evo-app のジョブ (`JobKind::GitRun`)。

use std::path::PathBuf;
use std::sync::Arc;

use evo_ui::{InputKind, Message};

use crate::commands::Context;
use crate::core::{Core, Env, JobPurpose};
use crate::document::DocRole;
use crate::gitops::{GitConfirm, GitListKind, GitRow};
use crate::jobs::{DiffSource, DocId, GitCmd, GitLogFilter, GitLogLine, JobKind, SyntaxSpan};
use crate::paths::{relative, within};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, Field, InputPurpose, InputState};

/// 履歴を一度に読む数 (04 §10.7.4)。
pub(crate) const LOG_PAGE: usize = 500;

/// 版の名前を尋ねる入力欄の使い道。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RevPurpose {
    /// 過去のコミットへ切り替える
    Checkout,
    /// 文書と過去の版を比べる
    DiffWith(DocId),
    /// 2つの版を比べる (2つの欄)
    Compare,
    /// cherry-pick するコミット (v0.6.3)
    CherryPick,
    /// revert するコミット (v0.6.3)
    Revert,
    /// reset の先 (v0.6.3)
    Reset,
    /// 対話の rebase の元 (v0.6.3)
    RebaseBase,
}

/// グラフの列の色 (構文の色の名前を借りる)。
const GRAPH_COLORS: &[&str] = &["function", "string", "keyword", "type", "constant", "tag"];

/// 版の名前として受け付けるか (オプションに見えるもの、空白、制御文字は断る)。
pub(crate) fn valid_rev(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// 絞り込みの条件を見出し用の短い文にする。
fn filter_text(f: &GitLogFilter) -> String {
    let mut parts = Vec::new();
    if !f.message.is_empty() {
        parts.push(format!("\"{}\"", f.message));
    }
    if !f.author.is_empty() {
        parts.push(format!("@{}", f.author));
    }
    if !f.path.is_empty() {
        parts.push(f.path.clone());
    }
    sanitize(&parts.join(" "))
}

impl Core {
    /// `git.log`、`git.log_file`。`file` なら今の文書のファイルの履歴。
    pub(crate) fn git_log_open(&mut self, file: bool, filter: GitLogFilter) {
        let file = if file {
            match self.git_doc_path() {
                Some(p) => Some(p),
                None => {
                    self.info("notice-git-not-in-repo");
                    return;
                }
            }
        } else {
            None
        };
        self.git_list_open(GitListKind::Log { file, filter });
    }

    /// 今の文書のパス (リポジトリの中にあるときだけ)。
    fn git_doc_path(&self) -> Option<PathBuf> {
        let repo = self.git.repo.as_ref()?;
        let p = self.main().path.clone()?;
        within(&p, &repo.workdir).then_some(p)
    }

    /// 履歴の一覧の、カーソルの行のコミット。
    pub(crate) fn git_log_row(&self) -> Option<String> {
        match self.git_list_row() {
            Some((GitListKind::Log { .. }, GitRow::Commit(h))) => Some(h),
            _ => None,
        }
    }

    /// 履歴の一覧で Enter: コミットの中身を開くか、続きを読む。
    pub(crate) fn git_log_enter(&mut self) {
        match self.git_list_row() {
            Some((GitListKind::Log { .. }, GitRow::Commit(h))) => {
                self.git_list_open(GitListKind::Commit {
                    rev: h,
                    parent: None,
                });
            }
            Some((kind @ GitListKind::Log { .. }, GitRow::More)) => {
                let id = self.cur_view().doc;
                let limit = match self.docs.get_mut(&id).map(|d| &mut d.role) {
                    Some(DocRole::GitList(l)) => {
                        l.limit += LOG_PAGE;
                        l.limit
                    }
                    _ => return,
                };
                self.git_list_load(kind, limit);
            }
            _ => self.info("notice-git-pick-row"),
        }
    }

    /// `git.log_filter`。入力欄でメッセージ、作者、パスの語を尋ねる。
    pub(crate) fn git_log_filter(&mut self) {
        let now = match &self.cur_doc().role {
            DocRole::GitList(l) => match &l.kind {
                GitListKind::Log { filter, .. } => filter.clone(),
                _ => GitLogFilter::default(),
            },
            _ => GitLogFilter::default(),
        };
        let mut input = InputState::new(
            InputKind::Name,
            InputPurpose::GitLogFilter,
            vec![
                Field::new("input-log-message", now.message),
                Field::new("input-log-author", now.author),
                Field::new("input-log-path", now.path),
            ],
        );
        input.active = 0;
        self.open_input(input);
    }

    /// 版の名前などの入力欄で決めた。
    pub(crate) fn git_rev_input_accept(
        &mut self,
        purpose: InputPurpose,
        fields: &[String],
        env: &Env<'_>,
    ) {
        let field = |i: usize| {
            fields
                .get(i)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        match purpose {
            InputPurpose::GitLogFilter => {
                self.input = None;
                let filter = GitLogFilter {
                    message: field(0),
                    author: field(1),
                    path: field(2),
                };
                self.git_log_refilter(filter);
            }
            InputPurpose::GitRevision(RevPurpose::Checkout) => {
                let rev = field(0);
                if !self.git_rev_ok(&rev) {
                    return;
                }
                self.input = None;
                self.git_checkout_ask(rev);
            }
            InputPurpose::GitRevision(RevPurpose::DiffWith(doc)) => {
                let rev = field(0);
                if !self.git_rev_ok(&rev) {
                    return;
                }
                self.input = None;
                self.git_diff_revision_doc(doc, rev, env);
            }
            InputPurpose::GitRevision(RevPurpose::Compare) => {
                let (a, b) = (field(0), field(1));
                // 1つ目の欄に `A...B` か `A..B` と書いたら、2つ目の欄は使わない
                let (left, right, three_dot) = match (a.split_once("..."), a.split_once("..")) {
                    (Some((l, r)), _) => (l.to_string(), r.to_string(), true),
                    (None, Some((l, r))) => (l.to_string(), r.to_string(), false),
                    _ => (a, b, false),
                };
                if !self.git_rev_ok(&left) || !self.git_rev_ok(&right) {
                    return;
                }
                self.input = None;
                self.git_list_open(GitListKind::Compare {
                    left,
                    right,
                    three_dot,
                });
            }
            InputPurpose::GitRevision(
                p @ (RevPurpose::CherryPick
                | RevPurpose::Revert
                | RevPurpose::Reset
                | RevPurpose::RebaseBase),
            ) => {
                let rev = field(0);
                if !self.git_rev_ok(&rev) {
                    return;
                }
                self.git_rewrite_input(p, rev);
            }
            _ => {}
        }
    }

    /// 入力欄の版の名前を確かめる。だめなら欄に印を付ける。
    fn git_rev_ok(&mut self, rev: &str) -> bool {
        if valid_rev(rev) {
            return true;
        }
        if let Some(i) = self.input.as_mut() {
            i.error = Some(sanitize(rev));
            self.redraw = true;
        }
        false
    }

    /// 絞り込みを変える。履歴の一覧のタブにいればそのタブを、いなければリポジトリの履歴を開く。
    fn git_log_refilter(&mut self, filter: GitLogFilter) {
        let id = self.cur_view().doc;
        let file = match self.docs.get_mut(&id).map(|d| &mut d.role) {
            Some(DocRole::GitList(l)) => match &mut l.kind {
                GitListKind::Log { file, filter: f } => {
                    *f = filter.clone();
                    l.limit = LOG_PAGE;
                    Some(file.clone())
                }
                _ => None,
            },
            _ => None,
        };
        match file {
            Some(file) => self.git_list_load(GitListKind::Log { file, filter }, LOG_PAGE),
            None => self.git_list_open(GitListKind::Log { file: None, filter }),
        }
    }

    /// 履歴の一覧の本文を作る。
    pub(crate) fn git_fill_log(
        &mut self,
        file: Option<PathBuf>,
        filter: GitLogFilter,
        limit: usize,
        lines: Vec<GitLogLine>,
    ) {
        let root = self
            .git
            .repo
            .as_ref()
            .map(|r| r.workdir.clone())
            .unwrap_or_default();
        let count = lines.iter().filter(|l| l.commit.is_some()).count();
        let mut out = format!("{}\n", self.git_list_hint(Context::Log));
        let mut rows = vec![None];
        let mut spans: Vec<SyntaxSpan> = Vec::new();
        let heading = match &file {
            Some(p) => {
                let rel = relative(p, &root).unwrap_or_else(|| p.clone());
                format!(
                    "{} ({count}): {}",
                    self.label_or("git-log-heading-file", "File history"),
                    sanitize(&rel.to_string_lossy())
                )
            }
            None => format!("{} ({count})", self.label_or("git-log-heading", "History")),
        };
        out.push_str(&heading);
        if !filter.is_empty() {
            out.push_str(&format!(
                "  [{}: {}]",
                self.label_or("git-log-filtered", "Filter"),
                filter_text(&filter)
            ));
        }
        out.push('\n');
        rows.push(None);
        let mut span = |out: &str, start: usize, name: &'static str| {
            if out.len() > start {
                spans.push(SyntaxSpan {
                    range: start..out.len(),
                    name: Arc::from(name),
                });
            }
        };
        for l in &lines {
            // グラフの文字は列ごとに色を変える (04 §10.7.4)
            let graph = sanitize(&l.graph);
            for (col, ch) in graph.chars().enumerate() {
                let start = out.len();
                out.push(ch);
                if ch != ' ' {
                    span(&out, start, GRAPH_COLORS[(col / 2) % GRAPH_COLORS.len()]);
                }
            }
            match &l.commit {
                None => {
                    out.push('\n');
                    rows.push(None);
                }
                Some(c) => {
                    if !graph.is_empty() {
                        out.push(' ');
                    }
                    let short: String = c.hash.chars().take(7).collect();
                    let start = out.len();
                    out.push_str(&short);
                    span(&out, start, "number");
                    out.push_str("  ");
                    let start = out.len();
                    out.push_str(&sanitize(&c.date));
                    span(&out, start, "comment");
                    out.push_str("  ");
                    let start = out.len();
                    out.push_str(&sanitize(&c.author));
                    span(&out, start, "attribute");
                    out.push_str("  ");
                    if !c.refs.is_empty() {
                        let start = out.len();
                        out.push_str(&format!("({})", sanitize(&c.refs)));
                        span(&out, start, "keyword");
                        out.push(' ');
                    }
                    out.push_str(&sanitize(&c.subject));
                    out.push('\n');
                    rows.push(Some(GitRow::Commit(c.hash.clone())));
                }
            }
        }
        if count >= limit {
            out.push_str(&format!(
                "  {}\n",
                self.label_or("git-log-more", "... (Enter: read more)")
            ));
            rows.push(Some(GitRow::More));
        }
        let title = match (&file, filter.is_empty()) {
            (Some(p), _) => Message::new("git-log-file-title").arg(
                "name",
                sanitize(&p.file_name().unwrap_or_default().to_string_lossy()),
            ),
            (None, true) => Message::new("git-log-title"),
            (None, false) => {
                Message::new("git-log-filtered-title").arg("filter", filter_text(&filter))
            }
        };
        let kind = GitListKind::Log { file, filter };
        self.git_list_fill(kind.clone(), title, out, rows);
        // 列の色 (読み取り専用の一覧なので、構文の色の欄を借りる)
        if let Some(d) = self
            .docs
            .values_mut()
            .find(|d| matches!(&d.role, DocRole::GitList(l) if l.kind == kind))
        {
            d.syntax.spans = spans;
        }
    }

    // ---- 過去のコミットへ切り替える ----

    /// `git.checkout_revision`。履歴の行ならそのコミット、ほかは入力欄で尋ねる。
    pub(crate) fn git_checkout_revision(&mut self) {
        if let Some(h) = self.git_log_row() {
            self.git_checkout_ask(h);
            return;
        }
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitRevision(RevPurpose::Checkout),
            vec![Field::new("input-revision", String::new())],
        ));
    }

    /// 切り離した HEAD になることを知らせてから切り替える (04 §10.7.4)。
    fn git_checkout_ask(&mut self, rev: String) {
        let short: String = rev.chars().take(12).collect();
        self.git_ask(
            Message::new("confirm-git-detach").arg("rev", sanitize(&short)),
            Vec::new(),
            vec![
                (
                    "choice-git-detach",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::SwitchDetach(
                        rev,
                    ))))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    // ---- 過去の版と比べる ----

    /// `git.diff_with_revision`。ファイルの履歴の行なら、そのコミットの版とファイルを比べる。
    /// ほかは今の文書と、入力欄で入れた版を比べる。
    pub(crate) fn git_diff_with_revision(&mut self, env: &Env<'_>) {
        if let Some((GitListKind::Log { file, .. }, GitRow::Commit(h))) = self.git_list_row() {
            let Some(path) = file else {
                self.info("notice-git-log-file-only");
                return;
            };
            self.request_open(path, None, false, env);
            let d = self.main_mut();
            if d.is_loading() {
                d.pending_revision = Some(h);
            } else {
                let id = d.id;
                self.git_diff_revision_doc(id, h, env);
            }
            return;
        }
        if matches!(self.cur_doc().role, DocRole::GitList(_)) {
            self.info("notice-git-pick-row");
            return;
        }
        if self.git_doc_path().is_none() {
            self.info("notice-git-not-in-repo");
            return;
        }
        let doc = self.main_id();
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitRevision(RevPurpose::DiffWith(doc)),
            vec![Field::new("input-revision", "HEAD".into())],
        ));
    }

    /// 文書と過去の版の差分を開く。
    pub(crate) fn git_diff_revision_doc(&mut self, doc: DocId, rev: String, env: &Env<'_>) {
        let (Some(repo), Some(d)) = (self.git.repo.clone(), self.docs.get(&doc)) else {
            return;
        };
        let Some(path) = d.path.clone() else {
            return;
        };
        let other = DiffSource::Revision {
            workdir: repo.workdir,
            path,
            rev,
            encoding: d.encoding,
        };
        let text = d.text.clone();
        self.start_job(
            doc,
            JobKind::Diff {
                text,
                other: other.clone(),
            },
            JobPurpose::Diff(other, None),
        );
        let _ = env;
    }

    // ---- 範囲の比較 ----

    /// `git.compare_revisions`。2つの版を尋ねる。ブランチや履歴の行なら、その行と今の HEAD を入れておく。
    pub(crate) fn git_compare_revisions(&mut self) {
        let row = match self.git_list_row() {
            Some((_, GitRow::Branch { name, .. })) => Some(name),
            Some((_, GitRow::Commit(h))) => Some(h.chars().take(12).collect()),
            _ => None,
        };
        let (left, right) = match row {
            Some(r) => ("HEAD".to_string(), r),
            None => (String::new(), "HEAD".to_string()),
        };
        let mut input = InputState::new(
            InputKind::Name,
            InputPurpose::GitRevision(RevPurpose::Compare),
            vec![
                Field::new("input-revision-left", left),
                Field::new("input-revision-right", right),
            ],
        );
        input.active = 0;
        self.open_input(input);
    }

    /// 範囲の比較の結果をタブに入れる (コミットの中身と同じ形。05 §2.8.1)。
    pub(crate) fn git_fill_compare(
        &mut self,
        left: String,
        right: String,
        three_dot: bool,
        base: Option<String>,
        files: Vec<(char, PathBuf)>,
    ) {
        let dots = if three_dot { "..." } else { ".." };
        // ファイルを開くときの左の版 (分かれた所からなら、分かれた所のコミット)
        let from = base.unwrap_or_else(|| left.clone());
        let root = self
            .git
            .repo
            .as_ref()
            .map(|r| r.workdir.clone())
            .unwrap_or_default();
        let mut out = format!(
            "{} {}{dots}{}\n\n{} ({})\n",
            self.label_or("git-compare-heading", "Compare"),
            sanitize(&left),
            sanitize(&right),
            self.label_or("git-commit-files", "Files"),
            files.len()
        );
        let mut rows = vec![None, None, None];
        for (k, p) in &files {
            let rel = relative(p, &root).unwrap_or_else(|| p.clone());
            out.push_str(&format!("  {k}  {}\n", sanitize(&rel.to_string_lossy())));
            rows.push(Some(GitRow::RevFile {
                path: p.clone(),
                left: from.clone(),
                right: right.clone(),
            }));
        }
        let title = Message::new("git-compare-title")
            .arg("left", sanitize(&left))
            .arg("dots", dots)
            .arg("right", sanitize(&right));
        let kind = GitListKind::Compare {
            left,
            right,
            three_dot,
        };
        self.git_list_fill(kind, title, out, rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions() {
        assert!(valid_rev("HEAD~3"));
        assert!(valid_rev("main"));
        assert!(valid_rev("v1.0"));
        assert!(!valid_rev(""));
        assert!(!valid_rev("--all"));
        assert!(!valid_rev("a b"));
        assert!(!valid_rev("a\u{1b}"));
    }

    #[test]
    fn filter_texts() {
        let f = GitLogFilter {
            message: "fix".into(),
            author: "hiro".into(),
            path: String::new(),
        };
        assert_eq!(filter_text(&f), "\"fix\" @hiro");
    }
}

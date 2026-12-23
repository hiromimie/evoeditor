//! Git の状態と変更行 (04 §10、05 §2.8。v0.4)。
//!
//! リポジトリを探す、状態を求める、index の内容を読むのは evo-app のジョブ (evo-vcs) で、
//! ここはその結果を持ち、きっかけを決め、変更行を文書の編集に合わせて写す。

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use evo_text::{Assoc, ChangeSet, LineToken, Text};
use evo_ui::DiffKind;
use imara_diff::{Algorithm, Diff, InternedInput, TokenSource};

use evo_text::Selection;
use evo_ui::{Message, Notice, ViewId};

use crate::commands::Context;
use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::document::{DocRole, ReadOnly};
use crate::jobs::{
    DiffSource, DocId, GitChangeKind, GitError, GitInfo, GitMissing, GitRepo, JobId, JobKind,
    JobOutcome, LineMark,
};
use crate::paths::{relative, same, within};
use crate::sanitize::sanitize;
use crate::trust::TrustWait;

/// 編集が止まってから変更行を比べ直すまで (04 §10.2)。
const MARKS_DELAY: Duration = Duration::from_millis(300);
/// これより大きい文書には変更行を出さない (05 §2.8)。
pub const MARKS_MAX: usize = 2 * 1024 * 1024;

/// Git のジョブの目的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitJob {
    /// `.git` があるかを見る (見たフォルダ。v0.5)
    Probe(PathBuf),
    /// リポジトリを探す (探したフォルダ)
    Discover(PathBuf),
    /// 状態を求める
    Status,
    /// index の内容を読む (文書)
    Base(DocId),
    /// 変更行を求める (文書)
    Marks(DocId),
    /// ステージ、取り消し、コミット
    Op(GitOp),
    /// fetch と push (v0.5)
    Remote(RemoteOp),
    /// v0.6 の操作 (操作、終わった後の続き。04 §10.7)
    Run(Box<crate::jobs::GitCmd>, crate::gitops::GitAfter),
}

/// 遠くと通信する操作 (v0.5。04 §10.6)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RemoteOp {
    /// fetch
    Fetch,
    /// push
    Push,
    /// pull (v0.6)
    Pull,
}

/// git が使えるか (v0.5。05 §2.8)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum GitAvail {
    /// まだ分からない (探していない、探している)
    #[default]
    Unknown,
    /// 使える
    Ready,
    /// git が使えない
    Missing(GitMissing),
    /// 信頼していないので動かさない
    Restricted,
}

/// Git の操作の続き。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitOp {
    /// ステージか取り消し (ファイルかハンク)
    Stage,
    /// コミット (メッセージの文書)
    Commit(DocId),
}

/// 変更の一覧の行の行き先 (パス、ステージした変更か)。見出しと空の行は `None`。
#[derive(Debug, Clone, Default)]
pub(crate) struct ChangesList {
    rows: Vec<Option<(PathBuf, bool)>>,
    /// 見出しの行 (行、ステージした変更の見出しか)。競合の見出しは入れない (v0.6)
    heads: Vec<(usize, bool)>,
}

/// 最後に求めた状態と、そこから作ったツリーの印の写し。状態は丸ごと置き換えるだけなので、
/// 置き換えれば写しも消える (ADR-0090)。
#[derive(Debug, Default)]
pub(crate) struct InfoSlot {
    info: Option<GitInfo>,
    marks: std::sync::OnceLock<Arc<TreeMarks>>,
}

impl From<Option<GitInfo>> for InfoSlot {
    fn from(info: Option<GitInfo>) -> Self {
        Self {
            info,
            ..Self::default()
        }
    }
}

impl InfoSlot {
    /// 状態の読み直しを待たずに、進行中の操作だけを合わせる (ツリーの印は変わらない)。
    pub(crate) fn note_operation(&mut self, op: crate::jobs::GitOperation) {
        if let Some(i) = self.info.as_mut() {
            i.operation.get_or_insert(op);
        }
    }
}

impl std::ops::Deref for InfoSlot {
    type Target = Option<GitInfo>;

    fn deref(&self) -> &Option<GitInfo> {
        &self.info
    }
}

/// Core が持つ Git の状態。
#[derive(Debug, Default)]
pub(crate) struct GitState {
    /// 開いたフォルダのリポジトリ
    pub repo: Option<GitRepo>,
    /// フォルダを開いていないとき、リポジトリを探したフォルダ (v0.6.9。04 §10.1)
    pub(crate) root: Option<PathBuf>,
    /// リポジトリが見つかって状態を求めたら動かすコマンド (使った文書。v0.6.9)
    pub(crate) waiting: Option<(String, DocId)>,
    /// 最後に求めた状態
    pub info: InfoSlot,
    /// 状態を求めているジョブ
    status_job: Option<JobId>,
    /// 求めている間に、もう一度求める理由ができた
    status_again: bool,
    /// 変更の一覧のタブの文書
    changes_doc: Option<DocId>,
    /// git が使えるか (v0.5)
    pub avail: GitAvail,
    /// 動いている fetch か push (v0.5)
    pub(crate) remote: Option<(JobId, RemoteOp)>,
    /// fetch と push の途中経過 (git の出力の最後の行)
    pub progress: Option<String>,
    /// 未保存の文書を保存し終えたら動かす操作 (v0.6。ADR-0075)
    pub(crate) pending: Option<Box<crate::jobs::GitCmd>>,
    /// ブランチや stash を選ぶパレットの目的 (v0.6)
    pub(crate) pick: Option<crate::gitops::GitPickPurpose>,
    /// 直前のコミットを直すメッセージの文書 (v0.6。`git.amend`)
    pub(crate) amend_doc: Option<DocId>,
    /// 対話の rebase で件名を直すコミット (元の短いハッシュと新しい件名。v0.6.4)
    pub(crate) reword: Vec<(String, String)>,
    /// メッセージを直して続けた (終わったら知らせる。v0.6.3)
    pub(crate) reword_done: bool,
    /// 対話の rebase の予定の文書 (始めたら閉じる。v0.6.3)
    pub(crate) todo_doc: Option<DocId>,
    /// 送り先に問い合わせた LFS のロック (v0.6.7。`git.lfs_locks`)
    pub(crate) lfs_locks: Vec<crate::jobs::GitLfsLock>,
}

/// 文書ごとの変更行。
#[derive(Debug, Clone, Default)]
pub(crate) struct DocGit {
    /// index の内容 (`None` は未追跡)
    pub base: Option<Text>,
    /// 印 (本文のバイトの範囲。削除は空の範囲で、その位置の行に出す。前から順)
    pub marks: Vec<(Range<usize>, DiffKind)>,
}

/// 改行を除いた1行 (改行の違いで変更に見せない。04 §10.2)。
#[derive(Clone, Copy)]
struct Line<'a>(LineToken<'a>);

impl PartialEq for Line<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.content_eq(&other.0)
    }
}
impl Eq for Line<'_> {}
impl std::hash::Hash for Line<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.hash_content(state);
    }
}

struct Lines<'a>(&'a Text);

impl<'a> TokenSource for Lines<'a> {
    type Token = Line<'a>;
    type Tokenizer = Box<dyn Iterator<Item = Line<'a>> + 'a>;

    fn tokenize(&self) -> Self::Tokenizer {
        Box::new(self.0.line_tokens().map(Line))
    }

    fn estimate_tokens(&self) -> u32 {
        u32::try_from(self.0.len_lines()).unwrap_or(u32::MAX)
    }
}

/// index の内容と本文を行単位で比べ、変更行の印を求める。`base` が `None` なら全体が追加。
pub fn line_marks(base: Option<&Text>, text: &Text) -> Vec<LineMark> {
    let n = text.line_tokens().count();
    let Some(base) = base else {
        return if n == 0 {
            Vec::new()
        } else {
            vec![LineMark {
                lines: 0..n,
                kind: DiffKind::Added,
            }]
        };
    };
    let input = InternedInput::new(Lines(base), Lines(text));
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    diff.hunks()
        .map(|h| {
            let after = h.after.start as usize..h.after.end as usize;
            let kind = if h.before.is_empty() {
                DiffKind::Added
            } else if after.is_empty() {
                DiffKind::Removed
            } else {
                DiffKind::Modified
            };
            LineMark { lines: after, kind }
        })
        .collect()
}

/// 行の印を本文のバイトの範囲にする。
fn to_bytes(text: &Text, marks: &[LineMark]) -> Vec<(Range<usize>, DiffKind)> {
    marks
        .iter()
        .map(|m| {
            let start = text.line_start(m.lines.start.min(text.len_lines()));
            let end = if m.lines.is_empty() {
                start
            } else {
                text.line_start(m.lines.end.min(text.len_lines()))
                    .max(text.line_end(m.lines.end - 1))
            };
            (start..end, m.kind)
        })
        .collect()
}

/// その行の印。`line_start` は行の始まりのバイト。
pub(crate) fn mark_at(git: &DocGit, line_start: usize, line_end: usize) -> Option<DiffKind> {
    let i = git.marks.partition_point(|(r, _)| r.end < line_start);
    let mut removed = false;
    for (r, k) in &git.marks[i..] {
        if r.start > line_end {
            break;
        }
        if r.is_empty() {
            removed |= r.start == line_start;
        } else if r.start <= line_start && line_start < r.end {
            return Some(*k);
        }
    }
    removed.then_some(DiffKind::Removed)
}

impl Core {
    /// 開いたフォルダのリポジトリを探す (04 §10.1)。
    /// まず git を動かさずに `.git` があるかを見る (Git のリポジトリのときだけ信頼を尋ねる。v0.5)。
    pub(crate) fn git_discover(&mut self, dir: PathBuf) {
        if self.jobs.values().any(
            |p| matches!(p, JobPurpose::Git(GitJob::Probe(d) | GitJob::Discover(d)) if *d == dir),
        ) {
            return;
        }
        let doc = self.main_id();
        self.start_job(
            doc,
            JobKind::GitProbe(dir.clone()),
            JobPurpose::Git(GitJob::Probe(dir)),
        );
    }

    /// git でリポジトリを探す。信頼していないフォルダでは git を動かさない
    /// (v0.5。ADR-0069、NFR-302)。
    pub(crate) fn git_discover_trusted(&mut self, dir: PathBuf) {
        if !self.require_trust(&dir, TrustWait::Git(dir.clone())) {
            self.git_restrict();
            return;
        }
        if self
            .jobs
            .values()
            .any(|p| matches!(p, JobPurpose::Git(GitJob::Discover(d)) if *d == dir))
        {
            return;
        }
        let doc = self.main_id();
        self.start_job(
            doc,
            JobKind::GitDiscover(dir.clone()),
            JobPurpose::Git(GitJob::Discover(dir)),
        );
    }

    /// 信頼していないので、Git の状態を捨てる (v0.5)。
    pub(crate) fn git_restrict(&mut self) {
        self.git.repo = None;
        self.git.info = None.into();
        self.git.avail = GitAvail::Restricted;
        for d in self.docs.values_mut() {
            d.git = None;
        }
        self.redraw = true;
    }

    /// 状態を求め直す。求めている途中なら、終わってからもう一度求める。
    pub(crate) fn git_refresh_status(&mut self) {
        let Some(repo) = &self.git.repo else {
            return;
        };
        if self.git.status_job.is_some() {
            self.git.status_again = true;
            return;
        }
        let workdir = repo.workdir.clone();
        let doc = self.main_id();
        let id = self.start_job(
            doc,
            JobKind::GitStatus(workdir),
            JobPurpose::Git(GitJob::Status),
        );
        self.git.status_job = Some(id);
    }

    /// 文書の比べる相手 (index の内容) を読み直す (開いた、保存した、index が変わった)。
    pub(crate) fn git_refresh_doc(&mut self, doc: DocId) {
        let Some(repo) = &self.git.repo else {
            return;
        };
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        let Some(path) = d.path.clone() else {
            return;
        };
        if d.is_loading()
            || d.is_diff()
            || d.text.len_bytes() > MARKS_MAX
            || !within(&path, &repo.workdir)
        {
            if let Some(d) = self.docs.get_mut(&doc)
                && d.git.take().is_some()
            {
                self.redraw = true;
            }
            return;
        }
        let workdir = repo.workdir.clone();
        let encoding = d.encoding;
        // 前に読んでいるものは捨てる
        let old: Vec<JobId> = self
            .jobs
            .iter()
            .filter(|(_, p)| matches!(p, JobPurpose::Git(GitJob::Base(x)) if *x == doc))
            .map(|(id, _)| *id)
            .collect();
        for id in old {
            self.cancel_job(id);
        }
        self.start_job(
            doc,
            JobKind::GitBase {
                workdir,
                path,
                encoding,
            },
            JobPurpose::Git(GitJob::Base(doc)),
        );
    }

    /// すべての文書の比べる相手を読み直す。
    fn git_refresh_all_docs(&mut self) {
        let ids: Vec<DocId> = self.docs.keys().copied().collect();
        for id in ids {
            self.git_refresh_doc(id);
        }
    }

    /// 本文が変わった: 印を変更セットで写し、止まってから比べ直す (04 §10.2)。
    pub(crate) fn git_after_change(&mut self, doc: DocId, cs: &ChangeSet, env: &Env<'_>) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let too_big = d.text.len_bytes() > MARKS_MAX;
        let Some(g) = d.git.as_mut() else {
            return;
        };
        if too_big {
            d.git = None;
            return;
        }
        // 印は前から並び、重ならないので、1つの窓口で写す (04 §1.3、ADR-0072)
        let mut m = cs.mapper();
        for (r, _) in &mut g.marks {
            let start = m.map(r.start, Assoc::Before);
            let end = m.map(r.end, Assoc::Before).max(start);
            *r = start..end;
        }
        self.set_timer(TimerPurpose::GitMarks(doc), env.now + MARKS_DELAY);
    }

    /// 変更行を求めるジョブを出す。
    pub(crate) fn git_marks_job(&mut self, doc: DocId) {
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        let Some(g) = &d.git else {
            return;
        };
        let kind = JobKind::GitMarks {
            base: g.base.clone(),
            text: d.text.clone(),
        };
        self.start_job(doc, kind, JobPurpose::Git(GitJob::Marks(doc)));
    }

    /// Git のジョブの結果。
    pub(crate) fn git_job_done(
        &mut self,
        id: JobId,
        job: GitJob,
        version: u64,
        outcome: JobOutcome,
        env: &Env<'_>,
    ) {
        match (job, outcome) {
            (GitJob::Run(cmd, after), JobOutcome::GitRan(r)) => {
                self.git_ran(id, *cmd, after, r, env);
            }
            (GitJob::Probe(dir), JobOutcome::GitProbe(found)) => {
                if self.git_root() != Some(dir.as_path()) {
                    return;
                }
                if found {
                    self.git_discover_trusted(dir);
                } else {
                    self.git.repo = None;
                    self.git.info = None.into();
                    self.git.avail = GitAvail::Unknown;
                    for d in self.docs.values_mut() {
                        d.git = None;
                    }
                    self.git_seek_failed();
                    self.redraw = true;
                }
            }
            (GitJob::Discover(dir), JobOutcome::GitRepo(repo)) => {
                // 探している間に別のフォルダを開いた
                if self.git_root() != Some(dir.as_path()) {
                    return;
                }
                let repo = match repo {
                    Ok(r) => {
                        self.git.avail = GitAvail::Ready;
                        r
                    }
                    Err(m) => {
                        self.git.avail = GitAvail::Missing(m);
                        None
                    }
                };
                if repo.is_none() {
                    self.git_seek_failed();
                }
                if self.git.repo == repo {
                    if self.git.waiting.is_some() {
                        self.git_refresh_status();
                    }
                    return;
                }
                self.git.repo = repo;
                self.git.info = None.into();
                self.redraw = true;
                if self.git.repo.is_some() {
                    self.git_refresh_status();
                    self.git_refresh_all_docs();
                } else {
                    for d in self.docs.values_mut() {
                        d.git = None;
                    }
                }
            }
            (GitJob::Status, JobOutcome::GitStatus(r)) => {
                if self.git.status_job == Some(id) {
                    self.git.status_job = None;
                }
                // 求められない (ロック中など) ときは前の状態を残し、次の通知で求め直す
                if let Ok(info) = r
                    && self.git.info.as_ref() != Some(&info)
                {
                    self.git.info = Some(info).into();
                    self.git_status_changed();
                }
                if std::mem::take(&mut self.git.status_again) {
                    self.git_refresh_status();
                } else if let Some((cmd, doc)) = self.git.waiting.take()
                    && self.main_id() == doc
                {
                    self.git_in_repo(&cmd, env);
                }
            }
            (GitJob::Base(doc), JobOutcome::GitBase(r)) => {
                let Some(d) = self.docs.get_mut(&doc) else {
                    return;
                };
                match r {
                    Ok(base) => {
                        let marks = d.git.take().map(|g| g.marks).unwrap_or_default();
                        d.git = Some(Box::new(DocGit { base, marks }));
                        self.git_marks_job(doc);
                    }
                    Err(_) => {
                        d.git = None;
                        self.redraw = true;
                    }
                }
            }
            (GitJob::Op(op), JobOutcome::GitDone(r)) => self.git_op_done(op, r),
            (GitJob::Remote(op), JobOutcome::GitDone(r)) => self.git_remote_done(id, op, r),
            (GitJob::Marks(doc), JobOutcome::GitMarks(marks)) => {
                let Some(d) = self.docs.get_mut(&doc) else {
                    return;
                };
                // 比べている間に編集されたら捨てる (次のタイマーで比べ直す)
                if d.version != version {
                    return;
                }
                let bytes = to_bytes(&d.text, &marks);
                if let Some(g) = d.git.as_mut() {
                    g.marks = bytes;
                    self.redraw = true;
                }
            }
            _ => {}
        }
    }

    /// 状態が変わった: 一覧のタブがあれば作り直す。
    fn git_status_changed(&mut self) {
        self.redraw = true;
        // 競合のファイルが変わったかもしれない (v0.6。ADR-0076)
        self.conflict_refresh_all();
        if let Some(doc) = self.git.changes_doc {
            self.git_fill_changes(doc);
        }
    }

    /// 監視の通知が `.git` の中の、状態に関わるファイルか (04 §10.1)。
    pub(crate) fn git_watch_hit(&self, path: &Path) -> bool {
        let Some(repo) = &self.git.repo else {
            return false;
        };
        // ブランチは、足した作業ツリーでも元の `.git` にある (v0.6.7)
        if relative(path, &repo.common_dir.join("refs").join("heads")).is_some() {
            return true;
        }
        let Some(rel) = relative(path, &repo.git_dir) else {
            return false;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        // マージなどの途中の印も見る (v0.6。ADR-0075)
        rel == "index"
            || rel == "HEAD"
            || matches!(
                rel.as_str(),
                "MERGE_HEAD" | "CHERRY_PICK_HEAD" | "REVERT_HEAD" | "REBASE_HEAD" | "BISECT_LOG"
            )
    }

    /// `.git` の中が変わった: 状態と比べる相手と、Git の差分のビューを読み直す。
    pub(crate) fn git_changed(&mut self) {
        self.git_refresh_status();
        self.git_refresh_all_docs();
        let vids: Vec<ViewId> = self
            .views
            .values()
            .filter(|v| {
                v.source.is_some()
                    && self.docs.get(&v.doc).is_some_and(|d| {
                        matches!(
                            d.diff().map(|e| &e.extra.other),
                            Some(DiffSource::Git { .. })
                        )
                    })
            })
            .map(|v| v.id)
            .collect();
        for vid in vids {
            self.diff_reread(vid);
        }
    }

    /// 監視する `.git` の中のフォルダ。
    pub(crate) fn git_watched_dirs(&self) -> Vec<PathBuf> {
        match &self.git.repo {
            Some(r) => vec![r.git_dir.clone(), r.common_dir.join("refs").join("heads")],
            None => Vec::new(),
        }
    }

    /// ツリーの行の Git の印の表。リポジトリでなければ `None`。
    pub(crate) fn git_tree_marks(&self) -> Option<Arc<TreeMarks>> {
        let repo = self.git.repo.as_ref()?;
        let info = self.git.info.as_ref()?;
        let marks = &self.git.info.marks;
        Some(
            marks
                .get_or_init(|| Arc::new(TreeMarks::new(&repo.workdir, info)))
                .clone(),
        )
    }
}

impl TreeMarks {
    fn new(workdir: &Path, info: &GitInfo) -> Self {
        use evo_ui::GitMark;
        let mut files = std::collections::HashMap::new();
        let mut dirs = std::collections::HashSet::new();
        let mut subs = std::collections::HashMap::new();
        for p in &info.submodules {
            let changed = info
                .staged
                .iter()
                .chain(info.unstaged.iter())
                .any(|c| c.path == *p);
            subs.insert(
                p.clone(),
                if changed {
                    GitMark::SubmoduleModified
                } else {
                    GitMark::Submodule
                },
            );
        }
        let rank = |m: GitMark| match m {
            GitMark::Conflicted => 3,
            GitMark::Modified => 2,
            GitMark::Added => 1,
            _ => 0,
        };
        let changes = info.staged.iter().map(|c| (c, true));
        for (c, staged) in changes.chain(info.unstaged.iter().map(|c| (c, false))) {
            let mark = match (c.kind, staged) {
                (GitChangeKind::Deleted, _) => None,
                (GitChangeKind::Conflicted, _) => Some(GitMark::Conflicted),
                (GitChangeKind::Untracked, _) => Some(GitMark::Untracked),
                (GitChangeKind::Added, true) => Some(GitMark::Added),
                _ => Some(GitMark::Modified),
            };
            if let Some(m) = mark {
                let e = files.entry(c.path.clone()).or_insert(m);
                if rank(m) > rank(*e) {
                    *e = m;
                }
            }
            // 消したファイルも、フォルダには変更として示す
            for a in c.path.ancestors().skip(1) {
                if !within(a, workdir) || !dirs.insert(a.to_path_buf()) {
                    break;
                }
            }
        }
        Self { files, dirs, subs }
    }
}

impl Core {
    /// 状態表示の Git の項目 (v0.5。05 §2.8)。
    pub(crate) fn git_status_items(&self) -> Vec<evo_ui::StatusItem> {
        use evo_ui::StatusItem;
        let mut v = Vec::new();
        match &self.git.avail {
            GitAvail::Missing(_) => v.push(StatusItem::GitUnavailable),
            // 「制限モード」を出しているときは重ねて出さない
            GitAvail::Restricted
                if self.tree.is_some() && self.workspace_trusted() != Some(false) =>
            {
                v.push(StatusItem::GitRestricted)
            }
            _ => {}
        }
        if let Some(b) = self.git_branch() {
            // 進行中の操作 (v0.6。ADR-0075): `main|MERGING` など
            let op = match self.git.info.as_ref().and_then(|i| i.operation) {
                Some(crate::jobs::GitOperation::Merge) => "|MERGING".to_string(),
                Some(crate::jobs::GitOperation::Rebase(n, m)) if m > 0 => {
                    format!("|REBASING {n}/{m}")
                }
                Some(crate::jobs::GitOperation::Rebase(..)) => "|REBASING".to_string(),
                Some(crate::jobs::GitOperation::CherryPick) => "|CHERRY-PICKING".to_string(),
                Some(crate::jobs::GitOperation::Revert) => "|REVERTING".to_string(),
                Some(crate::jobs::GitOperation::Am(n, m)) => format!("|AM {n}/{m}"),
                Some(crate::jobs::GitOperation::Bisect) => "|BISECTING".to_string(),
                None => String::new(),
            };
            // サブモジュールの中なら、その名前を前に付ける (v0.6.2。05 §2.8.1)
            let sub = self
                .git
                .repo
                .as_ref()
                .and_then(|r| crate::gitrepo::submodule_name(&r.workdir, &r.git_dir))
                .map(|n| format!("{}:", sanitize(&n)))
                .unwrap_or_default();
            v.push(StatusItem::Branch(format!("{sub}{}{op}", sanitize(&b))));
            if let Some((a, b)) = self.git.info.as_ref().and_then(|i| i.ahead_behind)
                && (a > 0 || b > 0)
            {
                v.push(StatusItem::GitAheadBehind {
                    ahead: a,
                    behind: b,
                });
            }
        }
        // 競合の塊がある文書では、塊を選ぶキーを案内する (ADR-0077)
        let in_block = self.context() == Context::Editor
            && self.cur_doc().conflicts.as_ref().is_some_and(|b| {
                let line = self
                    .cur_doc()
                    .text
                    .line_of(self.cur_view().selection.primary().head);
                crate::conflict::block_at(b, line).is_some()
            });
        if in_block {
            let key = |cmd: &str| {
                self.keymap
                    .keys_for(Context::Conflict, cmd)
                    .first()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "-".into())
            };
            v.push(StatusItem::Job(
                Message::new("hint-conflict")
                    .arg("ours", key("conflict.take_ours"))
                    .arg("theirs", key("conflict.take_theirs"))
                    .arg("both", key("conflict.take_both"))
                    .arg("base", key("conflict.take_base"))
                    .arg("next", key("conflict.next")),
            ));
        }
        // 作業ツリーを書き換える操作が走っている間は、そのことを出す (ADR-0077)
        if self.git.remote.is_none()
            && self.jobs.values().any(|p| {
                matches!(p, JobPurpose::Git(GitJob::Run(c, _)) if crate::gitops::rewrites_worktree(c))
            })
        {
            v.push(StatusItem::Job(Message::new("status-git-running")));
        }
        if let Some((_, op)) = self.git.remote {
            let id = match op {
                RemoteOp::Fetch => "status-git-fetching",
                RemoteOp::Push => "status-git-pushing",
                RemoteOp::Pull => "status-git-pulling",
            };
            let line = self.git.progress.clone().unwrap_or_default();
            v.push(StatusItem::Job(
                Message::new(id).arg("progress", sanitize(&line)),
            ));
        }
        v
    }

    /// 状態表示のブランチ名。
    pub(crate) fn git_branch(&self) -> Option<String> {
        use crate::jobs::GitHead;
        let info = self.git.info.as_ref()?;
        Some(match &info.head {
            GitHead::Branch(b) | GitHead::Unborn(b) => b.clone(),
            GitHead::Detached(h) => h.clone(),
        })
    }
}

/// 変更の種類の1文字 (git status の短い形と同じ)。
pub(crate) fn kind_letter(k: GitChangeKind) -> char {
    match k {
        GitChangeKind::Added => 'A',
        GitChangeKind::Modified => 'M',
        GitChangeKind::Deleted => 'D',
        GitChangeKind::Untracked => '?',
        GitChangeKind::Conflicted => 'U',
    }
}

/// git が使えないときの知らせ。
fn missing_notice(m: &GitMissing) -> Notice {
    Notice::warning(match m {
        GitMissing::TooOld(v) => Message::new("notice-git-too-old").arg("version", sanitize(v)),
        _ => Message::new("notice-git-missing"),
    })
}

/// ツリーの行の Git の印を引く表 (05 §2.8)。
#[derive(Debug)]
pub(crate) struct TreeMarks {
    files: std::collections::HashMap<PathBuf, evo_ui::GitMark>,
    dirs: std::collections::HashSet<PathBuf>,
    /// サブモジュールのフォルダ (v0.6.2)
    subs: std::collections::HashMap<PathBuf, evo_ui::GitMark>,
}

impl TreeMarks {
    /// その行の印。
    pub(crate) fn get(&self, path: &Path, is_dir: bool) -> Option<evo_ui::GitMark> {
        if let Some(m) = self.subs.get(path) {
            return Some(*m);
        }
        if is_dir {
            self.dirs
                .contains(path)
                .then_some(evo_ui::GitMark::Contains)
        } else {
            self.files.get(path).copied()
        }
    }
}

impl Core {
    /// Git のコマンド (`git.*`。05 §2.8)。
    pub(crate) fn git_command(&mut self, id: &str, _args: &evo_ui::Value, env: &Env<'_>) {
        // リポジトリがなくても使える (v0.6.2。git がなければ下で知らせる)
        if !matches!(self.git.avail, GitAvail::Missing(_)) {
            if self.git_norepo_command(id) {
                return;
            }
            if id == "git.more" {
                self.git_v6_command(id, env);
                return;
            }
        }
        if id != "git.cancel" && self.git_seek(id) {
            return;
        }
        self.git_in_repo(id, env);
    }

    /// リポジトリを探すフォルダ: 開いたフォルダか、フォルダを開いていないときに探したフォルダ。
    fn git_root(&self) -> Option<&Path> {
        self.tree_root().or(self.git.root.as_deref())
    }

    /// フォルダを開いていないとき、今のファイルのために探し直すフォルダ (v0.6.9。04 §10.1)。
    /// 今のリポジトリの中なら探さない。
    pub(crate) fn git_seek_dir(&self) -> Option<PathBuf> {
        if self.tree_root().is_some() || matches!(self.git.avail, GitAvail::Missing(_)) {
            return None;
        }
        let d = self.main();
        let dir = d.path.as_ref().filter(|_| d.is_normal())?.parent()?;
        let known = self.git.repo.as_ref().is_some_and(|r| {
            within(dir, &r.workdir) || self.git.root.as_deref().is_some_and(|x| same(x, dir))
        });
        (!known).then(|| dir.to_path_buf())
    }

    /// フォルダを開いていないとき、今のファイルのフォルダからリポジトリを探し始める。
    /// 見つかったらコマンドを動かす。探さなくてよければ偽。
    fn git_seek(&mut self, id: &str) -> bool {
        let Some(dir) = self.git_seek_dir() else {
            return false;
        };
        self.git.root = Some(dir.clone());
        self.git.waiting = Some((id.to_owned(), self.main_id()));
        // 断った後でも、コマンドを選んだら尋ね直す
        self.trust_run_forget_decline(&dir);
        self.git_discover(dir);
        true
    }

    /// 探したがリポジトリがなかった。コマンドが待っていれば知らせる。
    fn git_seek_failed(&mut self) {
        if self.git.waiting.take().is_none() {
            return;
        }
        if let GitAvail::Missing(m) = &self.git.avail {
            let m = missing_notice(m);
            self.notify(m);
        } else {
            self.info("notice-git-no-repo");
        }
    }

    /// リポジトリの中で働くコマンド。
    fn git_in_repo(&mut self, id: &str, env: &Env<'_>) {
        if self.git.repo.is_none() {
            match &self.git.avail {
                GitAvail::Missing(m) => {
                    let m = missing_notice(m);
                    self.notify(m);
                }
                GitAvail::Restricted => {
                    // もう一度尋ねる (断った後でも、コマンドを選んだら尋ね直す)
                    if let Some(root) = self.git_root().map(Path::to_path_buf) {
                        self.trust_run_forget_decline(&root);
                        self.git_discover_trusted(root);
                    } else {
                        self.info("notice-git-no-repo");
                    }
                }
                _ => self.info("notice-git-no-repo"),
            }
            return;
        }
        match id {
            "git.changes" => self.cmd_git_changes(),
            "git.stage" => self.cmd_git_stage(true),
            "git.unstage" => self.cmd_git_stage(false),
            "git.open_change" => self.git_open_change(env),
            "git.stage_hunk" => self.git_hunk(true),
            "git.unstage_hunk" => self.git_hunk(false),
            "git.commit" => self.cmd_git_commit(),
            "git.commit_confirm" => self.git_commit_confirm(true),
            "git.commit_no_verify" => self.git_commit_confirm(false),
            "git.fetch" => self.git_fetch(),
            "git.push" => self.git_push(false),
            "git.cancel" => self.git_cancel(),
            _ => {
                self.git_v6_command(id, env);
            }
        }
    }

    /// 前に出ている文書の Git の文脈 (変更の一覧、コミットのメッセージ)。
    pub(crate) fn git_context(&self) -> Option<Context> {
        if self.cur_view().source.is_some() {
            return None;
        }
        match self.cur_doc().role {
            DocRole::GitChanges(_) => Some(Context::Changes),
            DocRole::CommitMessage => Some(Context::Commit),
            DocRole::RebaseTodo(_) => Some(Context::RebaseTodo),
            _ => None,
        }
    }

    /// 一時の文書をタブで開く (前の同じ役目のタブがあれば前に出す)。
    pub(crate) fn git_tab(&mut self, existing: Option<DocId>) -> DocId {
        // ツリーから開いても、編集の領域にフォーカスを移す
        if let Some(t) = self.tree.as_mut() {
            t.focused = false;
        }
        if let Some(doc) = existing.filter(|d| self.docs.contains_key(d))
            && let Some(vid) = self.views.values().find(|v| v.doc == doc).map(|v| v.id)
        {
            self.show_view(vid);
            return doc;
        }
        let d = self.new_document();
        let vid = ViewId(self.alloc());
        let mut view = self.new_view(vid, d);
        view.wrap = false;
        self.views.insert(vid, view);
        self.open_tab(vid);
        d
    }

    /// 変更の一覧のタブを開く (v0.6 の操作から)。
    pub(crate) fn git_command_changes(&mut self) {
        self.cmd_git_changes();
    }

    /// `git.changes`。変更の一覧のタブを開き、状態を求め直す。
    fn cmd_git_changes(&mut self) {
        let existing = self.git.changes_doc.filter(|d| {
            self.docs
                .get(d)
                .is_some_and(|d| matches!(d.role, DocRole::GitChanges(_)))
        });
        let doc = self.git_tab(existing);
        self.git.changes_doc = Some(doc);
        self.git_fill_changes(doc);
        self.git_refresh_status();
    }

    /// 変更の一覧の本文を作る。
    fn git_fill_changes(&mut self, doc: DocId) {
        if !self.docs.contains_key(&doc) {
            self.git.changes_doc = None;
            return;
        }
        let root = self
            .git
            .repo
            .as_ref()
            .map(|r| r.workdir.clone())
            .unwrap_or_default();
        let label = |c: &Core, id: &str, fallback: &str| {
            c.labels
                .get(id)
                .cloned()
                .unwrap_or_else(|| fallback.to_string())
        };
        let mut out = format!("{}\n", self.git_list_hint(Context::Changes));
        let mut rows = vec![None];
        let mut heads = Vec::new();
        if let Some(info) = self.git.info.clone() {
            // 競合は別の見出しにまとめる (v0.6。ADR-0076)
            let (conflicts, unstaged): (Vec<_>, Vec<_>) = info
                .unstaged
                .iter()
                .cloned()
                .partition(|c| c.kind == GitChangeKind::Conflicted);
            let mut parts = Vec::new();
            if !conflicts.is_empty() {
                parts.push((None, conflicts, "git-changes-conflicts", "Merge Conflicts"));
            }
            parts.push((
                Some(true),
                info.staged.clone(),
                "git-changes-staged",
                "Staged Changes",
            ));
            parts.push((Some(false), unstaged, "git-changes-unstaged", "Changes"));
            for (head, list, id, fallback) in parts {
                let staged = head == Some(true);
                if let Some(h) = head {
                    heads.push((rows.len(), h));
                }
                out.push_str(&format!("{} ({})\n", label(self, id, fallback), list.len()));
                rows.push(None);
                let list = &list;
                for c in list {
                    let rel = relative(&c.path, &root).unwrap_or_else(|| c.path.clone());
                    // サブモジュールは種類を `S` にする (v0.6.2。04 §10.7.5)
                    let letter = if info.submodules.contains(&c.path) {
                        'S'
                    } else {
                        kind_letter(c.kind)
                    };
                    out.push_str(&format!(
                        "  {}  {}\n",
                        letter,
                        sanitize(&rel.to_string_lossy())
                    ));
                    rows.push(Some((c.path.clone(), staged)));
                }
                out.push('\n');
                rows.push(None);
            }
        }
        let title = Message::new("git-changes-title").arg(
            "branch",
            self.git_branch().map(|b| sanitize(&b)).unwrap_or_default(),
        );
        let old_lines = self.list_lines(doc);
        if let Some(d) = self.docs.get_mut(&doc) {
            d.set_text(evo_text::Text::from_str(&out));
            d.version += 1;
            d.read_only = Some(ReadOnly::GitChanges);
            d.title = Some(title);
            d.role = DocRole::GitChanges(Box::new(ChangesList { rows, heads }));
        }
        self.keep_list_lines(doc, &old_lines);
        self.redraw = true;
    }

    /// 一覧のタブの、ビューごとのカーソルの行 (本文を入れ替える前に覚える)。
    pub(crate) fn list_lines(&self, doc: DocId) -> Vec<(ViewId, usize)> {
        let Some(d) = self.docs.get(&doc) else {
            return Vec::new();
        };
        self.views
            .values()
            .filter(|v| v.doc == doc)
            .map(|v| {
                (
                    v.id,
                    d.text
                        .line_of(v.selection.primary().head.min(d.text.len_bytes())),
                )
            })
            .collect()
    }

    /// 一覧のタブの本文を入れ替えた後、カーソルを同じ行の頭に置く
    /// (バイトの位置のままだと、文字の途中になりうる)。
    pub(crate) fn keep_list_lines(&mut self, doc: DocId, lines: &[(ViewId, usize)]) {
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        let last = d.text.len_lines().saturating_sub(1);
        let starts: Vec<(ViewId, usize)> = lines
            .iter()
            .map(|(v, l)| (*v, d.text.line_start((*l).min(last))))
            .collect();
        for (vid, p) in starts {
            if let Some(v) = self.views.get_mut(&vid)
                && v.selection.primary().head != p
            {
                v.selection = Selection::point(p);
            }
        }
    }

    /// 変更の一覧の、カーソルのある行の行き先。
    pub(crate) fn git_row(&self) -> Option<(PathBuf, bool)> {
        let doc = self.cur_doc();
        let DocRole::GitChanges(list) = &doc.role else {
            return None;
        };
        let line = doc.text.line_of(self.cur_view().selection.primary().head);
        list.rows.get(line).cloned().flatten()
    }

    /// 変更の一覧の、カーソルのある見出しの行 (ステージした変更の見出しか。v0.6)。
    fn git_heading(&self) -> Option<bool> {
        let doc = self.cur_doc();
        let DocRole::GitChanges(list) = &doc.role else {
            return None;
        };
        let line = doc.text.line_of(self.cur_view().selection.primary().head);
        list.heads.iter().find(|(l, _)| *l == line).map(|(_, s)| *s)
    }

    /// `git.stage` (`stage` が真) と `git.unstage`。変更の一覧では今の行のファイル (Space は、
    /// ステージした変更の行なら取り消す)、ほかでは前の文書のファイル。
    fn cmd_git_stage(&mut self, stage: bool) {
        let in_list = matches!(self.cur_doc().role, DocRole::GitChanges(_));
        let (path, stage) = if in_list {
            let Some((path, staged)) = self.git_row() else {
                // 見出しでは、その見出しの全部をステージするか外す (v0.6。ADR-0074 の追記)
                if stage && let Some(staged) = self.git_heading() {
                    let cmd = if staged {
                        crate::jobs::GitCmd::UnstageAll
                    } else {
                        crate::jobs::GitCmd::StageAll
                    };
                    self.git_run(cmd, crate::gitops::GitAfter::None);
                    return;
                }
                // 空の行では、何に効くかを知らせる
                self.info("notice-git-pick-file");
                return;
            };
            // 競合の行では解決済みにする (v0.6。ADR-0076)
            if stage && !staged && self.git_resolve_row(&path) {
                return;
            }
            (path, stage && !staged)
        } else {
            let Some(path) = self.main().path.clone() else {
                self.info("notice-no-file");
                return;
            };
            (path, stage)
        };
        let Some(repo) = self.git.repo.clone() else {
            return;
        };
        if !within(&path, &repo.workdir) {
            self.info("notice-git-outside");
            return;
        }
        if stage
            && self
                .docs
                .values()
                .any(|d| d.path.as_deref().is_some_and(|p| same(p, &path)) && d.is_modified())
        {
            // 保存した内容をステージする (04 §10.3)
            self.notice_info(Message::new("notice-git-staged-saved"));
        }
        let kind = if stage {
            JobKind::GitStage {
                workdir: repo.workdir,
                path,
            }
        } else {
            JobKind::GitUnstage {
                workdir: repo.workdir,
                path,
            }
        };
        let doc = self.main_id();
        self.start_job(doc, kind, JobPurpose::Git(GitJob::Op(GitOp::Stage)));
    }

    /// `git.open_change`。今の行の変更の差分を開く。
    fn git_open_change(&mut self, env: &Env<'_>) {
        // コミットの中身のタブ (v0.6)
        if self.git_commit_file_open() {
            return;
        }
        let Some((path, staged)) = self.git_row() else {
            self.info("notice-git-pick-file");
            return;
        };
        if self.git_is_submodule(&path) {
            self.git_open_submodule(path);
            return;
        }
        let Some(repo) = self.git.repo.clone() else {
            return;
        };
        let conflicted = self.git.info.as_ref().is_some_and(|i| {
            i.unstaged
                .iter()
                .any(|c| c.path == path && c.kind == GitChangeKind::Conflicted)
        });
        if conflicted && !staged {
            // 競合のファイルはそのまま開く (印で解く。ADR-0076)
            self.request_open(path, None, false, env);
            return;
        }
        if staged {
            // HEAD と index: index の内容を持つ一時の文書を右にする
            let encoding = self
                .docs
                .values()
                .find(|d| d.path.as_deref().is_some_and(|p| same(p, &path)))
                .map_or(crate::encoding::TextEncoding::Utf8, |d| d.encoding);
            let doc = self.new_document();
            if let Some(d) = self.docs.get_mut(&doc) {
                d.read_only = Some(ReadOnly::GitIndex);
                d.role = DocRole::GitIndex;
            }
            let other = DiffSource::Git {
                workdir: repo.workdir,
                path,
                encoding,
                staged: true,
            };
            self.start_job(
                doc,
                JobKind::Diff {
                    text: evo_text::Text::new(),
                    other: other.clone(),
                },
                JobPurpose::Diff(other, None),
            );
            return;
        }
        let deleted = self.git.info.as_ref().is_some_and(|i| {
            i.unstaged
                .iter()
                .any(|c| c.path == path && c.kind == GitChangeKind::Deleted)
        });
        if deleted {
            self.info("notice-git-deleted");
            return;
        }
        self.request_open(path, None, false, env);
        let d = self.main_mut();
        if d.is_loading() {
            d.pending_git_diff = true;
        } else {
            let id = d.id;
            self.git_diff_doc(id);
        }
    }

    /// 文書と index の差分を開く。
    pub(crate) fn git_diff_doc(&mut self, doc: DocId) {
        let (Some(repo), Some(d)) = (self.git.repo.clone(), self.docs.get(&doc)) else {
            return;
        };
        let Some(path) = d.path.clone() else {
            return;
        };
        let other = DiffSource::Git {
            workdir: repo.workdir,
            path,
            encoding: d.encoding,
            staged: false,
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
    }

    /// `git.stage_hunk` (`stage` が真) と `git.unstage_hunk`。差分のビューのカーソルのある
    /// ハンクだけを、index に当てるか、index から戻す。
    fn git_hunk(&mut self, stage: bool) {
        let view = self.cur_view().clone();
        let (Some(right), Some(diff)) = (view.source, self.cur_doc().diff().cloned()) else {
            return;
        };
        let crate::document::DiffData { lines, extra } = diff;
        if extra.ignore_ws {
            // 空白を無視した差分は、index に当てる行と合わない (v0.6.1)
            self.info("notice-git-ignore-ws-stage");
            return;
        }
        let DiffSource::Git {
            workdir,
            path,
            encoding,
            staged,
        } = extra.other.clone()
        else {
            self.info("notice-git-hunk-view");
            return;
        };
        if staged == stage {
            self.info("notice-git-hunk-view");
            return;
        }
        let dtext = self.cur_doc().text.clone();
        let line = dtext.line_of(view.selection.primary().head);
        let kinds: Vec<crate::diff::LineKind> = lines.iter().map(|k| k.0).collect();
        let Some(h) = crate::diff::hunk_at(&kinds, line) else {
            self.notice_info(Message::new("notice-diff-no-hunk"));
            return;
        };
        let Some(rdoc) = self.docs.get(&right) else {
            return;
        };
        let (eol, bom) = (rdoc.eol, rdoc.bom);
        // ステージ: index (左) にハンクの右を入れる。取り消し: index (右) にハンクの左を入れる
        let mut index = if stage {
            extra.left.clone()
        } else {
            rdoc.text.clone()
        };
        let (start, end, from) = crate::diffview::hunk_edit(&dtext, &lines, h, &index, stage, eol);
        index.remove(start..end);
        index.insert(start, &from);
        let bom = bom && encoding.supports_bom();
        self.start_job(
            right,
            JobKind::GitStageText {
                workdir,
                path,
                text: index,
                encoding,
                bom,
            },
            JobPurpose::Git(GitJob::Op(GitOp::Stage)),
        );
    }

    /// `git.stage_lines` (`stage` が真) と `git.unstage_lines` (v0.6.1。04 §10.7.8)。
    /// 差分のビューで選んだ行の変更だけを、index に当てるか、index から戻す。
    pub(crate) fn git_lines(&mut self, stage: bool) {
        let view = self.cur_view().clone();
        let (Some(right), Some(diff)) = (view.source, self.cur_doc().diff().cloned()) else {
            self.info("notice-git-hunk-view");
            return;
        };
        let crate::document::DiffData { lines, extra } = diff;
        let DiffSource::Git {
            workdir,
            path,
            encoding,
            staged,
        } = extra.other.clone()
        else {
            self.info("notice-git-hunk-view");
            return;
        };
        if staged == stage {
            self.info("notice-git-hunk-view");
            return;
        }
        if extra.ignore_ws {
            self.info("notice-git-ignore-ws-stage");
            return;
        }
        let dtext = self.cur_doc().text.clone();
        // 選んだ行 (範囲の終わりが行の頭なら、その行は含めない)
        let mut picked: Vec<std::ops::Range<usize>> = Vec::new();
        for r in view.selection.ranges() {
            let (a, b) = (r.start(), r.end().min(dtext.len_bytes()));
            let first = dtext.line_of(a);
            let mut last = dtext.line_of(b);
            if b > a && last > first && dtext.line_start(last) == b {
                last -= 1;
            }
            picked.push(first..last + 1);
        }
        let selected = |l: usize| picked.iter().any(|r| r.contains(&l));
        if !(0..lines.len()).any(|l| selected(l) && lines[l].0 != crate::diff::LineKind::Same) {
            self.notice_info(Message::new("notice-git-no-lines"));
            return;
        }
        let Some(rdoc) = self.docs.get(&right) else {
            return;
        };
        let (eol, bom) = (rdoc.eol, rdoc.bom);
        let index = crate::diffview::lines_into_index(
            &dtext,
            &lines,
            &selected,
            &extra.left,
            &rdoc.text,
            stage,
            eol,
        );
        let bom = bom && encoding.supports_bom();
        self.start_job(
            right,
            JobKind::GitStageText {
                workdir,
                path,
                text: evo_text::Text::from_str(&index),
                encoding,
                bom,
            },
            JobPurpose::Git(GitJob::Op(GitOp::Stage)),
        );
    }

    /// `git.commit`。メッセージの一時の文書をタブで開く。
    fn cmd_git_commit(&mut self) {
        self.git_commit_doc(None, false);
    }

    /// コミットのメッセージの文書を開く。`text` があれば本文をそれにする
    /// (マージのメッセージ、直す前のメッセージ。v0.6)。`amend` なら直前のコミットを直す。
    pub(crate) fn git_commit_doc(&mut self, text: Option<String>, amend: bool) {
        let existing = self
            .docs
            .values()
            .find(|d| matches!(d.role, DocRole::CommitMessage))
            .map(|d| d.id);
        let fresh = existing.is_none() || text.is_some();
        let doc = self.git_tab(existing);
        self.git.amend_doc = amend.then_some(doc);
        let title_id = if amend {
            "git-commit-amend-title"
        } else {
            "git-commit-title"
        };
        let title = Message::new(title_id).arg(
            "branch",
            self.git_branch().map(|b| sanitize(&b)).unwrap_or_default(),
        );
        // 先頭の案内 (`#` で始まる行はコミットに入れない)
        let guide = self
            .labels
            .get("git-commit-guide")
            .cloned()
            .unwrap_or_else(|| "Ctrl+Enter / Ctrl+D: commit. Hooks run.".into());
        if let Some(d) = self.docs.get_mut(&doc) {
            d.role = DocRole::CommitMessage;
            d.title = Some(title);
            d.eol = evo_text::Eol::Lf;
            if fresh {
                let body = text.as_deref().map(str::trim_end).unwrap_or_default();
                let sep = if body.is_empty() { "" } else { "\n" };
                d.set_text(evo_text::Text::from_str(&format!(
                    "{body}\n{sep}# {guide}\n"
                )));
            }
        }
        if fresh {
            for v in self.views.values_mut().filter(|v| v.doc == doc) {
                v.selection = Selection::point(0);
            }
        }
        self.notice_info(Message::new("notice-git-commit-hint"));
        self.git_refresh_status();
    }

    /// `git.commit_confirm`。メッセージの文書の本文でコミットする。
    fn git_commit_confirm(&mut self, verify: bool) {
        let doc = self.cur_view().doc;
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        if !matches!(d.role, DocRole::CommitMessage) {
            self.info("notice-git-not-commit-doc");
            return;
        }
        let message = d.text.to_string_lossless().replace("\r\n", "\n");
        let message: Vec<&str> = message.lines().filter(|l| !l.starts_with('#')).collect();
        let message = message.join("\n");
        let message = message.trim();
        if message.trim().is_empty() {
            self.info("notice-git-empty-message");
            return;
        }
        let amend = self.git.amend_doc == Some(doc);
        let merging = self
            .git
            .info
            .as_ref()
            .is_some_and(|i| i.operation == Some(crate::jobs::GitOperation::Merge));
        if !amend && !merging && self.git.info.as_ref().is_some_and(|i| i.staged.is_empty()) {
            self.info("notice-git-nothing-staged");
            return;
        }
        let Some(repo) = self.git.repo.clone() else {
            return;
        };
        let unsaved = self
            .docs
            .values()
            .any(|d| d.is_modified() && d.path.as_ref().is_some_and(|p| within(p, &repo.workdir)));
        if unsaved {
            // 保存していない変更はコミットに入らない (05 §2.8)
            self.notice_info(Message::new("notice-git-unsaved"));
        }
        let message = format!("{message}\n");
        self.start_job(
            doc,
            JobKind::GitCommit {
                workdir: repo.workdir,
                message,
                verify,
                amend,
            },
            JobPurpose::Git(GitJob::Op(GitOp::Commit(doc))),
        );
    }

    /// `git.fetch` (v0.5。04 §10.6)。
    fn git_fetch(&mut self) {
        self.git_remote(RemoteOp::Fetch, false);
    }

    /// `git.push`。`set_upstream` なら `origin` に同じ名前で push して追跡を設定する。
    pub(crate) fn git_push(&mut self, set_upstream: bool) {
        self.git_remote(RemoteOp::Push, set_upstream);
    }

    fn git_remote(&mut self, op: RemoteOp, set_upstream: bool) {
        let Some(repo) = self.git.repo.clone() else {
            return;
        };
        if self.git.remote.is_some() {
            self.info("notice-git-remote-busy");
            return;
        }
        let kind = match op {
            RemoteOp::Fetch => JobKind::GitFetch {
                workdir: repo.workdir,
                prune: self.settings.git_fetch_prune,
            },
            RemoteOp::Push => JobKind::GitPush {
                workdir: repo.workdir,
                set_upstream,
            },
            RemoteOp::Pull => return,
        };
        let doc = self.main_id();
        let id = self.start_job(doc, kind, JobPurpose::Git(GitJob::Remote(op)));
        self.git.remote = Some((id, op));
        self.git.progress = None;
        self.redraw = true;
    }

    /// `git.cancel`。動いている fetch か push を止める。
    fn git_cancel(&mut self) {
        match self.git.remote.take() {
            Some((id, _)) => {
                self.cancel_job(id);
                self.git.progress = None;
                self.info("notice-git-cancelled");
                self.redraw = true;
            }
            None => self.info("notice-git-nothing-to-cancel"),
        }
    }

    /// fetch と push の途中経過。
    pub(crate) fn git_progress(&mut self, id: JobId, line: String) {
        if self.git.remote.is_some_and(|(j, _)| j == id) {
            self.git.progress = Some(line);
            self.redraw = true;
        }
    }

    /// fetch と push の結果。
    fn git_remote_done(&mut self, id: JobId, op: RemoteOp, r: Result<Option<String>, GitError>) {
        if self.git.remote.is_some_and(|(j, _)| j == id) {
            self.git.remote = None;
        }
        self.git.progress = None;
        self.redraw = true;
        match r {
            Ok(_) => self.info(match op {
                RemoteOp::Fetch => "notice-git-fetched",
                RemoteOp::Push | RemoteOp::Pull => "notice-git-pushed",
            }),
            Err(GitError::NoUpstream(branch)) => {
                let mut c = crate::ui::ConfirmState::new(
                    Message::new("confirm-git-set-upstream").arg("branch", sanitize(&branch)),
                    vec![
                        (
                            "choice-git-set-upstream",
                            crate::ui::ConfirmAction::GitPushUpstream,
                        ),
                        ("choice-cancel", crate::ui::ConfirmAction::Cancel),
                    ],
                );
                c.doc = None;
                self.push_confirm(c);
            }
            Err(GitError::NoBranch) => self.info("notice-git-no-branch"),
            Err(GitError::Cancelled) => {}
            Err(GitError::Other(s)) => self.notify(Notice::error(
                Message::new(match op {
                    RemoteOp::Fetch => "notice-git-fetch-failed",
                    RemoteOp::Push | RemoteOp::Pull => "notice-git-push-failed",
                })
                .arg("reason", sanitize(&s)),
            )),
            Err(e) => self.git_op_done(GitOp::Stage, Err(e)),
        }
        self.git_refresh_status();
    }

    /// ステージ、取り消し、コミットの結果。
    fn git_op_done(&mut self, op: GitOp, r: Result<Option<String>, GitError>) {
        match r {
            Ok(hash) => {
                if let GitOp::Commit(doc) = op {
                    let vids: Vec<ViewId> = self
                        .views
                        .values()
                        .filter(|v| v.doc == doc)
                        .map(|v| v.id)
                        .collect();
                    for v in vids {
                        self.close_view(v);
                    }
                    self.notice_info(
                        Message::new("notice-git-committed").arg("hash", hash.unwrap_or_default()),
                    );
                }
            }
            Err(e) => {
                let m = match e {
                    GitError::Locked => Message::new("notice-git-locked"),
                    GitError::NoIdentity => Message::new("notice-git-no-identity"),
                    GitError::NothingStaged => Message::new("notice-git-nothing-staged"),
                    GitError::NoUpstream(_)
                    | GitError::NoBranch
                    | GitError::Cancelled
                    | GitError::NoRemote => Message::new("notice-git-failed").arg("reason", ""),
                    GitError::Unencodable => Message::new("notice-git-unencodable"),
                    GitError::Other(s) => {
                        Message::new("notice-git-failed").arg("reason", sanitize(&s))
                    }
                    GitError::LocalChanges => Message::new("notice-git-local-changes"),
                    GitError::Conflicts => Message::new("notice-git-conflicts"),
                    GitError::Diverged => Message::new("notice-git-diverged"),
                    GitError::NotMerged => Message::new("notice-git-not-merged"),
                    // v0.6.7 の操作の失敗は `git_more_failed` で知らせる
                    e => Message::new("notice-git-failed").arg("reason", format!("{e:?}")),
                };
                self.notify(Notice::error(m));
            }
        }
        // 成功しても失敗しても、状態と差分を読み直す (外で変わったかもしれない)
        self.git_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn t(s: &str) -> Text {
        Text::from_str(s)
    }

    #[test]
    fn marks_added_modified_removed() {
        let base = t("a\nb\nc\nd\n");
        assert_eq!(line_marks(Some(&base), &base), vec![]);
        let m = line_marks(Some(&base), &t("a\nB\nc\nx\nd\n"));
        assert_eq!(
            m,
            vec![
                LineMark {
                    lines: 1..2,
                    kind: DiffKind::Modified
                },
                LineMark {
                    lines: 3..4,
                    kind: DiffKind::Added
                },
            ]
        );
        let m = line_marks(Some(&base), &t("a\nd\n"));
        assert_eq!(
            m,
            vec![LineMark {
                lines: 1..1,
                kind: DiffKind::Removed
            }]
        );
        // 改行の違いは変更にしない
        assert_eq!(line_marks(Some(&base), &t("a\r\nb\r\nc\r\nd\r\n")), vec![]);
        // 未追跡は全体が追加
        assert_eq!(
            line_marks(None, &t("x\ny\n")),
            vec![LineMark {
                lines: 0..2,
                kind: DiffKind::Added
            }]
        );
        assert_eq!(line_marks(None, &t("")), vec![]);
    }

    #[test]
    fn marks_follow_edits_until_recomputed() {
        let base = t("a\nb\nc\n");
        let text = t("a\nB\nc\n");
        let mut g = DocGit {
            base: Some(base.clone()),
            marks: to_bytes(&text, &line_marks(Some(&base), &text)),
        };
        assert_eq!(mark_at(&g, 2, 3), Some(DiffKind::Modified));
        // 先頭に1行足すと、印は1行下へ写る
        let cs = ChangeSet::from_edits(
            &text,
            evo_text::Origin::User,
            [evo_text::Edit::new(0..0, "z\n")],
        );
        for (r, _) in &mut g.marks {
            *r = cs.map_pos(r.start, Assoc::Before)..cs.map_pos(r.end, Assoc::Before);
        }
        assert_eq!(mark_at(&g, 2, 3), None);
        assert_eq!(mark_at(&g, 4, 5), Some(DiffKind::Modified));
    }

    fn lines_of(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s.split('\n').collect();
        if v.last() == Some(&"") {
            v.pop();
        }
        v
    }

    proptest! {
        /// 印のない行を並べると、index の内容の部分列になり、印のある行の数と合わせて行の数が合う。
        #[test]
        fn marks_cover_every_difference(
            base in proptest::collection::vec("[abc]{0,2}", 0..12),
            text in proptest::collection::vec("[abc]{0,2}", 0..12),
        ) {
            let b = base.iter().map(|l| format!("{l}\n")).collect::<String>();
            let a = text.iter().map(|l| format!("{l}\n")).collect::<String>();
            let marks = line_marks(Some(&t(&b)), &t(&a));
            let lines = lines_of(&a);
            let marked = |i: usize| marks.iter().any(|m| m.lines.contains(&i));
            let kept: Vec<&str> = (0..lines.len()).filter(|i| !marked(*i)).map(|i| lines[i]).collect();
            let blines = lines_of(&b);
            let mut it = blines.iter();
            for k in &kept {
                prop_assert!(it.any(|x| x == k), "印のない行 {k:?} が index にない");
            }
            if b == a {
                prop_assert!(marks.is_empty());
            }
            // 同じ行の数で中身だけ違えば、印のない行の数は共通の部分に等しい
            let changed_after: usize = marks.iter().map(|m| m.lines.len()).sum();
            prop_assert_eq!(kept.len() + changed_after, lines.len());
            // 印は重ならず、前から順
            for w in marks.windows(2) {
                prop_assert!(w[0].lines.end <= w[1].lines.start);
            }
        }
    }
}

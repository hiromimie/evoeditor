//! Git の状態と変更行 (04 §10、05 §2.8。v0.4)。
//!
//! リポジトリを探す、状態を求める、index の内容を読むのは evo-app のジョブ (evo-vcs) で、
//! ここはその結果を持ち、きっかけを決め、変更行を文書の編集に合わせて写す。

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use evo_text::{Assoc, ChangeSet, LineToken, Text};
use evo_ui::DiffKind;
use imara_diff::{Algorithm, Diff, InternedInput, TokenSource};

use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::jobs::{DocId, GitInfo, GitRepo, JobId, JobKind, JobOutcome, LineMark};

/// 編集が止まってから変更行を比べ直すまで (04 §10.2)。
const MARKS_DELAY: Duration = Duration::from_millis(300);
/// これより大きい文書には変更行を出さない (05 §2.8)。
pub const MARKS_MAX: usize = 2 * 1024 * 1024;

/// Git のジョブの目的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitJob {
    /// リポジトリを探す (探したフォルダ)
    Discover(PathBuf),
    /// 状態を求める
    Status,
    /// index の内容を読む (文書)
    Base(DocId),
    /// 変更行を求める (文書)
    Marks(DocId),
}

/// Core が持つ Git の状態。
#[derive(Debug, Default)]
pub(crate) struct GitState {
    /// 開いたフォルダのリポジトリ
    pub repo: Option<GitRepo>,
    /// 最後に求めた状態
    pub info: Option<GitInfo>,
    /// 状態を求めているジョブ
    status_job: Option<JobId>,
    /// 求めている間に、もう一度求める理由ができた
    status_again: bool,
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
    pub(crate) fn git_discover(&mut self, dir: PathBuf) {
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
            || d.diff_lines.is_some()
            || d.text.len_bytes() > MARKS_MAX
            || !path.starts_with(&repo.workdir)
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
        for (r, _) in &mut g.marks {
            let start = cs.map_pos(r.start, Assoc::Before);
            let end = cs.map_pos(r.end, Assoc::Before).max(start);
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
    ) {
        match (job, outcome) {
            (GitJob::Discover(dir), JobOutcome::GitRepo(repo)) => {
                // 探している間に別のフォルダを開いた
                if self.tree_root() != Some(dir.as_path()) {
                    return;
                }
                if self.git.repo == repo {
                    return;
                }
                self.git.repo = repo;
                self.git.info = None;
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
                    self.git.info = Some(info);
                    self.git_status_changed();
                }
                if std::mem::take(&mut self.git.status_again) {
                    self.git_refresh_status();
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

    /// 状態が変わった (一覧のタブがあれば作り直す。v0.4 の 7 で使う)。
    fn git_status_changed(&mut self) {
        self.redraw = true;
    }

    /// 監視の通知が `.git` の中の、状態に関わるファイルか (04 §10.1)。
    pub(crate) fn git_watch_hit(&self, path: &Path) -> bool {
        let Some(repo) = &self.git.repo else {
            return false;
        };
        let Ok(rel) = path.strip_prefix(&repo.git_dir) else {
            return false;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        rel == "index" || rel == "HEAD" || rel.starts_with("refs/heads/")
    }

    /// `.git` の中が変わった: 状態と比べる相手を読み直す。
    pub(crate) fn git_changed(&mut self) {
        self.git_refresh_status();
        self.git_refresh_all_docs();
    }

    /// 監視する `.git` の中のフォルダ。
    pub(crate) fn git_watched_dirs(&self) -> Vec<PathBuf> {
        match &self.git.repo {
            Some(r) => vec![r.git_dir.clone(), r.git_dir.join("refs").join("heads")],
            None => Vec::new(),
        }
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

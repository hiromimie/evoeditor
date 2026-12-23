//! blame (v0.6.1。04 §10.7.4、05 §2.8.1)。
//!
//! 行番号の左に、各行がどのコミットで入ったかを出す。今の本文を git に渡すので、まだコミット
//! していない行は「未コミット」と出る。編集の間は前の結果を変更セットで写し、編集した行は
//! 「未コミット」にする。保存したときと、編集が止まって 1 秒後に求め直す。

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use evo_text::{Assoc, ChangeSet};
use evo_ui::{Message, Notice};

use crate::core::{Core, Env, TimerPurpose};
use crate::git::MARKS_MAX;
use crate::gitops::GitAfter;
use crate::jobs::{DocId, GitBlameLine, GitCmd};
use crate::paths::{same, within};
use crate::sanitize::sanitize;

/// 編集が止まってから求め直すまで。
const BLAME_DELAY: Duration = Duration::from_secs(1);

/// 1つのコミットの情報 (同じコミットの行で分け合う)。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BlameCommit {
    pub hash: String,
    pub author: String,
    pub date: String,
    pub summary: String,
}

/// 文書の blame の結果。
#[derive(Debug, Default, Clone)]
pub(crate) struct DocBlame {
    /// 行のバイトの範囲 (改行を除く) とコミット (`None` は未コミット)。前から順で重ならない。
    /// 編集した行は除く (未コミットとして出す)
    pub lines: Vec<(Range<usize>, Option<Arc<BlameCommit>>)>,
    /// 求めている最中か
    pub running: bool,
}

impl DocBlame {
    /// 行の始まりの位置にある結果。なければ (編集した行、まだ求めていない) `None`。
    pub(crate) fn at(&self, line_start: usize) -> Option<&Option<Arc<BlameCommit>>> {
        let i = self.lines.partition_point(|(r, _)| r.start < line_start);
        self.lines
            .get(i)
            .filter(|(r, _)| r.start == line_start)
            .map(|(_, c)| c)
    }
}

impl Core {
    /// `git.blame`。今の文書の blame の欄を出す、消す。
    pub(crate) fn blame_toggle(&mut self, env: &Env<'_>) {
        let doc = self.main_id();
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        if d.blame.take().is_some() {
            self.redraw = true;
            return;
        }
        let (Some(repo), Some(path)) = (self.git.repo.as_ref(), d.path.as_ref()) else {
            self.info("notice-git-not-in-repo");
            return;
        };
        if !within(path, &repo.workdir) {
            self.info("notice-git-not-in-repo");
            return;
        }
        if d.text.len_bytes() > MARKS_MAX {
            self.info("notice-git-blame-too-large");
            return;
        }
        d.blame = Some(Box::default());
        self.blame_job(doc);
        let _ = env;
    }

    /// blame を求めるジョブを出す。
    pub(crate) fn blame_job(&mut self, doc: DocId) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let Some(path) = d.path.clone() else {
            return;
        };
        let Some(b) = d.blame.as_mut() else {
            return;
        };
        b.running = true;
        let cmd = GitCmd::Blame {
            path,
            text: d.text.clone(),
            encoding: d.encoding,
            bom: d.bom,
            version: d.version,
        };
        self.git_run(cmd, GitAfter::None);
    }

    /// blame の結果。求めている間に編集されたら捨てる (次のタイマーで求め直す)。
    pub(crate) fn blame_done(
        &mut self,
        path: &std::path::Path,
        version: u64,
        lines: Vec<GitBlameLine>,
    ) {
        let Some(d) = self
            .docs
            .values_mut()
            .find(|d| d.blame.is_some() && d.path.as_deref().is_some_and(|p| same(p, path)))
        else {
            return;
        };
        let text = &d.text;
        let Some(b) = d.blame.as_mut() else {
            return;
        };
        b.running = false;
        if d.version != version {
            return;
        }
        let mut out = Vec::with_capacity(lines.len());
        let mut last: Option<Arc<BlameCommit>> = None;
        for (i, l) in lines.into_iter().enumerate() {
            if i >= text.len_lines() {
                break;
            }
            let c = l.hash.map(|hash| match &last {
                Some(c) if c.hash == hash => c.clone(),
                _ => {
                    let c = Arc::new(BlameCommit {
                        hash,
                        author: l.author,
                        date: l.date,
                        summary: l.summary,
                    });
                    last = Some(c.clone());
                    c
                }
            });
            out.push((text.line_start(i)..text.line_end(i), c));
        }
        b.lines = out;
        self.redraw = true;
    }

    /// blame を求められなかった: 欄を消して知らせる。
    pub(crate) fn blame_failed(&mut self, path: &std::path::Path) {
        if let Some(d) = self
            .docs
            .values_mut()
            .find(|d| d.blame.is_some() && d.path.as_deref().is_some_and(|p| same(p, path)))
        {
            d.blame = None;
            self.redraw = true;
        }
    }

    /// 本文が変わった: 結果を変更セットで写し、止まってから求め直す。
    pub(crate) fn blame_after_change(&mut self, doc: DocId, cs: &ChangeSet, env: &Env<'_>) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        if d.blame.is_none() {
            return;
        }
        if d.text.len_bytes() > MARKS_MAX {
            d.blame = None;
            self.notify(Notice::info(Message::new("notice-git-blame-too-large")));
            return;
        }
        let Some(b) = d.blame.as_mut() else {
            return;
        };
        let mut m = cs.mapper();
        let mut kept = Vec::with_capacity(b.lines.len());
        for (r, c) in b.lines.drain(..) {
            let start = m.map(r.start, Assoc::After);
            let end = m.map(r.end, Assoc::Before).max(start);
            // 長さの変わった行は編集した行 (未コミットとして出す)
            if end - start == r.end - r.start {
                kept.push((start..end, c));
            }
        }
        // 行の始まりがずれた行 (前の行とつながった) は外す
        let text = &d.text;
        kept.retain(|(r, _)| {
            r.start <= text.len_bytes() && text.line_start(text.line_of(r.start)) == r.start
        });
        b.lines = kept;
        self.set_timer(TimerPurpose::GitBlame(doc), env.now + BLAME_DELAY);
    }

    /// 保存した: 求め直す。
    pub(crate) fn blame_after_save(&mut self, doc: DocId) {
        if self.docs.get(&doc).is_some_and(|d| d.blame.is_some()) {
            self.blame_job(doc);
        }
    }

    /// カーソルの行のコミット (状態表示と `git.blame_open_commit`)。
    pub(crate) fn blame_cursor_commit(&self) -> Option<Arc<BlameCommit>> {
        let d = self.main();
        let b = d.blame.as_ref()?;
        let head = self.cur_view().selection.primary().head;
        if self.cur_view().source.is_some() {
            return None;
        }
        let line = d.text.line_of(head.min(d.text.len_bytes()));
        b.at(d.text.line_start(line)).cloned().flatten()
    }

    /// `git.blame_open_commit`。カーソルの行のコミットの中身を開く。
    pub(crate) fn blame_open_commit(&mut self) {
        if self.main().blame.is_none() {
            self.info("notice-git-blame-off");
            return;
        }
        match self.blame_cursor_commit() {
            Some(c) => self.git_list_open(crate::gitops::GitListKind::Commit {
                rev: c.hash.clone(),
                parent: None,
            }),
            None => self.info("notice-git-blame-uncommitted"),
        }
    }

    /// 欄に出す文字 (同じコミットが続く行は最初の行だけ)。`prev_start` は前の行の始まり。
    pub(crate) fn blame_text(
        &self,
        b: &DocBlame,
        line_start: usize,
        prev_start: Option<usize>,
    ) -> String {
        match b.at(line_start) {
            None if b.running && b.lines.is_empty() => String::new(),
            None | Some(None) => {
                let prev_same = prev_start
                    .and_then(|p| b.at(p))
                    .is_some_and(Option::is_none);
                // 未コミットの行も、続く行は最初の行だけ
                if prev_same && b.at(line_start).is_some() {
                    String::new()
                } else {
                    self.labels
                        .get("git-blame-uncommitted")
                        .cloned()
                        .unwrap_or_else(|| "Uncommitted".into())
                }
            }
            Some(Some(c)) => {
                let prev = prev_start.and_then(|p| b.at(p)).cloned().flatten();
                if prev.is_some_and(|p| Arc::ptr_eq(&p, c) || p.hash == c.hash) {
                    return String::new();
                }
                let short: String = c.hash.chars().take(7).collect();
                sanitize(&format!("{short} {} {}", c.date, c.author))
            }
        }
    }
}

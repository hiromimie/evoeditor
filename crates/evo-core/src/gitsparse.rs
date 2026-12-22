//! v0.6.7 の sparse checkout の画面 (04 §10.7.9、05 §2.8.1、ADR-0086)。
//!
//! フォルダの一覧で、取り出すものに印を付けて決める。決めるまで作業ツリーは変えない。

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;

use evo_text::Selection;
use evo_ui::Message;

use crate::commands::Context;
use crate::core::Core;
use crate::document::{DocRole, ReadOnly};
use crate::gitops::{GitAfter, GitConfirm};
use crate::jobs::{DocId, GitCmd, GitSparse};
use crate::paths::relative;
use crate::sanitize::sanitize;
use crate::ui::ConfirmAction;

/// 一覧の前の行の数 (キーの案内、見出し)。
const HEAD: usize = 2;

/// フォルダの印。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// 全部取り出す
    All,
    /// 一部を取り出す
    Part,
    /// 取り出さない
    None,
}

/// 取り出すフォルダを選ぶ一覧。
#[derive(Debug, Clone, Default)]
pub(crate) struct SparseList {
    /// HEAD にあるフォルダ (名前の順。親は必ず入っている)
    dirs: Vec<String>,
    /// 選んだフォルダ (親と子の両方は入れない)
    chosen: BTreeSet<String>,
    /// 今 sparse checkout か
    on: bool,
    /// パターンで決めている (ここでは変えられない) か
    patterns: bool,
    /// 開いているフォルダ
    expanded: HashSet<String>,
    /// 行ごとのフォルダ (見出しの後から)
    rows: Vec<String>,
}

fn parent(d: &str) -> Option<&str> {
    d.rsplit_once('/').map(|(p, _)| p)
}

/// `d` の上のフォルダ (近い順)。
fn ancestors(d: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(parent(d), |p| parent(p))
}

impl SparseList {
    pub(crate) fn new(s: GitSparse) -> Self {
        let on = s.chosen.is_some();
        let mut l = Self {
            dirs: s.dirs,
            on,
            patterns: s.patterns,
            ..Self::default()
        };
        l.dirs.sort();
        l.chosen = match s.chosen {
            Some(c) if !l.patterns => c.into_iter().collect(),
            Some(_) => BTreeSet::new(),
            None => l.children("").into_iter().collect(),
        };
        // 一部だけ選んだフォルダは、開いて見せる
        for c in &l.chosen {
            l.expanded.extend(ancestors(c).map(str::to_string));
        }
        l
    }

    /// すぐ下のフォルダ (`d` が空なら一番上)。
    fn children(&self, d: &str) -> Vec<String> {
        if d.is_empty() {
            return self
                .dirs
                .iter()
                .filter(|x| !x.contains('/'))
                .cloned()
                .collect();
        }
        let head = format!("{d}/");
        let from = self.dirs.partition_point(|x| x.as_str() < head.as_str());
        self.dirs[from..]
            .iter()
            .take_while(|x| x.starts_with(&head))
            .filter(|x| !x[head.len()..].contains('/'))
            .cloned()
            .collect()
    }

    fn mark(&self, d: &str) -> Mark {
        if self.chosen.contains(d) || ancestors(d).any(|a| self.chosen.contains(a)) {
            return Mark::All;
        }
        let head = format!("{d}/");
        let below = self
            .chosen
            .range(head.clone()..)
            .next()
            .is_some_and(|c| c.starts_with(&head));
        if below { Mark::Part } else { Mark::None }
    }

    /// 印を切り替える。親ごと選んだフォルダの1つを外すときは、親の代わりに残りの兄弟を選ぶ。
    fn toggle(&mut self, d: &str) {
        if self.chosen.remove(d) {
            return;
        }
        let up = ancestors(d)
            .find(|a| self.chosen.contains(*a))
            .map(str::to_string);
        if let Some(up) = up {
            self.chosen.remove(&up);
            let mut keep = d.to_string();
            while keep != up {
                let p = parent(&keep).unwrap_or("").to_string();
                for c in self.children(&p) {
                    if c != keep {
                        self.chosen.insert(c);
                    }
                }
                keep = p;
            }
            return;
        }
        let head = format!("{d}/");
        self.chosen.retain(|c| !c.starts_with(&head));
        self.chosen.insert(d.to_string());
    }

    /// 全部を選んでいるか。
    fn all(&self) -> bool {
        self.children("").iter().all(|d| self.chosen.contains(d))
    }

    fn build_rows(&mut self) {
        let mut rows = Vec::new();
        let mut stack: Vec<String> = self.children("");
        stack.reverse();
        while let Some(d) = stack.pop() {
            if self.expanded.contains(&d) {
                stack.extend(self.children(&d).into_iter().rev());
            }
            rows.push(d);
        }
        self.rows = rows;
    }
}

impl Core {
    /// `git.sparse*`。扱ったら真。
    pub(crate) fn git_sparse_command(&mut self, id: &str) -> bool {
        match id {
            "git.sparse" => self.git_run(GitCmd::Sparse, GitAfter::None),
            "git.sparse_toggle" => self.git_sparse_change(|l, d| {
                l.toggle(d);
            }),
            "git.sparse_expand" => self.git_sparse_change(|l, d| {
                if !l.expanded.remove(d) {
                    l.expanded.insert(d.to_string());
                }
            }),
            "git.sparse_apply" => self.git_sparse_apply(),
            "git.sparse_disable" => self.git_sparse_disable(),
            "git.sparse_cancel" => {
                if self.git_sparse_context().is_some() {
                    self.git_sparse_close();
                }
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn git_sparse_context(&self) -> Option<Context> {
        (self.cur_view().source.is_none() && matches!(self.cur_doc().role, DocRole::Sparse(_)))
            .then_some(Context::Sparse)
    }

    fn git_sparse_doc(&self) -> Option<DocId> {
        self.docs
            .values()
            .find(|d| matches!(d.role, DocRole::Sparse(_)))
            .map(|d| d.id)
    }

    /// 一覧を閉じる。
    pub(crate) fn git_sparse_close(&mut self) {
        if let Some(doc) = self.git_sparse_doc() {
            self.close_doc_views(doc);
        }
    }

    /// 状態が分かった: 一覧を開く。
    pub(crate) fn git_sparse_loaded(&mut self, s: GitSparse) {
        if s.dirs.is_empty() {
            self.info("notice-git-sparse-no-folders");
            return;
        }
        let existing = self.git_sparse_doc();
        let doc = self.git_tab(existing);
        if let Some(d) = self.docs.get_mut(&doc) {
            d.role = DocRole::Sparse(Box::new(SparseList::new(s)));
            d.read_only = Some(ReadOnly::GitList);
            d.title = Some(Message::new("git-sparse-title"));
        }
        self.git_sparse_render(doc, Some(0));
    }

    /// 本文を作り直す。`row` は選ぶ行。
    fn git_sparse_render(&mut self, doc: DocId, row: Option<usize>) {
        let hint = self.git_list_hint(Context::Sparse);
        let Some(DocRole::Sparse(l)) = self.docs.get_mut(&doc).map(|d| &mut d.role) else {
            return;
        };
        l.build_rows();
        let l = l.clone();
        let mut out = format!("{hint}\n");
        out.push_str(&if l.patterns {
            self.label_or("git-sparse-patterns", "Set by patterns (cannot edit here)")
        } else {
            let state = if l.on {
                self.label_or("git-sparse-on", "partial")
            } else {
                self.label_or("git-sparse-off", "everything")
            };
            format!(
                "{} ({})  {state}",
                self.label_or("git-sparse-heading", "Folders to check out"),
                l.chosen.len()
            )
        });
        out.push('\n');
        for d in &l.rows {
            let mark = match l.mark(d) {
                Mark::All => "[x]",
                Mark::Part => "[-]",
                Mark::None => "[ ]",
            };
            let fold = if l.children(d).is_empty() {
                ' '
            } else if l.expanded.contains(d) {
                '▾'
            } else {
                '▸'
            };
            let depth = d.matches('/').count();
            let name = d.rsplit('/').next().unwrap_or(d);
            out.push_str(&format!(
                "{mark} {}{fold} {}/\n",
                "  ".repeat(depth),
                sanitize(name)
            ));
        }
        if let Some(d) = self.docs.get_mut(&doc) {
            d.set_text(evo_text::Text::from_str(&out));
            d.version += 1;
            d.read_only = Some(ReadOnly::GitList);
            if let Some(r) = row {
                let p = d
                    .text
                    .line_start(HEAD + r.min(l.rows.len().saturating_sub(1)));
                for v in self.views.values_mut().filter(|v| v.doc == doc) {
                    v.selection = Selection::point(p);
                }
            }
        }
        self.redraw = true;
    }

    /// カーソルの行のフォルダを変えて、作り直す。
    fn git_sparse_change(&mut self, f: impl FnOnce(&mut SparseList, &str)) {
        if self.git_sparse_context().is_none() {
            self.info("notice-git-pick-row");
            return;
        }
        let doc = self.cur_view().doc;
        let line = self
            .cur_doc()
            .text
            .line_of(self.cur_view().selection.primary().head);
        let Some(DocRole::Sparse(l)) = self.docs.get_mut(&doc).map(|d| &mut d.role) else {
            return;
        };
        if l.patterns {
            self.info("notice-git-sparse-patterns");
            return;
        }
        let Some(d) = line.checked_sub(HEAD).and_then(|r| l.rows.get(r)).cloned() else {
            self.info("notice-git-pick-row");
            return;
        };
        f(l, &d);
        self.git_sparse_render(doc, Some(line - HEAD));
    }

    /// `git.sparse_apply`。外れる「無視されたファイル」を調べてから確かめる。
    fn git_sparse_apply(&mut self) {
        let DocRole::Sparse(l) = &self.cur_doc().role else {
            self.info("notice-git-pick-row");
            return;
        };
        if l.patterns {
            self.info("notice-git-sparse-patterns");
        } else if l.all() {
            // 全部なら、sparse checkout をやめるのと同じ
            if l.on {
                self.git_sparse_disable();
            } else {
                self.info("notice-git-sparse-same");
            }
        } else {
            let chosen = l.chosen.iter().cloned().collect();
            self.git_run(GitCmd::SparseIgnored(chosen), GitAfter::None);
        }
    }

    /// 決める前の確認。`ignored` は、フォルダごと消えることがある無視されたファイル。
    pub(crate) fn git_sparse_ask(&mut self, chosen: Vec<String>, ignored: &[PathBuf]) {
        let root = self
            .git
            .repo
            .as_ref()
            .map(|r| r.workdir.clone())
            .unwrap_or_default();
        let msg = if ignored.is_empty() {
            Message::new("confirm-git-sparse-set")
        } else {
            Message::new("confirm-git-sparse-set-ignored").arg("ignored", ignored.len() as i64)
        };
        let details = ignored
            .iter()
            .take(10)
            .map(|p| {
                sanitize(
                    &relative(p, &root)
                        .unwrap_or_else(|| p.clone())
                        .to_string_lossy(),
                )
            })
            .collect();
        self.git_ask(
            msg.arg("count", chosen.len() as i64),
            details,
            vec![
                (
                    "choice-git-sparse-set",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::SparseSet(
                        chosen,
                    ))))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    /// `git.sparse_disable`。
    fn git_sparse_disable(&mut self) {
        self.git_ask(
            Message::new("confirm-git-sparse-disable"),
            Vec::new(),
            vec![
                (
                    "choice-git-sparse-disable",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::SparseDisable)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(chosen: Option<&[&str]>) -> SparseList {
        SparseList::new(GitSparse {
            dirs: ["a", "a/x", "a/x/1", "a/x/2", "a/y", "a-b", "b"]
                .map(String::from)
                .to_vec(),
            chosen: chosen.map(|c| c.iter().map(|s| s.to_string()).collect()),
            patterns: false,
        })
    }

    fn chosen(l: &SparseList) -> Vec<&str> {
        l.chosen.iter().map(String::as_str).collect()
    }

    #[test]
    fn marks_and_splitting() {
        let mut l = list(None);
        assert!(l.all());
        assert_eq!(l.children("a"), ["a/x", "a/y"]);
        // 親ごと選んだ中の1つを外すと、残りの兄弟が残る
        l.toggle("a/x/1");
        assert_eq!(chosen(&l), ["a-b", "a/x/2", "a/y", "b"]);
        assert_eq!(l.mark("a"), Mark::Part);
        assert_eq!(l.mark("a/x"), Mark::Part);
        assert_eq!(l.mark("a/x/1"), Mark::None);
        assert!(!l.all());
        // 上を選ぶと、下の印はまとまる
        l.toggle("a");
        assert_eq!(chosen(&l), ["a", "a-b", "b"]);
        assert_eq!(l.mark("a/x/1"), Mark::All);
        assert!(l.all());
        l.toggle("a");
        l.toggle("a-b");
        l.toggle("b");
        assert!(chosen(&l).is_empty());
    }

    #[test]
    fn rows_follow_folds() {
        let mut l = list(Some(&["a/x/2"]));
        l.build_rows();
        assert_eq!(l.rows, ["a", "a/x", "a/x/1", "a/x/2", "a/y", "a-b", "b"]);
        l.expanded.clear();
        l.build_rows();
        assert_eq!(l.rows, ["a", "a-b", "b"]);
    }
}

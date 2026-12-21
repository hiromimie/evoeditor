//! v0.6.3 履歴を書き換える Git の操作 (04 §10.7.6、ADR-0082)。
//!
//! rebase (対話の rebase も)、cherry-pick、revert、reset、直前のコミットを取り消す。

use crate::commands::Context;
use crate::core::Core;
use crate::document::DocRole;
use crate::gitlog::{RevPurpose, valid_rev};
use crate::gitops::{GitAfter, GitConfirm, GitPickPurpose};
use crate::jobs::DocId;
use crate::jobs::{GitCmd, GitOperation, GitResetMode, GitTodo};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, Field, InputPurpose, InputState};
use evo_text::Selection;
use evo_ui::InputKind;
use evo_ui::{Message, Notice};

/// 対話の rebase の予定で使える言葉 (長い形、短い形。04 §10.7.6)。
const TODO_WORDS: &[(&str, &str)] = &[
    ("pick", "p"),
    ("reword", "r"),
    ("edit", "e"),
    ("squash", "s"),
    ("fixup", "f"),
    ("drop", "d"),
];

/// 予定の言葉を長い形にする。
pub(crate) fn todo_word(w: &str) -> Option<&'static str> {
    let w = w.to_ascii_lowercase();
    TODO_WORDS
        .iter()
        .find(|(long, short)| *long == w || *short == w)
        .map(|(long, _)| *long)
}

/// 対話の rebase の予定の文書 (v0.6.3)。
#[derive(Debug, Clone)]
pub(crate) struct RebaseTodo {
    /// 元 (この後のコミットを並べ直す)
    pub base: String,
    /// 予定に出したコミット (短いハッシュ)
    pub hashes: Vec<String>,
    /// push 済みのコミットを含むか
    pub pushed: bool,
}

/// 書き換える前に push 済みかを確かめてから行うこと。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Rewrite {
    /// rebase (先)
    Rebase(String),
    /// reset (先。やり方は確認の枠で選ぶ)
    Reset(String),
    /// 直前のコミットを取り消す
    Undo,
}

/// 予定の文書を読んだ結果。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TodoParse {
    /// git に渡す予定と、メッセージを直すコミット
    Ok(String, Vec<String>),
    /// 予定が空
    Empty,
    /// 知らない言葉か、一覧にないコミット (行の番号は 1 から)
    BadLine(usize),
    /// 最初の予定が squash か fixup
    SquashFirst,
}

/// 予定の文書の本文を git の形にする。`reword` は `edit` にして、そのコミットを覚える
/// (止まったところで evoeditor がメッセージの文書を開く。04 §10.7.6)。
pub(crate) fn parse_todo(text: &str, hashes: &[String]) -> TodoParse {
    let mut out = String::new();
    let mut reword = Vec::new();
    let mut first = true;
    for (i, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut it = l.splitn(3, char::is_whitespace);
        let (Some(w), Some(h)) = (it.next(), it.next()) else {
            return TodoParse::BadLine(i + 1);
        };
        let rest = it.next().unwrap_or("").trim();
        let Some(word) = todo_word(w) else {
            return TodoParse::BadLine(i + 1);
        };
        // 一覧に出したコミットだけを受け付ける (短いハッシュの前方一致)
        let Some(hash) = hashes
            .iter()
            .find(|k| !h.is_empty() && (k.starts_with(h) || h.starts_with(k.as_str())))
        else {
            return TodoParse::BadLine(i + 1);
        };
        if first && matches!(word, "squash" | "fixup") {
            return TodoParse::SquashFirst;
        }
        if word != "drop" {
            first = false;
        }
        let word = if word == "reword" {
            reword.push(hash.clone());
            "edit"
        } else {
            word
        };
        out.push_str(&format!("{word} {hash} {rest}\n"));
    }
    if out.is_empty() {
        return TodoParse::Empty;
    }
    TodoParse::Ok(out, reword)
}

impl Core {
    /// v0.6.3 の Git のコマンド。扱ったら真。
    pub(crate) fn git_rewrite_command(&mut self, id: &str) -> bool {
        match id {
            "git.rebase" => self.git_pick_rebase(),
            "git.rebase_interactive" => match self.git_log_row() {
                Some(h) => self.git_run(GitCmd::RebaseTodo(h), GitAfter::None),
                None => self.git_rev_ask(RevPurpose::RebaseBase, self.git_default_base()),
            },
            "git.rebase_todo_confirm" => self.git_todo_confirm(),
            "git.cherry_pick" => self.git_rewrite_rev(RevPurpose::CherryPick),
            "git.revert" => self.git_rewrite_rev(RevPurpose::Revert),
            "git.reset" => self.git_rewrite_rev(RevPurpose::Reset),
            "git.undo_last_commit" => self.git_run(
                GitCmd::Pushed("HEAD~1".into()),
                GitAfter::Rewrite(Rewrite::Undo),
            ),
            _ => return false,
        }
        true
    }

    fn git_pick_rebase(&mut self) {
        self.git.pick = Some(GitPickPurpose::Rebase);
        self.git_run(GitCmd::Branches, GitAfter::None);
    }

    /// 枠で選んだ rebase の先。push 済みのコミットを書き換えるかを先に確かめる。
    pub(crate) fn git_rebase_onto(&mut self, onto: String) {
        self.git_run(
            GitCmd::Pushed(onto.clone()),
            GitAfter::Rewrite(Rewrite::Rebase(onto)),
        );
    }

    /// 対話の rebase の元の既定 (upstream があればそれ、なければ 3 つ前)。
    fn git_default_base(&self) -> String {
        let upstream = self
            .git
            .info
            .as_ref()
            .and_then(|i| i.ahead_behind)
            .is_some();
        if upstream { "@{upstream}" } else { "HEAD~3" }.to_string()
    }

    fn git_rev_ask(&mut self, purpose: RevPurpose, initial: String) {
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitRevision(purpose),
            vec![Field::new("input-revision", initial)],
        ));
    }

    /// 履歴の行ならそのコミット、ほかは入力欄で尋ねる。
    fn git_rewrite_rev(&mut self, purpose: RevPurpose) {
        match self.git_log_row() {
            Some(h) => self.git_rewrite_run(purpose, h),
            None => self.git_rev_ask(purpose, String::new()),
        }
    }

    /// 入力欄で入れた版 (`gitlog` から)。
    pub(crate) fn git_rewrite_input(&mut self, purpose: RevPurpose, rev: String) {
        debug_assert!(valid_rev(&rev));
        self.input = None;
        self.git_rewrite_run(purpose, rev);
    }

    fn git_rewrite_run(&mut self, purpose: RevPurpose, rev: String) {
        match purpose {
            RevPurpose::CherryPick => self.git_guarded(GitCmd::CherryPick(rev)),
            RevPurpose::Revert => self.git_guarded(GitCmd::Revert(rev)),
            RevPurpose::Reset => self.git_run(
                GitCmd::Pushed(rev.clone()),
                GitAfter::Rewrite(Rewrite::Reset(rev)),
            ),
            RevPurpose::RebaseBase => self.git_run(GitCmd::RebaseTodo(rev), GitAfter::None),
            _ => {}
        }
    }

    /// push 済みかが分かった後 (確認の枠を出すか、そのまま動かす。ADR-0075)。
    pub(crate) fn git_rewrite_pushed(&mut self, plan: Rewrite, pushed: bool) {
        match plan {
            Rewrite::Rebase(onto) => {
                let cmd = GitCmd::Rebase(onto.clone());
                if pushed {
                    self.git_ask(
                        Message::new("confirm-git-rebase-pushed").arg("name", sanitize(&onto)),
                        Vec::new(),
                        vec![
                            (
                                "choice-git-rebase",
                                ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                            ),
                            ("choice-cancel", ConfirmAction::Cancel),
                        ],
                    );
                } else {
                    self.git_guarded(cmd);
                }
            }
            Rewrite::Reset(rev) => {
                let short: String = rev.chars().take(12).collect();
                let mut details = Vec::new();
                if pushed {
                    details.push(self.label_or("git-rewrite-pushed-detail", "force push needed"));
                }
                details.push(self.label_or("git-reset-modes-detail", "soft / mixed / hard"));
                let choice =
                    |mode| ConfirmAction::Git(Box::new(GitConfirm::Reset(mode, rev.clone())));
                self.git_ask(
                    Message::new("confirm-git-reset").arg("rev", sanitize(&short)),
                    details,
                    vec![
                        ("choice-git-reset-soft", choice(GitResetMode::Soft)),
                        ("choice-git-reset-mixed", choice(GitResetMode::Mixed)),
                        ("choice-git-reset-hard", choice(GitResetMode::Hard)),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                );
            }
            Rewrite::Undo => {
                let cmd = GitCmd::Reset {
                    mode: GitResetMode::Soft,
                    rev: "HEAD~1".into(),
                    history: None,
                };
                if pushed {
                    self.git_ask(
                        Message::new("confirm-git-undo-pushed"),
                        Vec::new(),
                        vec![
                            (
                                "choice-git-undo",
                                ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                            ),
                            ("choice-cancel", ConfirmAction::Cancel),
                        ],
                    );
                } else {
                    self.git_run(cmd, GitAfter::None);
                }
            }
        }
    }

    /// 確認の枠で reset のやり方を選んだ。`--hard` は捨てる変更をローカルの履歴に写す。
    pub(crate) fn git_reset_chosen(&mut self, mode: GitResetMode, rev: String) {
        let history = if mode == GitResetMode::Hard {
            self.git_history_limits()
        } else {
            None
        };
        self.git_guarded(GitCmd::Reset { mode, rev, history });
    }

    // ---- 対話の rebase ----

    /// 予定の一覧の文書を開く (文脈 `rebase_todo`。04 §10.7.6)。
    pub(crate) fn git_todo_open(&mut self, base: String, list: Vec<GitTodo>, pushed: bool) {
        if list.is_empty() {
            self.info("notice-git-rebase-nothing");
            return;
        }
        let existing = self
            .docs
            .values()
            .find(|d| matches!(d.role, DocRole::RebaseTodo(_)))
            .map(|d| d.id);
        let doc = self.git_tab(existing);
        let guide = self.label_or(
            "git-rebase-todo-guide",
            "Ctrl+Enter / Ctrl+D: start rebase. Words: pick reword edit squash fixup drop",
        );
        let words = self.label_or(
            "git-rebase-todo-words",
            "pick=use, reword=edit message, edit=stop, squash=meld, fixup=meld (drop message), drop=remove",
        );
        let mut body = format!("# {guide}\n# {words}\n");
        if pushed {
            let w = self.label_or("git-rewrite-pushed-detail", "force push needed");
            body.push_str(&format!("# {w}\n"));
        }
        for t in &list {
            body.push_str(&format!("pick {} {}\n", t.hash, sanitize(&t.subject)));
        }
        let title = Message::new("git-rebase-todo-title").arg("base", sanitize(&base));
        if let Some(d) = self.docs.get_mut(&doc) {
            d.role = DocRole::RebaseTodo(Box::new(RebaseTodo {
                base,
                hashes: list.into_iter().map(|t| t.hash).collect(),
                pushed,
            }));
            d.title = Some(title);
            d.eol = evo_text::Eol::Lf;
            d.set_text(evo_text::Text::from_str(&body));
        }
        let first = body
            .lines()
            .take_while(|l| l.starts_with('#'))
            .map(|l| l.len() + 1)
            .sum();
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            v.selection = Selection::point(first);
        }
        self.notice_info(Message::new("notice-git-rebase-todo-hint"));
        self.redraw = true;
    }

    /// 予定の文書の中か。
    pub(crate) fn git_todo_context(&self) -> Option<Context> {
        matches!(self.cur_doc().role, DocRole::RebaseTodo(_)).then_some(Context::RebaseTodo)
    }

    /// `git.rebase_todo_confirm`。予定の文書の本文で対話の rebase を始める。
    fn git_todo_confirm(&mut self) {
        let doc = self.cur_view().doc;
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        let DocRole::RebaseTodo(t) = &d.role else {
            self.info("notice-git-not-rebase-todo");
            return;
        };
        let t = (**t).clone();
        let text = d.text.to_string_lossless().replace("\r\n", "\n");
        let (todo, reword) = match parse_todo(&text, &t.hashes) {
            TodoParse::Ok(todo, reword) => (todo, reword),
            TodoParse::Empty => {
                self.info("notice-git-rebase-todo-empty");
                return;
            }
            TodoParse::SquashFirst => {
                self.info("notice-git-rebase-squash-first");
                return;
            }
            TodoParse::BadLine(n) => {
                self.notify(Notice::warning(
                    Message::new("notice-git-rebase-bad-line").arg("line", n.to_string()),
                ));
                return;
            }
        };
        self.git.reword = reword;
        self.git.todo_doc = Some(doc);
        let cmd = GitCmd::RebaseInteractive { base: t.base, todo };
        if t.pushed {
            self.git_ask(
                Message::new("confirm-git-rebase-interactive-pushed"),
                Vec::new(),
                vec![
                    (
                        "choice-git-rebase",
                        ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                    ),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            );
        } else {
            self.git_guarded(cmd);
        }
    }

    /// 対話の rebase を始めたら、予定の文書を閉じる。
    pub(crate) fn git_todo_close(&mut self) {
        if let Some(doc) = self.git.todo_doc.take() {
            self.close_doc_views(doc);
        }
    }

    fn close_doc_views(&mut self, doc: DocId) {
        let vids: Vec<_> = self
            .views
            .values()
            .filter(|v| v.doc == doc)
            .map(|v| v.id)
            .collect();
        for v in vids {
            self.close_view(v);
        }
    }

    /// rebase が止まった所を確かめる (`reword` ならメッセージの文書を開く)。
    pub(crate) fn git_rebase_check(&mut self, started: bool) {
        self.git_run(GitCmd::RebaseStop, GitAfter::RebaseStop(started));
    }

    /// rebase が止まった所が分かった。
    pub(crate) fn git_rebase_stopped(
        &mut self,
        stop: Option<(String, String)>,
        message: String,
        started: bool,
    ) {
        let Some((word, hash)) = stop else {
            // 終わった
            self.git.reword.clear();
            if started || self.git.reword_done {
                self.info("notice-git-rebased");
            }
            self.git.reword_done = false;
            return;
        };
        let pos = self
            .git
            .reword
            .iter()
            .position(|k| k.starts_with(&hash) || hash.starts_with(k.as_str()));
        if word == "edit"
            && let Some(i) = pos
        {
            self.git.reword.remove(i);
            // メッセージを直したら、amend して続ける (04 §10.7.6)
            self.git_commit_doc(Some(message), true);
            self.git.reword_doc = self.git.amend_doc;
            self.info("notice-git-reword");
            return;
        }
        if word == "edit" {
            self.info("notice-git-rebase-edit");
        }
    }

    /// コミットが終わった (`reword` の文書なら rebase を続ける)。
    pub(crate) fn git_reword_committed(&mut self, doc: DocId) {
        if self.git.reword_doc == Some(doc) {
            self.git.reword_doc = None;
            self.git.reword_done = true;
            self.git_guarded(GitCmd::Continue(GitOperation::Rebase(0, 0)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hs() -> Vec<String> {
        vec!["aaa1111".into(), "bbb2222".into(), "ccc3333".into()]
    }

    #[test]
    fn todo_ok() {
        let t = "# guide\npick aaa1111 one\nr bbb2222 two\n\nf ccc3333 three\n";
        assert_eq!(
            parse_todo(t, &hs()),
            TodoParse::Ok(
                "pick aaa1111 one\nedit bbb2222 two\nfixup ccc3333 three\n".into(),
                vec!["bbb2222".into()]
            )
        );
    }

    #[test]
    fn todo_errors() {
        assert_eq!(parse_todo("# only\n", &hs()), TodoParse::Empty);
        assert_eq!(parse_todo("pick zzz x\n", &hs()), TodoParse::BadLine(1));
        assert_eq!(parse_todo("exec aaa1111\n", &hs()), TodoParse::BadLine(1));
        assert_eq!(
            parse_todo("drop aaa1111 a\nsquash bbb2222 b\n", &hs()),
            TodoParse::SquashFirst
        );
        // 順を変えてもよい
        assert!(matches!(
            parse_todo("pick ccc3333\npick aaa1111\n", &hs()),
            TodoParse::Ok(..)
        ));
    }
}

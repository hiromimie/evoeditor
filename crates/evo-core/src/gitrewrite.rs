//! v0.6.3 履歴を書き換える Git の操作 (04 §10.7.6、ADR-0082)。
//!
//! rebase (対話の rebase も)、cherry-pick、revert、reset、直前のコミットを取り消す。

use crate::commands::Context;
use crate::core::{Core, Env};
use crate::document::DocRole;
use crate::gitlog::{RevPurpose, valid_rev};
use crate::gitops::{GitAfter, GitConfirm, GitPickPurpose};
use crate::jobs::DocId;
use crate::jobs::{GitCmd, GitResetMode, GitTodo, SyntaxSpan};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, Field, InputPurpose, InputState};
use evo_text::Selection;
use evo_ui::InputKind;
use evo_ui::Message;

/// 対話の rebase の予定の言葉 (git の言葉。04 §10.7.6、ADR-0083)。
pub(crate) const TODO_WORDS: &[&str] = &["pick", "reword", "edit", "squash", "fixup", "drop"];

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

/// 予定の1行 (v0.6.4)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TodoEntry {
    /// git の言葉
    pub word: &'static str,
    /// 短いハッシュ
    pub hash: String,
    /// 件名
    pub subject: String,
    /// reword で直した件名
    pub message: Option<String>,
}

/// 対話の rebase の予定の一覧 (v0.6.4 から一覧の形。ADR-0083)。
#[derive(Debug, Clone)]
pub(crate) struct RebaseTodo {
    /// 元 (この後のコミットを並べ直す)
    pub base: String,
    /// 予定 (古い順)
    pub entries: Vec<TodoEntry>,
    /// push 済みのコミットを含むか
    pub pushed: bool,
    /// 戻すための前の状態
    pub undo: Vec<Vec<TodoEntry>>,
}

/// 画面の桁数のおおよそ (全角は2桁)。
fn cols(s: &str) -> usize {
    s.chars()
        .map(|c| if c as u32 >= 0x1100 { 2 } else { 1 })
        .sum()
}

/// 見せる版の名前 (40桁のハッシュは短くする)。
fn short_rev(s: &str) -> String {
    if s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        s[..7].to_string()
    } else {
        sanitize(s)
    }
}

/// 一覧の見出しの行の数 (キーの案内と見出し)。
const TODO_HEAD: usize = 2;

/// 予定を始められないわけ。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TodoError {
    /// 全部外した
    Empty,
    /// 最初が squash か fixup
    SquashFirst,
}

/// 予定を git の形にする。`reword` は `edit` にして、止まったところで evoeditor が件名を直す
/// (04 §10.7.6)。返すのは予定と、件名を直すコミット。
pub(crate) fn build_todo(
    entries: &[TodoEntry],
) -> Result<(String, Vec<(String, String)>), TodoError> {
    let mut out = String::new();
    let mut reword = Vec::new();
    for e in entries.iter().filter(|e| e.word != "drop") {
        if out.is_empty() && matches!(e.word, "squash" | "fixup") {
            return Err(TodoError::SquashFirst);
        }
        let word = match (e.word, &e.message) {
            ("reword", Some(m)) => {
                reword.push((e.hash.clone(), m.clone()));
                "edit"
            }
            // 件名を入れずに reword にはしない (R で必ず尋ねる) が、念のため pick にする
            ("reword", None) => "pick",
            (w, _) => w,
        };
        out.push_str(&format!("{word} {} {}\n", e.hash, e.subject));
    }
    if out.is_empty() {
        return Err(TodoError::Empty);
    }
    Ok((out, reword))
}

/// 予定を実行したあとのコミットの数。
pub(crate) fn todo_result_count(entries: &[TodoEntry]) -> usize {
    entries
        .iter()
        .filter(|e| !matches!(e.word, "drop" | "squash" | "fixup"))
        .count()
}

impl Core {
    /// v0.6.3 の Git のコマンド。扱ったら真。
    pub(crate) fn git_rewrite_command(&mut self, id: &str, env: &Env<'_>) -> bool {
        match id {
            "git.rebase" => self.git_pick_rebase(),
            "git.rebase_interactive" => match self.git_log_row() {
                Some(h) => self.git_run(GitCmd::RebaseTodo(h), GitAfter::None),
                None => self.git_rev_ask(RevPurpose::RebaseBase, self.git_default_base()),
            },
            "git.rebase_todo_confirm" => self.git_todo_confirm(),
            "git.todo_pick" => self.git_todo_set("pick"),
            "git.todo_reword" => self.git_todo_set("reword"),
            "git.todo_edit" => self.git_todo_set("edit"),
            "git.todo_squash" => self.git_todo_set("squash"),
            "git.todo_fixup" => self.git_todo_set("fixup"),
            "git.todo_drop" => self.git_todo_set("drop"),
            "git.todo_cycle" => self.git_todo_cycle(),
            "git.todo_move_up" => self.git_todo_move(true),
            "git.todo_move_down" => self.git_todo_move(false),
            "git.todo_undo" => self.git_todo_undo(),
            "git.todo_show" => self.git_todo_show(),
            "git.todo_cancel" => self.git_todo_cancel(),
            "git.cherry_pick" => self.git_rewrite_rev(RevPurpose::CherryPick),
            "git.revert" => self.git_rewrite_rev(RevPurpose::Revert),
            "git.reset" => self.git_rewrite_rev(RevPurpose::Reset),
            "git.undo_last_commit" => self.git_run(
                GitCmd::Pushed("HEAD~1".into()),
                GitAfter::Rewrite(Rewrite::Undo),
            ),
            _ => return self.git_more_command(id, env),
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

    // ---- 対話の rebase (予定の一覧。ADR-0083) ----

    /// 予定の一覧を開く (文脈 `rebase_todo`。04 §10.7.6)。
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
        let entries = list
            .into_iter()
            .map(|t| TodoEntry {
                word: "pick",
                hash: t.hash,
                subject: t.subject,
                message: None,
            })
            .collect();
        if let Some(d) = self.docs.get_mut(&doc) {
            d.role = DocRole::RebaseTodo(Box::new(RebaseTodo {
                base,
                entries,
                pushed,
                undo: Vec::new(),
            }));
            d.eol = evo_text::Eol::Lf;
        }
        self.git_todo_render(doc, Some(0));
        self.notice_info(Message::new("notice-git-rebase-todo-hint"));
    }

    /// 予定の一覧を描き直す。`row` を渡したらその行にカーソルを置く。
    fn git_todo_render(&mut self, doc: DocId, row: Option<usize>) {
        let Some(DocRole::RebaseTodo(t)) = self.docs.get(&doc).map(|d| &d.role) else {
            return;
        };
        let t = (**t).clone();
        let labels: Vec<String> = TODO_WORDS
            .iter()
            .map(|w| self.label_or(&format!("git-todo-{w}"), w))
            .collect();
        let label = |w: &str| {
            let i = TODO_WORDS.iter().position(|x| *x == w).unwrap_or(0);
            labels[i].clone()
        };
        let width = labels.iter().map(|l| cols(l)).max().unwrap_or(0);
        let mut out = format!("{}\n", self.git_list_hint(Context::RebaseTodo));
        // 見出しの文言は %base% %from% %to% を埋める (一覧の本文は Core が作るため)
        let heading = self
            .label_or(
                "git-todo-heading",
                "Rebase plan (after %base%): %from% → %to% commits",
            )
            .replace("%base%", &short_rev(&t.base))
            .replace("%from%", &t.entries.len().to_string())
            .replace("%to%", &todo_result_count(&t.entries).to_string());
        out.push_str(&heading);
        if t.pushed {
            out.push_str("  ");
            out.push_str(&self.label_or("git-todo-pushed", "(includes pushed commits)"));
        }
        out.push('\n');
        let mut spans = Vec::new();
        let mut span = |out: &str, start: usize, name: &'static str| {
            if out.len() > start {
                spans.push(SyntaxSpan {
                    range: start..out.len(),
                    name: std::sync::Arc::from(name),
                });
            }
        };
        for e in &t.entries {
            let line_start = out.len();
            let joined = matches!(e.word, "squash" | "fixup");
            out.push_str(if joined { "  └ " } else { "  " });
            let l = label(e.word);
            let start = out.len();
            out.push_str(&l);
            span(&out, start, "keyword");
            let pad = width.saturating_sub(cols(&l)) + if joined { 0 } else { 2 };
            out.push_str(&" ".repeat(pad + 2));
            let start = out.len();
            out.push_str(&e.hash);
            span(&out, start, "number");
            out.push_str("  ");
            out.push_str(&sanitize(&e.subject));
            if let Some(m) = &e.message {
                let start = out.len();
                out.push_str(&format!("  → 「{}」", sanitize(m)));
                span(&out, start, "string");
            }
            if e.word == "drop" {
                span(&out, line_start, "comment");
            }
            out.push('\n');
        }
        let title = Message::new("git-rebase-todo-title").arg("base", short_rev(&t.base));
        if let Some(d) = self.docs.get_mut(&doc) {
            d.title = Some(title);
            d.set_text(evo_text::Text::from_str(&out));
            d.version += 1;
            d.read_only = Some(crate::document::ReadOnly::GitList);
            d.syntax.spans = spans;
        }
        if let Some(r) = row {
            let line = TODO_HEAD + r.min(t.entries.len().saturating_sub(1));
            if let Some(d) = self.docs.get(&doc) {
                let p = d.text.line_start(line);
                for v in self.views.values_mut().filter(|v| v.doc == doc) {
                    v.selection = Selection::point(p);
                }
            }
        }
        self.redraw = true;
    }

    /// 予定の一覧の中か。
    pub(crate) fn git_todo_context(&self) -> Option<Context> {
        matches!(self.cur_doc().role, DocRole::RebaseTodo(_)).then_some(Context::RebaseTodo)
    }

    /// カーソルのある予定の行 (見出しなら `None`)。
    fn git_todo_row(&self) -> Option<usize> {
        let d = self.cur_doc();
        let DocRole::RebaseTodo(t) = &d.role else {
            return None;
        };
        let line = d.text.line_of(self.cur_view().selection.primary().head);
        line.checked_sub(TODO_HEAD).filter(|r| *r < t.entries.len())
    }

    /// 予定を変える (前の状態を戻せるように覚える)。
    fn git_todo_change(&mut self, f: impl FnOnce(&mut Vec<TodoEntry>) -> usize) {
        let doc = self.cur_view().doc;
        let Some(DocRole::RebaseTodo(t)) = self.docs.get_mut(&doc).map(|d| &mut d.role) else {
            return;
        };
        let before = t.entries.clone();
        let row = f(&mut t.entries);
        if t.entries != before {
            t.undo.push(before);
        }
        self.git_todo_render(doc, Some(row));
    }

    /// 文字のキーで言葉を変える (`git.todo_pick` など)。
    fn git_todo_set(&mut self, word: &'static str) {
        let Some(row) = self.git_todo_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        if word == "reword" {
            let subject = self.git_todo_entries()[row]
                .message
                .clone()
                .unwrap_or_else(|| self.git_todo_entries()[row].subject.clone());
            self.open_input(InputState::new(
                InputKind::Name,
                InputPurpose::GitTodoReword(row),
                vec![Field::new("input-commit-subject", subject)],
            ));
            return;
        }
        if self.git_todo_first(row) && matches!(word, "squash" | "fixup") {
            self.info("notice-git-rebase-squash-first");
            return;
        }
        self.git_todo_change(|es| {
            es[row].word = word;
            if word != "reword" {
                es[row].message = None;
            }
            row
        });
    }

    /// 予定の行が、使う行のうち最初か (squash や fixup にできない)。
    fn git_todo_first(&self, row: usize) -> bool {
        !self.git_todo_entries()[..row]
            .iter()
            .any(|e| e.word != "drop")
    }

    fn git_todo_entries(&self) -> Vec<TodoEntry> {
        match &self.cur_doc().role {
            DocRole::RebaseTodo(t) => t.entries.clone(),
            _ => Vec::new(),
        }
    }

    /// reword の件名を入れた。
    pub(crate) fn git_todo_reword_accept(&mut self, row: usize, text: &str) {
        let text = text.trim().to_string();
        if text.is_empty() {
            self.info("notice-git-todo-subject-empty");
            return;
        }
        self.input = None;
        self.git_todo_change(|es| {
            if let Some(e) = es.get_mut(row) {
                e.word = "reword";
                e.message = Some(text);
            }
            row
        });
    }

    /// Space: 言葉を順に切り替える (reword は件名を尋ねるので飛ばす)。
    fn git_todo_cycle(&mut self) {
        let Some(row) = self.git_todo_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        let first = self.git_todo_first(row);
        let cur = self.git_todo_entries()[row].word;
        let order: &[&'static str] = if first {
            &["pick", "edit", "drop"]
        } else {
            &["pick", "squash", "fixup", "edit", "drop"]
        };
        let i = order.iter().position(|w| *w == cur);
        let next = order[i.map_or(0, |i| (i + 1) % order.len())];
        self.git_todo_change(|es| {
            es[row].word = next;
            es[row].message = None;
            row
        });
    }

    /// 行を上か下へ動かす。
    fn git_todo_move(&mut self, up: bool) {
        let Some(row) = self.git_todo_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        let n = self.git_todo_entries().len();
        let to = if up {
            row.checked_sub(1)
        } else {
            Some(row + 1).filter(|r| *r < n)
        };
        let Some(to) = to else {
            return;
        };
        self.git_todo_change(|es| {
            es.swap(row, to);
            to
        });
        // 動かした結果、最初の行が squash や fixup になったら知らせる (始める前にも断る)
        let es = self.git_todo_entries();
        if es
            .iter()
            .find(|e| e.word != "drop")
            .is_some_and(|e| matches!(e.word, "squash" | "fixup"))
        {
            self.info("notice-git-rebase-squash-first");
        }
    }

    /// Ctrl+Z: 1つ前の予定に戻す。
    fn git_todo_undo(&mut self) {
        let doc = self.cur_view().doc;
        let row = self.git_todo_row();
        let Some(DocRole::RebaseTodo(t)) = self.docs.get_mut(&doc).map(|d| &mut d.role) else {
            return;
        };
        let Some(prev) = t.undo.pop() else {
            self.info("notice-git-todo-nothing-to-undo");
            return;
        };
        t.entries = prev;
        self.git_todo_render(doc, row);
    }

    /// Enter: その行のコミットの中身を開く。
    fn git_todo_show(&mut self) {
        let Some(row) = self.git_todo_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        let rev = self.git_todo_entries()[row].hash.clone();
        self.git_list_open(crate::gitops::GitListKind::Commit { rev, parent: None });
    }

    /// Esc: 予定の一覧を閉じる (何も変えない)。
    fn git_todo_cancel(&mut self) {
        let doc = self.cur_view().doc;
        self.close_doc_views(doc);
        self.info("notice-git-todo-cancelled");
    }

    /// `git.rebase_todo_confirm`。結果を見せて確かめてから始める。
    fn git_todo_confirm(&mut self) {
        let doc = self.cur_view().doc;
        let Some(DocRole::RebaseTodo(t)) = self.docs.get(&doc).map(|d| &d.role) else {
            self.info("notice-git-not-rebase-todo");
            return;
        };
        let t = (**t).clone();
        let (todo, reword) = match build_todo(&t.entries) {
            Ok(v) => v,
            Err(TodoError::Empty) => {
                self.info("notice-git-rebase-todo-empty");
                return;
            }
            Err(TodoError::SquashFirst) => {
                self.info("notice-git-rebase-squash-first");
                return;
            }
        };
        self.git.reword = reword;
        self.git.todo_doc = Some(doc);
        let cmd = GitCmd::RebaseInteractive { base: t.base, todo };
        let mut details = Vec::new();
        if t.pushed {
            details.push(self.label_or("git-rewrite-pushed-detail", "force push needed"));
        }
        self.git_ask(
            Message::new("confirm-git-rebase-todo")
                .arg("from", t.entries.len().to_string())
                .arg("to", todo_result_count(&t.entries).to_string()),
            details,
            vec![
                (
                    "choice-git-rebase",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    /// 対話の rebase を始めたら、予定の一覧を閉じる。
    pub(crate) fn git_todo_close(&mut self) {
        if let Some(doc) = self.git.todo_doc.take() {
            self.close_doc_views(doc);
        }
    }

    pub(crate) fn close_doc_views(&mut self, doc: DocId) {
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
    pub(crate) fn git_rebase_stopped(&mut self, stop: Option<(String, String)>, started: bool) {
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
            .position(|(k, _)| k.starts_with(&hash) || hash.starts_with(k.as_str()));
        if word == "edit"
            && let Some(i) = pos
        {
            // 件名を直して、自動で続ける (ADR-0083)
            let (_, subject) = self.git.reword.remove(i);
            self.git.reword_done = true;
            self.git_run(GitCmd::RewordContinue(subject), GitAfter::None);
            return;
        }
        if word == "edit" {
            self.info("notice-git-rebase-edit");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(word: &'static str, hash: &str) -> TodoEntry {
        TodoEntry {
            word,
            hash: hash.into(),
            subject: format!("s-{hash}"),
            message: None,
        }
    }

    #[test]
    fn build_ok() {
        let mut r = e("reword", "bbb");
        r.message = Some("new".into());
        let es = vec![e("drop", "zzz"), e("pick", "aaa"), r, e("fixup", "ccc")];
        assert_eq!(
            build_todo(&es),
            Ok((
                "pick aaa s-aaa\nedit bbb s-bbb\nfixup ccc s-ccc\n".into(),
                vec![("bbb".into(), "new".into())]
            ))
        );
        assert_eq!(todo_result_count(&es), 2);
    }

    #[test]
    fn build_errors() {
        assert_eq!(build_todo(&[e("drop", "a")]), Err(TodoError::Empty));
        assert_eq!(
            build_todo(&[e("drop", "a"), e("squash", "b")]),
            Err(TodoError::SquashFirst)
        );
    }
}

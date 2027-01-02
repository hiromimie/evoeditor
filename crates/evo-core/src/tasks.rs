//! タスクの実行と、出力の行からの移動 (v0.6.16。04 §12、05 §2.16、ADR-0096)。
//!
//! 子プロセスを動かし、出力を文字に直して場所を探すのは、evo-app のジョブが行う。ここは、
//! 動かす前の確かめ、出力のタブ、移動を受け持つ。

use std::collections::BTreeMap;
use std::ops::Bound;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use evo_text::{ChangeSet, Edit, Eol, Origin, Selection, Text};
use evo_ui::{InputKind, Message, Notice, PaletteItem, StatusItem, Value};

use crate::commands::Context;
use crate::core::{Core, Env, JobPurpose};
use crate::document::{DocRole, Document, ReadOnly};
use crate::filter::{FilterRun, ShellCommand};
use crate::fold::{fold, fuzzy_match};
use crate::jobs::{DocId, JobId, JobKind, ServiceEffect};
use crate::locate::Target;
use crate::paths::{relative, within};
use crate::picks::Pick;
use crate::sanitize::sanitize;
use crate::trust::TrustWait;
use crate::ui::{ConfirmAction, ConfirmState, Field, InputPurpose, InputState};

/// 出力のタブで持つ本文の上限 (バイト)。
const OUTPUT_CAP: usize = crate::LARGE_FILE_BYTES;
/// 出力のタブの、頭の行の数 (キーの案内、動かしたコマンド)。
const HEAD: usize = 2;

/// フォルダの設定の `tasks.toml` がないときに出す例。
const TASKS_EXAMPLE: &str = "\
# このフォルダで動かすタスク / Tasks for this folder
# Ctrl+K Shift+R で選んで動かす / Press Ctrl+K Shift+R to pick one and run it

[[task]]
name = \"test\"
command = \"echo hello\"
# cwd = \"sub/folder\"   # 省くと、このフォルダ / Defaults to this folder
";

/// 動かすタスク。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSpec {
    /// 名前
    pub name: String,
    /// シェルに渡すコマンド
    pub shell: ShellCommand,
    /// 開いているフォルダ (信頼を確かめ、相対のパスを探す)
    pub root: PathBuf,
}

/// タスクの一覧の1つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskItem {
    /// 名前
    pub name: String,
    /// コマンド
    pub command: String,
    /// 動かすフォルダ
    pub dir: PathBuf,
    /// 出どころ (ファイルの名前)
    pub source: String,
}

/// 出力の一部。
#[derive(Debug, Clone, Default)]
pub struct TaskChunk {
    /// 終わった行 (どれも `\n` で終わる)
    pub text: String,
    /// まだ終わっていない行。次の `TaskChunk` で置き換わる
    pub tail: String,
    /// 場所のある行 (`text` の中の行の番号と、移る先)
    pub targets: Vec<(usize, Target)>,
    /// 出力の側が、まだ受け取られていない数を数えるための印。受け取ったら捨てる
    pub ticket: Arc<()>,
}

/// タスクが終わった。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskEnd {
    /// 終了コード (シグナルで終わったなら `None`)
    pub code: Option<i32>,
    /// 止めた
    pub stopped: bool,
    /// 動かせなかったわけ (OS の文)
    pub error: Option<String>,
    /// かかった時間
    pub elapsed: Duration,
}

/// 動いているタスク。
#[derive(Debug, Clone)]
struct Running {
    job: JobId,
    spec: TaskSpec,
    /// 止めるように言った
    stopping: bool,
}

/// タスクの状態。
#[derive(Debug, Default)]
pub(crate) struct TaskState {
    running: Option<Running>,
    /// 動いている外部コマンド (04 §2.6)
    pub filter: Option<FilterRun>,
    /// 最後に動かしたもの
    last: Option<TaskSpec>,
    /// 今のタスクが止まったら動かすもの
    next: Option<TaskSpec>,
    /// 保存が終わったら動かすもの
    pending: Option<TaskSpec>,
    /// 一覧を集めているジョブと、名前で動かすときの名前
    listing: Option<(JobId, Option<String>)>,
    /// 一覧と、集めたときのフォルダ
    list: Vec<TaskItem>,
    root: PathBuf,
    /// 出力のタブ
    doc: Option<DocId>,
    /// 止まったら終了する
    quit_after: bool,
    /// 打ったコマンドの履歴 (新しい順。起動をまたいでは残さない)
    pub commands: Vec<String>,
}

/// 出力のタブのデータ。
#[derive(Debug, Clone)]
pub(crate) struct TaskOutput {
    pub root: PathBuf,
    /// 場所のある行 (出力の頭からの通し番号)
    targets: BTreeMap<u64, Target>,
    /// 届いた行の数
    lines: u64,
    /// 上限を超えて捨てた行の数
    dropped: u64,
    /// 終わっていない行の始まり (バイト)
    tail: usize,
    /// 最後に移った行
    at: Option<u64>,
}

impl TaskOutput {
    fn row(&self, n: u64) -> usize {
        HEAD + usize::try_from(n.saturating_sub(self.dropped)).unwrap_or(0)
    }

    fn number(&self, row: usize) -> Option<u64> {
        Some(row.checked_sub(HEAD)? as u64 + self.dropped)
    }
}

/// 確認で選んだこと。
#[derive(Debug, Clone)]
pub(crate) enum TaskConfirm {
    /// 今のタスクを止めて動かす
    StopThen(TaskSpec),
    /// 保存して動かす
    SaveThen(TaskSpec),
    /// 保存せずに動かす
    Run(TaskSpec),
    /// 止めて終了する
    Quit,
}

/// 枠に並べる行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    /// 一覧の番号
    Item(usize),
    /// 一覧にない、最後に動かしたもの
    Last,
    /// コマンドを打って動かす
    Command,
}

impl Core {
    // ---- 選ぶ ----

    /// `task.run`。一覧を集めてから枠を出す。`name` があれば、その名前のものを動かす。
    pub(crate) fn cmd_task_run(&mut self, args: &Value) {
        let Some(root) = self.work_root() else {
            self.info("notice-task-no-folder");
            return;
        };
        let name = args.get("name").and_then(Value::as_str).map(str::to_owned);
        self.tasks.root = root.clone();
        let doc = self.main_id();
        let job = self.start_job(doc, JobKind::ListTasks { root }, JobPurpose::ListTasks);
        self.tasks.listing = Some((job, name));
    }

    /// 一覧が集まった。
    pub(crate) fn tasks_listed(&mut self, job: JobId, list: Vec<TaskItem>, warnings: Vec<Message>) {
        let Some((_, name)) = self.tasks.listing.take_if(|(j, _)| *j == job) else {
            return;
        };
        self.tasks.list = list;
        for w in warnings {
            self.warn(w);
        }
        let Some(name) = name else {
            self.open_pick(Pick::Tasks, 0);
            return;
        };
        match self.tasks.list.iter().find(|t| t.name == name).cloned() {
            Some(t) => {
                let spec = self.spec_of(t);
                self.task_request(spec);
            }
            None => self.warn(Message::new("notice-task-unknown").arg("name", sanitize(&name))),
        }
    }

    fn spec_of(&self, t: TaskItem) -> TaskSpec {
        TaskSpec {
            name: t.name,
            shell: ShellCommand {
                command: t.command,
                dir: t.dir,
                file: self.main().path.clone(),
            },
            root: self.tasks.root.clone(),
        }
    }

    /// 最後に動かしたものと同じか。
    fn is_last(&self, t: &TaskItem) -> bool {
        self.tasks
            .last
            .as_ref()
            .is_some_and(|l| l.shell.command == t.command && l.shell.dir == t.dir)
    }

    /// 枠の行 (絞り込んだ後) と、名前の一致した文字。
    fn task_rows(&self, query: &str) -> Vec<(Row, Vec<usize>)> {
        let mut rows: Vec<Row> = (0..self.tasks.list.len()).map(Row::Item).collect();
        match self.tasks.list.iter().position(|t| self.is_last(t)) {
            Some(i) => rows[..=i].rotate_right(1),
            None => {
                let here = |l: &TaskSpec| l.root == self.tasks.root;
                if self.tasks.last.as_ref().is_some_and(here) {
                    rows.insert(0, Row::Last);
                }
            }
        }
        let q: Vec<char> = fold(query.trim()).chars().filter(|c| *c != ' ').collect();
        let mut out: Vec<(Row, Vec<usize>)> = if q.is_empty() {
            rows.into_iter().map(|r| (r, Vec::new())).collect()
        } else {
            let mut found: Vec<(u32, usize, Row, Vec<usize>)> = rows
                .into_iter()
                .enumerate()
                .filter_map(|(i, r)| {
                    let (name, command) = self.task_row_text(r);
                    fuzzy_match(&q, &name)
                        .map(|(score, m)| (score, i, r, m))
                        .or_else(|| {
                            fuzzy_match(&q, &command)
                                .map(|(score, _)| (score + 1000, i, r, Vec::new()))
                        })
                })
                .collect();
            found.sort_by_key(|(score, i, ..)| (*score, *i));
            found.into_iter().map(|(_, _, r, m)| (r, m)).collect()
        };
        out.push((Row::Command, Vec::new()));
        out
    }

    /// 行の名前とコマンド。
    fn task_row_text(&self, r: Row) -> (String, String) {
        match (r, &self.tasks.last) {
            (Row::Item(i), _) => {
                let t = &self.tasks.list[i];
                (t.name.clone(), t.command.clone())
            }
            (Row::Last, Some(l)) => (l.name.clone(), l.shell.command.clone()),
            _ => (String::new(), String::new()),
        }
    }

    /// パレットの枠に渡す候補。
    pub(crate) fn task_items(&self, query: &str) -> Vec<PaletteItem> {
        self.task_rows(query)
            .into_iter()
            .map(|(row, matched)| {
                let (name, command) = self.task_row_text(row);
                let (label, folder) = match row {
                    Row::Command => (Message::new("task-type-command"), String::new()),
                    _ => {
                        let source = match row {
                            Row::Item(i) => self.tasks.list[i].source.clone(),
                            _ => String::new(),
                        };
                        // 名前とコマンドが同じなら、二度は出さない
                        let shown = if command == name { "" } else { &command };
                        let sep = if shown.is_empty() || source.is_empty() {
                            ""
                        } else {
                            "  "
                        };
                        (
                            Message::new("finder-item").arg("name", sanitize(&name)),
                            sanitize(&format!("{shown}{sep}{source}")),
                        )
                    }
                };
                PaletteItem {
                    command: "task.run".into(),
                    label,
                    category: Message::new("finder-folder").arg("folder", folder),
                    key: None,
                    matched,
                    enabled: true,
                    ..Default::default()
                }
            })
            .collect()
    }

    /// 枠で選んだ。
    pub(crate) fn task_accept(&mut self, query: &str, selected: usize) {
        let rows = self.task_rows(query);
        match rows.get(selected.min(rows.len() - 1)).map(|(r, _)| *r) {
            Some(Row::Item(i)) => {
                let spec = self.spec_of(self.tasks.list[i].clone());
                self.task_request(spec);
            }
            Some(Row::Last) => self.cmd_task_rerun(),
            // 打った文字は、そのまま欄に移す
            Some(Row::Command) => self.ask_task_command(query.trim().to_owned()),
            None => {}
        }
    }

    /// `task.run_command`。引数がなければ欄を出す。
    pub(crate) fn cmd_task_command(&mut self, args: &Value) {
        match args.get("command").and_then(Value::as_str) {
            Some(c) => self.task_command_accept(c),
            None => self.ask_task_command(String::new()),
        }
    }

    fn ask_task_command(&mut self, text: String) {
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::TaskCommand,
            vec![Field::new("input-command", text)],
        ));
    }

    /// 打ったコマンドを動かす。
    pub(crate) fn task_command_accept(&mut self, command: &str) {
        let command = command.trim().to_owned();
        if command.is_empty() {
            return;
        }
        self.input = None;
        self.remember_command(&command);
        let Some(root) = self.command_dir() else {
            return;
        };
        self.task_request(TaskSpec {
            name: command.clone(),
            shell: ShellCommand {
                command,
                dir: root.clone(),
                file: self.main().path.clone(),
            },
            root,
        });
    }

    /// 打ったコマンドを履歴に入れる。
    pub(crate) fn remember_command(&mut self, command: &str) {
        crate::find::remember(&mut self.tasks.commands, command);
    }

    /// `task.rerun`。
    pub(crate) fn cmd_task_rerun(&mut self) {
        match self.tasks.last.clone() {
            Some(s) => self.task_request(s),
            None => self.info("notice-task-none-yet"),
        }
    }

    /// `task.edit`: フォルダの `tasks.toml` を開く。なければ例を入れる。
    pub(crate) fn cmd_task_edit(&mut self, env: &Env<'_>) {
        let Some(root) = self.work_root() else {
            self.info("notice-task-no-folder");
            return;
        };
        let path = root.join(crate::WORKSPACE_DIR).join("tasks.toml");
        self.request_open(path, None, false, env);
        if self.main().is_loading() {
            self.main_mut().template = Some(TASKS_EXAMPLE.into());
        }
    }

    // ---- 動かす前の確かめ ----

    /// 信頼を確かめてから動かす (06 §6.6)。
    fn task_request(&mut self, spec: TaskSpec) {
        // 自分で動かした操作なので、前に「信頼しない」を選んでいても、もう一度尋ねる
        self.trust_run_forget_decline(&spec.root);
        let root = spec.root.clone();
        if self.require_trust(&root, TrustWait::Task(Box::new(spec.clone()))) {
            self.task_trusted(spec);
        }
    }

    /// 信頼を確かめた: 前のタスクが動いていれば、どうするかを尋ねる。
    pub(crate) fn task_trusted(&mut self, spec: TaskSpec) {
        let Some(r) = &self.tasks.running else {
            self.task_check_unsaved(spec);
            return;
        };
        if r.stopping {
            // もう止めている
            self.tasks.next = Some(spec);
            return;
        }
        let name = sanitize(&r.spec.name);
        let c = ConfirmState::new(
            Message::new("confirm-task-running").arg("name", name),
            vec![
                (
                    "choice-task-stop-run",
                    ConfirmAction::Task(Box::new(TaskConfirm::StopThen(spec))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
        self.push_confirm(c);
    }

    /// `root` の下の、未保存の文書。
    fn unsaved_under(&self, root: &std::path::Path) -> Vec<(DocId, PathBuf)> {
        self.docs
            .values()
            .filter(|d| d.is_modified())
            .filter_map(|d| Some((d.id, d.path.clone()?)))
            .filter(|(_, p)| within(p, root))
            .collect()
    }

    /// 未保存の文書があれば尋ね、なければ動かす。
    fn task_check_unsaved(&mut self, spec: TaskSpec) {
        let unsaved = self.unsaved_under(&spec.root);
        if unsaved.is_empty() {
            self.task_run(spec);
            return;
        }
        let names = unsaved
            .iter()
            .map(|(_, p)| {
                let p = relative(p, &spec.root).unwrap_or_else(|| p.clone());
                sanitize(&p.to_string_lossy())
            })
            .collect();
        let act = |c| ConfirmAction::Task(Box::new(c));
        let c = ConfirmState::new(
            Message::new("confirm-task-unsaved"),
            vec![
                (
                    "choice-task-save-run",
                    act(TaskConfirm::SaveThen(spec.clone())),
                ),
                ("choice-task-run-anyway", act(TaskConfirm::Run(spec))),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
        self.push_confirm(c.details(names));
    }

    /// 確認で選んだ。
    pub(crate) fn task_confirmed(&mut self, c: TaskConfirm, env: &Env<'_>) {
        match c {
            TaskConfirm::StopThen(spec) => {
                if self.tasks.running.is_some() {
                    self.tasks.next = Some(spec);
                    self.task_stop_running();
                } else {
                    // 答える前に終わっていた
                    self.task_check_unsaved(spec);
                }
            }
            TaskConfirm::SaveThen(spec) => {
                let docs = self.unsaved_under(&spec.root);
                self.tasks.pending = Some(spec);
                for (id, _) in docs {
                    self.with_doc(id, |c| {
                        c.cmd_save(Some(crate::core::AfterSave::TaskPending), env);
                    });
                }
                self.task_pending_check();
            }
            TaskConfirm::Run(spec) => self.task_run(spec),
            TaskConfirm::Quit => {
                self.tasks.quit_after = true;
                self.task_stop_running();
                self.filter_stop();
                self.task_quit_check(env);
            }
        }
    }

    /// 保存が終わった: 待っているタスクがあり、未保存の文書がなくなっていれば動かす。
    pub(crate) fn task_pending_check(&mut self) {
        let Some(root) = self.tasks.pending.as_ref().map(|s| s.root.clone()) else {
            return;
        };
        let saving = self
            .docs
            .values()
            .any(|d| d.saving.is_some() && d.path.as_ref().is_some_and(|p| within(p, &root)));
        if !saving
            && self.unsaved_under(&root).is_empty()
            && let Some(spec) = self.tasks.pending.take()
        {
            self.task_run(spec);
        }
    }

    /// 保存に失敗した: 待っているタスクをやめる。
    pub(crate) fn task_pending_cancel(&mut self) {
        if self.tasks.pending.take().is_some() {
            self.info("notice-task-pending-cancelled");
        }
    }

    // ---- 動かす ----

    fn task_run(&mut self, spec: TaskSpec) {
        self.target = None;
        let existing = self.tasks.doc.filter(|d| self.docs.contains_key(d));
        let doc = self.git_tab(existing);
        self.tasks.doc = Some(doc);
        let head = format!(
            "{}\n> {}\n",
            self.git_list_hint(Context::TaskOutput),
            sanitize(&spec.shell.command)
        );
        let (entries, bytes) = (self.settings.undo_max_entries, self.settings.undo_max_bytes);
        if let Some(d) = self.docs.get_mut(&doc) {
            d.reset_text(Text::from_str(&head), entries, bytes);
            d.eol = Eol::Lf;
            d.role = DocRole::Task(Box::new(TaskOutput {
                root: spec.root.clone(),
                targets: BTreeMap::new(),
                lines: 0,
                dropped: 0,
                tail: head.len(),
                at: None,
            }));
            d.read_only = Some(ReadOnly::TaskOutput);
            d.title = Some(Message::new("task-output-title").arg("name", sanitize(&spec.name)));
        }
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            v.selection = Selection::point(head.len());
            v.scroll_line = 0;
            v.scroll_off = 0;
            v.scroll_col = 0;
        }
        self.tasks.last = Some(spec.clone());
        let job = self.start_job(
            doc,
            JobKind::RunTask(Box::new(spec.clone())),
            JobPurpose::Task,
        );
        self.tasks.running = Some(Running {
            job,
            spec,
            stopping: false,
        });
        self.redraw = true;
    }

    /// 出力が届いた。
    pub(crate) fn task_output(&mut self, job: JobId, chunk: TaskChunk, env: &Env<'_>) {
        if self.tasks.running.as_ref().is_some_and(|r| r.job == job) {
            self.task_append(&chunk, env);
        }
    }

    /// 出力のタブの終わりに足す。終わっていなかった行は置き換える。
    fn task_append(&mut self, chunk: &TaskChunk, env: &Env<'_>) {
        let Some(doc) = self.tasks.doc else {
            return;
        };
        let Some(d) = self.docs.get_mut(&doc) else {
            return; // タブを閉じた
        };
        let DocRole::Task(t) = &mut d.role else {
            return;
        };
        let (start, old) = (t.tail, d.text.len_bytes());
        let base = t.lines;
        for (i, target) in &chunk.targets {
            t.targets.insert(base + *i as u64, target.clone());
        }
        t.lines += chunk.text.matches('\n').count() as u64;
        t.tail += chunk.text.len();
        let new = format!("{}{}", chunk.text, chunk.tail);
        // 置き換える行の中に置いたカーソルは、その行の頭に寄せる (末尾に置いたものは付いていく)
        let at_end = Selection::point(old);
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            if v.selection != at_end {
                v.selection = v.selection.clamp(start);
            }
        }
        let cs = ChangeSet::from_edits(&d.text, Origin::External, [Edit::new(start..old, new)]);
        d.apply(&cs);
        self.with_doc(doc, |c| {
            c.follow_changed(doc, &cs, Some(old), env);
            c.task_trim(doc, env);
            c.follow_scroll(doc, env);
        });
        self.redraw = true;
    }

    /// 上限を超えたら、古い行から捨てる。頭の2行は残す。
    fn task_trim(&mut self, doc: DocId, env: &Env<'_>) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let DocRole::Task(t) = &mut d.role else {
            return;
        };
        let len = d.text.len_bytes();
        if len <= OUTPUT_CAP {
            return;
        }
        let from = d.text.line_start(HEAD);
        let want = from + (len - OUTPUT_CAP).max(len / 4);
        let line = d.text.line_of(crate::core::snap(&d.text, want.min(t.tail)));
        let to = d.text.line_start(line);
        if to <= from {
            return;
        }
        let count = line - HEAD;
        t.dropped += count as u64;
        t.tail -= to - from;
        t.targets = t.targets.split_off(&t.dropped);
        let cs = ChangeSet::from_edits(&d.text, Origin::External, [Edit::new(from..to, "")]);
        d.apply(&cs);
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            v.scroll_line = v.scroll_line.saturating_sub(count);
        }
        self.follow_changed(doc, &cs, None, env);
    }

    /// タスクが終わった。
    pub(crate) fn task_ended(&mut self, job: JobId, end: &TaskEnd, env: &Env<'_>) {
        let Some(r) = self.tasks.running.take_if(|r| r.job == job) else {
            return;
        };
        let secs = format!("{:.1}s", end.elapsed.as_secs_f64());
        let line = if let Some(e) = &end.error {
            format!(
                "[{}: {}]",
                self.label_or("task-output-failed", "Could not start"),
                sanitize(e)
            )
        } else if end.stopped {
            format!(
                "[{} · {secs}]",
                self.label_or("task-output-stopped", "Stopped")
            )
        } else {
            let code = end.code.map_or_else(|| "?".to_owned(), |c| c.to_string());
            format!(
                "[{} {code} · {secs}]",
                self.label_or("task-output-exit", "Exit code")
            )
        };
        self.task_append(
            &TaskChunk {
                tail: line,
                ..TaskChunk::default()
            },
            env,
        );
        let name = sanitize(&r.spec.name);
        let seen = self.tasks.doc.is_some_and(|d| self.doc_in_front(d));
        if let Some(e) = &end.error {
            self.notify(Notice::error(
                Message::new("notice-command-start-failed").arg("reason", sanitize(e)),
            ));
        } else if !seen && !end.stopped {
            let code = end.code.map_or_else(|| "?".to_owned(), |c| c.to_string());
            if end.code == Some(0) {
                self.notice_info(Message::new("notice-task-done").arg("name", name));
            } else {
                self.warn(
                    Message::new("notice-task-failed")
                        .arg("name", name)
                        .arg("code", code),
                );
            }
        }
        self.redraw = true;
        if let Some(next) = self.tasks.next.take()
            && !self.tasks.quit_after
        {
            self.task_check_unsaved(next);
        }
        self.task_quit_check(env);
    }

    /// どれかの区画で、その文書を見せているか。
    fn doc_in_front(&self, doc: DocId) -> bool {
        self.panes.values().any(|p| {
            self.views
                .get(&p.active_view())
                .is_some_and(|v| v.doc == doc)
        })
    }

    // ---- 止める ----

    /// `task.stop`。動いているもの (タスク、外部コマンド、標準入力の読み込み) を止める。
    pub(crate) fn cmd_task_stop(&mut self) {
        let task = self.task_stop_running();
        let filter = self.filter_stop();
        let stdin = self.stop_stdin();
        if !(task || filter || stdin) {
            self.info("notice-task-not-running");
        }
    }

    /// タスクを止める。終わりは [`Core::task_ended`] に届く。
    pub(crate) fn task_stop_running(&mut self) -> bool {
        let Some(r) = self.tasks.running.as_mut() else {
            return false;
        };
        r.stopping = true;
        let job = r.job;
        // 目的は残す。シェルが、止まったことを結果として返す
        self.emit(ServiceEffect::CancelJob(job));
        self.redraw = true;
        true
    }

    /// 外部コマンドを止める。
    pub(crate) fn filter_stop(&mut self) -> bool {
        let Some(job) = self.tasks.filter.as_ref().map(|f| f.job) else {
            return false;
        };
        self.emit(ServiceEffect::CancelJob(job));
        true
    }

    /// タスクが動いているか。
    pub(crate) fn task_running(&self) -> bool {
        self.tasks.running.is_some()
    }

    /// 文書を閉じた: 出力のタブならタスクを、通している文書なら外部コマンドを止める。
    pub(crate) fn task_doc_closed(&mut self, d: &Document) {
        if matches!(d.role, DocRole::Task(_)) {
            self.tasks.doc = None;
            self.task_stop_running();
        }
        let of = |f: &FilterRun, c: &Self| matches!(c.jobs.get(&f.job), Some(JobPurpose::Filter(doc, _)) if *doc == d.id);
        if self.tasks.filter.as_ref().is_some_and(|f| of(f, self)) {
            self.filter_stop();
        }
    }

    /// 信頼を外した: 信頼していないフォルダで動いているものを止める (06 §6.6)。
    pub(crate) fn tasks_untrusted(&mut self) {
        let root = self.tasks.running.as_ref().map(|r| r.spec.root.clone());
        if root.is_some_and(|r| !self.trusted_now(&r)) {
            self.task_stop_running();
        }
        if self.command_dir().is_some_and(|r| !self.trusted_now(&r)) {
            self.filter_stop();
        }
    }

    /// 終了の前に、動いているものがあれば尋ねる (04 §12.2)。尋ねたか、止まるのを待っていれば真。
    pub(crate) fn ask_quit_during_task(&mut self) -> bool {
        let name = match (&self.tasks.running, &self.tasks.filter) {
            (Some(r), _) => sanitize(&r.spec.name),
            (None, Some(f)) => f.label.clone(),
            (None, None) => return false,
        };
        if self.tasks.quit_after {
            return true;
        }
        self.push_confirm(ConfirmState::new(
            Message::new("confirm-task-quit").arg("name", name),
            vec![
                (
                    "choice-task-quit-stop",
                    ConfirmAction::Task(Box::new(TaskConfirm::Quit)),
                ),
                ("choice-tree-quit-back", ConfirmAction::Cancel),
            ],
        ));
        true
    }

    /// 止まるのを待っていて、すべて止まったら終了する。
    pub(crate) fn task_quit_check(&mut self, env: &Env<'_>) {
        if self.tasks.quit_after && self.tasks.running.is_none() && self.tasks.filter.is_none() {
            self.tasks.quit_after = false;
            self.quit(env);
        }
    }

    /// 状態表示の「実行中」。
    pub(crate) fn task_status_items(&self) -> impl Iterator<Item = StatusItem> {
        let task = self.tasks.running.as_ref().map(|r| {
            let id = if r.stopping {
                "status-task-stopping"
            } else {
                "status-task-running"
            };
            Message::new(id).arg("name", short(&sanitize(&r.spec.name)))
        });
        let filter = self
            .tasks
            .filter
            .as_ref()
            .map(|f| Message::new("status-task-running").arg("name", short(&f.label)));
        task.into_iter().chain(filter).map(StatusItem::Job)
    }

    // ---- 出力のタブと移動 ----

    /// `task.show_output`。
    pub(crate) fn cmd_task_show(&mut self) {
        match self.tasks.doc.filter(|d| self.docs.contains_key(d)) {
            Some(d) => {
                self.git_tab(Some(d));
            }
            None => self.info("notice-task-no-output"),
        }
    }

    /// `task.open_result`: カーソルの行の場所を開く。
    pub(crate) fn cmd_task_open(&mut self, env: &Env<'_>) {
        let v = self.cur_view();
        let row = |d: &Document| d.text.line_of(v.selection.primary().head);
        let d = self.cur_doc();
        let DocRole::Task(t) = &d.role else {
            return;
        };
        match t.number(row(d)).filter(|n| t.targets.contains_key(n)) {
            Some(n) => self.task_go(d.id, n, env),
            None => self.info("notice-task-no-place"),
        }
    }

    /// `task.next_result`、`task.previous_result`。
    pub(crate) fn cmd_task_step(&mut self, next: bool, env: &Env<'_>) {
        let Some((doc, t)) = self
            .tasks
            .doc
            .and_then(|id| match &self.docs.get(&id)?.role {
                DocRole::Task(t) => Some((id, t)),
                _ => None,
            })
        else {
            self.info("notice-task-no-output");
            return;
        };
        if t.targets.is_empty() {
            self.info("notice-task-no-places");
            return;
        }
        let v = self.cur_view();
        let text = &self.docs[&doc].text;
        let head = v.selection.primary().head;
        // 出力のタブでカーソルを動かしていたら、そこから。末尾を追っているだけなら、前の続きから
        let from = if v.doc == doc && head < text.len_bytes() {
            t.number(text.line_of(head))
        } else {
            t.at
        };
        let here = from.and_then(|n| t.targets.get(&n));
        // 続けて同じ場所を指す行は飛ばす
        let new_place = |(n, x): (&u64, &Target)| (Some(x) != here).then_some(*n);
        let found = match (next, from) {
            (true, Some(n)) => t
                .targets
                .range((Bound::Excluded(n), Bound::Unbounded))
                .find_map(new_place),
            (true, None) => t.targets.keys().next().copied(),
            (false, Some(n)) => t.targets.range(..n).rev().find_map(new_place),
            (false, None) => t.targets.keys().next_back().copied(),
        };
        match found {
            Some(n) => self.task_go(doc, n, env),
            None if next => self.info("notice-task-last-place"),
            None => self.info("notice-task-first-place"),
        }
    }

    /// 出力の `n` 行目の場所を開き、出力のタブのカーソルも合わせる。
    fn task_go(&mut self, doc: DocId, n: u64, env: &Env<'_>) {
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let DocRole::Task(t) = &mut d.role else {
            return;
        };
        let Some(target) = t.targets.get(&n).cloned() else {
            return;
        };
        t.at = Some(n);
        let row = t.row(n).min(d.text.len_lines().saturating_sub(1));
        let pos = d.text.line_start(row);
        for p in self.panes.values() {
            let rows = (p.rows as usize).max(1);
            for vid in &p.tabs {
                let Some(v) = self.views.get_mut(vid).filter(|v| v.doc == doc) else {
                    continue;
                };
                v.selection = Selection::point(pos);
                if row < v.scroll_line || row >= v.scroll_line + rows {
                    v.scroll_line = row.saturating_sub(rows / 2);
                    v.scroll_off = 0;
                }
            }
        }
        self.tree_unfocus();
        self.nav_push();
        self.open_request(
            crate::files::OpenRequest {
                path: target.path,
                encoding: None,
                background: false,
                goto: Some((
                    target.line.saturating_sub(1),
                    target.column.map(|c| c.saturating_sub(1)),
                )),
                mode: Default::default(),
            },
            env,
        );
    }
}

/// 状態表示に出す長さにする。
fn short(s: &str) -> String {
    const MAX: usize = 40;
    if s.chars().count() <= MAX {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(MAX - 1).collect();
    out.push('…');
    out
}

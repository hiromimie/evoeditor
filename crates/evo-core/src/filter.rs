//! 選んだ範囲を外部コマンドに通す (v0.6.16。04 §2.6、ADR-0096)。

use std::ops::Range as Bytes;
use std::path::PathBuf;

use evo_text::{ChangeSet, Edit, Eol, Origin, Range, Selection, Text};
use evo_ui::{InputKind, Message, Notice, Value};

use crate::core::{Core, Env, JobPurpose};
use crate::history::GroupKind;
use crate::jobs::{JobId, JobKind};
use crate::sanitize::sanitize;
use crate::trust::TrustWait;
use crate::ui::{Field, InputPurpose, InputState};

/// 一度に通す選択の数の上限。
const PARTS_MAX: usize = 100;

/// シェルに渡すコマンド (06 §6.3.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellCommand {
    /// コマンドの1行
    pub command: String,
    /// 動かすフォルダ
    pub dir: PathBuf,
    /// 今のファイル (環境変数 `EVO_FILE`)
    pub file: Option<PathBuf>,
}

/// 外部コマンドに通す依頼。
#[derive(Debug, Clone)]
pub struct FilterRequest {
    /// コマンド
    pub shell: ShellCommand,
    /// 本文の写し
    pub text: Text,
    /// 通す範囲 (バイト。前から順)
    pub parts: Vec<Bytes<usize>>,
    /// 文書の改行
    pub eol: Eol,
}

/// 通せなかったわけ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterFailure {
    /// 起こせなかった (OS の文)
    Start(String),
    /// 0 でない終了コードで終わった
    Exit {
        /// 終了コード (シグナルで終わったなら `None`)
        code: Option<i32>,
        /// 標準エラー出力の最初の行
        stderr: String,
    },
    /// 出力が大きすぎる
    TooLarge,
}

/// 動いている外部コマンド。
#[derive(Debug, Clone)]
pub(crate) struct FilterRun {
    pub job: JobId,
    /// 状態表示に出す名前
    pub label: String,
}

impl Core {
    /// コマンドを動かすフォルダ: 開いたフォルダ、今の文書のフォルダ、起動したフォルダの順。
    pub(crate) fn command_dir(&self) -> Option<PathBuf> {
        self.work_root().or_else(|| self.working_dir.clone())
    }

    /// `edit.filter_command`。引数がなければ欄を出す。
    pub(crate) fn cmd_filter(&mut self, args: &Value) {
        if !self.cur_doc().is_editable() {
            self.read_only_notice();
            return;
        }
        if self.cur_view().selection.ranges().len() > PARTS_MAX {
            self.warn(Message::new("notice-filter-too-many").arg("max", PARTS_MAX as u64));
            return;
        }
        match args.get("command").and_then(Value::as_str) {
            Some(c) => self.filter_accept(c),
            None => self.open_input(InputState::new(
                InputKind::Name,
                InputPurpose::FilterCommand,
                vec![Field::new("input-command", String::new())],
            )),
        }
    }

    /// 打ったコマンドを動かす。
    pub(crate) fn filter_accept(&mut self, command: &str) {
        let command = command.trim();
        if command.is_empty() {
            return;
        }
        self.input = None;
        self.remember_command(command);
        let Some(dir) = self.command_dir() else {
            return;
        };
        self.trust_run_forget_decline(&dir);
        let doc = self.main_id();
        if self.require_trust(&dir, TrustWait::Filter(doc, command.to_owned())) {
            self.filter_start(command);
        }
    }

    /// 信頼を確かめた後に動かす。
    pub(crate) fn filter_start(&mut self, command: &str) {
        if self.tasks.filter.is_some() {
            let key = self.first_key("task.stop");
            self.warn(Message::new("notice-filter-busy").arg("key", key));
            return;
        }
        if !self.main().is_editable() {
            return;
        }
        let Some(dir) = self.command_dir() else {
            return;
        };
        let sel = self.main_selection();
        let mut parts: Vec<Bytes<usize>> = sel
            .ranges()
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| r.start()..r.end())
            .collect();
        let d = self.main();
        if parts.is_empty() {
            parts.push(0..d.text.len_bytes());
        }
        let doc = d.id;
        let request = FilterRequest {
            shell: ShellCommand {
                command: command.to_owned(),
                dir,
                file: d.path.clone(),
            },
            text: d.text.clone(),
            parts: parts.clone(),
            eol: d.eol,
        };
        let job = self.start_job(
            doc,
            JobKind::Filter(Box::new(request)),
            JobPurpose::Filter(doc, parts),
        );
        self.tasks.filter = Some(FilterRun {
            job,
            label: sanitize(command),
        });
        self.redraw = true;
    }

    /// 通し終えた。
    pub(crate) fn filter_done(
        &mut self,
        version: u64,
        parts: &[Bytes<usize>],
        result: Result<Vec<String>, FilterFailure>,
        env: &Env<'_>,
    ) {
        let texts = match result {
            Ok(t) if t.len() == parts.len() => t,
            Ok(_) => return,
            Err(e) => {
                self.notify(filter_failed(e));
                return;
            }
        };
        if self.main().version != version || !self.main().is_editable() {
            self.warn(Message::new("notice-filter-changed"));
            return;
        }
        let text = self.main().text.clone();
        let sel = self.main_selection();
        let edits: Vec<Edit> = parts
            .iter()
            .zip(&texts)
            .map(|(r, s)| Edit::new(r.clone(), s.as_str()))
            .collect();
        let cs = ChangeSet::from_edits(&text, Origin::User, edits);
        let same = |(r, s): (&Bytes<usize>, &String)| {
            r.len() == s.len() && text.slice_to_string(r.clone()) == *s
        };
        if parts.iter().zip(&texts).all(same) {
            self.info("notice-filter-same");
            return;
        }
        let was_selected = sel
            .ranges()
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| r.start()..r.end())
            .eq(parts.iter().cloned());
        let after = if was_selected {
            // 置き換えた所を選んだままにする (続けて別のコマンドに通せる)
            let mut start = 0;
            let mut end = 0;
            let ranges = parts
                .iter()
                .zip(&texts)
                .map(|(r, s)| {
                    start += r.start - end;
                    end = r.end;
                    let new = Range::new(start, start + s.len());
                    start += s.len();
                    new
                })
                .collect();
            Selection::new(ranges, 0)
        } else if parts.len() == 1 && parts[0].len() == text.len_bytes() {
            // 全体を通したときは、同じ文字の所に残す。分からなければ、同じ行に残す
            let head = sel.primary().head;
            let new = Text::from_str(&texts[0]);
            let edits = crate::lspcode::minimal(&text, &new)
                .into_iter()
                .map(|(r, s)| Edit::new(r, s));
            let small = ChangeSet::from_edits(&text, Origin::User, edits);
            let pos = crate::carry::carry_cursor(&text, head, &small).unwrap_or_else(|| {
                let line = text.line_of(head);
                let l = line.min(new.len_lines().saturating_sub(1));
                let column = head - text.line_start(line);
                (new.line_start(l) + column).min(new.line_end(l))
            });
            Selection::point(crate::core::snap(&new, pos))
        } else {
            // 待っている間に、選択を変えた
            crate::lineops::map_selection(&sel, &cs)
        };
        self.main_mut().history.seal();
        self.apply_change(cs, after, GroupKind::Other, env);
        self.info("notice-filter-done");
    }
}

/// 通せなかったときの知らせ。
fn filter_failed(e: FilterFailure) -> Notice {
    Notice::error(match e {
        FilterFailure::Start(reason) => {
            Message::new("notice-command-start-failed").arg("reason", sanitize(&reason))
        }
        FilterFailure::Exit { code, stderr } => {
            let code = code.map_or_else(|| "?".to_owned(), |c| c.to_string());
            if stderr.is_empty() {
                Message::new("notice-filter-exit").arg("code", code)
            } else {
                Message::new("notice-filter-exit-reason")
                    .arg("code", code)
                    .arg("reason", sanitize(&stderr))
            }
        }
        FilterFailure::TooLarge => Message::new("notice-filter-too-large"),
    })
}

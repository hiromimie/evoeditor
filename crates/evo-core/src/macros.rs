//! キー操作の記録と再生 (04 §2.8、ADR-0103)。
//!
//! 押したキーではなく、実行したコマンドと入れた文字を「手順」として覚える。キーの割り当てや、
//! 出ている枠で意味が変わらないようにするため。再生は、手順を1つずつ、いつもと同じ道で実行する。
//! 答えを待つ操作は手順にしないので、結果は、何度再生しても、どの速さの PC でも同じになる。

use std::sync::Arc;
use std::time::Duration;

use evo_text::Selection;
use evo_ui::{
    ClipboardRequest, CommandRequest, Effect, Event, ImeEvent, InputKind, Invoker, Message, Notice,
    PasteSource, PointerKind, Severity, Value, ViewId,
};

use crate::commands::Context;
use crate::core::{Core, Env, TimerPurpose};
use crate::field::Field;
use crate::jobs::DocId;
use crate::ui::{InputPurpose, InputState};

/// 記録する手順の上限。
const STEPS_MAX: usize = 10_000;
/// 繰り返しの回数の上限。
const TIMES_MAX: u32 = 10_000;
/// 続けて実行する手順の数。ここで区切って、画面を描き、中止のキーを受ける。
const SLICE: usize = 200;
/// 区切りの間。その場で続けると、画面もキーも挟まらない。
const BREATH: Duration = Duration::from_millis(1);
/// クリップボードの中身が届くのを待つ間。
const CLIPBOARD_WAIT: Duration = Duration::from_secs(3);

/// 記録した手順。
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// コマンド
    Command(CommandRequest),
    /// キーで打った文字
    Type(char),
    /// 括弧を自動で閉じない文字 (AltGr で打ったもの)
    Insert(String),
    /// 日本語入力の確定
    Commit(String),
    /// 端末からの貼り付け
    Paste(String),
    /// 欄の文字を入れ替える (前に使った語を呼び出した)
    Field(String),
    /// 検索の条件の切り替え (大文字小文字、単語、正規表現、幅の違い)
    Flags([bool; 4]),
    /// 記録中に undo した。本文と選択のほかの様子をそろえる
    Settle(Box<Settled>),
}

/// undo で手順を消しても残る様子。記録の間に変えたものだけを持つ。
#[derive(Debug, Clone, PartialEq)]
struct Settled {
    /// 検索の条件と、置換の文字列
    search: Option<(crate::search::SearchQuery, String)>,
    /// コピーした文字
    copied: Option<String>,
}

impl Step {
    fn command(&self) -> &str {
        match self {
            Step::Command(r) => &r.id,
            _ => "",
        }
    }

    /// 欄の文字を直しているだけの手順か。
    fn edits_field(&self) -> bool {
        match self {
            Step::Command(r) => {
                r.id.starts_with("input.")
                    && !matches!(
                        r.id.as_str(),
                        "input.accept" | "input.accept_previous" | "input.cancel"
                    )
                    || matches!(
                        r.id.as_str(),
                        "search.toggle_in_selection"
                            | "edit.select_all"
                            | "edit.copy"
                            | "edit.cut"
                            | "edit.paste"
                    )
            }
            _ => true,
        }
    }
}

/// 記録中のもの。
#[derive(Debug, Default)]
struct Recording {
    /// 手順と、その前の文書の状態 (undo で、どこまで戻したかを知るため)
    steps: Vec<(Step, DocId, u64)>,
    /// 記録の間に最後にコピーした文字
    copied: Option<String>,
    /// 記録の間に検索の条件を変えた
    searched: bool,
}

/// 再生中のもの。
#[derive(Debug)]
struct Run {
    steps: Arc<[Step]>,
    /// 次の手順
    at: usize,
    /// 終えた回数と、全部の回数
    done: u32,
    times: u32,
    view: ViewId,
    doc: DocId,
    /// 始める前の、文書の状態
    start: u64,
    /// この回の始めの様子
    mark: Mark,
    /// 下の行へ動く手順がある
    descends: bool,
    /// 手順を実行している間か
    stepping: bool,
    /// 手順の間に出た、先へ進めない知らせ
    heard: Option<Message>,
    /// 検索の欄に入れた語が見つからなかった、端を越えた
    miss: Option<Message>,
    /// 再生の間のクリップボードの中身
    clip: Option<String>,
    /// `clip` を、終わりにクリップボードへ書く
    wrote: bool,
    /// クリップボードの中身を待っている
    waiting: bool,
}

/// 回の始めと終わりを比べるもの。
#[derive(Debug, Clone, PartialEq)]
struct Mark {
    version: u64,
    selection: Selection,
    input: bool,
}

/// 手順の前後の場所。
struct Place {
    head: usize,
    line: usize,
    cell: Option<usize>,
}

/// 記録と再生の状態。記録は1つだけで、閉じると消える。
#[derive(Debug, Default)]
pub(crate) struct Macros {
    steps: Arc<[Step]>,
    recording: Option<Recording>,
    run: Option<Run>,
}

impl Macros {
    /// 記録しているか、再生している。この間は、補完の一覧を自動で出さない。
    pub(crate) fn active(&self) -> bool {
        self.recording.is_some() || self.run.is_some()
    }

    /// 再生の手順を実行している間か。
    pub(crate) fn stepping(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.stepping)
    }
}

/// 記録の間のコマンドの扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Take {
    /// 手順にする
    Record,
    /// 実行するが、手順にしない (知らせる)
    Skip,
    /// 同じで、知らせない (メニューやヘルプなど)
    Silent,
    /// 実行しない (答えを待つので、同じ順で再生できない)
    Refuse,
}

fn take(id: &str) -> Take {
    match id {
        "edit.filter_command"
        | "edit.apply"
        | "edit.redo"
        | "search.replace_all"
        | "snippet.insert"
        | "chars.apply"
        | "view.toggle_follow"
        | "lsp.complete"
        | "lsp.rename"
        | "lsp.format"
        | "lsp.format_selection"
        | "lsp.code_action"
        | "lsp.organize_imports" => return Take::Refuse,
        "cursor.back" | "cursor.forward" => return Take::Skip,
        "view.cancel"
        | "view.toggle_fold"
        | "view.fold_all"
        | "view.unfold_all"
        | "search.find"
        | "search.replace"
        | "search.next"
        | "search.previous"
        | "search.replace_one"
        | "search.toggle_case"
        | "search.toggle_word"
        | "search.toggle_regex"
        | "search.toggle_width_insensitive"
        | "search.toggle_in_selection" => return Take::Record,
        "view.actions" | "view.notices" | "lsp.popup_close" | "lsp.hover" => return Take::Silent,
        _ => {}
    }
    let space = id.split_once('.').map_or(id, |(s, _)| s);
    match space {
        "cursor" | "select" | "selection" | "table" | "edit" | "input" => Take::Record,
        "conflict" => Take::Refuse,
        "menu" | "palette" | "help" | "confirm" | "macro" => Take::Silent,
        _ if id.starts_with("lsp.completion_") || id.starts_with("lsp.hover_") => Take::Silent,
        _ => Take::Skip,
    }
}

/// 再生の間に出たら、先へ進めなかったとみなす知らせ。警告は、どれもそうみなす。
fn blocks(n: &Notice) -> bool {
    n.severity > Severity::Info
        || matches!(
            n.message.id.as_str(),
            "notice-search-not-found"
                | "notice-search-wrapped-top"
                | "notice-search-wrapped-bottom"
                | "notice-no-more-matches"
                | "notice-no-matching-bracket"
                | "notice-no-selection-scope"
                | "notice-goto-invalid"
                | "notice-readonly"
                | "notice-loading-readonly"
                | "notice-command-disabled"
                | "notice-column-unavailable"
                | "notice-table-needed"
                | "notice-table-regular"
                | "notice-table-last-column"
        )
}

impl Core {
    // ---- 記録 ----

    /// 手順にできる場所か: 普通の編集の区画か、検索、置換、行番号の欄。
    fn macro_place_ok(&self) -> bool {
        match self.context() {
            Context::Editor => self.cur_view().source.is_none() && !self.in_list(),
            Context::Input => self.input.as_ref().is_some_and(|i| {
                matches!(
                    i.purpose,
                    InputPurpose::Find | InputPurpose::Replace | InputPurpose::GotoLine
                )
            }),
            _ => false,
        }
    }

    fn macro_push(&mut self, step: Step) {
        let doc = self.main();
        let at = (doc.id, doc.history.state_id());
        let Some(rec) = self.macros.recording.as_mut() else {
            return;
        };
        rec.searched |= matches!(step, Step::Flags(_))
            || matches!(step.command(), "search.find" | "search.replace");
        rec.steps.push((step, at.0, at.1));
        if rec.steps.len() >= STEPS_MAX {
            self.macro_end();
            self.warn(Message::new("notice-macro-full").arg("max", STEPS_MAX as u64));
        }
    }

    /// コマンドを実行する前に呼ぶ。実行してよければ真。
    pub(crate) fn macro_command(&mut self, req: &CommandRequest) -> bool {
        if self.macros.recording.is_none() {
            return true;
        }
        let id = req.id.as_str();
        if id == "edit.undo" {
            return self.macro_undo();
        }
        match take(id) {
            Take::Silent => {}
            Take::Refuse => {
                self.info("notice-macro-refused");
                return false;
            }
            Take::Record if self.macro_place_ok() => {
                let runs = req.invoker == Invoker::Key || self.command_enabled(id);
                // 実行した後の様子を手順にするもの (`macro_ran`)
                let later = id.starts_with("search.toggle_") && id != "search.toggle_in_selection"
                    || id.starts_with("input.candidate_");
                if runs && !later {
                    self.macro_push(Step::Command(req.clone()));
                }
            }
            // パレットの欄の編集など
            Take::Record if self.context() != Context::Editor => {}
            Take::Record | Take::Skip => self.info("notice-macro-skipped"),
        }
        true
    }

    /// コマンドを実行した後に呼ぶ。今の状態で結果が変わるものは、結果のほうを手順にする。
    pub(crate) fn macro_ran(&mut self, id: &str) {
        if self.macros.recording.is_none() || !self.macro_place_ok() {
            return;
        }
        if id == "edit.undo" {
            self.macro_settle();
            self.cur_view_mut().folds = Default::default();
            let search = (self.search.query.clone(), self.search.replacement.clone());
            if let Some(rec) = self.macros.recording.as_mut() {
                rec.steps.pop_if(|s| matches!(s.0, Step::Settle(_)));
                let settled = Settled {
                    search: rec.searched.then_some(search),
                    copied: rec.copied.clone(),
                };
                self.macro_push(Step::Settle(Box::new(settled)));
            }
        } else if id.starts_with("input.candidate_") {
            if let Some(i) = &self.input {
                let text = i.fields[i.active].text.clone();
                self.macro_push(Step::Field(text));
            }
        } else if id.starts_with("search.toggle_")
            && id != "search.toggle_in_selection"
            && take(id) == Take::Record
        {
            let q = &self.search.query;
            let flags = [q.case_sensitive, q.whole_word, q.regex, q.width_insensitive];
            self.macro_push(Step::Flags(flags));
        }
    }

    /// 記録中の undo: 手順を、戻した所まで消す。実行してよければ真。
    ///
    /// 入力のまとめ方は打つ速さで変わるので、undo を手順にすると、再生で戻る量が変わる。
    fn macro_undo(&mut self) -> bool {
        let doc = self.main();
        let Some(to) = doc.history.undo_state() else {
            return true;
        };
        let id = doc.id;
        let Some(rec) = self.macros.recording.as_mut() else {
            return true;
        };
        let found = rec.steps.iter().rposition(|s| (s.1, s.2) == (id, to));
        let Some(i) = found else {
            self.info("notice-macro-undo-start");
            return false;
        };
        rec.steps.truncate(i);
        true
    }

    /// 前の操作の名残り (矩形選択の途中、自動で入れた閉じる側、上下の移動で保つ桁) を消す。
    /// 残っていると、同じ手順でも結果が変わる。
    fn macro_settle(&mut self) {
        let v = self.cur_view_mut();
        v.column = None;
        v.closers.clear();
        v.sticky_col = None;
        self.main_mut().history.seal();
    }

    fn macro_note(&mut self, step: Step) {
        if self.macros.recording.is_none() || !self.macro_place_ok() {
            return;
        }
        if self.context() == Context::Editor && !self.cur_doc().is_editable() {
            return;
        }
        self.macro_push(step);
    }

    /// 文字を打つ前に呼ぶ。
    pub(crate) fn macro_typed(&mut self, c: char) {
        self.macro_note(Step::Type(c));
    }

    /// AltGr で文字を入れる前に呼ぶ。
    pub(crate) fn macro_inserted(&mut self, s: &str) {
        self.macro_note(Step::Insert(s.to_owned()));
    }

    /// 日本語入力の確定の前に呼ぶ。
    pub(crate) fn macro_committed(&mut self, s: &str) {
        self.macro_note(Step::Commit(s.to_owned()));
    }

    /// 貼り付けの前に呼ぶ。`edit.paste` の続きなら、もう手順にしてある。
    pub(crate) fn macro_pasted(&mut self, s: &str, source: PasteSource) {
        let Some(rec) = &self.macros.recording else {
            return;
        };
        if source == PasteSource::Clipboard {
            return;
        }
        let lines = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
        // 端末の貼り付けのキーでも、記録の間にコピーしたものなら、再生のときにコピーしたものを貼る
        let same = rec.copied.as_deref().is_some_and(|c| lines(c) == lines(s));
        self.macro_note(if same {
            Step::Command(CommandRequest::user("edit.paste", Invoker::Key))
        } else {
            Step::Paste(s.to_owned())
        });
    }

    /// クリップボードへ書く。再生の間は、終わりに1回だけ書く。書くのを引き受けたら真。
    pub(crate) fn macro_copied(&mut self, s: &str) -> bool {
        if let Some(rec) = self.macros.recording.as_mut() {
            rec.copied = Some(s.to_owned());
        }
        match self.macros.run.as_mut().filter(|r| r.stepping) {
            Some(run) => {
                run.clip = Some(s.to_owned());
                run.wrote = true;
                true
            }
            None => false,
        }
    }

    /// `macro.toggle_record`。
    pub(crate) fn cmd_macro_record(&mut self) {
        if self.macros.recording.is_some() {
            if self.macro_end() {
                let steps = self.macros.steps.iter();
                let count = steps.filter(|s| !matches!(s, Step::Settle(_))).count();
                let key = self.first_key("macro.play");
                self.notice_info(
                    Message::new("notice-macro-recorded")
                        .arg("count", count as u64)
                        .arg("key", key),
                );
            } else {
                self.info("notice-macro-empty");
            }
            return;
        }
        if !self.macro_place_ok() || self.context() != Context::Editor {
            self.info("notice-macro-unavailable");
            return;
        }
        self.lsp_close_completion();
        self.signature_close();
        self.macro_settle();
        self.macros.recording = Some(Recording::default());
        let key = self.first_key("macro.toggle_record");
        self.notice_info(Message::new("notice-macro-started").arg("key", key));
        self.redraw = true;
    }

    /// 記録を終える。手順があれば、前の記録と入れ替えて真を返す。
    fn macro_end(&mut self) -> bool {
        self.redraw = true;
        let Some(rec) = self.macros.recording.take() else {
            return false;
        };
        if rec.steps.iter().all(|s| matches!(s.0, Step::Settle(_))) {
            return false;
        }
        self.macros.steps = rec.steps.into_iter().map(|s| s.0).collect();
        true
    }

    // ---- 再生 ----

    /// `macro.play`。
    pub(crate) fn cmd_macro_play(&mut self, env: &Env<'_>) {
        if self.macro_ready() {
            self.macro_start(1, env);
        }
    }

    /// `macro.play_times`。引数 `times` がなければ、回数を尋ねる。
    pub(crate) fn cmd_macro_play_times(&mut self, args: &Value, env: &Env<'_>) {
        if !self.macro_ready() {
            return;
        }
        match args.get("times").and_then(Value::as_i64) {
            Some(n) => self.macro_times(&n.to_string(), env),
            None => self.open_input(InputState::new(
                InputKind::Name,
                InputPurpose::MacroTimes,
                vec![Field::new("input-macro-times", "10".to_owned())],
            )),
        }
    }

    /// 回数の欄の確定。
    pub(crate) fn macro_times(&mut self, text: &str, env: &Env<'_>) {
        // 日本語入力の全角の数字も受ける
        let half: String = text
            .trim()
            .chars()
            .map(|c| match c {
                '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
                c => c,
            })
            .collect();
        match half.parse::<u32>() {
            Ok(n) if (1..=TIMES_MAX).contains(&n) => {
                self.input = None;
                self.macro_start(n, env);
            }
            _ => {
                self.notice_info(
                    Message::new("notice-macro-bad-times").arg("max", u64::from(TIMES_MAX)),
                );
            }
        }
    }

    /// 再生を始められるか。始められなければ、わけを知らせる。
    fn macro_ready(&mut self) -> bool {
        if self.macros.recording.is_some() {
            let key = self.first_key("macro.toggle_record");
            self.notice_info(Message::new("notice-macro-recording").arg("key", key));
        } else if self.macros.steps.is_empty() {
            let key = self.first_key("macro.toggle_record");
            self.notice_info(Message::new("notice-macro-none").arg("key", key));
        } else if self.macros.run.is_some()
            || self.context() != Context::Editor
            || !self.macro_place_ok()
        {
            self.info("notice-macro-unavailable");
        } else {
            return true;
        }
        false
    }

    fn macro_mark(&self) -> Mark {
        Mark {
            version: self.main().version,
            selection: self.cur_view().selection.clone(),
            input: self.input.is_some(),
        }
    }

    fn macro_start(&mut self, times: u32, env: &Env<'_>) {
        self.lsp_close_completion();
        self.signature_close();
        self.macro_settle();
        let steps = self.macros.steps.clone();
        let doc = self.main_mut();
        doc.history.hold(true);
        let (id, start) = (doc.id, doc.history.state_id());
        self.macros.run = Some(Run {
            descends: steps.iter().any(|s| {
                matches!(
                    s.command(),
                    "cursor.down" | "cursor.page_down" | "table.cell_below"
                )
            }),
            steps,
            at: 0,
            done: 0,
            times,
            view: self.active_view(),
            doc: id,
            start,
            mark: self.macro_mark(),
            stepping: false,
            heard: None,
            miss: None,
            clip: None,
            wrote: false,
            waiting: false,
        });
        self.macro_advance(env);
    }

    /// 時機が来た: 続きを実行する。クリップボードを待っていたなら、あきらめる。
    pub(crate) fn macro_timer(&mut self, env: &Env<'_>) {
        match &self.macros.run {
            Some(r) if r.waiting => {
                self.macro_finish(Some(Message::new("notice-macro-no-clipboard")), env);
            }
            Some(_) => self.macro_advance(env),
            None => {}
        }
    }

    /// 再生の間に届いた画面の入力。いつもの処理に渡してよければ真。
    pub(crate) fn macro_event(&mut self, e: &Event, env: &Env<'_>) -> bool {
        let Some(run) = self.macros.run.as_mut() else {
            return true;
        };
        match e {
            Event::Paste {
                text,
                source: PasteSource::Clipboard,
            } => {
                if run.waiting {
                    run.clip = Some(text.clone());
                    run.waiting = false;
                    self.macro_advance(env);
                    return false;
                }
                true
            }
            Event::Key(_)
            | Event::Command(_)
            | Event::Paste { .. }
            | Event::Ime(ImeEvent::Commit { .. }) => {
                // 中止のために押したキーは、文字として入れない
                self.macro_finish(Some(Message::new("notice-macro-interrupted")), env);
                false
            }
            Event::Select { .. } => {
                self.macro_finish(Some(Message::new("notice-macro-interrupted")), env);
                false
            }
            Event::FieldPointer { kind, .. } if *kind != PointerKind::Press => false,
            Event::FieldPointer { .. } => {
                self.macro_finish(Some(Message::new("notice-macro-interrupted")), env);
                false
            }
            Event::Pointer(p) if p.kind == PointerKind::Press => {
                self.macro_finish(Some(Message::new("notice-macro-interrupted")), env);
                false
            }
            Event::TreePointer {
                kind: PointerKind::Press,
                ..
            } => {
                self.macro_finish(Some(Message::new("notice-macro-interrupted")), env);
                false
            }
            Event::Ime(_) | Event::Pointer(_) | Event::TreePointer { .. } => false,
            _ => true,
        }
    }

    /// 記録の間の、マウスでの移動。手順にできないので知らせる。
    pub(crate) fn macro_pointer(&mut self, kind: PointerKind) {
        if self.macros.recording.is_some() && kind == PointerKind::Press {
            self.info("notice-macro-pointer");
        }
    }

    /// 手順の間に出た知らせ。画面には出さない。引き受けたら真。
    pub(crate) fn macro_heard(&mut self, n: &Notice) -> bool {
        let Some(run) = self.macros.run.as_mut().filter(|r| r.stepping) else {
            return false;
        };
        if blocks(n) && run.heard.is_none() {
            run.heard = Some(n.message.clone());
        }
        true
    }

    /// 検索の欄の語で探した結果 (再生の間だけ)。欄を出るときに、先へ進めるかを決める。
    pub(crate) fn macro_searched(&mut self, miss: Option<&str>) {
        if let Some(run) = self.macros.run.as_mut() {
            run.miss = miss.map(Message::new);
        }
    }

    fn macro_here(&self) -> Place {
        let text = &self.cur_doc().text;
        let head = self.cur_view().selection.primary().head;
        Place {
            head,
            line: text.line_of(head.min(text.len_bytes())),
            cell: self.table_cell_start(),
        }
    }

    /// 動くはずの手順で、端にいて動けなかったか。
    fn macro_at_edge(&self, step: &Step, before: &Place) -> bool {
        let now = self.macro_here();
        // 端の行では、行の頭か終わりへ動くだけのことがある
        let stuck =
            |end: usize| now.line == before.line && (now.head == end || now.head == before.head);
        match step.command() {
            "cursor.down" | "select.down" | "cursor.page_down" | "select.page_down" => {
                stuck(self.cur_doc().text.len_bytes())
            }
            "cursor.up" | "select.up" | "cursor.page_up" | "select.page_up" => stuck(0),
            "table.next_cell" | "table.previous_cell" | "table.cell_below" => {
                now.cell == before.cell
            }
            _ => false,
        }
    }

    /// 文書の終わりの、空の行にいるか。
    fn macro_past_end(&self) -> bool {
        let text = &self.cur_doc().text;
        let len = text.len_bytes();
        let head = self.cur_view().selection.primary().head;
        head == len && len > 0 && text.line_start(text.line_of(len)) == len
    }

    fn macro_do(&mut self, step: &Step, env: &Env<'_>) {
        match step {
            Step::Command(r) if r.id == "edit.paste" => {
                let clip = self.macros.run.as_ref().and_then(|r| r.clip.clone());
                if let Some(s) = clip {
                    self.paste(s, PasteSource::Clipboard, env);
                }
            }
            Step::Command(r) => self.command(r.clone(), env),
            Step::Type(c) => self.type_char(*c, env),
            Step::Insert(s) => self.insert_typed(s, env),
            Step::Commit(s) => self.handle_ime(ImeEvent::Commit { text: s.clone() }, env),
            Step::Paste(s) => self.paste(s.clone(), PasteSource::Bracketed, env),
            Step::Field(s) => {
                if let Some(i) = self.input.as_mut() {
                    i.field().set(s.clone());
                    self.input_changed(env);
                }
            }
            Step::Settle(s) => {
                self.macro_settle();
                self.cur_view_mut().folds = Default::default();
                if let Some((query, replacement)) = &s.search {
                    self.search.query = query.clone();
                    self.search.replacement = replacement.clone();
                    self.search.searcher = None;
                }
                if let (Some(run), Some(c)) = (self.macros.run.as_mut(), &s.copied) {
                    run.clip = Some(c.clone());
                }
            }
            Step::Flags([case, word, regex, width]) => self.toggle_search(
                |q| {
                    q.case_sensitive = *case;
                    q.whole_word = *word;
                    q.regex = *regex;
                    q.width_insensitive = *width;
                },
                env,
            ),
        }
    }

    /// 1回分を終えた。次の回を始めるなら真。
    fn macro_again(&mut self, env: &Env<'_>) -> bool {
        let now = self.macro_mark();
        let past_end = self.macro_past_end();
        let Some(run) = self.macros.run.as_mut() else {
            return false;
        };
        run.done += 1;
        run.at = 0;
        let why = if run.done >= run.times {
            None
        } else if run.mark == now {
            Some("notice-macro-no-change")
        } else if run.descends && past_end {
            Some("notice-macro-edge")
        } else {
            run.mark = now;
            return true;
        };
        self.macro_finish(why.map(Message::new), env);
        false
    }

    /// 手順を実行する。多ければ区切って、続きは次の時機に回す。
    fn macro_advance(&mut self, env: &Env<'_>) {
        self.redraw = true;
        for _ in 0..SLICE {
            let Some(run) = self.macros.run.as_ref() else {
                return;
            };
            if run.at == run.steps.len() {
                if !self.macro_again(env) {
                    return;
                }
                continue;
            }
            // 確認が開いた、ほかのタブに移ったなど。別の所で手順を実行しない
            let away = (run.view, run.doc) != (self.active_view(), self.main_id());
            if away || !self.macro_place_ok() {
                self.macro_finish(Some(Message::new("notice-macro-left")), env);
                return;
            }
            let Some(run) = self.macros.run.as_mut() else {
                return;
            };
            let step = run.steps[run.at].clone();
            if !step.edits_field()
                && let Some(m) = run.miss.take()
            {
                self.macro_finish(Some(m), env);
                return;
            }
            if step.command() == "edit.paste" && run.clip.is_none() {
                // 再生の前にコピーしたもの。届いてから続ける
                run.waiting = true;
                self.macro_merge();
                self.clipboard_diff = false;
                self.emit_ui(Effect::Clipboard(ClipboardRequest::Read));
                self.set_timer(TimerPurpose::Macro, env.now + CLIPBOARD_WAIT);
                return;
            }
            run.at += 1;
            run.heard = None;
            run.stepping = true;
            let before = self.macro_here();
            self.macro_do(&step, env);
            // 入力を1つ処理するたびにすることを、手順ごとにもする
            self.auto_close_tidy();
            self.fold_tidy();
            self.column_tidy();
            let edge = self.macro_at_edge(&step, &before);
            let Some(run) = self.macros.run.as_mut() else {
                return;
            };
            run.stepping = false;
            if let Some(m) = run.heard.take() {
                self.macro_finish(Some(m), env);
                return;
            }
            if edge {
                if run.at == run.steps.len() {
                    // 最後の手順で端に着いた。この回は終わっている
                    run.done += 1;
                }
                let why = (run.done < run.times).then(|| Message::new("notice-macro-edge"));
                self.macro_finish(why, env);
                return;
            }
        }
        self.macro_merge();
        self.set_timer(TimerPurpose::Macro, env.now + BREATH);
    }

    /// 始めてからの変更を、undo 1回分にまとめる。
    fn macro_merge(&mut self) {
        let Some((doc, start)) = self.macros.run.as_ref().map(|r| (r.doc, r.start)) else {
            return;
        };
        if let Some(d) = self.docs.get_mut(&doc) {
            d.history.merge_since(start);
        }
    }

    /// 再生を終える。`why` は、途中で止まったわけ。
    fn macro_finish(&mut self, why: Option<Message>, env: &Env<'_>) {
        self.macro_merge();
        let Some(run) = self.macros.run.take() else {
            return;
        };
        self.timers.retain(|_, p| *p != TimerPurpose::Macro);
        if let Some(d) = self.docs.get_mut(&run.doc) {
            d.history.hold(false);
            d.history.seal();
        }
        if let Some(s) = run.clip.filter(|_| run.wrote) {
            self.emit_ui(Effect::Clipboard(ClipboardRequest::Write(s)));
        }
        if why.is_some() && self.input.is_some() {
            // 途中で止まったら、手順で開いた検索の欄を残さない
            self.input_command("input.cancel", &evo_ui::Value::Null, env);
        }
        if self.cur_view().search_highlight {
            // 手順の間は数えていない
            self.recount();
        }
        match why {
            Some(m) if run.times == 1 => {
                self.notice_info(Message::new("notice-macro-stopped-once").arg("reason", m));
            }
            Some(m) => self.notice_info(
                Message::new("notice-macro-stopped")
                    .arg("count", u64::from(run.done))
                    .arg("reason", m),
            ),
            None if run.times > 1 => self
                .notice_info(Message::new("notice-macro-done").arg("count", u64::from(run.times))),
            None => {}
        }
        self.redraw = true;
    }

    /// 状態表示の「記録中」「再生中」。
    pub(crate) fn macro_status(&self) -> Option<Message> {
        if self.macros.recording.is_some() {
            let key = self.first_key("macro.toggle_record");
            return Some(Message::new("status-macro-recording").arg("key", key));
        }
        self.macros.run.as_ref().map(|r| {
            Message::new("status-macro-playing")
                .arg("count", u64::from(r.done + 1))
                .arg("total", u64::from(r.times))
        })
    }
}

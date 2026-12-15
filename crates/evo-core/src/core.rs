//! Core: ワークスペース全体の状態機械 (05 §2.2。ADR-0028、ADR-0035)。

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use evo_text::layout::{DisplayOptions, Measure};
use evo_text::{ChangeSet, Edit, Origin, Range, Selection, Text};
use evo_ui::{
    Capabilities, ClipboardRequest, CommandRequest, EditOrigin, Effect, Event, ImeEvent, Invoker,
    Message, Notice, PasteSource, PointerButton, PointerEvent, PointerKind, ScrollAmount, Value,
    ViewId, ViewModel, ViewRequest,
};

use crate::commands::{Context, Keymap, Registry};
use crate::document::{DocState, Document, View};
use crate::history::GroupKind;
use crate::jobs::{DocId, JobId, JobKind, JobRequest, ServiceEffect, ServiceEvent, TimerId};
use crate::keys::KeyChord;
use crate::settings::Settings;
use crate::ui::{ConfirmState, HelpState, InputState, MenuState};

/// 表示に依存する問い合わせ (05 §2.2)。evo-app が evo-layout と計測から作り、`Env` に入れて毎回渡す。
pub trait LayoutQuery {
    /// 計測。
    fn measure(&self) -> &dyn Measure;
}

/// 固定幅 (端末のセル幅) の問い合わせ。試験と TUI で使う。
#[derive(Debug, Clone, Copy, Default)]
pub struct CellLayout(pub evo_text::layout::CellMeasure);

impl LayoutQuery for CellLayout {
    fn measure(&self) -> &dyn Measure {
        &self.0
    }
}

/// 毎回の呼び出しで外から渡すもの。
pub struct Env<'a> {
    /// 表示の問い合わせ
    pub layout: &'a dyn LayoutQuery,
    /// 今の時刻 (試験を決定的にするため外から渡す)
    pub now: Instant,
}

impl std::fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Env").field("now", &self.now).finish()
    }
}

/// Core への入力。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum CoreEvent {
    /// フロントエンドからの入力
    Ui(Event),
    /// サービスからのイベント
    Service(ServiceEvent),
}

/// Core の効果。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum CoreEffect {
    /// フロントエンド向け
    Ui(Effect),
    /// サービス向け
    Service(ServiceEffect),
}

/// ジョブの目的 (結果をどう扱うか)。
#[derive(Debug, Clone)]
pub(crate) enum JobPurpose {
    /// 開く
    Open,
    /// 別の文字コードで開き直す
    Reopen,
    /// 読み直す
    Reload,
    /// 保存。`then` は成功したときの続き
    Save { then: Option<AfterSave> },
    /// 外部の変更の確かめ
    CheckExternal,
    /// 一致を数える
    Count,
    /// すべて置換
    ReplaceAll,
    /// 差分
    Diff,
}

/// 保存に成功したときの続き。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AfterSave {
    /// 終了する
    Quit,
    /// 開く
    Open(PathBuf, Option<crate::encoding::TextEncoding>),
}

/// タイマーの目的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TimerPurpose {
    /// スワップを書く時機
    Swap(DocId),
    /// 一致を数え直す
    Recount,
}

/// 検索の状態。
#[derive(Debug, Clone, Default)]
pub(crate) struct SearchState {
    /// 条件
    pub query: crate::search::SearchQuery,
    /// 置換の文字列
    pub replacement: String,
    /// 組み立てた検索
    pub searcher: Option<crate::search::Searcher>,
    /// 一致 (元にした版番号と)。写せないほど古くなったら捨てる
    pub matches: Option<(u64, crate::search::Matches)>,
    /// 数えているジョブ
    pub count_job: Option<JobId>,
    /// 一致を見せるか (検索欄を閉じて Esc を押すまで)
    pub highlight: bool,
    /// 入力しながらの検索の起点
    pub origin: Option<usize>,
}

/// コアの本体。
#[derive(Debug)]
pub struct Core {
    pub(crate) settings: Settings,
    pub(crate) caps: Capabilities,
    pub(crate) registry: Registry,
    pub(crate) keymap: Keymap,
    pub(crate) docs: BTreeMap<DocId, Document>,
    pub(crate) views: BTreeMap<ViewId, View>,
    pub(crate) view: ViewId,
    /// 編集する文書 (差分の一時ビューを見ている間も、こちらが本体)
    pub(crate) main_doc: DocId,
    /// 差分の一時ビューを開く前の選択とスクロール
    pub(crate) main_view_state: Option<View>,
    pub(crate) input: Option<InputState>,
    pub(crate) confirms: VecDeque<ConfirmState>,
    pub(crate) menu: Option<MenuState>,
    pub(crate) help: Option<HelpState>,
    pub(crate) notice: Option<Notice>,
    pub(crate) search: SearchState,
    pub(crate) rows: u32,
    pub(crate) width: u32,
    next_id: u64,
    pub(crate) jobs: BTreeMap<JobId, JobPurpose>,
    pub(crate) timers: BTreeMap<TimerId, TimerPurpose>,
    pub(crate) out: Vec<CoreEffect>,
    pub(crate) redraw: bool,
    pub(crate) quit_requested: bool,
    /// 設定の場所など、ヘルプの末尾に添える行
    pub(crate) help_footer: Vec<Message>,
    /// 復旧の候補の待ち行列
    pub(crate) recovery: VecDeque<crate::jobs::RecoveryItem>,
    /// 復旧の確認を出しているか
    pub(crate) recovery_active: bool,
    /// 復旧の確認の後に開くファイル
    pub(crate) deferred_open: Option<(PathBuf, Option<crate::encoding::TextEncoding>)>,
    /// 最後の読み込みの要求 (確認の後に出し直す)
    pub(crate) last_load: Option<crate::jobs::LoadRequest>,
    /// 最後の保存の要求 (確認の後に出し直す)
    pub(crate) last_save: Option<(crate::jobs::SaveRequest, Option<AfterSave>)>,
    /// 保存のジョブの後に待たせた保存
    pub(crate) save_queued: Option<Option<AfterSave>>,
}

impl Core {
    /// 作る。新しい空の文書を1つ開いた状態にする (04 §8.1)。
    pub fn new(settings: Settings, keymap: Keymap, capabilities: Capabilities) -> Self {
        let mut core = Self {
            caps: capabilities,
            registry: Registry::new(),
            keymap,
            docs: BTreeMap::new(),
            views: BTreeMap::new(),
            view: ViewId(1),
            main_doc: DocId(1),
            main_view_state: None,
            input: None,
            confirms: VecDeque::new(),
            menu: None,
            help: None,
            notice: None,
            search: SearchState::default(),
            rows: 24,
            width: 80,
            next_id: 1,
            jobs: BTreeMap::new(),
            timers: BTreeMap::new(),
            out: Vec::new(),
            redraw: false,
            quit_requested: false,
            help_footer: Vec::new(),
            recovery: VecDeque::new(),
            recovery_active: false,
            deferred_open: None,
            last_load: None,
            last_save: None,
            save_queued: None,
            settings,
        };
        let doc = core.new_document();
        core.main_doc = doc;
        let vid = ViewId(core.alloc());
        core.views.insert(vid, View::new(vid, doc));
        core.view = vid;
        core
    }

    /// 設定。
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// コマンドの登録簿。
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// コマンドの登録簿 (拡張の登録に使う)。
    pub fn registry_mut(&mut self) -> &mut Registry {
        &mut self.registry
    }

    /// キー割り当て。
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// ヘルプの末尾に添える行 (設定の場所など。ADR-0041) を決める。
    pub fn set_help_footer(&mut self, footer: Vec<Message>) {
        self.help_footer = footer;
    }

    /// 能力。
    pub fn capabilities(&self) -> Capabilities {
        self.caps
    }

    /// 編集の領域のビュー。
    pub fn active_view(&self) -> ViewId {
        self.view
    }

    /// 編集する文書。
    pub fn main_document(&self) -> DocId {
        self.main_doc
    }

    /// 文書を読む (試験と問い合わせ用)。
    pub fn document(&self, id: DocId) -> Option<&Document> {
        self.docs.get(&id)
    }

    /// ビューを読む。
    pub fn view_state(&self, id: ViewId) -> Option<&View> {
        self.views.get(&id)
    }

    /// 未保存の文書があるか (コンソールを閉じるときなど)。
    pub fn has_unsaved(&self) -> bool {
        self.docs.values().any(Document::is_modified)
    }

    pub(crate) fn alloc(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub(crate) fn new_document(&mut self) -> DocId {
        let id = DocId(self.alloc());
        let doc = Document::new(
            id,
            self.settings.eol_default,
            self.settings.undo_max_entries,
            self.settings.undo_max_bytes,
        );
        self.docs.insert(id, doc);
        id
    }

    pub(crate) fn display_options(&self) -> DisplayOptions {
        self.settings.display_options()
    }

    /// 1つの入力を処理して、効果を返す。
    pub fn handle(&mut self, event: CoreEvent, env: &Env<'_>) -> Vec<CoreEffect> {
        self.redraw = false;
        match event {
            CoreEvent::Ui(e) => self.handle_ui(e, env),
            CoreEvent::Service(e) => self.handle_service(e, env),
        }
        if self.redraw {
            self.out.push(CoreEffect::Ui(Effect::Redraw(Vec::new())));
        }
        std::mem::take(&mut self.out)
    }

    /// 見えている範囲の表示モデル。
    pub fn view(&self, request: &ViewRequest, env: &Env<'_>) -> ViewModel {
        crate::render::view_model(self, request, env)
    }

    /// 画面全体の構成。
    pub fn shell(&self) -> evo_ui::ShellModel {
        crate::render::shell_model(self)
    }

    pub(crate) fn emit_ui(&mut self, e: Effect) {
        self.out.push(CoreEffect::Ui(e));
    }

    pub(crate) fn emit(&mut self, e: ServiceEffect) {
        self.out.push(CoreEffect::Service(e));
    }

    /// 利用者に知らせる (ステータスにも出す)。
    pub(crate) fn notify(&mut self, notice: Notice) {
        self.notice = Some(notice.clone());
        self.emit_ui(Effect::Notice(notice));
        self.redraw = true;
    }

    pub(crate) fn info(&mut self, id: &str) {
        self.notify(Notice::info(Message::new(id)));
    }

    pub(crate) fn warn(&mut self, m: Message) {
        self.notify(Notice::warning(m));
    }

    pub(crate) fn start_job(&mut self, doc: DocId, kind: JobKind, purpose: JobPurpose) -> JobId {
        let id = JobId(self.alloc());
        let version = self.docs.get(&doc).map_or(0, |d| d.version);
        self.jobs.insert(id, purpose);
        self.emit(ServiceEffect::Job(JobRequest {
            id,
            doc,
            version,
            kind,
        }));
        id
    }

    pub(crate) fn cancel_job(&mut self, id: JobId) {
        if self.jobs.remove(&id).is_some() {
            self.emit(ServiceEffect::CancelJob(id));
        }
    }

    pub(crate) fn set_timer(&mut self, purpose: TimerPurpose, at: Instant) {
        // 同じ目的のタイマーは1つにする
        self.timers.retain(|_, p| *p != purpose);
        let id = TimerId(self.alloc());
        self.timers.insert(id, purpose);
        self.emit(ServiceEffect::Timer { id, at });
    }

    /// 今のフォーカスの文脈 (05 §2.3)。
    pub(crate) fn context(&self) -> Context {
        if !self.confirms.is_empty() {
            Context::Confirm
        } else if self.menu.is_some() || self.help.is_some() {
            Context::Menu
        } else if self.input.is_some() {
            Context::Input
        } else {
            Context::Editor
        }
    }

    pub(crate) fn cur_view(&self) -> &View {
        &self.views[&self.view]
    }

    pub(crate) fn cur_view_mut(&mut self) -> &mut View {
        self.views.get_mut(&self.view).expect("ビューがある")
    }

    pub(crate) fn cur_doc(&self) -> &Document {
        &self.docs[&self.cur_view().doc]
    }

    pub(crate) fn main(&self) -> &Document {
        &self.docs[&self.main_doc]
    }

    pub(crate) fn main_mut(&mut self) -> &mut Document {
        self.docs.get_mut(&self.main_doc).expect("文書がある")
    }

    fn handle_ui(&mut self, e: Event, env: &Env<'_>) {
        match e {
            Event::Key(k) => {
                let chord = KeyChord::from_event(&k);
                let ctx = self.context();
                if let Some(b) = self.keymap.resolve(ctx, &chord).cloned() {
                    let req = CommandRequest::user(b.command, Invoker::Key).with_args(b.args);
                    self.command(req, env);
                } else if let evo_ui::KeyCode::Char(c) = k.code {
                    if !k.mods.ctrl && !k.mods.alt {
                        self.type_char(c, env);
                    } else if k.mods.ctrl && k.mods.alt && ctx != Context::Editor {
                        // AltGr で入る文字 (Ctrl+Alt と同じに見える)
                        self.type_char(c, env);
                    } else if k.mods.ctrl && k.mods.alt && self.cur_doc().is_editable() {
                        self.insert_typed(&c.to_string(), env);
                    }
                }
            }
            Event::Ime(ime) => self.handle_ime(ime, env),
            Event::Paste { text, source } => self.paste(text, source, env),
            Event::Pointer(p) => self.pointer(p, env),
            Event::Scroll { view, amount } => self.scroll(view, amount, env),
            Event::Resize { rows, width } => {
                self.rows = rows.max(1);
                self.width = width.max(1);
                self.ensure_visible(env);
                self.redraw = true;
            }
            Event::Focus(true) => self.check_external(),
            Event::Focus(false) => {}
            Event::Command(req) => self.command(req, env),
            Event::CapabilitiesChanged(c) => {
                self.caps = c;
                self.redraw = true;
            }
            _ => {}
        }
    }

    fn type_char(&mut self, c: char, env: &Env<'_>) {
        match self.context() {
            Context::Editor => {
                if self.cur_doc().is_editable() {
                    self.insert_typed(&c.to_string(), env);
                } else {
                    self.read_only_notice();
                }
            }
            Context::Input => self.input_insert(&c.to_string(), env),
            Context::Confirm => self.confirm_hotkey(c, env),
            Context::Menu => self.menu_hotkey(c, env),
        }
    }

    fn handle_ime(&mut self, ime: ImeEvent, env: &Env<'_>) {
        match ime {
            ImeEvent::Preedit { text, cursor } => {
                if self.context() == Context::Editor && self.cur_doc().is_editable() {
                    self.cur_view_mut().preedit = if text.is_empty() {
                        None
                    } else {
                        let c = cursor.unwrap_or(text.len()).min(text.len());
                        Some((text, c))
                    };
                    self.redraw = true;
                }
            }
            ImeEvent::Commit { text } => {
                self.cur_view_mut().preedit = None;
                match self.context() {
                    Context::Editor if self.cur_doc().is_editable() => {
                        // IME の確定は1回分 (04 §3)
                        let text = self.main().eol.normalize(&text);
                        self.replace_selection(&text, GroupKind::Other, Origin::User, env);
                    }
                    Context::Input => self.input_insert(&text, env),
                    _ => {}
                }
                self.redraw = true;
            }
            ImeEvent::Cancel => {
                self.cur_view_mut().preedit = None;
                self.redraw = true;
            }
            _ => {}
        }
    }

    fn paste(&mut self, text: String, _source: PasteSource, env: &Env<'_>) {
        match self.context() {
            Context::Editor => {
                if !self.cur_doc().is_editable() {
                    self.read_only_notice();
                    return;
                }
                // 改行は文書の改行に合わせる (ADR-0022 の補足)。貼り付けは1回分
                let text = self.main().eol.normalize(&text);
                self.replace_selection(&text, GroupKind::Other, Origin::User, env);
            }
            Context::Input => {
                let one_line = self.input.as_ref().is_some_and(|i| !i.allows_newline());
                let text = if one_line {
                    text.lines().next().unwrap_or("").to_string()
                } else {
                    text
                };
                self.input_insert(&text, env);
            }
            _ => {}
        }
    }

    fn pointer(&mut self, p: PointerEvent, env: &Env<'_>) {
        if p.button != PointerButton::Left || self.context() != Context::Editor {
            return;
        }
        if p.view != self.view {
            return;
        }
        let text = self.cur_doc().text.clone();
        let pos = p.pos.min(text.len_bytes());
        let pos = if evo_text::is_grapheme_boundary(&text, pos) {
            pos
        } else {
            evo_text::prev_grapheme_boundary(&text, pos)
        };
        let view = self.cur_view_mut();
        match p.kind {
            PointerKind::Press => {
                let anchor = if p.mods.shift {
                    view.selection.primary().anchor
                } else {
                    pos
                };
                view.selection = Selection::single(Range::new(anchor, pos));
                view.dragging = true;
            }
            PointerKind::Drag if view.dragging => {
                let anchor = view.selection.primary().anchor;
                view.selection = Selection::single(Range::new(anchor, pos));
            }
            PointerKind::Release => view.dragging = false,
            _ => {}
        }
        view.sticky_col = None;
        self.main_mut().history.seal();
        self.ensure_visible(env);
        self.redraw = true;
    }

    fn scroll(&mut self, view: ViewId, amount: ScrollAmount, _env: &Env<'_>) {
        if view != self.view && view != ViewId(0) {
            return;
        }
        if self.help.is_some() {
            if let (Some(h), ScrollAmount::Lines(n)) = (self.help.as_mut(), amount) {
                h.scroll = (h.scroll as i64 + n as i64).max(0) as u32;
            }
            self.redraw = true;
            return;
        }
        let lines = self.cur_doc().text.len_lines();
        let v = self.cur_view_mut();
        match amount {
            ScrollAmount::Lines(n) => {
                let max = lines.saturating_sub(1) as i64;
                v.scroll_line = (v.scroll_line as i64 + n as i64).clamp(0, max) as usize;
            }
            ScrollAmount::Columns(n) => {
                v.scroll_col = (v.scroll_col as i64 + n as i64).max(0) as u32;
            }
            _ => {}
        }
        self.redraw = true;
    }

    /// コマンドを実行する (05 §3.1)。キー、メニュー、外部からの操作は、すべてここを通る。
    pub(crate) fn command(&mut self, req: CommandRequest, env: &Env<'_>) {
        let id = req.id.as_str();
        if self.registry.get(id).is_none() {
            self.warn(
                Message::new("notice-unknown-command").arg("id", crate::sanitize::sanitize(id)),
            );
            return;
        }
        // メニューやヘルプから選んだコマンドは、閉じてから実行する
        if !id.starts_with("menu.") && self.context() == Context::Menu && id != "help.show" {
            self.menu = None;
            self.help = None;
        }
        self.redraw = true;
        let args = req.args.clone();
        match id {
            "app.quit" => self.quit(env),
            "file.open" => self.cmd_open(&args, env),
            "file.save" => self.cmd_save(None, env),
            "file.save_as" => self.cmd_save_as(&args, None, env),
            "file.reload" => self.cmd_reload(),
            "file.reopen_with_encoding" => self.cmd_reopen_with_encoding(&args, env),
            "file.set_save_encoding" => self.cmd_set_save_encoding(&args, env),
            "file.set_eol" => self.cmd_set_eol(&args, env),
            "file.cancel_load" => self.cmd_cancel_load(),
            "file.enable_editing" => self.cmd_enable_editing(),
            "edit.undo" => self.undo(env),
            "edit.redo" => self.redo(env),
            "edit.copy" => self.copy(false, env),
            "edit.cut" => self.copy(true, env),
            "edit.paste" => self.emit_ui(Effect::Clipboard(ClipboardRequest::Read)),
            "edit.select_all" => {
                if self.context() == Context::Input {
                    self.input_select_all();
                } else {
                    let len = self.cur_doc().text.len_bytes();
                    self.cur_view_mut().selection = Selection::single(Range::new(0, len));
                    self.main_mut().history.seal();
                }
            }
            "edit.indent" => self.indent(false, env),
            "edit.outdent" => self.indent(true, env),
            "edit.newline" => self.newline(env),
            "edit.delete_backward" => self.delete(false, false, env),
            "edit.delete_forward" => self.delete(true, false, env),
            "edit.delete_word_backward" => self.delete(false, true, env),
            "edit.delete_word_forward" => self.delete(true, true, env),
            "edit.insert_text" => {
                if let Some(t) = args.get("text").and_then(Value::as_str) {
                    if self.cur_doc().is_editable() {
                        let t = self.main().eol.normalize(t);
                        let origin = edit_origin(req.origin);
                        self.replace_selection(&t, GroupKind::Other, origin, env);
                    } else {
                        self.read_only_notice();
                    }
                }
            }
            "edit.apply" => self.cmd_apply(&req, env),
            "search.find" => self.open_find(false, &args, env),
            "search.replace" => self.open_find(true, &args, env),
            "search.next" => self.find_step(true, env),
            "search.previous" => self.find_step(false, env),
            "search.replace_one" => self.replace_one(env),
            "search.replace_all" => self.replace_all(),
            "search.toggle_case" => self.toggle_search(|q| q.case_sensitive ^= true, env),
            "search.toggle_word" => self.toggle_search(|q| q.whole_word ^= true, env),
            "search.toggle_regex" => self.toggle_search(|q| q.regex ^= true, env),
            "diff.with_saved" => self.cmd_diff_saved(),
            "diff.with_file" => self.cmd_diff_file(&args),
            "view.close_diff" => self.close_diff(env),
            "view.cancel" => self.view_cancel(env),
            "help.show" => self.toggle_help(),
            "menu.open" => self.open_menu(),
            _ if id.starts_with("cursor.") || id.starts_with("select.") => {
                self.cursor_command(id, env);
            }
            _ if id.starts_with("input.") => self.input_command(id, env),
            _ if id.starts_with("confirm.") => self.confirm_command(id, &args, env),
            _ if id.starts_with("menu.") => self.menu_command(id, env),
            _ => {
                // 拡張が登録した ID の実行は evo-app に任せる (ADR-0045)。v0.1 にはない
                self.warn(
                    Message::new("notice-unknown-command").arg("id", crate::sanitize::sanitize(id)),
                );
            }
        }
    }

    pub(crate) fn read_only_notice(&mut self) {
        let doc = self.cur_doc();
        let m = if doc.is_loading() {
            Message::new("notice-loading-readonly")
        } else if let Some(r) = &doc.read_only {
            Message::new("notice-readonly").arg("reason", r.message())
        } else {
            return;
        };
        self.notify(Notice::info(m));
    }

    // ---- 編集の土台 ----

    /// 変更を当て、履歴に入れる。`sel_after` は変更の後の選択。
    pub(crate) fn apply_change(
        &mut self,
        cs: ChangeSet,
        sel_after: Selection,
        kind: GroupKind,
        env: &Env<'_>,
    ) {
        if cs.is_identity() {
            return;
        }
        let sel_before = self.cur_view().selection.clone();
        let doc_id = self.main_doc;
        let doc = self.docs.get_mut(&doc_id).expect("文書がある");
        let protected = doc.saved_state;
        doc.history.record(
            cs.clone(),
            sel_before,
            sel_after.clone(),
            kind,
            env.now,
            protected,
        );
        doc.apply(&cs);
        doc.last_edit = Some(env.now);
        self.after_change(&cs, sel_after, env);
    }

    /// 本文が変わった後の共通の処理 (選択、検索の一致、スワップの時機)。
    pub(crate) fn after_change(&mut self, cs: &ChangeSet, sel_after: Selection, env: &Env<'_>) {
        let len = self.main().text.len_bytes();
        for v in self.views.values_mut() {
            if v.doc == self.main_doc {
                v.selection = v.selection.map(cs).clamp(len);
            }
        }
        if self.cur_view().doc == self.main_doc {
            self.cur_view_mut().selection = sel_after.clamp(len);
        }
        if let Some(state) = self.main_view_state.as_mut() {
            state.selection = state.selection.map(cs).clamp(len);
        }
        self.map_matches(cs, env);
        self.schedule_swap(env);
        self.cur_view_mut().sticky_col = None;
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 主選択を置き換える (入力、貼り付け、IME の確定)。
    pub(crate) fn replace_selection(
        &mut self,
        s: &str,
        kind: GroupKind,
        origin: Origin,
        env: &Env<'_>,
    ) {
        let sel = self.cur_view().selection.clone();
        let text = &self.main().text;
        let edits: Vec<Edit> = sel
            .ranges()
            .iter()
            .map(|r| Edit::new(r.start()..r.end(), s))
            .collect();
        let cs = ChangeSet::from_edits(text, origin, edits);
        // 新しいカーソルは各挿入の後ろ
        let mut delta: isize = 0;
        let mut ranges = Vec::new();
        for r in sel.ranges() {
            let start = (r.start() as isize + delta) as usize;
            let end = start + s.len();
            ranges.push(Range::point(end));
            delta += s.len() as isize - (r.end() - r.start()) as isize;
        }
        let after = Selection::new(ranges, sel.primary_index());
        self.apply_change(cs, after, kind, env);
    }

    fn insert_typed(&mut self, s: &str, env: &Env<'_>) {
        // 空白や改行の入力はまとまりを切る (04 §3)
        let ws = s.chars().all(char::is_whitespace);
        if ws {
            self.main_mut().history.seal();
        }
        self.replace_selection(s, GroupKind::Typing, Origin::User, env);
        if ws {
            self.main_mut().history.seal();
        }
    }

    /// 主カーソルが見えるようにスクロールする。
    pub(crate) fn ensure_visible(&mut self, env: &Env<'_>) {
        let rows = self.rows as usize;
        let width = self.width;
        let opts = self.display_options();
        let text = self.cur_doc().text.clone();
        let head = self
            .cur_view()
            .selection
            .primary()
            .head
            .min(text.len_bytes());
        let line = text.line_of(head);
        let col = self
            .cur_doc()
            .cols(&opts)
            .column_at(&text, head, &opts, env.layout.measure())
            .col;
        let v = self.cur_view_mut();
        if line < v.scroll_line {
            v.scroll_line = line;
        } else if line >= v.scroll_line + rows {
            v.scroll_line = line + 1 - rows;
        }
        let margin = (width / 8).min(8);
        if col < v.scroll_col {
            v.scroll_col = col.saturating_sub(margin);
        } else if col >= v.scroll_col + width {
            v.scroll_col = col + 1 + margin - width.min(col + 1 + margin);
        }
    }

    // ---- スワップの時機 (04 §6) ----

    pub(crate) fn schedule_swap(&mut self, env: &Env<'_>) {
        let doc = self.main();
        if !self.swap_allowed(doc) {
            return;
        }
        let delay = self.swap_delay(doc);
        let id = doc.id;
        self.set_timer(TimerPurpose::Swap(id), env.now + delay);
    }

    pub(crate) fn swap_delay(&self, doc: &Document) -> Duration {
        let base = Duration::from_millis(self.settings.swap_delay_ms);
        if doc.text.len_bytes() > crate::LARGE_FILE_BYTES {
            base.max(Duration::from_secs(self.settings.swap_large_interval_s))
        } else {
            base
        }
    }

    pub(crate) fn swap_allowed(&self, doc: &Document) -> bool {
        if doc.is_loading() || doc.diff_lines.is_some() {
            return false;
        }
        if matches!(
            doc.read_only,
            Some(
                crate::document::ReadOnly::LoadAborted
                    | crate::document::ReadOnly::RoundTrip { .. }
            )
        ) {
            return false;
        }
        match doc.file_name() {
            Some(name) => !self.settings.is_swap_excluded(&name),
            None => true,
        }
    }

    fn on_timer(&mut self, id: TimerId, env: &Env<'_>) {
        let Some(purpose) = self.timers.remove(&id) else {
            return;
        };
        match purpose {
            TimerPurpose::Swap(doc_id) => {
                let Some(doc) = self.docs.get(&doc_id) else {
                    return;
                };
                if !self.swap_allowed(doc) || !doc.is_modified() {
                    return;
                }
                if doc.swapped_version == Some(doc.version) {
                    return;
                }
                let delay = self.swap_delay(doc);
                if let Some(last) = doc.last_edit
                    && env.now < last + delay
                {
                    // まだ編集が続いている
                    let at = last + delay;
                    self.set_timer(TimerPurpose::Swap(doc_id), at);
                    return;
                }
                let req = crate::jobs::SwapRequest::Write {
                    doc: doc_id,
                    version: doc.version,
                    text: doc.text.clone(),
                    meta: crate::jobs::SwapMeta {
                        path: doc.path.clone(),
                        encoding: doc.encoding,
                        bom: doc.bom,
                        original_hash: doc.record.map(|r| r.hash),
                    },
                };
                let v = doc.version;
                if let Some(d) = self.docs.get_mut(&doc_id) {
                    d.swapped_version = Some(v);
                }
                self.emit(ServiceEffect::Swap(req));
            }
            TimerPurpose::Recount => self.recount(),
        }
    }

    /// スワップを消す (保存した、変更がなくなった。ADR-0044)。
    pub(crate) fn delete_swap(&mut self, doc_id: DocId, up_to: u64) {
        if let Some(d) = self.docs.get_mut(&doc_id) {
            if d.swapped_version.is_none() {
                return;
            }
            if d.swapped_version.is_some_and(|v| v <= up_to) {
                d.swapped_version = None;
            }
        }
        self.emit(ServiceEffect::Swap(crate::jobs::SwapRequest::Delete {
            doc: doc_id,
            up_to,
        }));
    }

    fn handle_service(&mut self, e: ServiceEvent, env: &Env<'_>) {
        match e {
            ServiceEvent::JobDone {
                id,
                doc,
                version,
                outcome,
            } => {
                let Some(purpose) = self.jobs.remove(&id) else {
                    return; // 取り消したジョブ
                };
                self.job_done(id, doc, version, purpose, outcome, env);
                self.redraw = true;
            }
            ServiceEvent::Progress {
                id,
                doc,
                done,
                total,
                preview,
            } => {
                if !self.jobs.contains_key(&id) {
                    return;
                }
                if let Some(d) = self.docs.get_mut(&doc)
                    && let DocState::Loading { job, .. } = d.state
                    && job == id
                {
                    d.state = DocState::Loading { job, done, total };
                    if let Some(p) = preview {
                        d.set_text(p);
                    }
                    self.redraw = true;
                }
            }
            ServiceEvent::Timer(id) => self.on_timer(id, env),
            ServiceEvent::SwapStatus { doc, ok } => {
                if let Some(d) = self.docs.get_mut(&doc)
                    && d.swap_unavailable == ok
                {
                    d.swap_unavailable = !ok;
                    self.redraw = true;
                }
            }
            ServiceEvent::Recovery(items) => self.recovery_found(items, env),
            ServiceEvent::Notice(n) => self.notify(n),
        }
    }

    // ---- 終了 (04 §8.6) ----

    fn quit(&mut self, env: &Env<'_>) {
        if self.main().is_loading() {
            // 読み込み中は保存できないので、取り消して終わる
            if let DocState::Loading { job, .. } = self.main().state {
                self.cancel_job(job);
            }
        }
        if self.main().is_modified() && !self.main().is_loading() {
            self.ask_save_before(crate::ui::Pending::Quit, env);
            return;
        }
        self.finish_quit();
    }

    pub(crate) fn finish_quit(&mut self) {
        self.quit_requested = true;
        self.emit_ui(Effect::Quit);
    }
}

pub(crate) fn edit_origin(o: EditOrigin) -> Origin {
    match o {
        EditOrigin::User => Origin::User,
        EditOrigin::Ai => Origin::Ai,
        EditOrigin::Agent => Origin::Agent,
        EditOrigin::Lsp => Origin::Lsp,
        EditOrigin::External => Origin::External,
        _ => Origin::User,
    }
}

/// 位置をテキストの中に収めて、書記素の境界にそろえる。
pub(crate) fn snap(text: &Text, pos: usize) -> usize {
    let pos = pos.min(text.len_bytes());
    if evo_text::is_grapheme_boundary(text, pos) {
        pos
    } else {
        evo_text::prev_grapheme_boundary(text, pos)
    }
}

//! 開く、保存、読み直し、文字コードと改行、差分、復旧 (04 §4〜§8)。

use std::path::{Path, PathBuf};

use evo_text::{ChangeSet, Edit, Eol, Origin, Selection, Text};
use evo_ui::{InputKind, Message, Notice, Value};

use crate::core::{AfterSave, Core, Env, JobPurpose};
use crate::document::{DocState, ReadOnly};
use crate::encoding::TextEncoding;
use crate::history::GroupKind;
use crate::jobs::{
    DiffResult, DiffSource, DocId, ExternalState, FileChange, JobId, JobKind, JobOutcome,
    LoadError, LoadRequest, Loaded, MarkerState, RecoveryAction, RecoveryItem, SaveFailKind,
    SaveFailure, SaveRequest, Saved, ServiceEffect,
};
use crate::paths::same as same_path;
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState, Field, InputPurpose, InputState};

/// 上限を超えた1行のバイト数 (ADR-0033。M1 で見直す)。
pub const LONG_LINE_BYTES: usize = 100_000;

/// 開けなかった、読み直せなかったわけの知らせ (04 §8.3)。
pub(crate) fn open_error(e: &LoadError, path: String) -> Message {
    match e {
        LoadError::NotFound => Message::new("notice-file-missing").arg("path", path),
        LoadError::IsDirectory => Message::new("notice-open-directory").arg("path", path),
        LoadError::Denied(s) => Message::new("notice-open-denied")
            .arg("path", path)
            .arg("reason", sanitize(s)),
        LoadError::Locked => Message::new("notice-open-locked").arg("path", path),
        LoadError::ReservedName => Message::new("notice-open-reserved").arg("path", path),
        LoadError::NotRegular => Message::new("notice-open-not-regular").arg("path", path),
        LoadError::ChangedDuringLoad => Message::new("notice-load-changed").arg("path", path),
        LoadError::Other(s) => Message::new("notice-open-failed")
            .arg("path", path)
            .arg("reason", sanitize(s)),
        LoadError::Binary | LoadError::ConfirmEncoding(_) => Message::new("notice-open-failed")
            .arg("path", path)
            .arg("reason", ""),
    }
}

impl Core {
    /// 今の文書のパス (知らせに出す形)。
    pub(crate) fn main_path_name(&self) -> String {
        self.main()
            .path
            .as_ref()
            .map(|p| sanitize(&p.to_string_lossy()))
            .unwrap_or_default()
    }

    // ---- 開く (04 §8.3) ----

    /// 設定ファイルをタブで開く (`settings.open`。06 §6.5)。
    pub(crate) fn cmd_open_settings(&mut self, env: &Env<'_>) {
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        self.request_open(dir.join("config.toml"), None, false, env);
    }

    /// `keymap.toml` をタブで開く (`settings.open_keymap`。ADR-0078)。
    pub(crate) fn cmd_open_keymap(&mut self, env: &Env<'_>) {
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        self.request_open(dir.join("keymap.toml"), None, false, env);
    }

    /// 今効いているキーを、`keymap.toml` に貼れる形で新しいタブに出す (`help.keys`。ADR-0078)。
    pub(crate) fn cmd_help_keys(&mut self, env: &Env<'_>) {
        let text = self.keymap.to_toml();
        self.cmd_new(env);
        let doc = self.cur_view().doc;
        if let Some(d) = self.docs.get_mut(&doc) {
            d.set_text(evo_text::Text::from_str(&text));
            d.title = Some(Message::new("title-keys"));
        }
        self.set_language(doc, crate::language::by_id("toml"));
        self.redraw = true;
    }

    pub(crate) fn cmd_open(&mut self, args: &Value, env: &Env<'_>) {
        let enc = args
            .get("encoding")
            .and_then(Value::as_str)
            .and_then(TextEncoding::from_label);
        let flag = |key: &str| args.get(key).and_then(Value::as_bool).unwrap_or(false);
        let background = flag("background");
        if flag("stdin") {
            // 起動の引数の `-` (04 §8.9)
            self.open_request(
                OpenRequest {
                    path: PathBuf::new(),
                    encoding: enc,
                    background,
                    goto: None,
                    mode: OpenMode::Stdin,
                },
                env,
            );
            return;
        }
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            // 行と桁は1から数える
            let number = |key: &str| {
                args.get(key)
                    .and_then(Value::as_i64)
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| *n > 0)
            };
            let goto = number("line").map(|l| (l - 1, number("column").map(|c| c - 1)));
            let path = self.input_path(p);
            self.open_request(
                OpenRequest {
                    path,
                    encoding: enc,
                    background,
                    goto,
                    mode: if flag("follow") {
                        OpenMode::Follow
                    } else {
                        OpenMode::Normal
                    },
                },
                env,
            );
            return;
        }
        let start = self
            .main()
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|d| {
                let mut s = d.to_string_lossy().into_owned();
                if !s.is_empty() && !s.ends_with(['\\', '/']) {
                    s.push(std::path::MAIN_SEPARATOR);
                }
                s
            })
            .unwrap_or_default();
        self.open_input(InputState::new(
            InputKind::OpenPath,
            InputPurpose::Open,
            vec![Field::new("input-path", start)],
        ));
    }

    /// 開く。新しいタブで開き、すでに同じ区画で開いていればそのタブを前に出す (05 §2.5.3)。
    /// `background` なら、区画の最後に足して前に出さない (コマンドラインの2つ目以降)。
    pub(crate) fn request_open(
        &mut self,
        path: PathBuf,
        enc: Option<TextEncoding>,
        background: bool,
        env: &Env<'_>,
    ) {
        self.open_request(
            OpenRequest {
                path,
                encoding: enc,
                background,
                goto: None,
                mode: OpenMode::Normal,
            },
            env,
        );
    }

    /// 開く。`goto` があれば、読み終えてからその行と桁へ動かす (v0.6.8。04 §8.1)。
    pub(crate) fn open_request(&mut self, open: OpenRequest, env: &Env<'_>) {
        if self.recovery_active || !self.recovery.is_empty() {
            // 復元するかを先に尋ねる (04 §8.2 の手順 7)
            self.deferred_open.push(open);
            return;
        }
        let OpenRequest {
            path,
            encoding: enc,
            background,
            goto,
            mode,
        } = open;
        if mode == OpenMode::Stdin {
            self.open_stdin(enc, background, env);
            return;
        }
        self.target = None;
        let pane = self.pane().tabs.clone();
        if let Some(v) = pane.iter().copied().find(|v| {
            self.views.get(v).is_some_and(|v| {
                v.source.is_none()
                    && self.docs[&v.doc]
                        .path
                        .as_deref()
                        .is_some_and(|p| same_path(p, &path))
            })
        }) {
            if !background {
                self.show_view(v);
                if let Some((line, column)) = goto {
                    if self.main().is_loading() {
                        self.main_mut().pending_goto_char = goto;
                    } else {
                        self.goto_line_char(line, column, env);
                    }
                }
            }
            let doc = self.views[&v].doc;
            let d = &self.docs[&doc];
            if mode == OpenMode::Follow && d.follow.is_none() && !d.is_loading() && !d.is_modified()
            {
                self.start_follow(doc, enc, enc.is_some(), env);
            }
            return;
        }
        let req = LoadRequest {
            path,
            encoding: enc,
            hint: None,
            allow_binary: false,
            allow_other_encoding: false,
            reload_from: None,
        };
        // 何も書いていない名前のない文書のタブは、そのまま使う
        let reuse = !background && self.cur_view().source.is_none() && self.main().is_pristine();
        let start = |c: &mut Self| {
            if mode == OpenMode::Follow {
                let doc = c.main_id();
                c.main_mut().path = Some(req.path);
                c.request_editorconfig(doc);
                c.start_follow(doc, enc, enc.is_some(), env);
            } else {
                c.load_with(req);
                c.main_mut().pending_goto_char = goto;
            }
        };
        if reuse {
            self.replace_main_document();
            start(self);
        } else {
            let doc = self.new_document();
            let vid = evo_ui::ViewId(self.alloc());
            self.views.insert(vid, self.new_view(vid, doc));
            if background {
                self.pane_mut().tabs.push(vid);
            } else {
                self.open_tab(vid);
            }
            self.with_doc(doc, start);
        }
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 編集する文書を新しい空の文書に入れ替える。
    pub(crate) fn replace_main_document(&mut self) {
        let old = self.main_id();
        let vid = self.active_view();
        let doc = self.new_document();
        self.views.insert(vid, self.new_view(vid, doc));
        self.target = self.target.map(|_| doc);
        self.release_document(old);
    }

    /// 読み込みのジョブを出す (編集する文書へ)。
    pub(crate) fn load_with(&mut self, req: LoadRequest) {
        let doc = self.main_id();
        self.main_mut().last_load = Some(req.clone());
        let job = self.start_job(doc, JobKind::Load(req.clone()), JobPurpose::Open);
        let d = self.main_mut();
        d.path = Some(req.path);
        d.state = DocState::Loading {
            job,
            done: 0,
            total: 0,
        };
        self.request_editorconfig(doc);
        self.redraw = true;
    }

    pub(crate) fn apply_loaded(&mut self, l: Loaded) {
        let max_entries = self.settings.undo_max_entries;
        let max_bytes = self.settings.undo_max_bytes;
        let main = self.main_id();
        let lang = self.language_for(&self.docs[&main], &l.text);
        let default_eol = self.settings.for_language(lang.map(|x| x.id)).eol_default;
        let large = l.text.len_bytes() > crate::LARGE_FILE_BYTES;
        let long_lines = l.max_line_len > LONG_LINE_BYTES;
        let unfaithful = ReadOnly::of_loaded(&l);
        let indent = crate::indent::detect(&l.text);
        let d = self.main_mut();
        d.indent = indent;
        d.reset_text(l.text, max_entries, max_bytes);
        d.encoding = l.encoding;
        d.bom = l.bom;
        d.eol = l.eols.dominant(default_eol);
        d.eol_mixed = l.eols.is_mixed();
        d.record = Some(l.record);
        d.low_confidence = l.low_confidence;
        d.state = DocState::Ready;
        d.syntax.too_large = large;
        d.syntax.long_lines = long_lines;
        d.ignored_external = None;
        d.read_only = unfaithful
            .clone()
            .or(l.other_process.then_some(ReadOnly::OtherProcess));
        self.set_language(main, lang);
        for v in self.views.values_mut().filter(|v| v.doc == main) {
            v.selection = Selection::point(0);
            v.scroll_line = 0;
            v.scroll_off = 0;
            v.scroll_col = 0;
        }
        if let Some(ReadOnly::RoundTrip { line, column }) = unfaithful {
            self.warn(
                Message::new("notice-roundtrip-failed")
                    .arg("line", line)
                    .arg("column", column),
            );
        } else if let Some(ReadOnly::MixedCodes { line, column }) = unfaithful {
            self.warn(
                Message::new("notice-mixed-codes")
                    .arg("line", line)
                    .arg("column", column),
            );
        } else if l.other_process {
            self.warn(Message::new("notice-other-process"));
        } else if l.low_confidence {
            self.warn(Message::new("notice-low-confidence").arg("encoding", l.encoding.name()));
        }
        if large {
            self.notice_info(Message::new("notice-large-file"));
        }
    }

    fn load_failed(&mut self, e: LoadError) {
        let path = self.main().path.clone();
        let name = path
            .as_ref()
            .map(|p| sanitize(&p.to_string_lossy()))
            .unwrap_or_default();
        let req = self.main().last_load.clone();
        match e {
            LoadError::NotFound if self.recent_missing() => {}
            LoadError::NotFound => {
                // 存在しないパスは新規ファイルとして開く (04 §8.3)
                let d = self.main_mut();
                d.state = DocState::Ready;
                d.set_text(Text::new());
                d.record = None;
                d.pending_goto_char = None;
                let id = d.id;
                self.detect_language(id);
                let eol = self.doc_settings(&self.docs[&id]).eol_default;
                let d = self.docs.get_mut(&id).expect("ある");
                d.eol = eol;
                if let Some(t) = d.template.take() {
                    // 書き方の例を入れておく。保存するまで、ファイルは作らない
                    d.set_text(Text::from_str(&eol.normalize(t)));
                    d.saved_state = None;
                }
                self.notice_info(Message::new("notice-new-file").arg("path", name));
            }
            LoadError::Binary => {
                self.reset_failed_load();
                if let Some(mut r) = req {
                    r.allow_binary = true;
                    self.push_confirm(ConfirmState::new(
                        Message::new("confirm-binary").arg("path", name),
                        vec![
                            ("choice-open-as-text", ConfirmAction::LoadWith(Box::new(r))),
                            ("choice-dont-open", ConfirmAction::Cancel),
                        ],
                    ));
                }
            }
            LoadError::ConfirmEncoding(candidates) => {
                self.reset_failed_load();
                if let Some(r) = req {
                    let mut c = ConfirmState::new(
                        Message::new("confirm-other-encoding").arg("path", name),
                        vec![("choice-dont-open", ConfirmAction::Cancel)],
                    );
                    let open = candidates.into_iter().map(|(enc, sample)| {
                        let mut r = r.clone();
                        r.allow_other_encoding = true;
                        r.encoding = Some(enc);
                        (
                            Message::new("choice-open-encoding")
                                .arg("encoding", enc.name())
                                .arg("sample", sanitize(&sample)),
                            ConfirmAction::LoadWith(Box::new(r)),
                        )
                    });
                    c.choices.splice(0..0, open);
                    self.push_confirm(c);
                }
            }
            LoadError::ChangedDuringLoad => {
                let d = self.main_mut();
                d.state = DocState::Ready;
                d.read_only = Some(ReadOnly::LoadAborted);
                // 書き足され続けるファイル (ログなど) は、末尾を追えば開ける (04 §5.7)
                let key = self.first_key("view.toggle_follow");
                self.warn(
                    Message::new("notice-load-changed-follow")
                        .arg("path", name)
                        .arg("key", key),
                );
            }
            LoadError::IsDirectory if path.is_some() => {
                // フォルダはツリーの根にする (04 §8.3、ADR-0054)。空になったタブは、
                // 区画にほかのタブがあれば閉じる
                self.reset_failed_load();
                let id = self.main_id();
                let extra: Vec<evo_ui::ViewId> = self
                    .panes
                    .values()
                    .filter(|p| p.tabs.len() > 1)
                    .flat_map(|p| p.tabs.iter().copied())
                    .filter(|v| self.views.get(v).is_some_and(|v| v.doc == id))
                    .collect();
                for v in extra {
                    self.close_view(v);
                }
                if let Some(p) = path {
                    self.open_folder(p);
                }
            }
            other => {
                self.reset_failed_load();
                self.notify(Notice::error(open_error(&other, name)));
            }
        }
    }

    /// 開けなかった文書を、名前のない空の文書に戻す。
    fn reset_failed_load(&mut self) {
        let d = self.main_mut();
        d.state = DocState::Ready;
        d.path = None;
        d.set_text(Text::new());
        d.record = None;
        d.pending_goto_char = None;
        let id = d.id;
        self.detect_language(id);
    }

    // ---- 保存 (04 §5) ----

    pub(crate) fn cmd_save(&mut self, then: Option<AfterSave>, env: &Env<'_>) {
        if !self.can_save() {
            return;
        }
        if self.main().saving.is_some() {
            // 保存のジョブは文書ごとに1つ。前のジョブが終わるまで待たせる (ADR-0044)
            self.main_mut().save_queued = Some(then);
            return;
        }
        let Some(path) = self.main().path.clone() else {
            self.cmd_save_as(&Value::Null, then, env);
            return;
        };
        if self.format_before_save(&then, env) {
            // 整形の答えを待つ。答えか時間切れで `save_now` に進む (v0.6.14。04 §11.3.1)
            return;
        }
        self.save_now(path, then, env);
    }

    /// 整えてから、今の本文を保存する。
    pub(crate) fn save_now(&mut self, path: PathBuf, then: Option<AfterSave>, env: &Env<'_>) {
        self.tidy_before_save(env);
        let doc = self.main();
        let req = SaveRequest {
            path,
            text: doc.text.clone(),
            encoding: doc.encoding,
            bom: doc.bom,
            record: doc.record,
            overwrite_external: false,
            recreate_missing: false,
            clear_readonly: false,
            replace_existing: false,
            history: None,
        };
        let req = self.with_history(req);
        self.start_save(req, then);
    }

    pub(crate) fn can_save(&mut self) -> bool {
        let doc = self.main();
        if doc.is_loading() {
            self.notice_info(Message::new("notice-save-loading"));
            return false;
        }
        if let Some(r) = &doc.read_only
            && !r.allows_save()
        {
            let m = r.message();
            self.warn(Message::new("notice-save-readonly").arg("reason", m));
            return false;
        }
        true
    }

    pub(crate) fn cmd_save_as(&mut self, args: &Value, then: Option<AfterSave>, env: &Env<'_>) {
        let _ = env;
        if !self.can_save() {
            return;
        }
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            self.save_to(self.input_path(p), then, false, env);
            return;
        }
        let start = self
            .main()
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.open_input(InputState::new(
            InputKind::SavePath,
            InputPurpose::SaveAs(then),
            vec![Field::new("input-path", start)],
        ));
    }

    /// 名前を付けて保存。
    pub(crate) fn save_to(
        &mut self,
        path: PathBuf,
        then: Option<AfterSave>,
        replace_existing: bool,
        env: &Env<'_>,
    ) {
        if !self.can_save() {
            return;
        }
        if self.main().saving.is_some() {
            self.notice_info(Message::new("notice-save-busy"));
            return;
        }
        self.tidy_before_save(env);
        let doc = self.main();
        let same = doc.path.as_deref().is_some_and(|p| same_path(p, &path));
        let req = SaveRequest {
            record: if same { doc.record } else { None },
            path,
            text: doc.text.clone(),
            encoding: doc.encoding,
            bom: doc.bom,
            overwrite_external: false,
            recreate_missing: false,
            clear_readonly: false,
            replace_existing: replace_existing || same,
            history: None,
        };
        let req = self.with_history(req);
        self.start_save(req, then);
    }

    /// 設定に従って、ローカルの履歴に写すかを決める (ADR-0065)。
    fn with_history(&self, mut req: SaveRequest) -> SaveRequest {
        let excluded = req
            .path
            .file_name()
            .is_some_and(|n| self.settings.is_swap_excluded(&n.to_string_lossy()));
        if self.settings.history_enabled && !excluded {
            req.history = Some(crate::jobs::HistoryLimits {
                max_versions: self.settings.history_max_versions,
                max_total: self.settings.history_max_total,
            });
        }
        req
    }

    fn start_save(&mut self, req: SaveRequest, then: Option<AfterSave>) {
        let doc_id = self.main_id();
        let state = self.main().history.state_id();
        // 本文は出し直すときに今のものにする (`save_with`)。持つと、その後の編集で古い本文が残り続ける
        let kept = SaveRequest {
            text: Text::new(),
            ..req.clone()
        };
        self.main_mut().last_save = Some((kept, then.clone()));
        let job = self.start_job(doc_id, JobKind::Save(req), JobPurpose::Save { then });
        self.main_mut().saving = Some((job, state));
        self.redraw = true;
    }

    /// 前回の保存の要求を、利用者の選んだ扱いで出し直す。
    pub(crate) fn save_with(&mut self, f: impl FnOnce(&mut SaveRequest)) {
        let Some((mut req, then)) = self.main().last_save.clone() else {
            return;
        };
        // 本文は今のものにする
        let doc = self.main();
        req.text = doc.text.clone();
        req.encoding = doc.encoding;
        req.bom = doc.bom;
        f(&mut req);
        self.start_save(req, then);
    }

    fn saved(
        &mut self,
        job: JobId,
        version: u64,
        s: Saved,
        then: Option<AfterSave>,
        env: &Env<'_>,
    ) {
        let path = self.main().last_save.as_ref().map(|(r, _)| r.path.clone());
        let d = self.main_mut();
        let state = match d.saving.take() {
            Some((j, state)) if j == job => state,
            _ => return,
        };
        // 保存した時点を履歴の位置で記録する (ADR-0044)
        d.saved_state = Some(state);
        d.record = Some(s.record);
        let renamed = path.is_some() && d.path != path;
        if let Some(p) = path {
            d.path = Some(p);
        }
        let id = d.id;
        self.on_doc_saved(id, version, renamed, env);
        for n in s.notes {
            self.notify(n);
        }
        if then != Some(AfterSave::All) || !self.save_all_step(true) {
            self.notice_info(Message::new("notice-saved"));
        }
        if self.docs[&id]
            .path
            .as_deref()
            .is_some_and(|p| self.is_config_path(p))
        {
            // 設定を保存したら、読み直して反映する (06 §6.5)
            self.emit(crate::jobs::ServiceEffect::ReloadConfig);
        }
        match then {
            Some(AfterSave::Quit) => {
                self.quit(env);
                return;
            }
            Some(AfterSave::CloseView(v)) => {
                self.target = None;
                self.close_tab(Some(v), env);
                return;
            }
            Some(AfterSave::ClosePane(p)) => {
                self.target = None;
                self.close_pane(Some(p), env);
                return;
            }
            Some(AfterSave::CloseOthers(v)) => {
                self.target = None;
                self.close_other_tabs(Some(v), env);
                return;
            }
            Some(AfterSave::All) => {}
            Some(AfterSave::GitPending) => {
                self.git_pending_check();
            }
            Some(AfterSave::TaskPending) => self.task_pending_check(),
            None => {}
        }
        if let Some(q) = self.main_mut().save_queued.take() {
            self.cmd_save(q, env);
        }
    }

    fn save_failed(&mut self, job: JobId, f: SaveFailure) {
        let d = self.main_mut();
        if !matches!(d.saving, Some((j, _)) if j == job) {
            return;
        }
        d.saving = None;
        d.save_queued = None;
        if matches!(&d.last_save, Some((_, Some(AfterSave::All)))) {
            self.save_all_step(false);
        }
        self.git_pending_cancel();
        self.task_pending_cancel();
        self.convert_rescan();
        let name = self
            .main()
            .last_save
            .as_ref()
            .map(|(r, _)| sanitize(&r.path.to_string_lossy()))
            .unwrap_or_default();
        match f.kind {
            SaveFailKind::Unencodable(pos) => {
                let (line, column) = crate::render::line_col(&self.main().text, pos);
                let enc = self.main().encoding.name();
                self.push_confirm(ConfirmState::new(
                    Message::new("confirm-unencodable")
                        .arg("encoding", enc)
                        .arg("line", line)
                        .arg("column", column),
                    vec![
                        ("choice-goto", ConfirmAction::GotoPos(pos)),
                        ("choice-save-utf8", ConfirmAction::SaveAsUtf8),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                ));
            }
            SaveFailKind::ExternalChanged => {
                self.push_confirm(ConfirmState::new(
                    Message::new("confirm-external-changed-save").arg("path", name),
                    vec![
                        ("choice-show-diff", ConfirmAction::ShowSavedDiff),
                        ("choice-overwrite", ConfirmAction::SaveOverwrite),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                ));
            }
            SaveFailKind::OriginalMissing => {
                self.push_confirm(ConfirmState::new(
                    Message::new("confirm-original-missing").arg("path", name),
                    vec![
                        ("choice-recreate", ConfirmAction::SaveRecreate),
                        ("choice-save-as", ConfirmAction::SaveAs),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                ));
            }
            SaveFailKind::ReadOnlyFile => {
                self.push_confirm(ConfirmState::new(
                    Message::new("confirm-readonly-file").arg("path", name),
                    vec![
                        ("choice-clear-readonly", ConfirmAction::SaveClearReadonly),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                ));
            }
            SaveFailKind::Exists => {
                if let Some((req, then)) = self.main().last_save.clone() {
                    self.push_confirm(ConfirmState::new(
                        Message::new("confirm-replace-existing").arg("path", name),
                        vec![
                            (
                                "choice-overwrite",
                                ConfirmAction::SaveReplaceExisting(req.path, then),
                            ),
                            ("choice-cancel", ConfirmAction::Cancel),
                        ],
                    ));
                }
            }
            SaveFailKind::Plain { suggest_save_as } => {
                self.notify(Notice::error(f.message));
                if suggest_save_as {
                    self.notice_info_keep(Message::new("notice-suggest-save-as"));
                }
            }
        }
    }

    /// Notice を出すが、ステータスの文言は前のものを残す。
    fn notice_info_keep(&mut self, m: Message) {
        self.emit_ui(evo_ui::Effect::Notice(Notice::info(m)));
    }

    // ---- 読み直しと開き直し (04 §3、§4.5) ----

    pub(crate) fn cmd_reload(&mut self) {
        self.start_reload(false);
    }

    /// 読み直しのジョブを出す。`auto` は監視による自動の読み直し (04 §5.6)。
    fn start_reload(&mut self, auto: bool) {
        let doc = self.main();
        let Some(path) = doc.path.clone() else {
            self.notice_info(Message::new("notice-no-file"));
            return;
        };
        if doc.is_loading() || doc.follow.is_some() {
            return;
        }
        let req = LoadRequest {
            path,
            encoding: None,
            hint: Some(doc.encoding),
            allow_binary: true,
            allow_other_encoding: true,
            reload_from: Some(doc.text.clone()),
        };
        let id = doc.id;
        self.start_job(id, JobKind::Load(req), JobPurpose::Reload { auto });
    }

    fn reloaded(&mut self, version: u64, l: Loaded, auto: bool, env: &Env<'_>) {
        if version != self.main().version {
            if auto {
                // 読み直しの間に編集された。もう一度確かめる (未保存なら確認になる)
                let id = self.main_id();
                self.main_mut().ignored_external = None;
                self.check_external_doc(id);
            } else {
                self.warn(Message::new("notice-reload-stale"));
            }
            return;
        }
        if auto && !l.is_faithful() {
            // 往復の確認に失敗したら読み直さず、確認を出す (04 §5.6)
            self.confirm_external(l.record.stamp);
            return;
        }
        let Some(cs) = l.reload_changes.clone() else {
            return;
        };
        // ほかのプロセスがまだ開いていれば、読み取り専用のままにする (04 §6)
        let locked = l.other_process && self.main().read_only == Some(ReadOnly::OtherProcess);
        let read_only = ReadOnly::of_loaded(&l).or(locked.then_some(ReadOnly::OtherProcess));
        // 1回のトランザクションにし、undo で戻せる (04 §3)
        self.apply_carried(cs.with_origin(Origin::External), env);
        let d = self.main_mut();
        d.record = Some(l.record);
        d.saved_state = Some(d.history.state_id());
        d.ignored_external = None;
        d.external_pending = None;
        let changed = (d.encoding != l.encoding).then(|| l.encoding.name());
        d.encoding = l.encoding;
        d.bom = l.bom;
        d.low_confidence &= changed.is_none();
        d.read_only = read_only;
        let (id, v) = (d.id, d.version);
        self.delete_swap(id, v);
        if auto {
            let name = self
                .main()
                .file_name()
                .map(|n| sanitize(&n))
                .unwrap_or_default();
            self.notice_info(match changed {
                Some(e) => Message::new("notice-auto-reloaded-encoding")
                    .arg("name", name)
                    .arg("encoding", e),
                None => Message::new("notice-auto-reloaded").arg("name", name),
            });
        } else if let Some(e) = changed {
            self.notice_info(Message::new("notice-reloaded-encoding").arg("encoding", e));
        } else {
            self.notice_info(Message::new("notice-reloaded"));
        }
    }

    pub(crate) fn cmd_reopen_with_encoding(&mut self, args: &Value, env: &Env<'_>) {
        if self.main().path.is_none() {
            self.notice_info(Message::new("notice-no-file"));
            return;
        }
        if let Some(e) = args.get("encoding").and_then(Value::as_str) {
            match TextEncoding::parse_with_bom(e) {
                Some((enc, _)) => self.reopen_with(enc, env),
                None => self.warn(Message::new("notice-unknown-encoding").arg("name", sanitize(e))),
            }
            return;
        }
        let cur = self.main().encoding.label();
        self.open_input(InputState::new(
            InputKind::Encoding,
            InputPurpose::Reopen,
            vec![Field::new("input-encoding", cur)],
        ));
    }

    pub(crate) fn reopen_with(&mut self, enc: TextEncoding, env: &Env<'_>) {
        if self.main().follow.is_some() {
            // 追っている間は、新しい文字コードで追い直す (04 §5.7)
            let doc = self.main_id();
            self.start_follow(doc, Some(enc), true, env);
            return;
        }
        if self.main().is_modified() {
            self.push_confirm(ConfirmState::new(
                Message::new("confirm-reopen-discard").arg("encoding", enc.name()),
                vec![
                    ("choice-reopen-discard", ConfirmAction::Reopen(enc)),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            ));
            return;
        }
        self.reopen_now(enc);
    }

    pub(crate) fn reopen_now(&mut self, enc: TextEncoding) {
        let Some(path) = self.main().path.clone() else {
            return;
        };
        let req = LoadRequest {
            path,
            encoding: Some(enc),
            hint: None,
            allow_binary: true,
            allow_other_encoding: true,
            reload_from: None,
        };
        let doc = self.main_id();
        self.main_mut().last_load = Some(req.clone());
        let job = self.start_job(doc, JobKind::Load(req), JobPurpose::Reopen);
        self.main_mut().state = DocState::Loading {
            job,
            done: 0,
            total: 0,
        };
    }

    pub(crate) fn cmd_set_save_encoding(&mut self, args: &Value, _env: &Env<'_>) {
        if let Some(e) = args.get("encoding").and_then(Value::as_str) {
            match TextEncoding::parse_with_bom(e) {
                Some((enc, bom)) => {
                    let bom = args.get("bom").and_then(Value::as_bool).or(bom);
                    self.set_save_encoding(enc, bom);
                }
                None => self.warn(Message::new("notice-unknown-encoding").arg("name", sanitize(e))),
            }
            return;
        }
        let d = self.main();
        let cur = if d.bom {
            format!("{}-bom", d.encoding.label())
        } else {
            d.encoding.label()
        };
        self.open_input(InputState::new(
            InputKind::Encoding,
            InputPurpose::SaveEncoding,
            vec![Field::new("input-encoding", cur)],
        ));
    }

    pub(crate) fn set_save_encoding(&mut self, enc: TextEncoding, bom: Option<bool>) {
        let d = self.main_mut();
        d.encoding = d.encoding.changed_to(enc);
        d.bom = bom.unwrap_or(false) && enc.supports_bom();
        let label = if d.bom {
            format!("{} (BOM)", enc.name())
        } else {
            enc.name().to_string()
        };
        self.notice_info(Message::new("notice-save-encoding").arg("encoding", label));
    }

    // ---- 改行 (04 §8.5、ADR-0048) ----

    /// `file.set_eol`。ファイル全体の改行をそろえる。`align` が偽なら、新しく入れる改行だけを変える
    /// (ADR-0100)。
    pub(crate) fn cmd_set_eol(&mut self, args: &Value, env: &Env<'_>) {
        let eol = args
            .get("eol")
            .and_then(Value::as_str)
            .and_then(Eol::from_name);
        let align = args.get("align").and_then(Value::as_bool).unwrap_or(true);
        match eol {
            Some(e) => self.set_eol(e, align, env),
            None => self.ask_eol(align),
        }
    }

    /// 改行の種類を選んでもらう。
    pub(crate) fn ask_eol(&mut self, align: bool) {
        let (message, more) = if align {
            (
                "confirm-choose-eol",
                Some(("choice-eol-new-only", ConfirmAction::ChooseNewEol)),
            )
        } else {
            ("confirm-choose-new-eol", None)
        };
        let mut choices = vec![
            ("choice-eol-crlf", ConfirmAction::SetEol(Eol::CrLf, align)),
            ("choice-eol-lf", ConfirmAction::SetEol(Eol::Lf, align)),
            ("choice-eol-cr", ConfirmAction::SetEol(Eol::Cr, align)),
        ];
        choices.extend(more);
        choices.push(("choice-cancel", ConfirmAction::Cancel));
        self.push_confirm(ConfirmState::new(Message::new(message), choices));
    }

    pub(crate) fn set_eol(&mut self, eol: Eol, align: bool, env: &Env<'_>) {
        if align {
            if !self.cur_doc().is_editable() {
                self.read_only_notice();
                return;
            }
            let text = self.main().text.clone();
            let mut edits = Vec::new();
            for line in 0..text.len_lines() {
                if let Some(e) = text.line_eol(line)
                    && e != eol
                {
                    edits.push(Edit::new(
                        text.line_end(line)..text.line_end_with_eol(line),
                        eol.as_str(),
                    ));
                }
            }
            if !edits.is_empty() {
                let cs = ChangeSet::from_edits(&text, Origin::User, edits);
                let sel = self.cur_view().selection.map(&cs);
                let d = self.main_mut();
                d.history.seal();
                let before = (d.history.state_id(), d.eol, d.eol_mixed);
                // 改行だけを変える1回の編集 (undo 1回で戻せる。ADR-0048)
                self.apply_change(cs, sel, GroupKind::Other, env);
                let d = self.main_mut();
                d.history.note_eol(before, eol);
                d.history.seal();
            }
            self.main_mut().eol_mixed = false;
        }
        self.main_mut().eol = eol;
        let id = if align {
            "notice-eol-aligned"
        } else {
            "notice-eol-set"
        };
        self.notice_info(Message::new(id).arg("eol", eol.name().to_uppercase()));
    }

    // ---- 読み込みの取り消し、編集の許可 ----

    pub(crate) fn cmd_cancel_load(&mut self) {
        if !self.main().is_loading() {
            return;
        }
        if self.stdin_job(self.main_id()).is_some() {
            // もう一度は読めないので、捨てずに、そこまでの分を使う (04 §8.9)
            self.stop_stdin();
            return;
        }
        // 取り消した文書は閉じる (04 §4.4)
        let doc = self.main_id();
        let views: Vec<_> = self
            .views
            .values()
            .filter(|v| v.doc == doc)
            .map(|v| v.id)
            .collect();
        for v in views {
            self.close_view(v);
        }
        self.notice_info(Message::new("notice-load-cancelled"));
    }

    pub(crate) fn cmd_enable_editing(&mut self) {
        if self.main().follow.is_some() {
            self.stop_follow();
            return;
        }
        let Some(why) = self.main().read_only.clone() else {
            return;
        };
        if !why.can_enable_editing() {
            self.warn(Message::new("notice-cannot-enable-editing"));
            return;
        }
        self.main_mut().read_only = None;
        self.notice_info(Message::new(match why {
            ReadOnly::MixedCodes { .. } => "notice-mixed-codes-enabled",
            _ => "notice-editing-enabled",
        }));
    }

    // ---- 長い行の目印 (ADR-0033) ----

    /// 長い行の目印を作るジョブを出す。固定幅の計測のときだけ (計測をスレッドへ渡せるので)。
    pub(crate) fn start_marks(&mut self, doc: DocId, env: &Env<'_>) {
        let Some(measure) = env.layout.cells() else {
            return;
        };
        let opts = self.display_options_of(&self.docs[&doc]);
        let text = self.docs[&doc].text.clone();
        self.start_job(
            doc,
            JobKind::Marks {
                text,
                opts: opts.clone(),
                measure,
            },
            JobPurpose::Marks(doc, opts),
        );
    }

    // ---- 外部の変更 (NFR-106) ----

    /// すべての文書の外部の変更を確かめる (画面に戻った、監視があふれた)。
    pub(crate) fn check_all_external(&mut self) {
        let ids: Vec<DocId> = self.docs.keys().copied().collect();
        for id in ids {
            self.check_external_doc(id);
        }
    }

    /// 文書の外部の変更を確かめる。読み込みか保存の最中なら、終わってから確かめる (04 §5.6)。
    pub(crate) fn check_external_doc(&mut self, id: DocId) {
        let Some(doc) = self.docs.get_mut(&id) else {
            return;
        };
        if doc.path.is_none() || doc.follow.is_some() {
            return;
        }
        if doc.is_loading() || doc.saving.is_some() {
            doc.recheck = true;
            return;
        }
        let (Some(path), Some(record)) = (doc.path.clone(), doc.record) else {
            return;
        };
        if self
            .jobs
            .values()
            .any(|p| matches!(p, JobPurpose::CheckExternal(d) if *d == id))
        {
            return;
        }
        self.start_job(
            id,
            JobKind::CheckExternal { path, record },
            JobPurpose::CheckExternal(id),
        );
    }

    /// 監視の通知 (04 §5.6)。同じ文書への通知は、最後の通知から少し待って1回だけ確かめる。
    pub(crate) fn file_changed(&mut self, path: Option<PathBuf>, kind: FileChange, env: &Env<'_>) {
        let all = kind == FileChange::Overflow || path.is_none();
        if all || path.as_deref().is_some_and(|p| self.git_watch_hit(p)) {
            // Git の状態の変化 (04 §10.1)。まとめてから読み直す
            let at = env.now + std::time::Duration::from_millis(WATCH_DELAY_MS);
            self.set_timer(crate::core::TimerPurpose::GitChanged, at);
        }
        self.tree_file_changed(if all { None } else { path.as_deref() }, env.now);
        let ids: Vec<DocId> = self
            .docs
            .values()
            .filter(|d| match (&d.path, &path) {
                (None, _) => false,
                (Some(_), _) if all => true,
                (Some(a), Some(b)) => same_path(a, b),
                (Some(_), None) => false,
            })
            .map(|d| d.id)
            .collect();
        let at = env.now + std::time::Duration::from_millis(WATCH_DELAY_MS);
        for id in ids {
            self.set_timer(crate::core::TimerPurpose::Watch(id), at);
        }
    }

    /// 処理の後に、監視するフォルダと後ろのタブの確認を合わせる (04 §5.6)。
    pub(crate) fn after_handle(&mut self) {
        // セッションの復元で、まだ読んでいないタブを前に出した (04 §8.7)
        if self.target.is_none() {
            self.load_deferred();
        }
        let mut dirs: Vec<PathBuf> = self
            .docs
            .values()
            .filter(|d| d.deferred.is_none())
            .filter_map(|d| d.path.as_deref()?.parent().map(Path::to_path_buf))
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        if let Some(t) = &self.tree {
            dirs.extend(t.watched_dirs().iter().cloned());
        }
        dirs.extend(self.git_watched_dirs());
        dirs.sort();
        dirs.dedup();
        if dirs != self.watched {
            self.watched = dirs.clone();
            self.emit(ServiceEffect::Watch(dirs));
        }
        // 前に出したタブの文書に、後で出す確認が残っていれば出す
        if self.target.is_none() && !self.docs.is_empty() && !self.views.is_empty() {
            let id = self.main_id();
            if let Some(stamp) = self
                .docs
                .get_mut(&id)
                .and_then(|d| d.external_pending.take())
            {
                self.with_doc(id, |c| c.confirm_external(stamp));
            }
        }
        self.auto_close_tidy();
        self.fold_tidy();
        self.column_tidy();
        self.workspace_symbols_sync();
        self.sync_syntax();
        self.lsp_check_popups();
        self.snippet_tidy();
    }

    fn external_checked(&mut self, s: ExternalState) {
        let name = self
            .main()
            .path
            .as_ref()
            .map(|p| sanitize(&p.to_string_lossy()))
            .unwrap_or_default();
        match s {
            ExternalState::Unchanged => {}
            ExternalState::Changed(stamp) => {
                if self.main().ignored_external == Some(stamp) {
                    return;
                }
                self.main_mut().ignored_external = Some(stamp);
                if self.settings.auto_reload && !self.main().is_modified() {
                    self.start_reload(true);
                    return;
                }
                let id = self.main_id();
                let front = {
                    let v = self.cur_view();
                    v.source.unwrap_or(v.doc) == id
                };
                if front {
                    self.confirm_external(stamp);
                } else {
                    // 後ろのタブは、前に出したときに尋ねる (05 §2.5.3)
                    self.main_mut().external_pending = Some(stamp);
                    self.redraw = true;
                }
            }
            ExternalState::Missing => {
                let missing = crate::jobs::FileStamp {
                    size: u64::MAX,
                    ..Default::default()
                };
                if self.main().ignored_external == Some(missing) {
                    return;
                }
                self.main_mut().ignored_external = Some(missing);
                self.warn(Message::new("notice-file-missing").arg("path", name));
            }
        }
    }

    /// 外部の変更の確認を出す (読み直す / 差分を見る / 無視する)。
    fn confirm_external(&mut self, stamp: crate::jobs::FileStamp) {
        let name = self
            .main()
            .path
            .as_ref()
            .map(|p| sanitize(&p.to_string_lossy()))
            .unwrap_or_default();
        self.main_mut().external_pending = None;
        self.push_confirm(ConfirmState::new(
            Message::new("confirm-external-changed").arg("path", name),
            vec![
                ("choice-reload", ConfirmAction::Reload),
                ("choice-show-diff", ConfirmAction::ShowSavedDiff),
                ("choice-ignore", ConfirmAction::IgnoreExternal(stamp)),
            ],
        ));
    }

    // ---- 差分 (04 §7.1) ----

    pub(crate) fn cmd_diff_saved(&mut self) {
        let doc = self.main();
        let Some(path) = doc.path.clone() else {
            self.notice_info(Message::new("notice-no-file"));
            return;
        };
        let (id, text, encoding) = (doc.id, doc.text.clone(), doc.encoding);
        self.start_job(
            id,
            JobKind::Diff {
                text,
                other: DiffSource::Saved {
                    path: path.clone(),
                    encoding,
                },
            },
            JobPurpose::Diff(DiffSource::Saved { path, encoding }, None),
        );
    }

    pub(crate) fn cmd_diff_file(&mut self, args: &Value) {
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            self.start_diff_file(self.input_path(p));
            return;
        }
        self.open_input(InputState::new(
            InputKind::DiffPath,
            InputPurpose::DiffFile,
            vec![Field::new("input-path", String::new())],
        ));
    }

    pub(crate) fn start_diff_file(&mut self, path: PathBuf) {
        let doc = self.main();
        let (id, text) = (doc.id, doc.text.clone());
        self.start_job(
            id,
            JobKind::Diff {
                text,
                other: DiffSource::File(path.clone()),
            },
            JobPurpose::Diff(DiffSource::File(path), None),
        );
    }

    fn open_diff(
        &mut self,
        source: DocId,
        mut r: DiffResult,
        mut other: DiffSource,
        keep_line: Option<usize>,
        env: &Env<'_>,
    ) {
        self.close_diff(env);
        // 空白を無視する既定 (`diff.ignore_whitespace`。04 §10.7.8)
        let ignore_ws = self.settings.diff_ignore_whitespace;
        if ignore_ws {
            let left = match &other {
                DiffSource::Document(l) => self.docs.get(l).map_or(&r.left, |d| &d.text),
                _ => &r.left,
            };
            let right = r.right.as_ref().unwrap_or(&self.docs[&source].text);
            r.view = crate::diff::build_view_ignoring_whitespace(left, right);
            r.title = crate::diffedit::ws_title(r.title, true);
        }
        let id = self.new_document();
        let (rows, row_of) = crate::diff::align(&r.view.lines);
        if let Some(t) = r.right.clone()
            && let Some(d) = self.docs.get_mut(&source)
        {
            // HEAD と index の差分: 右は index の内容。改行も合わせる (取り消しで足す改行に使う)
            d.eol = t.count_eols().dominant(d.eol);
            d.set_text(t);
            if let Some((enc, bom)) = r.right_encoding {
                (d.encoding, d.bom) = (enc, bom);
            }
        }
        other.set_index_encoding(r.right_encoding);
        let extra = Box::new(crate::document::DiffExtra {
            inline: r.view.inline,
            rows,
            row_of,
            left: if matches!(other, DiffSource::Document(_)) {
                evo_text::Text::new()
            } else {
                r.left.clone()
            },
            other,
            ignore_ws,
        });
        let lines = std::sync::Arc::new(r.view.lines);
        let summary = Message::new("notice-diff-summary")
            .arg("added", r.view.added)
            .arg("removed", r.view.removed);
        if let Some(d) = self.docs.get_mut(&id) {
            d.set_text(r.view.text);
            d.read_only = Some(ReadOnly::Diff);
            d.role = crate::document::DocRole::Diff(Box::new(crate::document::DiffData {
                lines,
                extra,
            }));
            d.title = Some(r.title);
        }
        // 差分のビューは、今のタブの右に新しいタブで開く (05 §2.6)
        let vid = evo_ui::ViewId(self.alloc());
        let mut view = self.new_view(vid, id);
        view.source = Some(source);
        view.wrap = false;
        if let Some(line) = keep_line {
            // ハンクの操作の後は、同じあたりの行に戻る
            let text = &self.docs[&id].text;
            let l = line.min(text.len_lines().saturating_sub(1));
            view.selection = evo_text::Selection::point(text.line_start(l));
        }
        self.views.insert(vid, view);
        self.open_tab(vid);
        self.ensure_visible(env);
        if keep_line.is_none() {
            self.notice_info(summary);
        }
    }

    /// 前に出ているタブが差分のビューなら閉じる。
    pub(crate) fn close_diff(&mut self, env: &Env<'_>) {
        if self.cur_view().source.is_none() {
            return;
        }
        let vid = self.active_view();
        self.close_view(vid);
        self.ensure_visible(env);
        self.redraw = true;
    }

    // ---- タブ (05 §2.5.3) ----

    /// 前に出ている区画の、今のタブの右にビューを足して前に出す。
    pub(crate) fn open_tab(&mut self, vid: evo_ui::ViewId) {
        let p = self.pane_mut();
        let at = (p.active + 1).min(p.tabs.len());
        p.tabs.insert(at, vid);
        p.active = at;
        self.redraw = true;
    }

    /// ビューを閉じる。どのビューからも参照されなくなった文書は捨てる。
    /// 確認はしない (呼ぶ側が先に尋ねる)。
    pub(crate) fn close_view(&mut self, vid: evo_ui::ViewId) {
        self.remember_closed(vid);
        let Some(view) = self.views.remove(&vid) else {
            return;
        };
        let mut empty = None;
        for (id, p) in self.panes.iter_mut() {
            if let Some(i) = p.tabs.iter().position(|t| *t == vid) {
                p.tabs.remove(i);
                if p.active > i || p.active >= p.tabs.len() {
                    p.active = p.active.saturating_sub(1);
                }
                if p.tabs.is_empty() {
                    empty = Some(*id);
                }
            }
        }
        self.release_document(view.doc);
        // HEAD と index の差分の右 (index の内容の一時の文書) も捨てる
        if let Some(src) = view.source
            && self
                .docs
                .get(&src)
                .is_some_and(|d| matches!(d.role, crate::document::DocRole::GitIndex))
        {
            self.release_document(src);
        }
        if let Some(pane) = empty {
            if self.panes.len() > 1 {
                self.panes.remove(&pane);
                crate::workspace::remove(&mut self.layout, pane);
                if self.focus == pane {
                    self.focus = crate::workspace::panes(&self.layout)[0];
                }
            } else {
                // 最後のタブを閉じたら、名前のない空の文書を1つ開く (05 §2.5.3)
                let doc = self.new_document();
                let nv = evo_ui::ViewId(self.alloc());
                self.views.insert(nv, self.new_view(nv, doc));
                let p = self.panes.get_mut(&pane).expect("区画がある");
                p.tabs.push(nv);
                p.active = 0;
            }
        }
        self.redraw = true;
    }

    /// どのビューからも参照されなくなった文書を捨てる。走っているジョブの結果は捨てる。
    pub(crate) fn release_document(&mut self, doc: DocId) {
        if self
            .views
            .values()
            .any(|v| v.doc == doc || v.source == Some(doc))
        {
            return;
        }
        let Some(d) = self.docs.remove(&doc) else {
            return;
        };
        self.on_doc_closed(d);
    }

    // ---- ジョブの結果 ----

    pub(crate) fn job_done(
        &mut self,
        id: JobId,
        doc: DocId,
        version: u64,
        purpose: JobPurpose,
        outcome: JobOutcome,
        env: &Env<'_>,
    ) {
        if !self.docs.contains_key(&doc) {
            return; // 閉じた文書
        }
        match (purpose, outcome) {
            (_, JobOutcome::Cancelled) => {}
            (JobPurpose::Open | JobPurpose::Reopen, JobOutcome::Loaded(l)) => {
                let long = l.max_line_len >= crate::jobs::PREBUILD_MIN_LINE;
                self.apply_loaded(*l);
                self.on_doc_loaded(doc, long, env);
                // ツリーで2つのファイルを比べる途中 (v0.6.5)
                self.tree_compare_loaded();
            }
            (JobPurpose::Open, JobOutcome::LoadFailed(e)) => self.load_failed(e),
            (JobPurpose::Stdin, JobOutcome::Stdin(r)) => self.stdin_done(*r, env),
            (JobPurpose::FollowEnd(mark), JobOutcome::Loaded(l)) => {
                self.follow_ended(doc, mark, Ok(*l), env);
            }
            (JobPurpose::FollowEnd(mark), JobOutcome::LoadFailed(e)) => {
                self.follow_ended(doc, mark, Err(e), env);
            }
            (JobPurpose::Reopen, JobOutcome::LoadFailed(e)) => {
                self.main_mut().state = DocState::Ready;
                let name = self.main_path_name();
                self.notify(Notice::error(open_error(&e, name)));
            }
            (JobPurpose::Reload { auto }, JobOutcome::Loaded(l)) => {
                self.reloaded(version, *l, auto, env)
            }
            (JobPurpose::Reload { .. }, JobOutcome::LoadFailed(e)) => {
                let name = self.main_path_name();
                self.notify(Notice::error(open_error(&e, name)));
            }
            (JobPurpose::Save { then }, JobOutcome::Saved(s)) => {
                self.saved(id, version, s, then, env)
            }
            (JobPurpose::Save { .. }, JobOutcome::SaveFailed(f)) => self.save_failed(id, f),
            (JobPurpose::CheckExternal(_), JobOutcome::External(s)) => self.external_checked(s),
            (JobPurpose::Count, JobOutcome::Matches(m)) => {
                if self.main().count_job == Some(id) {
                    self.matches_done(version, m, env);
                }
            }
            (JobPurpose::History(d), JobOutcome::History(v)) => self.history_listed(d, v),
            (JobPurpose::ProjectReplace(open), JobOutcome::Replaced(closed)) => {
                self.project_replaced(*open, closed);
            }
            (JobPurpose::LspRename(open), JobOutcome::Replaced(closed)) => {
                self.lsp_renamed(*open, closed);
            }
            (JobPurpose::FolderConvert(open), JobOutcome::Replaced(closed)) => {
                self.folder_converted(*open, closed);
            }
            (JobPurpose::Unencodable(view, ver), JobOutcome::Unencodable(at)) => {
                self.unencodable_found(view, ver, at, env);
            }
            (JobPurpose::CountChars, JobOutcome::CharCounts(c)) => self.counted_chars(*c),
            (JobPurpose::ExtractLines(delim), JobOutcome::Extracted(r)) => {
                self.extracted(doc, delim, *r, env);
            }
            (JobPurpose::CharCheck(d, ranges), JobOutcome::CharCheck(found)) => {
                self.char_checked(d, version, ranges, *found);
            }
            (JobPurpose::Table(d), JobOutcome::Table(t)) => self.table_done(d, id, version, *t),
            (JobPurpose::EditorConfig(path), JobOutcome::EditorConfig(rules)) => {
                self.editorconfig_done(doc, &path, rules);
            }
            (JobPurpose::ReplaceAll, JobOutcome::ReplaceAll(r)) => {
                self.replace_all_done(version, r, env);
            }
            (JobPurpose::Diff(other, keep), JobOutcome::Diff(r)) => {
                self.open_diff(doc, *r, other, keep, env);
            }
            (JobPurpose::Diff(..), JobOutcome::DiffFailed(m)) => {
                self.notify(Notice::error(m));
                // HEAD と index の差分のために作った一時の文書を捨てる
                if matches!(self.main().role, crate::document::DocRole::GitIndex) {
                    self.target = None;
                    self.release_document(doc);
                }
            }
            (JobPurpose::Marks(_, opts), JobOutcome::Marks(marks)) => {
                let d = &self.docs[&doc];
                // 作っている間に編集されたか、表示の設定が変わったら捨てる
                if d.version == version && opts == self.display_options_of(d) {
                    let mut c = d.cols(&opts);
                    for m in marks {
                        c.insert(m);
                    }
                }
            }
            _ => {}
        }
        // 読み込みか保存の最中に来た監視の通知を、終わってから確かめる (04 §5.6)
        if let Some(d) = self.docs.get_mut(&doc)
            && d.recheck
            && !d.is_loading()
            && d.saving.is_none()
        {
            d.recheck = false;
            self.check_external_doc(doc);
        }
    }

    // ---- 復旧 (04 §5.2、§5.5、§6) ----

    pub(crate) fn recovery_found(&mut self, items: Vec<RecoveryItem>, env: &Env<'_>) {
        self.recovery.extend(items);
        if !self.recovery_active {
            self.next_recovery(env);
        }
    }

    pub(crate) fn next_recovery(&mut self, env: &Env<'_>) {
        self.recovery_active = false;
        while let Some(item) = self.recovery.pop_front() {
            if self.ask_recovery(item) {
                self.recovery_active = true;
                return;
            }
        }
        for open in std::mem::take(&mut self.deferred_open) {
            // 復元した文書と同じファイルなら、そのタブへ移るだけになる
            self.open_request(open, env);
        }
    }

    /// 確認を出したら true。
    fn ask_recovery(&mut self, item: RecoveryItem) -> bool {
        match item {
            RecoveryItem::Swap {
                ref swap,
                ref original,
                ref text,
                ref original_text,
                ..
            } => {
                let name = original
                    .as_ref()
                    .map(|p| sanitize(&p.to_string_lossy()))
                    .unwrap_or_default();
                let mut details = Vec::new();
                if let Some(orig) = original_text {
                    let v = crate::diff::build_view(orig, text);
                    details.push(format!("+{} -{}", v.added, v.removed));
                    for (i, k) in v.lines.iter().map(|l| l.kind).enumerate() {
                        if details.len() > 8 {
                            break;
                        }
                        let mark = match k {
                            crate::diff::LineKind::Added => '+',
                            crate::diff::LineKind::Removed => '-',
                            crate::diff::LineKind::Same => continue,
                        };
                        let line = v
                            .text
                            .slice_to_string(v.text.line_start(i)..v.text.line_end(i));
                        let short: String = line.chars().take(60).collect();
                        details.push(format!("{mark} {}", sanitize(&short)));
                    }
                }
                let message = if original.is_some() {
                    Message::new("confirm-recover-swap").arg("path", name)
                } else {
                    Message::new("confirm-recover-swap-untitled")
                };
                let swap = swap.clone();
                let mut c = ConfirmState::new(
                    message,
                    vec![
                        ("choice-restore", ConfirmAction::RestoreSwap(Box::new(item))),
                        (
                            "choice-discard",
                            ConfirmAction::Recovery(RecoveryAction::Delete(swap)),
                        ),
                    ],
                )
                .details(details);
                c.cancel = ConfirmAction::Later;
                self.push_confirm(c);
                true
            }
            RecoveryItem::Marker {
                marker,
                target,
                backup,
                state,
            } => {
                let name = sanitize(&target.to_string_lossy());
                match state {
                    MarkerState::Completed => {
                        self.emit(crate::jobs::ServiceEffect::Recovery(
                            RecoveryAction::CleanupMarker { marker, backup },
                        ));
                        self.notice_info(Message::new("notice-marker-completed").arg("path", name));
                        false
                    }
                    MarkerState::BackupMissing => {
                        self.warn(Message::new("notice-marker-no-backup").arg("path", name));
                        false
                    }
                    MarkerState::Incomplete => {
                        let b = sanitize(&backup.to_string_lossy());
                        self.push_confirm(ConfirmState::new(
                            Message::new("confirm-marker-incomplete")
                                .arg("path", name)
                                .arg("backup", b),
                            vec![
                                (
                                    "choice-restore-backup",
                                    ConfirmAction::Recovery(RecoveryAction::RestoreMarker {
                                        marker: marker.clone(),
                                        backup,
                                        target,
                                    }),
                                ),
                                (
                                    "choice-keep-current",
                                    ConfirmAction::Recovery(RecoveryAction::DropMarker(marker)),
                                ),
                                ("choice-later", ConfirmAction::Later),
                            ],
                        ));
                        true
                    }
                }
            }
            RecoveryItem::Leftover {
                path,
                original,
                backup,
            } => {
                let p = sanitize(&path.to_string_lossy());
                let o = sanitize(&original.to_string_lossy());
                let mut choices = Vec::new();
                if backup {
                    choices.push((
                        "choice-restore-backup",
                        ConfirmAction::Recovery(RecoveryAction::RestoreBackup {
                            backup: path.clone(),
                            target: original,
                        }),
                    ));
                }
                choices.push((
                    "choice-delete",
                    ConfirmAction::Recovery(RecoveryAction::Delete(path)),
                ));
                choices.push(("choice-keep", ConfirmAction::Later));
                let id = if backup {
                    "confirm-leftover-backup"
                } else {
                    "confirm-leftover-tmp"
                };
                self.push_confirm(ConfirmState::new(
                    Message::new(id).arg("path", p).arg("original", o),
                    choices,
                ));
                true
            }
        }
    }

    pub(crate) fn restore_swap(&mut self, item: RecoveryItem, env: &Env<'_>) {
        let RecoveryItem::Swap {
            swap,
            original,
            text,
            meta,
            original_record,
            ..
        } = item
        else {
            return;
        };
        // 確認の対象 (前に復元した文書のことがある) ではなく、今のタブに復元する
        self.target = None;
        self.close_diff(env);
        // 前に復元した文書などを捨てないよう、何も書いていないタブだけを使い回す
        if self.cur_view().source.is_none() && self.main().is_pristine() {
            self.replace_main_document();
        } else {
            self.cmd_new(env);
        }
        let counts = text.count_eols();
        let indent = crate::indent::detect(&text);
        let d = self.main_mut();
        d.indent = indent;
        d.set_text(text);
        d.version += 1;
        d.path = original;
        let id = d.id;
        self.detect_language(id);
        let default_eol = self.doc_settings(&self.docs[&id]).eol_default;
        let d = self.main_mut();
        d.record = original_record;
        d.encoding = meta.encoding;
        d.bom = meta.bom;
        d.eol = counts.dominant(default_eol);
        d.eol_mixed = counts.is_mixed();
        // 復元した内容は未保存として扱う
        d.saved_state = None;
        d.last_edit = Some(env.now);
        self.emit(crate::jobs::ServiceEffect::Recovery(
            RecoveryAction::Delete(swap),
        ));
        self.schedule_swap(env);
        self.notice_info(Message::new("notice-swap-restored"));
        self.redraw = true;
    }
}

/// 開く要求。
#[derive(Debug, Clone)]
pub(crate) struct OpenRequest {
    pub path: PathBuf,
    pub encoding: Option<TextEncoding>,
    /// 区画の最後に足して、前に出さない
    pub background: bool,
    /// 開いた後に動かす行と桁 (書記素。どちらも0から)
    pub goto: Option<(usize, Option<usize>)>,
    pub mode: OpenMode,
}

/// 開き方。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum OpenMode {
    /// ファイルを読む
    #[default]
    Normal,
    /// 標準入力を読む (パスは使わない。04 §8.9)
    Stdin,
    /// ファイルの末尾を追う (04 §5.7)
    Follow,
}

/// 監視の通知をまとめる待ち時間 (04 §5.6。案)。
pub(crate) const WATCH_DELAY_MS: u64 = 300;

//! 言語サーバー (v0.5。04 §11、05 §2.9、ADR-0068)。
//!
//! 言語サーバーとのやり取りは evo-app の係 (evo-lsp を使う) が行う。ここでは、どの文書を
//! 渡すかを決め、届いた診断を持って表示に出す。言語サーバーは信頼したフォルダでだけ動かす。

use std::collections::{HashMap, HashSet};

use evo_text::{Assoc, ChangeSet, Selection};
use evo_ui::{DiagSeverity, Message, Notice, StatusItem};

use crate::core::{Core, Env};
use crate::document::{DocRole, DocState, Document};
use crate::jobs::{
    Diag, DocId, FileHits, Hit, LspEvent, LspOpen, LspRequest, LspServerInfo, LspServerState,
    MAX_LISTED_DIAGNOSTICS, ServiceEffect, diagnostic_line,
};
use crate::paths::{self, within};
use crate::sanitize::sanitize;

/// 言語サーバーに渡す文書の大きさの上限 (04 §11.2)。
pub const LSP_MAX_BYTES: usize = 10 * 1024 * 1024;

/// 文書ごとの言語サーバーの状態。
#[derive(Debug, Clone)]
pub(crate) struct DocLsp {
    /// 言語サーバーの状態
    pub state: LspServerState,
    /// 診断 (位置の順。編集の後は変更セットで写す)
    pub diags: Vec<Diag>,
    /// 補完を求める区切りの文字
    pub triggers: Vec<char>,
    /// 引数の案内を求める文字 (v0.6.14)
    pub signature_triggers: Vec<char>,
    /// 補完に対応していないと答えた (文書の単語を使う。v0.6.17)
    pub no_completion: bool,
}

/// 言語サーバーの全体の状態。
#[derive(Debug, Default)]
pub(crate) struct LspCoreState {
    /// 見つからないと知らせた言語と、探したプログラム
    missing: HashMap<String, String>,
    /// 言語サーバーのない言語 (組み込みの表にも設定にもない)
    no_server: HashSet<String>,
    /// 診断の一覧の答え (`LspEvent::Published`) を待っている
    listing: bool,
}

/// 診断の位置を変更セットで写す。始まりは前から並んでいるので1つの窓口で、終わりは
/// 並んでいないことがあるのでまとめて写す (04 §1.3、ADR-0072)。
fn map_diags(diags: &mut [Diag], cs: &ChangeSet) {
    if cs.is_identity() {
        return;
    }
    let mut ends: Vec<usize> = diags.iter().map(|d| d.range.end).collect();
    cs.map_all(&mut ends, Assoc::Before);
    let mut m = cs.mapper();
    for (d, e) in diags.iter_mut().zip(ends) {
        let s = m.map(d.range.start, Assoc::After);
        d.range = s..e.max(s);
    }
}

impl Core {
    /// 文書を言語サーバーに渡す (渡せるときだけ。04 §11.1)。
    pub(crate) fn lsp_open(&mut self, doc: DocId) {
        let folder = self.tree_root().map(std::path::Path::to_path_buf);
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        if d.lsp.is_some()
            || !matches!(d.role, DocRole::Normal)
            || !matches!(d.state, DocState::Ready)
            || d.deferred.is_some()
            || d.text.len_bytes() > LSP_MAX_BYTES
        {
            return;
        }
        let (Some(path), Some(lang)) = (d.path.clone(), d.language) else {
            return;
        };
        if !path.is_absolute() {
            // file: の URI にできない
            return;
        }
        let ls = self.settings.lsp.get(lang.id).cloned().unwrap_or_default();
        if ls.enabled == Some(false) {
            return;
        }
        let Some(dir) = path.parent() else {
            return;
        };
        let folder = folder.filter(|f| within(&path, f));
        if !self.trusted_now(dir) {
            // 開いているフォルダの文書で、言語サーバーがあれば、信頼するかを尋ねる (06 §6.6)
            if folder.is_some_and(|f| self.trust_can_ask(&f)) {
                self.emit(ServiceEffect::Lsp(LspRequest::Find {
                    doc,
                    language: lang.id,
                    command: ls.command,
                }));
            }
            return;
        }
        let req = LspOpen {
            doc,
            path,
            language: lang.id,
            folder,
            version: d.version,
            text: d.text.clone(),
            command: ls.command.map(|c| (c, ls.args.clone().unwrap_or_default())),
            init_options: ls.initialization_options,
            snippets: self.settings.completion_snippets,
        };
        if let Some(d) = self.docs.get_mut(&doc) {
            d.lsp = Some(Box::new(DocLsp {
                state: LspServerState::Starting,
                diags: Vec::new(),
                triggers: Vec::new(),
                signature_triggers: Vec::new(),
                no_completion: false,
            }));
        }
        self.emit(ServiceEffect::Lsp(LspRequest::Open(Box::new(req))));
        self.redraw = true;
    }

    /// 開いている文書のうち、渡せるものをすべて渡す (信頼したとき)。
    pub(crate) fn lsp_open_all(&mut self) {
        let ids: Vec<DocId> = self.docs.keys().copied().collect();
        for id in ids {
            self.lsp_open(id);
        }
    }

    /// 渡すのをやめる。
    fn lsp_detach(&mut self, doc: DocId) {
        if let Some(d) = self.docs.get_mut(&doc)
            && d.lsp.take().is_some()
        {
            self.emit(ServiceEffect::Lsp(LspRequest::Close(doc)));
            self.lsp_query_forget(doc);
            self.redraw = true;
        }
    }

    /// 信頼を外したフォルダの下の文書を渡すのをやめる。
    pub(crate) fn lsp_untrusted(&mut self, root: &std::path::Path) {
        let ids: Vec<DocId> = self
            .docs
            .values()
            .filter(|d| d.lsp.is_some() && d.path.as_deref().is_some_and(|p| within(p, root)))
            .map(|d| d.id)
            .collect();
        for id in ids {
            self.lsp_detach(id);
        }
    }

    /// 本文が変わった。
    pub(crate) fn lsp_after_change(&mut self, doc: DocId, cs: &ChangeSet) {
        self.lsp_query_after_change(doc, cs);
        let Some(d) = self.docs.get_mut(&doc) else {
            return;
        };
        let Some(l) = d.lsp.as_mut() else {
            return;
        };
        map_diags(&mut l.diags, cs);
        if d.text.len_bytes() > LSP_MAX_BYTES {
            self.lsp_detach(doc);
            return;
        }
        let req = LspRequest::Change {
            doc,
            version: d.version,
            text: d.text.clone(),
            changes: cs.clone(),
        };
        self.emit(ServiceEffect::Lsp(req));
    }

    /// 本文を丸ごと差し替えた (読み直した、別の文字コードで開き直した)。渡し直す。
    pub(crate) fn lsp_reloaded(&mut self, doc: DocId) {
        if self.docs.get(&doc).is_some_and(|d| d.lsp.is_some()) {
            self.lsp_detach(doc);
        }
        self.lsp_open(doc);
    }

    /// 利用者が言語を選んだ。変わったら、その言語の言語サーバーへ渡し直す (04 §11.1)。
    pub(crate) fn lsp_after_language(
        &mut self,
        doc: DocId,
        before: Option<&'static crate::language::Language>,
    ) {
        if self.docs.get(&doc).is_some_and(|d| d.language != before) {
            self.lsp_reloaded(doc);
        }
    }

    /// 保存した。名前が変わったら渡し直す。
    pub(crate) fn lsp_after_save(&mut self, doc: DocId, renamed: bool) {
        if renamed {
            self.lsp_reloaded(doc);
        } else if self.docs.get(&doc).is_some_and(|d| d.lsp.is_some()) {
            self.emit(ServiceEffect::Lsp(LspRequest::Save(doc)));
        }
    }

    /// 閉じた。
    pub(crate) fn lsp_closed(&mut self, d: &Document) {
        self.lsp_query_forget(d.id);
        self.q.code.saves.remove(&d.id);
        if d.lsp.is_some() {
            self.emit(ServiceEffect::Lsp(LspRequest::Close(d.id)));
        }
    }

    /// 係からの知らせ。
    pub(crate) fn lsp_event(&mut self, e: LspEvent, env: &Env<'_>) {
        match e {
            LspEvent::Diagnostics {
                doc,
                version,
                items,
            } => {
                let Some(d) = self.docs.get_mut(&doc) else {
                    return;
                };
                let len = d.text.len_bytes();
                let cur = d.version;
                let Some(l) = d.lsp.as_mut() else {
                    return;
                };
                if version > cur {
                    return;
                }
                l.diags = items;
                for x in &mut l.diags {
                    x.range.start = x.range.start.min(len);
                    x.range.end = x.range.end.clamp(x.range.start, len);
                }
                l.diags.sort_by_key(|x| x.range.start);
                self.redraw = true;
            }
            LspEvent::State { docs, state } => {
                for id in docs {
                    if let Some(l) = self.docs.get_mut(&id).and_then(|d| d.lsp.as_mut()) {
                        l.state = state;
                        l.no_completion = false;
                        if state == LspServerState::Stopped {
                            l.diags.clear();
                        }
                    }
                }
                self.redraw = true;
            }
            LspEvent::Found(doc) => {
                let root = self.docs.get(&doc).and_then(|d| {
                    let path = d.path.as_deref()?;
                    let root = self.tree_root().filter(|r| within(path, r))?;
                    d.lsp.is_none().then(|| root.to_path_buf())
                });
                if let Some(root) = root {
                    self.require_trust(&root, crate::trust::TrustWait::Lsp);
                }
            }
            LspEvent::Detached(doc) => {
                if let Some(d) = self.docs.get_mut(&doc) {
                    d.lsp = None;
                    if let Some(lang) = d.language
                        && !self.lsp.missing.contains_key(lang.id)
                    {
                        self.lsp.no_server.insert(lang.id.to_string());
                    }
                }
                self.lsp_query_forget(doc);
                self.redraw = true;
            }
            LspEvent::Answer { id, answer } => self.lsp_answer(id, answer, env),
            LspEvent::ApplyEdit {
                token,
                query,
                files,
            } => self.apply_edit_asked(token, query, files, env),
            LspEvent::Triggers {
                docs,
                chars,
                signature,
            } => {
                for id in docs {
                    if let Some(l) = self.docs.get_mut(&id).and_then(|d| d.lsp.as_mut()) {
                        l.triggers = chars.clone();
                        l.signature_triggers = signature.clone();
                    }
                }
            }
            LspEvent::Missing { language, program } => {
                if self
                    .lsp
                    .missing
                    .insert(language.clone(), program.clone())
                    .is_none()
                {
                    self.notify(Notice::info(
                        Message::new("notice-lsp-missing")
                            .arg("language", sanitize(&language))
                            .arg("program", sanitize(&program)),
                    ));
                }
            }
            LspEvent::Crashed { language, gave_up } => {
                let id = if gave_up {
                    "notice-lsp-gave-up"
                } else {
                    "notice-lsp-crashed"
                };
                self.notify(Notice::warning(
                    Message::new(id).arg("language", sanitize(&language)),
                ));
            }
            LspEvent::NotStarted {
                language,
                code,
                reason,
                fix,
            } => {
                let language = sanitize(&language);
                let m = match (fix, reason) {
                    (Some(fix), _) => {
                        Message::new("notice-lsp-not-in-toolchain").arg("fix", sanitize(&fix))
                    }
                    (None, Some(reason)) => {
                        Message::new("notice-lsp-failed").arg("reason", sanitize(&reason))
                    }
                    (None, None) => Message::new("notice-lsp-quit")
                        .arg("code", code.map_or_else(|| "?".into(), |c| c.to_string())),
                };
                self.notify(Notice::warning(m.arg("language", language)));
            }
            LspEvent::Failed { language, reason } => {
                self.notify(Notice::warning(
                    Message::new("notice-lsp-failed")
                        .arg("language", sanitize(&language))
                        .arg("reason", sanitize(&reason)),
                ));
            }
            LspEvent::Status(list) => self.lsp_show_status(list),
            LspEvent::Published { files, capped } => {
                if std::mem::take(&mut self.lsp.listing) {
                    self.lsp_show_list(files, capped);
                }
            }
        }
    }

    /// 言語サーバーを入れれば補完できる文書か (単語の候補もないときに、わけを知らせる)。
    pub(crate) fn lsp_would_help(&self, doc: DocId) -> bool {
        let d = &self.docs[&doc];
        d.lsp.is_none()
            && d.language
                .is_some_and(|l| self.lsp.missing.contains_key(l.id))
    }

    /// 前のビューの文書が言語サーバーにつながっていないわけを知らせる。つなげる状態なら
    /// つなぐ (信頼していなければ、信頼するかを尋ねる)。
    pub(crate) fn lsp_why_not(&mut self) {
        if self.cur_view().source.is_some() {
            self.info("notice-lsp-off-view");
            return;
        }
        let doc = self.cur_view().doc;
        let d = &self.docs[&doc];
        if d.lsp.is_some() {
            self.info("notice-lsp-not-ready");
            return;
        }
        if !matches!(d.role, DocRole::Normal) || d.path.is_none() {
            self.info("notice-lsp-off-file");
            return;
        }
        if !matches!(d.state, DocState::Ready) || d.deferred.is_some() {
            self.info("notice-lsp-not-ready");
            return;
        }
        let Some(lang) = d.language else {
            self.info("notice-lsp-off-language");
            return;
        };
        let lang = lang.id;
        if d.text.len_bytes() > LSP_MAX_BYTES {
            self.info("notice-lsp-off-large");
            return;
        }
        let ls = self.settings.lsp.get(lang).cloned().unwrap_or_default();
        if ls.enabled == Some(false) {
            self.notify(Notice::info(
                Message::new("notice-lsp-off-disabled").arg("language", lang),
            ));
            return;
        }
        let path = d.path.clone().expect("ある");
        let dir = path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        if !self.trusted_now(&dir) {
            let root = self
                .tree_root()
                .filter(|r| within(&path, r))
                .map(std::path::Path::to_path_buf)
                .unwrap_or(dir);
            self.notify(Notice::info(
                Message::new("notice-lsp-off-untrusted")
                    .arg("folder", sanitize(&root.to_string_lossy())),
            ));
            // まだ尋ねていなければ、信頼するかを尋ねる (06 §6.6)
            self.require_trust(&root, crate::trust::TrustWait::Lsp);
            return;
        }
        if ls.command.is_none() {
            if let Some(p) = self.lsp.missing.get(lang).cloned() {
                self.notify(Notice::info(
                    Message::new("notice-lsp-missing")
                        .arg("language", lang)
                        .arg("program", sanitize(&p)),
                ));
                return;
            }
            if self.lsp.no_server.contains(lang) {
                self.notify(Notice::info(
                    Message::new("notice-lsp-off-no-server").arg("language", lang),
                ));
                return;
            }
        }
        // つなげるはずなのにつながっていない: つなぎ直す
        self.lsp.missing.remove(lang);
        self.lsp.no_server.remove(lang);
        self.lsp_open(doc);
        self.info("notice-lsp-not-ready");
    }

    fn lsp_show_status(&mut self, list: Vec<LspServerInfo>) {
        if list.is_empty() {
            self.info("notice-lsp-none");
            return;
        }
        let details = list
            .iter()
            .map(|s| {
                let state = match s.state {
                    LspServerState::Starting => "starting",
                    LspServerState::Running => "running",
                    LspServerState::Stopped => "stopped",
                };
                let label = self
                    .labels
                    .get(&format!("lsp-state-{state}"))
                    .cloned()
                    .unwrap_or_else(|| state.to_string());
                format!(
                    "{} ({}): {} [{}] {}",
                    sanitize(&s.language),
                    sanitize(&s.program),
                    sanitize(&s.root.to_string_lossy()),
                    label,
                    if s.crashes > 0 {
                        format!("×{}", s.crashes)
                    } else {
                        String::new()
                    }
                )
                .trim_end()
                .to_string()
            })
            .collect();
        let mut c = crate::ui::ConfirmState::new(
            Message::new("confirm-lsp-status").arg("count", list.len() as u64),
            vec![("choice-close", crate::ui::ConfirmAction::Cancel)],
        );
        c.details = details;
        c.doc = None;
        self.push_confirm(c);
    }

    /// `lsp.*` のコマンド。
    pub(crate) fn lsp_command(&mut self, id: &str, env: &Env<'_>) {
        if self.lsp_query_command(id, env) {
            return;
        }
        let doc = self.main_id();
        let attached = self.docs.get(&doc).is_some_and(|d| d.lsp.is_some());
        match id {
            "lsp.next_diagnostic" => self.lsp_step(true, env),
            "lsp.previous_diagnostic" => self.lsp_step(false, env),
            "lsp.diagnostics" => self.lsp_list(),
            "lsp.status" => self.emit(ServiceEffect::Lsp(LspRequest::Status)),
            "lsp.restart" => {
                if attached {
                    self.emit(ServiceEffect::Lsp(LspRequest::Restart {
                        doc: Some(doc),
                        snippets: self.settings.completion_snippets,
                    }));
                } else {
                    // 渡していなければ、渡せるか試す (設定を直した後、入れた後など)
                    if let Some(lang) = self.docs.get(&doc).and_then(|d| d.language) {
                        self.lsp.missing.remove(lang.id);
                        self.lsp.no_server.remove(lang.id);
                    }
                    self.lsp_open(doc);
                    if !self.docs.get(&doc).is_some_and(|d| d.lsp.is_some()) {
                        self.lsp_why_not();
                    }
                }
            }
            "lsp.stop" => {
                if attached {
                    self.emit(ServiceEffect::Lsp(LspRequest::Stop(Some(doc))));
                } else {
                    self.lsp_why_not();
                }
            }
            _ => self.no_handler(id),
        }
    }

    /// 次の診断、前の診断へ動かす (F8、Shift+F8)。
    fn lsp_step(&mut self, forward: bool, env: &Env<'_>) {
        let head = self.cur_view().selection.primary().head;
        let Some(diags) = self.main().lsp.as_ref().map(|l| &l.diags) else {
            self.info("notice-lsp-no-diagnostics");
            return;
        };
        if diags.is_empty() {
            self.info("notice-lsp-no-diagnostics");
            return;
        }
        let target = if forward {
            diags
                .iter()
                .find(|d| d.range.start > head)
                .or_else(|| diags.first())
        } else {
            diags
                .iter()
                .rev()
                .find(|d| d.range.start < head)
                .or_else(|| diags.last())
        };
        let Some(pos) = target.map(|d| d.range.start) else {
            return;
        };
        let pos = crate::core::snap(&self.main().text, pos);
        self.cur_view_mut().selection = Selection::point(pos);
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// `lsp.diagnostics`。開いていないファイルの診断は係が持っているので、まず尋ねる (04 §11.3.3)。
    pub(crate) fn lsp_list(&mut self) {
        self.lsp.listing = true;
        self.emit(ServiceEffect::Lsp(LspRequest::Published));
    }

    /// 開いている文書の診断と、係の答えた、ほかのファイルの診断を結果のタブに並べる。
    fn lsp_show_list(&mut self, others: Vec<FileHits>, mut capped: bool) {
        let mut files = Vec::new();
        // 言語サーバーにつながっている文書は、今の本文の位置を使う
        let mut open = HashSet::new();
        for d in self.docs.values() {
            let (Some(path), Some(l)) = (&d.path, &d.lsp) else {
                continue;
            };
            open.insert(paths::key(path));
            if l.diags.is_empty() {
                continue;
            }
            let hits: Vec<Hit> = l
                .diags
                .iter()
                .map(|x| {
                    let line = d.text.line_of(x.range.start.min(d.text.len_bytes()));
                    Hit {
                        line,
                        column: x.range.start - d.text.line_start(line),
                        preview: diagnostic_line(x.severity, &x.message),
                    }
                })
                .collect();
            files.push(FileHits {
                path: path.clone(),
                hits,
            });
        }
        files.extend(
            others
                .into_iter()
                .filter(|f| !open.contains(&paths::key(&f.path))),
        );
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let mut left = MAX_LISTED_DIAGNOSTICS;
        for f in &mut files {
            capped |= f.hits.len() > left;
            f.hits.truncate(left);
            left -= f.hits.len();
        }
        files.retain(|f| !f.hits.is_empty());
        let count = MAX_LISTED_DIAGNOSTICS - left;
        if count == 0 {
            self.info("notice-lsp-no-diagnostics");
            // 前の一覧は空にする (F5 で求め直したとき)
            if !self.project.doc.is_some_and(|d| {
                let role = self.docs.get(&d).map(|d| &d.role);
                matches!(role, Some(DocRole::Results(r)) if r.is_diagnostics())
            }) {
                return;
            }
        } else if capped {
            self.notify(Notice::info(
                Message::new("notice-lsp-diagnostics-capped").arg("count", count as u64),
            ));
        }
        let root = self
            .tree_root()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        let title = Message::new("lsp-diagnostics-title")
            .arg("count", count as u64)
            .arg("files", files.len() as u64);
        let results = crate::project::Results::for_diagnostics(root, title, files);
        self.results_tab(results);
    }

    /// 状態表示の項目 (診断の数、カーソルの診断、言語サーバーの状態)。
    pub(crate) fn lsp_status_items(&self, d: &Document, head: usize) -> Vec<StatusItem> {
        let Some(l) = &d.lsp else {
            return Vec::new();
        };
        let mut items = Vec::new();
        match l.state {
            LspServerState::Starting => items.push(StatusItem::LanguageServer { starting: true }),
            LspServerState::Stopped => items.push(StatusItem::LanguageServer { starting: false }),
            LspServerState::Running => {}
        }
        let errors = l
            .diags
            .iter()
            .filter(|x| x.severity == DiagSeverity::Error)
            .count() as u64;
        let warnings = l
            .diags
            .iter()
            .filter(|x| x.severity == DiagSeverity::Warning)
            .count() as u64;
        if errors + warnings > 0 {
            items.push(StatusItem::Diagnostics { errors, warnings });
        }
        if let Some(x) = l
            .diags
            .iter()
            .filter(|x| x.range.start <= head && head <= x.range.end)
            .max_by_key(|x| x.severity)
        {
            let first = x.message.lines().next().unwrap_or_default();
            items.push(StatusItem::DiagnosticHere(x.severity, sanitize(first)));
        }
        items
    }
}

/// 行の一番重い診断 (行の中で始まるもの)。
pub(crate) fn line_severity(
    d: &Document,
    line_start: usize,
    line_end: usize,
) -> Option<DiagSeverity> {
    let l = d.lsp.as_ref()?;
    let lo = l.diags.partition_point(|x| x.range.start < line_start);
    l.diags[lo..]
        .iter()
        .take_while(|x| x.range.start <= line_end)
        .map(|x| x.severity)
        .max()
}

/// 範囲に重なる診断のうち一番重いもの (下線)。
pub(crate) fn range_severity<'a>(
    diags: impl IntoIterator<Item = &'a Diag>,
    range: &std::ops::Range<usize>,
) -> Option<DiagSeverity> {
    diags
        .into_iter()
        .filter(|x| x.range.start < range.end && range.start < x.range.end.max(x.range.start + 1))
        .map(|x| x.severity)
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_text::{Edit, Origin, Text};

    #[test]
    fn diagnostics_follow_edits() {
        let t = Text::from_str("abc def ghi");
        let mut diags = vec![Diag {
            range: 4..7,
            severity: DiagSeverity::Error,
            message: "x".into(),
        }];
        let cs = ChangeSet::from_edits(&t, Origin::User, [Edit::new(0..0, "12")]);
        map_diags(&mut diags, &cs);
        assert_eq!(diags[0].range, 6..9);
        // 範囲が消えたら長さ 0 にする
        let t = Text::from_str("12abc def ghi");
        let cs = ChangeSet::from_edits(&t, Origin::User, [Edit::new(5..10, "")]);
        map_diags(&mut diags, &cs);
        assert_eq!(diags[0].range, 5..5);
    }

    #[test]
    fn severity_in_range() {
        let diags = vec![
            Diag {
                range: 0..3,
                severity: DiagSeverity::Warning,
                message: String::new(),
            },
            Diag {
                range: 2..2,
                severity: DiagSeverity::Error,
                message: String::new(),
            },
        ];
        assert_eq!(range_severity(&diags, &(0..1)), Some(DiagSeverity::Warning));
        assert_eq!(range_severity(&diags, &(2..3)), Some(DiagSeverity::Error));
        assert_eq!(range_severity(&diags, &(3..4)), None);
    }
}

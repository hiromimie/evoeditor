//! どの一覧のタブにも共通の操作と、今の場所でできる操作の枠 (05 §3.6、ADR-0089)。

use crate::commands::Context;
use crate::core::{Core, Env};
use crate::document::DocRole;
use crate::gitops::GitListKind;

/// 編集の区画で出す操作 (並びはこのまま。使えないものは出さない)。
const EDITOR_ACTIONS: &[&str] = &[
    "edit.cut",
    "edit.copy",
    "edit.paste",
    "lsp.format_selection",
    "edit.toggle_comment",
    "lsp.goto_definition",
    "lsp.goto_implementation",
    "lsp.goto_type_definition",
    "lsp.references",
    "lsp.rename",
    "lsp.code_action",
    "lsp.format",
    "lsp.hover",
    "search.find",
    "search.replace",
    "edit.select_all",
    "diff.with_saved",
    "diff.with_file",
    "file.history",
    "git.log_file",
    "git.blame",
    "view.char_info",
];

impl Core {
    /// 前に出ているビューが一覧のタブか。
    pub(crate) fn in_list(&self) -> bool {
        self.cur_view().source.is_none() && self.cur_doc().is_list()
    }

    /// 前に出ている文書の役目ごとの文脈 (05 §3.5)。役目を足したときは、ここだけを直す。
    pub(crate) fn role_context(&self) -> Option<Context> {
        match &self.cur_doc().role {
            DocRole::Normal | DocRole::GitIndex | DocRole::About => None,
            DocRole::Diff(_) => Some(Context::Diff),
            DocRole::Results(_) => Some(Context::Results),
            DocRole::GitChanges(_) => Some(Context::Changes),
            DocRole::CommitMessage => Some(Context::Commit),
            DocRole::GitList(l) => Some(match l.kind {
                GitListKind::Branches => Context::Branches,
                GitListKind::Stashes => Context::Stashes,
                GitListKind::Commit { .. } | GitListKind::Compare { .. } => Context::CommitView,
                GitListKind::Log { .. } => Context::Log,
                GitListKind::Tags => Context::Tags,
                GitListKind::Remotes => Context::Remotes,
                GitListKind::Reflog => Context::Reflog,
                GitListKind::Worktrees => Context::Worktrees,
                GitListKind::Bisect => Context::Bisect,
                GitListKind::Lfs => Context::Lfs,
            }),
            DocRole::RebaseTodo(_) => Some(Context::RebaseTodo),
            DocRole::Sparse(_) => Some(Context::Sparse),
            DocRole::FolderCompare(_) => Some(Context::FolderCompare),
            DocRole::RenameList(_) => Some(Context::RenameList),
            DocRole::CharCheck(_) => Some(Context::CharCheck),
            DocRole::Task(_) => Some(Context::TaskOutput),
        }
    }

    /// 文字のキーで操作する一覧の文脈 (検索の結果のほか、本文を書く一覧は含まない)。
    pub(crate) fn list_context(&self) -> Option<Context> {
        self.role_context()
            .filter(|c| self.in_list() && *c != Context::Results)
    }

    /// 今の場所のキー割り当ての文脈 (優先の順)。編集の区画の普通のキーは入れない。
    fn place_contexts(&self) -> Vec<Context> {
        if self.tree_focused() {
            return vec![Context::Tree];
        }
        let list = self.in_list().then_some(Context::List);
        self.role_context()
            .into_iter()
            .chain(self.conflict_context())
            .chain(self.in_table().then_some(Context::Table))
            .chain(list)
            .collect()
    }

    /// 今の場所でコマンドに割り当てたキー。
    pub(crate) fn place_key(&self, id: &str) -> Option<String> {
        self.place_contexts()
            .into_iter()
            .find_map(|c| self.keymap.keys_for(c, id).first().map(ToString::to_string))
    }

    /// `view.actions` (Shift+F10。一覧では ? も): 今の場所でできる操作を枠に並べる。
    /// キーを覚えていなくても、ここから選んで動かせる。編集の区画では、今使えるものだけを出す
    /// (本文の右クリックも同じ。05 §2.21)。
    pub(crate) fn show_actions(&mut self) {
        if self.tree_focused() {
            self.tree_context_menu();
            return;
        }
        let binds: Vec<(Context, String)> = self
            .keymap
            .all()
            .map(|(c, _, b)| (c, b.command.clone()))
            .collect();
        let mut ids: Vec<&str> = Vec::new();
        for ctx in self.place_contexts() {
            // 案内の並び (よく使うものが先) に、残りの割り当てを続ける
            let hinted = Core::list_hint_commands(ctx).iter().map(|(c, _)| *c);
            let mut rest: Vec<&str> = binds
                .iter()
                .filter(|(c, _)| *c == ctx)
                .map(|(_, id)| id.as_str())
                .collect();
            rest.sort_unstable();
            for id in hinted.chain(rest) {
                if id != "view.actions" && !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        if !self.in_list() {
            let (name, server) = (self.name_here(), self.lsp_target().is_some());
            ids.extend(EDITOR_ACTIONS.iter().filter(|id| {
                self.command_enabled(id)
                    && match **id {
                        "lsp.goto_definition" | "lsp.references" => {
                            name && (server || self.finds_by_name())
                        }
                        "lsp.goto_implementation"
                        | "lsp.goto_type_definition"
                        | "lsp.rename"
                        | "lsp.hover" => name && server,
                        "lsp.code_action" | "lsp.format" | "lsp.format_selection" => server,
                        "search.replace" => self.cur_doc().is_editable(),
                        _ => true,
                    }
            }));
        }
        self.open_fixed_palette(&ids);
    }

    /// `list.close` (Esc): 動いているものを止め、選択や強調を消し、どれもなければタブを閉じる。
    pub(crate) fn list_close(&mut self, env: &Env<'_>) {
        if !self.in_list() {
            return;
        }
        let busy = match &self.cur_doc().role {
            DocRole::Results(r) => self.project.job.is_some() || r.is_review(),
            DocRole::FolderCompare(l) => l.job.is_some(),
            DocRole::Task(_) => self.task_running(),
            _ => false,
        };
        if busy {
            if matches!(self.cur_doc().role, DocRole::Task(_)) {
                self.task_stop_running();
            } else if self.cur_doc().is_results() {
                self.cancel_project();
            } else {
                self.folder_compare_stop();
            }
            return;
        }
        let v = self.cur_view();
        if v.search_highlight || v.selection.ranges().len() > 1 || !v.selection.primary().is_empty()
        {
            self.view_cancel(env);
            return;
        }
        self.close_tab(None, env);
    }

    /// `list.refresh` (F5): 一覧の中身を求め直す。
    pub(crate) fn list_refresh(&mut self) {
        if !self.in_list() {
            return;
        }
        match &self.cur_doc().role {
            DocRole::GitChanges(_) => self.cmd_git_changes(),
            DocRole::GitList(l) => match l.kind.clone() {
                // コミットの中身は変わらない
                GitListKind::Commit { .. } => {}
                kind => {
                    let limit = l.limit;
                    self.git_list_load(kind, limit);
                }
            },
            DocRole::FolderCompare(_) => self.folder_compare_refresh(),
            DocRole::CharCheck(_) => self.char_check_refresh(),
            DocRole::Task(_) => self.cmd_task_rerun(),
            DocRole::Results(r) if r.can_refresh() => self.project_search_again(),
            DocRole::Results(r) if r.is_diagnostics() => self.lsp_list(),
            // 印や並びを付け替えている途中のものは、消さないように求め直さない
            _ => self.info("notice-list-no-refresh"),
        }
    }
}

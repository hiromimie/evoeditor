//! どの一覧のタブにも共通の操作と、今の場所でできる操作の枠 (05 §3.6、ADR-0089)。

use crate::commands::Context;
use crate::core::{Core, Env};
use crate::document::DocRole;
use crate::gitops::GitListKind;

/// 編集の区画で出す操作 (並びはこのまま。使えないものは薄く出る)。
const EDITOR_ACTIONS: &[&str] = &[
    "edit.cut",
    "edit.copy",
    "edit.paste",
    "edit.select_all",
    "edit.toggle_comment",
    "lsp.goto_definition",
    "lsp.references",
    "lsp.rename",
    "lsp.hover",
    "search.find",
    "search.replace",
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

    /// 一覧ごとの文脈 (検索の結果を含む)。
    fn list_kind(&self) -> Option<Context> {
        if !self.in_list() {
            return None;
        }
        if self.cur_doc().is_results() {
            return Some(Context::Results);
        }
        self.list_context()
    }

    /// 今の場所のキー割り当ての文脈 (優先の順)。編集の区画の普通のキーは入れない。
    fn place_contexts(&self) -> Vec<Context> {
        if self.tree_focused() {
            return vec![Context::Tree];
        }
        if let Some(c) = self.list_kind() {
            return vec![c, Context::List];
        }
        if self.cur_doc().is_diff() {
            return vec![Context::Diff];
        }
        self.conflict_context().into_iter().collect()
    }

    /// 今の場所でコマンドに割り当てたキー。
    pub(crate) fn place_key(&self, id: &str) -> Option<String> {
        self.place_contexts()
            .into_iter()
            .find_map(|c| self.keymap.keys_for(c, id).first().map(ToString::to_string))
    }

    /// `view.actions` (Shift+F10。一覧では ? も): 今の場所でできる操作を枠に並べる。
    /// キーを覚えていなくても、ここから選んで動かせる。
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
            ids.extend(EDITOR_ACTIONS);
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
            _ => false,
        };
        if busy {
            if self.cur_doc().is_results() {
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
            DocRole::GitChanges(_) => self.git_command_changes(),
            DocRole::GitList(l) => match l.kind.clone() {
                // コミットの中身は変わらない
                GitListKind::Commit { .. } => {}
                kind => {
                    let limit = l.limit;
                    self.git_list_load(kind, limit);
                }
            },
            DocRole::FolderCompare(_) => self.folder_compare_refresh(),
            DocRole::Results(r) if r.can_refresh() => self.project_search_again(),
            // 印や並びを付け替えている途中のものは、消さないように求め直さない
            _ => self.info("notice-list-no-refresh"),
        }
    }
}

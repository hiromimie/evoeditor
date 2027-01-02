//! コマンドの実行の関数の表 (05 §3.2.2。ADR-0053)。
//!
//! 登録簿 (commands.rs) がコマンドの説明を持ち、ここが組み込みのコマンドの実行の関数を持つ。
//! Core は ID で表を引いて呼ぶだけにし、大きな分岐を持たない。

use evo_text::{Range, Selection};
use evo_ui::{ClipboardRequest, CommandRequest, Effect, Invoker, Value};

use crate::commands::{Conditions, Context};
use crate::core::{Core, Env};
use crate::history::GroupKind;

/// 実行の関数。
pub(crate) type Handler = fn(&mut Core, &CommandRequest, &Env<'_>);

/// ID ごとの実行の関数 (ID の順。二分探索で引く)。
const HANDLERS: &[(&str, Handler)] = &[
    ("app.check_update", |c, _, _| c.update_check(false)),
    ("app.quit", |c, _, e| c.quit(e)),
    ("chars.apply", |c, _, e| c.char_apply(e)),
    ("chars.open", |c, _, e| c.char_open(e)),
    ("chars.toggle", |c, _, _| c.char_toggle()),
    ("cursor.add_above", |c, _, e| {
        c.add_cursor_vertical(false, e)
    }),
    ("cursor.add_below", |c, _, e| c.add_cursor_vertical(true, e)),
    ("cursor.back", |c, _, e| c.cursor_back(e)),
    ("cursor.forward", |c, _, e| c.cursor_forward(e)),
    ("cursor.goto_line", |c, r, e| c.cmd_goto_line(&r.args, e)),
    ("cursor.matching_bracket", |c, _, e| {
        c.goto_matching_bracket(e)
    }),
    ("diff.apply_hunk", |c, _, e| c.diff_take_hunk(false, e)),
    ("diff.next_hunk", |c, _, e| c.diff_step_hunk(true, e)),
    ("diff.previous_hunk", |c, _, e| c.diff_step_hunk(false, e)),
    ("diff.refresh", |c, _, _| c.cmd_diff_refresh()),
    ("diff.revert_hunk", |c, _, e| c.diff_take_hunk(false, e)),
    ("diff.take_left", |c, _, e| c.diff_take_hunk(false, e)),
    ("diff.take_right", |c, _, e| c.diff_take_hunk(true, e)),
    ("diff.toggle_ignore_whitespace", |c, _, e| {
        c.diff_toggle_ignore_whitespace(e)
    }),
    ("diff.toggle_layout", |c, _, e| c.diff_toggle_layout(e)),
    ("diff.with_clipboard", |c, _, _| {
        c.clipboard_diff = true;
        c.emit_ui(Effect::Clipboard(ClipboardRequest::Read))
    }),
    ("diff.with_document", |c, r, _| {
        c.cmd_diff_with_document(&r.args)
    }),
    ("diff.with_file", |c, r, _| c.cmd_diff_file(&r.args)),
    ("diff.with_saved", |c, _, _| c.cmd_diff_saved()),
    ("edit.apply", |c, r, e| c.cmd_apply(r, e)),
    ("edit.copy", |c, _, e| c.copy(false, e)),
    ("edit.cut", |c, _, e| c.copy(true, e)),
    ("edit.delete_backward", |c, _, e| c.delete(false, false, e)),
    ("edit.delete_forward", |c, _, e| c.delete(true, false, e)),
    ("edit.delete_lines", |c, _, e| c.delete_lines(e)),
    ("edit.delete_word_backward", |c, _, e| {
        c.delete(false, true, e)
    }),
    ("edit.delete_word_forward", |c, _, e| {
        c.delete(true, true, e)
    }),
    ("edit.duplicate_lines_down", |c, _, e| {
        c.duplicate_lines(false, e)
    }),
    ("edit.duplicate_lines_up", |c, _, e| {
        c.duplicate_lines(true, e)
    }),
    ("edit.filter_command", |c, r, _| c.cmd_filter(&r.args)),
    ("edit.from_unicode_escape", |c, _, e| {
        c.convert_selection(crate::fold::Convert::FromUnicodeEscape, e)
    }),
    ("edit.indent", |c, _, e| c.indent(false, e)),
    ("edit.insert_text", insert_text),
    ("edit.join_lines", |c, _, e| c.join_lines(e)),
    ("edit.move_lines_down", |c, _, e| c.move_lines(false, e)),
    ("edit.move_lines_up", |c, _, e| c.move_lines(true, e)),
    ("edit.newline", |c, _, e| c.newline(e)),
    ("edit.outdent", |c, _, e| c.indent(true, e)),
    ("edit.paste", |c, _, _| {
        // 前の「クリップボードと比べる」で読めなかったときの待ちを残さない
        c.clipboard_diff = false;
        c.emit_ui(Effect::Clipboard(ClipboardRequest::Read))
    }),
    ("edit.redo", |c, _, e| c.redo(e)),
    ("edit.remove_duplicate_lines", |c, _, e| {
        c.remove_duplicate_lines(e)
    }),
    ("edit.select_all", select_all),
    ("edit.sort_lines_ascending", |c, _, e| {
        c.sort_lines(false, e)
    }),
    ("edit.sort_lines_descending", |c, _, e| {
        c.sort_lines(true, e)
    }),
    ("edit.to_fullwidth", |c, _, e| {
        c.convert_selection(crate::fold::Convert::Fullwidth, e)
    }),
    ("edit.to_fullwidth_katakana", |c, _, e| {
        c.convert_selection(crate::fold::Convert::FullwidthKatakana, e)
    }),
    ("edit.to_halfwidth", |c, _, e| {
        c.convert_selection(crate::fold::Convert::Halfwidth, e)
    }),
    ("edit.to_hiragana", |c, _, e| {
        c.convert_selection(crate::fold::Convert::Hiragana, e)
    }),
    ("edit.to_katakana", |c, _, e| {
        c.convert_selection(crate::fold::Convert::Katakana, e)
    }),
    ("edit.to_lowercase", |c, _, e| {
        c.convert_selection(crate::fold::Convert::Lowercase, e)
    }),
    ("edit.to_unicode_escape", |c, _, e| {
        c.convert_selection(crate::fold::Convert::ToUnicodeEscape, e)
    }),
    ("edit.to_uppercase", |c, _, e| {
        c.convert_selection(crate::fold::Convert::Uppercase, e)
    }),
    ("edit.toggle_comment", |c, _, e| c.toggle_comment(e)),
    ("edit.undo", |c, _, e| c.undo(e)),
    ("file.cancel_load", |c, _, _| c.cmd_cancel_load()),
    ("file.choose_encoding", |c, _, _| c.pick_encoding()),
    ("file.convert_folder", |c, r, _| {
        c.cmd_convert_folder(&r.args)
    }),
    ("file.enable_editing", |c, _, _| c.cmd_enable_editing()),
    ("file.find", |c, _, _| c.cmd_file_find()),
    ("file.history", |c, _, _| c.cmd_file_history()),
    ("file.new", |c, _, e| c.cmd_new(e)),
    ("file.open", |c, r, e| c.cmd_open(&r.args, e)),
    ("file.open_folder", |c, r, _| c.cmd_open_folder(&r.args)),
    ("file.recent", |c, _, _| c.pick_recent()),
    ("file.reload", |c, _, _| c.cmd_reload()),
    ("file.reopen_with_encoding", |c, r, e| {
        c.cmd_reopen_with_encoding(&r.args, e)
    }),
    ("file.save", |c, _, e| c.cmd_save(None, e)),
    ("file.save_all", |c, _, e| c.save_all(e)),
    ("file.save_as", |c, r, e| c.cmd_save_as(&r.args, None, e)),
    ("file.set_eol", |c, r, e| c.cmd_set_eol(&r.args, e)),
    ("file.set_save_encoding", |c, r, e| {
        c.cmd_set_save_encoding(&r.args, e)
    }),
    ("github.sign_in", |c, _, _| {
        c.github_command(crate::github::GithubJob::SignIn)
    }),
    ("github.sign_out", |c, _, _| {
        c.github_command(crate::github::GithubJob::SignOut)
    }),
    ("github.status", |c, _, _| {
        c.github_command(crate::github::GithubJob::Status)
    }),
    ("help.about", |c, _, _| c.show_about()),
    ("help.keys", |c, _, e| c.cmd_help_keys(e)),
    ("help.show", |c, _, _| c.toggle_help()),
    ("list.close", |c, _, e| c.list_close(e)),
    ("list.refresh", |c, _, _| c.list_refresh()),
    ("macro.play", |c, _, e| c.cmd_macro_play(e)),
    ("macro.play_times", |c, r, e| {
        c.cmd_macro_play_times(&r.args, e)
    }),
    ("macro.toggle_record", |c, _, _| c.cmd_macro_record()),
    ("menu.open", |c, r, _| c.open_menu(&r.args)),
    ("search.cancel_project", |c, _, _| c.cancel_project()),
    ("search.extract_lines", |c, _, _| c.cmd_extract_lines()),
    ("search.find", |c, r, e| open_find(c, r, false, e)),
    ("search.in_project", |c, r, _| {
        c.cmd_search_in_project(&r.args)
    }),
    ("search.next", |c, _, e| c.find_step(true, e)),
    ("search.next_unencodable", |c, _, _| c.next_unencodable()),
    ("search.open_result", |c, _, e| c.open_result(e)),
    ("search.previous", |c, _, e| c.find_step(false, e)),
    ("search.replace", |c, r, e| open_find(c, r, true, e)),
    ("search.replace_all", |c, _, _| c.replace_all()),
    ("search.replace_in_project", |c, _, _| {
        c.cmd_replace_in_project()
    }),
    ("search.replace_in_project_apply", |c, _, e| {
        c.apply_project_replace(e)
    }),
    ("search.replace_one", |c, _, e| c.replace_one(e)),
    ("search.toggle_case", |c, _, e| {
        c.toggle_search(|q| q.case_sensitive ^= true, e)
    }),
    ("search.toggle_in_selection", |c, _, e| {
        c.toggle_search_scope(e)
    }),
    ("search.toggle_include_ignored", |c, _, _| {
        c.toggle_include_ignored()
    }),
    ("search.toggle_invert", |c, _, _| c.toggle_invert()),
    ("search.toggle_regex", |c, _, e| {
        c.toggle_search(|q| q.regex ^= true, e)
    }),
    ("search.toggle_replace_line", |c, _, _| {
        c.toggle_replace_line()
    }),
    ("search.toggle_width_insensitive", |c, _, e| {
        c.toggle_search(|q| q.width_insensitive ^= true, e)
    }),
    ("search.toggle_word", |c, _, e| {
        c.toggle_search(|q| q.whole_word ^= true, e)
    }),
    ("selection.add_next_match", |c, _, e| c.add_next_match(e)),
    ("selection.select_all_matches", |c, _, e| {
        c.select_all_matches(e)
    }),
    ("selection.toggle_column", |c, _, e| c.cmd_toggle_column(e)),
    ("settings.open", |c, _, e| c.cmd_open_settings(e)),
    ("settings.open_keymap", |c, _, e| c.cmd_open_keymap(e)),
    ("settings.reload", |c, _, _| {
        c.emit(crate::jobs::ServiceEffect::ReloadConfig)
    }),
    ("snippet.edit", |c, _, e| c.cmd_snippet_edit(e)),
    ("snippet.end", |c, _, _| c.cmd_snippet_end()),
    ("snippet.insert", |c, r, e| c.cmd_snippet_insert(&r.args, e)),
    ("snippet.next", |c, _, e| c.cmd_snippet_step(true, e)),
    ("snippet.previous", |c, _, e| c.cmd_snippet_step(false, e)),
    ("tab.activate", |c, r, e| c.activate_tab(&r.args, e)),
    ("tab.close", |c, _, e| c.close_tab(None, e)),
    ("tab.close_others", |c, _, e| c.close_other_tabs(None, e)),
    ("tab.next", |c, _, _| c.tab_step(true)),
    ("tab.previous", |c, _, _| c.tab_step(false)),
    ("tab.reopen_closed", |c, _, e| c.reopen_closed(e)),
    ("task.edit", |c, _, e| c.cmd_task_edit(e)),
    ("task.next_result", |c, _, e| c.cmd_task_step(true, e)),
    ("task.open_result", |c, _, e| c.cmd_task_open(e)),
    ("task.previous_result", |c, _, e| c.cmd_task_step(false, e)),
    ("task.rerun", |c, _, _| c.cmd_task_rerun()),
    ("task.run", |c, r, _| c.cmd_task_run(&r.args)),
    ("task.run_command", |c, r, _| c.cmd_task_command(&r.args)),
    ("task.show_output", |c, _, _| c.cmd_task_show()),
    ("task.stop", |c, _, _| c.cmd_task_stop()),
    ("view.actions", |c, _, _| c.show_actions()),
    ("view.cancel", |c, _, e| c.view_cancel(e)),
    ("view.char_info", |c, _, e| c.char_info(e)),
    ("view.check_characters", |c, _, _| c.check_characters()),
    ("view.close_diff", |c, _, e| c.close_diff(e)),
    ("view.close_pane", |c, _, e| c.close_pane(None, e)),
    ("view.count_characters", |c, _, _| c.count_characters()),
    ("view.equalize_panes", |c, _, e| c.equalize_panes(e)),
    ("view.focus_next", |c, _, _| c.focus_step(true)),
    ("view.focus_previous", |c, _, _| c.focus_step(false)),
    ("view.fold_all", |c, _, e| c.cmd_fold_all(e)),
    ("view.notices", |c, _, _| c.pick_notices()),
    ("view.pane_narrower", |c, _, e| {
        c.resize_pane(evo_ui::SplitDir::Horizontal, false, e)
    }),
    ("view.pane_shorter", |c, _, e| {
        c.resize_pane(evo_ui::SplitDir::Vertical, false, e)
    }),
    ("view.pane_taller", |c, _, e| {
        c.resize_pane(evo_ui::SplitDir::Vertical, true, e)
    }),
    ("view.pane_wider", |c, _, e| {
        c.resize_pane(evo_ui::SplitDir::Horizontal, true, e)
    }),
    ("view.set_language", |c, r, _| c.cmd_set_language(&r.args)),
    ("view.set_split", |c, r, _| c.set_split(&r.args)),
    ("view.set_theme", |c, r, _| c.cmd_set_theme(&r.args)),
    ("view.split_down", |c, _, e| {
        c.split_view(evo_ui::SplitDir::Vertical, e)
    }),
    ("view.split_right", |c, _, e| {
        c.split_view(evo_ui::SplitDir::Horizontal, e)
    }),
    ("view.toggle_fold", |c, r, e| c.cmd_toggle_fold(&r.args, e)),
    ("view.toggle_follow", |c, _, e| c.cmd_toggle_follow(e)),
    ("view.toggle_table", |c, r, e| {
        c.cmd_toggle_table(&r.args, e)
    }),
    ("view.toggle_whitespace", |c, _, _| c.toggle_whitespace()),
    ("view.toggle_wrap", |c, _, e| c.toggle_wrap(e)),
    ("view.unfold_all", |c, _, e| c.cmd_unfold_all(e)),
    ("workspace.trust", |c, _, _| c.cmd_trust()),
    ("workspace.untrust", |c, _, _| c.cmd_untrust()),
];

/// 名前空間ごとにまとめて受ける実行の関数 (カーソル、入力欄、確認、メニュー)。
const PREFIX_HANDLERS: &[(&str, Handler)] = &[
    ("confirm.", |c, r, e| c.confirm_command(&r.id, &r.args, e)),
    ("conflict.", |c, r, e| c.conflict_command(&r.id, e)),
    ("cursor.", |c, r, e| c.cursor_command(&r.id, e)),
    ("git.", |c, r, e| c.git_command(&r.id, e)),
    ("input.", |c, r, e| c.input_command(&r.id, &r.args, e)),
    ("lsp.", |c, r, e| c.lsp_command(&r.id, e)),
    ("menu.", |c, r, e| c.menu_command(&r.id, &r.args, e)),
    ("palette.", |c, r, e| c.palette_command(&r.id, &r.args, e)),
    ("select.", |c, r, e| c.cursor_command(&r.id, e)),
    ("table.cell_below", |c, _, e| c.table_below(e)),
    ("table.delete_column", |c, _, e| c.table_delete_column(e)),
    ("table.insert_column_left", |c, _, e| {
        c.table_insert_column(false, e)
    }),
    ("table.insert_column_right", |c, _, e| {
        c.table_insert_column(true, e)
    }),
    ("table.insert_row", |c, _, e| c.table_insert_row(e)),
    ("table.next_cell", |c, _, e| c.table_step(true, e)),
    ("table.next_irregular", |c, _, e| c.table_irregular(true, e)),
    ("table.previous_cell", |c, _, e| c.table_step(false, e)),
    ("table.previous_irregular", |c, _, e| {
        c.table_irregular(false, e)
    }),
    ("tree.", |c, r, e| c.tree_command(&r.id, &r.args, e)),
];

/// 組み込みのコマンドの実行の関数を引く。
pub(crate) fn handler(id: &str) -> Option<Handler> {
    if let Ok(i) = HANDLERS.binary_search_by(|(k, _)| (*k).cmp(id)) {
        return Some(HANDLERS[i].1);
    }
    PREFIX_HANDLERS
        .iter()
        .find(|(p, _)| id.starts_with(p))
        .map(|(_, h)| *h)
}

fn insert_text(c: &mut Core, r: &CommandRequest, env: &Env<'_>) {
    let Some(t) = r.args.get("text").and_then(Value::as_str) else {
        return;
    };
    if c.cur_doc().is_editable() {
        let t = c.main().eol.normalize(t);
        let origin = crate::core::edit_origin(r.origin);
        c.replace_selection(&t, GroupKind::Other, origin, env);
    } else {
        c.read_only_notice();
    }
}

/// 検索か置換の欄を開く。ほかの入力欄の中のキーでは開かず、打ちかけの文字を残す (05 §2.22)。
fn open_find(c: &mut Core, r: &CommandRequest, replace: bool, env: &Env<'_>) {
    if r.invoker != Invoker::Key || c.context() != Context::Input || c.finding() {
        c.open_find(replace, &r.args, env);
    }
}

fn select_all(c: &mut Core, _: &CommandRequest, _: &Env<'_>) {
    if c.context() == Context::Input {
        c.input_select_all();
    } else if c.context() == Context::Palette {
        c.palette_select_all();
    } else {
        let len = c.cur_doc().text.len_bytes();
        c.cur_view_mut().selection = Selection::single(Range::new(0, len));
        c.main_mut().history.seal();
    }
}

impl Core {
    /// 今の状態で満たしている条件。
    pub(crate) fn conditions(&self) -> Conditions {
        let mut c = Conditions::NONE;
        let doc = self.main();
        if self.cur_doc().is_editable() {
            c = c.and(Conditions::EDITABLE);
        }
        if !self.cur_view().selection.primary().is_empty() {
            c = c.and(Conditions::HAS_SELECTION);
        }
        if doc.path.is_some() {
            c = c.and(Conditions::HAS_PATH);
        }
        if self.cur_view().source.is_some() {
            c = c.and(Conditions::IN_DIFF);
        }
        if self.panes.len() > 1 {
            c = c.and(Conditions::HAS_SPLIT);
        }
        if !self.search.query.pattern.is_empty() {
            c = c.and(Conditions::SEARCHING);
        }
        if self.tree.is_some() {
            c = c.and(Conditions::HAS_TREE);
        }
        if self.work_root().is_some() {
            c = c.and(Conditions::HAS_ROOT);
        }
        if self.panes.len() > 1 || self.tree_shown() {
            c = c.and(Conditions::CAN_FOCUS_STEP);
        }
        if self.git.repo.is_some() || self.git_seek_dir().is_some() {
            c = c.and(Conditions::HAS_REPO);
        }
        if self
            .git
            .info
            .as_ref()
            .is_some_and(|i| i.operation.is_some())
        {
            c = c.and(Conditions::GIT_OPERATION);
        }
        if self.filer.desktop {
            c = c.and(Conditions::DESKTOP);
        }
        c
    }

    /// コマンドが今の状態で有効か (メニューとパレットで薄く出すかに使う)。
    pub fn command_enabled(&self, id: &str) -> bool {
        self.registry
            .get(id)
            .is_some_and(|s| self.conditions().contains(s.when))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Registry;

    #[test]
    fn handlers_are_sorted() {
        assert!(HANDLERS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn every_builtin_has_a_handler() {
        for spec in Registry::new().all() {
            assert!(
                handler(&spec.id).is_some(),
                "{} に実行の関数がない",
                spec.id
            );
        }
    }
}

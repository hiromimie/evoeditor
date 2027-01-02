//! メニューと、その場所の操作の一覧の並び (05 §7.1.1、§2.23、ADR-0117)。
//!
//! 似た操作は子のメニューにまとめ、1つの一覧を [`MAX_ITEMS`] 項目までにする。子の中に子は作らない。

use crate::commands::{Registry, command_label_id};

/// 1つの一覧に並べる項目の上限。
pub const MAX_ITEMS: usize = 15;

/// メニューの見出し (05 §7.1.1)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MenuGroupId {
    /// ファイル
    File,
    /// 編集
    Edit,
    /// 検索
    Search,
    /// 表示
    View,
    /// Git (v0.6。ADR-0075)
    Git,
    /// ツリー (v0.6.5。ADR-0084)
    Tree,
    /// 実行 (v0.6.16。ADR-0096)
    Run,
    /// ヘルプ
    Help,
}

impl MenuGroupId {
    /// 並び順。
    pub const ALL: [MenuGroupId; 8] = [
        MenuGroupId::File,
        MenuGroupId::Edit,
        MenuGroupId::Search,
        MenuGroupId::View,
        MenuGroupId::Tree,
        MenuGroupId::Run,
        MenuGroupId::Git,
        MenuGroupId::Help,
    ];

    /// 見出しの文言 ID。
    pub fn label_id(self) -> &'static str {
        match self {
            MenuGroupId::File => "menu-file",
            MenuGroupId::Edit => "menu-edit",
            MenuGroupId::Search => "menu-search",
            MenuGroupId::View => "menu-view",
            MenuGroupId::Git => "menu-git",
            MenuGroupId::Tree => "menu-tree",
            MenuGroupId::Run => "menu-run",
            MenuGroupId::Help => "menu-help",
        }
    }
}

/// メニューの中の置き場所 (フロントエンドの操作を足すとき)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuPlace {
    /// 見出し
    pub group: MenuGroupId,
    /// 子のメニューの名前の文言 ID。なければ、見出しのすぐ下に置く。まだない子は作る
    pub sub: Option<String>,
    /// この項目 (コマンドの ID か、子の文言 ID) の前に置く。なければ終わりに置く
    pub before: Option<String>,
}

/// フロントエンドが自分で行う操作 (05 §2.22)。選ばれると [`Effect::Command`](evo_ui::Effect::Command) を返す。
///
/// 名前の文言 ID は、ほかのコマンドと同じ `cmd-…` (`.` と `_` は `-`) と、分類の `category-…`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontCommand {
    /// コマンドの ID (`pro.view.zoom_in` など)
    pub id: String,
    /// メニューの置き場所
    pub menu: Option<MenuPlace>,
    /// 既定のキーと、効く場面
    pub keys: Vec<(String, crate::commands::Context)>,
}

/// 表の1行。
enum Entry {
    /// 区切り線
    Line,
    /// コマンド
    Cmd(&'static str),
    /// 子のメニュー (名前の文言 ID と中身)
    Sub(&'static str, &'static [Entry]),
}
use Entry::{Cmd, Line, Sub};

/// 一覧の1行 (登録した操作を足した後の形)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Node {
    Line,
    Cmd(String),
    Sub(String, Vec<Node>),
}

impl Node {
    fn id(&self) -> Option<&str> {
        match self {
            Node::Line => None,
            Node::Cmd(id) | Node::Sub(id, _) => Some(id),
        }
    }

    pub(crate) fn cmd(id: &str) -> Self {
        Node::Cmd(id.to_owned())
    }
}

/// 一覧の項目 (区切り線は、次の項目の印にする)。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Row<'a> {
    /// コマンドの ID か、子の名前の文言 ID
    pub id: &'a str,
    /// 子の中身 (なければ空)
    pub items: &'a [Node],
    /// 上に区切り線を引く
    pub line: bool,
}

/// 番号で引ける項目の並び。
pub(crate) fn rows(nodes: &[Node]) -> Vec<Row<'_>> {
    let mut out = Vec::new();
    let mut line = false;
    for n in nodes {
        let (id, items): (_, &[Node]) = match n {
            Node::Line => {
                line = !out.is_empty();
                continue;
            }
            Node::Cmd(id) => (id, &[]),
            Node::Sub(id, items) => (id, items),
        };
        let line = std::mem::take(&mut line);
        out.push(Row { id, items, line });
    }
    out
}

/// `keep` に合うコマンドだけを残す。中身のない子は消し、1つだけの子は、その項目に替える。
fn pick(entries: &[Entry], keep: &dyn Fn(&str) -> bool) -> Vec<Node> {
    let mut out = Vec::new();
    for e in entries {
        match e {
            Line => out.push(Node::Line),
            Cmd(id) if keep(id) => out.push(Node::cmd(id)),
            Cmd(_) => {}
            Sub(id, items) => {
                let items = pick(items, keep);
                match rows(&items).as_slice() {
                    [] => {}
                    [one] => out.push(Node::cmd(one.id)),
                    _ => out.push(Node::Sub((*id).to_owned(), items)),
                }
            }
        }
    }
    out
}

/// メニューの全体を作る。
pub(crate) fn build(registry: &Registry, front: &[FrontCommand]) -> Vec<Vec<Node>> {
    let keep = |id: &str| registry.get(id).is_some();
    let mut out: Vec<Vec<Node>> = MENUS.iter().map(|(_, items)| pick(items, &keep)).collect();
    for c in front {
        let Some(place) = &c.menu else { continue };
        let Some(g) = MenuGroupId::ALL.iter().position(|g| *g == place.group) else {
            continue;
        };
        put(&mut out[g], place, &c.id);
    }
    out
}

fn put(list: &mut Vec<Node>, place: &MenuPlace, id: &str) {
    let at = |list: &[Node]| {
        let before = place.before.as_deref();
        let found = before.and_then(|b| list.iter().position(|n| n.id() == Some(b)));
        found.unwrap_or(list.len())
    };
    let Some(sub) = &place.sub else {
        list.insert(at(list), Node::cmd(id));
        return;
    };
    let here = list.iter_mut().find_map(|n| match n {
        Node::Sub(s, items) if s == sub => Some(items),
        _ => None,
    });
    match here {
        Some(items) => items.insert(at(items), Node::cmd(id)),
        None => list.insert(at(list), Node::Sub(sub.clone(), vec![Node::cmd(id)])),
    }
}

/// 一覧の中で使う名前の文言 ID。見出しで分かる言葉を省いた名前があれば、それを使う。
pub(crate) fn item_label_id(id: &str) -> String {
    if id.starts_with("menu-sub-") || !id.contains('.') {
        return id.to_owned();
    }
    let full = command_label_id(id);
    match SHORT.binary_search(&id) {
        Ok(_) => full.replacen("cmd-", "menu-item-", 1),
        Err(_) => full,
    }
}

/// 短い名前と、子の名前の文言 ID (訳がそろうかを試験で確かめる)。
pub(crate) fn label_ids() -> Vec<String> {
    fn subs(entries: &[Entry], out: &mut Vec<String>) {
        for e in entries {
            if let Sub(id, _) = e
                && !out.iter().any(|x| x == id)
            {
                out.push((*id).to_owned());
            }
        }
    }
    let mut out: Vec<String> = SHORT.iter().map(|id| item_label_id(id)).collect();
    for (_, items) in MENUS {
        subs(items, &mut out);
    }
    for items in [TREE_FILE, TREE_FOLDER, TREE_EMPTY, TREE_DRIVES, EDITOR] {
        subs(items, &mut out);
    }
    out
}

/// どの場所の操作の一覧か。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// ツリーのファイル
    TreeFile,
    /// ツリーのフォルダ
    TreeFolder,
    /// 何も選んでいないツリー
    TreeEmpty,
    /// ドライブの一覧
    TreeDrives,
    /// 本文
    Editor,
}

/// その場所の操作の一覧。
pub(crate) fn actions(place: Place, keep: &dyn Fn(&str) -> bool) -> Vec<Node> {
    pick(
        match place {
            Place::TreeFile => TREE_FILE,
            Place::TreeFolder => TREE_FOLDER,
            Place::TreeEmpty => TREE_EMPTY,
            Place::TreeDrives => TREE_DRIVES,
            Place::Editor => EDITOR,
        },
        keep,
    )
}

/// メニューの並び ([`MenuGroupId::ALL`] の順)。
const MENUS: &[(MenuGroupId, &[Entry])] = &[
    (
        MenuGroupId::File,
        &[
            Cmd("file.new"),
            Cmd("file.open"),
            Cmd("file.open_folder"),
            Cmd("file.find"),
            Cmd("file.recent"),
            Line,
            Cmd("file.save"),
            Cmd("file.save_as"),
            Cmd("file.save_all"),
            Line,
            Sub(
                "menu-sub-compare",
                &[
                    Cmd("diff.with_saved"),
                    Cmd("file.history"),
                    Line,
                    Cmd("diff.with_file"),
                    Cmd("diff.with_document"),
                    Cmd("diff.with_clipboard"),
                ],
            ),
            Sub(
                "menu-sub-encoding",
                &[
                    Cmd("file.reopen_with_encoding"),
                    Cmd("file.set_save_encoding"),
                    Cmd("file.set_eol"),
                    Line,
                    Cmd("file.convert_folder"),
                ],
            ),
            Sub(
                "menu-sub-reload",
                &[
                    Cmd("file.reload"),
                    Cmd("file.cancel_load"),
                    Cmd("file.enable_editing"),
                ],
            ),
            Line,
            Sub(
                "menu-sub-settings",
                &[
                    Cmd("view.set_theme"),
                    Line,
                    Cmd("settings.open"),
                    Cmd("settings.open_keymap"),
                    Cmd("snippet.edit"),
                    Cmd("task.edit"),
                    Line,
                    Cmd("settings.reload"),
                ],
            ),
            Sub(
                "menu-sub-trust",
                &[
                    Cmd("workspace.trust"),
                    Cmd("workspace.untrust"),
                    Line,
                    Cmd("github.sign_in"),
                    Cmd("github.sign_out"),
                ],
            ),
            Line,
            Cmd("tab.close"),
            Cmd("app.quit"),
        ],
    ),
    (
        MenuGroupId::Edit,
        &[
            Cmd("edit.undo"),
            Cmd("edit.redo"),
            Line,
            Cmd("edit.cut"),
            Cmd("edit.copy"),
            Cmd("edit.paste"),
            Cmd("edit.select_all"),
            Line,
            Sub(
                "menu-sub-selection",
                &[
                    Cmd("selection.add_next_match"),
                    Cmd("selection.select_all_matches"),
                    Line,
                    Cmd("cursor.add_above"),
                    Cmd("cursor.add_below"),
                    Line,
                    Cmd("selection.toggle_column"),
                ],
            ),
            Sub(
                "menu-sub-lines",
                &[
                    Cmd("edit.indent"),
                    Cmd("edit.outdent"),
                    Line,
                    Cmd("edit.move_lines_up"),
                    Cmd("edit.move_lines_down"),
                    Cmd("edit.duplicate_lines_up"),
                    Cmd("edit.duplicate_lines_down"),
                    Line,
                    Cmd("edit.delete_lines"),
                    Cmd("edit.join_lines"),
                    Cmd("edit.remove_duplicate_lines"),
                    Line,
                    Cmd("edit.sort_lines_ascending"),
                    Cmd("edit.sort_lines_descending"),
                ],
            ),
            Sub(
                "menu-sub-convert",
                &[
                    Cmd("edit.to_uppercase"),
                    Cmd("edit.to_lowercase"),
                    Line,
                    Cmd("edit.to_halfwidth"),
                    Cmd("edit.to_fullwidth"),
                    Cmd("edit.to_fullwidth_katakana"),
                    Line,
                    Cmd("edit.to_katakana"),
                    Cmd("edit.to_hiragana"),
                    Line,
                    Cmd("edit.to_unicode_escape"),
                    Cmd("edit.from_unicode_escape"),
                ],
            ),
            Cmd("edit.toggle_comment"),
            Line,
            Sub(
                "menu-sub-code",
                &[
                    Cmd("lsp.complete"),
                    Cmd("lsp.rename"),
                    Line,
                    Cmd("lsp.format"),
                    Cmd("lsp.format_selection"),
                    Line,
                    Cmd("lsp.code_action"),
                    Cmd("lsp.organize_imports"),
                ],
            ),
            Sub(
                "menu-sub-macro",
                &[
                    Cmd("macro.toggle_record"),
                    Cmd("macro.play"),
                    Cmd("macro.play_times"),
                ],
            ),
            Cmd("snippet.insert"),
            Cmd("edit.filter_command"),
        ],
    ),
    (
        MenuGroupId::Search,
        &[
            Cmd("search.find"),
            Cmd("search.replace"),
            Cmd("search.next"),
            Cmd("search.previous"),
            Cmd("search.replace_all"),
            Line,
            Cmd("search.in_project"),
            Sub(
                "menu-sub-results",
                &[
                    Cmd("search.replace_in_project"),
                    Cmd("search.replace_in_project_apply"),
                    Cmd("search.cancel_project"),
                ],
            ),
            Cmd("search.extract_lines"),
            Line,
            Cmd("cursor.goto_line"),
            Cmd("cursor.matching_bracket"),
            Cmd("cursor.back"),
            Cmd("cursor.forward"),
            Line,
            Sub(
                "menu-sub-definitions",
                &[
                    Cmd("lsp.goto_definition"),
                    Cmd("lsp.goto_implementation"),
                    Cmd("lsp.goto_type_definition"),
                    Cmd("lsp.references"),
                    Line,
                    Cmd("lsp.document_symbols"),
                    Cmd("lsp.workspace_symbols"),
                    Line,
                    Cmd("lsp.hover"),
                    Cmd("lsp.signature_help"),
                ],
            ),
            Sub(
                "menu-sub-diagnostics",
                &[
                    Cmd("lsp.next_diagnostic"),
                    Cmd("lsp.previous_diagnostic"),
                    Cmd("lsp.diagnostics"),
                ],
            ),
        ],
    ),
    (
        MenuGroupId::View,
        &[
            Cmd("palette.open"),
            Cmd("view.notices"),
            Line,
            Cmd("view.toggle_wrap"),
            Cmd("view.toggle_whitespace"),
            Cmd("view.toggle_follow"),
            Cmd("view.set_language"),
            Line,
            Sub(
                "menu-sub-folding",
                &[
                    Cmd("view.toggle_fold"),
                    Cmd("view.fold_all"),
                    Cmd("view.unfold_all"),
                ],
            ),
            Sub(
                "menu-sub-table",
                &[
                    Cmd("view.toggle_table"),
                    Line,
                    Cmd("table.insert_row"),
                    Cmd("table.insert_column_right"),
                    Cmd("table.insert_column_left"),
                    Cmd("table.delete_column"),
                    Line,
                    Cmd("table.next_irregular"),
                    Cmd("table.previous_irregular"),
                ],
            ),
            Sub(
                "menu-sub-diff",
                &[
                    Cmd("diff.next_hunk"),
                    Cmd("diff.previous_hunk"),
                    Line,
                    Cmd("diff.apply_hunk"),
                    Cmd("diff.revert_hunk"),
                    Cmd("diff.take_left"),
                    Cmd("diff.take_right"),
                    Line,
                    Cmd("diff.toggle_layout"),
                    Cmd("diff.toggle_ignore_whitespace"),
                    Cmd("diff.refresh"),
                    Cmd("view.close_diff"),
                ],
            ),
            Sub(
                "menu-sub-characters",
                &[
                    Cmd("view.char_info"),
                    Cmd("view.check_characters"),
                    Cmd("view.count_characters"),
                    Line,
                    Cmd("search.next_unencodable"),
                ],
            ),
            Line,
            Sub(
                "menu-sub-tabs",
                &[
                    Cmd("tab.next"),
                    Cmd("tab.previous"),
                    Line,
                    Cmd("tab.close_others"),
                    Cmd("tab.reopen_closed"),
                ],
            ),
            Sub(
                "menu-sub-panes",
                &[
                    Cmd("view.split_right"),
                    Cmd("view.split_down"),
                    Line,
                    Cmd("view.focus_next"),
                    Cmd("view.focus_previous"),
                    Cmd("view.close_pane"),
                    Line,
                    Cmd("view.pane_wider"),
                    Cmd("view.pane_narrower"),
                    Cmd("view.pane_taller"),
                    Cmd("view.pane_shorter"),
                    Cmd("view.equalize_panes"),
                ],
            ),
        ],
    ),
    (
        MenuGroupId::Tree,
        &[
            Cmd("tree.toggle"),
            Cmd("tree.reveal_active"),
            Line,
            Cmd("tree.new_file"),
            Cmd("tree.new_folder"),
            Cmd("tree.rename"),
            Cmd("tree.delete"),
            Cmd("tree.undo"),
            Line,
            Sub(
                "menu-sub-move",
                &[
                    Cmd("tree.cut"),
                    Cmd("tree.copy"),
                    Cmd("tree.paste"),
                    Line,
                    Cmd("tree.move"),
                    Cmd("tree.duplicate"),
                    Cmd("tree.rename_many"),
                    Line,
                    Cmd("tree.stop"),
                ],
            ),
            Sub(
                "menu-sub-marks",
                &[
                    Cmd("tree.mark"),
                    Cmd("tree.mark_all"),
                    Cmd("tree.unmark_all"),
                ],
            ),
            Sub(
                "menu-sub-inspect",
                &[
                    Cmd("tree.copy_path"),
                    Cmd("tree.info"),
                    Cmd("tree.compare"),
                    Line,
                    Cmd("tree.reveal_in_os"),
                    Cmd("tree.open_with_default"),
                ],
            ),
            Line,
            Sub(
                "menu-sub-root",
                &[
                    Cmd("file.open_folder"),
                    Cmd("tree.parent"),
                    Cmd("tree.set_root"),
                    Cmd("tree.drives"),
                    Line,
                    Cmd("tree.bookmarks"),
                    Cmd("tree.add_bookmark"),
                    Line,
                    Cmd("tree.back"),
                    Cmd("tree.forward"),
                ],
            ),
            Sub(
                "menu-sub-tree-view",
                &[
                    Cmd("tree.sort"),
                    Cmd("tree.toggle_ignored"),
                    Cmd("tree.toggle_hidden"),
                    Line,
                    Cmd("tree.collapse_all"),
                    Cmd("tree.refresh"),
                ],
            ),
            Cmd("tree.more"),
        ],
    ),
    (
        MenuGroupId::Run,
        &[
            Cmd("task.run"),
            Cmd("task.run_command"),
            Cmd("task.rerun"),
            Cmd("task.stop"),
            Line,
            Cmd("task.show_output"),
            Cmd("task.next_result"),
            Cmd("task.previous_result"),
            Line,
            Cmd("task.edit"),
        ],
    ),
    (
        MenuGroupId::Git,
        &[
            Cmd("git.changes"),
            Cmd("git.commit"),
            Cmd("git.commit_amend"),
            Line,
            Cmd("git.fetch"),
            Cmd("git.pull"),
            Cmd("git.push"),
            Line,
            Cmd("git.log"),
            Sub(
                "menu-sub-branches",
                &[
                    Cmd("git.branches"),
                    Cmd("git.branch_create"),
                    Cmd("git.switch"),
                    Cmd("git.merge"),
                ],
            ),
            Sub("menu-sub-stash", &[Cmd("git.stash"), Cmd("git.stashes")]),
            Line,
            Cmd("git.continue"),
            Cmd("git.abort"),
            Line,
            Cmd("git.more"),
        ],
    ),
    (
        MenuGroupId::Help,
        &[
            Cmd("help.show"),
            Cmd("help.keys"),
            Line,
            Cmd("app.check_update"),
            Cmd("help.about"),
        ],
    ),
];

/// ツリーのファイル。
const TREE_FILE: &[Entry] = &[
    Cmd("tree.open"),
    Line,
    Cmd("tree.cut"),
    Cmd("tree.copy"),
    Cmd("tree.paste"),
    Line,
    Cmd("tree.rename"),
    Cmd("tree.delete"),
    Line,
    Cmd("tree.compare"),
    Cmd("tree.copy_path"),
    Cmd("tree.reveal_in_os"),
    Line,
    Sub("menu-sub-git", TREE_GIT),
    Sub(
        "menu-sub-more",
        &[
            Cmd("tree.duplicate"),
            Cmd("tree.move"),
            Cmd("tree.info"),
            Cmd("tree.open_with_default"),
            Line,
            Cmd("tree.new_file"),
            Cmd("tree.new_folder"),
            Line,
            Cmd("tree.set_root"),
            Cmd("tree.collapse_all"),
            Cmd("tree.refresh"),
            Line,
            Cmd("tree.more"),
        ],
    ),
];

/// ツリーのフォルダ。
const TREE_FOLDER: &[Entry] = &[
    Cmd("tree.open"),
    Line,
    Cmd("tree.new_file"),
    Cmd("tree.new_folder"),
    Line,
    Cmd("tree.cut"),
    Cmd("tree.copy"),
    Cmd("tree.paste"),
    Line,
    Cmd("tree.rename"),
    Cmd("tree.delete"),
    Line,
    Cmd("tree.compare"),
    Cmd("tree.copy_path"),
    Cmd("tree.reveal_in_os"),
    Line,
    Sub("menu-sub-git", TREE_GIT),
    Sub(
        "menu-sub-more",
        &[
            Cmd("tree.duplicate"),
            Cmd("tree.move"),
            Cmd("tree.info"),
            Line,
            Cmd("tree.add_bookmark"),
            Cmd("tree.set_root"),
            Line,
            Cmd("file.convert_folder"),
            Line,
            Cmd("tree.collapse_all"),
            Cmd("tree.refresh"),
            Line,
            Cmd("tree.more"),
        ],
    ),
];

/// ツリーの行への Git の操作。
const TREE_GIT: &[Entry] = &[
    Cmd("tree.git_stage"),
    Cmd("tree.git_unstage"),
    Cmd("tree.git_discard"),
];

/// 何も選んでいないツリー。
const TREE_EMPTY: &[Entry] = &[
    Cmd("tree.new_file"),
    Cmd("tree.new_folder"),
    Cmd("tree.paste"),
    Line,
    Cmd("tree.refresh"),
    Cmd("tree.more"),
];

/// ドライブの一覧。
const TREE_DRIVES: &[Entry] = &[
    Cmd("tree.open"),
    Line,
    Cmd("tree.add_bookmark"),
    Cmd("tree.remove_bookmark"),
    Line,
    Cmd("tree.refresh"),
];

/// 本文。
const EDITOR: &[Entry] = &[
    Cmd("edit.cut"),
    Cmd("edit.copy"),
    Cmd("edit.paste"),
    Line,
    Cmd("edit.toggle_comment"),
    Line,
    Cmd("lsp.goto_definition"),
    Cmd("lsp.references"),
    Cmd("lsp.hover"),
    Cmd("lsp.rename"),
    Sub(
        "menu-sub-code",
        &[
            Cmd("lsp.goto_implementation"),
            Cmd("lsp.goto_type_definition"),
            Line,
            Cmd("lsp.format"),
            Cmd("lsp.format_selection"),
            Cmd("lsp.code_action"),
        ],
    ),
    Line,
    Cmd("search.find"),
    Cmd("search.replace"),
    Cmd("edit.select_all"),
    Line,
    Sub(
        "menu-sub-compare",
        &[
            Cmd("diff.with_saved"),
            Cmd("diff.with_file"),
            Cmd("file.history"),
        ],
    ),
    Sub("menu-sub-git", &[Cmd("git.log_file"), Cmd("git.blame")]),
    Cmd("view.char_info"),
];

/// 一覧の中で短い名前を使うコマンド (ID の順)。
const SHORT: &[&str] = &[
    "diff.toggle_ignore_whitespace",
    "git.abort",
    "git.blame",
    "git.branch_create",
    "git.branches",
    "git.commit",
    "git.commit_amend",
    "git.continue",
    "git.fetch",
    "git.log",
    "git.log_file",
    "git.merge",
    "git.pull",
    "git.push",
    "git.stash",
    "git.stashes",
    "git.switch",
    "lsp.code_action",
    "settings.open",
    "settings.open_keymap",
    "snippet.edit",
    "task.edit",
    "tree.add_bookmark",
    "tree.back",
    "tree.bookmarks",
    "tree.collapse_all",
    "tree.compare",
    "tree.copy",
    "tree.copy_name",
    "tree.copy_path",
    "tree.copy_path_full",
    "tree.copy_path_relative",
    "tree.cut",
    "tree.delete",
    "tree.drives",
    "tree.duplicate",
    "tree.forward",
    "tree.git_discard",
    "tree.git_stage",
    "tree.git_unstage",
    "tree.info",
    "tree.mark",
    "tree.mark_all",
    "tree.move",
    "tree.new_file",
    "tree.new_folder",
    "tree.open",
    "tree.open_with_default",
    "tree.parent",
    "tree.paste",
    "tree.refresh",
    "tree.remove_bookmark",
    "tree.rename",
    "tree.rename_many",
    "tree.reveal_active",
    "tree.reveal_in_os",
    "tree.set_root",
    "tree.sort",
    "tree.sort_kind",
    "tree.sort_modified",
    "tree.sort_name",
    "tree.sort_reverse",
    "tree.sort_size",
    "tree.stop",
    "tree.toggle",
    "tree.toggle_hidden",
    "tree.toggle_ignored",
    "tree.undo",
    "tree.unmark_all",
    "view.toggle_table",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn all(nodes: &[Node], out: &mut Vec<String>) {
        for r in rows(nodes) {
            if r.items.is_empty() {
                out.push(r.id.to_owned());
            }
            all(r.items, out);
        }
    }

    fn check(name: &str, nodes: &[Node]) {
        let top = rows(nodes);
        assert!(top.len() <= MAX_ITEMS, "{name}: {}", top.len());
        for r in &top {
            let sub = rows(r.items);
            assert!(sub.len() <= MAX_ITEMS, "{name} {}: {}", r.id, sub.len());
            assert!(sub.iter().all(|x| x.items.is_empty()), "{name} {}", r.id);
        }
        let mut ids = Vec::new();
        all(nodes, &mut ids);
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "{name} に同じ項目がある");
    }

    /// 1つの一覧は上限までで、表のコマンドは全部登録してある。
    #[test]
    fn lists_are_short_and_registered() {
        let registry = Registry::new();
        let menus = build(&registry, &[]);
        assert!(MENUS.iter().map(|(g, _)| g).eq(MenuGroupId::ALL.iter()));
        for ((g, entries), nodes) in MENUS.iter().zip(&menus) {
            check(g.label_id(), nodes);
            assert_eq!(
                pick(entries, &|_| true),
                *nodes,
                "登録していないコマンドがある"
            );
        }
        for p in [
            Place::TreeFile,
            Place::TreeFolder,
            Place::TreeEmpty,
            Place::TreeDrives,
            Place::Editor,
        ] {
            let nodes = actions(p, &|_| true);
            check(&format!("{p:?}"), &nodes);
            assert_eq!(nodes, actions(p, &|id| registry.get(id).is_some()));
        }
        assert!(SHORT.is_sorted() && SHORT.iter().all(|id| registry.get(id).is_some()));
    }

    /// v0.7.0 のメニューにあった操作は、全部どこかにある。
    #[test]
    fn nothing_was_lost() {
        let mut ids = Vec::new();
        for m in build(&Registry::new(), &[]) {
            all(&m, &mut ids);
        }
        for id in V0_7_0.split_whitespace() {
            assert!(ids.iter().any(|x| x == id), "{id} がない");
        }
    }

    /// 子が1つだけになれば、子にしない。空の子は消す。
    #[test]
    fn small_submenus_are_lifted() {
        let nodes = actions(Place::Editor, &|id| {
            matches!(
                id,
                "edit.copy" | "git.blame" | "lsp.format" | "lsp.code_action"
            )
        });
        let r = rows(&nodes);
        let ids: Vec<&str> = r.iter().map(|r| r.id).collect();
        assert_eq!(ids, ["edit.copy", "menu-sub-code", "git.blame"]);
        assert_eq!(rows(r[1].items).len(), 2);
        assert!(!rows(r[1].items)[0].line);
    }

    #[test]
    fn front_commands_are_placed() {
        let place = |sub: Option<&str>, before: Option<&str>| MenuPlace {
            group: MenuGroupId::View,
            sub: sub.map(str::to_owned),
            before: before.map(str::to_owned),
        };
        let cmd = |id: &str, menu| FrontCommand {
            id: id.to_owned(),
            menu: Some(menu),
            keys: Vec::new(),
        };
        let front = [
            cmd("x.a", place(Some("menu-sub-x"), Some("menu-sub-tabs"))),
            cmd("x.b", place(Some("menu-sub-x"), None)),
            cmd("x.c", place(Some("menu-sub-x"), Some("x.b"))),
            cmd("x.d", place(None, Some("palette.open"))),
            cmd("x.e", place(None, None)),
        ];
        let menus = build(&Registry::new(), &front);
        let r = rows(&menus[3]);
        let at = |id: &str| r.iter().position(|r| r.id == id).unwrap();
        assert_eq!((at("x.d"), at("x.e")), (0, r.len() - 1));
        assert_eq!(at("menu-sub-x") + 1, at("menu-sub-tabs"));
        let sub: Vec<&str> = rows(r[at("menu-sub-x")].items)
            .iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(sub, ["x.a", "x.c", "x.b"]);
    }

    const V0_7_0: &str = "\
        file.new file.open file.find file.recent file.save file.save_as file.save_all \
        file.reload file.history file.convert_folder file.reopen_with_encoding \
        file.set_save_encoding file.set_eol file.cancel_load file.enable_editing \
        file.open_folder settings.open settings.open_keymap settings.reload \
        workspace.trust workspace.untrust tab.close tab.close_others tab.reopen_closed \
        app.quit github.sign_in github.sign_out edit.undo edit.redo edit.cut edit.copy \
        edit.paste edit.select_all selection.add_next_match \
        selection.select_all_matches selection.toggle_column cursor.add_above \
        cursor.add_below edit.indent edit.outdent edit.toggle_comment \
        edit.duplicate_lines_down edit.duplicate_lines_up edit.move_lines_up \
        edit.move_lines_down edit.delete_lines edit.join_lines \
        edit.sort_lines_ascending edit.sort_lines_descending \
        edit.remove_duplicate_lines edit.to_uppercase edit.to_lowercase \
        edit.to_halfwidth edit.to_fullwidth edit.to_fullwidth_katakana \
        edit.to_katakana edit.to_hiragana edit.to_unicode_escape \
        edit.from_unicode_escape edit.filter_command snippet.insert snippet.edit \
        macro.toggle_record macro.play macro.play_times lsp.complete lsp.rename \
        lsp.format lsp.format_selection lsp.code_action lsp.organize_imports \
        search.find search.replace search.next search.previous search.replace_all \
        search.extract_lines search.in_project cursor.goto_line \
        cursor.matching_bracket search.cancel_project search.replace_in_project \
        search.replace_in_project_apply search.next_unencodable view.set_theme \
        diff.with_saved diff.with_file diff.next_hunk diff.previous_hunk \
        diff.apply_hunk diff.revert_hunk diff.take_left diff.take_right diff.refresh \
        diff.toggle_ignore_whitespace diff.with_document diff.toggle_layout \
        diff.with_clipboard view.char_info view.check_characters view.count_characters \
        view.notices view.close_diff tab.next tab.previous view.split_right \
        view.split_down view.focus_next view.focus_previous view.close_pane \
        view.pane_wider view.pane_narrower view.pane_taller view.pane_shorter \
        view.equalize_panes view.toggle_table table.insert_row \
        table.insert_column_right table.insert_column_left table.delete_column \
        table.next_irregular table.previous_irregular view.toggle_wrap \
        view.toggle_fold view.fold_all view.unfold_all view.toggle_whitespace \
        view.toggle_follow view.set_language lsp.next_diagnostic \
        lsp.previous_diagnostic lsp.diagnostics lsp.hover lsp.goto_definition \
        lsp.goto_implementation lsp.goto_type_definition lsp.references \
        lsp.signature_help lsp.document_symbols lsp.workspace_symbols cursor.back \
        cursor.forward palette.open git.changes git.commit git.commit_amend git.fetch \
        git.pull git.push git.log git.branches git.branch_create git.switch git.merge \
        git.stash git.stashes git.continue git.abort git.more tree.toggle \
        tree.reveal_active tree.new_file tree.new_folder tree.rename tree.rename_many \
        tree.delete tree.cut tree.copy tree.paste tree.move tree.duplicate \
        tree.copy_path tree.mark tree.mark_all tree.unmark_all tree.undo tree.stop \
        tree.reveal_in_os tree.open_with_default tree.info tree.compare \
        file.open_folder tree.parent tree.set_root tree.drives tree.bookmarks \
        tree.add_bookmark tree.back tree.forward tree.sort tree.toggle_ignored \
        tree.toggle_hidden tree.collapse_all tree.refresh tree.more task.run \
        task.run_command task.rerun task.stop task.show_output task.next_result \
        task.previous_result task.edit help.show help.keys app.check_update help.about";
}

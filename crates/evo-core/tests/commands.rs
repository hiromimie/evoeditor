//! 組み込みのコマンドの受け手 (05 §3.2.2、ADR-0092)。

mod common;

use common::git_repo;
use evo_core::commands::Registry;
use evo_ui::Value;

/// 登録簿にあるコマンドは、どれも受け手がある。
///
/// 名前空間をまとめて受ける関数 (`git.`、`tree.` など) では、行を書き忘れても表の検査に
/// 掛からないので、受け手が動く状態にして、1つずつ動かす。
#[test]
fn every_builtin_command_is_handled() {
    let mut missing = Vec::new();
    for spec in Registry::new().all() {
        let id = spec.id.as_str();
        let mut h = git_repo();
        match id.split_once('.').map(|(space, _)| space) {
            Some("confirm") => {
                h.cmd_args(
                    "edit.insert_text",
                    Value::object([("text", Value::from("x"))]),
                );
                h.cmd("tab.close");
                assert!(h.confirm_message().is_some());
            }
            Some("input") => {
                h.cmd("search.find");
            }
            Some("palette") => {
                h.cmd("palette.open");
            }
            Some("menu") => {
                h.cmd("menu.open");
            }
            _ => {}
        }
        h.cmd(id);
        if h.notice().is_some_and(|m| m.id == "notice-unknown-command") {
            missing.push(id.to_owned());
        }
    }
    assert!(missing.is_empty(), "受け手がない: {missing:?}");
}

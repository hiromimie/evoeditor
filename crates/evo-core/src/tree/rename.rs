//! まとめて名前の変更 (05 §2.7.1、ADR-0090)。
//!
//! 印を付けた項目の名前を1行に1つずつ並べた文書を開き、確定したら変わった行だけを
//! 1つの操作にする。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use evo_text::{Selection, Text};
use evo_ui::{Message, Notice, StatusItem};

use super::ops::{Batch, Item, OpKind};
use crate::commands::Context;
use crate::core::{Core, Env};
use crate::document::DocRole;
use crate::jobs::{DocId, FileOp};
use crate::paths::key;
use crate::sanitize::sanitize;

/// 名前の一覧の文書が持つもの。
#[derive(Debug, Clone)]
pub(crate) struct RenameList {
    /// 行の順の、元のパス
    items: Vec<PathBuf>,
}

/// 確定できないわけ (行は 0 から)。
#[derive(Debug, PartialEq, Eq)]
enum Refused {
    /// 行の数が違う
    Lines { want: usize, got: usize },
    /// 使えない名前
    Name { line: usize },
    /// 前の行と同じ名前
    Twice { line: usize, first: usize },
    /// 変えない項目の名前とぶつかる
    Taken { line: usize },
}

impl Core {
    /// `tree.rename_many`。印が2つ以上なければ、1つの名前の入力欄を出す。
    pub(super) fn tree_rename_many(&mut self) {
        let items = self.tree_targets();
        if items.len() < 2 {
            self.tree_ask_rename();
            return;
        }
        let mut names = Vec::with_capacity(items.len());
        for p in &items {
            // 1行に書けない名前は、書き戻すと別の名前になるので断る
            match p.file_name().and_then(|n| n.to_str()) {
                Some(n) if !n.chars().any(char::is_control) => names.push(n),
                _ => {
                    self.notify(Notice::error(
                        Message::new("notice-tree-rename-unlistable")
                            .arg("path", sanitize(&p.to_string_lossy())),
                    ));
                    return;
                }
            }
        }
        let body = names.join("\n");
        let old = self
            .docs
            .values()
            .find(|d| matches!(d.role, DocRole::RenameList(_)))
            .map(|d| d.id);
        // 同じ項目で開き直したときは、書きかけを残す
        let keep = old.is_some_and(
            |id| matches!(&self.docs[&id].role, DocRole::RenameList(l) if l.items == items),
        );
        if let Some(id) = old.filter(|_| !keep) {
            self.close_doc_views(id);
        }
        let doc = self.git_tab(old.filter(|_| keep));
        if !keep && let Some(d) = self.docs.get_mut(&doc) {
            d.title = Some(Message::new("tree-rename-title").arg("count", items.len() as u64));
            d.role = DocRole::RenameList(Box::new(RenameList { items }));
            d.eol = evo_text::Eol::Lf;
            d.set_text(Text::from_str(&body));
        }
        self.redraw = true;
    }

    /// `tree.rename_apply`。確かめてから、変わった行だけの名前を変える。
    pub(super) fn tree_rename_apply(&mut self, env: &Env<'_>) {
        let doc = self.cur_view().doc;
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        let DocRole::RenameList(list) = &d.role else {
            self.info("notice-tree-rename-not-list");
            return;
        };
        if self.filer.ops.renaming(doc) {
            return; // もう頼んである
        }
        let text = d.text.to_string_lossless();
        let checked = check(&list.items, &text, |dir| self.names_in(dir));
        match checked {
            Ok(pairs) if pairs.is_empty() => self.info("notice-tree-rename-same"),
            Ok(pairs) => {
                let op = match &pairs[..] {
                    [(from, to)] => FileOp::Rename {
                        from: from.clone(),
                        to: to.clone(),
                    },
                    _ => FileOp::RenameMany(pairs.clone()),
                };
                self.queue_ops(Batch::one(OpKind::Rename, op, Item::Renamed(pairs)).for_doc(doc));
            }
            Err(why) => {
                let (line, m) = why.message(&text);
                self.rename_list_goto(doc, line, env);
                self.notify(Notice::error(m));
            }
        }
    }

    /// 読んであるフォルダの中の項目のパス (比べるための形)。
    fn names_in(&self, dir: &Path) -> HashSet<PathBuf> {
        self.tree
            .as_ref()
            .and_then(|t| t.listing(dir))
            .map(|l| l.entries.iter().map(|e| key(&dir.join(&e.name))).collect())
            .unwrap_or_default()
    }

    /// 名前の一覧の行へカーソルを移す。
    fn rename_list_goto(&mut self, doc: DocId, line: usize, env: &Env<'_>) {
        let Some(d) = self.docs.get(&doc) else {
            return;
        };
        let line = line.min(d.text.len_lines().saturating_sub(1));
        let at = d.text.line_start(line);
        for v in self.views.values_mut().filter(|v| v.doc == doc) {
            v.selection = Selection::point(at);
        }
        if self.cur_view().doc == doc {
            self.ensure_visible(env);
        }
        self.redraw = true;
    }

    /// 名前を変え終えた: 一覧のタブを閉じて、ツリーへ戻る。
    pub(super) fn rename_list_done(&mut self, doc: DocId) {
        if !self.docs.contains_key(&doc) {
            return;
        }
        let front = self.cur_view().doc == doc;
        self.close_doc_views(doc);
        if front && let Some(t) = self.tree.as_mut().filter(|t| t.shown) {
            t.focused = true;
        }
    }

    /// 名前を変えられなかった: わけになった行へカーソルを移す (一覧は残す)。
    pub(super) fn rename_list_failed(&mut self, doc: DocId, item: &Item, at: &Path, env: &Env<'_>) {
        let Item::Renamed(pairs) = item else {
            return;
        };
        let line = self.docs.get(&doc).and_then(|d| match &d.role {
            DocRole::RenameList(l) => {
                let from = &pairs.iter().find(|(_, to)| to == at)?.0;
                l.items.iter().position(|p| p == from)
            }
            _ => None,
        });
        if let Some(line) = line {
            self.rename_list_goto(doc, line, env);
        }
    }

    /// キーの文脈 (`rename_list`)。
    pub(crate) fn rename_list_context(&self) -> Option<Context> {
        matches!(self.cur_doc().role, DocRole::RenameList(_)).then_some(Context::RenameList)
    }

    /// 名前の一覧で出す、確定のキーの案内。
    pub(crate) fn rename_list_hint(&self) -> Option<StatusItem> {
        self.rename_list_context()?;
        let keys = self
            .keymap
            .keys_for(Context::RenameList, "tree.rename_apply")
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" / ");
        Some(StatusItem::Job(
            Message::new("status-tree-rename-list").arg("key", keys),
        ))
    }
}

/// 本文を行に分け、変わったものの組にする。確かめに通らなければ、わけを返す。
fn check(
    items: &[PathBuf],
    text: &str,
    names_in: impl Fn(&Path) -> HashSet<PathBuf>,
) -> Result<Vec<(PathBuf, PathBuf)>, Refused> {
    // 終わりの空の行は、打ち足しやすいので許す
    let lines: Vec<&str> = text.trim_end_matches(['\r', '\n']).lines().collect();
    if lines.len() != items.len() {
        return Err(Refused::Lines {
            want: items.len(),
            got: lines.len(),
        });
    }
    let mut first: HashMap<PathBuf, usize> = HashMap::new();
    let mut goals = Vec::with_capacity(items.len());
    for (line, (from, name)) in items.iter().zip(&lines).enumerate() {
        let same = from.file_name().is_some_and(|n| n == *name);
        let name = if same { name } else { name.trim() };
        if !same && !super::usable_name(name) {
            return Err(Refused::Name { line });
        }
        let to = from.with_file_name(name);
        if let Some(first) = first.insert(key(&to), line) {
            return Err(Refused::Twice { line, first });
        }
        goals.push(to);
    }
    // 一覧にない項目の名前とぶつからないか
    let ours: HashSet<PathBuf> = items.iter().map(|p| key(p)).collect();
    let mut listed: HashMap<&Path, HashSet<PathBuf>> = HashMap::new();
    for (line, (from, to)) in items.iter().zip(&goals).enumerate() {
        let Some(dir) = from.parent() else {
            continue;
        };
        let k = key(to);
        let names = listed.entry(dir).or_insert_with(|| names_in(dir));
        if from != to && !ours.contains(&k) && names.contains(&k) {
            return Err(Refused::Taken { line });
        }
    }
    Ok(items
        .iter()
        .cloned()
        .zip(goals)
        .filter(|(from, to)| from != to)
        .collect())
}

impl Refused {
    /// カーソルを移す行と、知らせの文。
    fn message(&self, text: &str) -> (usize, Message) {
        let at = |id: &str, line: usize| {
            let name = text.lines().nth(line).unwrap_or_default();
            Message::new(id)
                .arg("line", line as u64 + 1)
                .arg("name", sanitize(name))
        };
        match *self {
            Self::Lines { want, got } => (
                want.min(got),
                Message::new("notice-tree-rename-lines")
                    .arg("want", want as u64)
                    .arg("got", got as u64),
            ),
            Self::Name { line } => (line, at("notice-tree-rename-name", line)),
            Self::Twice { line, first } => (
                line,
                at("notice-tree-rename-twice", line).arg("first", first as u64 + 1),
            ),
            Self::Taken { line } => (line, at("notice-tree-rename-taken", line)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_every_line_before_renaming() {
        let d = Path::new("d");
        let items: Vec<PathBuf> = ["a", "b", " c"].iter().map(|n| d.join(n)).collect();
        let run = |text: &str| {
            check(&items, text, |_| {
                ["a", "b", " c", "keep"]
                    .iter()
                    .map(|n| key(&d.join(n)))
                    .collect()
            })
        };
        // 入れ替え。空白で始まる名前も、変えなければそのまま
        assert_eq!(
            run("b\na\n c\n"),
            Ok(vec![(d.join("a"), d.join("b")), (d.join("b"), d.join("a"))])
        );
        assert_eq!(run("a\nb\n c"), Ok(vec![]));
        assert_eq!(run("a\nb"), Err(Refused::Lines { want: 3, got: 2 }));
        assert_eq!(run("a\n\n c"), Err(Refused::Name { line: 1 }));
        for bad in ["x/y", "x\\y", "..", ".", "  "] {
            assert_eq!(
                run(&format!("{bad}\nb\n c")),
                Err(Refused::Name { line: 0 })
            );
        }
        assert_eq!(run("a\na\n c"), Err(Refused::Twice { line: 1, first: 0 }));
        assert_eq!(run("a\nkeep\n c"), Err(Refused::Taken { line: 1 }));
        // 別のフォルダなら同じ名前でよい
        let two = [d.join("a"), Path::new("e").join("b")];
        assert!(check(&two, "x\nx", |_| HashSet::new()).is_ok());
    }
}

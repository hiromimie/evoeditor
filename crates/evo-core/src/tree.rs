//! ファイルツリー (05 §2.7、FR-403)。
//!
//! 根のフォルダ1つと、展開しているフォルダの中身を持つ。フォルダの中身はジョブで読み
//! (evo-workspace)、展開しているフォルダだけを監視する。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use evo_ui::{InputKind, Message, Notice, TreeModel, TreeRow, TreeRowKind, Value};

use crate::core::{Core, Env, JobPurpose};
use crate::jobs::{DirListing, FileOp, FileOpError, JobId, JobKind, JobOutcome};
use crate::sanitize::sanitize;
use crate::ui::{Field, InputPurpose, InputState};

/// フォルダの中身の状態。
#[derive(Debug, Clone)]
enum DirState {
    /// 読んでいる (前の中身があれば出しておく)
    Loading(Option<DirListing>),
    /// 読めた
    Loaded(DirListing),
    /// 読めなかった (理由)
    Failed(String),
}

/// ツリーの操作 (ジョブの目的)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TreeJob {
    /// フォルダを読む
    List(PathBuf),
    /// 新しいファイルかフォルダを作った
    Create { path: PathBuf, folder: bool },
    /// 名前を変えた
    Rename { from: PathBuf, to: PathBuf },
}

/// ファイルツリーの状態。
#[derive(Debug, Clone)]
pub(crate) struct TreeState {
    /// 根
    root: PathBuf,
    /// 出しているか
    pub shown: bool,
    /// フォーカスがあるか
    pub focused: bool,
    /// フォルダの中身
    dirs: BTreeMap<PathBuf, DirState>,
    /// 展開しているフォルダ (根を含む)
    expanded: BTreeSet<PathBuf>,
    /// 読み終えたらもう一度読むフォルダ (読んでいる間に監視の通知が来た)
    again: BTreeSet<PathBuf>,
    /// 選んでいる行のパス
    selected: Option<PathBuf>,
    /// 最初に見せる行
    first: usize,
    /// 見せられる行数 (フロントエンドが送る)
    pub rows: u32,
}

/// 1つの行 (計算したもの)。
struct Row {
    depth: u32,
    path: Option<PathBuf>,
    name: String,
    kind: TreeRowKind,
}

impl TreeState {
    fn new(root: PathBuf) -> Self {
        Self {
            expanded: BTreeSet::from([root.clone()]),
            root,
            shown: true,
            focused: true,
            dirs: BTreeMap::new(),
            again: BTreeSet::new(),
            selected: None,
            first: 0,
            rows: 20,
        }
    }

    fn listing(&self, dir: &Path) -> Option<&DirListing> {
        match self.dirs.get(dir)? {
            DirState::Loading(l) => l.as_ref(),
            DirState::Loaded(l) => Some(l),
            DirState::Failed(_) => None,
        }
    }

    /// 見える行 (根の直下から)。
    fn rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        self.collect(&self.root, 0, &mut out);
        out
    }

    fn collect(&self, dir: &Path, depth: u32, out: &mut Vec<Row>) {
        let special = |kind| Row {
            depth,
            path: None,
            name: String::new(),
            kind,
        };
        match self.dirs.get(dir) {
            None | Some(DirState::Loading(None)) => {
                out.push(special(TreeRowKind::Loading));
                return;
            }
            Some(DirState::Failed(e)) => {
                out.push(special(TreeRowKind::Error(e.clone())));
                return;
            }
            _ => {}
        }
        let Some(l) = self.listing(dir) else {
            return;
        };
        for e in &l.entries {
            let path = dir.join(&e.name);
            let expanded = e.is_dir && self.expanded.contains(&path);
            let kind = if e.is_dir {
                TreeRowKind::Folder {
                    expanded,
                    link: e.link,
                    ignored: e.ignored,
                }
            } else {
                TreeRowKind::File {
                    link: e.link,
                    offline: e.offline,
                    ignored: e.ignored,
                }
            };
            out.push(Row {
                depth,
                path: Some(path.clone()),
                name: sanitize(&e.name),
                kind,
            });
            if expanded {
                self.collect(&path, depth + 1, out);
            }
        }
        if l.more > 0 {
            out.push(special(TreeRowKind::More(l.more as u64)));
        }
    }

    /// 選んでいる行の番号 (選べる行がなければ `None`)。
    fn selected_index(&self, rows: &[Row]) -> Option<usize> {
        let by_path = self
            .selected
            .as_ref()
            .and_then(|s| rows.iter().position(|r| r.path.as_ref() == Some(s)));
        by_path.or_else(|| rows.iter().position(|r| r.path.is_some()))
    }

    /// 選んでいる行が見えるように、最初の行を直す。
    fn fix_scroll(&mut self) {
        let rows = self.rows();
        let h = (self.rows as usize).max(1);
        if let Some(i) = self.selected_index(&rows) {
            if i < self.first {
                self.first = i;
            } else if i >= self.first + h {
                self.first = i + 1 - h;
            }
        }
        self.first = self.first.min(rows.len().saturating_sub(h));
    }

    /// 展開しているフォルダのうち、根からたどれるもの (監視する)。
    pub(crate) fn watched_dirs(&self) -> Vec<PathBuf> {
        if !self.shown {
            return Vec::new();
        }
        self.expanded
            .iter()
            .filter(|d| {
                d.starts_with(&self.root)
                    && d.ancestors()
                        .take_while(|a| a.starts_with(&self.root))
                        .skip(1)
                        .all(|a| self.expanded.contains(a))
            })
            .cloned()
            .collect()
    }
}

impl Core {
    /// ツリーにフォーカスがあるか (入力欄などが開いていないとき)。
    pub(crate) fn tree_focused(&self) -> bool {
        self.tree.as_ref().is_some_and(|t| t.shown && t.focused)
    }

    /// ツリーの根 (開いているフォルダ)。
    pub(crate) fn tree_root(&self) -> Option<&Path> {
        self.tree.as_ref().map(|t| t.root.as_path())
    }

    /// ツリーを出しているか。
    pub(crate) fn tree_shown(&self) -> bool {
        self.tree.as_ref().is_some_and(|t| t.shown)
    }

    /// フォルダを根にしてツリーを開く (`file.open_folder`、04 §8.3)。開いているタブはそのまま。
    pub(crate) fn open_folder(&mut self, path: PathBuf) {
        let mut t = TreeState::new(path.clone());
        if let Some(old) = &self.tree {
            t.rows = old.rows;
        }
        self.tree = Some(t);
        self.tree_list(path);
        self.redraw = true;
    }

    /// `file.open_folder`。引数がなければ入力欄で尋ねる。
    pub(crate) fn cmd_open_folder(&mut self, args: &Value) {
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            self.open_folder(PathBuf::from(p));
            return;
        }
        let start = self
            .tree
            .as_ref()
            .map(|t| t.root.clone())
            .or_else(|| {
                self.main()
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(Path::to_path_buf)
            })
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.open_input(InputState::new(
            InputKind::FolderPath,
            InputPurpose::OpenFolder,
            vec![Field::new("input-path", start)],
        ));
    }

    /// フォルダの中身を読むジョブを出す。
    fn tree_list(&mut self, dir: PathBuf) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        if matches!(t.dirs.get(&dir), Some(DirState::Loading(_))) {
            // 読んでいる途中なら、終わってからもう一度読む
            t.again.insert(dir);
            return;
        }
        let prev = match t.dirs.remove(&dir) {
            Some(DirState::Loaded(l)) => Some(l),
            _ => None,
        };
        t.dirs.insert(dir.clone(), DirState::Loading(prev));
        let root = t.root.clone();
        let exclude = self.settings.tree_exclude.clone();
        let show_ignored = self.settings.tree_show_ignored;
        let doc = self.main_id();
        self.start_job(
            doc,
            JobKind::ListDir {
                path: dir.clone(),
                root,
                exclude,
                show_ignored,
            },
            JobPurpose::Tree(TreeJob::List(dir)),
        );
    }

    /// 展開しているフォルダをすべて読み直す (`tree.refresh`、フォーカスが来たとき)。
    fn tree_refresh(&mut self) {
        let Some(t) = self.tree.as_ref() else {
            return;
        };
        for d in t.watched_dirs() {
            self.tree_list(d);
        }
    }

    /// ツリーのジョブの結果。
    pub(crate) fn tree_job_done(&mut self, job: TreeJob, outcome: JobOutcome, env: &Env<'_>) {
        self.redraw = true;
        match (job, outcome) {
            (TreeJob::List(dir), JobOutcome::Listed(r)) => {
                let Some(t) = self.tree.as_mut() else {
                    return;
                };
                if !t.dirs.contains_key(&dir) {
                    return; // 根を置き換えた
                }
                let st = match r {
                    Ok(l) => DirState::Loaded(l),
                    Err(e) => DirState::Failed(sanitize(&e)),
                };
                t.dirs.insert(dir.clone(), st);
                t.fix_scroll();
                if t.again.remove(&dir) {
                    self.tree_list(dir);
                }
            }
            (TreeJob::Create { path, folder }, JobOutcome::FileOpDone(r)) => match r {
                Ok(()) => {
                    if let Some(t) = self.tree.as_mut() {
                        t.selected = Some(path.clone());
                    }
                    if let Some(parent) = path.parent() {
                        self.tree_list(parent.to_path_buf());
                    }
                    if !folder {
                        self.request_open(path, None, false, env);
                    }
                }
                Err(e) => self.tree_op_failed(&path, e),
            },
            (TreeJob::Rename { from, to }, JobOutcome::FileOpDone(r)) => match r {
                Ok(()) => self.renamed(&from, &to),
                Err(e) => self.tree_op_failed(&to, e),
            },
            _ => {}
        }
    }

    fn tree_op_failed(&mut self, path: &Path, e: FileOpError) {
        let name = sanitize(&path.to_string_lossy());
        let m = match e {
            FileOpError::Exists => Message::new("notice-tree-exists").arg("path", name),
            FileOpError::Other(s) => Message::new("notice-tree-failed")
                .arg("path", name)
                .arg("reason", sanitize(&s)),
        };
        self.notify(Notice::error(m));
    }

    /// 名前を変えた。開いている文書のパスと、ツリーの状態を合わせる。
    fn renamed(&mut self, from: &Path, to: &Path) {
        let moved = |p: &Path| -> Option<PathBuf> {
            let rest = p.strip_prefix(from).ok()?;
            Some(if rest.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(rest)
            })
        };
        let ids: Vec<_> = self.docs.keys().copied().collect();
        for id in ids {
            let d = self.docs.get_mut(&id).expect("ある");
            if let Some(np) = d.path.as_deref().and_then(moved) {
                d.path = Some(np);
                self.detect_language(id);
            }
        }
        if let Some(t) = self.tree.as_mut() {
            t.expanded = std::mem::take(&mut t.expanded)
                .into_iter()
                .map(|p| moved(&p).unwrap_or(p))
                .collect();
            t.dirs.retain(|p, _| !p.starts_with(from));
            t.selected = Some(to.to_path_buf());
        }
        for d in [from.parent(), to.parent()].into_iter().flatten() {
            self.tree_list(d.to_path_buf());
        }
        let expanded: Vec<PathBuf> = self
            .tree
            .as_ref()
            .map(|t| {
                t.expanded
                    .iter()
                    .filter(|p| p.starts_with(to))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        for d in expanded {
            self.tree_list(d);
        }
        self.redraw = true;
    }

    /// 監視の通知 (04 §5.6)。展開しているフォルダの中が変わったら読み直す。
    pub(crate) fn tree_file_changed(&mut self, path: Option<&Path>) {
        let Some(t) = self.tree.as_ref() else {
            return;
        };
        let watched = t.watched_dirs();
        let targets: Vec<PathBuf> = match path {
            None => watched,
            Some(p) => watched
                .into_iter()
                .filter(|d| p.parent() == Some(d.as_path()) || p == d.as_path())
                .collect(),
        };
        for d in targets {
            self.tree_list(d);
        }
    }

    /// フォーカスをツリーへ移す。監視できない場所もあるので、読み直す。
    pub(crate) fn tree_focus(&mut self) {
        if let Some(t) = self.tree.as_mut() {
            t.shown = true;
            t.focused = true;
        }
        self.tree_refresh();
        self.redraw = true;
    }

    /// フォーカスを編集の区画へ戻す。
    pub(crate) fn tree_unfocus(&mut self) {
        if let Some(t) = self.tree.as_mut() {
            t.focused = false;
        }
        self.redraw = true;
    }

    /// `tree.*` のコマンド。
    pub(crate) fn tree_command(&mut self, id: &str, env: &Env<'_>) {
        if id == "tree.toggle" {
            match self.tree.as_mut() {
                None => {
                    // 根がなければ、前のタブのファイルのフォルダを尋ねる
                    self.cmd_open_folder(&Value::Null);
                }
                Some(t) if t.shown && t.focused => {
                    t.shown = false;
                    t.focused = false;
                }
                Some(_) => self.tree_focus(),
            }
            self.redraw = true;
            return;
        }
        if self.tree.is_none() {
            return;
        }
        match id {
            "tree.refresh" => self.tree_refresh(),
            "tree.reveal_active" => self.tree_reveal(),
            "tree.leave" => self.tree_unfocus(),
            "tree.parent" => self.tree_parent(),
            "tree.new_file" => self.tree_ask_new(false),
            "tree.new_folder" => self.tree_ask_new(true),
            "tree.rename" => self.tree_ask_rename(),
            "tree.open" => self.tree_open(env),
            "tree.expand" => self.tree_expand(),
            "tree.collapse" => self.tree_collapse(),
            "tree.up" => self.tree_move(-1),
            "tree.down" => self.tree_move(1),
            "tree.page_up" => {
                let h = self.tree.as_ref().map_or(1, |t| t.rows.max(2) as isize - 1);
                self.tree_move(-h);
            }
            "tree.page_down" => {
                let h = self.tree.as_ref().map_or(1, |t| t.rows.max(2) as isize - 1);
                self.tree_move(h);
            }
            "tree.home" => self.tree_move(isize::MIN / 2),
            "tree.end" => self.tree_move(isize::MAX / 2),
            _ => {}
        }
        self.redraw = true;
    }

    /// 選ぶ行を動かす (選べない行は飛ばす)。
    fn tree_move(&mut self, by: isize) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        let rows = t.rows();
        let selectable: Vec<usize> = (0..rows.len())
            .filter(|i| rows[*i].path.is_some())
            .collect();
        if selectable.is_empty() {
            return;
        }
        let cur = t.selected_index(&rows).unwrap_or(selectable[0]);
        let pos = selectable.iter().position(|i| *i >= cur).unwrap_or(0) as isize;
        let next = (pos.saturating_add(by)).clamp(0, selectable.len() as isize - 1) as usize;
        t.selected = rows[selectable[next]].path.clone();
        t.fix_scroll();
    }

    /// 選んでいる行のパスと、フォルダか。
    fn tree_selected(&self) -> Option<(PathBuf, bool)> {
        let t = self.tree.as_ref()?;
        let rows = t.rows();
        let r = &rows[t.selected_index(&rows)?];
        let p = r.path.clone()?;
        Some((p, matches!(r.kind, TreeRowKind::Folder { .. })))
    }

    fn tree_expand(&mut self) {
        let Some((p, true)) = self.tree_selected() else {
            return;
        };
        let t = self.tree.as_mut().expect("ある");
        if t.expanded.insert(p.clone()) || !t.dirs.contains_key(&p) {
            self.tree_list(p);
        }
    }

    fn tree_collapse(&mut self) {
        let Some((p, folder)) = self.tree_selected() else {
            return;
        };
        let t = self.tree.as_mut().expect("ある");
        if folder && t.expanded.remove(&p) {
            return;
        }
        // 閉じたフォルダかファイルの上では、親へ移る
        if let Some(parent) = p.parent()
            && parent != t.root
            && parent.starts_with(&t.root)
        {
            t.selected = Some(parent.to_path_buf());
            t.fix_scroll();
        }
    }

    fn tree_open(&mut self, env: &Env<'_>) {
        let Some((p, folder)) = self.tree_selected() else {
            return;
        };
        if folder {
            let t = self.tree.as_mut().expect("ある");
            if !t.expanded.remove(&p) {
                t.expanded.insert(p.clone());
                self.tree_list(p);
            }
            return;
        }
        self.tree_unfocus();
        self.request_open(p, None, false, env);
    }

    /// 前のタブのファイルまで展開して選ぶ (`tree.reveal_active`)。
    fn tree_reveal(&mut self) {
        let Some(path) = self.main().path.clone() else {
            return;
        };
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        if !path.starts_with(&t.root) || path == t.root {
            return;
        }
        let mut need = Vec::new();
        for a in path.ancestors().skip(1) {
            if !a.starts_with(&t.root) {
                break;
            }
            if t.expanded.insert(a.to_path_buf()) || !t.dirs.contains_key(a) {
                need.push(a.to_path_buf());
            }
        }
        t.selected = Some(path);
        t.shown = true;
        t.fix_scroll();
        for d in need {
            self.tree_list(d);
        }
    }

    /// 1つ上のフォルダを根にし、それまでの根の行を選ぶ (`tree.parent`、05 §2.7)。
    fn tree_parent(&mut self) {
        let Some(t) = self.tree.as_ref() else {
            return;
        };
        let old = t.root.clone();
        let (shown, focused) = (t.shown, t.focused);
        let Some(parent) = old.parent().map(Path::to_path_buf) else {
            self.info("notice-tree-top");
            return;
        };
        self.open_folder(parent);
        if let Some(t) = self.tree.as_mut() {
            t.shown = shown;
            t.focused = focused;
            t.selected = Some(old);
            t.fix_scroll();
        }
    }

    /// 新しいファイルかフォルダを作るフォルダ (選んでいる行のフォルダ、ファイルならその親)。
    fn tree_target_dir(&self) -> Option<PathBuf> {
        let root = self.tree.as_ref()?.root.clone();
        Some(match self.tree_selected() {
            Some((p, true)) => p,
            Some((p, false)) => p.parent().map_or(root, Path::to_path_buf),
            None => root,
        })
    }

    fn tree_ask_new(&mut self, folder: bool) {
        let Some(dir) = self.tree_target_dir() else {
            return;
        };
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::TreeNew { dir, folder },
            vec![Field::new("input-name", String::new())],
        ));
    }

    fn tree_ask_rename(&mut self) {
        let Some((p, _)) = self.tree_selected() else {
            return;
        };
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::TreeRename(p),
            vec![Field::new("input-name", name)],
        ));
    }

    /// 入力欄の名前を確かめる。区切りを含む名前などは断る。
    fn valid_name(&mut self, name: &str) -> bool {
        let ok = !name.is_empty()
            && name != "."
            && name != ".."
            && !name.contains(['/', '\\'])
            && !name.chars().any(char::is_control);
        if !ok && let Some(i) = self.input.as_mut() {
            i.error = Some(sanitize(name));
            self.redraw = true;
        }
        ok
    }

    /// 入力欄の確定 (新規)。
    pub(crate) fn tree_accept_new(&mut self, dir: PathBuf, folder: bool, name: &str) {
        let name = name.trim();
        if !self.valid_name(name) {
            return;
        }
        self.input = None;
        if let Some(t) = self.tree.as_mut() {
            t.expanded.insert(dir.clone());
        }
        let path = dir.join(name);
        let op = if folder {
            FileOp::CreateDir(path.clone())
        } else {
            FileOp::CreateFile(path.clone())
        };
        self.start_tree_op(op, TreeJob::Create { path, folder });
    }

    /// 入力欄の確定 (名前の変更)。
    pub(crate) fn tree_accept_rename(&mut self, from: PathBuf, name: &str) {
        let name = name.trim();
        if !self.valid_name(name) {
            return;
        }
        self.input = None;
        let Some(parent) = from.parent() else {
            return;
        };
        let to = parent.join(name);
        if to == from {
            return;
        }
        self.start_tree_op(
            FileOp::Rename {
                from: from.clone(),
                to: to.clone(),
            },
            TreeJob::Rename { from, to },
        );
    }

    fn start_tree_op(&mut self, op: FileOp, job: TreeJob) -> JobId {
        let doc = self.main_id();
        self.start_job(doc, JobKind::FileOp(op), JobPurpose::Tree(job))
    }

    /// シェルのモデルのツリー。
    pub(crate) fn tree_model(&self) -> Option<TreeModel> {
        let t = self.tree.as_ref().filter(|t| t.shown)?;
        let rows = t.rows();
        let sel = t.selected_index(&rows);
        let h = (t.rows as usize).max(1);
        let first = t.first.min(rows.len().saturating_sub(1));
        let view = rows
            .iter()
            .enumerate()
            .skip(first)
            .take(h)
            .map(|(i, r)| TreeRow {
                depth: r.depth,
                name: r.name.clone(),
                kind: r.kind.clone(),
                selected: Some(i) == sel,
            })
            .collect();
        Some(TreeModel {
            root: sanitize(
                &t.root
                    .file_name()
                    .map_or_else(|| t.root.to_string_lossy(), |n| n.to_string_lossy()),
            ),
            rows: view,
            first,
            total: rows.len(),
            focused: t.focused && self.input.is_none(),
            width: self.settings.tree_width,
        })
    }

    /// ツリーの行数が変わった (`TreeResize`)。
    pub(crate) fn tree_resize(&mut self, rows: u32) {
        if let Some(t) = self.tree.as_mut() {
            t.rows = rows.max(1);
            t.fix_scroll();
        }
        self.redraw = true;
    }
}

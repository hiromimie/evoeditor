//! ファイルツリー (05 §2.7、FR-403)。
//!
//! 根のフォルダ1つと、展開しているフォルダの中身を持つ。フォルダの中身はジョブで読み
//! (evo-workspace)、展開しているフォルダだけを監視する。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use evo_ui::{DriveKind, InputKind, Message, Notice, TreeModel, TreeRow, TreeRowKind, Value};

use crate::core::{Core, Env, JobPurpose};
use crate::jobs::{DirListing, DriveInfo, FileOp, FileOpError, JobId, JobKind, JobOutcome};
use crate::paths::{relative, same, within};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState, Field, InputPurpose, InputState};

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
    /// ごみ箱へ送った (真) か完全に消した (偽)
    Delete { path: PathBuf, trash: bool },
    /// コピーした
    Copy { to: PathBuf },
    /// 動かした
    Move { from: PathBuf, to: PathBuf },
    /// ドライブの一覧
    Volumes,
    /// ドライブのラベル
    Label(PathBuf),
}

/// ドライブの一覧の1件。
#[derive(Debug, Clone)]
struct Drive {
    root: PathBuf,
    kind: DriveKind,
    /// `None` はまだ読んでいない。`Some(None)` は中身がない
    label: Option<Option<String>>,
}

/// ドライブの一覧 (ツリーの区画に出す。05 §2.7)。
#[derive(Debug, Clone)]
struct Drives {
    /// `None` は読んでいる
    items: Option<Vec<Drive>>,
    /// 一覧を出す前の根 (そのドライブを選ぶ)
    from: PathBuf,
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
    /// 切り取りかコピーをしたもの (真なら切り取り)
    clip: Option<(PathBuf, bool)>,
    /// ドライブの一覧を出している
    drives: Option<Drives>,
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
            clip: None,
            drives: None,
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
        if let Some(d) = &self.drives {
            let Some(items) = &d.items else {
                return vec![Row {
                    depth: 0,
                    path: None,
                    name: String::new(),
                    kind: TreeRowKind::Loading,
                }];
            };
            return items
                .iter()
                .map(|v| Row {
                    depth: 0,
                    path: Some(v.root.clone()),
                    name: sanitize(&v.root.to_string_lossy()),
                    kind: TreeRowKind::Drive {
                        kind: v.kind,
                        label: v
                            .label
                            .as_ref()
                            .map(|l| sanitize(l.as_deref().unwrap_or(""))),
                        empty: matches!(v.label, Some(None)),
                    },
                })
                .collect();
        }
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
        if !self.shown || self.drives.is_some() {
            return Vec::new();
        }
        self.expanded
            .iter()
            .filter(|d| {
                within(d, &self.root)
                    && d.ancestors()
                        .take_while(|a| within(a, &self.root))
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
        self.tree
            .as_ref()
            .filter(|t| t.drives.is_none())
            .map(|t| t.root.as_path())
    }

    /// ドライブの一覧を出しているか。
    fn in_drives(&self) -> bool {
        self.tree.as_ref().is_some_and(|t| t.drives.is_some())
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
        self.tree_list(path.clone());
        self.git_discover(path);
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
        if t.drives.is_some() {
            self.tree_list_drives();
            return;
        }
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
            (TreeJob::Delete { path, trash }, JobOutcome::FileOpDone(r)) => match r {
                Ok(()) => self.deleted(&path, trash),
                Err(FileOpError::NoTrash) => {
                    // ごみ箱がない場所: 完全に消えることを示して確かめる
                    let name = sanitize(&path.to_string_lossy());
                    self.push_confirm(ConfirmState::new(
                        Message::new("confirm-tree-remove").arg("path", name),
                        vec![
                            ("choice-remove-permanently", ConfirmAction::TreeRemove(path)),
                            ("choice-cancel", ConfirmAction::Cancel),
                        ],
                    ));
                }
                Err(e) => self.tree_op_failed(&path, e),
            },
            (TreeJob::Copy { to }, JobOutcome::FileOpDone(r)) => match r {
                Ok(()) => {
                    if let Some(t) = self.tree.as_mut() {
                        t.selected = Some(to.clone());
                    }
                    if let Some(parent) = to.parent() {
                        self.tree_list(parent.to_path_buf());
                    }
                }
                Err(e) => self.tree_op_failed(&to, e),
            },
            (TreeJob::Move { from, to }, JobOutcome::FileOpDone(r)) => match r {
                Ok(()) => {
                    if let Some(t) = self.tree.as_mut()
                        && t.clip.as_ref().is_some_and(|(p, _)| within(p, &from))
                    {
                        t.clip = None;
                    }
                    self.renamed(&from, &to);
                }
                Err(e) => self.tree_op_failed(&to, e),
            },
            (TreeJob::Volumes, JobOutcome::Volumes(list)) => self.drives_listed(list),
            (TreeJob::Label(root), JobOutcome::VolumeLabel(label)) => {
                if let Some(d) = self.tree.as_mut().and_then(|t| t.drives.as_mut())
                    && let Some(items) = d.items.as_mut()
                    && let Some(v) = items.iter_mut().find(|v| v.root == root)
                {
                    v.label = Some(label);
                }
            }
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
            FileOpError::NoTrash => Message::new("notice-tree-no-trash").arg("path", name),
            FileOpError::IntoItself => Message::new("notice-tree-into-itself").arg("path", name),
            FileOpError::LinkedFolder(p) => Message::new("notice-tree-linked-folder")
                .arg("path", sanitize(&p.to_string_lossy())),
            FileOpError::Mismatch(p) => {
                Message::new("notice-tree-mismatch").arg("path", sanitize(&p.to_string_lossy()))
            }
        };
        self.notify(Notice::error(m));
    }

    /// 名前を変えた。開いている文書のパスと、ツリーの状態を合わせる。
    fn renamed(&mut self, from: &Path, to: &Path) {
        let moved = |p: &Path| -> Option<PathBuf> {
            let rest = relative(p, from)?;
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
            t.dirs.retain(|p, _| !within(p, from));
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
                    .filter(|p| within(p, to))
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
    pub(crate) fn tree_command(&mut self, id: &str, args: &Value, env: &Env<'_>) {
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
            "tree.set_root" => self.tree_set_root(),
            "tree.new_file" => self.tree_ask_new(false),
            "tree.new_folder" => self.tree_ask_new(true),
            "tree.rename" => self.tree_ask_rename(),
            "tree.delete" => self.tree_ask_delete(),
            "tree.cut" => self.tree_clip(true),
            "tree.copy" => self.tree_clip(false),
            "tree.paste" => self.tree_paste(),
            "tree.move" => match args.get("path").and_then(Value::as_str) {
                Some(p) => {
                    if let Some(from) = self.tree_item() {
                        self.tree_accept_move(from, p);
                    }
                }
                None => self.tree_ask_move(),
            },
            "tree.drives" => self.tree_show_drives(),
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
        if self.in_drives() {
            self.drive_open();
            return;
        }
        let Some((p, true)) = self.tree_selected() else {
            return;
        };
        let t = self.tree.as_mut().expect("ある");
        if t.expanded.insert(p.clone()) || !t.dirs.contains_key(&p) {
            self.tree_list(p);
        }
    }

    fn tree_collapse(&mut self) {
        if self.in_drives() {
            return;
        }
        let Some((p, folder)) = self.tree_selected() else {
            return;
        };
        let t = self.tree.as_mut().expect("ある");
        if folder && t.expanded.remove(&p) {
            return;
        }
        // 閉じたフォルダかファイルの上では、親へ移る
        if let Some(parent) = p.parent()
            && !same(parent, &t.root)
            && within(parent, &t.root)
        {
            t.selected = Some(parent.to_path_buf());
            t.fix_scroll();
        }
    }

    fn tree_open(&mut self, env: &Env<'_>) {
        if self.in_drives() {
            self.drive_open();
            return;
        }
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
        if t.drives.is_some() {
            return;
        }
        if !within(&path, &t.root) || same(&path, &t.root) {
            return;
        }
        let mut need = Vec::new();
        for a in path.ancestors().skip(1) {
            if !within(a, &t.root) {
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
        if t.drives.is_some() {
            return;
        }
        let old = t.root.clone();
        let (shown, focused) = (t.shown, t.focused);
        let Some(parent) = old.parent().map(Path::to_path_buf) else {
            // ドライブの一番上では、ドライブの一覧を出す
            self.tree_show_drives();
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

    /// 選んでいる行のフォルダ (ファイルならその親) を根にする (`tree.set_root`、05 §2.7)。
    fn tree_set_root(&mut self) {
        let Some(t) = self.tree.as_ref() else {
            return;
        };
        if t.drives.is_some() {
            return;
        }
        let (shown, focused, old) = (t.shown, t.focused, t.root.clone());
        let Some(dir) = self.tree_target_dir() else {
            return;
        };
        if dir == old {
            return;
        }
        self.open_folder(dir);
        if let Some(t) = self.tree.as_mut() {
            t.shown = shown;
            t.focused = focused;
        }
    }

    /// 新しいファイルかフォルダを作るフォルダ (選んでいる行のフォルダ、ファイルならその親)。
    pub(crate) fn tree_target_dir(&self) -> Option<PathBuf> {
        let root = self.tree_root()?.to_path_buf();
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
        let Some(p) = self.tree_item() else {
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

    /// 選んでいる項目 (ドライブの一覧の中では `None`)。
    fn tree_item(&self) -> Option<PathBuf> {
        if self.in_drives() {
            return None;
        }
        self.tree_selected().map(|(p, _)| p)
    }

    /// `tree.delete`。確かめてからごみ箱へ送る。
    fn tree_ask_delete(&mut self) {
        let Some(p) = self.tree_item() else {
            return;
        };
        let name = sanitize(&p.to_string_lossy());
        self.push_confirm(ConfirmState::new(
            Message::new("confirm-tree-trash").arg("path", name),
            vec![
                ("choice-trash", ConfirmAction::TreeTrash(p)),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        ));
    }

    /// ごみ箱へ送る (`trash`) か完全に消すジョブを出す。
    pub(crate) fn tree_delete(&mut self, path: PathBuf, trash: bool) {
        let op = if trash {
            FileOp::Trash(path.clone())
        } else {
            FileOp::Remove(path.clone())
        };
        self.start_tree_op(op, TreeJob::Delete { path, trash });
    }

    /// 消した。開いている文書は「ファイルが消えた」状態にする (外部の変更の確かめで)。
    fn deleted(&mut self, path: &Path, trash: bool) {
        let ids: Vec<_> = self
            .docs
            .iter()
            .filter(|(_, d)| d.path.as_deref().is_some_and(|p| within(p, path)))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.check_external_doc(id);
        }
        if let Some(t) = self.tree.as_mut() {
            t.expanded.retain(|p| !within(p, path));
            t.dirs.retain(|p, _| !within(p, path));
            if t.clip.as_ref().is_some_and(|(p, _)| within(p, path)) {
                t.clip = None;
            }
            if t.selected.as_deref() == Some(path) {
                t.selected = path.parent().map(Path::to_path_buf);
            }
        }
        if let Some(parent) = path.parent() {
            self.tree_list(parent.to_path_buf());
        }
        let name = sanitize(&path.to_string_lossy());
        let id = if trash {
            "notice-tree-trashed"
        } else {
            "notice-tree-removed"
        };
        self.notify(Notice::info(Message::new(id).arg("path", name)));
    }

    /// `tree.cut` と `tree.copy`。
    fn tree_clip(&mut self, cut: bool) {
        let Some(p) = self.tree_item() else {
            return;
        };
        let name = sanitize(&p.to_string_lossy());
        if let Some(t) = self.tree.as_mut() {
            t.clip = Some((p, cut));
        }
        let id = if cut {
            "notice-tree-cut"
        } else {
            "notice-tree-copied"
        };
        self.notify(Notice::info(Message::new(id).arg("path", name)));
    }

    /// `tree.paste`。選んでいる行のフォルダ (ファイルならその親) へ。
    fn tree_paste(&mut self) {
        if self.in_drives() {
            return;
        }
        let Some((from, cut)) = self.tree.as_ref().and_then(|t| t.clip.clone()) else {
            self.info("notice-tree-clip-empty");
            return;
        };
        let (Some(dir), Some(name)) = (self.tree_target_dir(), from.file_name()) else {
            return;
        };
        let to = dir.join(name);
        if let Some(t) = self.tree.as_mut() {
            t.expanded.insert(dir.clone());
        }
        if cut {
            if to == from {
                return;
            }
            self.start_tree_op(
                FileOp::Move {
                    from: from.clone(),
                    to: to.clone(),
                },
                TreeJob::Move { from, to },
            );
        } else {
            self.start_tree_op(
                FileOp::Copy {
                    from,
                    to: to.clone(),
                },
                TreeJob::Copy { to },
            );
        }
    }

    /// `tree.move`。動かす先のパス (名前まで) を尋ねる。
    fn tree_ask_move(&mut self) {
        let Some(p) = self.tree_item() else {
            return;
        };
        let start = p.to_string_lossy().into_owned();
        self.open_input(InputState::new(
            InputKind::MovePath,
            InputPurpose::TreeMove(p),
            vec![Field::new("input-path", start)],
        ));
    }

    /// 入力欄の確定 (動かす)。相対のパスは元のフォルダから見る。
    pub(crate) fn tree_accept_move(&mut self, from: PathBuf, text: &str) {
        let text = text.trim();
        if text.is_empty() || text.chars().any(char::is_control) {
            if let Some(i) = self.input.as_mut() {
                i.error = Some(sanitize(text));
                self.redraw = true;
            }
            return;
        }
        self.input = None;
        let p = PathBuf::from(text);
        let to = if p.is_absolute() {
            p
        } else {
            from.parent().map_or(p.clone(), |d| d.join(&p))
        };
        if to == from {
            return;
        }
        self.start_tree_op(
            FileOp::Move {
                from: from.clone(),
                to: to.clone(),
            },
            TreeJob::Move { from, to },
        );
    }

    /// `tree.drives`。ツリーの区画にドライブの一覧を出す。
    fn tree_show_drives(&mut self) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        let from = match &t.drives {
            Some(d) => d.from.clone(),
            None => t.root.clone(),
        };
        t.drives = Some(Drives { items: None, from });
        t.first = 0;
        self.tree_list_drives();
    }

    fn tree_list_drives(&mut self) {
        if let Some(d) = self.tree.as_mut().and_then(|t| t.drives.as_mut()) {
            d.items = None;
        }
        let doc = self.main_id();
        self.start_job(doc, JobKind::Volumes, JobPurpose::Tree(TreeJob::Volumes));
    }

    /// ドライブの一覧が来た。種類を先に出し、ラベルはドライブごとのジョブで読む。
    fn drives_listed(&mut self, list: Vec<DriveInfo>) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        let Some(d) = t.drives.as_mut() else {
            return;
        };
        // 一覧を出す前の根を含むドライブを選ぶ
        let pick = list
            .iter()
            .filter(|v| within(&d.from, &v.root))
            .max_by_key(|v| v.root.as_os_str().len())
            .map(|v| v.root.clone());
        d.items = Some(
            list.iter()
                .map(|v| Drive {
                    root: v.root.clone(),
                    kind: v.kind,
                    label: None,
                })
                .collect(),
        );
        t.selected = pick;
        t.fix_scroll();
        let doc = self.main_id();
        for v in list {
            self.start_job(
                doc,
                JobKind::VolumeLabel(v.root.clone()),
                JobPurpose::Tree(TreeJob::Label(v.root)),
            );
        }
    }

    /// ドライブの一覧で選んだドライブを根にする。
    fn drive_open(&mut self) {
        let Some((p, _)) = self.tree_selected() else {
            return;
        };
        let Some(t) = self.tree.as_ref() else {
            return;
        };
        let (shown, focused) = (t.shown, t.focused);
        self.open_folder(p);
        if let Some(t) = self.tree.as_mut() {
            t.shown = shown;
            t.focused = focused;
        }
    }

    /// シェルのモデルのツリー。
    pub(crate) fn tree_model(&self) -> Option<TreeModel> {
        let t = self.tree.as_ref().filter(|t| t.shown)?;
        let rows = t.rows();
        let sel = t.selected_index(&rows);
        let h = (t.rows as usize).max(1);
        let first = t.first.min(rows.len().saturating_sub(1));
        let marks = self.git_tree_marks();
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
                git: match (&marks, &r.path, &r.kind) {
                    (Some(m), Some(p), TreeRowKind::Folder { .. }) => m.get(p, true),
                    (Some(m), Some(p), TreeRowKind::File { .. }) => m.get(p, false),
                    _ => None,
                },
            })
            .collect();
        let drives = t.drives.is_some();
        Some(TreeModel {
            root: if drives {
                String::new()
            } else {
                sanitize(
                    &t.root
                        .file_name()
                        .map_or_else(|| t.root.to_string_lossy(), |n| n.to_string_lossy()),
                )
            },
            drives,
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

//! ツリーからのファイルの操作の列 (05 §2.7.1、ADR-0090)。
//!
//! 操作は頼まれた順に1つずつ行う。まとめての操作は1つのジョブにし、項目ごとの結果を
//! まとめて受け取って、フォルダの読み直しと知らせを最後に1回だけ行う。

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};

use evo_ui::{Message, Notice, StatusItem};

use super::{TreeConfirm, TreeJob, TreeUndo};
use crate::commands::Context;
use crate::core::{Core, Env, JobPurpose};
use crate::jobs::{
    DocId, FileOp, FileOpError, FileOpsProgress, JobId, JobKind, JobOutcome, ServiceEffect,
};
use crate::paths::{key, relative, within};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState};

/// 操作の種類 (状態表示と知らせの文を選ぶ)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OpKind {
    Create,
    Rename,
    Copy,
    Move,
    Trash,
    Remove,
    Undo,
}

impl OpKind {
    /// 状態表示の文言。
    fn status(self) -> &'static str {
        match self {
            Self::Create | Self::Rename => "status-tree-renaming",
            Self::Copy => "status-tree-copying",
            Self::Move => "status-tree-moving",
            Self::Trash => "status-tree-trashing",
            Self::Remove => "status-tree-removing",
            Self::Undo => "status-tree-undoing",
        }
    }

    /// まとめての操作が全部終わったときの知らせ。
    fn all_done(self) -> &'static str {
        match self {
            Self::Create | Self::Rename => "notice-tree-many-renamed",
            Self::Copy => "notice-tree-many-copied",
            Self::Move => "notice-tree-many-moved",
            Self::Trash => "notice-tree-many-trashed",
            Self::Remove => "notice-tree-many-removed",
            Self::Undo => "notice-tree-many-undone",
        }
    }
}

/// 1つの項目が終わったときに、ツリーと文書に当てること。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Item {
    /// 新しく作った
    Created { path: PathBuf, folder: bool },
    /// コピーした
    Copied(PathBuf),
    /// 名前か場所が変わった
    Moved { from: PathBuf, to: PathBuf },
    /// まとめて名前を変えた
    Renamed(Vec<(PathBuf, PathBuf)>),
    /// 消した (真ならごみ箱へ)
    Deleted { path: PathBuf, trash: bool },
}

impl Item {
    /// 失敗を知らせるときに出すパス。
    fn path(&self) -> &Path {
        match self {
            Self::Created { path, .. } | Self::Copied(path) | Self::Deleted { path, .. } => path,
            Self::Moved { to, .. } => to,
            Self::Renamed(l) => l.first().map_or(Path::new(""), |(_, to)| to),
        }
    }

    /// 項目の数 (まとめて名前の変更は、1つの操作に何件も入る)。
    fn count(&self) -> usize {
        match self {
            Self::Renamed(l) => l.len(),
            _ => 1,
        }
    }
}

/// 列に入れる1つのまとまり。
#[derive(Debug, Clone)]
pub(super) struct Batch {
    kind: OpKind,
    ops: Vec<FileOp>,
    items: Vec<Item>,
    /// 頼んだ名前の一覧の文書 (終わったら閉じる)
    doc: Option<DocId>,
}

impl Batch {
    pub(super) fn new(kind: OpKind, list: Vec<(FileOp, Item)>) -> Self {
        let (ops, items) = list.into_iter().unzip();
        Self {
            kind,
            ops,
            items,
            doc: None,
        }
    }

    pub(super) fn for_doc(mut self, doc: DocId) -> Self {
        self.doc = Some(doc);
        self
    }

    pub(super) fn one(kind: OpKind, op: FileOp, item: Item) -> Self {
        Self::new(kind, vec![(op, item)])
    }
}

/// 動いている操作。
#[derive(Debug, Clone)]
struct Running {
    id: JobId,
    kind: OpKind,
    items: Vec<Item>,
    doc: Option<DocId>,
    /// 途中経過 (届くのは、しばらく続いてから)
    progress: Option<FileOpsProgress>,
    stopping: bool,
}

/// 操作の列。
#[derive(Debug, Clone, Default)]
pub(crate) struct OpQueue {
    running: Option<Running>,
    waiting: VecDeque<Batch>,
    /// 全部終わったら終了する
    quit_after: bool,
}

impl OpQueue {
    /// 動いている操作があるか。
    pub(crate) fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// この名前の一覧の操作が、動いているか並んでいるか。
    pub(super) fn renaming(&self, doc: DocId) -> bool {
        let docs = self.running.iter().map(|r| r.doc);
        docs.chain(self.waiting.iter().map(|b| b.doc))
            .any(|d| d == Some(doc))
    }
}

/// 終わった項目を当てる間にためておくこと。
#[derive(Default)]
struct Applied {
    /// 読み直すフォルダ
    reload: BTreeSet<PathBuf>,
    /// 項目が1つだけの操作 (いつも選ぶ行を移す)
    single: bool,
}

impl Core {
    /// 操作を列に入れる。何も動いていなければ、すぐに始める。
    pub(super) fn queue_ops(&mut self, batch: Batch) {
        if batch.ops.is_empty() {
            return;
        }
        self.filer.ops.waiting.push_back(batch);
        if !self.filer.ops.busy() {
            self.next_ops();
        }
        self.redraw = true;
    }

    fn next_ops(&mut self) {
        let Some(b) = self.filer.ops.waiting.pop_front() else {
            return;
        };
        let doc = self.main_id();
        let id = self.start_job(doc, JobKind::FileOps(b.ops), JobPurpose::Tree(TreeJob::Ops));
        self.filer.ops.running = Some(Running {
            id,
            kind: b.kind,
            items: b.items,
            doc: b.doc,
            progress: None,
            stopping: false,
        });
    }

    /// 途中経過が届いた。
    pub(crate) fn ops_progress(&mut self, id: JobId, p: FileOpsProgress) {
        if let Some(r) = self.filer.ops.running.as_mut().filter(|r| r.id == id) {
            r.progress = Some(p);
            self.redraw = true;
        }
    }

    /// `tree.stop` (Ctrl+K Q): 今の操作を次の切れ目で止め、後ろに並んだ操作を捨てる。
    pub(crate) fn tree_stop(&mut self) {
        let q = &mut self.filer.ops;
        let Some(r) = q.running.as_mut() else {
            self.info("notice-tree-nothing-to-stop");
            return;
        };
        q.waiting.clear();
        r.stopping = true;
        let id = r.id;
        // ジョブは登録したままにして、終わった項目の結果を受け取る
        self.emit(ServiceEffect::CancelJob(id));
        self.redraw = true;
    }

    /// 終了の前に、操作の途中なら尋ねる (04 §8.6)。尋ねたら真。
    pub(crate) fn ask_quit_during_ops(&mut self) -> bool {
        let Some(r) = &self.filer.ops.running else {
            return false;
        };
        if r.stopping && self.filer.ops.quit_after {
            return true; // 止まるのを待っている
        }
        let message = match self.filer.ops.waiting.len() {
            0 => Message::new("confirm-tree-quit"),
            left => Message::new("confirm-tree-quit-waiting").arg("waiting", left as u64),
        };
        let choice = |c| ConfirmAction::Tree(Box::new(c));
        self.push_confirm(ConfirmState::new(
            message,
            vec![
                ("choice-tree-quit-wait", choice(TreeConfirm::QuitWait)),
                ("choice-tree-quit-stop", choice(TreeConfirm::QuitStop)),
                ("choice-tree-quit-back", choice(TreeConfirm::QuitBack)),
            ],
        ));
        true
    }

    /// 終了の前の確認の答え。
    pub(super) fn quit_answered(&mut self, wait: bool, stop: bool, env: &Env<'_>) {
        self.filer.ops.quit_after = wait || stop;
        if !self.filer.ops.quit_after {
            return;
        }
        if !self.filer.ops.busy() {
            // 答える前に終わっていた
            self.filer.ops.quit_after = false;
            self.quit(env);
        } else if stop {
            self.tree_stop();
        }
    }

    /// 操作が終わった。項目ごとの結果を当て、知らせと読み直しを1回だけ行う。
    pub(super) fn ops_done(&mut self, outcome: JobOutcome, env: &Env<'_>) {
        let Some(run) = self.filer.ops.running.take() else {
            return;
        };
        let results = match outcome {
            JobOutcome::FileOpsDone(r) => r,
            _ => Vec::new(),
        };
        let total: usize = run.items.iter().map(Item::count).sum();
        let mut ap = Applied {
            single: run.items.len() == 1,
            ..Default::default()
        };
        let mut done = 0;
        let mut stopped = false;
        let mut no_trash = Vec::new();
        let mut failed: Vec<(PathBuf, FileOpError)> = Vec::new();
        let mut moved = Vec::new();
        let mut last = None;
        let results = results
            .into_iter()
            .chain(std::iter::repeat(Err(FileOpError::Cancelled)));
        for (item, r) in run.items.into_iter().zip(results) {
            match r {
                Ok(()) => {
                    done += item.count();
                    self.apply_item(&item, &mut ap);
                    if let Item::Moved { from, to } = &item {
                        moved.push((from.clone(), to.clone()));
                    }
                    if run.kind != OpKind::Undo {
                        match &item {
                            Item::Renamed(l) => self.filer_record(TreeUndo::Rename(l.clone())),
                            Item::Created { path, folder } => {
                                self.filer_record(TreeUndo::Create {
                                    path: path.clone(),
                                    folder: *folder,
                                });
                            }
                            _ => {}
                        }
                    }
                    last = Some(item);
                }
                Err(FileOpError::Cancelled) => stopped = true,
                Err(FileOpError::At(at, e)) => {
                    if let Some(doc) = run.doc {
                        self.rename_list_failed(doc, &item, &at, env);
                    }
                    failed.push((item.path().to_path_buf(), FileOpError::At(at, e)));
                }
                Err(FileOpError::NoTrash) if run.kind == OpKind::Trash => {
                    no_trash.push(item.path().to_path_buf());
                }
                Err(FileOpError::Stuck { left, reason }) => {
                    // 戻せなかったものの場所は、読み直して見せる
                    for p in left.iter().flat_map(|(a, b)| [a, b]) {
                        ap.reload.extend(p.parent().map(Path::to_path_buf));
                    }
                    failed.push((
                        item.path().to_path_buf(),
                        FileOpError::Stuck { left, reason },
                    ));
                }
                Err(e) => failed.push((item.path().to_path_buf(), e)),
            }
        }
        if !moved.is_empty() {
            self.renamed(&moved, &mut ap);
            if run.kind != OpKind::Undo {
                self.filer_record(TreeUndo::Move(moved));
            }
        }
        self.reload_dirs(ap.reload);
        if let Some(doc) = run.doc.filter(|_| done == total) {
            self.rename_list_done(doc);
        }
        // 知らせ
        if stopped {
            self.notify(Notice::info(
                Message::new("notice-tree-stopped")
                    .arg("done", done as u64)
                    .arg("total", total as u64),
            ));
        } else if total > 1 && failed.is_empty() && done > 0 {
            self.notify(Notice::info(
                Message::new(run.kind.all_done()).arg("count", done as u64),
            ));
        } else if total == 1 && failed.is_empty() {
            match (run.kind, &last) {
                (OpKind::Undo, Some(_)) => self.info("notice-tree-undone"),
                (_, Some(Item::Deleted { path, trash })) => {
                    let id = if *trash {
                        "notice-tree-trashed"
                    } else {
                        "notice-tree-removed"
                    };
                    let name = sanitize(&path.to_string_lossy());
                    self.notify(Notice::info(Message::new(id).arg("path", name)));
                }
                _ => {}
            }
        }
        let trouble = !failed.is_empty() || !no_trash.is_empty();
        if let Some((path, e)) = failed.first() {
            let m = if run.kind == OpKind::Undo {
                undo_error(path, e)
            } else {
                op_error(path, e)
            };
            let m = if total > 1 && !matches!(e, FileOpError::At(..) | FileOpError::Stuck { .. }) {
                Message::new("notice-tree-many-failed")
                    .arg("done", done as u64)
                    .arg("total", total as u64)
                    .arg("failed", failed.len() as u64)
                    .arg("reason", m)
            } else {
                m
            };
            self.notify(Notice::error(m));
        }
        self.ask_remove(no_trash);
        // 次へ
        if !self.filer.ops.waiting.is_empty() {
            self.next_ops();
            // 失敗があれば、待っている終了はやめる (知らせを見てもらう)
            if trouble {
                self.filer.ops.quit_after = false;
            }
        } else if std::mem::take(&mut self.filer.ops.quit_after) && !trouble {
            self.quit(env);
            return;
        }
        // 作ったファイルを開く
        if let Some(Item::Created {
            path,
            folder: false,
        }) = last
            && run.kind != OpKind::Undo
        {
            self.request_open(path, None, false, env);
        }
    }

    /// ごみ箱へ送れなかったものを、完全に消すかを尋ねる。
    fn ask_remove(&mut self, list: Vec<PathBuf>) {
        let m = match &list[..] {
            [] => return,
            [p] => Message::new("confirm-tree-remove").arg("path", sanitize(&p.to_string_lossy())),
            _ => Message::new("confirm-tree-remove-many")
                .arg("count", list.len() as u64)
                .arg("names", super::name_list(&list)),
        };
        self.push_confirm(ConfirmState::new(
            m,
            vec![
                (
                    "choice-remove-permanently",
                    ConfirmAction::Tree(Box::new(TreeConfirm::Delete(list, false))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        ));
    }

    /// 終わった項目を、開いている文書とツリーに当てる。
    fn apply_item(&mut self, item: &Item, ap: &mut Applied) {
        match item {
            Item::Created { path, .. } => {
                if let Some(t) = self.tree.as_mut() {
                    t.selected = Some(path.clone());
                }
                // 途中のフォルダも作ったときのために、根までの上のフォルダを読み直す
                ap.reload
                    .extend(path.ancestors().skip(1).map(Path::to_path_buf));
            }
            Item::Copied(to) => {
                if let Some(t) = self.tree.as_mut() {
                    t.selected = Some(to.clone());
                }
                ap.reload.extend(to.parent().map(Path::to_path_buf));
            }
            // 開いている文書などには、呼んだ側が最後にまとめて当てる
            Item::Moved { from, .. } => {
                if let Some(t) = self.tree.as_mut() {
                    t.drop_clip(from);
                }
            }
            Item::Renamed(list) => self.renamed(list, ap),
            Item::Deleted { path, .. } => self.deleted(path, ap),
        }
    }

    /// 名前を変えた。開いている文書のパスと、ツリーの状態を合わせる。入れ替えもあるので、
    /// 1つのパスには1回だけ当てる。
    fn renamed(&mut self, list: &[(PathBuf, PathBuf)], ap: &mut Applied) {
        let map: HashMap<PathBuf, &PathBuf> = list.iter().map(|(f, t)| (key(f), t)).collect();
        let moved = |p: &Path| -> Option<PathBuf> {
            let (from, to) = p
                .ancestors()
                .find_map(|a| map.get(&key(a)).map(|to| (a, *to)))?;
            let rest = relative(p, from)?;
            Some(if rest.as_os_str().is_empty() {
                to.clone()
            } else {
                to.join(rest)
            })
        };
        let ids: Vec<_> = self.docs.keys().copied().collect();
        for id in ids {
            let d = self.docs.get_mut(&id).expect("ある");
            if let Some(np) = d.path.as_deref().and_then(moved) {
                d.path = Some(np.clone());
                self.detect_language(id);
                self.on_doc_moved(id, np);
            }
        }
        if let Some(t) = self.tree.as_mut() {
            t.rename_paths(&moved, &mut ap.reload);
            if ap.single
                && let [(_, to)] = list
            {
                t.selected = Some(to.clone());
            } else if let Some(np) = t.selected.as_deref().and_then(moved) {
                t.selected = Some(np);
            }
        }
        for (from, to) in list {
            ap.reload.extend(
                [from.parent(), to.parent()]
                    .into_iter()
                    .flatten()
                    .map(Path::to_path_buf),
            );
        }
        self.redraw = true;
    }

    /// 消した。開いている文書は「ファイルが消えた」状態にする (外部の変更の確かめで)。
    fn deleted(&mut self, path: &Path, ap: &mut Applied) {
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
            t.forget(path);
        }
        ap.reload.extend(path.parent().map(Path::to_path_buf));
    }

    /// 根の下のフォルダを読み直す。
    fn reload_dirs(&mut self, dirs: BTreeSet<PathBuf>) {
        let Some(root) = self.tree.as_ref().map(|t| t.folders.root.clone()) else {
            return;
        };
        for d in dirs {
            if within(&d, &root) {
                self.tree_list(d);
            }
        }
    }

    /// 状態表示の項目 (05 §2.7.1)。短い操作では途中経過が届かないので出ない。
    pub(crate) fn ops_status_items(&self) -> Vec<StatusItem> {
        let mut v: Vec<StatusItem> = self.rename_list_hint().into_iter().collect();
        v.extend(self.running_ops_items());
        v
    }

    fn running_ops_items(&self) -> Vec<StatusItem> {
        let q = &self.filer.ops;
        let Some(r) = &q.running else {
            return Vec::new();
        };
        if r.stopping {
            return vec![StatusItem::Job(Message::new("status-tree-stopping"))];
        }
        let Some(p) = &r.progress else {
            return Vec::new();
        };
        let key = self
            .keymap
            .keys_for(Context::Editor, "tree.stop")
            .first()
            .map_or_else(|| "-".to_owned(), ToString::to_string);
        // 項目が1つなら「0/1」のままになるので、中で終わったファイルの数を出す
        let count = if r.items.len() > 1 {
            format!("{}/{} ", p.done, r.items.len())
        } else if p.files > 0 {
            format!("{} ", p.files)
        } else {
            String::new()
        };
        let percent = p.percent.map(|n| format!(" {n}%")).unwrap_or_default();
        let name = sanitize(&p.name);
        let mut v = vec![StatusItem::Job(
            Message::new(r.kind.status())
                .arg("what", format!("{count}{name}{percent}"))
                .arg("key", key),
        )];
        if !q.waiting.is_empty() {
            v.push(StatusItem::Job(
                Message::new("status-tree-waiting").arg("count", q.waiting.len() as u64),
            ));
        }
        v
    }
}

/// 失敗を知らせる文。
fn op_error(path: &Path, e: &FileOpError) -> Message {
    let show = |p: &Path| sanitize(&p.to_string_lossy());
    let with = |id: &str, p: &Path| Message::new(id).arg("path", show(p));
    match e {
        FileOpError::Exists => with("notice-tree-exists", path),
        FileOpError::Other(s) => with("notice-tree-failed", path).arg("reason", sanitize(s)),
        FileOpError::NoTrash => with("notice-tree-no-trash", path),
        FileOpError::IntoItself => with("notice-tree-into-itself", path),
        FileOpError::LinkedFolder(p) => with("notice-tree-linked-folder", p),
        FileOpError::Mismatch(p) => with("notice-tree-mismatch", p),
        FileOpError::NotEmpty => with("notice-tree-undo-not-empty", path),
        FileOpError::Cancelled => with("notice-tree-failed", path).arg("reason", ""),
        FileOpError::At(p, inner) => {
            Message::new("notice-tree-rename-failed").arg("reason", op_error(p, inner))
        }
        FileOpError::Stuck { left, reason } => Message::new("notice-tree-rename-stuck")
            .arg("count", left.len() as u64)
            .arg(
                "names",
                left.iter()
                    .take(3)
                    .map(|(now, was)| format!("{} ← {}", show(now), show(was)))
                    .collect::<Vec<_>>()
                    .join("、"),
            )
            .arg("reason", sanitize(reason)),
    }
}

/// 戻せなかったときの文。
fn undo_error(path: &Path, e: &FileOpError) -> Message {
    if *e == FileOpError::Exists {
        Message::new("notice-tree-undo-exists").arg("path", sanitize(&path.to_string_lossy()))
    } else {
        op_error(path, e)
    }
}

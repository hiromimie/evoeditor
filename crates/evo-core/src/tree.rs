//! ファイルツリー (05 §2.7、FR-403)。
//!
//! 根のフォルダ1つと、展開しているフォルダの中身を持つ。フォルダの中身はジョブで読み
//! (evo-workspace)、展開しているフォルダだけを監視する。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use evo_ui::{
    ClipboardRequest, Effect, InputKind, Message, Notice, TreeModel, TreeRow, TreeRowKind, Value,
};

use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::jobs::{DirListing, DriveInfo, FileOp, JobId, JobKind, JobOutcome};
use crate::paths::{key, relative, same, within};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState, Field, InputPurpose, InputState};

mod compare;
mod ops;
mod places;
mod rename;
mod rows;

use ops::{Batch, Item, OpKind};
use rows::{DirState, Drive, Drives, Folders, Row};

/// 監視の通知が来てから、フォルダを読み直すまで (04 §5.6)。
const CHANGED_DELAY_MS: u64 = 100;
/// 通知が続くときの、読み直しの間。
const CHANGED_GAP_MS: u64 = 500;

pub(crate) use compare::FolderCompareList;
pub(crate) use rename::RenameList;

/// ツリーの操作 (ジョブの目的)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TreeJob {
    /// フォルダを読む
    List(PathBuf),
    /// ファイルの操作 (列の先頭。ADR-0090)
    Ops,
    /// ドライブの一覧
    Volumes,
    /// ドライブのラベル
    Label(PathBuf),
    /// ファイルの情報 (v0.6.5)
    Info(PathBuf),
    /// `bookmarks.toml` を書いた (v0.6.5)
    Places,
    /// フォルダ同士を比べた (一覧のタブの文書。v0.6.5)
    FolderCompare(crate::jobs::DocId),
}

/// 戻せる操作 (v0.6.5。05 §2.7.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TreeUndo {
    /// 移動 (元と先。戻すときは先から元へ)
    Move(Vec<(PathBuf, PathBuf)>),
    /// 名前の変更 (前の名前と新しい名前)
    Rename(Vec<(PathBuf, PathBuf)>),
    /// 新しく作った (戻すときはごみ箱へ。中身があれば戻さない)
    Create { path: PathBuf, folder: bool },
}

/// ツリーの確認の枠の答え (v0.6.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TreeConfirm {
    /// ごみ箱へ (真) か、完全に消す (偽)
    Delete(Vec<PathBuf>, bool),
    /// 同じ名前があるときの貼り付け
    Paste {
        ops: Vec<(PathBuf, PathBuf)>,
        cut: bool,
        conflict: Conflict,
    },
    /// フォルダを数えるのをやめる (v0.6.5)
    StopInfo,
    /// 終了: 操作が終わるまで待つ (ADR-0090)
    QuitWait,
    /// 終了: 操作をやめる
    QuitStop,
    /// 終了しない
    QuitBack,
}

/// 同じ名前があるときの選び方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Conflict {
    /// 名前を変えて残す ((2) を付ける)
    KeepBoth,
    /// 上書き (前の版はごみ箱へ)
    Overwrite,
    /// 飛ばす
    Skip,
}

/// 起動の間だけ持つファイラーの状態 (根を変えても残す)。
#[derive(Debug, Clone, Default)]
pub(crate) struct Filer {
    /// ファイルの操作の列 (ADR-0090)
    pub(crate) ops: ops::OpQueue,
    /// 戻せる操作 (新しいものが後ろ。10 件まで)
    undo: Vec<TreeUndo>,
    /// 前に `tree.peek` で開いたタブ
    peek: Option<evo_ui::ViewId>,
    /// 前に押した行と時刻 (ダブルクリックの判定)
    click: Option<(PathBuf, Instant)>,
    /// 並べ方 (v0.6.5。`None` は設定 `tree.sort` のまま)
    pub(crate) sort: Option<places::TreeSort>,
    /// 根の戻る・進む (新しいものが後ろ。50 件まで)
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    /// 登録したフォルダと、最近根にしたフォルダ
    places: crate::jobs::Places,
    /// 画面のある環境か (OS のファイラーやアプリを出せる)
    pub(crate) desktop: bool,
    /// 情報を読んでいるジョブ
    info: Option<JobId>,
    /// 読み終えたら比べる (右のファイル、左のファイル。v0.6.5)
    compare_after: Option<(PathBuf, PathBuf)>,
}

/// ファイルツリーの状態。
#[derive(Debug, Clone)]
pub(crate) struct TreeState {
    /// 根とフォルダの中身
    folders: Folders,
    /// 出しているか
    pub shown: bool,
    /// フォーカスがあるか
    pub focused: bool,
    /// 読み終えたらもう一度読むフォルダ (読んでいる間に監視の通知が来た)
    again: BTreeSet<PathBuf>,
    /// 選んでいる行のパス
    selected: Option<PathBuf>,
    /// 最初に見せる行
    first: usize,
    /// 見せられる行数 (フロントエンドが送る)
    pub rows: u32,
    /// 切り取りかコピーをしたもの (真なら切り取り。v0.6.5 から複数)
    clip: Option<(Vec<PathBuf>, bool)>,
    /// `clip` と一緒にクリップボードへ書いた文字 (`tree_pasted` で比べる)
    clip_text: String,
    /// 印を付けた行 (v0.6.5。05 §2.7.1)
    marks: BTreeSet<PathBuf>,
    /// 頭の文字で飛ぶ: 打った文字と、最後に打った時刻
    typed: Option<(String, Instant)>,
    /// 監視の通知で変わったと分かり、まだ読み直していないフォルダ (ADR-0090)
    changed: BTreeSet<PathBuf>,
    /// 前に監視の通知で読み直した時刻
    reread: Option<Instant>,
}

impl TreeState {
    fn new(root: PathBuf) -> Self {
        Self {
            folders: Folders::new(root),
            shown: true,
            focused: true,
            again: BTreeSet::new(),
            selected: None,
            first: 0,
            rows: 20,
            clip: None,
            clip_text: String::new(),
            marks: BTreeSet::new(),
            typed: None,
            changed: BTreeSet::new(),
            reread: None,
        }
    }

    fn listing(&self, dir: &Path) -> Option<&DirListing> {
        self.folders.listing(dir)
    }

    fn rows(&self) -> Arc<Vec<Row>> {
        self.folders.rows()
    }

    /// 監視するフォルダ (出していないときはない)。
    pub(crate) fn watched_dirs(&self) -> Arc<Vec<PathBuf>> {
        if self.shown {
            self.folders.watched()
        } else {
            Arc::default()
        }
    }

    /// 消えたか、ほかへ移ったものを、切り取りとコピーの控えから外す。
    fn drop_clip(&mut self, path: &Path) {
        if let Some((list, _)) = self.clip.as_mut() {
            list.retain(|p| !within(p, path));
            if list.is_empty() {
                self.clip = None;
            }
        }
    }

    /// 消えたものを忘れる。
    fn forget(&mut self, path: &Path) {
        let f = self.folders.edit();
        f.expanded.retain(|p| !within(p, path));
        f.dirs.retain(|p, _| !within(p, path));
        self.drop_clip(path);
        self.marks.retain(|p| !within(p, path));
        if self.selected.as_deref() == Some(path) {
            self.selected = path.parent().map(Path::to_path_buf);
        }
    }

    /// 名前か場所が変わったものを付け替える。展開していたフォルダは `reload` に足す
    /// (中身は読み直す)。
    fn rename_paths(
        &mut self,
        moved: &dyn Fn(&Path) -> Option<PathBuf>,
        reload: &mut BTreeSet<PathBuf>,
    ) {
        let f = self.folders.edit();
        f.dirs.retain(|p, _| moved(p).is_none());
        f.expanded = std::mem::take(&mut f.expanded)
            .into_iter()
            .map(|p| match moved(&p) {
                Some(np) => {
                    reload.insert(np.clone());
                    np
                }
                None => p,
            })
            .collect();
        self.marks = std::mem::take(&mut self.marks)
            .into_iter()
            .map(|p| moved(&p).unwrap_or(p))
            .collect();
    }

    /// 選んでいる行の番号 (選べる行がなければ `None`)。
    fn selected_index(&self, rows: &[Row]) -> Option<usize> {
        // 行はたくさんあるので、まず文字の並びのまま比べる (パスとして比べるより速い)
        let by_path = self.selected.as_ref().and_then(|s| {
            rows.iter()
                .position(|r| {
                    r.path
                        .as_ref()
                        .is_some_and(|p| p.as_os_str() == s.as_os_str())
                })
                .or_else(|| rows.iter().position(|r| r.path.as_ref() == Some(s)))
        });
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
            .filter(|t| t.folders.drives.is_none())
            .map(|t| t.folders.root.as_path())
    }

    /// ドライブの一覧を出しているか。
    fn in_drives(&self) -> bool {
        self.tree
            .as_ref()
            .is_some_and(|t| t.folders.drives.is_some())
    }

    /// ツリーを出しているか。
    pub(crate) fn tree_shown(&self) -> bool {
        self.tree.as_ref().is_some_and(|t| t.shown)
    }

    /// フォルダを根にしてツリーを開く (`file.open_folder`、04 §8.3)。開いているタブはそのまま。
    pub(crate) fn open_folder(&mut self, path: PathBuf) {
        // 根の戻る・進むと、最近のフォルダに記録する (v0.6.5)
        if let Some(old) = self.tree.as_ref().map(|t| t.folders.root.clone())
            && old != path
        {
            self.filer.forward.clear();
            self.filer.back.push(old);
            let over = self.filer.back.len().saturating_sub(places::HISTORY_MAX);
            self.filer.back.drain(..over);
        }
        self.open_root(path);
    }

    /// 戻る・進むの記録をせずに根を変える。
    fn open_root(&mut self, path: PathBuf) {
        self.record_recent(&path);
        let mut t = TreeState::new(path.clone());
        if let Some(old) = &self.tree {
            t.rows = old.rows;
        }
        self.tree = Some(t);
        self.tree_list(path.clone());
        self.git.root = None;
        self.git.waiting = None;
        self.git_discover(path);
        self.redraw = true;
    }

    /// `file.open_folder`。引数がなければ入力欄で尋ねる。
    pub(crate) fn cmd_open_folder(&mut self, args: &Value) {
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            self.open_folder(self.input_path(p));
            return;
        }
        let start = self
            .tree
            .as_ref()
            .map(|t| t.folders.root.clone())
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
        if matches!(t.folders.dirs.get(&dir), Some(DirState::Loading(_))) {
            // 読んでいる途中なら、終わってからもう一度読む
            t.again.insert(dir);
            return;
        }
        let prev = match t.folders.edit().dirs.remove(&dir) {
            Some(DirState::Loaded(l)) => Some(l),
            _ => None,
        };
        t.folders
            .edit()
            .dirs
            .insert(dir.clone(), DirState::Loading(prev));
        let root = t.folders.root.clone();
        let exclude = self.settings.tree_exclude.clone();
        let show_ignored = self.settings.tree_show_ignored;
        let show_hidden = self.settings.tree_show_hidden;
        let with_meta = self
            .filer
            .sort
            .unwrap_or_else(|| self.settings_sort())
            .needs_meta();
        let doc = self.main_id();
        self.start_job(
            doc,
            JobKind::ListDir {
                path: dir.clone(),
                root,
                exclude,
                show_ignored,
                show_hidden,
                with_meta,
            },
            JobPurpose::Tree(TreeJob::List(dir)),
        );
    }

    /// 展開しているフォルダをすべて読み直す (`tree.refresh`、フォーカスが来たとき)。
    fn tree_refresh(&mut self) {
        let Some(t) = self.tree.as_ref() else {
            return;
        };
        if t.folders.drives.is_some() {
            self.tree_list_drives();
            return;
        }
        for d in t.watched_dirs().iter() {
            self.tree_list(d.clone());
        }
    }

    /// ツリーのジョブの結果。
    pub(crate) fn tree_job_done(&mut self, job: TreeJob, outcome: JobOutcome, env: &Env<'_>) {
        self.redraw = true;
        match (job, outcome) {
            (TreeJob::List(dir), JobOutcome::Listed(r)) => {
                let sort = self.filer.sort.unwrap_or_else(|| self.settings_sort());
                let Some(t) = self.tree.as_mut() else {
                    return;
                };
                if !t.folders.dirs.contains_key(&dir) {
                    return; // 根を置き換えた
                }
                let st = match r {
                    Ok(mut l) => {
                        sort.apply(&mut l.entries);
                        DirState::Loaded(l)
                    }
                    Err(e) => DirState::Failed(sanitize(&e)),
                };
                t.folders.edit().dirs.insert(dir.clone(), st);
                t.fix_scroll();
                if t.again.remove(&dir) {
                    self.tree_list(dir);
                }
            }
            (TreeJob::Ops, outcome) => self.ops_done(outcome, env),
            (TreeJob::Volumes, JobOutcome::Volumes(list)) => self.drives_listed(list),
            (TreeJob::Info(path), JobOutcome::FileInfo(r)) => self.tree_info_done(&path, r),
            (TreeJob::FolderCompare(doc), JobOutcome::FoldersCompared(r)) => {
                self.folder_compare_done(doc, r);
            }
            (TreeJob::Places, JobOutcome::Written(Err(e))) => {
                self.notify(Notice::error(
                    Message::new("notice-tree-places-write-failed").arg("reason", sanitize(&e)),
                ));
            }
            (TreeJob::Label(root), JobOutcome::VolumeLabel(label)) => {
                if let Some(d) = self
                    .tree
                    .as_mut()
                    .and_then(|t| t.folders.edit().drives.as_mut())
                    && let Some(items) = d.items.as_mut()
                    && let Some(v) = items.iter_mut().find(|v| v.root == root)
                {
                    v.label = Some(label);
                }
            }
            _ => {}
        }
    }

    /// 監視の通知 (04 §5.6)。展開しているフォルダの中が変わったら、少しためてから読み直す。
    pub(crate) fn tree_file_changed(&mut self, path: Option<&Path>, now: Instant) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        let watched = t.watched_dirs();
        let before = t.changed.len();
        match path {
            None => t.changed.extend(watched.iter().cloned()),
            Some(p) => t.changed.extend(
                watched
                    .iter()
                    .filter(|d| p.parent() == Some(d.as_path()) || p == d.as_path())
                    .cloned(),
            ),
        }
        // 通知が続いてもタイマーを延ばさない (止まるのを待つと、古い一覧が残り続ける)
        if before == 0 && !t.changed.is_empty() {
            let soon = now + Duration::from_millis(CHANGED_DELAY_MS);
            let at = t.reread.map_or(soon, |last| {
                soon.max(last + Duration::from_millis(CHANGED_GAP_MS))
            });
            self.set_timer(TimerPurpose::TreeChanged, at);
        }
    }

    /// ためたフォルダを読み直す。
    pub(crate) fn tree_reread(&mut self, now: Instant) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        t.reread = Some(now);
        let changed = std::mem::take(&mut t.changed);
        // 待っている間に閉じたフォルダは読まない
        let watched = t.watched_dirs();
        for d in changed {
            if watched.contains(&d) {
                self.tree_list(d);
            }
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
                // 根がなければ、カレントディレクトリを開く。分からなければ尋ねる
                None => match self.working_dir.clone() {
                    Some(d) => self.open_folder(d),
                    None => self.cmd_open_folder(&Value::Null),
                },
                Some(t) if t.shown && t.focused => {
                    t.shown = false;
                    t.focused = false;
                }
                Some(_) => self.tree_focus(),
            }
            self.redraw = true;
            return;
        }
        if id == "tree.stop" {
            self.tree_stop();
            return;
        }
        if self.tree.is_none() {
            return;
        }
        match id {
            "tree.refresh" => self.tree_refresh(),
            "tree.reveal_active" => self.tree_reveal(),
            "tree.leave" => {
                // 印があれば先に外す (v0.6.5)
                if let Some(t) = self.tree.as_mut()
                    && !t.marks.is_empty()
                {
                    t.marks.clear();
                } else {
                    self.tree_unfocus();
                }
            }
            "tree.mark" => self.tree_mark(),
            "tree.mark_up" => self.tree_mark_extend(-1),
            "tree.mark_down" => self.tree_mark_extend(1),
            "tree.mark_all" => self.tree_mark_all(),
            "tree.unmark_all" => {
                if let Some(t) = self.tree.as_mut() {
                    t.marks.clear();
                }
            }
            "tree.undo" => self.tree_undo(),
            "tree.peek" => self.tree_peek(env),
            "tree.parent" => self.tree_parent(),
            "tree.set_root" => self.tree_set_root(),
            "tree.new_file" => self.tree_ask_new(false),
            "tree.new_folder" => self.tree_ask_new(true),
            // 印が2つ以上なら、名前の一覧を開く (ADR-0090)
            "tree.rename" | "tree.rename_many" => self.tree_rename_many(),
            "tree.rename_apply" => self.tree_rename_apply(env),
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
                None if self.tree_targets().len() > 1 => self.tree_ask_move_many(),
                None => self.tree_ask_move(),
            },
            "tree.drives" => self.tree_show_drives(),
            "tree.context_menu" => self.tree_context_menu(),
            "tree.more" => self.tree_more(),
            "tree.duplicate" => self.tree_duplicate(),
            "tree.copy_path" => self.tree_copy_path_menu(),
            "tree.copy_path_full" => self.tree_copy_path(PathForm::Full),
            "tree.copy_path_relative" => self.tree_copy_path(PathForm::Relative),
            "tree.copy_name" => self.tree_copy_path(PathForm::Name),
            // v0.6.5 (05 §2.7.1)
            "tree.reveal_in_os" => self.tree_os_open(true),
            "tree.open_with_default" => self.tree_os_open(false),
            "tree.info" => self.tree_info(),
            "tree.sort" => self.open_fixed_palette(places::SORT_MENU),
            "tree.sort_name" => self.tree_set_sort(places::SortKey::Name),
            "tree.sort_kind" => self.tree_set_sort(places::SortKey::Kind),
            "tree.sort_modified" => self.tree_set_sort(places::SortKey::Modified),
            "tree.sort_size" => self.tree_set_sort(places::SortKey::Size),
            "tree.sort_reverse" => self.tree_sort_reverse(),
            "tree.back" => self.tree_back(),
            "tree.forward" => self.tree_forward(),
            "tree.bookmarks" => self.tree_bookmarks(),
            "tree.add_bookmark" => self.tree_add_bookmark(),
            "tree.remove_bookmark" => self.tree_remove_bookmark(),
            // v0.6.5 (05 §2.7.1)
            "tree.compare" => self.tree_compare(env),
            "tree.compare_open" => self.folder_compare_open(env),
            "tree.compare_toggle_same" => self.folder_compare_toggle_same(),
            "tree.compare_refresh" => self.folder_compare_refresh(),
            "tree.compare_stop" => self.folder_compare_stop(),
            "tree.git_stage" => {
                let t = self.tree_targets();
                self.tree_git(t, crate::gitops::TreeGitOp::Stage);
            }
            "tree.git_unstage" => {
                let t = self.tree_targets();
                self.tree_git(t, crate::gitops::TreeGitOp::Unstage);
            }
            "tree.git_discard" => {
                let t = self.tree_targets();
                self.tree_git(t, crate::gitops::TreeGitOp::Discard);
            }
            "tree.toggle_ignored" => {
                self.settings.tree_show_ignored = !self.settings.tree_show_ignored;
                let on = self.settings.tree_show_ignored;
                self.tree_reload_all();
                self.info(if on {
                    "notice-tree-ignored-shown"
                } else {
                    "notice-tree-ignored-hidden"
                });
            }
            "tree.toggle_hidden" => {
                self.settings.tree_show_hidden = !self.settings.tree_show_hidden;
                let on = self.settings.tree_show_hidden;
                self.tree_reload_all();
                self.info(if on {
                    "notice-tree-hidden-shown"
                } else {
                    "notice-tree-hidden-hidden"
                });
            }
            "tree.collapse_all" => self.tree_collapse_all(),
            "tree.set_width" => {
                // 境目の線のドラッグ (05 §2.13)
                if let Some(w) = args.get("width").and_then(Value::as_i64) {
                    self.tree_width = Some(w.clamp(16, 200) as u32);
                }
            }
            "tree.wider" => self.tree_set_width(4),
            "tree.narrower" => self.tree_set_width(-4),
            "tree.open" => self.tree_open(env),
            "tree.expand" => self.tree_expand(env),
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
            _ => self.no_handler(id),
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
    pub(crate) fn tree_selected(&self) -> Option<(PathBuf, bool)> {
        let t = self.tree.as_ref()?;
        let rows = t.rows();
        let r = &rows[t.selected_index(&rows)?];
        let p = r.path.clone()?;
        Some((p, matches!(r.kind, TreeRowKind::Folder { .. })))
    }

    fn tree_expand(&mut self, env: &Env<'_>) {
        if self.in_drives() {
            self.drive_open();
            return;
        }
        let Some((p, folder)) = self.tree_selected() else {
            return;
        };
        if !folder {
            // ファイルの行の → は「開いてツリーに残る」(v0.6.5)
            self.tree_peek(env);
            return;
        }
        let t = self.tree.as_mut().expect("ある");
        if t.folders.edit().expanded.insert(p.clone()) || !t.folders.dirs.contains_key(&p) {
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
        if folder && t.folders.edit().expanded.remove(&p) {
            return;
        }
        // 閉じたフォルダかファイルの上では、親へ移る
        if let Some(parent) = p.parent()
            && !same(parent, &t.folders.root)
            && within(parent, &t.folders.root)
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
            if !t.folders.edit().expanded.remove(&p) {
                t.folders.edit().expanded.insert(p.clone());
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
        if t.folders.drives.is_some() {
            return;
        }
        if !within(&path, &t.folders.root) || same(&path, &t.folders.root) {
            return;
        }
        let mut need = Vec::new();
        for a in path.ancestors().skip(1) {
            if !within(a, &t.folders.root) {
                break;
            }
            if t.folders.edit().expanded.insert(a.to_path_buf()) || !t.folders.dirs.contains_key(a)
            {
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
        if t.folders.drives.is_some() {
            return;
        }
        let old = t.folders.root.clone();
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
        if t.folders.drives.is_some() {
            return;
        }
        let (shown, focused, old) = (t.shown, t.focused, t.folders.root.clone());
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
        // フォルダの名前の `.` は拡張子ではないので、全体を選ぶ
        let field = if self.tree_selected().is_some_and(|(_, folder)| folder) {
            Field::new("input-name", name)
        } else {
            Field::file_name("input-name", name)
        };
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::TreeRename(p),
            vec![field],
        ));
    }

    /// 入力欄の名前を確かめる。区切りを含む名前などは断る。
    fn valid_name(&mut self, name: &str) -> bool {
        let ok = usable_name(name);
        if !ok && let Some(i) = self.input.as_mut() {
            i.error = Some(sanitize(name));
            self.redraw = true;
        }
        ok
    }

    /// 入力欄の確定 (新規)。`a/b/c.txt` と書けば途中のフォルダも作る (v0.6.5。ADR-0084)。
    pub(crate) fn tree_accept_new(&mut self, dir: PathBuf, folder: bool, name: &str) {
        let name = name.trim().trim_end_matches(['/', '\\']);
        let parts: Vec<&str> = name.split(['/', '\\']).collect();
        if parts.iter().any(|p| !self.valid_name(p)) {
            if let Some(i) = self.input.as_mut() {
                i.error = Some(sanitize(name));
            }
            return;
        }
        self.input = None;
        let mut path = dir.clone();
        if let Some(t) = self.tree.as_mut() {
            t.folders.edit().expanded.insert(dir.clone());
            // 途中のフォルダを展開しておく (作った行が見えるように)
            for p in &parts[..parts.len() - 1] {
                path.push(p);
                t.folders.edit().expanded.insert(path.clone());
            }
        }
        let path = dir.join(parts.iter().collect::<PathBuf>());
        let op = if folder {
            FileOp::CreateDir(path.clone())
        } else {
            FileOp::CreateFile(path.clone())
        };
        self.queue_ops(Batch::one(
            OpKind::Create,
            op,
            Item::Created { path, folder },
        ));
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
        self.queue_ops(Batch::one(
            OpKind::Rename,
            FileOp::Rename {
                from: from.clone(),
                to: to.clone(),
            },
            Item::Renamed(vec![(from, to)]),
        ));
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
        let targets = self.tree_targets();
        if targets.len() > 1 {
            self.push_confirm(ConfirmState::new(
                Message::new("confirm-tree-trash-many")
                    .arg("count", targets.len() as u64)
                    .arg("names", name_list(&targets)),
                vec![
                    (
                        "choice-trash",
                        ConfirmAction::Tree(Box::new(TreeConfirm::Delete(targets, true))),
                    ),
                    ("choice-cancel", ConfirmAction::Cancel),
                ],
            ));
            return;
        }
        let Some(p) = self.tree_item() else {
            return;
        };
        let name = sanitize(&p.to_string_lossy());
        self.push_confirm(ConfirmState::new(
            Message::new("confirm-tree-trash").arg("path", name),
            vec![
                (
                    "choice-trash",
                    ConfirmAction::Tree(Box::new(TreeConfirm::Delete(vec![p], true))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        ));
    }

    /// ごみ箱へ送る (`trash`) か完全に消す。
    fn tree_delete(&mut self, list: Vec<PathBuf>, trash: bool) {
        let ops = list
            .into_iter()
            .map(|path| {
                let op = if trash {
                    FileOp::Trash(path.clone())
                } else {
                    FileOp::Remove(path.clone())
                };
                (op, Item::Deleted { path, trash })
            })
            .collect();
        let kind = if trash { OpKind::Trash } else { OpKind::Remove };
        self.queue_ops(Batch::new(kind, ops));
    }

    /// `tree.cut` と `tree.copy`。
    fn tree_clip(&mut self, cut: bool) {
        let targets = self.tree_targets();
        let Some(first) = targets.first() else {
            return;
        };
        let name = if targets.len() > 1 {
            format!(
                "{} (+{})",
                sanitize(&first.to_string_lossy()),
                targets.len() - 1
            )
        } else {
            sanitize(&first.to_string_lossy())
        };
        // 端末が Ctrl+V を受け取っても、貼り付けが届くようにする (`tree_pasted`)
        let text = clip_text(&targets);
        self.emit_ui(Effect::Clipboard(ClipboardRequest::Write(text.clone())));
        if let Some(t) = self.tree.as_mut() {
            t.clip_text = text;
            t.clip = Some((targets, cut));
            t.marks.clear();
        }
        let id = if cut {
            "notice-tree-cut"
        } else {
            "notice-tree-copied"
        };
        self.notify(Notice::info(Message::new(id).arg("path", name)));
    }

    /// 端末から届いた貼り付け。Ctrl+V を自分で受け取る端末では、キーではなく
    /// クリップボードの文字が届くので、`tree.paste` とみなす (05 §2.7.1)。
    /// 自分が書いた文字と違えば、ほかで写した文字か、端末へ落としたファイルなので、動かさない。
    pub(crate) fn tree_pasted(&mut self, text: &str) {
        let changed = self
            .tree
            .as_ref()
            .is_some_and(|t| t.clip.is_some() && t.clip_text.trim() != text.trim());
        if changed {
            self.info("notice-tree-clip-changed");
        } else {
            self.tree_paste();
        }
    }

    /// `tree.paste`。選んでいる行のフォルダ (ファイルならその親) へ。同じ名前があれば尋ねる (v0.6.5)。
    fn tree_paste(&mut self) {
        if self.in_drives() {
            return;
        }
        let Some((list, cut)) = self.tree.as_ref().and_then(|t| t.clip.clone()) else {
            self.info("notice-tree-clip-empty");
            return;
        };
        let Some(dir) = self.tree_target_dir() else {
            return;
        };
        if let Some(t) = self.tree.as_mut()
            && (t.folders.edit().expanded.insert(dir.clone()) || !t.folders.dirs.contains_key(&dir))
            && !t.folders.dirs.contains_key(&dir)
        {
            self.tree_list(dir.clone());
        }
        let ops: Vec<(PathBuf, PathBuf)> = list
            .iter()
            .filter_map(|from| Some((from.clone(), dir.join(from.file_name()?))))
            .filter(|(from, to)| !(cut && from == to))
            .collect();
        self.tree_transfer(ops, cut);
    }

    /// 写すか動かす。先に同じ名前があれば、どうするかを尋ねる。
    fn tree_transfer(&mut self, ops: Vec<(PathBuf, PathBuf)>, cut: bool) {
        let mut taken = TakenNames::default();
        let clashing: Vec<&Path> = ops
            .iter()
            .filter(|(from, to)| from != to && taken.has(self, to))
            .map(|(_, to)| to.as_path())
            .collect();
        let Some(first) = clashing.first() else {
            // 同じ場所へのコピーは、いつも名前を変えて残す
            self.tree_run_transfer(ops, cut, Conflict::KeepBoth);
            return;
        };
        let message = Message::new("confirm-tree-exists")
            .arg("path", sanitize(&first.to_string_lossy()))
            .arg("count", clashing.len() as u64);
        let choice = |c| {
            ConfirmAction::Tree(Box::new(TreeConfirm::Paste {
                ops: ops.clone(),
                cut,
                conflict: c,
            }))
        };
        self.push_confirm(ConfirmState::new(
            message,
            vec![
                ("choice-tree-keep-both", choice(Conflict::KeepBoth)),
                ("choice-tree-overwrite", choice(Conflict::Overwrite)),
                ("choice-tree-skip", choice(Conflict::Skip)),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        ));
    }

    /// 写すか動かす操作を1つのまとまりにする。`conflict` は同じ名前があったときの扱い。
    fn tree_run_transfer(&mut self, ops: Vec<(PathBuf, PathBuf)>, cut: bool, conflict: Conflict) {
        let mut taken = TakenNames::default();
        // このまとまりの中で使った先 (別のフォルダの同じ名前を、互いに上書きしない)
        let mut ours = HashSet::new();
        let mut list = Vec::new();
        for (from, mut to) in ops {
            let mut overwrite = false;
            let twice = ours.contains(&to);
            if from == to || twice || taken.has(self, &to) {
                match conflict {
                    _ if twice => match taken.fresh(self, &to) {
                        Some(fresh) => to = fresh,
                        None => continue,
                    },
                    Conflict::Skip => continue,
                    Conflict::Overwrite if from != to => overwrite = true,
                    _ => match taken.fresh(self, &to) {
                        Some(fresh) => to = fresh,
                        None => continue,
                    },
                }
            }
            ours.insert(to.clone());
            let op = if cut {
                FileOp::Move {
                    from: from.clone(),
                    to: to.clone(),
                }
            } else {
                FileOp::Copy {
                    from: from.clone(),
                    to: to.clone(),
                }
            };
            let op = if overwrite {
                FileOp::Overwrite(Box::new(op))
            } else {
                op
            };
            let item = if cut {
                Item::Moved { from, to }
            } else {
                Item::Copied(to)
            };
            list.push((op, item));
        }
        let kind = if cut { OpKind::Move } else { OpKind::Copy };
        self.queue_ops(Batch::new(kind, list));
        if cut && let Some(t) = self.tree.as_mut() {
            t.clip = None;
        }
    }

    /// 確認の枠の答え (v0.6.5)。
    pub(crate) fn tree_confirmed(&mut self, c: TreeConfirm, env: &Env<'_>) {
        match c {
            TreeConfirm::Delete(list, trash) => {
                self.tree_delete(list, trash);
                if let Some(t) = self.tree.as_mut() {
                    t.marks.clear();
                }
            }
            TreeConfirm::Paste { ops, cut, conflict } => {
                self.tree_run_transfer(ops, cut, conflict);
            }
            TreeConfirm::StopInfo => self.tree_info_stop(),
            TreeConfirm::QuitWait => self.quit_answered(true, false, env),
            TreeConfirm::QuitStop => self.quit_answered(false, true, env),
            TreeConfirm::QuitBack => self.quit_answered(false, false, env),
        }
    }

    /// 印を付けて動かす先のフォルダを尋ねる。
    fn tree_ask_move_many(&mut self) {
        let targets = self.tree_targets();
        let start = self
            .tree_target_dir()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.open_input(InputState::new(
            InputKind::FolderPath,
            InputPurpose::TreeMoveMany(targets),
            vec![Field::new("input-path", start)],
        ));
    }

    /// 入力欄の確定 (印を付けたものをフォルダへ動かす)。
    pub(crate) fn tree_accept_move_many(&mut self, list: Vec<PathBuf>, text: &str) {
        let text = text.trim();
        if text.is_empty() || text.chars().any(char::is_control) {
            if let Some(i) = self.input.as_mut() {
                i.error = Some(sanitize(text));
                self.redraw = true;
            }
            return;
        }
        self.input = None;
        let base = list.first().and_then(|p| p.parent());
        let dir = crate::paths::from_input(text, base);
        let ops = list
            .iter()
            .filter_map(|from| Some((from.clone(), dir.join(from.file_name()?))))
            .filter(|(from, to)| from != to)
            .collect();
        if let Some(t) = self.tree.as_mut() {
            t.marks.clear();
        }
        self.tree_transfer(ops, true);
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
        let to = crate::paths::from_input(text, from.parent());
        if to == from {
            return;
        }
        self.queue_ops(Batch::one(
            OpKind::Move,
            FileOp::Move {
                from: from.clone(),
                to: to.clone(),
            },
            Item::Moved { from, to },
        ));
    }

    /// `tree.drives`。ツリーの区画にドライブの一覧を出す。
    fn tree_show_drives(&mut self) {
        let places = self.place_rows();
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        let from = match &t.folders.drives {
            Some(d) => d.from.clone(),
            None => t.folders.root.clone(),
        };
        t.folders.edit().drives = Some(Drives {
            items: None,
            from,
            places,
        });
        t.first = 0;
        self.tree_list_drives();
    }

    fn tree_list_drives(&mut self) {
        if let Some(d) = self
            .tree
            .as_mut()
            .and_then(|t| t.folders.edit().drives.as_mut())
        {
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
        let Some(d) = t.folders.edit().drives.as_mut() else {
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

    /// 操作の対象: 印があれば印の行 (見えている順)、なければ選んでいる行 (v0.6.5)。
    pub(crate) fn tree_targets(&self) -> Vec<PathBuf> {
        let Some(t) = self.tree.as_ref() else {
            return Vec::new();
        };
        if t.folders.drives.is_some() {
            return Vec::new();
        }
        if t.marks.is_empty() {
            return self.tree_item().into_iter().collect();
        }
        let marked: HashSet<PathBuf> = t.marks.iter().map(|p| key(p)).collect();
        // フォルダとその中の両方に印があれば、フォルダだけ
        let inside = |p: &Path| p.ancestors().skip(1).any(|a| marked.contains(&key(a)));
        let rows = t.rows();
        let mut out: Vec<PathBuf> = rows
            .iter()
            .filter_map(|r| r.path.as_ref())
            .filter(|p| t.marks.contains(*p) && !inside(p))
            .cloned()
            .collect();
        // 閉じたフォルダの中に残った印も対象にする
        let seen: HashSet<PathBuf> = out.iter().cloned().collect();
        out.extend(
            t.marks
                .iter()
                .filter(|p| !seen.contains(*p) && !inside(p))
                .cloned(),
        );
        out
    }

    /// `tree.mark` (Space): 印を付け外しして次の行へ。
    fn tree_mark(&mut self) {
        let Some(p) = self.tree_item() else {
            return;
        };
        if let Some(t) = self.tree.as_mut()
            && !t.marks.remove(&p)
        {
            t.marks.insert(p);
        }
        // 選んでいる行は動かさない (PC での確認で決めた。05 §2.7.1)
        self.redraw = true;
    }

    /// `tree.mark_up`、`tree.mark_down` (Shift+↑↓): 今の行と移った先の行に印を付ける。
    fn tree_mark_extend(&mut self, by: isize) {
        let Some(p) = self.tree_item() else {
            return;
        };
        if let Some(t) = self.tree.as_mut() {
            t.marks.insert(p);
        }
        self.tree_move(by);
        if let Some(p) = self.tree_item()
            && let Some(t) = self.tree.as_mut()
        {
            t.marks.insert(p);
        }
    }

    /// `tree.mark_all` (Ctrl+A): 選んでいる行と同じフォルダの中を全部。
    fn tree_mark_all(&mut self) {
        let Some(p) = self.tree_item() else {
            return;
        };
        let Some(dir) = p.parent().map(Path::to_path_buf) else {
            return;
        };
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        let names: Vec<PathBuf> = t
            .listing(&dir)
            .map(|l| l.entries.iter().map(|e| dir.join(&e.name)).collect())
            .unwrap_or_default();
        t.marks.extend(names);
    }

    /// 戻せる操作を記録する (10 件まで)。
    fn filer_record(&mut self, u: TreeUndo) {
        self.filer.undo.push(u);
        let n = self.filer.undo.len();
        if n > 10 {
            self.filer.undo.drain(..n - 10);
        }
    }

    /// `tree.undo` (Ctrl+Z): 直前の名前の変更、移動、新規を戻す (v0.6.5)。
    fn tree_undo(&mut self) {
        let Some(u) = self.filer.undo.pop() else {
            self.info("notice-tree-nothing-to-undo");
            return;
        };
        let list = match u {
            // 移動は、行ったのと逆の順に戻す
            TreeUndo::Move(l) => l
                .into_iter()
                .rev()
                .map(|(from, to)| {
                    (
                        FileOp::Move {
                            from: to.clone(),
                            to: from.clone(),
                        },
                        Item::Moved { from: to, to: from },
                    )
                })
                .collect(),
            TreeUndo::Rename(l) => {
                let back: Vec<_> = l.into_iter().map(|(from, to)| (to, from)).collect();
                let op = match &back[..] {
                    [(from, to)] => FileOp::Rename {
                        from: from.clone(),
                        to: to.clone(),
                    },
                    _ => FileOp::RenameMany(back.clone()),
                };
                vec![(op, Item::Renamed(back))]
            }
            TreeUndo::Create { path, .. } => vec![(
                FileOp::TrashIfEmpty(path.clone()),
                Item::Deleted { path, trash: true },
            )],
        };
        self.queue_ops(Batch::new(OpKind::Undo, list));
    }

    /// `tree.peek` (ファイルの行の →): 開いて、フォーカスはツリーに残す。前に `tree.peek` で
    /// 開いて編集していないタブは置き換える (タブを増やさない。v0.6.5)。
    fn tree_peek(&mut self, env: &Env<'_>) {
        let Some((p, false)) = self.tree_selected() else {
            return;
        };
        if self.in_drives() {
            return;
        }
        let before = self.active_view();
        let old = self.filer.peek.take();
        self.request_open(p, None, false, env);
        let now = self.active_view();
        if let Some(old) = old
            && old != now
            && self.views.get(&old).is_some_and(|v| {
                v.source.is_none() && self.docs.get(&v.doc).is_some_and(|d| !d.is_modified())
            })
            && self.pane().tabs.contains(&old)
        {
            self.close_view(old);
        }
        if now != before {
            self.filer.peek = Some(now);
        }
        if let Some(t) = self.tree.as_mut() {
            t.focused = true;
            t.shown = true;
        }
        self.redraw = true;
    }

    /// 頭の文字で飛ぶ (v0.6.5): 見えている行のうち、名前が打った文字で始まる次の行へ。
    pub(crate) fn tree_type(&mut self, text: &str, now: Instant) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        let add = crate::fold::fold(text);
        let (typed, fresh) = match t.typed.take() {
            Some((s, at)) if now.saturating_duration_since(at).as_millis() < 1000 => {
                (s + &add, false)
            }
            _ => (add, true),
        };
        t.typed = Some((typed.clone(), now));
        let rows = t.rows();
        let cur = t.selected_index(&rows).unwrap_or(0);
        let n = rows.len();
        // 打ち始めは次の行から、続けて打つときは今の行から探す
        let start = if fresh { cur + 1 } else { cur };
        let hit = (0..n).map(|i| (start + i) % n).find(|i| {
            rows[*i].path.is_some() && crate::fold::fold(&rows[*i].name).starts_with(&typed)
        });
        match hit {
            Some(i) => {
                t.selected = rows[i].path.clone();
                t.fix_scroll();
            }
            None => self.notify(Notice::info(
                Message::new("notice-tree-no-match").arg("text", sanitize(&typed)),
            )),
        }
        self.redraw = true;
    }

    /// ツリーの上のマウス (v0.6.5)。
    pub(crate) fn tree_pointer(
        &mut self,
        kind: evo_ui::PointerKind,
        button: evo_ui::PointerButton,
        row: Option<u32>,
        on_marker: bool,
        env: &Env<'_>,
    ) {
        if kind != evo_ui::PointerKind::Press {
            return;
        }
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        t.shown = true;
        t.focused = true;
        self.redraw = true;
        let Some(row) = row else {
            return;
        };
        let rows = t.rows();
        let i = t.first + row as usize;
        let Some(path) = rows.get(i).and_then(|r| r.path.clone()) else {
            return;
        };
        let folder = matches!(rows[i].kind, TreeRowKind::Folder { .. });
        t.selected = Some(path.clone());
        match button {
            evo_ui::PointerButton::Right => self.tree_context_menu(),
            evo_ui::PointerButton::Left => {
                let double = self.filer.click.as_ref().is_some_and(|(p, at)| {
                    *p == path && env.now.saturating_duration_since(*at).as_millis() < 500
                });
                self.filer.click = Some((path, env.now));
                if folder && on_marker {
                    self.tree_open(env);
                } else if double {
                    self.filer.click = None;
                    self.tree_open(env);
                }
            }
            _ => {}
        }
    }

    /// ツリーの上のホイール (v0.6.5): 見せる行を送る (選んでいる行は変えない)。
    pub(crate) fn tree_scroll(&mut self, lines: i32) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        let total = t.rows().len();
        let h = (t.rows as usize).max(1);
        let max = total.saturating_sub(h);
        t.first = (t.first as isize + lines as isize).clamp(0, max as isize) as usize;
        self.redraw = true;
    }

    /// 展開しているフォルダをすべて読み直す (表示の切り替えの後)。読み直しの途中の印も消す。
    pub(crate) fn tree_reload_all(&mut self) {
        let dirs = self.tree.as_ref().map(TreeState::watched_dirs);
        for d in dirs.unwrap_or_default().iter() {
            self.tree_list(d.clone());
        }
    }

    /// `tree.context_menu`: 選んでいる行で使える操作を、決まった並びで枠に出す (05 §2.7.1)。
    pub(crate) fn tree_context_menu(&mut self) {
        let ids: &[&str] = if self.in_drives() {
            &[
                "tree.open",
                "tree.add_bookmark",
                "tree.remove_bookmark",
                "tree.refresh",
            ]
        } else {
            match self.tree_selected() {
                Some((_, true)) => &[
                    "tree.open",
                    "tree.new_file",
                    "tree.new_folder",
                    "tree.cut",
                    "tree.copy",
                    "tree.paste",
                    "tree.duplicate",
                    "tree.rename",
                    "tree.delete",
                    "tree.move",
                    "tree.copy_path",
                    "tree.compare",
                    "tree.info",
                    "tree.reveal_in_os",
                    "tree.add_bookmark",
                    "tree.git_stage",
                    "tree.git_unstage",
                    "tree.git_discard",
                    "tree.set_root",
                    "file.convert_folder",
                    "tree.collapse_all",
                    "tree.refresh",
                    "tree.more",
                ],
                Some((_, false)) => &[
                    "tree.open",
                    "tree.cut",
                    "tree.copy",
                    "tree.paste",
                    "tree.duplicate",
                    "tree.rename",
                    "tree.delete",
                    "tree.move",
                    "tree.copy_path",
                    "tree.compare",
                    "tree.info",
                    "tree.reveal_in_os",
                    "tree.open_with_default",
                    "tree.git_stage",
                    "tree.git_unstage",
                    "tree.git_discard",
                    "tree.new_file",
                    "tree.new_folder",
                    "tree.set_root",
                    "tree.collapse_all",
                    "tree.refresh",
                    "tree.more",
                ],
                None => &[
                    "tree.new_file",
                    "tree.new_folder",
                    "tree.paste",
                    "tree.refresh",
                    "tree.more",
                ],
            }
        };
        let mut ids = ids.to_vec();
        // 印が2つ以上なら、名前の変更はまとめて行う。操作の途中なら、やめるを先頭に出す (ADR-0090)
        if self.tree.as_ref().is_some_and(|t| t.marks.len() > 1) {
            for id in ids.iter_mut().filter(|id| **id == "tree.rename") {
                *id = "tree.rename_many";
            }
        }
        if self.filer.ops.busy() {
            ids.insert(0, "tree.stop");
        }
        self.open_fixed_palette(&ids);
    }

    /// 決まったコマンドだけを並べた枠を開く。
    pub(crate) fn open_fixed_palette(&mut self, ids: &[&str]) {
        self.close_palette();
        self.menu = None;
        self.help = None;
        self.palette = Some(crate::palette::PaletteState {
            fixed: Some(ids.iter().map(|s| (*s).to_owned()).collect()),
            ..Default::default()
        });
        self.redraw = true;
    }

    /// `tree.more`: パレットを `tree` で絞った状態で開く (メニューにない操作を探す)。
    fn tree_more(&mut self) {
        self.close_palette();
        self.menu = None;
        self.help = None;
        self.palette = Some(crate::palette::PaletteState {
            query: crate::field::Field::new("", "tree".into()),
            ..Default::default()
        });
        self.redraw = true;
    }

    /// `tree.duplicate`: 同じフォルダに「名前 (2).拡張子」の形で写す。あれば番号を進める。
    fn tree_duplicate(&mut self) {
        let Some(from) = self.tree_item() else {
            return;
        };
        let Some(to) = TakenNames::default().fresh(self, &from) else {
            return;
        };
        self.queue_ops(Batch::one(
            OpKind::Copy,
            FileOp::Copy {
                from,
                to: to.clone(),
            },
            Item::Copied(to),
        ));
    }

    /// `tree.copy_path`: 写す形を選ぶ枠を出す。
    fn tree_copy_path_menu(&mut self) {
        if self.tree_item().is_none() {
            return;
        }
        self.open_fixed_palette(&[
            "tree.copy_path_full",
            "tree.copy_path_relative",
            "tree.copy_name",
        ]);
    }

    /// 選んでいる行のパスをクリップボードへ写す。
    fn tree_copy_path(&mut self, form: PathForm) {
        let targets = self.tree_targets();
        if targets.is_empty() {
            return;
        }
        let text = targets
            .iter()
            .map(|p| self.path_text(p, form))
            .collect::<Vec<_>>()
            .join("\n");
        let shown = if targets.len() > 1 {
            format!(
                "{} (+{})",
                sanitize(&self.path_text(&targets[0], form)),
                targets.len() - 1
            )
        } else {
            sanitize(&text)
        };
        self.emit_ui(evo_ui::Effect::Clipboard(evo_ui::ClipboardRequest::Write(
            text,
        )));
        self.notify(Notice::info(
            Message::new("notice-tree-path-copied").arg("path", shown),
        ));
    }

    /// パスを写す形の文字列。
    fn path_text(&self, p: &Path, form: PathForm) -> String {
        match form {
            PathForm::Full => p.to_string_lossy().into_owned(),
            PathForm::Relative => self.tree_root().and_then(|r| relative(p, r)).map_or_else(
                || p.to_string_lossy().into_owned(),
                |r| r.to_string_lossy().into_owned(),
            ),
            PathForm::Name => p
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        }
    }

    /// `tree.collapse_all`: 根の下を全部閉じる。選んでいる行は根の直下の行にする。
    fn tree_collapse_all(&mut self) {
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        if t.folders.drives.is_some() {
            return;
        }
        let root = t.folders.root.clone();
        t.folders.edit().expanded.retain(|p| *p == root);
        if let Some(s) = t.selected.clone()
            && let Some(top) = s
                .ancestors()
                .find(|a| a.parent().is_some_and(|pa| same(pa, &root)))
        {
            t.selected = Some(top.to_path_buf());
        }
        t.first = 0;
        t.fix_scroll();
    }

    /// `tree.wider`、`tree.narrower`: 幅を変える (16 桁から。画面の半分までは描く側で抑える)。
    fn tree_set_width(&mut self, by: i32) {
        let cur = self.tree_width.unwrap_or(self.settings.tree_width) as i32;
        let w = (cur + by).clamp(16, 200) as u32;
        self.tree_width = Some(w);
    }

    /// 区画の一番下のキーの案内 (05 §2.7.1)。
    fn tree_hint(&self) -> String {
        let pairs: &[(&str, &str)] = if self.in_drives() {
            &[
                ("tree.open", "tree-hint-open"),
                ("tree.leave", "tree-hint-back"),
            ]
        } else {
            &[
                ("tree.context_menu", "tree-hint-menu"),
                ("tree.new_file", "tree-hint-new"),
                ("tree.rename", "tree-hint-rename"),
                ("tree.delete", "tree-hint-delete"),
            ]
        };
        pairs
            .iter()
            .filter_map(|(id, label)| {
                let keys = self.keymap.keys_for(crate::commands::Context::Tree, id);
                // Mac では F キーに Fn が要るので、F キーでないものを先に (ADR-0084)
                let key = keys
                    .iter()
                    .find(|k| !matches!(k.first.code, evo_ui::KeyCode::F(_)))
                    .or_else(|| keys.first())?;
                Some(format!("{key} {}", self.label(label)))
            })
            .collect::<Vec<_>>()
            .join("  ")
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
                marked: r.path.as_ref().is_some_and(|p| t.marks.contains(p)),
                git: match (&marks, &r.path, &r.kind) {
                    (Some(m), Some(p), TreeRowKind::Folder { .. }) => m.get(p, true),
                    (Some(m), Some(p), TreeRowKind::File { .. }) => m.get(p, false),
                    _ => None,
                },
            })
            .collect();
        let drives = t.folders.drives.is_some();
        Some(TreeModel {
            root: if drives {
                String::new()
            } else {
                sanitize(
                    &t.folders
                        .root
                        .file_name()
                        .map_or_else(|| t.folders.root.to_string_lossy(), |n| n.to_string_lossy()),
                )
            },
            drives,
            rows: view,
            first,
            total: rows.len(),
            focused: t.focused && self.input.is_none(),
            width: self.tree_width.unwrap_or(self.settings.tree_width),
            hint: if t.focused {
                self.tree_hint()
            } else {
                String::new()
            },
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

/// ツリーのキーの案内の文言 ID (v0.6.5。ADR-0084)。
pub(crate) const HINT_LABELS: &[&str] = &[
    "tree-hint-menu",
    "tree-hint-new",
    "tree-hint-rename",
    "tree-hint-delete",
    "tree-hint-open",
    "tree-hint-back",
    "tree-info-path",
    "tree-info-kind",
    "tree-info-file",
    "tree-info-folder",
    "tree-info-size",
    "tree-info-bytes",
    "tree-info-created",
    "tree-info-modified",
    "tree-info-attrs",
    "tree-info-readonly",
    "tree-info-hidden",
    "tree-info-link",
    "tree-info-offline",
    "tree-info-text",
    "tree-info-binary",
    "tree-info-git",
    "tree-info-contents",
    "tree-info-files",
    "tree-info-folders",
    "tree-info-stopped",
    "tree-compare-left",
    "tree-compare-right",
    "tree-compare-running",
    "tree-compare-differ",
    "tree-compare-left-only",
    "tree-compare-right-only",
    "tree-compare-same",
    "tree-compare-same-hidden",
];

/// パスを写す形 (`tree.copy_path`)。
#[derive(Debug, Clone, Copy)]
enum PathForm {
    /// フルパス
    Full,
    /// 根からの相対のパス
    Relative,
    /// 名前だけ
    Name,
}

/// 複製の名前。`a.txt` → `a (2).txt`、`a (2).txt` → `a (3).txt`。`taken` に当たらない最初のもの。
fn duplicate_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    // 先頭の `.` だけの名前 (`.gitignore`) は拡張子とみなさない
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    // すでに「 (N)」が付いていれば、その番号から進める
    let (base, start) = match stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) {
        Some((b, n)) if n.parse::<u32>().is_ok() => (b, n.parse::<u32>().unwrap_or(1) + 1),
        _ => (stem, 2),
    };
    let mut n = start.max(2);
    loop {
        let cand = format!("{base} ({n}){ext}");
        if !taken(&cand) {
            return cand;
        }
        n += 1;
    }
}

/// ファイルとフォルダの名前に使えるか (区切りを含むものなどは使えない)。
fn usable_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\'])
        // Windows では、ファイルの別のストリームを指してしまう
        && !(cfg!(windows) && name.contains(':'))
        && !name.chars().any(char::is_control)
}

/// フォルダごとの、使っている名前 (読んだフォルダの中身で見る。読んでいなければ、ないとみなす)。
/// 項目ごとに一覧を作り直さないよう、フォルダごとに1回だけ集める。
#[derive(Debug, Default)]
struct TakenNames(HashMap<PathBuf, HashSet<String>>);

impl TakenNames {
    fn names(&mut self, core: &Core, dir: &Path) -> &mut HashSet<String> {
        self.0.entry(dir.to_path_buf()).or_insert_with(|| {
            core.tree
                .as_ref()
                .and_then(|t| t.listing(dir))
                .map(|l| l.entries.iter().map(|e| e.name.to_lowercase()).collect())
                .unwrap_or_default()
        })
    }

    /// 同じ名前のものがあるか。
    fn has(&mut self, core: &Core, path: &Path) -> bool {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        let name = name.to_string_lossy().to_lowercase();
        self.names(core, dir).contains(&name)
    }

    /// 番号を付けて、使っていない名前にする。決めた名前は、使っている名前に足す。
    fn fresh(&mut self, core: &Core, path: &Path) -> Option<PathBuf> {
        let dir = path.parent()?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        let used = self.names(core, dir);
        let fresh = duplicate_name(&name, |n| used.contains(&n.to_lowercase()));
        used.insert(fresh.to_lowercase());
        Some(dir.join(fresh))
    }
}

/// 確認の枠に出す名前の並び (10 個まで)。
fn name_list(list: &[PathBuf]) -> String {
    let mut out = list
        .iter()
        .take(10)
        .map(|p| {
            sanitize(
                &p.file_name()
                    .map_or_else(|| p.to_string_lossy(), |n| n.to_string_lossy()),
            )
        })
        .collect::<Vec<_>>()
        .join("、");
    if list.len() > 10 {
        out.push_str(&format!(" … (+{})", list.len() - 10));
    }
    out
}

/// コピーか切り取りをしたものの、クリップボードへ書く文字。1つならパス、2つ以上なら
/// 引用符で囲んで空白で区切る。端末が貼り付けの前に確かめないように、1行で短くする。
fn clip_text(list: &[PathBuf]) -> String {
    const MAX: usize = 4000;
    if let [one] = list {
        return sanitize(&one.to_string_lossy());
    }
    let mut out = String::new();
    for p in list {
        let item = format!("\"{}\"", sanitize(&p.to_string_lossy()));
        if out.len() + item.len() > MAX {
            out.push_str(" …");
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&item);
    }
    out
}

#[cfg(test)]
mod filer_tests {
    use super::duplicate_name;

    #[test]
    fn duplicate_names() {
        assert_eq!(duplicate_name("a.txt", |_| false), "a (2).txt");
        assert_eq!(duplicate_name("a (2).txt", |_| false), "a (3).txt");
        assert_eq!(duplicate_name("a.txt", |n| n == "a (2).txt"), "a (3).txt");
        assert_eq!(duplicate_name(".gitignore", |_| false), ".gitignore (2)");
        assert_eq!(duplicate_name("folder", |_| false), "folder (2)");
        assert_eq!(duplicate_name("x.tar.gz", |_| false), "x.tar (2).gz");
    }
}

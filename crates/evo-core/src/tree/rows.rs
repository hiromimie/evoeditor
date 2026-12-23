//! ツリーの中身と、そこから作る行の写し (05 §2.7、ADR-0090)。
//!
//! 行はキーを1つ押すたびに何度も要るので、中身が変わるまで作ったものを使う。中身を変える
//! 入り口は `Folders::edit` だけにして、写しの消し忘れをなくす。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use evo_ui::{DriveKind, TreeRowKind};

use crate::jobs::DirListing;
use crate::paths::within;
use crate::sanitize::sanitize;

/// フォルダの中身の状態。
#[derive(Debug, Clone)]
pub(super) enum DirState {
    /// 読んでいる (前の中身があれば出しておく)
    Loading(Option<DirListing>),
    /// 読めた
    Loaded(DirListing),
    /// 読めなかった (理由)
    Failed(String),
}

/// ドライブの一覧の1件。
#[derive(Debug, Clone)]
pub(super) struct Drive {
    pub(super) root: PathBuf,
    pub(super) kind: DriveKind,
    /// `None` はまだ読んでいない。`Some(None)` は中身がない
    pub(super) label: Option<Option<String>>,
}

/// ドライブの一覧 (ツリーの区画に出す。05 §2.7)。
#[derive(Debug, Clone)]
pub(super) struct Drives {
    /// `None` は読んでいる
    pub(super) items: Option<Vec<Drive>>,
    /// 一覧を出す前の根 (そのドライブを選ぶ)
    pub(super) from: PathBuf,
    /// よく使うフォルダ (偽) と最近のフォルダ (真)。ドライブの下に出す (v0.6.5)
    pub(super) places: Vec<(PathBuf, bool)>,
}

/// 1つの行 (計算したもの)。
#[derive(Debug)]
pub(super) struct Row {
    pub(super) depth: u32,
    pub(super) path: Option<PathBuf>,
    pub(super) name: String,
    pub(super) kind: TreeRowKind,
}

/// ツリーの中身。変えるときは `Folders::edit` を通す。
#[derive(Debug, Clone)]
pub(super) struct FolderData {
    /// 根
    pub(super) root: PathBuf,
    /// フォルダの中身
    pub(super) dirs: BTreeMap<PathBuf, DirState>,
    /// 展開しているフォルダ (根を含む)
    pub(super) expanded: BTreeSet<PathBuf>,
    /// ドライブの一覧を出している
    pub(super) drives: Option<Drives>,
}

/// ツリーの中身と、そこから作ったものの写し。
#[derive(Debug, Clone)]
pub(super) struct Folders {
    data: FolderData,
    rows: OnceLock<Arc<Vec<Row>>>,
    watched: OnceLock<Arc<Vec<PathBuf>>>,
}

impl std::ops::Deref for Folders {
    type Target = FolderData;

    fn deref(&self) -> &FolderData {
        &self.data
    }
}

impl Folders {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            data: FolderData {
                expanded: BTreeSet::from([root.clone()]),
                root,
                dirs: BTreeMap::new(),
                drives: None,
            },
            rows: OnceLock::new(),
            watched: OnceLock::new(),
        }
    }

    /// 中身を変える。作ってあった行は捨てる。
    pub(super) fn edit(&mut self) -> &mut FolderData {
        self.rows = OnceLock::new();
        self.watched = OnceLock::new();
        &mut self.data
    }

    /// 見える行 (根の直下から)。
    pub(super) fn rows(&self) -> Arc<Vec<Row>> {
        self.rows.get_or_init(|| Arc::new(self.data.rows())).clone()
    }

    /// 展開しているフォルダのうち、根からたどれるもの (監視する)。
    pub(super) fn watched(&self) -> Arc<Vec<PathBuf>> {
        self.watched
            .get_or_init(|| Arc::new(self.data.watched()))
            .clone()
    }
}

impl FolderData {
    pub(super) fn listing(&self, dir: &Path) -> Option<&DirListing> {
        match self.dirs.get(dir)? {
            DirState::Loading(l) => l.as_ref(),
            DirState::Loaded(l) => Some(l),
            DirState::Failed(_) => None,
        }
    }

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
                .chain(d.places.iter().map(|(p, recent)| Row {
                    depth: 0,
                    path: Some(p.clone()),
                    name: sanitize(&p.to_string_lossy()),
                    kind: TreeRowKind::Place { recent: *recent },
                }))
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

    fn watched(&self) -> Vec<PathBuf> {
        if self.drives.is_some() {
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

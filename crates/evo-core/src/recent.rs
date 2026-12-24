//! 閉じたタブ、最近のファイル、すべて保存 (04 §8.8、v0.6.9。ADR-0088)。

use std::path::{MAIN_SEPARATOR, PathBuf};

use evo_ui::{Message, PaletteItem, ViewId};

use crate::core::{AfterSave, Core, Env};
use crate::encoding::TextEncoding;
use crate::files::OpenRequest;
use crate::fold::{fold, fuzzy_match};
use crate::jobs::{DocId, ServiceEffect};
use crate::paths::same;
use crate::picks::Pick;
use crate::sanitize::sanitize;
use crate::session::SessionTab;

/// 覚えておく閉じたタブの数。
const CLOSED_MAX: usize = 20;

/// 閉じたタブと最近のファイル。
#[derive(Debug, Default)]
pub(crate) struct RecentState {
    /// 閉じたタブ (古い順)
    closed: Vec<SessionTab>,
    /// 最近のファイル (新しい順。前の起動の分を含む)
    files: Vec<PathBuf>,
    /// この起動の間に開いたファイル (新しい順。終了のときに書く)
    opened: Vec<PathBuf>,
    /// なくなっていたので外したファイル
    gone: Vec<PathBuf>,
    /// 一覧から開いている文書
    opening: Option<DocId>,
}

/// すべて保存の途中。
#[derive(Debug, Clone, Copy)]
pub(crate) struct SaveAll {
    /// 残りの保存
    left: usize,
    /// 保存できた数
    saved: usize,
    /// 保存しなかった数
    skipped: usize,
}

fn put_first(list: &mut Vec<PathBuf>, path: PathBuf, max: usize) {
    list.retain(|p| !same(p, &path));
    list.insert(0, path);
    list.truncate(max);
}

impl Core {
    /// 前の起動までの最近のファイルを渡す (起動のとき。evo-app が読む)。
    pub fn set_recent_files(&mut self, files: Vec<PathBuf>) {
        self.recent.files = files;
    }

    /// 最近のファイル (新しい順)。
    pub fn recent_files(&self) -> &[PathBuf] {
        &self.recent.files
    }

    /// 開いた文書を最近のファイルに入れる。
    pub(crate) fn remember_recent(&mut self, doc: DocId) {
        if self.recent.opening == Some(doc) {
            self.recent.opening = None;
        }
        let max = self.settings.session_recent_files;
        let Some(path) = self
            .docs
            .get(&doc)
            .filter(|d| max > 0 && d.is_normal())
            .and_then(|d| d.path.clone())
        else {
            return;
        };
        self.recent.gone.retain(|p| !same(p, &path));
        put_first(&mut self.recent.files, path.clone(), max);
        put_first(&mut self.recent.opened, path, max);
    }

    /// 残す数の設定が変わった (06 §6.5)。
    pub(crate) fn limit_recent_files(&mut self) {
        let max = self.settings.session_recent_files;
        self.recent.files.truncate(max);
        self.recent.opened.truncate(max);
    }

    /// 終了のとき、最近のファイルを書く。
    pub(crate) fn save_recent_files(&mut self) {
        let e = ServiceEffect::SaveRecentFiles {
            opened: self.recent.opened.clone(),
            gone: self.recent.gone.clone(),
            limit: self.settings.session_recent_files,
        };
        self.emit(e);
    }

    /// `file.recent`。
    pub(crate) fn pick_recent(&mut self) {
        if self.recent_ranked("").is_empty() {
            self.info("notice-no-recent-files");
            return;
        }
        self.open_pick(Pick::Recent, 0);
    }

    /// 絞り込んだ最近のファイルと、名前の中で一致した文字。今前に出ているファイルは後ろに置く。
    fn recent_ranked(&self, query: &str) -> Vec<(PathBuf, Vec<usize>)> {
        let q: Vec<char> = fold(query.trim()).chars().filter(|c| *c != ' ').collect();
        let cur = self.main().path.clone();
        let mut found: Vec<(u32, bool, usize, Vec<usize>)> = self
            .recent
            .files
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let here = cur.as_deref().is_some_and(|c| same(c, p));
                if q.is_empty() {
                    return Some((0, here, i, Vec::new()));
                }
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                fuzzy_match(&q, &name)
                    .map(|(score, m)| (score, here, i, m))
                    .or_else(|| {
                        fuzzy_match(&q, &p.to_string_lossy())
                            .map(|(score, _)| (score + 1000, here, i, Vec::new()))
                    })
            })
            .collect();
        found.sort_by_key(|(score, here, i, _)| (*here, *score, *i));
        found
            .into_iter()
            .map(|(_, _, i, m)| (self.recent.files[i].clone(), m))
            .collect()
    }

    /// パレットの枠に渡す候補。
    pub(crate) fn recent_items(&self, query: &str) -> Vec<PaletteItem> {
        self.recent_ranked(query)
            .into_iter()
            .map(|(p, matched)| {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                let folder = p.parent().map(|d| d.to_string_lossy()).unwrap_or_default();
                let sep = if folder.is_empty() || folder.ends_with(MAIN_SEPARATOR) {
                    String::new()
                } else {
                    MAIN_SEPARATOR.to_string()
                };
                PaletteItem {
                    command: "file.open".into(),
                    label: Message::new("finder-item").arg("name", sanitize(&name)),
                    category: Message::new("finder-folder")
                        .arg("folder", sanitize(&format!("{folder}{sep}"))),
                    key: None,
                    matched,
                    enabled: true,
                }
            })
            .collect()
    }

    /// 選んだ最近のファイルを開く。
    pub(crate) fn recent_accept(&mut self, query: &str, selected: usize, env: &Env<'_>) {
        let ranked = self.recent_ranked(query);
        let Some((path, _)) = ranked.get(selected.min(ranked.len().saturating_sub(1))) else {
            return;
        };
        self.tree_unfocus();
        self.nav_push();
        self.request_open(path.clone(), None, false, env);
        if self.main().is_loading() {
            self.recent.opening = Some(self.main_id());
        }
    }

    /// 開こうとした最近のファイルがなくなっていた。知らせて一覧から外し、タブを閉じる。
    /// 一覧から開いたのでなければ偽。
    pub(crate) fn recent_missing(&mut self) -> bool {
        let id = self.main_id();
        if self.recent.opening != Some(id) {
            return false;
        }
        self.recent.opening = None;
        let Some(path) = self.main_mut().path.take() else {
            return false;
        };
        self.recent.files.retain(|p| !same(p, &path));
        self.recent.opened.retain(|p| !same(p, &path));
        self.notice_info(
            Message::new("notice-recent-missing").arg("path", sanitize(&path.to_string_lossy())),
        );
        self.recent.gone.push(path);
        self.main_mut().state = crate::document::DocState::Ready;
        let views: Vec<ViewId> = self
            .views
            .values()
            .filter(|v| v.doc == id)
            .map(|v| v.id)
            .collect();
        self.target = None;
        for v in views {
            self.close_view(v);
        }
        true
    }

    // ---- 閉じたタブ ----

    /// 閉じるビューを覚える (場所のあるファイルだけ)。
    pub(crate) fn remember_closed(&mut self, vid: ViewId) {
        let Some(tab) = self.snapshot_tab(vid) else {
            return;
        };
        self.recent.closed.retain(|t| !same(&t.path, &tab.path));
        self.recent.closed.push(tab);
        if self.recent.closed.len() > CLOSED_MAX {
            self.recent.closed.remove(0);
        }
    }

    /// `tab.reopen_closed`。
    pub(crate) fn reopen_closed(&mut self, env: &Env<'_>) {
        let Some(t) = self.recent.closed.pop() else {
            self.info("notice-no-closed-tab");
            return;
        };
        self.tree_unfocus();
        self.open_request(
            OpenRequest {
                mode: Default::default(),
                path: t.path.clone(),
                encoding: t.encoding.as_deref().and_then(TextEncoding::from_label),
                background: false,
                goto: None,
            },
            env,
        );
        // すでに開いていたタブを前に出しただけなら、位置は変えない
        if !self.main().is_loading() || self.main().path.as_ref() != Some(&t.path) {
            return;
        }
        let v = self.cur_view_mut();
        v.wrap = t.wrap;
        v.show_whitespace = t.whitespace;
        let d = self.main_mut();
        d.pending_goto = Some((t.line, t.column));
        d.pending_top = Some(t.top);
    }

    // ---- すべて保存 ----

    /// `file.save_all`。名前のない文書と保存できない文書は残し、数を知らせる。
    pub(crate) fn save_all(&mut self, env: &Env<'_>) {
        let changed: Vec<DocId> = self
            .docs
            .values()
            .filter(|d| d.is_normal() && d.is_modified() && !d.is_loading())
            .map(|d| d.id)
            .collect();
        let (now, skipped): (Vec<DocId>, Vec<DocId>) = changed.into_iter().partition(|id| {
            let d = &self.docs[id];
            d.path.is_some() && d.read_only.as_ref().is_none_or(|r| r.allows_save())
        });
        let run = SaveAll {
            left: now.len(),
            saved: 0,
            skipped: skipped.len(),
        };
        if now.is_empty() {
            if skipped.is_empty() {
                self.info("notice-save-all-none");
            } else {
                self.save_all_report(run);
            }
            return;
        }
        self.save_all = Some(run);
        for id in now {
            self.with_doc(id, |c| c.cmd_save(Some(AfterSave::All), env));
        }
    }

    /// すべて保存の1つが終わった。最後なら知らせる。すべて保存の途中でなければ偽。
    pub(crate) fn save_all_step(&mut self, ok: bool) -> bool {
        let Some(mut s) = self.save_all else {
            return false;
        };
        s.left = s.left.saturating_sub(1);
        if ok {
            s.saved += 1;
        } else {
            s.skipped += 1;
        }
        self.save_all = (s.left > 0).then_some(s);
        if s.left == 0 {
            self.save_all_report(s);
        }
        true
    }

    fn save_all_report(&mut self, s: SaveAll) {
        if s.skipped == 0 {
            self.notice_info(Message::new("notice-saved-all").arg("count", s.saved as u64));
        } else {
            self.warn(
                Message::new("notice-saved-all-skipped")
                    .arg("count", s.saved as u64)
                    .arg("skipped", s.skipped as u64),
            );
        }
    }

    /// `file.choose_encoding`。開き直すか、保存の文字コードを変えるかを選ぶ (状態表示を押したとき)。
    pub(crate) fn pick_encoding(&mut self) {
        self.close_palette();
        self.menu = None;
        self.help = None;
        self.palette = Some(crate::palette::PaletteState {
            fixed: Some(vec![
                "file.reopen_with_encoding".into(),
                "file.set_save_encoding".into(),
            ]),
            ..Default::default()
        });
        self.redraw = true;
    }
}

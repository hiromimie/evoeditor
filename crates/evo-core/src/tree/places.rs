//! ツリーの情報と行き来 (v0.6.7。05 §2.7.1、ADR-0084)。
//!
//! OS のファイラーで示す、既定のアプリで開く、ファイルの情報、並べ替え、
//! 根の戻る・進む、よく使うフォルダと最近のフォルダ。

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use evo_ui::Message;

use super::{TreeConfirm, TreeJob};
use crate::core::{Core, JobPurpose};
use crate::jobs::{FileInfo, JobKind, TreeEntry};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState};

/// 根の戻る・進むの記録の上限。
pub(crate) const HISTORY_MAX: usize = 50;
/// 最近のフォルダの上限。
const RECENT_MAX: usize = 10;

/// `tree.sort` の枠に出す項目。
pub(crate) const SORT_MENU: &[&str] = &[
    "tree.sort_name",
    "tree.sort_kind",
    "tree.sort_modified",
    "tree.sort_size",
    "tree.sort_reverse",
];

/// 並べる鍵。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortKey {
    /// 名前 (数の並びは数の大きさで)
    Name,
    /// 種類 (拡張子)
    Kind,
    /// 変えた日時
    Modified,
    /// 大きさ
    Size,
}

/// 並べ方。フォルダはいつも先。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TreeSort {
    pub key: SortKey,
    pub desc: bool,
}

impl TreeSort {
    /// 設定の値 (`name`、`size-desc` など) から。分からなければ名前の順。
    pub(crate) fn parse(v: &str) -> Self {
        let (k, desc) = match v.strip_suffix("-desc") {
            Some(k) => (k, true),
            None => (v, false),
        };
        let key = match k {
            "kind" => SortKey::Kind,
            "modified" => SortKey::Modified,
            "size" => SortKey::Size,
            _ => SortKey::Name,
        };
        Self { key, desc }
    }

    /// 設定とセッションに書く形。
    pub(crate) fn as_setting(self) -> String {
        let k = match self.key {
            SortKey::Name => "name",
            SortKey::Kind => "kind",
            SortKey::Modified => "modified",
            SortKey::Size => "size",
        };
        if self.desc {
            format!("{k}-desc")
        } else {
            k.to_string()
        }
    }

    /// 大きさと変えた日時を読む必要があるか。
    pub(crate) fn needs_meta(self) -> bool {
        matches!(self.key, SortKey::Modified | SortKey::Size)
    }

    /// 並べる (フォルダが先。同じ値なら名前の順)。
    pub(crate) fn apply(self, entries: &mut [TreeEntry]) {
        let name = |a: &TreeEntry, b: &TreeEntry| evo_workspace_name_cmp(&a.name, &b.name);
        entries.sort_by(|a, b| {
            let by = match self.key {
                SortKey::Name => name(a, b),
                SortKey::Kind => ext(&a.name).cmp(&ext(&b.name)).then_with(|| name(a, b)),
                SortKey::Modified => a.modified.cmp(&b.modified).then_with(|| name(a, b)),
                SortKey::Size => a.size.cmp(&b.size).then_with(|| name(a, b)),
            };
            b.is_dir
                .cmp(&a.is_dir)
                .then(if self.desc { by.reverse() } else { by })
        });
    }
}

/// 拡張子 (小文字)。名前が `.` で始まるだけのものは拡張子なし。
fn ext(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// 名前の順 (大文字と小文字を区別せず、数の並びは数の大きさで比べる)。
fn evo_workspace_name_cmp(a: &str, b: &str) -> Ordering {
    crate::paths::natural_cmp(a, b)
}

impl Core {
    /// 登録したフォルダと最近のフォルダ (起動のときにシェルが `bookmarks.toml` から渡す)。
    pub fn set_places(&mut self, bookmarks: Vec<PathBuf>, recent: Vec<PathBuf>) {
        self.filer.places = bookmarks;
        self.filer.recent = recent;
        self.filer.recent.truncate(RECENT_MAX);
    }

    /// 画面のある環境か (OS のファイラーやアプリを出せるか。シェルが起動のときに渡す)。
    pub fn set_desktop(&mut self, on: bool) {
        self.filer.desktop = on;
    }

    /// 設定 `tree.sort` の並べ方。
    pub(crate) fn settings_sort(&self) -> TreeSort {
        TreeSort::parse(&self.settings.tree_sort)
    }

    /// 今の並べ方 (セッションに残す。名前以外のときだけ)。
    pub(crate) fn tree_sort_session(&self) -> Option<String> {
        self.filer.sort.map(TreeSort::as_setting)
    }

    /// セッションから並べ方を戻す。
    pub(crate) fn restore_tree_sort(&mut self, v: Option<&str>) {
        if let Some(v) = v.filter(|v| crate::settings::valid_tree_sort(v)) {
            self.filer.sort = Some(TreeSort::parse(v));
        }
    }

    // ---- OS のファイラー、既定のアプリ ----

    /// `tree.reveal_in_os` (真)、`tree.open_with_default` (偽)。
    pub(crate) fn tree_os_open(&mut self, reveal: bool) {
        if !self.filer.desktop {
            self.info("notice-tree-no-desktop");
            return;
        }
        let Some((path, is_dir)) = self.tree_selected() else {
            return;
        };
        if !reveal && is_dir {
            // フォルダを既定のアプリで開く = OS のファイラーで開く
            self.emit(crate::jobs::ServiceEffect::OpenPath {
                path,
                reveal: false,
            });
            return;
        }
        if !reveal && is_launchable_name(&path) {
            self.info("notice-tree-no-launch");
            return;
        }
        self.emit(crate::jobs::ServiceEffect::OpenPath { path, reveal });
    }

    // ---- 情報 ----

    /// `tree.info`。裏のジョブで読み、フォルダは数えている間「やめる」を出す。
    pub(crate) fn tree_info(&mut self) {
        let Some((path, is_dir)) = self.tree_selected() else {
            return;
        };
        self.tree_info_stop();
        let doc = self.main_id();
        let id = self.start_job(
            doc,
            JobKind::FileInfo(path.clone()),
            JobPurpose::Tree(TreeJob::Info(path.clone())),
        );
        self.filer.info = Some(id);
        if is_dir {
            self.push_confirm(ConfirmState::new(
                Message::new("confirm-tree-info-counting")
                    .arg("name", sanitize(&path.to_string_lossy())),
                vec![(
                    "choice-tree-info-stop",
                    ConfirmAction::Tree(Box::new(TreeConfirm::StopInfo)),
                )],
            ));
        }
    }

    /// 数えるのをやめる (結果は捨てる)。
    pub(crate) fn tree_info_stop(&mut self) {
        if let Some(id) = self.filer.info.take() {
            self.cancel_job(id);
        }
        self.confirms
            .retain(|c| c.message.id != "confirm-tree-info-counting");
        self.redraw = true;
    }

    /// 情報が来た。
    pub(crate) fn tree_info_done(&mut self, path: &Path, r: Result<Box<FileInfo>, String>) {
        self.filer.info = None;
        self.confirms
            .retain(|c| c.message.id != "confirm-tree-info-counting");
        let info = match r {
            Ok(i) => i,
            Err(e) => {
                self.notify(evo_ui::Notice::error(
                    Message::new("notice-tree-info-failed")
                        .arg("name", sanitize(&path.to_string_lossy()))
                        .arg("reason", sanitize(&e)),
                ));
                return;
            }
        };
        let lines = self.info_lines(path, &info);
        let name = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy());
        self.push_confirm(
            ConfirmState::new(
                Message::new("confirm-tree-info").arg("name", sanitize(&name)),
                vec![("choice-close", ConfirmAction::Cancel)],
            )
            .details(lines),
        );
    }

    /// 情報の枠の行。
    fn info_lines(&self, path: &Path, i: &FileInfo) -> Vec<String> {
        let l = |id: &str| self.label(id);
        let mut out = vec![format!(
            "{}: {}",
            l("tree-info-path"),
            sanitize(&path.to_string_lossy())
        )];
        out.push(format!(
            "{}: {}",
            l("tree-info-kind"),
            if i.is_dir {
                l("tree-info-folder")
            } else {
                let e = ext(&path.file_name().unwrap_or_default().to_string_lossy());
                if e.is_empty() {
                    l("tree-info-file")
                } else {
                    format!("{} (.{})", l("tree-info-file"), sanitize(&e))
                }
            }
        ));
        let mut size = format!(
            "{}: {} {} ({})",
            l("tree-info-size"),
            group(i.size),
            l("tree-info-bytes"),
            human(i.size)
        );
        if let Some((files, dirs)) = i.counts {
            size.push_str(&format!(
                "  {}: {} {} / {} {}",
                l("tree-info-contents"),
                l("tree-info-files"),
                group(files),
                l("tree-info-folders"),
                group(dirs)
            ));
            if i.stopped {
                size.push_str(&format!(" ({})", l("tree-info-stopped")));
            }
        }
        out.push(size);
        if let Some(t) = i.created {
            out.push(format!(
                "{}: {}",
                l("tree-info-created"),
                format_time(t, i.offset)
            ));
        }
        if let Some(t) = i.modified {
            out.push(format!(
                "{}: {}",
                l("tree-info-modified"),
                format_time(t, i.offset)
            ));
        }
        let mut attrs = Vec::new();
        if i.readonly {
            attrs.push(l("tree-info-readonly"));
        }
        if i.hidden {
            attrs.push(l("tree-info-hidden"));
        }
        if i.offline {
            attrs.push(l("tree-info-offline"));
        }
        if let Some(to) = &i.link {
            attrs.push(format!(
                "{} → {}",
                l("tree-info-link"),
                sanitize(&to.to_string_lossy())
            ));
        }
        if !attrs.is_empty() {
            out.push(format!("{}: {}", l("tree-info-attrs"), attrs.join(" / ")));
        }
        if !i.is_dir && !i.offline {
            out.push(match &i.text {
                Some((enc, nl)) if nl.is_empty() => format!("{}: {enc}", l("tree-info-text")),
                Some((enc, nl)) => format!("{}: {enc}  {nl}", l("tree-info-text")),
                None => format!("{}: {}", l("tree-info-text"), l("tree-info-binary")),
            });
        }
        if let Some(git) = self.git_letter(path) {
            out.push(format!("{}: {git}", l("tree-info-git")));
        }
        out
    }

    /// Git の状態の1文字 (ステージした分と、していない分)。
    fn git_letter(&self, path: &Path) -> Option<String> {
        let info = self.git.info.as_ref()?;
        let find = |list: &[crate::jobs::GitChange]| {
            list.iter()
                .find(|c| c.path == path)
                .map(|c| crate::git::kind_letter(c.kind))
        };
        let s = find(&info.staged);
        let u = find(&info.unstaged);
        if s.is_none() && u.is_none() {
            return None;
        }
        Some(
            format!("{}{}", s.unwrap_or(' '), u.unwrap_or(' '))
                .trim()
                .to_string(),
        )
    }

    // ---- 並べ替え ----

    /// 鍵を選ぶ。同じ鍵なら向きはそのまま。
    pub(crate) fn tree_set_sort(&mut self, key: SortKey) {
        let cur = self.filer.sort.unwrap_or_else(|| self.settings_sort());
        let desc = if cur.key == key { cur.desc } else { false };
        self.change_sort(TreeSort { key, desc });
    }

    /// 昇順と降順を入れ替える。
    pub(crate) fn tree_sort_reverse(&mut self) {
        let cur = self.filer.sort.unwrap_or_else(|| self.settings_sort());
        self.change_sort(TreeSort {
            key: cur.key,
            desc: !cur.desc,
        });
    }

    fn change_sort(&mut self, sort: TreeSort) {
        self.filer.sort = Some(sort);
        self.redraw = true;
        let Some(t) = self.tree.as_mut() else {
            return;
        };
        // 大きさと日時が要るのにまだ読んでいなければ、読み直す
        let missing = sort.needs_meta()
            && t.dirs.values().any(|d| match d {
                super::DirState::Loaded(l) => l
                    .entries
                    .iter()
                    .any(|e| e.modified.is_none() && e.size.is_none()),
                _ => false,
            });
        for d in t.dirs.values_mut() {
            if let super::DirState::Loaded(l) = d {
                sort.apply(&mut l.entries);
            }
        }
        t.fix_scroll();
        if missing {
            self.tree_reload_all();
        }
        self.info(match (sort.key, sort.desc) {
            (SortKey::Name, false) => "notice-tree-sort-name",
            (SortKey::Name, true) => "notice-tree-sort-name-desc",
            (SortKey::Kind, false) => "notice-tree-sort-kind",
            (SortKey::Kind, true) => "notice-tree-sort-kind-desc",
            (SortKey::Modified, false) => "notice-tree-sort-modified",
            (SortKey::Modified, true) => "notice-tree-sort-modified-desc",
            (SortKey::Size, false) => "notice-tree-sort-size",
            (SortKey::Size, true) => "notice-tree-sort-size-desc",
        });
    }

    // ---- 根の戻る・進む ----

    /// `tree.back`。
    pub(crate) fn tree_back(&mut self) {
        let Some(cur) = self.tree_root().map(Path::to_path_buf) else {
            return;
        };
        let Some(to) = self.filer.back.pop() else {
            self.info("notice-tree-no-back");
            return;
        };
        self.filer.forward.push(cur.clone());
        self.goto_root(to, Some(cur));
    }

    /// `tree.forward`。
    pub(crate) fn tree_forward(&mut self) {
        let Some(cur) = self.tree_root().map(Path::to_path_buf) else {
            return;
        };
        let Some(to) = self.filer.forward.pop() else {
            self.info("notice-tree-no-forward");
            return;
        };
        self.filer.back.push(cur);
        self.goto_root(to, None);
    }

    /// 出し方とフォーカスを保って根を変える。`select` は選ぶ行。
    fn goto_root(&mut self, to: PathBuf, select: Option<PathBuf>) {
        let (shown, focused) = self
            .tree
            .as_ref()
            .map_or((true, true), |t| (t.shown, t.focused));
        self.open_root(to);
        if let Some(t) = self.tree.as_mut() {
            t.shown = shown;
            t.focused = focused;
            if let Some(s) = select {
                t.selected = Some(s);
                t.fix_scroll();
            }
        }
    }

    // ---- よく使うフォルダと最近のフォルダ ----

    /// 根にしたフォルダを最近のフォルダの先頭に置く。
    pub(crate) fn record_recent(&mut self, path: &Path) {
        if self.filer.recent.first().is_some_and(|p| p == path) {
            return;
        }
        self.filer.recent.retain(|p| p != path);
        self.filer.recent.insert(0, path.to_path_buf());
        self.filer.recent.truncate(RECENT_MAX);
        self.write_places();
    }

    /// ドライブの一覧の下に出す行 (登録したもの、最近のもの。重なりは登録を先に)。
    pub(crate) fn place_rows(&self) -> Vec<(PathBuf, bool)> {
        let mut out: Vec<(PathBuf, bool)> = self
            .filer
            .places
            .iter()
            .map(|p| (p.clone(), false))
            .collect();
        for r in &self.filer.recent {
            if !out.iter().any(|(p, _)| p == r) {
                out.push((r.clone(), true));
            }
        }
        out
    }

    /// `tree.bookmarks`: ドライブの一覧を出し、よく使うフォルダの最初の行を選ぶ。
    pub(crate) fn tree_bookmarks(&mut self) {
        self.tree_show_drives();
        let first = self.place_rows().into_iter().next().map(|(p, _)| p);
        if let Some(t) = self.tree.as_mut()
            && let Some(p) = first
        {
            t.selected = Some(p);
            t.fix_scroll();
        }
    }

    /// `tree.add_bookmark`: 選んでいるフォルダ (ファイルならその親) を登録する。
    pub(crate) fn tree_add_bookmark(&mut self) {
        let dir = if self.in_drives() {
            self.tree_selected().map(|(p, _)| p)
        } else {
            self.tree_target_dir()
        };
        let Some(dir) = dir else {
            return;
        };
        if self.filer.places.contains(&dir) {
            self.info("notice-tree-bookmark-exists");
            return;
        }
        self.filer.places.push(dir.clone());
        self.write_places();
        self.refresh_places();
        self.notify(evo_ui::Notice::info(
            Message::new("notice-tree-bookmark-added")
                .arg("name", sanitize(&dir.to_string_lossy())),
        ));
    }

    /// `tree.remove_bookmark`: 選んでいる行 (ドライブの一覧) か、選んでいるフォルダを外す。
    pub(crate) fn tree_remove_bookmark(&mut self) {
        let dir = if self.in_drives() {
            self.tree_selected().map(|(p, _)| p)
        } else {
            self.tree_target_dir()
        };
        let Some(dir) = dir else {
            return;
        };
        let before = (self.filer.places.len(), self.filer.recent.len());
        self.filer.places.retain(|p| p != &dir);
        if self.in_drives() {
            // 一覧の中では、最近のフォルダからも外せる
            self.filer.recent.retain(|p| p != &dir);
        }
        if before == (self.filer.places.len(), self.filer.recent.len()) {
            self.info("notice-tree-bookmark-none");
            return;
        }
        self.write_places();
        self.refresh_places();
        self.notify(evo_ui::Notice::info(
            Message::new("notice-tree-bookmark-removed")
                .arg("name", sanitize(&dir.to_string_lossy())),
        ));
    }

    /// ドライブの一覧を出していれば、その下の行を作り直す。
    fn refresh_places(&mut self) {
        let rows = self.place_rows();
        if let Some(d) = self.tree.as_mut().and_then(|t| t.drives.as_mut()) {
            d.places = rows;
        }
        if let Some(t) = self.tree.as_mut() {
            t.fix_scroll();
        }
        self.redraw = true;
    }

    /// `bookmarks.toml` を書く (設定のフォルダがあるときだけ)。
    fn write_places(&mut self) {
        if self.config_dir.is_none() {
            return;
        }
        let doc = self.main_id();
        self.start_job(
            doc,
            JobKind::WriteBookmarks {
                bookmarks: self.filer.places.clone(),
                recent: self.filer.recent.clone(),
            },
            JobPurpose::Tree(TreeJob::Places),
        );
    }
}

/// 開かずに断る名前か (シェルの側でも確かめる。06 §6.3)。
fn is_launchable_name(path: &Path) -> bool {
    const LIST: &[&str] = &[
        "exe",
        "com",
        "bat",
        "cmd",
        "ps1",
        "psm1",
        "vbs",
        "vbe",
        "js",
        "jse",
        "wsf",
        "wsh",
        "msi",
        "msp",
        "msc",
        "scr",
        "cpl",
        "lnk",
        "url",
        "hta",
        "jar",
        "reg",
        "pif",
        "application",
        "appref-ms",
        "sh",
        "command",
        "desktop",
        "app",
        "appimage",
        "run",
    ];
    let e = ext(&path.file_name().unwrap_or_default().to_string_lossy());
    !e.is_empty() && LIST.contains(&e.as_str())
}

/// 3桁ごとに `,` を入れる。
fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 人が読む大きさ (1024 ごと)。
fn human(n: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

/// UNIX 時刻の秒を地方時の `YYYY-MM-DD HH:MM:SS` に。
fn format_time(secs: i64, offset: i64) -> String {
    let t = secs + offset;
    let days = t.div_euclid(86_400);
    let rem = t.rem_euclid(86_400);
    // 1970-01-01 からの日数を年月日に (グレゴリオ暦)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, is_dir: bool, size: u64, modified: u64) -> TreeEntry {
        TreeEntry {
            name: name.into(),
            is_dir,
            link: None,
            offline: false,
            ignored: false,
            hidden: false,
            size: Some(size),
            modified: Some(modified),
        }
    }

    fn names(v: &[TreeEntry]) -> Vec<&str> {
        v.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn sorts_with_folders_first() {
        let mut v = vec![
            e("b.txt", false, 30, 1),
            e("a.rs", false, 10, 3),
            e("z", true, 0, 0),
            e("c.md", false, 20, 2),
        ];
        TreeSort::parse("size").apply(&mut v);
        assert_eq!(names(&v), ["z", "a.rs", "c.md", "b.txt"]);
        TreeSort::parse("size-desc").apply(&mut v);
        assert_eq!(names(&v), ["z", "b.txt", "c.md", "a.rs"]);
        TreeSort::parse("kind").apply(&mut v);
        assert_eq!(names(&v), ["z", "c.md", "a.rs", "b.txt"]);
        TreeSort::parse("modified-desc").apply(&mut v);
        assert_eq!(names(&v), ["z", "a.rs", "c.md", "b.txt"]);
        assert_eq!(TreeSort::parse("bad").as_setting(), "name");
    }

    #[test]
    fn formats() {
        assert_eq!(group(1_234_567), "1,234,567");
        assert_eq!(group(12), "12");
        assert_eq!(human(1536), "1.5 KB");
        assert_eq!(format_time(0, 9 * 3600), "1970-01-01 09:00:00");
        assert_eq!(format_time(1_766_336_400, 0), "2025-12-21 17:00:00");
        assert!(is_launchable_name(Path::new("C:/x/Setup.EXE")));
        assert!(!is_launchable_name(Path::new("C:/x/readme.md")));
    }
}

//! コマンドパレット (FR-404。05 §3.2.2)。

use evo_ui::{
    ClipboardRequest, CommandRequest, Effect, Invoker, Message, PaletteItem, PaletteModel, Value,
};

use crate::commands::command_label_id;
use crate::core::{Core, Env};
use crate::field::{Field, FieldEdit};
use crate::fold::{fold, fuzzy_match};

/// パレットの状態。
#[derive(Debug, Clone, Default)]
pub(crate) struct PaletteState {
    pub(crate) query: Field,
    pub(crate) selected: usize,
    /// ファイル名で開く (05 §3.2.3) のとき、その状態
    pub(crate) finder: Option<Box<crate::finder::FinderState>>,
    /// ローカルの履歴の版を選ぶ (v0.4.8。ADR-0065) とき、その状態
    pub(crate) history: Option<Box<crate::localhistory::HistoryPick>>,
    /// ブランチを選ぶ (v0.6) とき、その状態
    pub(crate) git_pick: Option<Box<crate::gitops::GitPick>>,
    /// ツリーの文脈メニューなど、決まったコマンドだけを並べる (v0.6.5。ADR-0084)
    pub(crate) fixed: Option<Vec<String>>,
    /// 言語や知らせを選ぶ (v0.6.8) とき、その種類
    pub(crate) pick: Option<crate::picks::Pick>,
}

/// パレットに出さない名前空間 (場面専用のコマンド)。
const HIDDEN: &[&str] = &["input", "confirm", "menu", "palette", "list"];

/// PageUp と PageDown で送る候補の数 (枠に出る数より少し少なく)。
const PAGE: i32 = 10;

impl Core {
    /// 名前の文言を受け取る (フロントエンドが今の表示の言語で訳したもの)。
    pub fn set_labels(&mut self, labels: impl IntoIterator<Item = (String, String)>) {
        self.labels = labels.into_iter().collect();
    }

    /// 訳してほしい文言 ID (コマンドの名前と分類の名前)。
    pub fn label_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for s in self.registry.all() {
            ids.push(command_label_id(&s.id));
            if let Some((ns, _)) = s.id.split_once('.') {
                let c = format!("category-{ns}");
                if !ids.contains(&c) {
                    ids.push(c);
                }
            }
        }
        // Git の変更の一覧の見出し (05 §2.8)
        ids.push("git-changes-staged".into());
        ids.push("git-changes-unstaged".into());
        // v0.6 の一覧の見出し (05 §2.8.1)
        for id in [
            "git-changes-conflicts",
            "git-branches-local",
            "git-branches-remote",
            "git-stashes-heading",
            "git-commit-files",
            // v0.6.1
            "git-log-heading",
            "git-log-heading-file",
            "git-log-filtered",
            "git-log-more",
            "git-compare-heading",
            "git-blame-uncommitted",
            // v0.6.2
            "git-tags-heading",
            "git-remotes-heading",
            // v0.6.3
            "git-rewrite-pushed-detail",
            "git-reset-modes-detail",
            "git-todo-pick",
            "git-todo-reword",
            "git-todo-edit",
            "git-todo-squash",
            "git-todo-fixup",
            "git-todo-drop",
            "git-todo-heading",
            "git-todo-pushed",
            // v0.6.7
            "git-reflog-heading",
            "git-worktrees-heading",
            "git-worktree-detached",
            "git-worktree-locked",
            "git-worktree-missing",
            "git-bisect-heading",
            "git-bisect-steps",
            "git-bisect-none",
            "git-bisect-waiting",
            "git-bisect-found",
            "git-lfs-not-installed",
            "git-lfs-patterns",
            "git-lfs-files",
            "git-lfs-lock",
            "git-sparse-heading",
            "git-sparse-on",
            "git-sparse-off",
            "git-sparse-patterns",
        ] {
            ids.push(id.into());
        }
        ids.push("git-commit-guide".into());
        // ツリーのキーの案内 (v0.6.5。ADR-0084)
        for id in crate::tree::HINT_LABELS {
            ids.push((*id).into());
        }
        ids.extend(Core::git_hint_label_ids());
        ids.push("confirm-trust-detail".into());
        ids.push("language-auto".into());
        ids.push("snippet-item".into());
        ids.push("language-none".into());
        ids.extend(crate::themes::label_ids());
        for s in ["starting", "running", "stopped"] {
            ids.push(format!("lsp-state-{s}"));
        }
        ids
    }

    pub(crate) fn label(&self, id: &str) -> String {
        self.labels
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_string())
    }

    /// 今の入力で絞り込んだ候補 (よい順)。
    pub(crate) fn palette_items(&self) -> Vec<PaletteItem> {
        let Some(p) = &self.palette else {
            return Vec::new();
        };
        if p.finder.is_some() {
            return self.finder_items(p);
        }
        if p.history.is_some() {
            return self.history_items(p);
        }
        if p.git_pick.is_some() {
            return self.git_pick_items(p);
        }
        if let Some(ids) = &p.fixed {
            return self.fixed_items(ids, &p.query.text);
        }
        if let Some(pick) = p.pick {
            return self.pick_items(pick, &p.query.text);
        }
        let q: Vec<char> = fold(p.query.text.trim())
            .chars()
            .filter(|c| *c != ' ')
            .collect();
        // Git のコマンドは、リポジトリがある (または信頼すれば使える) とき、使えなくても薄く出す
        // (選ぶとわけを知らせる。ADR-0077)
        let git_dim =
            self.git.repo.is_some() || matches!(self.git.avail, crate::git::GitAvail::Restricted);
        let conditions = self.conditions();
        let mut found: Vec<(bool, u32, usize, usize, PaletteItem)> = Vec::new();
        for (index, s) in self.registry.all().iter().enumerate() {
            let ns = s.id.split_once('.').map_or("", |(n, _)| n);
            if !s.listed || HIDDEN.contains(&ns) {
                continue;
            }
            let enabled = conditions.contains(s.when);
            if !enabled && !(ns == "git" && git_dim) {
                continue;
            }
            let label = self.label(&command_label_id(&s.id));
            let by_label = fuzzy_match(&q, &label);
            let by_id = fuzzy_match(&q, &s.id).map(|(score, _)| (score + 1, Vec::new()));
            let (score, matched) = match (by_label, by_id) {
                (Some(a), Some(b)) => {
                    if a.0 <= b.0 {
                        a
                    } else {
                        b
                    }
                }
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => continue,
            };
            let recent = self
                .palette_recent
                .iter()
                .position(|r| r == &s.id)
                .unwrap_or(usize::MAX);
            found.push((
                !enabled,
                score,
                recent,
                index,
                PaletteItem {
                    command: s.id.clone(),
                    label: Message::new(command_label_id(&s.id)),
                    category: Message::new(format!("category-{ns}")),
                    key: self.display_keys(&s.id).into_iter().next(),
                    matched,
                    enabled,
                },
            ));
        }
        found.sort_by_key(|(dim, score, recent, index, _)| (*dim, *score, *recent, *index));
        found.into_iter().map(|(.., item)| item).collect()
    }

    /// 決まったコマンドの候補 (並びはそのまま。入力で絞り込む)。
    fn fixed_items(&self, ids: &[String], query: &str) -> Vec<PaletteItem> {
        let q: Vec<char> = fold(query.trim()).chars().filter(|c| *c != ' ').collect();
        ids.iter()
            .filter_map(|id| {
                let label = self.label(&command_label_id(id));
                let matched = if q.is_empty() {
                    Vec::new()
                } else {
                    fuzzy_match(&q, &label)?.1
                };
                let ns = id.split_once('.').map_or("", |(n, _)| n);
                Some(PaletteItem {
                    command: id.clone(),
                    label: Message::new(command_label_id(id)),
                    category: Message::new(format!("category-{ns}")),
                    key: self
                        .place_key(id)
                        .or_else(|| self.display_keys(id).into_iter().next()),
                    matched,
                    enabled: self.command_enabled(id),
                })
            })
            .collect()
    }

    /// 候補の数。多くなる一覧では、見せる形にせずに数える。
    fn palette_len(&self) -> usize {
        match &self.palette {
            Some(p) if p.pick == Some(crate::picks::Pick::Symbols) => {
                self.symbols_ranked(&p.query.text).len()
            }
            _ => self.palette_items().len(),
        }
    }

    /// シェルのモデルに渡すパレット。
    pub(crate) fn palette_model(&self) -> Option<PaletteModel> {
        let p = self.palette.as_ref()?;
        let items = self.palette_items();
        Some(PaletteModel {
            query: p.query.text.clone(),
            cursor: p.query.cursor,
            selection: p.query.selection(),
            preedit: self.palette_preedit().cloned(),
            selected: p.selected.min(items.len().saturating_sub(1)),
            items,
        })
    }

    /// `palette.open`。開いていれば閉じる。
    pub(crate) fn palette_open(&mut self) {
        let was_commands = self.palette.as_ref().is_some_and(|p| {
            p.finder.is_none()
                && p.history.is_none()
                && p.git_pick.is_none()
                && p.fixed.is_none()
                && p.pick.is_none()
        });
        self.close_palette();
        if !was_commands {
            self.palette = Some(PaletteState::default());
        }
        self.menu = None;
        self.help = None;
        self.redraw = true;
    }

    /// パレットのコマンド (`palette.*`)。
    pub(crate) fn palette_command(&mut self, id: &str, args: &Value, env: &Env<'_>) {
        self.redraw = true;
        // マウスで押した候補 (05 §2.13)
        if let (Some(p), Some(i)) = (
            self.palette.as_mut(),
            args.get("index").and_then(Value::as_i64),
        ) {
            p.selected = i.max(0) as usize;
        }
        match id {
            "palette.open" => self.palette_open(),
            "palette.cancel" => self.close_palette(),
            "palette.next" | "palette.previous" => {
                let n = self.palette_len();
                if let Some(p) = self.palette.as_mut()
                    && n > 0
                {
                    let cur = p.selected.min(n - 1);
                    p.selected = if id == "palette.next" {
                        (cur + 1) % n
                    } else {
                        (cur + n - 1) % n
                    };
                }
            }
            // 1画面分送る (端で止まる。05 §3.6)
            "palette.page_down" => self.palette_scroll(PAGE),
            "palette.page_up" => self.palette_scroll(-PAGE),
            "palette.accept" => {
                if self.palette.as_ref().is_some_and(|p| p.git_pick.is_some()) {
                    if let Some(p) = self.palette.take() {
                        self.git_pick_accept(p);
                    }
                    return;
                }
                if self.palette.as_ref().is_some_and(|p| p.history.is_some()) {
                    if let Some(p) = self.palette.take() {
                        self.history_accept(p);
                    }
                    return;
                }
                if self.palette.as_ref().is_some_and(|p| p.finder.is_some()) {
                    if let Some(p) = self.palette.take() {
                        self.finder_accept(p, env);
                    }
                    return;
                }
                if self.palette.as_ref().is_some_and(|p| p.pick.is_some()) {
                    if let Some(p) = self.palette.take() {
                        self.pick_accept(p, env);
                    }
                    return;
                }
                let items = self.palette_items();
                let Some(p) = self.palette.take() else {
                    return;
                };
                let Some(item) = items.get(p.selected.min(items.len().saturating_sub(1))) else {
                    return;
                };
                let cmd = item.command.clone();
                self.palette_recent.retain(|r| r != &cmd);
                self.palette_recent.insert(0, cmd.clone());
                self.command(CommandRequest::user(cmd, Invoker::Palette), env);
            }
            _ => {
                let Some(p) = self.palette.as_mut() else {
                    return;
                };
                match id.strip_prefix("palette.").and_then(|op| p.query.edit(op)) {
                    Some(FieldEdit::Changed) => p.selected = 0,
                    Some(_) => {}
                    None => self.no_handler(id),
                }
            }
        }
    }

    /// 候補の選択を `n` だけ送る (ホイール。端で止まる。05 §2.12)。
    pub(crate) fn palette_scroll(&mut self, n: i32) {
        let last = self.palette_len().saturating_sub(1);
        if let Some(p) = self.palette.as_mut() {
            let cur = p.selected.min(last) as i64;
            p.selected = (cur + i64::from(n)).clamp(0, last as i64) as usize;
            self.redraw = true;
        }
    }

    /// パレットの入力の全体を選ぶ。
    pub(crate) fn palette_select_all(&mut self) {
        if let Some(p) = self.palette.as_mut() {
            p.query.select_all();
        }
    }

    /// パレットの入力をクリップボードへ (選んでいればその部分、いなければ全体)。
    pub(crate) fn palette_copy(&mut self, cut: bool) {
        let Some(text) = self.palette.as_mut().and_then(|p| p.query.copy(cut)) else {
            return;
        };
        if cut && let Some(p) = self.palette.as_mut() {
            p.selected = 0;
        }
        self.emit_ui(Effect::Clipboard(ClipboardRequest::Write(text)));
        self.redraw = true;
    }

    /// パレットの入力欄に文字を入れる。
    pub(crate) fn palette_insert(&mut self, text: &str) {
        if let Some(p) = self.palette.as_mut() {
            p.query
                .replace(&crate::sanitize::sanitize(text).replace(['\r', '\n'], ""));
            p.selected = 0;
            self.redraw = true;
        }
    }
}

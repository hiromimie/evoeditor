//! 配色のテーマを選ぶ (05 §5.6、ADR-0089)。
//!
//! 色はフロントエンドが持つ (05 B1)。ここが知っているのは名前と、選んでいる途中かどうかだけ。

use evo_ui::{Message, Notice, PaletteItem, Value};

use crate::core::Core;
use crate::fold::{fold, fuzzy_match};
use crate::jobs::ServiceEffect;
use crate::picks::Pick;

/// 組み込みのテーマの名前 (選ぶ枠の並び順。最初が既定)。
pub const BUILTIN_THEMES: &[&str] = &[
    "default",
    "midnight",
    "forest",
    "graphite",
    "light",
    "paper",
    "mist",
    "contrast-dark",
    "contrast-light",
    "terminal",
];

/// 訳してもらう文言 ID。
pub(crate) fn label_ids() -> impl Iterator<Item = String> {
    BUILTIN_THEMES
        .iter()
        .map(|n| about_id(n))
        .chain(["theme-about-user".to_owned(), "theme-current".to_owned()])
}

fn about_id(name: &str) -> String {
    format!("theme-about-{name}")
}

impl Core {
    /// 利用者のテーマの名前を渡す (設定の場所の `themes` の下。05 §5.3)。
    pub fn set_user_themes(&mut self, names: Vec<String>) {
        self.user_themes = names;
    }

    /// 選べるテーマ (名前、説明の文言 ID)。同じ名前のファイルがある組み込みは1つにまとめる。
    fn theme_choices(&self) -> Vec<(String, String)> {
        let builtin = BUILTIN_THEMES
            .iter()
            .map(|n| ((*n).to_owned(), about_id(n)));
        let user = self
            .user_themes
            .iter()
            .filter(|n| !BUILTIN_THEMES.contains(&n.as_str()))
            .map(|n| (n.clone(), "theme-about-user".to_owned()));
        builtin.chain(user).collect()
    }

    /// 絞り込んだテーマの候補 (`theme_choices` の番号と、名前の一致した文字)。
    fn themes_ranked(&self, query: &str) -> Vec<(usize, Vec<usize>)> {
        let q: Vec<char> = fold(query.trim()).chars().filter(|c| *c != ' ').collect();
        let mut found: Vec<(u32, usize, Vec<usize>)> = self
            .theme_choices()
            .iter()
            .enumerate()
            .filter_map(|(i, (name, about))| {
                if q.is_empty() {
                    return Some((0, i, Vec::new()));
                }
                fuzzy_match(&q, name)
                    .map(|(score, m)| (score, i, m))
                    .or_else(|| {
                        fuzzy_match(&q, &self.label(about))
                            .map(|(score, _)| (score + 1, i, Vec::new()))
                    })
            })
            .collect();
        found.sort_by_key(|(score, i, _)| (*score, *i));
        found.into_iter().map(|(_, i, m)| (i, m)).collect()
    }

    /// パレットの枠に渡す候補。
    pub(crate) fn theme_items(&self, query: &str) -> Vec<PaletteItem> {
        let all = self.theme_choices();
        self.themes_ranked(query)
            .into_iter()
            .map(|(i, matched)| {
                let (name, about) = &all[i];
                PaletteItem {
                    command: "view.set_theme".into(),
                    label: Message::new("finder-item").arg("name", name.clone()),
                    category: Message::new("finder-folder")
                        .arg("folder", Message::new(about.clone())),
                    key: (*name == self.settings.theme).then(|| self.label("theme-current")),
                    matched,
                    enabled: true,
                    ..Default::default()
                }
            })
            .collect()
    }

    /// 枠で選んでいるテーマ。
    fn theme_at(&self, query: &str, selected: usize) -> Option<String> {
        let ranked = self.themes_ranked(query);
        let (i, _) = ranked.get(selected.min(ranked.len().checked_sub(1)?))?;
        self.theme_choices().into_iter().nth(*i).map(|(n, _)| n)
    }

    /// `view.set_theme`。引数がなければ選ぶ枠を出す。
    pub(crate) fn cmd_set_theme(&mut self, args: &Value) {
        if let Some(name) = args.get("theme").and_then(Value::as_str) {
            if self.theme_choices().iter().any(|(n, _)| n == name) {
                self.set_theme(name.to_owned());
            } else {
                self.notify(Notice::warning(
                    Message::new("theme-not-found").arg("theme", crate::sanitize::sanitize(name)),
                ));
            }
            return;
        }
        let at = self
            .theme_choices()
            .iter()
            .position(|(n, _)| *n == self.settings.theme)
            .unwrap_or(0);
        self.open_pick(Pick::Theme, at);
        if self.caps.colors == evo_ui::ColorDepth::Ansi16 {
            self.info("notice-theme-ansi16");
        }
    }

    /// 枠で決めたテーマを使う。
    pub(crate) fn theme_accept(&mut self, query: &str, selected: usize) {
        if let Some(name) = self.theme_at(query, selected) {
            self.set_theme(name);
        }
    }

    fn set_theme(&mut self, name: String) {
        self.settings.theme = name.clone();
        self.loaded.theme = name.clone();
        self.emit(ServiceEffect::SaveTheme(name));
        self.redraw = true;
    }

    /// 画面に出すテーマを、枠で選んでいるもの (なければ設定のもの) に合わせる。枠の閉じ方に
    /// よらず元に戻るように、出来事を処理した後に毎回見る。
    pub(crate) fn sync_theme(&mut self) {
        let want = self
            .palette
            .as_ref()
            .filter(|p| p.pick == Some(Pick::Theme))
            .and_then(|p| self.theme_at(&p.query.text, p.selected))
            .unwrap_or_else(|| self.settings.theme.clone());
        if want != self.shown_theme {
            self.shown_theme.clone_from(&want);
            self.emit(ServiceEffect::ShowTheme(want));
            self.redraw = true;
        }
    }
}

//! パレットの枠で選ぶもの: 言語と、知らせの一覧 (05 §2.12、04 §9.1。ADR-0087)。

use evo_ui::{Message, PaletteItem, Severity, Value};

use crate::core::{Core, Env};
use crate::fold::{fold, fuzzy_match};
use crate::language::LANGUAGES;
use crate::palette::PaletteState;

/// 選ぶものの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    /// 色付けの言語
    Language,
    /// 起動してからの知らせ
    Notices,
    /// 最近のファイル (v0.6.9。04 §8.8)
    Recent,
    /// 配色のテーマ (v0.6.10。05 §5.6)
    Theme,
    /// コードアクション (v0.6.14。04 §11.3.1)
    Actions,
    /// 文書のシンボル (v0.6.14)
    Symbols,
    /// プロジェクトのシンボル (v0.6.14)
    WorkspaceSymbols,
    /// タスク (v0.6.16。04 §12.1)
    Tasks,
    /// 定型文 (v0.6.17。04 §2.7)
    Snippets,
}

impl Core {
    /// 選ぶ枠を開く。`selected` は最初に選んでおく候補の番号。
    pub(crate) fn open_pick(&mut self, pick: Pick, selected: usize) {
        self.close_palette();
        self.menu = None;
        self.help = None;
        self.palette = Some(PaletteState {
            pick: Some(pick),
            selected,
            ..PaletteState::default()
        });
        self.redraw = true;
    }

    /// 言語の候補 (言語の名前の引数、画面の名前、今の言語か)。
    fn language_choices(&self) -> Vec<(&'static str, String, bool)> {
        let d = self.main();
        let fixed = d.language_fixed;
        let mut out = vec![
            ("auto", self.label("language-auto"), !fixed),
            (
                "none",
                self.label("language-none"),
                fixed && d.language.is_none(),
            ),
        ];
        out.extend(LANGUAGES.iter().map(|l| {
            let current = fixed && d.language.is_some_and(|x| x.id == l.id);
            (l.id, l.label.to_string(), current)
        }));
        out
    }

    /// `view.set_language` を引数なしで呼んだとき。
    pub(crate) fn pick_language(&mut self) {
        let at = self
            .language_choices()
            .iter()
            .position(|(_, _, current)| *current)
            .unwrap_or(0);
        self.open_pick(Pick::Language, at);
    }

    /// `view.notices`。
    pub(crate) fn pick_notices(&mut self) {
        if self.notices.is_empty() {
            self.info("notice-no-notices");
            return;
        }
        self.open_pick(Pick::Notices, 0);
    }

    /// 絞り込んだ言語の候補 (`language_choices` の番号と、一致した文字)。
    fn language_ranked(&self, query: &str) -> Vec<(usize, Vec<usize>)> {
        let q: Vec<char> = fold(query.trim()).chars().filter(|c| *c != ' ').collect();
        let mut found: Vec<(u32, usize, Vec<usize>)> = self
            .language_choices()
            .iter()
            .enumerate()
            .filter_map(|(i, (id, name, _))| {
                if q.is_empty() {
                    return Some((0, i, Vec::new()));
                }
                fuzzy_match(&q, name)
                    .map(|(score, m)| (score, i, m))
                    .or_else(|| fuzzy_match(&q, id).map(|(score, _)| (score + 1, i, Vec::new())))
            })
            .collect();
        found.sort_by_key(|(score, i, _)| (*score, *i));
        found.into_iter().map(|(_, i, m)| (i, m)).collect()
    }

    /// パレットの枠に渡す候補。知らせは訳した文をコアが持たないので、絞り込まない。
    pub(crate) fn pick_items(&self, pick: Pick, query: &str) -> Vec<PaletteItem> {
        match pick {
            Pick::Language => {
                let all = self.language_choices();
                self.language_ranked(query)
                    .into_iter()
                    .map(|(i, matched)| {
                        let (_, name, current) = &all[i];
                        let category = if *current {
                            Message::new("finder-folder")
                                .arg("folder", Message::new("language-current"))
                        } else {
                            Message::new("finder-folder").arg("folder", "")
                        };
                        PaletteItem {
                            command: "view.set_language".into(),
                            label: Message::new("finder-item").arg("name", name.clone()),
                            category,
                            key: None,
                            matched,
                            enabled: true,
                            ..Default::default()
                        }
                    })
                    .collect()
            }
            Pick::Recent => self.recent_items(query),
            Pick::Theme => self.theme_items(query),
            Pick::Actions => self.action_items(query),
            Pick::Symbols => self.symbol_items(query),
            Pick::WorkspaceSymbols => self.workspace_symbol_items(query),
            Pick::Tasks => self.task_items(query),
            Pick::Snippets => self.snippet_pick_items(query),
            Pick::Notices => self
                .notices
                .iter()
                .rev()
                .map(|n| PaletteItem {
                    command: "view.notices".into(),
                    label: n.message.clone(),
                    category: Message::new(match n.severity {
                        Severity::Error => "notice-level-error",
                        Severity::Warning => "notice-level-warning",
                        _ => "notice-level-info",
                    }),
                    key: None,
                    matched: Vec::new(),
                    enabled: true,
                    ..Default::default()
                })
                .collect(),
        }
    }

    /// 選んだ候補を使う。
    pub(crate) fn pick_accept(&mut self, p: PaletteState, env: &Env<'_>) {
        self.redraw = true;
        match p.pick {
            Some(Pick::Language) => {
                let ranked = self.language_ranked(&p.query.text);
                let Some((i, _)) = ranked.get(p.selected.min(ranked.len().saturating_sub(1)))
                else {
                    return;
                };
                let id = self.language_choices()[*i].0;
                self.cmd_set_language(&Value::object([("language", Value::from(id))]));
            }
            Some(Pick::Recent) => self.recent_accept(&p.query.text, p.selected, env),
            Some(Pick::Theme) => self.theme_accept(&p.query.text, p.selected),
            Some(Pick::Actions) => self.action_accept(&p.query.text, p.selected),
            Some(Pick::Symbols) => self.symbol_accept(&p.query.text, p.selected, env),
            Some(Pick::WorkspaceSymbols) => self.workspace_symbol_accept(p.selected),
            Some(Pick::Tasks) => self.task_accept(&p.query.text, p.selected),
            Some(Pick::Snippets) => self.snippet_accept(&p.query.text, p.selected, env),
            Some(Pick::Notices) => {
                let last = self.notices.len().saturating_sub(1);
                let n = self.notices.iter().rev().nth(p.selected.min(last));
                self.notice = n.cloned();
                self.notice_hidden = 0;
            }
            None => {}
        }
    }

    /// 出している知らせに隠れた知らせがあるときの文 (05 §2.12)。
    pub(crate) fn notice_more(&self) -> Option<Message> {
        (self.notice.is_some() && self.notice_hidden > 0).then(|| {
            Message::new("notice-more")
                .arg("count", self.notice_hidden)
                .arg(
                    "key",
                    self.display_keys("view.notices")
                        .into_iter()
                        .next()
                        .unwrap_or_default(),
                )
        })
    }
}

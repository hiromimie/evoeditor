//! 設定、キー割り当て、テーマの読み直し (06 §6.5、v0.6.9。ADR-0088)。
//!
//! 読むのは evo-app で、ここは読めた設定を今の状態に当てる。

use std::path::Path;

use evo_ui::{Message, Notice};

use crate::commands::Keymap;
use crate::core::Core;
use crate::jobs::DocId;
use crate::paths::same;
use crate::settings::Settings;

/// 読み直した設定。
#[derive(Debug, Clone)]
pub struct Reloaded {
    /// 設定
    pub settings: Settings,
    /// キー割り当て
    pub keymap: Keymap,
    /// 利用者のテーマの名前
    pub themes: Vec<String>,
    /// 読んだときの警告
    pub warnings: Vec<Message>,
    /// 反映したことを知らせない (設定の画面から1項目ずつ変えたとき)
    pub quiet: bool,
}

impl Core {
    /// 保存したパスが、読み直しの対象か: 設定の場所の `config.toml`、`keymap.toml`、`snippets.toml`、
    /// `themes` の下と、開いているフォルダの `.evoeditor` の `config.toml`、`snippets.toml`。
    pub(crate) fn is_config_path(&self, path: &Path) -> bool {
        let Some(parent) = path.parent() else {
            return false;
        };
        let named = |n: &str| path.file_name().is_some_and(|f| f == n);
        let both = named("config.toml") || named(crate::SNIPPETS_FILE);
        if let Some(dir) = &self.config_dir
            && ((same(parent, dir) && (both || named("keymap.toml")))
                || same(parent, &dir.join("themes")))
        {
            return true;
        }
        self.tree_root()
            .is_some_and(|root| both && same(parent, &root.join(crate::WORKSPACE_DIR)))
    }

    /// 読み直した設定を当てる。
    pub(crate) fn apply_reloaded(&mut self, r: Reloaded) {
        let Reloaded {
            settings: mut new,
            keymap,
            themes,
            warnings,
            quiet,
        } = r;
        // テーマは、読み直した側がもう画面に当てている
        self.user_themes = themes;
        self.shown_theme.clone_from(&new.theme);
        let old = std::mem::replace(&mut self.loaded, new.clone());
        // 起動のときにしか使わないものは、今の値のままにして知らせる
        let mut restart = Vec::new();
        if old.ui_language != new.ui_language {
            restart.push("ui.language");
        }
        if old.git_path != new.git_path {
            restart.push("git.path");
        }
        if old.lsp != new.lsp {
            restart.push("lsp");
        }
        if old.syntax_enabled != new.syntax_enabled {
            restart.push("syntax.enabled");
        }
        new.ui_language = self.settings.ui_language.clone();
        new.git_path = self.settings.git_path.clone();
        new.lsp = self.settings.lsp.clone();
        new.syntax_enabled = self.settings.syntax_enabled;
        // 画面で切り替えたものは、設定の値が変わったときだけ当てる
        if old.tree_show_ignored == new.tree_show_ignored {
            new.tree_show_ignored = self.settings.tree_show_ignored;
        }
        if old.tree_show_hidden == new.tree_show_hidden {
            new.tree_show_hidden = self.settings.tree_show_hidden;
        }
        if old.tree_width != new.tree_width {
            self.tree_width = None;
        }
        if old.tree_sort != new.tree_sort {
            self.filer.sort = None;
        }
        let relist = new.tree_show_ignored != self.settings.tree_show_ignored
            || new.tree_show_hidden != self.settings.tree_show_hidden
            || new.tree_exclude != self.settings.tree_exclude
            || old.tree_sort != new.tree_sort;
        let before: Vec<(DocId, _)> = self
            .docs
            .values()
            .map(|d| (d.id, self.doc_settings(d)))
            .collect();
        self.settings = new;
        self.keymap = keymap;
        self.key_prefix = None;
        for (id, was) in before {
            let Some(d) = self.docs.get(&id) else {
                continue;
            };
            let now = self.doc_settings(d);
            for v in self.views.values_mut().filter(|v| v.doc == id) {
                if v.wrap == was.wrap && v.wrap != now.wrap {
                    v.wrap = now.wrap;
                    v.scroll_off = 0;
                    v.scroll_col = 0;
                }
                if v.show_whitespace == was.show_whitespace {
                    v.show_whitespace = now.show_whitespace;
                }
            }
        }
        if self.settings.editorconfig && !old.editorconfig {
            let ids: Vec<DocId> = self.docs.keys().copied().collect();
            for id in ids {
                self.request_editorconfig(id);
            }
        }
        self.limit_recent_files();
        if relist {
            self.tree_reload_all();
        }
        for w in warnings {
            self.notify(Notice::warning(w));
        }
        if quiet {
            // 変えた画面が、いつから効くかも出している
        } else if restart.is_empty() {
            self.notice_info(Message::new("notice-settings-applied"));
        } else {
            self.warn(
                Message::new("notice-settings-restart")
                    .arg("product", self.product_name.as_str())
                    .arg("keys", restart.join(", ")),
            );
        }
        self.redraw = true;
    }
}

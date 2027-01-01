//! 見た目に関わる設定 (表示の言語、テーマ、文字の幅) の決め方 (05 §5.3、§5.6、06 §6.5、ADR-0114)。
//!
//! どのフロントエンドでも同じなので、実行ファイルではなくここに置く。フロントエンドは、
//! できた [`Look`] を受け取って描くだけにする。

use std::path::Path;
use std::sync::{Arc, Mutex};

use evo_core::settings::UiLanguage;
use evo_i18n::{Lang, Translator};
use evo_platform::FileSystem;
use evo_text::layout::CellMeasure;
use evo_theme::{TERMINAL_THEME, Theme};
use evo_ui::{ColorDepth, Message};

use crate::startup::Startup;
use crate::{App, Settings, config};

/// 決まった見た目。
#[derive(Debug, Clone)]
pub struct Look {
    /// 表示の言語。端末版は、動いている間は変えない (06 §6.5)
    pub lang: Lang,
    /// テーマ
    pub theme: Arc<Theme>,
    /// 使える色の数
    pub colors: ColorDepth,
    /// 端末のセルの幅で数えるときの測り方
    pub measure: CellMeasure,
}

/// 表示の言語。設定で決めていなければ、OS の言語に合わせる。
pub fn ui_lang(setting: &UiLanguage) -> Lang {
    match setting {
        UiLanguage::Ja => Lang::Ja,
        UiLanguage::En => Lang::En,
        _ => Lang::from_tag(evo_platform::system_language().as_deref()),
    }
}

/// 設定の言語を、OS の言語も見て決めたものに置き換える。コアが自分で作る文言
/// (状態表示の「(簡易)」。04 §9.5) のため。
fn settle_lang(settings: &mut Settings) -> Lang {
    let lang = ui_lang(&settings.ui_language);
    settings.ui_language = match lang {
        Lang::Ja => UiLanguage::Ja,
        _ => UiLanguage::En,
    };
    lang
}

/// テーマを読んで組み立てる。読めなければ警告して、組み込みの `default` にする。
/// 16色しか使えない端末では、地の色の違いが黒にまとまるので、24ビット色の組み込みの代わりに
/// `terminal` を下に置く (ADR-0059、ADR-0088)。
pub fn read_theme(
    fs: &dyn FileSystem,
    config_dir: &Path,
    name: &str,
    colors: ColorDepth,
) -> (Theme, Vec<Message>) {
    let (chain, mut warnings) = config::theme_chain(fs, config_dir, name);
    let base = if colors == ColorDepth::Ansi16 {
        TERMINAL_THEME
    } else {
        chain.base.as_str()
    };
    let (theme, w) = Theme::build(base, &chain.chain);
    warnings.extend(w);
    (theme, warnings)
}

impl Startup {
    /// 読んだ設定から見た目を決める。警告は、ほかの警告と一緒に起動の後に知らせる。
    pub fn look(&mut self, colors: ColorDepth) -> Look {
        let lang = settle_lang(&mut self.settings);
        let (theme, w) = read_theme(
            self.fs.as_ref(),
            &self.dirs.config,
            &self.settings.theme,
            colors,
        );
        self.warnings.extend(w);
        Look {
            lang,
            theme: Arc::new(theme),
            colors,
            measure: self.settings.cell_measure(),
        }
    }
}

impl App {
    /// パレットの絞り込みに使う名前を、表示の言語に合わせる。
    pub fn set_language(&mut self, tr: &Translator) {
        let labels = self.core.label_ids().into_iter().map(|id| {
            let t = tr.id(&id);
            (id, t)
        });
        self.core.set_labels(labels);
    }

    /// 設定を読み直したときと、テーマを選んだとき (選んでいる途中の試し見も) に、新しい見た目を
    /// `apply` に渡す。`look` は今の見た目。
    ///
    /// 設定を読み直したときは、その設定も渡す (`pro.*` の値は [`Settings::pro`])。テーマを選んだだけなら
    /// 設定は変わらないので `None`。
    pub fn follow_look(
        &mut self,
        look: &Look,
        apply: impl Fn(Look, Option<&Settings>) + Send + Sync + 'static,
    ) {
        let now = Arc::new(Mutex::new(look.clone()));
        let (fs, dir) = (self.fs.clone(), self.dirs.config.clone());
        // 読み直した設定があれば合わせ、名前のテーマを読む
        let renew = Arc::new(move |name: &str, new: Option<&Settings>| {
            let mut now = now.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(s) = new {
                now.lang = ui_lang(&s.ui_language);
                now.measure = s.cell_measure();
            }
            let (theme, warnings) = read_theme(fs.as_ref(), &dir, name, now.colors);
            now.theme = Arc::new(theme);
            apply(now.clone(), new);
            warnings
        });
        let on_theme = renew.clone();
        self.set_theme_hook(Box::new(move |name| on_theme(name, None)));
        self.set_settings_hook(Box::new(move |s| {
            settle_lang(s);
            renew(&s.theme, Some(s))
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_testkit::FakeFs;
    use evo_theme::Color;

    /// 選ぶ枠に並ぶ組み込みのテーマは、色のある組み込みのテーマと同じ (05 §5.3)。
    #[test]
    fn theme_names_match() {
        assert!(Theme::builtin_names().eq(crate::BUILTIN_THEMES.iter().copied()));
        let tr = Translator::new(Lang::Ja);
        for n in crate::BUILTIN_THEMES {
            let id = format!("theme-about-{n}");
            assert_ne!(tr.id(&id), id);
        }
    }

    #[test]
    fn sixteen_colors_start_from_the_terminal_theme() {
        let fs = FakeFs::new();
        fs.put(
            "C:/c/themes/mine.toml",
            b"version = 1\n[styles.selection]\nbg = \"#123456\"\n",
        );
        let read = |colors| read_theme(&fs, Path::new("C:/c"), "mine", colors).0;
        let (full, few) = (read(ColorDepth::TrueColor), read(ColorDepth::Ansi16));
        assert_eq!(few.base(), Theme::terminal().base());
        assert_ne!(full.base(), few.base());
        for t in [full, few] {
            let bg = t.lookup("selection").unwrap().bg;
            assert_eq!(bg, Some(Color::Rgb(0x12, 0x34, 0x56)));
        }
    }
}

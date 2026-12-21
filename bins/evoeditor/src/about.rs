//! ヘルプの「バージョン情報」に出す中身 (05 §2.11、ADR-0085)。

use evo_app::ui::{ColorDepth, Message};
use evo_app::{AboutInfo, AboutRow, sanitize};
use evo_platform::Dirs;
use evo_tui::Translator;

/// 今の版、ビルド、動いている環境を集める。
pub(crate) fn info(tr: &Translator, dirs: &Dirs, colors: ColorDepth) -> AboutInfo {
    let unknown = || tr.id("about-unknown");
    let or_unknown = |s: &str| {
        if s.is_empty() {
            unknown()
        } else {
            s.to_owned()
        }
    };
    let mut commit = or_unknown(env!("EVO_COMMIT"));
    if !env!("EVO_DIRTY").is_empty() {
        commit = format!("{commit} {}", tr.id("about-modified"));
    }
    let build = format!(
        "{} / {} / rustc {}",
        env!("EVO_PROFILE"),
        env!("EVO_TARGET"),
        or_unknown(env!("EVO_RUSTC"))
    );
    let depth = tr.id(match colors {
        ColorDepth::TrueColor => "about-colors-24bit",
        ColorDepth::Ansi256 => "about-colors-256",
        _ => "about-colors-16",
    });
    let terminal = format!(
        "{} / {depth}",
        evo_platform::terminal_name().unwrap_or_else(unknown)
    );
    let exe = std::env::current_exe().map_or_else(|_| unknown(), |p| p.display().to_string());
    let row = |label: &str, value: String, private: bool| AboutRow {
        text: tr.tr(&Message::new(label).arg("value", sanitize(&value))),
        private,
    };
    AboutInfo {
        name: env!("CARGO_PKG_NAME").to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        rows: vec![
            row("about-commit", commit, false),
            row("about-build", build, false),
            row(
                "about-os",
                evo_platform::os_version().unwrap_or_else(unknown),
                false,
            ),
            row("about-terminal", terminal, false),
            row(
                "about-license",
                format!(
                    "{} / {}",
                    env!("CARGO_PKG_LICENSE"),
                    env!("CARGO_PKG_REPOSITORY")
                ),
                false,
            ),
            row("about-exe", exe, true),
            row("about-config", dirs.config.display().to_string(), true),
            row("about-local", dirs.local.display().to_string(), true),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_tui::Lang;

    #[test]
    fn rows_have_values_and_only_places_are_private() {
        for lang in [Lang::Ja, Lang::En] {
            let dirs = Dirs::at("/home/me/config", "/home/me/state");
            let a = info(&Translator::new(lang), &dirs, ColorDepth::TrueColor);
            assert_eq!(a.version, env!("CARGO_PKG_VERSION"));
            for r in &a.rows {
                // 文言が見つからないと ID がそのまま出る
                assert!(!r.text.starts_with("about-"), "{r:?}");
                assert!(!r.text.trim_end().ends_with(':'), "値が空: {r:?}");
                assert_eq!(
                    r.private,
                    r.text.contains("/home/me") || r.text.contains(&exe())
                );
            }
            assert_eq!(a.rows.iter().filter(|r| r.private).count(), 3);
        }
    }

    fn exe() -> String {
        sanitize(&std::env::current_exe().unwrap().display().to_string())
    }
}

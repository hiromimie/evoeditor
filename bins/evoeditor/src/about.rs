//! ヘルプの「バージョン情報」に出す中身 (05 §2.11、ADR-0085)。

use evo_app::sanitize;
use evo_app::ui::{ColorDepth, Message};
use evo_platform::Dirs;
use evo_tui::Translator;

/// 今の版、ビルド、動いている環境を集めて、タブの本文にする。利用者の名前を含みうる場所は、
/// 報告に貼るときに除きやすいよう、最後にまとめる。
pub(crate) fn text(tr: &Translator, dirs: &Dirs, colors: ColorDepth) -> String {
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
    let row =
        |label: &str, value: String| tr.tr(&Message::new(label).arg("value", sanitize(&value)));
    let os = evo_platform::os_version().unwrap_or_else(unknown);
    let mut out = [
        format!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")),
        String::new(),
        row("about-commit", commit),
        row("about-build", build),
        row("about-os", os),
        row("about-terminal", terminal),
        row("about-license", env!("CARGO_PKG_LICENSE").to_owned()),
        row("about-repository", env!("CARGO_PKG_REPOSITORY").to_owned()),
        String::new(),
        tr.id("about-places"),
        row("about-exe", exe),
        row("about-config", dirs.config.display().to_string()),
        row("about-local", dirs.local.display().to_string()),
    ]
    .join("\n");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_tui::Lang;

    #[test]
    fn every_line_has_a_value_and_places_come_last() {
        for lang in [Lang::Ja, Lang::En] {
            let dirs = Dirs::at("/home/me/config", "/home/me/state");
            let tr = Translator::new(lang);
            let t = text(&tr, &dirs, ColorDepth::TrueColor);
            assert!(t.starts_with(&format!("evoeditor {}\n", env!("CARGO_PKG_VERSION"))));
            for l in t.lines() {
                // 文言が見つからないと ID がそのまま出る
                assert!(!l.contains("about-"), "{l}");
                assert!(!l.trim_end().ends_with(':'), "値が空: {l}");
            }
            let (top, places) = t.split_once(&tr.id("about-places")).unwrap();
            assert!(!top.contains("/home/me"), "{top}");
            assert_eq!(places.trim().lines().count(), 3);
        }
    }
}

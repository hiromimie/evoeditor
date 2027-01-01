//! ヘルプの「バージョン情報」に出す中身 (05 §2.11、ADR-0085、ADR-0116)。

use evo_i18n::Translator;
use evo_platform::Dirs;
use evo_ui::{ColorDepth, Message};

use crate::{Product, sanitize};

/// 実行ファイルを作ったときの情報。実行ファイルの build.rs が集める。分からないものは空にする。
#[derive(Debug, Clone, Copy)]
pub struct Build {
    /// コミットの短いハッシュと日付
    pub commit: &'static str,
    /// コミットしていない変更があるか
    pub modified: bool,
    /// `release` か `debug`
    pub profile: &'static str,
    /// 対象の環境 (`x86_64-pc-windows-msvc` など)
    pub target: &'static str,
    /// rustc の版
    pub rustc: &'static str,
    /// ライセンスの名前
    pub license: &'static str,
    /// リポジトリの URL。公開していなければ `None` (行を出さない)
    pub repository: Option<&'static str>,
}

/// 「名前: 値」の行。値の制御文字は除く。
pub fn row(tr: &Translator, label: &str, value: &str) -> String {
    tr.tr(&Message::new(label).arg("value", sanitize(value)))
}

/// 端末で動く実行ファイルの「端末」の行。端末のアプリの名前と色の数。
pub fn terminal_row(tr: &Translator, colors: ColorDepth) -> String {
    let depth = tr.id(match colors {
        ColorDepth::TrueColor => "about-colors-24bit",
        ColorDepth::Ansi256 => "about-colors-256",
        _ => "about-colors-16",
    });
    let name = evo_platform::terminal_name().unwrap_or_else(|| tr.id("about-unknown"));
    row(tr, "about-terminal", &format!("{name} / {depth}"))
}

/// 今の版、ビルド、動いている環境を集めて、タブの本文にする。`screen` は画面についての行
/// (端末なら [`terminal_row`])。利用者の名前を含みうる場所は、報告に貼るときに除きやすいよう、
/// 最後にまとめる。
pub fn text(
    tr: &Translator,
    product: &Product,
    build: &Build,
    screen: &[String],
    dirs: &Dirs,
) -> String {
    let unknown = || tr.id("about-unknown");
    let or_unknown = |s: &str| {
        if s.is_empty() {
            unknown()
        } else {
            s.to_owned()
        }
    };
    let mut commit = or_unknown(build.commit);
    if build.modified {
        commit = format!("{commit} {}", tr.id("about-modified"));
    }
    let made = format!(
        "{} / {} / rustc {}",
        build.profile,
        build.target,
        or_unknown(build.rustc)
    );
    let exe = std::env::current_exe().map_or_else(|_| unknown(), |p| p.display().to_string());
    let os = evo_platform::os_version().unwrap_or_else(unknown);
    let mut out = vec![
        format!("{} {}", product.name, product.version),
        String::new(),
        row(tr, "about-commit", &commit),
        row(tr, "about-build", &made),
        row(tr, "about-os", &os),
    ];
    out.extend_from_slice(screen);
    out.push(row(tr, "about-license", build.license));
    out.extend(build.repository.map(|r| row(tr, "about-repository", r)));
    out.extend([
        String::new(),
        tr.id("about-places"),
        row(tr, "about-exe", &exe),
        row(tr, "about-config", &dirs.config.display().to_string()),
        row(tr, "about-local", &dirs.local.display().to_string()),
        String::new(),
    ]);
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_i18n::Lang;

    #[test]
    fn every_line_has_a_value_and_places_come_last() {
        let build = Build {
            commit: "",
            modified: true,
            profile: "debug",
            target: "x",
            rustc: "",
            license: "MIT",
            repository: Some("https://example.invalid/"),
        };
        for lang in [Lang::Ja, Lang::En] {
            let dirs = Dirs::at("/home/me/config", "/home/me/state");
            let tr = Translator::new(lang);
            let screen = [terminal_row(&tr, ColorDepth::TrueColor)];
            let p = Product::for_test();
            let t = text(&tr, &p, &build, &screen, &dirs);
            assert!(t.starts_with(&format!("{} {}\n", p.name, p.version)));
            for l in t.lines() {
                // 文言が見つからないと ID がそのまま出る
                assert!(!l.contains("about-"), "{l}");
                assert!(!l.trim_end().ends_with(':'), "値が空: {l}");
            }
            let (top, places) = t.split_once(&tr.id("about-places")).unwrap();
            assert!(!top.contains("/home/me"), "{top}");
            assert!(top.contains("24"), "{top}");
            assert_eq!(places.trim().lines().count(), 3);
            // 公開していないものは、行ごと出さない
            let build = Build {
                repository: None,
                ..build
            };
            let less = text(&tr, &p, &build, &[], &dirs);
            assert_eq!(less.lines().count() + 2, t.lines().count());
        }
    }
}

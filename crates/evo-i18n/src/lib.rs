//! 文言の翻訳 (ADR-0012、ADR-0046)。どのフロントエンドからも使う (ADR-0109)。
//!
//! 文言は実行ファイルに埋め込む。見つからなければ英語に戻り、それもなければ ID を出す。

#![warn(missing_docs)]

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

use evo_ui::{Message, MessageArg};

const JA: &str = include_str!("../locales/ja/main.ftl");
const EN: &str = include_str!("../locales/en/main.ftl");

/// 表示言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// 日本語
    Ja,
    /// 英語
    En,
}

impl Lang {
    /// BCP 47 の言語タグから決める (`ja` で始まれば日本語、ほかは英語)。
    pub fn from_tag(tag: Option<&str>) -> Self {
        match tag {
            Some(t) if t.to_ascii_lowercase().starts_with("ja") => Lang::Ja,
            _ => Lang::En,
        }
    }
}

fn bundle(lang: &str, src: &str) -> FluentBundle<FluentResource> {
    let id: LanguageIdentifier = lang.parse().expect("言語タグは正しい");
    let mut b = FluentBundle::new(vec![id]);
    // 双方向テキストの制御文字 (FSI、PDI) を差し込ませない (ADR-0031)
    b.set_use_isolating(false);
    let res = FluentResource::try_new(src.to_owned()).expect("埋め込みの文言は読める");
    b.add_resource(res).expect("ID は重ならない");
    b
}

/// 翻訳する人。
pub struct Translator {
    main: FluentBundle<FluentResource>,
    fallback: Option<FluentBundle<FluentResource>>,
}

impl std::fmt::Debug for Translator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Translator")
    }
}

impl Translator {
    /// 作る。
    pub fn new(lang: Lang) -> Self {
        match lang {
            Lang::Ja => Self {
                main: bundle("ja", JA),
                fallback: Some(bundle("en", EN)),
            },
            Lang::En => Self {
                main: bundle("en", EN),
                fallback: None,
            },
        }
    }

    /// 画面の側の文言を足す (日本語と英語の Fluent の文)。読めない文と、もうある ID は断る。
    pub fn add(&mut self, ja: &str, en: &str) -> Result<(), String> {
        let main = if self.fallback.is_some() { ja } else { en };
        let texts = std::iter::once(main).chain([en]);
        for (b, src) in std::iter::once(&mut self.main)
            .chain(self.fallback.as_mut())
            .zip(texts)
        {
            let res = FluentResource::try_new(src.to_owned()).map_err(|(_, e)| format!("{e:?}"))?;
            b.add_resource(res).map_err(|e| format!("{e:?}"))?;
        }
        Ok(())
    }

    /// 文言を作る。引数の文字列は表示の規則を当てた後のもの (05 §6.1)。
    pub fn tr(&self, m: &Message) -> String {
        let mut args = FluentArgs::new();
        for (name, v) in &m.args {
            match v {
                MessageArg::Str(s) => args.set(name.as_str(), FluentValue::from(s.as_str())),
                MessageArg::Num(n) => args.set(name.as_str(), FluentValue::from(n.to_string())),
                MessageArg::Message(inner) => {
                    args.set(name.as_str(), FluentValue::from(self.tr(inner)));
                }
            }
        }
        for b in std::iter::once(&self.main).chain(self.fallback.as_ref()) {
            if let Some(msg) = b.get_message(&m.id)
                && let Some(p) = msg.value()
            {
                let mut errors = Vec::new();
                return b.format_pattern(p, Some(&args), &mut errors).into_owned();
            }
        }
        m.id.clone()
    }

    /// 引数のない文言。
    pub fn id(&self, id: &str) -> String {
        self.tr(&Message::new(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_with_args_and_fallback() {
        let t = Translator::new(Lang::Ja);
        let m = Message::new("notice-replaced").arg("count", 3usize);
        assert_eq!(t.tr(&m), "3 件を置換しました。");
        assert_eq!(t.id("no-such-id"), "no-such-id");
        let e = Translator::new(Lang::En);
        assert_eq!(e.tr(&m), "Replaced 3 occurrences.");
        let s = t.tr(&Message::new("confirm-unsaved").arg("name", "a.txt"));
        assert!(!s.chars().any(|c| matches!(c, '\u{2066}'..='\u{2069}')));
    }

    #[test]
    fn a_front_end_adds_messages() {
        for (lang, want) in [(Lang::Ja, "大きく"), (Lang::En, "Bigger")] {
            let mut t = Translator::new(lang);
            t.add(
                "cmd-x-big = 大きく\n",
                "cmd-x-big = Bigger\ncmd-x-en = Only\n",
            )
            .unwrap();
            assert_eq!(t.id("cmd-x-big"), want);
            assert_eq!(t.id("cmd-x-en"), "Only");
            assert!(t.add("cmd-x-big = a\n", "cmd-x-big = b\n").is_err());
        }
    }

    #[test]
    fn lang_from_tag() {
        assert_eq!(Lang::from_tag(Some("ja-JP")), Lang::Ja);
        assert_eq!(Lang::from_tag(Some("en-US")), Lang::En);
        assert_eq!(Lang::from_tag(None), Lang::En);
    }

    /// 製品の名前は、渡されたものだけを出す (ADR-0116)。フォルダの設定の `.evoeditor` は、どの製品も同じ。
    #[test]
    fn messages_do_not_name_a_product() {
        for src in [
            include_str!("../locales/ja/main.ftl"),
            include_str!("../locales/en/main.ftl"),
        ] {
            for line in src.lines().filter(|l| !l.starts_with('#')) {
                let rest = line.replace(".evoeditor/", "").to_lowercase();
                assert!(!rest.contains("evoeditor"), "{line}");
            }
        }
    }
}

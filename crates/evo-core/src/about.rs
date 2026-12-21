//! バージョン情報の枠 (`help.about`。05 §2.11、ADR-0085)。
//!
//! 中身は実行ファイルが起動のときに渡す。コアは枠に出すことと、コピーだけを受け持つ。

use evo_ui::{ClipboardRequest, Effect, Message};

use crate::core::Core;
use crate::ui::{ConfirmAction, ConfirmState};

/// バージョン情報の1行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutRow {
    /// 訳した後の文字 (制御文字を除いたもの)
    pub text: String,
    /// 利用者の名前を含みうる (パスなど)。画面には出すが、コピーしない
    pub private: bool,
}

/// バージョン情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutInfo {
    /// 製品の名前
    pub name: String,
    /// 版番号 (`0.6.5` の形)
    pub version: String,
    /// 見出しの下に出す行
    pub rows: Vec<AboutRow>,
}

impl Default for AboutInfo {
    fn default() -> Self {
        Self {
            name: "evoeditor".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            rows: Vec::new(),
        }
    }
}

impl Core {
    /// バージョン情報の中身を決める。
    pub fn set_about(&mut self, about: AboutInfo) {
        self.about = about;
    }

    /// `help.about`。
    pub(crate) fn show_about(&mut self) {
        let a = &self.about;
        let mut c = ConfirmState::new(
            Message::new("confirm-about")
                .arg("name", a.name.clone())
                .arg("version", a.version.clone()),
            vec![
                ("choice-copy", ConfirmAction::CopyAbout),
                ("choice-close", ConfirmAction::Cancel),
            ],
        )
        .details(a.rows.iter().map(|r| r.text.clone()).collect());
        // Enter だけでクリップボードを書き換えない
        c.selected = 1;
        self.push_confirm(c);
    }

    /// 枠の「コピー」。不具合の報告に貼れるよう、場所の行は除く。
    pub(crate) fn copy_about(&mut self) {
        let a = &self.about;
        let mut text = format!("{} {}\n", a.name, a.version);
        for r in a.rows.iter().filter(|r| !r.private) {
            text.push_str(&r.text);
            text.push('\n');
        }
        self.emit_ui(Effect::Clipboard(ClipboardRequest::Write(text)));
        self.info("notice-about-copied");
    }
}

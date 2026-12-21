//! バージョン情報のタブ (`help.about`。05 §2.11、ADR-0085)。
//!
//! 中身は実行ファイルが起動のときに渡す。コアは読み取り専用のタブに出すことだけを受け持つ。

use evo_text::{Selection, Text};
use evo_ui::Message;

use crate::core::Core;
use crate::document::{DocRole, ReadOnly};

impl Core {
    /// バージョン情報の本文 (訳して、制御文字を除いた後のもの) を決める。
    pub fn set_about(&mut self, text: String) {
        self.about = text;
    }

    /// `help.about`。もう開いていれば、そのタブを前に出す。
    pub(crate) fn show_about(&mut self) {
        let existing = self
            .docs
            .values()
            .find(|d| matches!(d.role, DocRole::About))
            .map(|d| d.id);
        let doc = self.git_tab(existing);
        if existing != Some(doc)
            && let Some(d) = self.docs.get_mut(&doc)
        {
            d.set_text(Text::from_str(&self.about));
            d.read_only = Some(ReadOnly::About);
            d.title = Some(Message::new("title-about"));
            d.role = DocRole::About;
            // 長いパスも、横に動かさずに読めるようにする
            let view = self.cur_view_mut();
            view.wrap = true;
            view.selection = Selection::point(0);
        }
        self.redraw = true;
    }
}

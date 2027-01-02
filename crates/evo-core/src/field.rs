//! 1行の入力の欄 (入力欄とパレット。05 §2.12、§2.13)。

use evo_text::Text;

/// 入力の欄。中身、カーソル、選択を持つ。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Field {
    pub label: &'static str,
    pub text: String,
    pub cursor: usize,
    /// 選択の始まり (`cursor` と同じなら選んでいない。05 §2.12)
    anchor: usize,
}

/// 欄の編集の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldEdit {
    /// カーソルか選択だけが動いた
    Moved,
    /// 中身が変わった
    Changed,
}

impl Field {
    /// 中身は全体を選んでおき、打った文字で置き換える。区切りで終わるパスと、`HEAD~3` のように
    /// 続きを書く `HEAD` は選ばない (05 §2.12)。
    pub fn new(label: &'static str, text: String) -> Self {
        let cursor = text.len();
        let anchor = if text.ends_with(['/', '\\']) || text == "HEAD" {
            cursor
        } else {
            0
        };
        Self {
            label,
            text,
            cursor,
            anchor,
        }
    }

    /// ファイルの名前を変える欄。最後の拡張子の前までを選ぶ (`.` で始まる名前は全体)。
    pub fn file_name(label: &'static str, name: String) -> Self {
        let end = name.rfind('.').filter(|i| *i > 0).unwrap_or(name.len());
        Self {
            label,
            text: name,
            cursor: end,
            anchor: 0,
        }
    }

    /// 選んでいる範囲。
    pub fn selection(&self) -> Option<std::ops::Range<usize>> {
        let (a, b) = (self.anchor.min(self.cursor), self.anchor.max(self.cursor));
        (a < b).then_some(a..b)
    }

    /// カーソルを動かし、選択を解く。
    fn move_to(&mut self, at: usize) {
        self.cursor = at;
        self.anchor = at;
    }

    /// 選択を決める (`anchor` から `cursor` まで)。
    pub fn select(&mut self, anchor: usize, cursor: usize) {
        (self.anchor, self.cursor) = (anchor, cursor);
    }

    /// 選択の始まり。
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// 全体を選ぶ。
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    /// 選んでいる部分 (なければカーソルの位置) を置き換える。
    pub fn replace(&mut self, s: &str) {
        let r = self.selection().unwrap_or(self.cursor..self.cursor);
        self.text.replace_range(r.clone(), s);
        self.move_to(r.start + s.len());
    }

    /// 中身を入れ替える (候補を選んだとき)。
    pub fn set(&mut self, text: String) {
        self.text = text;
        self.move_to(self.text.len());
    }

    /// 選んでいる部分 (いなければ欄の全体)。`cut` なら消す。
    pub fn copy(&mut self, cut: bool) -> Option<String> {
        let r = self.selection().unwrap_or(0..self.text.len());
        let s = self.text[r].to_owned();
        if s.is_empty() {
            return None;
        }
        if cut {
            if self.selection().is_none() {
                self.select_all();
            }
            self.replace("");
        }
        Some(s)
    }

    /// 移動の先。選択は見ない。
    fn target(&self, what: &str) -> Option<usize> {
        // 1文字は書記素、単語の境目は本文と同じ決まり (04 §2) にする
        let t = Text::from_str(&self.text);
        Some(match what {
            "left" => evo_text::prev_grapheme_boundary(&t, self.cursor),
            "right" => evo_text::next_grapheme_boundary(&t, self.cursor),
            "start" => 0,
            "end" => self.text.len(),
            "word_left" => evo_text::prev_word_boundary(&t, self.cursor),
            "word_right" => evo_text::next_word_boundary(&t, self.cursor),
            _ => return None,
        })
    }

    /// 名前つきの編集を当てる (`cursor_left`、`select_word_left`、`delete_word_backward` など。
    /// 入力欄とパレットのコマンド ID の後ろの部分)。知らない名前なら `None`。
    pub fn edit(&mut self, op: &str) -> Option<FieldEdit> {
        if let Some(what) = op.strip_prefix("select_") {
            if what == "all" {
                self.select_all();
            } else {
                self.cursor = self.target(what)?;
            }
            return Some(FieldEdit::Moved);
        }
        if let Some(what) = op.strip_prefix("delete_") {
            let to = match what {
                "backward" => "left",
                "forward" => "right",
                "word_backward" => "word_left",
                "word_forward" => "word_right",
                _ => return None,
            };
            if self.selection().is_none() {
                self.anchor = self.target(to)?;
            }
            if self.selection().is_none() {
                return Some(FieldEdit::Moved);
            }
            self.replace("");
            return Some(FieldEdit::Changed);
        }
        let what = op.trim_prefix("cursor_");
        // 選んでいるときの左右は、選択の端へ縮める
        let at = match (what, self.selection()) {
            ("left", Some(r)) => r.start,
            ("right", Some(r)) => r.end,
            _ => self.target(what)?,
        };
        self.move_to(at);
        Some(FieldEdit::Moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, cursor: usize) -> Field {
        let mut f = Field::default();
        f.set(text.to_owned());
        f.move_to(cursor);
        f
    }

    #[test]
    fn words_and_paths() {
        let mut f = at("src/main file.rs", 16);
        f.edit("delete_word_backward");
        assert_eq!(f.text, "src/main file.");
        f.edit("word_left");
        f.edit("word_left");
        assert_eq!(f.cursor, 9);
        f.edit("word_left");
        assert_eq!(f.cursor, 4);
        assert_eq!(f.edit("delete_word_forward"), Some(FieldEdit::Changed));
        assert_eq!(f.text, "src/file.");
    }

    #[test]
    fn select_then_replace() {
        let mut f = at("あいう", 9);
        f.edit("select_left");
        f.edit("select_left");
        assert_eq!(f.selection(), Some(3..9));
        f.replace("え");
        assert_eq!((f.text.as_str(), f.cursor), ("あえ", 6));
        f.edit("select_start");
        assert_eq!(f.copy(true).as_deref(), Some("あえ"));
        assert!(f.text.is_empty());
        assert_eq!(f.edit("delete_backward"), Some(FieldEdit::Moved));
        assert_eq!(f.edit("nothing"), None);
    }
}

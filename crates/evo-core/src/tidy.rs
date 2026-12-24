//! 保存のときの整え: 行末の空白と最後の改行 (04 §2.1.2。ADR-0088)。どちらも既定は切。

use evo_text::{ChangeSet, Edit, Eol, Origin, Text};
use evo_ui::Message;

use crate::core::{Core, Env};
use crate::history::GroupKind;

/// 整えの編集。変えるものがなければ空。
fn tidy_edits(text: &Text, trim: bool, final_newline: bool, eol: Eol) -> Vec<Edit> {
    let mut edits = Vec::new();
    let len = text.len_bytes();
    if trim {
        for line in 0..text.len_lines() {
            let (start, end) = (text.line_start(line), text.line_end(line));
            let mut at = end;
            while at > start && matches!(text.byte(at - 1), b' ' | b'\t') {
                at -= 1;
            }
            if at < end {
                edits.push(Edit::new(at..end, ""));
            }
        }
    }
    if final_newline && !text.ends_with_eol() {
        // 最後の行の空白を消した後に本文が残るときだけ足す
        let rest = edits
            .last()
            .filter(|e| e.range.end == len)
            .map_or(len, |e| e.range.start);
        if rest > 0 {
            match edits.last_mut().filter(|e| e.range.end == len) {
                Some(e) if text.byte(rest - 1) != b'\n' && text.byte(rest - 1) != b'\r' => {
                    e.text = eol.as_str().into();
                }
                Some(_) => {}
                None => edits.push(Edit::new(len..len, eol.as_str())),
            }
        }
    }
    edits
}

impl Core {
    /// 保存の前に、設定に従って本文を整える (1回の undo で戻る)。
    pub(crate) fn tidy_before_save(&mut self, env: &Env<'_>) {
        let doc = self.main();
        let mut ds = self.doc_settings(doc);
        // 行末のタブや空白は、表では空のセルや値のことがある (04 §2.5)
        ds.trim_trailing_whitespace &= doc.table.is_none();
        if !(ds.trim_trailing_whitespace || ds.insert_final_newline)
            || !doc.is_normal()
            || !doc.is_editable()
        {
            return;
        }
        if doc.text.len_bytes() > crate::LARGE_FILE_BYTES {
            self.notice_info(Message::new("notice-tidy-large"));
            return;
        }
        let edits = tidy_edits(
            &doc.text,
            ds.trim_trailing_whitespace,
            ds.insert_final_newline,
            doc.eol,
        );
        if edits.is_empty() {
            return;
        }
        let cs = ChangeSet::from_edits(&doc.text, Origin::User, edits);
        let sel = self.main_selection().map(&cs);
        self.main_mut().history.seal();
        self.apply_change(cs, sel, GroupKind::Other, env);
        self.main_mut().history.seal();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &str, trim: bool, last: bool) -> String {
        let mut t = Text::from_str(s);
        let e = tidy_edits(&t, trim, last, Eol::CrLf);
        ChangeSet::from_edits(&t, Origin::User, e).apply(&mut t);
        t.to_string_lossless()
    }

    #[test]
    fn trims_and_ends() {
        assert_eq!(run("a \t\r\n b\n\t\nc　 ", true, false), "a\r\n b\n\nc　");
        assert_eq!(run("a \rb", true, true), "a\rb\r\n");
        assert_eq!(run("a  ", true, true), "a\r\n");
        assert_eq!(run("a  ", false, true), "a  \r\n");
        assert_eq!(run("a\n  ", true, true), "a\n");
        assert_eq!(run("a\n", true, true), "a\n");
        assert_eq!(run("", true, true), "");
        assert_eq!(run("  ", true, true), "");
    }
}

//! ローカルの履歴の版を選んで比べる (`file.history`。v0.4.8。ADR-0065)。

use evo_ui::{Message, PaletteItem};

use crate::core::{Core, JobPurpose};
use crate::jobs::{DiffSource, DocId, HistoryVersion, JobKind};
use crate::palette::PaletteState;

/// パレットの枠で版を選んでいるときの状態。
#[derive(Debug, Clone)]
pub(crate) struct HistoryPick {
    /// 比べる文書
    pub(crate) doc: DocId,
    /// 版 (新しい順)
    pub(crate) versions: Vec<HistoryVersion>,
}

/// 大きさを `12.3 KB` の形にする。
pub(crate) fn size_text(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    }
}

impl Core {
    /// `file.history`。今の文書の版の一覧をジョブで集める。
    pub(crate) fn cmd_file_history(&mut self) {
        let doc = self.main();
        let Some(path) = doc.path.clone().filter(|_| doc.is_normal()) else {
            self.notice_info(Message::new("notice-no-file"));
            return;
        };
        let id = doc.id;
        self.start_job(id, JobKind::ListHistory(path), JobPurpose::History(id));
    }

    /// 版の一覧を受け取り、パレットの枠に出す。
    pub(crate) fn history_listed(&mut self, doc: DocId, versions: Vec<HistoryVersion>) {
        if versions.is_empty() {
            self.notice_info(Message::new("notice-history-empty"));
            return;
        }
        if self.main_id() != doc {
            return;
        }
        self.close_palette();
        self.menu = None;
        self.help = None;
        self.palette = Some(PaletteState {
            history: Some(Box::new(HistoryPick { doc, versions })),
            ..Default::default()
        });
        self.redraw = true;
    }

    /// パレットの枠に渡す候補 (絞り込まない)。
    pub(crate) fn history_items(&self, p: &PaletteState) -> Vec<PaletteItem> {
        let Some(h) = &p.history else {
            return Vec::new();
        };
        h.versions
            .iter()
            .map(|v| PaletteItem {
                command: String::new(),
                label: Message::new("history-item").arg("when", v.when.clone()),
                category: Message::new("history-size").arg("size", size_text(v.size)),
                key: None,
                matched: Vec::new(),
                enabled: true,
                ..Default::default()
            })
            .collect()
    }

    /// 選んだ版と今の文書の差分を開く。
    pub(crate) fn history_accept(&mut self, p: PaletteState) {
        let Some(h) = p.history else {
            return;
        };
        let Some(v) = h
            .versions
            .get(p.selected.min(h.versions.len().saturating_sub(1)))
        else {
            return;
        };
        let Some(d) = self.docs.get(&h.doc) else {
            return;
        };
        let other = DiffSource::History {
            file: v.file.clone(),
            encoding: d.encoding,
            when: v.when.clone(),
        };
        let text = d.text.clone();
        self.start_job(
            h.doc,
            JobKind::Diff {
                text,
                other: other.clone(),
            },
            JobPurpose::Diff(other, None),
        );
        self.redraw = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size_text(10), "10 B");
        assert_eq!(size_text(2048), "2.0 KB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.0 MB");
    }
}

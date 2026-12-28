//! 文書の出来事ごとのつなぎ目 (04 §1.4、ADR-0057)。
//!
//! 文書を読み終えた、本文が変わった、保存した、閉じた、のときに各機能 (検索の一致、差分の
//! ビュー、Git、スワップ、構文の色付けなど) を呼ぶのは、ここの4つの関数だけにする。
//! 開く、保存、編集などの汎用の処理は、各機能を直接呼ばずにここを呼ぶ。

use std::path::PathBuf;

use evo_text::{ChangeSet, Selection};

use crate::core::{Core, Env, JobPurpose, TimerPurpose};
use crate::document::{DocState, Document};
use crate::jobs::{DocId, JobId, ServiceEffect, SyntaxRequest};

impl Core {
    /// 読み終えた (開く、別の文字コードで開き直す)。`long` は長い行の目印を前もって作るか。
    pub(crate) fn on_doc_loaded(&mut self, doc: DocId, long: bool, env: &Env<'_>) {
        self.remember_recent(doc);
        self.table_loaded(doc, env);
        // Git の変更行 (04 §10.2)。変更の一覧から開いたら index との差分も開く
        self.git_refresh_doc(doc);
        // 競合の印 (v0.6。ADR-0076)
        self.conflict_refresh(doc);
        // 読み直した: blame も求め直す (v0.6.1)
        self.blame_after_save(doc);
        if std::mem::take(&mut self.main_mut().pending_git_diff) {
            self.git_diff_doc(doc);
        }
        if let Some(rev) = self.main_mut().pending_revision.take() {
            // ファイルの履歴から開いた: その版と比べる (v0.6.1)
            self.git_diff_revision_doc(doc, rev, env);
        }
        if let Some((line, column)) = self.main_mut().pending_goto.take() {
            // 結果のタブから開いた: 一致の位置へ動かす (04 §7.2)
            let text = &self.main().text;
            let l = line.min(text.len_lines().saturating_sub(1));
            let pos = (text.line_start(l) + column).min(text.line_end(l));
            let pos = crate::core::snap(text, pos);
            let top = self.main_mut().pending_top.take();
            for v in self.views.values_mut().filter(|v| v.doc == doc) {
                v.selection = Selection::point(pos);
                if let Some(t) = top {
                    // セッションの復元: 表示の一番上の行も戻す (04 §8.7)
                    v.scroll_line = t.min(l);
                }
            }
            self.ensure_visible(env);
        }
        if let Some(q) = self.main_mut().pending_match.take()
            && self.cur_view().doc == doc
        {
            self.select_result_match(q, env);
        }
        if let Some((line, col)) = self.main_mut().pending_goto_char.take() {
            // ファイル名で開くと起動の引数の `:行` (ADR-0062、ADR-0087)
            if self.cur_view().doc == doc {
                self.goto_line_char(line, col, env);
            } else {
                // 後ろのタブで開いた
                let (line, pos) = crate::lineops::char_pos(&self.main().text, line, col);
                for v in self.views.values_mut().filter(|v| v.doc == doc) {
                    v.selection = Selection::point(pos);
                    v.scroll_line = line.saturating_sub(5);
                }
            }
        }
        if long {
            self.start_marks(doc, env);
        }
        // 言語サーバー (04 §11)。読み直したときは渡し直す
        self.lsp_reloaded(doc);
        if self
            .views
            .values()
            .any(|v| v.doc == doc && v.search_highlight)
        {
            self.recount();
        }
    }

    /// 本文が変わった (入力、undo、読み直しなど。選択はもう写してある)。
    pub(crate) fn on_doc_changed(&mut self, doc: DocId, cs: &ChangeSet, env: &Env<'_>) {
        if let Some(list) = &mut self.diff_changes {
            list.push(cs.clone());
        }
        self.table_changed(doc, cs, env);
        self.map_matches(cs, env);
        self.schedule_diff_refresh(doc, env);
        self.git_after_change(doc, cs, env);
        self.blame_after_change(doc, cs, env);
        self.conflict_refresh(doc);
        self.lsp_after_change(doc, cs);
        self.snippet_after_change(doc, cs);
        self.schedule_swap(env);
    }

    /// 保存した。`renamed` は名前を付けて保存して、パスが変わったか。
    pub(crate) fn on_doc_saved(&mut self, doc: DocId, version: u64, renamed: bool, env: &Env<'_>) {
        if renamed {
            if self.docs[&doc].table.is_none() {
                self.table_loaded(doc, env);
            }
            self.remember_recent(doc);
            self.detect_language(doc);
            // 名前を付けて保存したら、古いスワップを消す
            self.delete_swap(doc, u64::MAX);
            self.git_refresh_doc(doc);
        } else {
            self.delete_swap(doc, version);
        }
        // 作業ツリーが変わったので Git の状態を求め直す (04 §10.1)
        self.git_refresh_status();
        self.lsp_after_save(doc, renamed);
        self.blame_after_save(doc);
        self.convert_rescan();
    }

    /// ツリーの操作でファイルの場所が変わった。新しいパスで覚えているものを合わせる (ADR-0105)。
    pub(crate) fn on_doc_moved(&mut self, doc: DocId, path: PathBuf) {
        self.emit(ServiceEffect::DocMoved { doc, path });
        // 前の場所へ復元しないように、書いてあるスワップを書き直す
        if self.docs[&doc].swapped_version.is_some() && self.docs[&doc].is_modified() {
            self.write_swap(doc);
        }
        self.git_refresh_doc(doc);
        self.lsp_reloaded(doc);
    }

    /// 閉じた (文書を捨てた後)。走っているジョブと時機を止める。
    pub(crate) fn on_doc_closed(&mut self, d: Document) {
        let doc = d.id;
        if let DocState::Loading { job, .. } = d.state {
            self.cancel_job(job);
        }
        if let Some(j) = d.count_job {
            self.cancel_job(j);
        }
        self.table_closed(&d);
        self.follow_closed(&d);
        self.task_doc_closed(&d);
        self.lsp_closed(&d);
        if d.syntax.is_sent() {
            self.emit(ServiceEffect::Syntax(SyntaxRequest::Close(doc)));
        }
        // 目印づくりは本文の写しを持つので、すぐ止めてメモリを返す (NFR-206)
        let marks: Vec<JobId> = self
            .jobs
            .iter()
            .filter(|(_, p)| matches!(p, JobPurpose::Marks(d, _) if *d == doc))
            .map(|(id, _)| *id)
            .collect();
        for j in marks {
            self.cancel_job(j);
        }
        if let Some((j, _)) = d.saving {
            // 走っている保存は最後まで行う (結果は捨てる)
            self.jobs.remove(&j);
        }
        self.timers.retain(|_, p| *p != TimerPurpose::Swap(doc));
        self.emit(ServiceEffect::DocClosed(doc));
    }
}

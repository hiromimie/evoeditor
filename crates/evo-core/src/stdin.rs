//! 標準入力から開く (v0.6.16。04 §8.9、ADR-0096)。

use evo_ui::{Message, ViewId};

use crate::core::{Core, Env, JobPurpose};
use crate::document::DocState;
use crate::encoding::TextEncoding;
use crate::jobs::{DocId, JobId, JobKind, ServiceEffect, StdinRead};
use crate::sanitize::sanitize;

impl Core {
    /// 標準入力を読んで、名前のない文書に入れる。2回目からは読むものがないので、シェルの側が
    /// 空の結果を返す。
    pub(crate) fn open_stdin(
        &mut self,
        encoding: Option<TextEncoding>,
        background: bool,
        env: &Env<'_>,
    ) {
        self.target = None;
        let reuse = !background && self.cur_view().source.is_none() && self.main().is_pristine();
        let doc = if reuse {
            self.main_id()
        } else {
            let doc = self.new_document();
            let vid = ViewId(self.alloc());
            self.views.insert(vid, self.new_view(vid, doc));
            if background {
                self.pane_mut().tabs.push(vid);
            } else {
                self.open_tab(vid);
            }
            doc
        };
        let job = self.start_job(doc, JobKind::ReadStdin { encoding }, JobPurpose::Stdin);
        if let Some(d) = self.docs.get_mut(&doc) {
            d.state = DocState::Loading {
                job,
                done: 0,
                total: 0,
            };
        }
        self.ensure_visible(env);
        self.redraw = true;
    }

    /// 標準入力を読んでいる文書のジョブ。
    pub(crate) fn stdin_job(&self, doc: DocId) -> Option<JobId> {
        match self.docs.get(&doc)?.state {
            DocState::Loading { job, .. }
                if matches!(self.jobs.get(&job), Some(JobPurpose::Stdin)) =>
            {
                Some(job)
            }
            _ => None,
        }
    }

    /// 標準入力の読み込みを止め、そこまでに届いた分を使う。読んでいなければ `false`。
    pub(crate) fn stop_stdin(&mut self) -> bool {
        let jobs: Vec<JobId> = self
            .jobs
            .iter()
            .filter(|(_, p)| matches!(p, JobPurpose::Stdin))
            .map(|(id, _)| *id)
            .collect();
        // 目的は残す。シェルが、そこまでの分を結果として返す
        for id in &jobs {
            self.emit(ServiceEffect::CancelJob(*id));
        }
        !jobs.is_empty()
    }

    /// 読み終えた (止めたときは、そこまでの分)。
    pub(crate) fn stdin_done(&mut self, r: StdinRead, env: &Env<'_>) {
        let roundtrip = r.loaded.roundtrip_error;
        let empty = r.loaded.text.len_bytes() == 0;
        let long = r.loaded.max_line_len >= crate::jobs::PREBUILD_MIN_LINE;
        self.apply_loaded(crate::jobs::Loaded {
            // ファイルへ書き戻すものではないので、読み取り専用にはしない
            roundtrip_error: None,
            mixed_codes: None,
            ..r.loaded
        });
        let d = self.main_mut();
        d.record = None;
        if !empty {
            // もう一度は読めないので、未保存として扱う
            d.saved_state = None;
            d.last_edit = Some(env.now);
        }
        let id = d.id;
        self.on_doc_loaded(id, long, env);
        self.schedule_swap(env);
        if let Some(e) = r.error {
            self.warn(Message::new("notice-stdin-failed").arg("reason", sanitize(&e)));
        } else if let Some(pos) = roundtrip {
            let (line, column) = crate::render::line_col(&self.main().text, pos);
            self.warn(
                Message::new("notice-stdin-roundtrip")
                    .arg("line", line)
                    .arg("column", column),
            );
        } else if r.binary {
            self.warn(Message::new("notice-stdin-binary"));
        } else if r.too_large {
            self.warn(Message::new("notice-stdin-too-large"));
        } else if r.stopped {
            self.notice_info(Message::new("notice-stdin-stopped"));
        } else if empty {
            self.notice_info(Message::new("notice-stdin-empty"));
        }
        self.redraw = true;
    }
}

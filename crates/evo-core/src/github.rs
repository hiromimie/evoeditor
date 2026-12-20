//! GitHub へのサインイン (v0.5。05 §2.9、06 §6.10、ADR-0071)。
//!
//! device flow の通信とトークンの保存は evo-app のジョブ。ここでは確認の枠と知らせを扱う。

use evo_ui::{ClipboardRequest, Effect, Message, Notice, StatusItem};

use crate::core::{Core, JobPurpose};
use crate::jobs::{GithubCode, JobId, JobKind, JobOutcome};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState};

/// GitHub のジョブの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GithubJob {
    /// サインイン
    SignIn,
    /// サインアウト
    SignOut,
    /// 状態
    Status,
}

/// サインインの状態。
#[derive(Debug, Clone, Default)]
pub(crate) struct GithubState {
    /// 動いているジョブ
    job: Option<(JobId, GithubJob)>,
    /// 示しているコード
    code: Option<GithubCode>,
}

impl Core {
    /// `github.sign_in`、`github.sign_out`、`github.status`。
    pub(crate) fn github_command(&mut self, job: GithubJob) {
        if self.github.job.is_some() {
            self.info("notice-github-busy");
            return;
        }
        let kind = match job {
            GithubJob::SignIn => JobKind::GithubSignIn,
            GithubJob::SignOut => JobKind::GithubSignOut,
            GithubJob::Status => JobKind::GithubStatus,
        };
        let doc = self.main_id();
        let id = self.start_job(doc, kind, JobPurpose::Github);
        self.github.job = Some((id, job));
        self.github.code = None;
        self.redraw = true;
    }

    /// 状態表示の項目。
    pub(crate) fn github_status_items(&self) -> Vec<StatusItem> {
        match self.github.job {
            Some((_, GithubJob::SignIn)) if self.github.code.is_none() => {
                vec![StatusItem::Job(Message::new("status-github-connecting"))]
            }
            Some((_, GithubJob::SignIn)) => {
                vec![StatusItem::Job(Message::new("status-github-waiting"))]
            }
            _ => Vec::new(),
        }
    }

    /// 途中の結果 (コードが届いた)。
    pub(crate) fn github_partial(&mut self, id: JobId, outcome: JobOutcome) {
        if !self.github.job.is_some_and(|(j, _)| j == id) {
            return;
        }
        if let JobOutcome::GithubCode(code) = outcome {
            // コードはクリップボードにも写す (05 §2.9)
            self.emit_ui(Effect::Clipboard(ClipboardRequest::Write(
                code.user_code.clone(),
            )));
            self.github.code = Some(code);
            self.github_show_code();
        }
    }

    /// コードを示す確認の枠。
    fn github_show_code(&mut self) {
        let Some(code) = &self.github.code else {
            return;
        };
        let mut c = ConfirmState::new(
            Message::new("confirm-github-code")
                .arg("code", sanitize(&code.user_code))
                .arg("url", sanitize(&code.uri)),
            vec![
                (
                    "choice-github-open",
                    ConfirmAction::GithubOpen(code.uri.clone()),
                ),
                ("choice-github-stop", ConfirmAction::GithubStop),
            ],
        );
        c.doc = None;
        self.confirms
            .retain(|c| !matches!(c.cancel, ConfirmAction::GithubStop));
        self.push_confirm(c);
    }

    /// 「ブラウザーで開く」。開いたあとも待ち続ける。
    pub(crate) fn github_open(&mut self, url: String) {
        if url.starts_with("https://") {
            self.emit(crate::jobs::ServiceEffect::OpenUrl(url));
        }
        self.github_show_code();
    }

    /// サインインをやめた。
    pub(crate) fn github_stop(&mut self) {
        if let Some((id, GithubJob::SignIn)) = self.github.job {
            self.github.job = None;
            self.github.code = None;
            self.cancel_job(id);
            self.info("notice-github-cancelled");
        }
    }

    /// ジョブの結果。
    pub(crate) fn github_done(&mut self, id: JobId, outcome: JobOutcome) {
        let Some((job, kind)) = self.github.job else {
            return;
        };
        if job != id {
            return;
        }
        self.github.job = None;
        self.github.code = None;
        self.confirms
            .retain(|c| !matches!(c.cancel, ConfirmAction::GithubStop));
        self.redraw = true;
        match (kind, outcome) {
            (GithubJob::SignIn, JobOutcome::GithubAccount(Ok(Some(a)))) => {
                let id = if a.stored {
                    "notice-github-signed-in"
                } else {
                    "notice-github-signed-in-session"
                };
                self.notify(Notice::info(
                    Message::new(id).arg("login", sanitize(&a.login)),
                ));
            }
            (GithubJob::SignOut, JobOutcome::GithubAccount(Ok(_))) => {
                self.info("notice-github-signed-out");
            }
            (GithubJob::Status, JobOutcome::GithubAccount(Ok(Some(a)))) => {
                self.notify(Notice::info(
                    Message::new("notice-github-status").arg("login", sanitize(&a.login)),
                ));
            }
            (_, JobOutcome::GithubAccount(Ok(None))) => {
                self.info("notice-github-not-signed-in");
            }
            (_, JobOutcome::GithubAccount(Err(m))) => self.notify(Notice::warning(m)),
            _ => {}
        }
    }
}

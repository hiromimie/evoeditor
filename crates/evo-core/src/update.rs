//! 更新の確認と更新 (v0.5。05 §2.10、06 §6.9、ADR-0070)。
//!
//! 調べる、落とす、入れ替えるのは evo-app のジョブ。ここでは確認の枠と状態表示を扱う。

use std::time::{Duration, Instant};

use evo_ui::{Message, Notice, StatusItem};

use crate::core::{Core, JobPurpose, TimerPurpose};
use crate::jobs::{JobId, JobKind, JobOutcome, UpdateFound};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState};

/// 起動から調べるまでの間 (06 §6.9)。
const START_DELAY: Duration = Duration::from_secs(5);

/// 確認の枠に出すリリースノートの行の数 (05 §2.10)。
const NOTE_LINES: usize = 10;

/// 今の段階。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// 調べている (起動のときの確認か)
    Checking { auto: bool },
    /// 落としている
    Installing,
}

/// 更新の状態。
#[derive(Debug, Clone, Default)]
pub(crate) struct UpdateState {
    /// 動いているジョブ
    job: Option<(JobId, Phase)>,
    /// 起動のときの確認で見つけた版 (状態表示に出す)
    available: Option<String>,
    /// 落とした量と全体の量
    progress: Option<(u64, Option<u64>)>,
}

impl Core {
    /// 製品の名前と版 (`0.6.27`) を渡す。文言に出す (ADR-0109、ADR-0116)。
    pub fn set_product(&mut self, name: &str, version: &str) {
        self.product_name = name.to_owned();
        self.product_version = version.to_owned();
    }

    /// 今の版 (`v0.5.0` の形)。
    fn version_tag(&self) -> String {
        format!("v{}", self.product_version)
    }

    /// 起動のときの確認を予約する (`update.check_on_start` が真のときだけ。06 §6.9)。
    pub fn schedule_update_check(&mut self, now: Instant) {
        if self.settings.update_check_on_start {
            self.set_timer(TimerPurpose::UpdateCheck, now + START_DELAY);
        }
    }

    /// `app.check_update`。`auto` は起動のときの確認。
    pub(crate) fn update_check(&mut self, auto: bool) {
        if self.update.job.is_some() {
            if !auto {
                self.info("notice-update-busy");
            }
            return;
        }
        let doc = self.main_id();
        let id = self.start_job(doc, JobKind::UpdateCheck { auto }, JobPurpose::Update);
        self.update.job = Some((id, Phase::Checking { auto }));
        self.redraw = true;
    }

    /// 状態表示の項目。
    pub(crate) fn update_status_items(&self) -> Vec<StatusItem> {
        match self.update.job {
            Some((_, Phase::Checking { auto: false })) => {
                vec![StatusItem::Job(Message::new("status-update-checking"))]
            }
            Some((_, Phase::Installing)) => vec![StatusItem::Job(
                Message::new("status-update-downloading").arg("progress", self.progress_text()),
            )],
            _ => self
                .update
                .available
                .as_ref()
                .map(|v| {
                    StatusItem::Job(
                        Message::new("status-update-available").arg("version", v.clone()),
                    )
                })
                .into_iter()
                .collect(),
        }
    }

    fn progress_text(&self) -> String {
        let mb = |b: u64| format!("{:.1}", b as f64 / 1_048_576.0);
        match self.update.progress {
            Some((done, Some(total))) if total > 0 => {
                format!("{} / {} MB", mb(done), mb(total))
            }
            Some((done, _)) => format!("{} MB", mb(done)),
            None => "…".to_string(),
        }
    }

    /// 落としている間の進み具合。
    pub(crate) fn update_progress(&mut self, id: JobId, done: u64, total: Option<u64>) {
        if self.update.job.is_some_and(|(j, _)| j == id) {
            self.update.progress = Some((done, total));
            let text = self.progress_text();
            for c in &mut self.confirms {
                if matches!(c.cancel, ConfirmAction::UpdateStop) {
                    c.message =
                        Message::new("confirm-update-downloading").arg("progress", text.clone());
                }
            }
            self.redraw = true;
        }
    }

    /// ジョブの結果。
    pub(crate) fn update_done(&mut self, id: JobId, outcome: JobOutcome) {
        let Some((job, phase)) = self.update.job else {
            return;
        };
        if job != id {
            return;
        }
        self.update.job = None;
        self.update.progress = None;
        self.redraw = true;
        match (phase, outcome) {
            (Phase::Checking { auto: true }, JobOutcome::UpdateChecked(Ok(Some(f)))) => {
                self.update.available = Some(f.tag);
            }
            (Phase::Checking { auto: true }, _) => {} // 起動のときの確認は、失敗を知らせない
            (Phase::Checking { .. }, JobOutcome::UpdateChecked(Ok(Some(f)))) => self.ask_update(f),
            (Phase::Checking { .. }, JobOutcome::UpdateChecked(Ok(None))) => {
                self.update.available = None;
                self.notify(Notice::info(
                    Message::new("notice-update-latest").arg("version", self.version_tag()),
                ));
            }
            (Phase::Checking { .. }, JobOutcome::UpdateChecked(Err(m))) => {
                self.notify(Notice::warning(m));
            }
            (Phase::Installing, JobOutcome::UpdateInstalled(r)) => {
                self.confirms
                    .retain(|c| !matches!(c.cancel, ConfirmAction::UpdateStop));
                match r {
                    Ok(tag) => {
                        self.update.available = None;
                        self.notify(Notice::info(
                            Message::new("notice-update-done").arg("version", sanitize(&tag)),
                        ));
                    }
                    Err(m) => self.notify(Notice::error(m)),
                }
            }
            _ => {}
        }
    }

    /// 新しい版を見つけたときの確認の枠 (05 §2.10)。
    fn ask_update(&mut self, f: UpdateFound) {
        let mut choices = vec![
            (
                "choice-update-page",
                ConfirmAction::UpdatePage(f.page.clone()),
            ),
            ("choice-cancel", ConfirmAction::Cancel),
        ];
        let message = match &f.package_command {
            // パッケージで入れたときは、自分では入れ替えない (ADR-0091)
            Some(_) => Message::new("confirm-update-package"),
            None => {
                choices.insert(
                    0,
                    (
                        "choice-update-install",
                        ConfirmAction::UpdateInstall(f.tag.clone()),
                    ),
                );
                Message::new("confirm-update")
            }
        };
        let mut c = ConfirmState::new(
            message
                .arg("current", self.version_tag())
                .arg("version", sanitize(&f.tag)),
            choices,
        );
        // コマンドは途中で折り返さないよう、ノートの前に1行で出す
        let command = f.package_command.iter().flat_map(|c| [c.as_str(), ""]);
        let notes = f
            .notes
            .lines()
            .map(|l| l.trim_end())
            .skip_while(|l| l.is_empty())
            .take(NOTE_LINES);
        c.details = command.chain(notes).map(sanitize).collect();
        c.doc = None;
        self.push_confirm(c);
    }

    /// 「更新する」を選んだ。
    pub(crate) fn update_install(&mut self, tag: String) {
        if self.update.job.is_some() {
            self.info("notice-update-busy");
            return;
        }
        let doc = self.main_id();
        let id = self.start_job(doc, JobKind::UpdateInstall { tag }, JobPurpose::Update);
        self.update.job = Some((id, Phase::Installing));
        self.update.progress = None;
        let mut c = ConfirmState::new(
            Message::new("confirm-update-downloading").arg("progress", "…"),
            vec![("choice-update-stop", ConfirmAction::UpdateStop)],
        );
        c.doc = None;
        self.push_confirm(c);
    }

    /// 落としている途中で止めた。
    pub(crate) fn update_stop(&mut self) {
        if let Some((id, Phase::Installing)) = self.update.job.take() {
            self.cancel_job(id);
            self.update.progress = None;
            self.info("notice-update-cancelled");
            self.redraw = true;
        }
    }

    /// 「リリースのページを開く」。
    pub(crate) fn update_open_page(&mut self, url: String) {
        if url.starts_with("https://") {
            self.emit(crate::jobs::ServiceEffect::OpenUrl(url));
        }
    }
}

//! ジョブが終わりを返せなかったときの結果 (05 §6.2、ADR-0090)。
//!
//! ジョブの途中で落ちたとき、スレッドを起こせなかったときに、evo-app がここで決めた結果を
//! Core に返す。待ったままになる文書や一覧をなくすため、すべての種類をここに並べる
//! (`_` でまとめない。種類を足したときに書き忘れると、ビルドが通らない)。

use evo_ui::{Message, Notice};

use crate::jobs::{
    ExternalState, FileOpError, GitError, GitMissing, JobKind, JobOutcome, LoadError,
    ProjectSummary, ReplaceAllError, ReplaceSummary, SaveFailKind, SaveFailure, ScanSummary,
    StdinRead,
};
use crate::sanitize::sanitize;
use crate::search::Matches;

/// 終わりを返せなかったジョブの代わりの結果。
#[derive(Debug, Clone)]
pub struct BrokenJob {
    /// Core に返す結果
    pub outcome: JobOutcome,
    /// 結果だけでは失敗が利用者に伝わらないときの知らせ
    pub notice: Option<Notice>,
}

impl JobKind {
    /// 途中で終わったときの結果。`reason` は落ちたわけ (制御文字を除く前でよい)。
    pub fn broken(&self, reason: &str) -> BrokenJob {
        let text = reason.to_owned();
        let message = || Message::new("notice-job-broken").arg("reason", sanitize(reason));
        let told = |outcome| BrokenJob {
            outcome,
            notice: None,
        };
        let silent = |outcome| BrokenJob {
            outcome,
            notice: Some(Notice::error(message())),
        };
        match self {
            Self::Load(_) => told(JobOutcome::LoadFailed(LoadError::Other(text))),
            Self::ReadStdin { .. } => told(JobOutcome::Stdin(Box::new(StdinRead::failed(text)))),
            Self::Follow { .. } => {
                told(JobOutcome::Follow(crate::follow::FollowStep::Failed(text)))
            }
            Self::Filter(_) => told(JobOutcome::Filtered(Err(
                crate::filter::FilterFailure::Start(text),
            ))),
            Self::ListTasks { .. } => told(JobOutcome::TaskList(Vec::new(), vec![message()])),
            Self::RunTask(_) => told(JobOutcome::TaskEnded(crate::tasks::TaskEnd {
                code: None,
                stopped: false,
                error: Some(text),
                elapsed: std::time::Duration::ZERO,
            })),
            Self::Save(_) => told(JobOutcome::SaveFailed(SaveFailure {
                kind: SaveFailKind::Plain {
                    suggest_save_as: true,
                },
                message: Message::new("save-failed-broken").arg("reason", sanitize(reason)),
            })),
            Self::CheckExternal { .. } => silent(JobOutcome::External(ExternalState::Unchanged)),
            Self::Search { .. } => silent(JobOutcome::Matches(Matches::default())),
            Self::ReplaceAll { .. } => {
                told(JobOutcome::ReplaceAll(Err(ReplaceAllError::Pattern(text))))
            }
            Self::Diff { .. } | Self::DiffTexts { .. } => told(JobOutcome::DiffFailed(message())),
            Self::ListDir { .. } => told(JobOutcome::Listed(Err(text))),
            Self::FileInfo(_) => told(JobOutcome::FileInfo(Err(text))),
            Self::CompareFolders { .. } => told(JobOutcome::FoldersCompared(Err(text))),
            Self::UpdatePlaces(_) | Self::UpdateTrust { .. } => {
                told(JobOutcome::Written(Err(text)))
            }
            // どこまで終わったか分からないので、全部を失敗にする (読み直せば今の形が出る)
            Self::FileOps(ops) => told(JobOutcome::FileOpsDone(vec![
                Err(FileOpError::Other(text));
                ops.len()
            ])),
            Self::Volumes => silent(JobOutcome::Volumes(Vec::new())),
            Self::VolumeLabel(_) => silent(JobOutcome::VolumeLabel(None)),
            Self::SearchProject(_) => told(JobOutcome::ProjectDone(ProjectSummary {
                error: Some(text),
                ..Default::default()
            })),
            Self::ListFiles(_) => silent(JobOutcome::FileListDone(true)),
            Self::ReplaceInFiles(_) | Self::ConvertFiles(_) => {
                silent(JobOutcome::Replaced(ReplaceSummary::default()))
            }
            Self::ScanFolder(_) => told(JobOutcome::FolderScanned(
                Vec::new(),
                ScanSummary {
                    error: Some(text),
                    ..Default::default()
                },
            )),
            Self::CompletePath { .. } => silent(JobOutcome::PathNames(Vec::new())),
            // 待っているものがない種類。空の結果を返すと「なかった」に見えるので、知らせるだけにする
            Self::Marks { .. }
            | Self::ListHistory(_)
            | Self::FindUnencodable { .. }
            | Self::CountChars { .. }
            | Self::FindName(_)
            | Self::ExtractLines(_)
            | Self::CheckCharacters(_)
            | Self::Table { .. }
            | Self::EditorConfig(_)
            | Self::GitMarks { .. } => silent(JobOutcome::Cancelled),
            Self::GitProbe(_) => silent(JobOutcome::GitProbe(false)),
            Self::GitDiscover(_) => told(JobOutcome::GitRepo(Err(GitMissing::Broken(text)))),
            Self::GitStatus(_) => silent(JobOutcome::GitStatus(Err(text))),
            Self::GitBase { .. } => silent(JobOutcome::GitBase(Err(text))),
            Self::GitRun { .. } => told(JobOutcome::GitRan(Err(GitError::Other(text)))),
            Self::UpdateCheck { .. } => told(JobOutcome::UpdateChecked(Err(message()))),
            Self::UpdateInstall { .. } => told(JobOutcome::UpdateInstalled(Err(message()))),
            Self::GithubSignIn | Self::GithubSignOut | Self::GithubStatus => {
                told(JobOutcome::GithubAccount(Err(message())))
            }
        }
    }
}

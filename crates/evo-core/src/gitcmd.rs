//! Git の操作の性質 (04 §10.6.1、ADR-0092)。
//!
//! 操作の後に何を読み直すか、未保存の文書を先に確かめるか、remote と通信するかを、ここの
//! 1つの `match` で決める。`_` を使わないので、`GitCmd` に操作を足すと、ここを書くまで
//! ビルドできない。

use crate::jobs::{GitCmd, GitResetMode};

/// 遠くと通信する操作の種類 (状態表示と `git.cancel`。04 §10.6)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitRemoteOp {
    /// fetch
    Fetch,
    /// push
    Push,
    /// pull (v0.6)
    Pull,
}

/// 操作が変えるもの (終わった後に読み直すもの)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitTouches {
    /// 何も変えない
    Nothing,
    /// index だけ (状態と差分を読み直す)
    Index,
    /// 履歴、枝、作業ツリーなど (開いている一覧と、文書の外部の変更も読み直す)
    All,
}

/// 操作の性質。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitTraits {
    /// 変えるもの
    pub touches: GitTouches,
    /// 作業ツリーのファイルを書き換えるか (未保存の文書を先に確かめ、1つずつ行う。ADR-0075)
    pub rewrites: bool,
    /// 遠くと通信するか (進み具合を出し、GitHub の資格情報を渡す。04 §10.7.1)
    pub remote: Option<GitRemoteOp>,
}

impl GitCmd {
    /// 操作の性質。
    pub fn traits(&self) -> GitTraits {
        use GitRemoteOp::{Fetch, Pull, Push};
        let of = |touches, rewrites, remote| GitTraits {
            touches,
            rewrites,
            remote,
        };
        let reads = of(GitTouches::Nothing, false, None);
        let index = of(GitTouches::Index, false, None);
        let changes = of(GitTouches::All, false, None);
        let rewrites = of(GitTouches::All, true, None);
        let remote = |op| of(GitTouches::All, false, Some(op));
        match self {
            // 読むだけ
            Self::Branches
            | Self::Stashes
            | Self::ShowCommit(_)
            | Self::Blobs { .. }
            | Self::HeadMessage
            | Self::GitFileMessage(_)
            | Self::Untracked
            | Self::IsTracked(_)
            | Self::Log { .. }
            | Self::Compare { .. }
            | Self::Blame { .. }
            | Self::Tags
            | Self::Remotes
            | Self::Identity
            | Self::Pushed(_)
            | Self::RebaseTodo(_)
            | Self::RebaseStop
            | Self::Reflog(_)
            | Self::Worktrees
            | Self::WorktreeChanges(_)
            | Self::Bisect
            | Self::PatchInfo(_)
            | Self::Sparse
            | Self::SparseIgnored(_)
            | Self::Lfs => reads,
            // 読むだけだが、remote に尋ねる
            Self::LfsLocks => of(GitTouches::Nothing, false, Some(Fetch)),
            // ファイルとハンクのステージは続けて行うので、一覧までは読み直さない
            Self::StageFile(_) | Self::UnstageFile(_) | Self::StageText { .. } => index,
            Self::SetUpstream(_)
            | Self::BranchRename { .. }
            | Self::BranchDelete { .. }
            | Self::StashDrop(_)
            | Self::Clean { .. }
            | Self::Commit { .. }
            | Self::StageAll
            | Self::UnstageAll
            | Self::StagePaths(_)
            | Self::UnstagePaths(_)
            | Self::Resolve { .. }
            | Self::Ignore { .. }
            | Self::TagCreate { .. }
            | Self::TagDelete(_)
            | Self::RemoteAdd { .. }
            | Self::RemoteRemove(_)
            | Self::RemoteRename { .. }
            | Self::RemoteSetUrl { .. }
            | Self::Init
            | Self::SetIdentity { .. }
            | Self::RewordContinue(_)
            | Self::WorktreeAdd { .. }
            | Self::WorktreeRemove { .. }
            | Self::WorktreePrune
            | Self::WorktreeLock { .. }
            | Self::FormatPatch { .. }
            | Self::DiffPatch { .. }
            | Self::LfsInstall => changes,
            Self::BranchCreate { .. }
            | Self::Switch { .. }
            | Self::SwitchDetach(_)
            | Self::Merge { .. }
            | Self::Continue(_)
            | Self::Abort(_)
            | Self::Skip(_)
            | Self::StashPush { .. }
            | Self::StashApply { .. }
            | Self::Discard { .. }
            | Self::TakeSide { .. }
            | Self::Rebase(_)
            | Self::RebaseInteractive { .. }
            | Self::CherryPick(_)
            | Self::Revert(_)
            | Self::BisectStart { .. }
            | Self::BisectMark(_)
            | Self::PatchApply { .. }
            | Self::PatchAm(_)
            | Self::SparseSet(_)
            | Self::SparseDisable
            | Self::LfsTrack { .. } => rewrites,
            Self::Reset { mode, .. } => match mode {
                GitResetMode::Hard => rewrites,
                GitResetMode::Soft | GitResetMode::Mixed => changes,
            },
            Self::Pull(_) => of(GitTouches::All, true, Some(Pull)),
            Self::LfsPull => of(GitTouches::All, true, Some(Fetch)),
            Self::Push { .. }
            | Self::PushForce
            | Self::RemoteBranchDelete { .. }
            | Self::TagPush(_)
            | Self::TagDeleteRemote(_) => remote(Push),
            Self::Fetch { .. }
            | Self::FetchAll { .. }
            | Self::Clone { .. }
            | Self::SubmoduleUpdate
            | Self::SubmoduleAdd { .. }
            | Self::LfsLock { .. }
            | Self::LfsPrune => remote(Fetch),
        }
    }
}

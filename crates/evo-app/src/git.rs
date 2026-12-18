//! Git のジョブ (04 §10)。evo-vcs の結果を Core の型にする。

use std::path::Path;

use evo_core::encoding::{TextEncoding, decode_all};
use evo_core::jobs::{GitChange, GitChangeKind, GitHead, GitInfo, GitRepo};
use evo_text::Text;

/// フォルダから上へたどってリポジトリを探す。
pub fn discover(dir: &Path) -> Option<GitRepo> {
    evo_vcs::discover(dir).map(|r| GitRepo {
        workdir: r.workdir,
        git_dir: r.git_dir,
    })
}

fn changes(v: Vec<evo_vcs::Change>) -> Vec<GitChange> {
    v.into_iter()
        .map(|c| GitChange {
            path: c.path,
            kind: match c.kind {
                evo_vcs::ChangeKind::Added => GitChangeKind::Added,
                evo_vcs::ChangeKind::Modified => GitChangeKind::Modified,
                evo_vcs::ChangeKind::Deleted => GitChangeKind::Deleted,
                evo_vcs::ChangeKind::Untracked => GitChangeKind::Untracked,
            },
        })
        .collect()
}

/// ブランチと変更の一覧。
pub fn status(workdir: &Path) -> Result<GitInfo, String> {
    let head = match evo_vcs::head(workdir).map_err(|e| e.to_string())? {
        evo_vcs::Head::Branch(b) => GitHead::Branch(b),
        evo_vcs::Head::Detached(h) => GitHead::Detached(h),
        evo_vcs::Head::Unborn(b) => GitHead::Unborn(b),
    };
    let st = evo_vcs::status(workdir).map_err(|e| e.to_string())?;
    Ok(GitInfo {
        head,
        staged: changes(st.staged),
        unstaged: changes(st.unstaged),
    })
}

/// index にある内容を、文書の文字コードで読む (BOM は除く)。
pub fn base(workdir: &Path, path: &Path, encoding: TextEncoding) -> Result<Option<Text>, String> {
    let Some(bytes) = evo_vcs::index_blob(workdir, path).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    if bytes.len() > evo_core::git::MARKS_MAX {
        return Err("too large".into());
    }
    let (s, _) = decode_all(encoding, &bytes);
    let s = s.strip_prefix('\u{feff}').unwrap_or(&s);
    Ok(Some(Text::from_str(s)))
}

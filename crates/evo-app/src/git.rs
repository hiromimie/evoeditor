//! Git のジョブ (04 §10)。evo-vcs の結果を Core の型にする。

use std::path::Path;

use evo_core::encoding::{StreamEncoder, TextEncoding, decode_all};
use evo_core::jobs::{
    DiffResult, GitChange, GitChangeKind, GitError, GitHead, GitInfo, GitRepo, JobOutcome,
};
use evo_text::Text;
use evo_ui::Message;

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
                evo_vcs::ChangeKind::Conflicted => GitChangeKind::Conflicted,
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

/// 内容を文書の文字コードで読む (BOM は除く)。
fn decode(bytes: &[u8], encoding: TextEncoding) -> Text {
    let (s, _) = decode_all(encoding, bytes);
    let s = s.strip_prefix('\u{feff}').unwrap_or(&s);
    Text::from_str(s)
}

/// index にある内容を、文書の文字コードで読む。
pub fn base(workdir: &Path, path: &Path, encoding: TextEncoding) -> Result<Option<Text>, String> {
    let Some(bytes) = evo_vcs::index_blob(workdir, path).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    if bytes.len() > evo_core::git::MARKS_MAX {
        return Err("too large".into());
    }
    Ok(Some(decode(&bytes, encoding)))
}

fn error(e: evo_vcs::Error) -> GitError {
    match e {
        evo_vcs::Error::Locked => GitError::Locked,
        evo_vcs::Error::NoIdentity => GitError::NoIdentity,
        evo_vcs::Error::Signing => GitError::Signing,
        evo_vcs::Error::NothingStaged => GitError::NothingStaged,
        other => GitError::Other(other.to_string()),
    }
}

/// 作業ツリーのファイルをステージする。
pub fn stage(workdir: &Path, path: &Path) -> Result<(), GitError> {
    evo_vcs::stage_path(workdir, path).map_err(error)
}

/// ステージを取り消す。
pub fn unstage(workdir: &Path, path: &Path) -> Result<(), GitError> {
    evo_vcs::unstage_path(workdir, path).map_err(error)
}

/// 本文を文書の文字コードにして index に書く。
pub fn stage_text(
    workdir: &Path,
    path: &Path,
    text: &Text,
    encoding: TextEncoding,
    bom: bool,
) -> Result<(), GitError> {
    let mut out = Vec::with_capacity(text.len_bytes() + 4);
    if bom {
        out.extend_from_slice(encoding.bom_bytes());
    }
    let mut enc = StreamEncoder::new(encoding);
    enc.encode(&text.to_string_lossless(), true, &mut out)
        .map_err(|_| GitError::Unencodable)?;
    evo_vcs::stage_content(workdir, path, &out).map_err(error)
}

/// index の内容でコミットする。
pub fn commit(workdir: &Path, message: &str) -> Result<String, GitError> {
    evo_vcs::commit(workdir, message).map_err(error)
}

/// index の内容の改行を、本文の改行にそろえる。
///
/// index の内容は作業ツリーの形 (`core.autocrlf` などで変換した後) で読むので、
/// 設定と違う改行のまま置いたファイルでは、全部の行が変わって見える。変更行の印と
/// 同じく改行の違いは変更にしない (04 §10.4)。本文の改行が1種類のときだけそろえる。
fn match_eol(left: Text, text: &Text) -> Text {
    let c = text.count_eols();
    let crlf = match (c.crlf, c.lf, c.cr) {
        (n, 0, 0) if n > 0 => true,
        (0, n, 0) if n > 0 => false,
        _ => return left,
    };
    let l = left.count_eols();
    if (crlf && l.lf == 0 && l.cr == 0) || (!crlf && l.crlf == 0) {
        return left;
    }
    let lf = left.to_string_lossless().replace("\r\n", "\n");
    if crlf {
        Text::from_str(&lf.replace('\n', "\r\n"))
    } else {
        Text::from_str(&lf)
    }
}

/// Git の差分 (`staged` が偽なら index と本文、真なら HEAD と index)。
pub fn diff(
    workdir: &Path,
    path: &Path,
    encoding: TextEncoding,
    staged: bool,
    text: &Text,
) -> JobOutcome {
    let rel = evo_core::paths::relative(path, workdir).unwrap_or_else(|| path.to_path_buf());
    let show = evo_core::sanitize::sanitize(&rel.to_string_lossy());
    let fail = |e: evo_vcs::Error| {
        JobOutcome::DiffFailed(
            Message::new("diff-failed")
                .arg("path", show.clone())
                .arg("reason", evo_core::sanitize::sanitize(&e.to_string())),
        )
    };
    let index = match evo_vcs::index_blob(workdir, path) {
        Ok(b) => b.map(|b| decode(&b, encoding)).unwrap_or_default(),
        Err(e) => return fail(e),
    };
    let (left, right, title) = if staged {
        let head = match evo_vcs::head_blob(workdir, path) {
            Ok(b) => b.map(|b| decode(&b, encoding)).unwrap_or_default(),
            Err(e) => return fail(e),
        };
        (head, Some(index), "diff-title-git-staged")
    } else {
        (match_eol(index, text), None, "diff-title-git-unstaged")
    };
    let view = evo_core::diff::build_view(&left, right.as_ref().unwrap_or(text));
    JobOutcome::Diff(Box::new(DiffResult {
        view,
        title: Message::new(title).arg("path", show),
        left,
        right,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_eol_follows_the_text() {
        let crlf = Text::from_str("a\r\nb\r\n");
        let lf = Text::from_str("a\nb\n");
        let s = |t: Text| t.to_string_lossless();
        assert_eq!(s(match_eol(crlf.clone(), &lf)), "a\nb\n");
        assert_eq!(s(match_eol(lf.clone(), &crlf)), "a\r\nb\r\n");
        assert_eq!(s(match_eol(crlf.clone(), &crlf)), "a\r\nb\r\n");
        // 本文の改行が混ざっているとき、改行がないときはそのまま
        let mixed = Text::from_str("a\r\nb\n");
        assert_eq!(s(match_eol(crlf.clone(), &mixed)), "a\r\nb\r\n");
        assert_eq!(s(match_eol(crlf, &Text::from_str("a"))), "a\r\nb\r\n");
    }
}

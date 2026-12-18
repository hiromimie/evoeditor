//! evo-vcs: Git の手元の操作 (04 §10、ADR-0056)。
//!
//! gix だけを使い、外部の git は呼ばない。フックは動かさない (NFR-307)。evo-app がジョブの
//! スレッドで呼ぶ。パスは絶対パスで受け渡す。

use std::path::{Path, PathBuf};

use gix::bstr::{BStr, BString, ByteSlice};

/// Git の操作の失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// リポジトリでない
    NotRepository,
    /// index がほかのプログラムにロックされている (`index.lock` がある)
    Locked,
    /// `user.name` か `user.email` がない
    NoIdentity,
    /// 署名 (`commit.gpgsign`) が有効 (v0.4 は署名できない)
    Signing,
    /// ステージした変更がない
    NothingStaged,
    /// その他 (gix の文)
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotRepository => f.write_str("not a repository"),
            Error::Locked => f.write_str("index is locked"),
            Error::NoIdentity => f.write_str("user.name or user.email is not set"),
            Error::Signing => f.write_str("commit.gpgsign is enabled"),
            Error::NothingStaged => f.write_str("nothing staged"),
            Error::Other(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}

fn other(e: impl std::fmt::Display) -> Error {
    Error::Other(e.to_string())
}

/// 結果。
pub type Result<T> = std::result::Result<T, Error>;

/// リポジトリの場所。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoRoot {
    /// 作業ツリーの一番上
    pub workdir: PathBuf,
    /// `.git` のフォルダ
    pub git_dir: PathBuf,
}

/// HEAD の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// ブランチ (名前)
    Branch(String),
    /// 切り離した HEAD (短いハッシュ)
    Detached(String),
    /// まだコミットのないブランチ (名前)
    Unborn(String),
}

/// 変更の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// 足した
    Added,
    /// 変えた
    Modified,
    /// 消した
    Deleted,
    /// 追跡していない
    Untracked,
    /// 競合している
    Conflicted,
}

/// 1つの変更。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// 絶対パス
    pub path: PathBuf,
    /// 種類
    pub kind: ChangeKind,
}

/// 変更の一覧 (パスの順)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    /// ステージした変更 (HEAD と index)
    pub staged: Vec<Change>,
    /// ステージしていない変更 (index と作業ツリー、未追跡を含む)
    pub unstaged: Vec<Change>,
}

/// `dir` から上へたどってリポジトリを探す。
pub fn discover(dir: &Path) -> Option<RepoRoot> {
    let repo = gix::discover(dir).ok()?;
    let workdir = repo.workdir()?.to_path_buf();
    let workdir = std::path::absolute(&workdir).unwrap_or(workdir);
    Some(RepoRoot {
        workdir,
        git_dir: repo.git_dir().to_path_buf(),
    })
}

/// リポジトリを開く。外部のプログラムを動かさないよう、設定の `filter.*` (clean、smudge、
/// process のドライバ) をメモリの上で取り除く (改行の変換などの組み込みの処理だけを使う)。
fn open(workdir: &Path) -> Result<gix::Repository> {
    let mut repo = gix::open(workdir).map_err(|_| Error::NotRepository)?;
    let mut cfg = repo.config_snapshot_mut();
    let ids: Vec<_> = cfg
        .sections_and_ids_by_name("filter")
        .into_iter()
        .flatten()
        .map(|(_, id)| id)
        .collect();
    for id in ids {
        cfg.remove_section_by_id(id);
    }
    cfg.commit().map_err(other)?;
    Ok(repo)
}

/// 作業ツリーからの相対のパス (区切りは `/`)。
fn rela(repo: &gix::Repository, path: &Path) -> Result<BString> {
    let wd = repo.workdir().ok_or(Error::NotRepository)?;
    let wd = std::path::absolute(wd).unwrap_or_else(|_| wd.to_path_buf());
    let rel = path
        .strip_prefix(&wd)
        .map_err(|_| Error::Other(format!("outside of the repository: {}", path.display())))?;
    let s = rel.to_string_lossy().replace('\\', "/");
    Ok(BString::from(s))
}

/// HEAD の状態。
pub fn head(workdir: &Path) -> Result<Head> {
    let repo = open(workdir)?;
    let head = repo.head().map_err(other)?;
    let short = |id: gix::ObjectId| id.to_hex_with_len(7).to_string();
    if head.is_unborn() {
        let name = head
            .referent_name()
            .map(|n| n.shorten().to_string())
            .unwrap_or_default();
        return Ok(Head::Unborn(name));
    }
    if head.is_detached() {
        let id = head.id().map(|id| short(id.detach())).unwrap_or_default();
        return Ok(Head::Detached(id));
    }
    let name = head
        .referent_name()
        .map(|n| n.shorten().to_string())
        .unwrap_or_default();
    Ok(Head::Branch(name))
}

/// index にある、そのファイルの内容 (作業ツリーの形に変換したもの)。index になければ `None`。
pub fn index_blob(workdir: &Path, path: &Path) -> Result<Option<Vec<u8>>> {
    let repo = open(workdir)?;
    let rel = rela(&repo, path)?;
    let index = repo.index_or_empty().map_err(other)?;
    let Some(entry) = index.entry_by_path(rel.as_ref()) else {
        return Ok(None);
    };
    let blob = repo.find_blob(entry.id).map_err(other)?;
    to_worktree(&repo, rel.as_ref(), &blob.data).map(Some)
}

/// HEAD のコミットにある、そのファイルの内容 (作業ツリーの形)。なければ `None`。
pub fn head_blob(workdir: &Path, path: &Path) -> Result<Option<Vec<u8>>> {
    let repo = open(workdir)?;
    let rel = rela(&repo, path)?;
    let Some((id, _)) = head_entry(&repo, rel.as_ref())? else {
        return Ok(None);
    };
    let blob = repo.find_blob(id).map_err(other)?;
    to_worktree(&repo, rel.as_ref(), &blob.data).map(Some)
}

/// HEAD の木にある項目。
fn head_entry(
    repo: &gix::Repository,
    rel: &BStr,
) -> Result<Option<(gix::ObjectId, gix::objs::tree::EntryMode)>> {
    let tree = match repo.head_tree() {
        Ok(t) => t,
        Err(_) => return Ok(None), // まだコミットがない
    };
    let entry = tree.lookup_entry(rel.split_str("/")).map_err(other)?;
    Ok(entry.map(|e| (e.object_id(), e.mode())))
}

/// Git の中の形から作業ツリーの形へ (改行の変換など)。外部のフィルタは使わない。
fn to_worktree(repo: &gix::Repository, rel: &BStr, data: &[u8]) -> Result<Vec<u8>> {
    let Ok((mut pipe, _)) = repo.filter_pipeline(None) else {
        return Ok(data.to_vec());
    };
    use std::io::Read;
    let out = pipe.convert_to_worktree(
        data,
        rel,
        gix::filter::plumbing::pipeline::convert::to_worktree::Options::default(),
    );
    let mut buf = Vec::new();
    match out {
        Ok(gix::filter::plumbing::pipeline::convert::ToWorktreeOutcome::Unchanged(b)) => {
            buf.extend_from_slice(b)
        }
        Ok(gix::filter::plumbing::pipeline::convert::ToWorktreeOutcome::Buffer(b)) => {
            buf.extend_from_slice(b)
        }
        Ok(gix::filter::plumbing::pipeline::convert::ToWorktreeOutcome::Process(d)) => match d {
            gix::filter::plumbing::driver::apply::MaybeDelayed::Immediate(mut r) => {
                if r.read_to_end(&mut buf).is_err() {
                    return Ok(data.to_vec());
                }
            }
            gix::filter::plumbing::driver::apply::MaybeDelayed::Delayed(_) => {
                return Ok(data.to_vec());
            }
        },
        Err(_) => return Ok(data.to_vec()),
    }
    Ok(buf)
}

/// 変更の一覧。
pub fn status(workdir: &Path) -> Result<Status> {
    let repo = open(workdir)?;
    let wd = std::path::absolute(workdir).unwrap_or_else(|_| workdir.to_path_buf());
    // 区切りを OS のものにする (ツリーや開いている文書のパスと比べる)
    let abs = |p: &BStr| wd.join(p.to_str_lossy().replace('/', std::path::MAIN_SEPARATOR_STR));
    let mut out = Status::default();
    let iter = repo
        .status(gix::progress::Discard)
        .map_err(other)?
        .untracked_files(gix::status::UntrackedFiles::Files)
        .into_iter(None)
        .map_err(other)?;
    for item in iter {
        let item = item.map_err(other)?;
        match item {
            gix::status::Item::IndexWorktree(i) => {
                use gix::status::index_worktree::Item as W;
                match i {
                    W::Modification {
                        rela_path, status, ..
                    } => {
                        use gix::status::plumbing::index_as_worktree::{
                            Change as C, EntryStatus as S,
                        };
                        let kind = match status {
                            S::Change(C::Removed) => ChangeKind::Deleted,
                            S::Conflict { .. } => ChangeKind::Conflicted,
                            S::Change(_) | S::IntentToAdd => ChangeKind::Modified,
                            _ => continue,
                        };
                        out.unstaged.push(Change {
                            path: abs(rela_path.as_ref()),
                            kind,
                        });
                    }
                    W::DirectoryContents { entry, .. } => {
                        if entry.status == gix::dir::entry::Status::Untracked {
                            out.unstaged.push(Change {
                                path: abs(entry.rela_path.as_ref()),
                                kind: ChangeKind::Untracked,
                            });
                        }
                    }
                    W::Rewrite { .. } => {}
                }
            }
            gix::status::Item::TreeIndex(c) => {
                use gix::diff::index::ChangeRef as T;
                let (path, kind) = match c {
                    T::Addition { location, .. } => (location, ChangeKind::Added),
                    T::Deletion { location, .. } => (location, ChangeKind::Deleted),
                    T::Modification { location, .. } => (location, ChangeKind::Modified),
                    T::Rewrite { location, .. } => (location, ChangeKind::Added),
                };
                out.staged.push(Change {
                    path: abs(path.as_ref()),
                    kind,
                });
            }
        }
    }
    out.staged.sort_by(|a, b| a.path.cmp(&b.path));
    out.unstaged.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn check_lock(repo: &gix::Repository) -> Result<()> {
    if repo.git_dir().join("index.lock").exists() {
        return Err(Error::Locked);
    }
    Ok(())
}

fn write_index(repo: &gix::Repository, index: &mut gix::index::File) -> Result<()> {
    index
        .write(
            gix::index::write::Options::default(),
            gix_fs::SharedPermissions::default(),
        )
        .map_err(|e| {
            if repo.git_dir().join("index.lock").exists() {
                Error::Locked
            } else {
                other(e)
            }
        })
}

fn index_mode(kind: gix::objs::tree::EntryKind) -> gix::index::entry::Mode {
    use gix::objs::tree::EntryKind as K;
    match kind {
        K::BlobExecutable => gix::index::entry::Mode::FILE_EXECUTABLE,
        K::Link => gix::index::entry::Mode::SYMLINK,
        K::Commit => gix::index::entry::Mode::COMMIT,
        _ => gix::index::entry::Mode::FILE,
    }
}

/// index の項目を置き換えるか足す。
fn put_entry(
    index: &mut gix::index::File,
    rel: &BStr,
    id: gix::ObjectId,
    mode: gix::index::entry::Mode,
    stat: gix::index::entry::Stat,
) {
    if let Some(e) = index.entry_mut_by_path_and_stage(rel, gix::index::entry::Stage::Unconflicted)
    {
        e.id = id;
        e.mode = mode;
        e.stat = stat;
        return;
    }
    index.dangerously_push_entry(stat, id, gix::index::entry::Flags::empty(), mode, rel);
    index.sort_entries();
}

/// 作業ツリーのファイルをステージする。ファイルがなければ index から消す (削除のステージ)。
pub fn stage_path(workdir: &Path, path: &Path) -> Result<()> {
    let repo = open(workdir)?;
    check_lock(&repo)?;
    let rel = rela(&repo, path)?;
    let mut index = repo.open_index().or_else(|_| empty_index(&repo))?;
    let (mut pipe, _) = repo.filter_pipeline(None).map_err(other)?;
    match pipe
        .worktree_file_to_object(rel.as_ref(), &index)
        .map_err(other)?
    {
        Some((id, kind, _)) => {
            let stat = gix::index::fs::Metadata::from_path_no_follow(path)
                .ok()
                .and_then(|m| gix::index::entry::Stat::from_fs(&m).ok())
                .unwrap_or_default();
            put_entry(&mut index, rel.as_ref(), id, index_mode(kind), stat);
        }
        None => {
            let r: &BStr = rel.as_ref();
            index.remove_entries(|_, p, _| p == r);
        }
    }
    write_index(&repo, &mut index)
}

/// 渡した内容をステージする (ハンク単位のステージ。改行などは作業ツリーの形で渡す)。
pub fn stage_content(workdir: &Path, path: &Path, content: &[u8]) -> Result<()> {
    let repo = open(workdir)?;
    check_lock(&repo)?;
    let rel = rela(&repo, path)?;
    let mut index = repo.open_index().or_else(|_| empty_index(&repo))?;
    let data = {
        let (mut pipe, _) = repo.filter_pipeline(None).map_err(other)?;
        use gix::filter::plumbing::pipeline::convert::ToGitOutcome;
        use std::io::Read;
        let mut buf = Vec::new();
        match pipe
            .convert_to_git(content, Path::new(rel.to_str_lossy().as_ref()), &index)
            .map_err(other)?
        {
            ToGitOutcome::Unchanged(mut r) => {
                r.read_to_end(&mut buf).map_err(other)?;
            }
            ToGitOutcome::Buffer(b) => buf.extend_from_slice(b),
            ToGitOutcome::Process(mut r) => {
                r.read_to_end(&mut buf).map_err(other)?;
            }
        }
        buf
    };
    let id = repo.write_blob(&data).map_err(other)?.detach();
    let mode = index
        .entry_by_path(rel.as_ref())
        .map_or(gix::index::entry::Mode::FILE, |e| e.mode);
    // 作業ツリーと違う内容なので、時刻などは空にして、次の状態で中身を比べさせる
    put_entry(
        &mut index,
        rel.as_ref(),
        id,
        mode,
        gix::index::entry::Stat::default(),
    );
    write_index(&repo, &mut index)
}

/// ステージを取り消す (index の項目を HEAD の内容に戻す。HEAD になければ index から消す)。
pub fn unstage_path(workdir: &Path, path: &Path) -> Result<()> {
    let repo = open(workdir)?;
    check_lock(&repo)?;
    let rel = rela(&repo, path)?;
    let mut index = repo.open_index().or_else(|_| empty_index(&repo))?;
    match head_entry(&repo, rel.as_ref())? {
        Some((id, mode)) => put_entry(
            &mut index,
            rel.as_ref(),
            id,
            index_mode(mode.kind()),
            gix::index::entry::Stat::default(),
        ),
        None => {
            let r: &BStr = rel.as_ref();
            index.remove_entries(|_, p, _| p == r);
        }
    }
    write_index(&repo, &mut index)
}

fn empty_index(repo: &gix::Repository) -> Result<gix::index::File> {
    Ok(gix::index::File::from_state(
        gix::index::State::new(repo.object_hash()),
        repo.index_path(),
    ))
}

/// index の内容でコミットする。HEAD を親にし、今のブランチを進める。フックは動かさない。
/// 返すのは新しいコミットの短いハッシュ。
pub fn commit(workdir: &Path, message: &str) -> Result<String> {
    let repo = open(workdir)?;
    check_lock(&repo)?;
    let config = repo.config_snapshot();
    if config.boolean("commit.gpgsign").unwrap_or(false) {
        return Err(Error::Signing);
    }
    if repo.committer().is_none() || repo.author().is_none() {
        return Err(Error::NoIdentity);
    }
    let st = status(workdir)?;
    if st.staged.is_empty() {
        return Err(Error::NothingStaged);
    }
    let index = repo.index_or_empty().map_err(other)?;
    let mut editor = repo.edit_tree(repo.empty_tree().id).map_err(other)?;
    for e in index.entries() {
        if e.stage() != gix::index::entry::Stage::Unconflicted {
            return Err(Error::Other("unmerged entries in the index".into()));
        }
        let Some(mode) = e.mode.to_tree_entry_mode() else {
            continue;
        };
        let p = e.path(&index);
        editor.upsert(p, mode.kind(), e.id).map_err(other)?;
    }
    let tree = editor.write().map_err(other)?.detach();
    let parents: Vec<gix::ObjectId> = repo
        .head_id()
        .ok()
        .map(|id| id.detach())
        .into_iter()
        .collect();
    let id = repo.commit("HEAD", message, tree, parents).map_err(other)?;
    Ok(id.to_hex_with_len(7).to_string())
}

#[cfg(test)]
mod tests;

//! v0.6.2 のリポジトリの管理 (04 §10.7.5、05 §2.8.1、ADR-0081)。
//!
//! タグ、remote、clone、init、サブモジュール、名前とメール。git を動かすのは evo-app の
//! ジョブ (`JobKind::GitRun`) で、ここは尋ね方と結果の扱いを持つ。

use std::path::{Path, PathBuf};

use evo_ui::{InputKind, Message, Notice};

use crate::commands::Context;
use crate::core::{Core, Env, JobPurpose};
use crate::git::{GitJob, RemoteOp};
use crate::gitlog::valid_rev;
use crate::gitops::{GitAfter, GitConfirm, GitListKind, GitRow};
use crate::jobs::{GitCloneMode, GitCmd, GitRemote, GitTag, JobKind};
use crate::paths::{relative, same, within};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, Field, InputPurpose, InputState};

/// URL に資格情報 (パスワードやトークン) が入っているか (`https://user:secret@host`)。
pub(crate) fn url_has_secret(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    auth.rsplit_once('@').is_some_and(|(u, _)| u.contains(':'))
}

/// clone の入力から URL を作る (GitHub の `owner/repo` の短い形も受ける。04 §10.7.5)。
pub(crate) fn clone_url(input: &str) -> String {
    let s = input.trim();
    let part_ok = |p: &str| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let short = !s.contains("://")
        && !s.contains(['@', ':', '\\'])
        && !s.starts_with(['/', '.'])
        && s.split('/').count() == 2
        && s.split('/').all(part_ok);
    if short {
        let s = s.strip_suffix(".git").unwrap_or(s);
        format!("https://github.com/{s}.git")
    } else {
        s.to_string()
    }
}

/// URL からフォルダの名前を作る (`https://host/a/repo.git` → `repo`)。
pub(crate) fn folder_name(url: &str) -> String {
    let s = url.trim().trim_end_matches(['/', '\\']);
    let last = s.rsplit(['/', '\\', ':']).next().unwrap_or(s);
    let name = last.strip_suffix(".git").unwrap_or(last);
    if name.is_empty() {
        "repo".to_string()
    } else {
        name.to_string()
    }
}

/// タグや remote の名前として受け付けるか (版の名前と同じ規則。細かい規則は git が確かめる)。
fn valid_name(s: &str) -> bool {
    valid_rev(s)
}

/// サブモジュールの名前 (`.git/modules/<名前>` の下の `.git` のフォルダなら)。
pub(crate) fn submodule_name(workdir: &Path, git_dir: &Path) -> Option<String> {
    let mut seen_modules = false;
    for a in git_dir.ancestors().skip(1) {
        match a.file_name().and_then(|n| n.to_str()) {
            Some("modules") => seen_modules = true,
            Some(".git") if seen_modules => {
                return workdir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
            }
            _ => {}
        }
    }
    None
}

impl Core {
    /// v0.6.2 のコマンド。扱ったら真。
    pub(crate) fn git_repo_command(&mut self, id: &str, env: &Env<'_>) -> bool {
        match id {
            "git.tags" => self.git_list_open(GitListKind::Tags),
            "git.tag_create" => self.git_tag_create(),
            "git.tag_delete" => self.git_tag_ask(false),
            "git.tag_delete_remote" => self.git_tag_ask(true),
            "git.tag_push" => match self.git_tag_row() {
                Some(name) => self.git_run(GitCmd::TagPush(name), GitAfter::None),
                None => self.info("notice-git-pick-row"),
            },
            "git.tag_show" => match self.git_tag_row() {
                Some(name) => self.git_list_open(GitListKind::Commit {
                    rev: name,
                    parent: None,
                }),
                None => self.info("notice-git-pick-row"),
            },
            "git.remotes" => self.git_list_open(GitListKind::Remotes),
            "git.remote_add" => self.open_input(InputState::new(
                InputKind::Name,
                InputPurpose::GitRemoteAdd,
                vec![
                    Field::new("input-remote-name", "origin".into()),
                    Field::new("input-remote-url", String::new()),
                ],
            )),
            "git.remote_remove" => self.git_remote_remove(),
            "git.remote_rename" => self.git_remote_rename(),
            "git.remote_set_url" => self.git_remote_set_url(),
            "git.fetch_all" => self.git_run(
                GitCmd::FetchAll {
                    prune: self.settings.git_fetch_prune,
                },
                GitAfter::None,
            ),
            "git.submodule_update" => self.git_run(GitCmd::SubmoduleUpdate, GitAfter::None),
            "git.submodule_add" => self.open_input(InputState::new(
                InputKind::Name,
                InputPurpose::GitSubmoduleAdd,
                vec![
                    Field::new("input-remote-url", String::new()),
                    Field::new("input-submodule-path", String::new()),
                ],
            )),
            "git.set_identity" => self.git_run(GitCmd::Identity, GitAfter::None),
            _ => return self.git_rewrite_command(id, env),
        }
        true
    }

    /// リポジトリがなくても使える Git のコマンド (`git.clone`、`git.clone_partial`、`git.init`)。扱ったら真。
    pub(crate) fn git_norepo_command(&mut self, id: &str) -> bool {
        match id {
            "git.clone" | "git.clone_partial" => {
                let parent = self.git_clone_parent();
                self.open_input(InputState::new(
                    InputKind::Name,
                    InputPurpose::GitClone(id == "git.clone_partial"),
                    vec![
                        Field::new("input-clone-url", String::new()),
                        Field::new(
                            "input-clone-parent",
                            parent
                                .map(|p| p.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        ),
                        Field::new("input-clone-name", String::new()),
                    ],
                ));
            }
            "git.init" => self.git_init(),
            _ => return false,
        }
        true
    }

    /// 作業フォルダを渡して git の操作を動かす (リポジトリがまだないとき。clone、init)。
    pub(crate) fn git_run_in(&mut self, workdir: PathBuf, cmd: GitCmd) {
        let remote = matches!(cmd, GitCmd::Clone { .. }).then_some(RemoteOp::Fetch);
        if remote.is_some() && self.git.remote.is_some() {
            self.info("notice-git-remote-busy");
            return;
        }
        let git_dir = workdir.join(".git");
        let after = if matches!(cmd, GitCmd::Init) {
            GitAfter::Init(workdir.clone())
        } else {
            GitAfter::None
        };
        let doc = self.main_id();
        let id = self.start_job(
            doc,
            JobKind::GitRun {
                workdir,
                git_dir,
                cmd: Box::new(cmd.clone()),
            },
            JobPurpose::Git(GitJob::Run(Box::new(cmd), after)),
        );
        if let Some(op) = remote {
            self.git.remote = Some((id, op));
            self.git.progress = None;
        }
        self.redraw = true;
    }

    // ---- 入力欄 ----

    /// v0.6.2 の入力欄で決めた。扱ったら真。
    pub(crate) fn git_repo_input_accept(&mut self, purpose: &InputPurpose, fields: &[String]) {
        let field = |i: usize| {
            fields
                .get(i)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        match purpose {
            InputPurpose::GitTagCreate(target) => {
                let (name, message) = (field(0), field(1));
                if !self.git_name_ok(&name) {
                    return;
                }
                self.input = None;
                self.git_run(
                    GitCmd::TagCreate {
                        name,
                        message: (!message.is_empty()).then_some(message),
                        target: target.clone(),
                    },
                    GitAfter::None,
                );
            }
            InputPurpose::GitRemoteAdd => {
                let (name, url) = (field(0), field(1));
                if !self.git_name_ok(&name) || !self.git_url_ok(&url) {
                    return;
                }
                self.input = None;
                self.git_run(GitCmd::RemoteAdd { name, url }, GitAfter::None);
            }
            InputPurpose::GitRemoteRename(old) => {
                let new = field(0);
                if !self.git_name_ok(&new) {
                    return;
                }
                self.input = None;
                if new != *old {
                    self.git_run(
                        GitCmd::RemoteRename {
                            old: old.clone(),
                            new,
                        },
                        GitAfter::None,
                    );
                }
            }
            InputPurpose::GitRemoteSetUrl(name) => {
                let url = field(0);
                if !self.git_url_ok(&url) {
                    return;
                }
                self.input = None;
                self.git_run(
                    GitCmd::RemoteSetUrl {
                        name: name.clone(),
                        url,
                    },
                    GitAfter::None,
                );
            }
            InputPurpose::GitClone(partial) => {
                let url = clone_url(&field(0));
                if !self.git_url_ok(&url) {
                    return;
                }
                let parent = field(1);
                if parent.is_empty() {
                    self.git_input_error(1, "");
                    return;
                }
                let parent = self.input_path(&parent);
                let mut name = field(2);
                if name.is_empty() {
                    name = folder_name(&url);
                }
                if name.starts_with('-') || name.contains(['/', '\\']) {
                    self.git_input_error(2, &name);
                    return;
                }
                self.input = None;
                if *partial {
                    self.git_clone_mode_ask(parent, url, name);
                    return;
                }
                self.git_run_in(
                    parent,
                    GitCmd::Clone {
                        url,
                        name,
                        mode: GitCloneMode::Full,
                    },
                );
            }
            InputPurpose::GitSubmoduleAdd => {
                let url = clone_url(&field(0));
                if !self.git_url_ok(&url) {
                    return;
                }
                let mut path = field(1).replace('\\', "/");
                if path.is_empty() {
                    path = folder_name(&url);
                }
                if path.starts_with(['-', '/']) || path.split('/').any(|p| p == "..") {
                    self.git_input_error(1, &path);
                    return;
                }
                self.input = None;
                self.git_run(GitCmd::SubmoduleAdd { url, path }, GitAfter::None);
            }
            InputPurpose::GitIdentity => {
                let (name, email) = (field(0), field(1));
                if name.is_empty() {
                    self.git_input_error(0, "");
                    return;
                }
                if email.is_empty() || !email.contains('@') {
                    self.git_input_error(1, &email);
                    return;
                }
                self.input = None;
                let run = |global| {
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::SetIdentity {
                        name: name.clone(),
                        email: email.clone(),
                        global,
                    }))))
                };
                self.git_ask(
                    Message::new("confirm-git-identity-scope"),
                    Vec::new(),
                    vec![
                        ("choice-git-identity-repo", run(false)),
                        ("choice-git-identity-global", run(true)),
                        ("choice-cancel", ConfirmAction::Cancel),
                    ],
                );
            }
            _ => {}
        }
    }

    /// 入力欄に誤りの印を付ける (どの欄かと、その中身)。
    pub(crate) fn git_input_error(&mut self, field: usize, text: &str) {
        if let Some(i) = self.input.as_mut() {
            i.active = field.min(i.fields.len().saturating_sub(1));
            i.error = Some(sanitize(text));
            self.redraw = true;
        }
    }

    fn git_name_ok(&mut self, name: &str) -> bool {
        if valid_name(name) {
            return true;
        }
        self.git_input_error(0, name);
        false
    }

    /// URL を確かめる。資格情報の入った URL は断り、資格情報の仕組みを案内する (04 §10.7.5)。
    fn git_url_ok(&mut self, url: &str) -> bool {
        if url_has_secret(url) {
            self.notify(Notice::warning(Message::new("notice-git-url-secret")));
            return false;
        }
        if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_control) {
            let i = self
                .input
                .as_ref()
                .map(|i| {
                    i.fields
                        .iter()
                        .position(|f| f.label == "input-remote-url" || f.label == "input-clone-url")
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            self.git_input_error(i, url);
            return false;
        }
        true
    }

    // ---- タグ ----

    fn git_tag_row(&self) -> Option<String> {
        match self.git_list_row() {
            Some((GitListKind::Tags, GitRow::Tag(n))) => Some(n),
            _ => None,
        }
    }

    /// `git.tag_create`。履歴の行ならそのコミット、ブランチの行ならそのブランチに付ける。
    fn git_tag_create(&mut self) {
        let target = match self.git_list_row() {
            Some((_, GitRow::Branch { name, .. })) => Some(name),
            _ => self.git_log_row(),
        };
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitTagCreate(target),
            vec![
                Field::new("input-tag-name", String::new()),
                Field::new("input-tag-message", String::new()),
            ],
        ));
    }

    /// タグを消す (`remote` なら remote から)。確認の枠を出す。
    fn git_tag_ask(&mut self, remote: bool) {
        let Some(name) = self.git_tag_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        let (msg, cmd) = if remote {
            (
                "confirm-git-tag-delete-remote",
                GitCmd::TagDeleteRemote(name.clone()),
            )
        } else {
            ("confirm-git-tag-delete", GitCmd::TagDelete(name.clone()))
        };
        self.git_ask(
            Message::new(msg).arg("name", sanitize(&name)),
            Vec::new(),
            vec![
                (
                    "choice-delete",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(cmd)))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    pub(crate) fn git_fill_tags(&mut self, list: Vec<GitTag>) {
        let mut out = format!(
            "{}\n{} ({})\n",
            self.git_list_hint(Context::Tags),
            self.label_or("git-tags-heading", "Tags"),
            list.len()
        );
        let mut rows = vec![None, None];
        for t in list {
            let mark = if t.annotated { '@' } else { ' ' };
            out.push_str(&format!(
                "{mark} {}  {}  {}  {}\n",
                sanitize(&t.name),
                sanitize(&t.hash),
                sanitize(&t.date),
                sanitize(&t.subject)
            ));
            rows.push(Some(GitRow::Tag(t.name)));
        }
        self.git_list_fill(GitListKind::Tags, Message::new("git-tags-title"), out, rows);
    }

    // ---- remote ----

    fn git_remote_row(&self) -> Option<String> {
        match self.git_list_row() {
            Some((GitListKind::Remotes, GitRow::Remote(n))) => Some(n),
            _ => None,
        }
    }

    fn git_remote_remove(&mut self) {
        let Some(name) = self.git_remote_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        self.git_ask(
            Message::new("confirm-git-remote-remove").arg("name", sanitize(&name)),
            Vec::new(),
            vec![
                (
                    "choice-delete",
                    ConfirmAction::Git(Box::new(GitConfirm::Run(Box::new(GitCmd::RemoteRemove(
                        name,
                    ))))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    fn git_remote_rename(&mut self) {
        let Some(name) = self.git_remote_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitRemoteRename(name.clone()),
            vec![Field::new("input-remote-name", name)],
        ));
    }

    fn git_remote_set_url(&mut self) {
        let Some(name) = self.git_remote_row() else {
            self.info("notice-git-pick-row");
            return;
        };
        // 今の URL は伏せた形しか持たないので、空から入れてもらう
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitRemoteSetUrl(name),
            vec![Field::new("input-remote-url", String::new())],
        ));
    }

    pub(crate) fn git_fill_remotes(&mut self, list: Vec<GitRemote>) {
        let mut out = format!(
            "{}\n{} ({})\n",
            self.git_list_hint(Context::Remotes),
            self.label_or("git-remotes-heading", "Remotes"),
            list.len()
        );
        let mut rows = vec![None, None];
        for r in list {
            out.push_str(&format!(
                "  {}  {}\n",
                sanitize(&r.name),
                sanitize(&r.fetch_url)
            ));
            rows.push(Some(GitRow::Remote(r.name.clone())));
            if let Some(p) = r.push_url {
                out.push_str(&format!("      push: {}\n", sanitize(&p)));
                rows.push(Some(GitRow::Remote(r.name)));
            }
        }
        self.git_list_fill(
            GitListKind::Remotes,
            Message::new("git-remotes-title"),
            out,
            rows,
        );
    }

    // ---- clone、init ----

    /// clone の置き場所の既定 (ツリーの根。根がリポジトリなら、そのリポジトリの親)。
    /// init と clone の既定の場所。ツリーを出していれば選んでいるフォルダ
    /// (ファイルならその親)、出していなければ根、根がなければ今の文書のフォルダ (ADR-0081)。
    fn git_target_dir(&self) -> Option<PathBuf> {
        let picked = if self.tree_shown() {
            self.tree_target_dir()
        } else {
            None
        };
        picked
            .or_else(|| self.tree_root().map(Path::to_path_buf))
            .or_else(|| {
                self.main()
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(Path::to_path_buf)
            })
    }

    fn git_clone_parent(&self) -> Option<PathBuf> {
        let root = self.git_target_dir()?;
        match &self.git.repo {
            Some(r) if within(&root, &r.workdir) => {
                r.workdir.parent().map(Path::to_path_buf).or(Some(root))
            }
            _ => Some(root),
        }
    }

    /// `git.init`: ツリーの根 (なければ今の文書のフォルダ) をリポジトリにする。
    fn git_init(&mut self) {
        let Some(dir) = self.git_target_dir() else {
            self.info("notice-git-init-no-folder");
            return;
        };
        if let Some(r) = &self.git.repo
            && within(&dir, &r.workdir)
        {
            self.notify(Notice::info(
                Message::new("notice-git-init-inside")
                    .arg("path", sanitize(&r.workdir.to_string_lossy())),
            ));
            return;
        }
        self.git_ask(
            Message::new("confirm-git-init").arg("path", sanitize(&dir.to_string_lossy())),
            Vec::new(),
            vec![
                (
                    "choice-git-init",
                    ConfirmAction::Git(Box::new(GitConfirm::Init(dir))),
                ),
                ("choice-cancel", ConfirmAction::Cancel),
            ],
        );
    }

    /// 確認の後に init を動かす。
    pub(crate) fn git_init_run(&mut self, dir: PathBuf) {
        self.git_run_in(dir, GitCmd::Init);
    }

    /// clone か init が終わった: そのフォルダをツリーの根にして開く (信頼の確認も出る)。
    pub(crate) fn git_repo_made(&mut self, dir: PathBuf, cloned: bool) {
        let id = if cloned {
            "notice-git-cloned"
        } else {
            "notice-git-initialized"
        };
        self.notify(Notice::info(
            Message::new(id).arg("path", sanitize(&dir.to_string_lossy())),
        ));
        if cloned || !self.tree_root().is_some_and(|r| same(r, &dir)) {
            self.open_folder(dir);
        } else {
            self.git_discover(dir);
        }
    }

    // ---- サブモジュール ----

    /// サブモジュールのフォルダか。
    pub(crate) fn git_is_submodule(&self, path: &Path) -> bool {
        self.git
            .info
            .as_ref()
            .is_some_and(|i| i.submodules.iter().any(|s| same(s, path)))
    }

    /// 変更の一覧のサブモジュールの行で Enter: そのフォルダをツリーの根にする
    /// (そのリポジトリの Git の操作に移る。ADR-0081)。
    pub(crate) fn git_open_submodule(&mut self, path: PathBuf) {
        self.notify(Notice::info(
            Message::new("notice-git-submodule-opened").arg(
                "path",
                sanitize(
                    &self
                        .git
                        .repo
                        .as_ref()
                        .and_then(|r| relative(&path, &r.workdir))
                        .unwrap_or_else(|| path.clone())
                        .to_string_lossy(),
                ),
            ),
        ));
        self.open_folder(path);
    }

    // ---- 名前とメール ----

    /// 今の値を入れて、名前とメールを尋ねる。
    pub(crate) fn git_identity_ask(&mut self, name: String, email: String) {
        self.open_input(InputState::new(
            InputKind::Name,
            InputPurpose::GitIdentity,
            vec![
                Field::new("input-identity-name", name),
                Field::new("input-identity-email", email),
            ],
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_names() {
        assert!(url_has_secret("https://u:p@github.com/a/b.git"));
        assert!(!url_has_secret("https://u@github.com/a/b.git"));
        assert!(!url_has_secret("git@github.com:a/b.git"));
        assert_eq!(clone_url("owner/repo"), "https://github.com/owner/repo.git");
        assert_eq!(clone_url("../x"), "../x");
        assert_eq!(folder_name("https://github.com/a/repo.git"), "repo");
        assert_eq!(folder_name("git@github.com:a/b.git/"), "b");
        assert_eq!(
            submodule_name(
                Path::new("/r/lib/sub"),
                Path::new("/r/.git/modules/lib/sub")
            ),
            Some("sub".into())
        );
        assert_eq!(submodule_name(Path::new("/r"), Path::new("/r/.git")), None);
        assert!(!valid_name("-x"));
        assert!(valid_name("v1.0"));
    }
}

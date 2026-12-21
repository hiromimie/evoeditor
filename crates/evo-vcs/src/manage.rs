//! v0.6.2 のリポジトリの管理 (04 §10.7.5、ADR-0081)。
//!
//! タグ、remote、clone、init、サブモジュール、名前とメール。

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::ops::{SEP, all_text, text};
use super::{Error, Git, Result, join};

/// タグ (04 §10.7.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// 名前
    pub name: String,
    /// 指すコミットの短いハッシュ
    pub hash: String,
    /// 時刻 (注釈付きならタグを作った時刻、軽量ならコミットの時刻)
    pub date: String,
    /// 注釈付きのタグか
    pub annotated: bool,
    /// 注釈のメッセージの1行目 (軽量ならコミットの件名)
    pub subject: String,
}

/// remote (04 §10.7.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    /// 名前
    pub name: String,
    /// fetch の URL
    pub fetch_url: String,
    /// push の URL (fetch と違うときだけ)
    pub push_url: Option<String>,
}

/// URL に資格情報 (パスワードやトークン) が入っているか (`https://user:secret@host`)。
pub fn url_has_secret(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    match auth.rsplit_once('@') {
        Some((userinfo, _)) => userinfo.contains(':'),
        None => false,
    }
}

/// 表示する URL (資格情報のパスワードの部分を伏せる)。
pub fn url_for_display(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (auth, path) = rest.split_at(end);
    match auth.rsplit_once('@') {
        Some((userinfo, host)) => {
            let user = userinfo.split(':').next().unwrap_or("");
            if userinfo.contains(':') {
                format!("{scheme}://{user}:***@{host}{path}")
            } else {
                url.to_string()
            }
        }
        None => url.to_string(),
    }
}

impl Git {
    /// タグの一覧 (新しい順)。
    pub fn tags(&self, workdir: &Path) -> Result<Vec<Tag>> {
        let fmt = format!(
            "--format=%(refname:strip=2){SEP}%(objecttype){SEP}%(*objectname:short){SEP}%(objectname:short){SEP}%(creatordate:format:%Y-%m-%d %H:%M){SEP}%(contents:subject)"
        );
        let out = self.run_ok(
            workdir,
            &["for-each-ref", "--sort=-creatordate", &fmt, "refs/tags"],
        )?;
        let mut v = Vec::new();
        for line in text(&out).lines() {
            let f: Vec<&str> = line.split(SEP).collect();
            if f.len() < 6 {
                continue;
            }
            let annotated = f[1] == "tag";
            v.push(Tag {
                name: f[0].to_string(),
                hash: if annotated && !f[2].is_empty() {
                    f[2]
                } else {
                    f[3]
                }
                .to_string(),
                date: f[4].to_string(),
                annotated,
                subject: f[5].to_string(),
            });
        }
        Ok(v)
    }

    /// タグを作る。`message` があれば注釈付き。署名は git の `tag.gpgSign` に従う。
    pub fn tag_create(
        &self,
        workdir: &Path,
        name: &str,
        message: Option<&str>,
        target: Option<&str>,
    ) -> Result<String> {
        let mut args = vec!["tag"];
        if let Some(m) = message {
            args.extend(["-a", "-m", m]);
        }
        args.push(name);
        if let Some(t) = target {
            args.push(t);
        }
        self.run_op(workdir, &args)
    }

    /// タグを消す (手元)。
    pub fn tag_delete(&self, workdir: &Path, name: &str) -> Result<String> {
        self.run_op(workdir, &["tag", "-d", name])
    }

    /// タグを push する。
    pub fn tag_push(
        &self,
        workdir: &Path,
        remote: &str,
        name: &str,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let refspec = format!("refs/tags/{name}");
        self.run_remote(
            workdir,
            &["push", "--progress", remote, &refspec],
            progress,
            cancel,
        )
    }

    /// remote からタグを消す。
    pub fn tag_delete_remote(
        &self,
        workdir: &Path,
        remote: &str,
        name: &str,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let refspec = format!("refs/tags/{name}");
        self.run_remote(
            workdir,
            &["push", "--progress", remote, "--delete", &refspec],
            progress,
            cancel,
        )
    }

    /// remote の一覧。
    pub fn remotes(&self, workdir: &Path) -> Result<Vec<Remote>> {
        let out = self.run_ok(workdir, &["remote", "-v"])?;
        let mut v: Vec<Remote> = Vec::new();
        for line in text(&out).lines() {
            // `origin\thttps://... (fetch)`
            let Some((name, rest)) = line.split_once('\t') else {
                continue;
            };
            let (url, kind) = match rest.rsplit_once(' ') {
                Some((u, k)) => (u.to_string(), k),
                None => (rest.to_string(), "(fetch)"),
            };
            let i = match v.iter().position(|r| r.name == name) {
                Some(i) => i,
                None => {
                    v.push(Remote {
                        name: name.to_string(),
                        fetch_url: String::new(),
                        push_url: None,
                    });
                    v.len() - 1
                }
            };
            if kind == "(push)" {
                v[i].push_url = Some(url);
            } else {
                v[i].fetch_url = url;
            }
        }
        for r in &mut v {
            if r.push_url.as_deref() == Some(r.fetch_url.as_str()) {
                r.push_url = None;
            }
        }
        Ok(v)
    }

    /// タグの push と削除に使う remote (今のブランチの upstream の remote、なければ
    /// `origin`、なければ最初の remote)。
    pub fn default_remote(&self, workdir: &Path) -> Result<Option<String>> {
        if let Ok(st) = self.status(workdir)
            && let super::Head::Branch(b) = &st.head
            && let Some(r) = self.config_get(workdir, &format!("branch.{b}.remote"))
            && !r.is_empty()
            && r != "."
        {
            return Ok(Some(r));
        }
        let list = self.remotes(workdir)?;
        if list.iter().any(|r| r.name == "origin") {
            return Ok(Some("origin".into()));
        }
        Ok(list.into_iter().next().map(|r| r.name))
    }

    /// remote を足す。資格情報の入った URL は断る。
    pub fn remote_add(&self, workdir: &Path, name: &str, url: &str) -> Result<String> {
        if url_has_secret(url) {
            return Err(Error::Other("URL contains a password".into()));
        }
        self.run_op(workdir, &["remote", "add", "--", name, url])
    }

    /// remote を消す。
    pub fn remote_remove(&self, workdir: &Path, name: &str) -> Result<String> {
        self.run_op(workdir, &["remote", "remove", name])
    }

    /// remote の名前を変える。
    pub fn remote_rename(&self, workdir: &Path, old: &str, new: &str) -> Result<String> {
        self.run_op(workdir, &["remote", "rename", old, new])
    }

    /// remote の URL を変える。資格情報の入った URL は断る。
    pub fn remote_set_url(&self, workdir: &Path, name: &str, url: &str) -> Result<String> {
        if url_has_secret(url) {
            return Err(Error::Other("URL contains a password".into()));
        }
        self.run_op(workdir, &["remote", "set-url", "--", name, url])
    }

    /// すべての remote から fetch する (`prune` なら消えたブランチも片付ける)。
    pub fn fetch_all(
        &self,
        workdir: &Path,
        prune: bool,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let mut args = vec!["fetch", "--all", "--progress"];
        if prune {
            args.push("--prune");
        }
        self.run_remote(workdir, &args, progress, cancel)
    }

    /// clone する (`parent` の下に `name` のフォルダを作る)。
    pub fn clone_repo(
        &self,
        parent: &Path,
        url: &str,
        name: &str,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<PathBuf> {
        if url_has_secret(url) {
            return Err(Error::Other("URL contains a password".into()));
        }
        self.run_remote(
            parent,
            &["clone", "--progress", "--", url, name],
            progress,
            cancel,
        )?;
        Ok(parent.join(name))
    }

    /// フォルダを新しいリポジトリにする。
    pub fn init(&self, dir: &Path) -> Result<String> {
        let out = self.run(dir, &["init"])?;
        if !out.ok() {
            return Err(out.fail());
        }
        Ok(super::tail(&all_text(&out), 5))
    }

    /// サブモジュールのフォルダの一覧 (`.gitmodules` から。絶対パス)。
    pub fn submodules(&self, workdir: &Path) -> Result<Vec<PathBuf>> {
        if !workdir.join(".gitmodules").is_file() {
            return Ok(Vec::new());
        }
        let out = self.run(
            workdir,
            &[
                "config",
                "--file",
                ".gitmodules",
                "--get-regexp",
                r"^submodule\..*\.path$",
            ],
        )?;
        let mut v = Vec::new();
        for line in text(&out).lines() {
            if let Some((_, p)) = line.split_once(' ') {
                v.push(join(workdir, p.trim().as_bytes()));
            }
        }
        Ok(v)
    }

    /// サブモジュールを取ってきて、記録した版にする (`--init --recursive`)。
    pub fn submodule_update(
        &self,
        workdir: &Path,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        self.run_remote(
            workdir,
            &["submodule", "update", "--init", "--recursive", "--progress"],
            progress,
            cancel,
        )
    }

    /// サブモジュールを足す (`path` はリポジトリの中の相対パス)。
    pub fn submodule_add(
        &self,
        workdir: &Path,
        url: &str,
        path: &str,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        if url_has_secret(url) {
            return Err(Error::Other("URL contains a password".into()));
        }
        self.run_remote(
            workdir,
            &["submodule", "add", "--progress", "--", url, path],
            progress,
            cancel,
        )
    }

    /// 名前とメールの今の値 (このリポジトリで効いているもの)。
    pub fn identity(&self, workdir: &Path) -> (String, String) {
        (
            self.config_get(workdir, "user.name").unwrap_or_default(),
            self.config_get(workdir, "user.email").unwrap_or_default(),
        )
    }

    /// 名前とメールを設定する (`global` ならすべてのリポジトリ)。
    pub fn set_identity(
        &self,
        workdir: &Path,
        name: &str,
        email: &str,
        global: bool,
    ) -> Result<String> {
        let scope = if global { "--global" } else { "--local" };
        self.run_op(workdir, &["config", scope, "user.name", name])?;
        self.run_op(workdir, &["config", scope, "user.email", email])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert!(url_has_secret("https://u:p@github.com/a/b.git"));
        assert!(!url_has_secret("https://u@github.com/a/b.git"));
        assert!(!url_has_secret("git@github.com:a/b.git"));
        assert!(!url_has_secret("https://github.com/a/b.git?x=a:b@c"));
        assert_eq!(
            url_for_display("https://u:p@github.com/a/b.git"),
            "https://u:***@github.com/a/b.git"
        );
        assert_eq!(
            url_for_display("git@github.com:a/b.git"),
            "git@github.com:a/b.git"
        );
    }
}

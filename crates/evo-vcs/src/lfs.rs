//! Git LFS の操作 (v0.6.7。04 §10.7.9、ADR-0086)。
//!
//! PC に入っている git-lfs を `git lfs` で呼ぶ。中身の変換 (フィルタ) は git が自分で行う。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::ops::{all_text, classify, text};
use super::{Error, Git, Output, Result, join, rela, tail};

/// git-lfs は中で git に pathspec の書き方 (`:(attr:…)` など) を渡すので、字句どおりに扱わせる
/// 設定 ([`Git`] の共通の環境) を打ち消す。打ち消さないと `git lfs pull` が何もせずに終わる。
const LFS_ENV: &[(&str, &str)] = &[("GIT_LITERAL_PATHSPECS", "0"), ("GIT_EDITOR", ":")];

/// LFS で扱っているファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfsFile {
    /// 絶対パス
    pub path: PathBuf,
    /// 中身が手元にあるか (なければポインタだけ)
    pub downloaded: bool,
    /// 大きさの表示 (`2.0 KB`)
    pub size: String,
}

/// LFS のロック。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfsLock {
    /// 絶対パス
    pub path: PathBuf,
    /// ロックした人
    pub owner: String,
    /// 自分のロックか
    pub ours: bool,
}

/// LFS の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lfs {
    /// LFS で扱うファイルの形 (`*.psd`)
    pub patterns: Vec<String>,
    /// ファイル (パスの順)
    pub files: Vec<LfsFile>,
    /// 手元で覚えている自分のロック (通信しない)
    pub locks: Vec<LfsLock>,
    /// フィルタが設定されているか (`git lfs install` を済ませたか)
    pub installed: bool,
}

/// ロックの JSON の1つ。
#[derive(serde::Deserialize)]
struct LockJson {
    path: String,
    #[serde(default)]
    owner: Option<OwnerJson>,
}

#[derive(serde::Deserialize)]
struct OwnerJson {
    #[serde(default)]
    name: String,
}

#[derive(serde::Deserialize)]
struct VerifyJson {
    #[serde(default)]
    ours: Option<Vec<LockJson>>,
    #[serde(default)]
    theirs: Option<Vec<LockJson>>,
}

fn locks_of(workdir: &Path, v: Vec<LockJson>, ours: bool) -> Vec<LfsLock> {
    v.into_iter()
        .map(|l| LfsLock {
            path: join(workdir, l.path.as_bytes()),
            owner: l.owner.map(|o| o.name).unwrap_or_default(),
            ours,
        })
        .collect()
}

/// `git lfs ls-files --size` の1行 (`<oid> * <パス> (<大きさ>)`)。
fn parse_file(workdir: &Path, l: &str) -> Option<LfsFile> {
    let (_, rest) = l.split_once(' ')?;
    let (mark, rest) = rest.split_once(' ')?;
    let (path, size) = rest.strip_suffix(')')?.rsplit_once(" (")?;
    Some(LfsFile {
        path: join(workdir, path.as_bytes()),
        downloaded: mark == "*",
        size: size.to_string(),
    })
}

/// `git lfs track` の出力。見出しの下の字下げした行 (`    *.bin (.gitattributes)`) を、
/// 次の見出し (除く形) の前まで読む。見出しは言語で変わるので、字下げだけで見分ける。
fn parse_patterns(s: &str) -> Vec<String> {
    s.lines()
        .skip(1)
        .take_while(|l| l.starts_with("    "))
        .map(|l| {
            let l = l.trim();
            l.rsplit_once(" (").map_or(l, |(p, _)| p).to_string()
        })
        .collect()
}

impl Git {
    fn lfs_run(&self, workdir: &Path, args: &[&str]) -> Result<Output> {
        let args: Vec<OsString> = std::iter::once("lfs")
            .chain(args.iter().copied())
            .map(OsString::from)
            .collect();
        self.run_raw(Some(workdir), &args, None, LFS_ENV, None)
    }

    fn lfs_ok(&self, workdir: &Path, args: &[&str]) -> Result<Output> {
        let out = self.lfs_run(workdir, args)?;
        if !out.ok() {
            return Err(self.lfs_error(workdir, classify(&out)));
        }
        Ok(out)
    }

    /// 失敗のわけ。git-lfs が入っていなければ `NoLfs`。
    fn lfs_error(&self, workdir: &Path, e: Error) -> Error {
        match self.lfs_run(workdir, &["version"]) {
            Ok(o) if o.ok() => e,
            _ => Error::NoLfs,
        }
    }

    fn lfs_op(&self, workdir: &Path, args: &[&str]) -> Result<String> {
        self.lfs_ok(workdir, args).map(|o| tail(&all_text(&o), 20))
    }

    /// 遠くと通信する LFS の操作。
    fn lfs_remote(
        &self,
        workdir: &Path,
        args: &[&str],
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<Output> {
        let mut all = vec!["lfs"];
        all.extend(args);
        let out = self.run_remote_with(workdir, &all, LFS_ENV, progress, cancel)?;
        if !out.ok() {
            return Err(self.lfs_error(workdir, classify(&out)));
        }
        Ok(out)
    }

    /// LFS で扱う形、ファイル、手元で覚えているロック。通信しない。
    pub fn lfs(&self, workdir: &Path) -> Result<Lfs> {
        let out = self.lfs_ok(workdir, &["track"])?;
        let patterns = parse_patterns(&text(&out));
        let mut files: Vec<LfsFile> = if self.has_head(workdir)? {
            let out = self.lfs_ok(workdir, &["ls-files", "--size"])?;
            text(&out)
                .lines()
                .filter_map(|l| parse_file(workdir, l))
                .collect()
        } else {
            Vec::new()
        };
        files.sort_by(|a, b| a.path.cmp(&b.path));
        // remote がないなどで失敗しても、一覧は出す
        let locks = self
            .lfs_ok(workdir, &["locks", "--local", "--json"])
            .ok()
            .and_then(|o| serde_json::from_slice::<Option<Vec<LockJson>>>(&o.stdout).ok())
            .flatten()
            .map(|v| locks_of(workdir, v, true))
            .unwrap_or_default();
        Ok(Lfs {
            patterns,
            files,
            locks,
            installed: self.config_get(workdir, "filter.lfs.clean").is_some(),
        })
    }

    /// 送り先にあるロック (ほかの人のものも)。
    pub fn lfs_locks(
        &self,
        workdir: &Path,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<Vec<LfsLock>> {
        let out = self.lfs_remote(workdir, &["locks", "--verify", "--json"], progress, cancel)?;
        let v: VerifyJson =
            serde_json::from_slice(&out.stdout).map_err(|e| Error::Other(e.to_string()))?;
        let mut all = locks_of(workdir, v.ours.unwrap_or_default(), true);
        all.extend(locks_of(workdir, v.theirs.unwrap_or_default(), false));
        Ok(all)
    }

    /// ファイルをロックする、外す。`force` は、ほかの人のロックも外す。
    pub fn lfs_lock(
        &self,
        workdir: &Path,
        path: &Path,
        lock: bool,
        force: bool,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        let rel = rela(workdir, path)?;
        let mut args = vec![if lock { "lock" } else { "unlock" }];
        if force {
            args.push("--force");
        }
        args.extend(["--", &rel]);
        self.lfs_remote(workdir, &args, progress, cancel)
            .map(|o| tail(&all_text(&o), 20))
    }

    /// 形 (`*.psd`) を LFS で扱う (`on`)、扱わない。`.gitattributes` を書き換える。
    pub fn lfs_track(&self, workdir: &Path, pattern: &str, on: bool) -> Result<String> {
        let verb = if on { "track" } else { "untrack" };
        self.lfs_op(workdir, &[verb, "--", pattern])
    }

    /// 今の版で要る中身を取ってきて、ポインタを置き換える。
    pub fn lfs_pull(
        &self,
        workdir: &Path,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        self.lfs_remote(workdir, &["pull"], progress, cancel)
            .map(|o| tail(&all_text(&o), 20))
    }

    /// 送り先にあると確かめた古い中身を、手元から消す。
    pub fn lfs_prune(
        &self,
        workdir: &Path,
        progress: &mut dyn FnMut(String),
        cancel: &AtomicBool,
    ) -> Result<String> {
        self.lfs_remote(workdir, &["prune", "--verify-remote"], progress, cancel)
            .map(|o| tail(&all_text(&o), 20))
    }

    /// このリポジトリに LFS のフィルタとフックを設定する。
    pub fn lfs_install(&self, workdir: &Path) -> Result<String> {
        self.lfs_op(workdir, &["install", "--local"])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_patterns() {
        let w = Path::new("/r");
        let f = parse_file(w, "2da42fb1d7 * a b (1).bin (2.0 KB)").unwrap();
        assert_eq!(f.path, w.join("a b (1).bin"));
        assert!(f.downloaded);
        assert_eq!(f.size, "2.0 KB");
        assert!(
            !parse_file(w, "73cb3858a6 - y.bin (2 B)")
                .unwrap()
                .downloaded
        );
        assert_eq!(
            parse_patterns(
                "Listing tracked patterns\n    *.bin (.gitattributes)\n    a b/** (x/.gitattributes)\nListing excluded patterns\n    *.txt (.gitattributes)\n"
            ),
            ["*.bin", "a b/**"]
        );
        assert!(parse_patterns("").is_empty());
    }

    #[test]
    fn lock_json() {
        let s = r#"{"ours":[{"id":"1","path":"a/b.psd","owner":{"name":"me"},"locked_at":"2026-12-22T00:00:00Z"}],"theirs":null}"#;
        let v: VerifyJson = serde_json::from_str(s).unwrap();
        let l = locks_of(Path::new("/r"), v.ours.unwrap(), true);
        assert_eq!(l[0].owner, "me");
        assert!(l[0].ours && v.theirs.is_none());
    }
}

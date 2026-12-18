//! 一時フォルダに作ったリポジトリで試す。準備と答え合わせにだけ外部の git を使う
//! (git がなければ飛ばす)。

use super::*;
use std::process::Command;

struct Repo {
    dir: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `git` があれば、空のリポジトリを作る。
fn repo(name: &str) -> Option<Repo> {
    if Command::new("git").arg("--version").output().is_err() {
        return None;
    }
    let base = std::env::var_os("EVO_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("evo-vcs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::path::absolute(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "user.name", "Tester"]);
    git(&dir, &["config", "user.email", "tester@example.invalid"]);
    git(&dir, &["config", "commit.gpgsign", "false"]);
    git(&dir, &["config", "core.autocrlf", "false"]);
    Some(Repo { dir })
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn finds_repository_and_head() {
    let Some(r) = repo("head") else { return };
    let sub = r.dir.join("src");
    std::fs::create_dir_all(&sub).unwrap();
    let root = discover(&sub).expect("repo");
    assert_eq!(root.workdir, r.dir);
    assert_eq!(head(&r.dir).unwrap(), Head::Unborn("main".into()));

    write(&r.dir, "a.txt", "one\n");
    git(&r.dir, &["add", "a.txt"]);
    git(&r.dir, &["commit", "-q", "-m", "first"]);
    assert_eq!(head(&r.dir).unwrap(), Head::Branch("main".into()));

    let id = git(&r.dir, &["rev-parse", "--short=7", "HEAD"]);
    git(&r.dir, &["checkout", "-q", "--detach"]);
    assert_eq!(head(&r.dir).unwrap(), Head::Detached(id.trim().to_string()));

    let outside = std::env::temp_dir().join(format!("evo-vcs-none-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    // 一時フォルダの上にリポジトリがある環境もあるので、あれば別のものだけを確かめる
    if let Some(found) = discover(&outside) {
        assert_ne!(found.workdir, r.dir);
    }
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn reads_blobs_and_status() {
    let Some(r) = repo("status") else { return };
    let a = write(&r.dir, "a.txt", "one\ntwo\n");
    let b = write(&r.dir, "dir/b.txt", "bee\n");
    git(&r.dir, &["add", "."]);
    git(&r.dir, &["commit", "-q", "-m", "first"]);

    write(&r.dir, "a.txt", "one\nTWO\n");
    git(&r.dir, &["add", "a.txt"]);
    write(&r.dir, "a.txt", "one\nTWO\nthree\n");
    std::fs::remove_file(&b).unwrap();
    let c = write(&r.dir, "c.txt", "new\n");

    assert_eq!(head_blob(&r.dir, &a).unwrap().unwrap(), b"one\ntwo\n");
    assert_eq!(index_blob(&r.dir, &a).unwrap().unwrap(), b"one\nTWO\n");
    assert_eq!(index_blob(&r.dir, &c).unwrap(), None);
    assert_eq!(head_blob(&r.dir, &c).unwrap(), None);

    let st = status(&r.dir).unwrap();
    assert_eq!(
        st.staged,
        vec![Change {
            path: a.clone(),
            kind: ChangeKind::Modified
        }]
    );
    let mut want = vec![
        Change {
            path: a.clone(),
            kind: ChangeKind::Modified,
        },
        Change {
            path: b.clone(),
            kind: ChangeKind::Deleted,
        },
        Change {
            path: c.clone(),
            kind: ChangeKind::Untracked,
        },
    ];
    want.sort_by(|p, q| p.path.cmp(&q.path));
    assert_eq!(st.unstaged, want);
}

#[test]
fn stages_unstages_and_commits() {
    let Some(r) = repo("commit") else { return };
    let a = write(&r.dir, "a.txt", "one\n");
    // まだコミットがなくても、ステージとコミットができる
    stage_path(&r.dir, &a).unwrap();
    assert_eq!(git(&r.dir, &["diff", "--cached", "--name-only"]), "a.txt\n");
    let short = commit(&r.dir, "first").unwrap();
    assert_eq!(
        git(&r.dir, &["rev-parse", "--short=7", "HEAD"]).trim(),
        short
    );
    assert_eq!(git(&r.dir, &["log", "--format=%s"]), "first\n");
    assert_eq!(git(&r.dir, &["status", "--porcelain"]), "");
    assert_eq!(commit(&r.dir, "again"), Err(Error::NothingStaged));

    // ハンク単位: 渡した内容だけをステージする
    let b = write(&r.dir, "sub/b.txt", "x\n");
    write(&r.dir, "a.txt", "one\ntwo\nthree\n");
    stage_content(&r.dir, &a, b"one\ntwo\n").unwrap();
    assert_eq!(git(&r.dir, &["show", ":a.txt"]), "one\ntwo\n");
    assert_eq!(git(&r.dir, &["diff", "--name-only"]), "a.txt\n");

    // 新しいファイルのステージと取り消し
    stage_path(&r.dir, &b).unwrap();
    assert_eq!(
        git(&r.dir, &["diff", "--cached", "--name-only"]),
        "a.txt\nsub/b.txt\n"
    );
    unstage_path(&r.dir, &b).unwrap();
    assert_eq!(git(&r.dir, &["diff", "--cached", "--name-only"]), "a.txt\n");
    unstage_path(&r.dir, &a).unwrap();
    assert_eq!(git(&r.dir, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(git(&r.dir, &["show", ":a.txt"]), "one\n");

    // 削除のステージと、入れ子のフォルダを含むコミット
    stage_path(&r.dir, &b).unwrap();
    stage_path(&r.dir, &a).unwrap();
    let _ = commit(&r.dir, "second").unwrap();
    std::fs::remove_file(&a).unwrap();
    stage_path(&r.dir, &a).unwrap();
    let _ = commit(&r.dir, "third").unwrap();
    assert_eq!(
        git(&r.dir, &["ls-tree", "-r", "--name-only", "HEAD"]),
        "sub/b.txt\n"
    );
    assert_eq!(git(&r.dir, &["status", "--porcelain"]), "");
    assert_eq!(git(&r.dir, &["fsck", "--no-progress", "--no-dangling"]), "");
}

#[test]
fn refuses_locked_index_and_signing() {
    let Some(r) = repo("lock") else { return };
    let a = write(&r.dir, "a.txt", "one\n");
    std::fs::write(r.dir.join(".git/index.lock"), b"").unwrap();
    assert_eq!(stage_path(&r.dir, &a), Err(Error::Locked));
    std::fs::remove_file(r.dir.join(".git/index.lock")).unwrap();
    stage_path(&r.dir, &a).unwrap();
    git(&r.dir, &["config", "commit.gpgsign", "true"]);
    assert_eq!(commit(&r.dir, "x"), Err(Error::Signing));
}

#[test]
fn converts_line_endings_like_the_worktree() {
    let Some(r) = repo("eol") else { return };
    write(&r.dir, ".gitattributes", "*.txt text eol=crlf\n");
    let a = write(&r.dir, "a.txt", "one\r\ntwo\r\n");
    stage_path(&r.dir, &r.dir.join(".gitattributes")).unwrap();
    stage_path(&r.dir, &a).unwrap();
    // Git の中は LF、取り出すと作業ツリーの CRLF
    assert_eq!(git(&r.dir, &["cat-file", "-p", ":a.txt"]), "one\ntwo\n");
    assert_eq!(index_blob(&r.dir, &a).unwrap().unwrap(), b"one\r\ntwo\r\n");
    stage_content(&r.dir, &a, b"one\r\n").unwrap();
    assert_eq!(git(&r.dir, &["cat-file", "-p", ":a.txt"]), "one\n");
}

#[test]
fn never_runs_filter_drivers() {
    let Some(r) = repo("filter") else { return };
    let marker = r.dir.join("ran");
    let cmd = format!(
        "touch '{}' && cat",
        marker.to_string_lossy().replace('\\', "/")
    );
    git(&r.dir, &["config", "filter.evil.clean", &cmd]);
    git(&r.dir, &["config", "filter.evil.smudge", &cmd]);
    write(&r.dir, ".gitattributes", "*.txt filter=evil\n");
    let a = write(&r.dir, "a.txt", "one\n");
    stage_path(&r.dir, &a).unwrap();
    let _ = status(&r.dir).unwrap();
    let _ = index_blob(&r.dir, &a).unwrap();
    stage_content(&r.dir, &a, b"two\n").unwrap();
    assert!(!marker.exists(), "a filter driver was run");
}

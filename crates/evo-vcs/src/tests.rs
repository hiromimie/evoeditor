//! 一時フォルダに作ったリポジトリで試す。準備と答え合わせにだけ外部の git を使う
//! (git がなければ飛ばす)。

use super::*;
use std::process::Command;
use std::sync::atomic::AtomicBool;

struct Repo {
    dir: PathBuf,
    g: Git,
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
    let g = Git::locate(
        None,
        std::env::var_os("PATH").as_deref(),
        Arc::new(evo_platform::OsProcessSpawner::new()),
    )
    .expect("git");
    Some(Repo { dir, g })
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
    let root = r.g.discover(&sub).expect("repo");
    assert_eq!(root.workdir, r.dir);
    assert_eq!(r.g.head(&r.dir).unwrap(), Head::Unborn("main".into()));

    write(&r.dir, "a.txt", "one\n");
    git(&r.dir, &["add", "a.txt"]);
    git(&r.dir, &["commit", "-q", "-m", "first"]);
    assert_eq!(r.g.head(&r.dir).unwrap(), Head::Branch("main".into()));

    let id = git(&r.dir, &["rev-parse", "--short=7", "HEAD"]);
    git(&r.dir, &["checkout", "-q", "--detach"]);
    assert_eq!(
        r.g.head(&r.dir).unwrap(),
        Head::Detached(id.trim().to_string())
    );

    let outside = std::env::temp_dir().join(format!("evo-vcs-none-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    // 一時フォルダの上にリポジトリがある環境もあるので、あれば別のものだけを確かめる
    if let Some(found) = r.g.discover(&outside) {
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

    assert_eq!(r.g.head_blob(&r.dir, &a).unwrap().unwrap(), b"one\ntwo\n");
    assert_eq!(r.g.index_blob(&r.dir, &a).unwrap().unwrap(), b"one\nTWO\n");
    assert_eq!(r.g.index_blob(&r.dir, &c).unwrap(), None);
    assert_eq!(r.g.head_blob(&r.dir, &c).unwrap(), None);

    let st = r.g.status(&r.dir).unwrap();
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
    r.g.stage_path(&r.dir, &a).unwrap();
    assert_eq!(git(&r.dir, &["diff", "--cached", "--name-only"]), "a.txt\n");
    let short = r.g.commit(&r.dir, "first", true).unwrap();
    assert_eq!(
        git(&r.dir, &["rev-parse", "--short=7", "HEAD"]).trim(),
        short
    );
    assert_eq!(git(&r.dir, &["log", "--format=%s"]), "first\n");
    assert_eq!(git(&r.dir, &["status", "--porcelain"]), "");
    assert_eq!(r.g.commit(&r.dir, "again", true), Err(Error::NothingStaged));

    // ハンク単位: 渡した内容だけをステージする
    let b = write(&r.dir, "sub/b.txt", "x\n");
    write(&r.dir, "a.txt", "one\ntwo\nthree\n");
    r.g.stage_content(&r.dir, &a, b"one\ntwo\n").unwrap();
    assert_eq!(git(&r.dir, &["show", ":a.txt"]), "one\ntwo\n");
    assert_eq!(git(&r.dir, &["diff", "--name-only"]), "a.txt\n");

    // 新しいファイルのステージと取り消し
    r.g.stage_path(&r.dir, &b).unwrap();
    assert_eq!(
        git(&r.dir, &["diff", "--cached", "--name-only"]),
        "a.txt\nsub/b.txt\n"
    );
    r.g.unstage_path(&r.dir, &b).unwrap();
    assert_eq!(git(&r.dir, &["diff", "--cached", "--name-only"]), "a.txt\n");
    r.g.unstage_path(&r.dir, &a).unwrap();
    assert_eq!(git(&r.dir, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(git(&r.dir, &["show", ":a.txt"]), "one\n");

    // 削除のステージと、入れ子のフォルダを含むコミット
    r.g.stage_path(&r.dir, &b).unwrap();
    r.g.stage_path(&r.dir, &a).unwrap();
    let _ = r.g.commit(&r.dir, "second", true).unwrap();
    std::fs::remove_file(&a).unwrap();
    r.g.stage_path(&r.dir, &a).unwrap();
    let _ = r.g.commit(&r.dir, "third", true).unwrap();
    assert_eq!(
        git(&r.dir, &["ls-tree", "-r", "--name-only", "HEAD"]),
        "sub/b.txt\n"
    );
    assert_eq!(git(&r.dir, &["status", "--porcelain"]), "");
    assert_eq!(git(&r.dir, &["fsck", "--no-progress", "--no-dangling"]), "");
}

#[test]
fn refuses_locked_index_and_runs_hooks() {
    let Some(r) = repo("lock") else { return };
    let a = write(&r.dir, "a.txt", "one\n");
    std::fs::write(r.dir.join(".git/index.lock"), b"").unwrap();
    assert_eq!(r.g.stage_path(&r.dir, &a), Err(Error::Locked));
    std::fs::remove_file(r.dir.join(".git/index.lock")).unwrap();
    r.g.stage_path(&r.dir, &a).unwrap();
    // フックは普通の git と同じく動く。飛ばすこともできる (ADR-0069)
    let hook = r.dir.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho stopped-by-hook >&2\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    match r.g.commit(&r.dir, "x", true) {
        Err(Error::Failed(s)) => assert!(s.contains("stopped-by-hook"), "{s}"),
        other => panic!("フックで止まるはず: {other:?}"),
    }
    r.g.commit(&r.dir, "x", false).unwrap();
    assert_eq!(git(&r.dir, &["log", "--format=%s"]), "x\n");
}

#[test]
fn fetches_and_pushes_to_a_local_remote() {
    let Some(r) = repo("remote") else { return };
    let bare = r.dir.with_extension("bare");
    let _ = std::fs::remove_dir_all(&bare);
    let out = Command::new("git")
        .args(["init", "-q", "--bare", "-b", "main"])
        .arg(&bare)
        .output()
        .expect("git");
    assert!(out.status.success());
    git(
        &r.dir,
        &["remote", "add", "origin", &bare.to_string_lossy()],
    );
    let a = write(&r.dir, "a.txt", "one\n");
    r.g.stage_path(&r.dir, &a).unwrap();
    r.g.commit(&r.dir, "first", true).unwrap();
    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();
    // upstream がなければ断り、追跡を設定する push を求める
    assert_eq!(
        r.g.push(&r.dir, false, &mut |s| seen.push(s), &cancel),
        Err(Error::NoUpstream("main".into()))
    );
    r.g.push(&r.dir, true, &mut |s| seen.push(s), &cancel)
        .unwrap();
    assert_eq!(r.g.status(&r.dir).unwrap().ahead_behind, Some((0, 0)));
    write(&r.dir, "a.txt", "two\n");
    r.g.stage_path(&r.dir, &a).unwrap();
    r.g.commit(&r.dir, "second", true).unwrap();
    assert_eq!(r.g.status(&r.dir).unwrap().ahead_behind, Some((1, 0)));
    r.g.push(&r.dir, false, &mut |s| seen.push(s), &cancel)
        .unwrap();
    r.g.fetch(&r.dir, &mut |s| seen.push(s), &cancel).unwrap();
    assert_eq!(r.g.status(&r.dir).unwrap().ahead_behind, Some((0, 0)));
    assert_eq!(
        String::from_utf8_lossy(
            &Command::new("git")
                .arg("-C")
                .arg(&bare)
                .args(["log", "--format=%s"])
                .output()
                .unwrap()
                .stdout
        ),
        "second\nfirst\n"
    );
    // 遠くと通信するときだけ、決めた設定と環境変数を足す (06 §6.10)
    let hooks = r.dir.with_extension("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let seen_file = r.dir.with_extension("seen");
    let hook = hooks.join("pre-push");
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\nprintf '%s' \"$EVO_TEST_AUTH\" > '{}'\n",
            seen_file.to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    write(&r.dir, "a.txt", "three\n");
    r.g.stage_path(&r.dir, &a).unwrap();
    r.g.commit(&r.dir, "third", true).unwrap();
    let g = r.g.clone().with_remote_auth(RemoteAuth {
        config: vec![format!(
            "core.hooksPath={}",
            hooks.to_string_lossy().replace('\\', "/")
        )],
        env: vec![("EVO_TEST_AUTH".into(), "token".into())],
    });
    g.push(&r.dir, false, &mut |s| seen.push(s), &cancel)
        .unwrap();
    assert_eq!(std::fs::read_to_string(&seen_file).unwrap(), "token");
    let _ = std::fs::remove_dir_all(&bare);
    let _ = std::fs::remove_dir_all(&hooks);
    let _ = std::fs::remove_file(&seen_file);
}

#[test]
fn version_is_read() {
    assert_eq!(parse_version("git version 2.43.0"), Some((2, 43)));
    assert_eq!(parse_version("git version 2.45.1.windows.1"), Some((2, 45)));
    assert_eq!(parse_version("git version 2.30.0.rc1"), Some((2, 30)));
    assert_eq!(parse_version("nope"), None);
    assert_eq!(tail("a\nb\r50%\rdone\n\n", 2), "a\ndone");
}

#[test]
fn converts_line_endings_like_the_worktree() {
    let Some(r) = repo("eol") else { return };
    write(&r.dir, ".gitattributes", "*.txt text eol=crlf\n");
    let a = write(&r.dir, "a.txt", "one\r\ntwo\r\n");
    r.g.stage_path(&r.dir, &r.dir.join(".gitattributes"))
        .unwrap();
    r.g.stage_path(&r.dir, &a).unwrap();
    // Git の中は LF、取り出すと作業ツリーの CRLF
    assert_eq!(git(&r.dir, &["cat-file", "-p", ":a.txt"]), "one\ntwo\n");
    assert_eq!(
        r.g.index_blob(&r.dir, &a).unwrap().unwrap(),
        b"one\r\ntwo\r\n"
    );
    r.g.stage_content(&r.dir, &a, b"one\r\n").unwrap();
    assert_eq!(git(&r.dir, &["cat-file", "-p", ":a.txt"]), "one\n");
}

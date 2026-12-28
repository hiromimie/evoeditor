//! 一時フォルダに作ったリポジトリで試す。準備と答え合わせにだけ外部の git を使う
//! (git がなければ飛ばす)。

use super::*;
use std::process::Command;
use std::sync::atomic::AtomicBool;

pub(super) struct Repo {
    pub(super) dir: PathBuf,
    pub(super) g: Git,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn git(dir: &Path, args: &[&str]) -> String {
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
pub(super) fn repo(name: &str) -> Option<Repo> {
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

pub(super) fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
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

/// 最初のコミットまで作る。
pub(super) fn first_commit(r: &Repo) -> PathBuf {
    let a = write(&r.dir, "a.txt", "one\ntwo\nthree\n");
    git(&r.dir, &["add", "."]);
    git(&r.dir, &["commit", "-q", "-m", "first"]);
    a
}

#[test]
fn branches_switch_rename_delete() {
    let Some(r) = repo("branches") else { return };
    first_commit(&r);
    r.g.branch_create(&r.dir, "topic", None, true).unwrap();
    assert_eq!(r.g.head(&r.dir).unwrap(), Head::Branch("topic".into()));
    write(&r.dir, "b.txt", "bee\n");
    git(&r.dir, &["add", "."]);
    git(&r.dir, &["commit", "-q", "-m", "topic work"]);
    r.g.switch(&r.dir, "main", false).unwrap();
    let list = r.g.branches(&r.dir).unwrap();
    let names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, vec!["main", "topic"]);
    assert!(list[0].current && !list[1].current);
    assert_eq!(list[1].subject, "topic work");
    // マージしていないブランチは断り、force なら消せる
    assert_eq!(
        r.g.branch_delete(&r.dir, "topic", false),
        Err(Error::NotMerged)
    );
    r.g.branch_rename(&r.dir, "topic", "topic2").unwrap();
    r.g.branch_delete(&r.dir, "topic2", true).unwrap();
    assert_eq!(r.g.branches(&r.dir).unwrap().len(), 1);
}

#[test]
fn switch_refuses_conflicting_local_changes() {
    let Some(r) = repo("switch-local") else {
        return;
    };
    first_commit(&r);
    r.g.branch_create(&r.dir, "other", None, true).unwrap();
    write(&r.dir, "a.txt", "changed on other\n");
    git(&r.dir, &["commit", "-q", "-am", "other"]);
    r.g.switch(&r.dir, "main", false).unwrap();
    write(&r.dir, "a.txt", "local edit\n");
    assert_eq!(r.g.switch(&r.dir, "other", false), Err(Error::LocalChanges));
    r.g.stash_push(&r.dir, "keep", false).unwrap();
    let st = r.g.stashes(&r.dir).unwrap();
    assert_eq!(st.len(), 1);
    assert_eq!(st[0].name, "stash@{0}");
    assert!(st[0].message.contains("keep"));
    r.g.switch(&r.dir, "other", false).unwrap();
    // 違う内容の上に当てると競合する
    assert_eq!(
        r.g.stash_apply(&r.dir, "stash@{0}", false),
        Err(Error::Conflicts)
    );
    let s = r.g.status(&r.dir).unwrap();
    assert!(s.unstaged.iter().any(|c| c.kind == ChangeKind::Conflicted));
    r.g.discard(&r.dir, &[r.dir.join("a.txt")], true).unwrap();
    r.g.stash_drop(&r.dir, "stash@{0}").unwrap();
    assert!(r.g.stashes(&r.dir).unwrap().is_empty());
}

#[test]
fn merge_conflict_continue_and_abort() {
    let Some(r) = repo("merge") else { return };
    let a = first_commit(&r);
    r.g.branch_create(&r.dir, "topic", None, true).unwrap();
    write(&r.dir, "a.txt", "one\nTOPIC\nthree\n");
    git(&r.dir, &["commit", "-q", "-am", "topic"]);
    r.g.switch(&r.dir, "main", false).unwrap();
    write(&r.dir, "a.txt", "one\nMAIN\nthree\n");
    git(&r.dir, &["commit", "-q", "-am", "main"]);
    let gd = r.g.discover(&r.dir).unwrap().git_dir;
    assert_eq!(Git::operation(&gd), None);
    assert_eq!(
        r.g.merge(&r.dir, "topic", MergeMode::Default),
        Err(Error::Conflicts)
    );
    assert_eq!(Git::operation(&gd), Some(Operation::Merge));
    assert!(Git::git_file_message(&gd, "MERGE_MSG").is_some());
    r.g.op_abort(&r.dir, Operation::Merge).unwrap();
    assert_eq!(Git::operation(&gd), None);
    // もう一度。片側にして解決し、続ける
    let _ = r.g.merge(&r.dir, "topic", MergeMode::Default);
    assert_eq!(
        r.g.blob_at(&r.dir, ":3", &a).unwrap().unwrap(),
        b"one\nTOPIC\nthree\n"
    );
    r.g.checkout_side(&r.dir, &a, false).unwrap();
    r.g.resolve(&r.dir, &a, true).unwrap();
    r.g.op_continue(&r.dir, Operation::Merge).unwrap();
    assert_eq!(Git::operation(&gd), None);
    let info = r.g.show_commit(&r.dir, "HEAD").unwrap();
    assert_eq!(info.parents.len(), 2);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one\nTOPIC\nthree\n");
}

#[test]
fn merge_no_ff_and_squash() {
    let Some(r) = repo("merge-modes") else { return };
    first_commit(&r);
    r.g.branch_create(&r.dir, "f", None, true).unwrap();
    write(&r.dir, "f.txt", "f\n");
    git(&r.dir, &["add", "."]);
    git(&r.dir, &["commit", "-q", "-m", "f"]);
    r.g.switch(&r.dir, "main", false).unwrap();
    r.g.merge(&r.dir, "f", MergeMode::NoFf).unwrap();
    assert_eq!(r.g.show_commit(&r.dir, "HEAD").unwrap().parents.len(), 2);
    git(&r.dir, &["reset", "-q", "--hard", "HEAD~1"]);
    r.g.merge(&r.dir, "f", MergeMode::Squash).unwrap();
    let st = r.g.status(&r.dir).unwrap();
    assert_eq!(st.staged.len(), 1);
    let gd = r.g.discover(&r.dir).unwrap().git_dir;
    assert!(Git::git_file_message(&gd, "SQUASH_MSG").is_some());
}

#[test]
fn stage_all_clean_list_amend_and_show() {
    let Some(r) = repo("misc") else { return };
    // 最初のコミットの前でも全部ステージと全部外すができる
    write(&r.dir, "x.txt", "x\n");
    r.g.stage_all(&r.dir).unwrap();
    assert_eq!(r.g.status(&r.dir).unwrap().staged.len(), 1);
    r.g.unstage_all(&r.dir).unwrap();
    assert!(r.g.status(&r.dir).unwrap().staged.is_empty());
    std::fs::remove_file(r.dir.join("x.txt")).unwrap();
    let a = first_commit(&r);
    write(&r.dir, ".gitignore", "*.log\n");
    write(&r.dir, "skip.log", "ignored\n");
    write(&r.dir, "new/n.txt", "n\n");
    let u = r.g.untracked(&r.dir).unwrap();
    assert!(u.contains(&r.dir.join(".gitignore")));
    assert!(u.contains(&r.dir.join("new")));
    assert!(!u.iter().any(|p| p.ends_with("skip.log")));
    assert!(r.g.is_tracked(&r.dir, &a));
    assert!(!r.g.is_tracked(&r.dir, &r.dir.join("skip.log")));
    r.g.commit_with(&r.dir, "first, fixed", true, true).unwrap();
    assert_eq!(r.g.head_message(&r.dir).unwrap(), "first, fixed");
    let info = r.g.show_commit(&r.dir, "HEAD").unwrap();
    assert!(info.parents.is_empty());
    assert_eq!(info.files, vec![('A', a.clone())]);
    // 作業ツリーの変更を捨てる
    write(&r.dir, "a.txt", "changed\n");
    r.g.discard(&r.dir, std::slice::from_ref(&a), false)
        .unwrap();
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one\ntwo\nthree\n");
    r.g.untrack(&r.dir, &a).unwrap();
    assert!(!r.g.is_tracked(&r.dir, &a));
}

#[test]
fn stage_and_unstage_chosen_paths() {
    let Some(r) = repo("paths") else { return };
    // 最初のコミットの前: フォルダごとと一番上 (`.`)
    write(&r.dir, "d/a.txt", "a\n");
    write(&r.dir, "b.txt", "b\n");
    r.g.stage_paths(&r.dir, &[r.dir.join("d")]).unwrap();
    assert_eq!(r.g.status(&r.dir).unwrap().staged.len(), 1);
    r.g.unstage_paths(&r.dir, std::slice::from_ref(&r.dir))
        .unwrap();
    assert!(r.g.status(&r.dir).unwrap().staged.is_empty());
    std::fs::remove_dir_all(r.dir.join("d")).unwrap();
    std::fs::remove_file(r.dir.join("b.txt")).unwrap();
    let a = first_commit(&r);
    // コミットの後: ファイルを選んでステージし、外す
    write(&r.dir, "a.txt", "changed\n");
    write(&r.dir, "c.txt", "c\n");
    r.g.stage_paths(&r.dir, &[a.clone(), r.dir.join("c.txt")])
        .unwrap();
    assert_eq!(r.g.status(&r.dir).unwrap().staged.len(), 2);
    r.g.unstage_paths(&r.dir, std::slice::from_ref(&a)).unwrap();
    assert_eq!(r.g.status(&r.dir).unwrap().staged.len(), 1);
}

#[test]
fn pull_fast_forward_and_diverged() {
    let Some(r) = repo("pull") else { return };
    let bare = r.dir.with_extension("pullbare");
    let other = r.dir.with_extension("other");
    let _ = std::fs::remove_dir_all(&bare);
    let _ = std::fs::remove_dir_all(&other);
    let ok = |args: &[&str]| {
        assert!(
            Command::new("git")
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    ok(&[
        "init",
        "-q",
        "--bare",
        "-b",
        "main",
        &bare.to_string_lossy(),
    ]);
    first_commit(&r);
    git(
        &r.dir,
        &["remote", "add", "origin", &bare.to_string_lossy()],
    );
    git(&r.dir, &["push", "-q", "-u", "origin", "main"]);
    ok(&[
        "clone",
        "-q",
        &bare.to_string_lossy(),
        &other.to_string_lossy(),
    ]);
    for (k, v) in [
        ("user.name", "O"),
        ("user.email", "o@example.invalid"),
        ("commit.gpgsign", "false"),
    ] {
        git(&other, &["config", k, v]);
    }
    write(&other, "o.txt", "o\n");
    git(&other, &["add", "."]);
    git(&other, &["commit", "-q", "-m", "other"]);
    git(&other, &["push", "-q"]);
    let cancel = AtomicBool::new(false);
    let mut p = |_s: String| {};
    r.g.pull(&r.dir, PullMode::Default, &mut p, &cancel)
        .unwrap();
    assert!(r.dir.join("o.txt").exists());
    // 分かれると、設定がなければ断る。rebase を選べば通る
    write(&other, "o.txt", "o2\n");
    git(&other, &["commit", "-q", "-am", "other2"]);
    git(&other, &["push", "-q"]);
    write(&r.dir, "mine.txt", "m\n");
    git(&r.dir, &["add", "."]);
    git(&r.dir, &["commit", "-q", "-m", "mine"]);
    if r.g.config_get(&r.dir, "pull.rebase").is_none()
        && r.g.config_get(&r.dir, "pull.ff").is_none()
    {
        assert_eq!(
            r.g.pull(&r.dir, PullMode::Default, &mut p, &cancel),
            Err(Error::Diverged)
        );
    }
    r.g.pull(&r.dir, PullMode::Rebase, &mut p, &cancel).unwrap();
    assert_eq!(r.g.status(&r.dir).unwrap().ahead_behind, Some((1, 0)));
    assert!(!r.g.head_pushed(&r.dir));
    // remote のブランチを消す
    git(&r.dir, &["push", "-q", "origin", "main:gone"]);
    r.g.remote_branch_delete(&r.dir, "origin", "gone", &mut p, &cancel)
        .unwrap();
    r.g.push_force(&r.dir, &mut p, &cancel).unwrap();
    assert!(r.g.head_pushed(&r.dir));
    let _ = std::fs::remove_dir_all(&bare);
    let _ = std::fs::remove_dir_all(&other);
}

/// 作業ツリーからの相対のパス。Windows では大文字と小文字の違いを区別しない (04 §1.5)。
#[test]
fn relative_paths_follow_the_case_rule() {
    let (w, p) = (Path::new("/Work/Repo"), Path::new("/work/repo/Src/a.rs"));
    assert_eq!(relative(w, p, true), Some(PathBuf::from("Src/a.rs")));
    assert_eq!(relative(w, p, false), None);
    // 名前の途中までが同じだけのフォルダは、下ではない
    assert_eq!(relative(w, Path::new("/work/repository/a"), true), None);
    assert_eq!(relative(w, Path::new("/work"), true), None);
    assert_eq!(relative(w, w, false), Some(PathBuf::new()));
}

/// 違う大文字と小文字で開いたファイルでも、index の内容と blame が分かる。
#[cfg(windows)]
#[test]
fn finds_files_opened_with_another_case() {
    let Some(r) = repo("case") else { return };
    write(&r.dir, "Src/File.txt", "one\n");
    git(&r.dir, &["add", "-A"]);
    git(&r.dir, &["commit", "-q", "-m", "first"]);
    let dir = PathBuf::from(r.dir.to_string_lossy().to_uppercase());
    let p = dir.join("src").join("file.TXT");
    assert_eq!(
        r.g.index_blob(&r.dir, &p).unwrap().as_deref(),
        Some(&b"one\n"[..])
    );
    assert_eq!(
        r.g.head_blob(&r.dir, &p).unwrap().as_deref(),
        Some(&b"one\n"[..])
    );
    let b = r.g.blame(&r.dir, &p, b"one\n").unwrap();
    assert!(b[0].hash.is_some());
    // 別の名前の項目を作らない
    r.g.stage_content(&r.dir, &p, b"two\n").unwrap();
    assert_eq!(git(&r.dir, &["ls-files"]).trim(), "Src/File.txt");
}

/// `-` で始まる名前 (ほかの人のリポジトリから届くことがある) を、git のオプションとして渡さない。
#[test]
fn names_starting_with_a_dash_are_not_options() {
    let Some(r) = repo("dash") else { return };
    write(&r.dir, "a.txt", "one\n");
    git(&r.dir, &["add", "a.txt"]);
    git(&r.dir, &["commit", "-q", "-m", "first"]);
    for name in ["refs/tags/-l", "refs/heads/-f", "refs/heads/-c"] {
        git(&r.dir, &["update-ref", name, "HEAD"]);
    }
    let left = || git(&r.dir, &["for-each-ref", "--format=%(refname)"]);
    r.g.tag_delete(&r.dir, "-l").unwrap();
    assert!(!left().contains("refs/tags/-l"), "{}", left());
    r.g.switch(&r.dir, "-f", false).unwrap();
    assert_eq!(r.g.head(&r.dir).unwrap(), Head::Branch("-f".into()));
    r.g.switch(&r.dir, "main", false).unwrap();
    r.g.branch_rename(&r.dir, "-f", "f").unwrap();
    r.g.branch_delete(&r.dir, "-c", true).unwrap();
    assert_eq!(left(), "refs/heads/f\nrefs/heads/main\n");
}

/// リポジトリの中を指すリンクを渡しても、根を取り違えない。
#[cfg(unix)]
#[test]
fn discovers_the_root_through_a_link() {
    let Some(r) = repo("link") else { return };
    write(&r.dir, "a/sub/f.txt", "x");
    let link = r.dir.with_extension("ln");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(r.dir.join("a/sub"), &link).unwrap();
    let real = std::fs::canonicalize(&r.dir).unwrap();
    assert_eq!(r.g.discover(&link).unwrap().workdir, real);
    // 根を指すリンクは、渡した形のまま
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&r.dir, &link).unwrap();
    assert_eq!(r.g.discover(&link).unwrap().workdir, link);
    assert_eq!(r.g.discover(&link.join("a")).unwrap().workdir, link);
    let _ = std::fs::remove_file(&link);
}

/// 名前に `/` を含む remote のブランチを、手元の同じ名前で追跡する。
#[test]
fn switches_to_a_branch_of_a_remote_with_a_slash() {
    let Some(r) = repo("slash") else { return };
    write(&r.dir, "f.txt", "x");
    git(&r.dir, &["add", "."]);
    git(&r.dir, &["commit", "-q", "-m", "1"]);
    git(&r.dir, &["remote", "add", "team/a", "."]);
    git(
        &r.dir,
        &["update-ref", "refs/remotes/team/a/feat/x", "HEAD"],
    );
    r.g.switch(&r.dir, "team/a/feat/x", true).unwrap();
    assert_eq!(git(&r.dir, &["branch", "--show-current"]).trim(), "feat/x");
}

/// 外から渡された、リポジトリを指す環境変数を子の git に渡さない。
#[test]
fn repository_variables_are_not_inherited() {
    use evo_platform::{ChildProcess, ProcessCommand, ProcessSpawner};
    #[derive(Default)]
    struct Spy(
        std::sync::Mutex<Vec<ProcessCommand>>,
        evo_platform::OsProcessSpawner,
    );
    impl ProcessSpawner for Spy {
        fn spawn(&self, cmd: &ProcessCommand) -> std::io::Result<Box<dyn ChildProcess>> {
            self.0.lock().unwrap().push(cmd.clone());
            self.1.spawn(cmd)
        }
    }
    let Some(r) = repo("env") else { return };
    let spy = Arc::new(Spy::default());
    let g = Git::locate(None, std::env::var_os("PATH").as_deref(), spy.clone()).expect("git");
    g.discover(&r.dir).unwrap();
    let seen = spy.0.lock().unwrap();
    let last = seen.last().unwrap();
    assert!(last.env_remove.iter().any(|k| k == "GIT_INDEX_FILE"));
    assert!(last.env.contains(&("LANGUAGE".into(), "en".into())));
}

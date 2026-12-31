//! v0.6.7 の操作の試験 (04 §10.7.9)。

use super::tests::{Repo, first_commit, git, repo, write};
use super::*;
use std::process::Command;

fn commit(r: &Repo, name: &str, text: &str, msg: &str) -> String {
    write(&r.dir, name, text);
    git(&r.dir, &["add", "-A"]);
    git(&r.dir, &["commit", "-q", "-m", msg]);
    git(&r.dir, &["rev-parse", "HEAD"]).trim().to_string()
}

fn git_dir(r: &Repo) -> PathBuf {
    r.dir.join(".git")
}

fn quiet() -> (impl FnMut(String), AtomicBool) {
    (|_| {}, AtomicBool::new(false))
}

fn file_url(p: &Path) -> String {
    let p = p.to_string_lossy().replace('\\', "/");
    if p.starts_with('/') {
        format!("file://{p}")
    } else {
        format!("file:///{p}")
    }
}

#[test]
fn reflog_lists_moves() {
    let Some(r) = repo("reflog") else { return };
    assert!(r.g.reflog(&r.dir, 10).unwrap().is_empty());
    first_commit(&r);
    let b = commit(&r, "b.txt", "b\n", "second");
    git(&r.dir, &["reset", "-q", "--hard", "HEAD~1"]);
    let v = r.g.reflog(&r.dir, 10).unwrap();
    assert_eq!(v.len(), 3);
    let c = |i: usize| v[i].commit.clone().unwrap();
    assert_eq!(c(0).refs, "HEAD@{0}");
    assert!(c(0).subject.starts_with("reset:"));
    // 消えたコミットが見つかる
    assert_eq!(c(1).hash, b);
    assert_eq!(c(1).date.len(), "2026-12-22 00:00".len());
    assert_eq!(r.g.reflog(&r.dir, 2).unwrap().len(), 2);
}

#[test]
fn worktrees_add_lock_remove() {
    let Some(r) = repo("worktree") else { return };
    first_commit(&r);
    let side = r.dir.join("wt side");
    r.g.worktree_add(&r.dir, &side, "topic", None).unwrap();
    let v = r.g.worktrees(&r.dir).unwrap();
    assert_eq!(v.len(), 2);
    assert!(v[0].main && v[0].current);
    assert_eq!(v[1].branch.as_deref(), Some("topic"));
    assert!(!v[1].current && !v[1].locked && !v[1].missing);

    // 足した作業ツリーから見ると、ブランチは元の `.git` にある
    let root = r.g.discover(&side).unwrap();
    assert_ne!(root.git_dir, root.common_dir);
    assert!(root.common_dir.join("refs").join("heads").is_dir());
    assert_eq!(
        std::fs::canonicalize(&root.common_dir).unwrap(),
        std::fs::canonicalize(git_dir(&r)).unwrap()
    );
    let main = r.g.discover(&r.dir).unwrap();
    assert_eq!(main.git_dir, main.common_dir);

    // 切り離した HEAD
    let det = r.dir.join("wt-det");
    r.g.worktree_add(&r.dir, &det, "", None).unwrap();
    assert_eq!(r.g.worktrees(&r.dir).unwrap()[2].branch, None);

    r.g.worktree_lock(&r.dir, &det, true).unwrap();
    assert!(r.g.worktrees(&r.dir).unwrap()[2].locked);
    assert!(r.g.worktree_remove(&r.dir, &det).is_err());
    r.g.worktree_lock(&r.dir, &det, false).unwrap();
    r.g.worktree_remove(&r.dir, &det).unwrap();
    assert!(!det.exists());

    // 変更があれば消さない
    write(&side, "new.txt", "x\n");
    assert_eq!(
        r.g.worktree_remove(&r.dir, &side),
        Err(Error::WorktreeDirty)
    );
    std::fs::remove_dir_all(&side).unwrap();
    assert!(r.g.worktrees(&r.dir).unwrap()[1].missing);
    r.g.worktree_prune(&r.dir).unwrap();
    assert_eq!(r.g.worktrees(&r.dir).unwrap().len(), 1);
}

#[test]
fn worktree_tracks_a_remote_branch() {
    let Some(r) = repo("wtremote") else { return };
    first_commit(&r);
    git(&r.dir, &["branch", "far"]);
    let c = r.dir.join("clone");
    git(&r.dir, &["clone", "-q", ".", "clone"]);
    r.g.worktree_add(&c, &r.dir.join("wt"), "far", None)
        .unwrap();
    let up = git(
        &r.dir.join("wt"),
        &["rev-parse", "--abbrev-ref", "far@{upstream}"],
    );
    assert_eq!(up.trim(), "origin/far");
}

#[test]
fn bisect_finds_the_commit() {
    let Some(r) = repo("bisect") else { return };
    let good = commit(&r, "n.txt", "0\n", "c0");
    let mut all = vec![good.clone()];
    for i in 1..=8 {
        all.push(commit(&r, "n.txt", &format!("{i}\n"), &format!("c{i}")));
    }
    let g = git_dir(&r);
    assert_eq!(r.g.bisect(&r.dir, &g).unwrap(), None);
    assert_eq!(
        r.g.bisect_start(&r.dir, &g, "HEAD", "nope"),
        Err(Error::NoRevision("nope".into()))
    );
    assert_eq!(
        r.g.bisect_start(&r.dir, &g, &good, "HEAD"),
        Err(Error::BisectOrder)
    );
    assert_eq!(Git::operation(&g), None);

    // c6 から悪いことにする
    let mut b =
        r.g.bisect_start(&r.dir, &g, "HEAD", &good)
            .unwrap()
            .unwrap();
    assert!(b.ready);
    assert_eq!(b.total, 8);
    assert_eq!(Git::operation(&g), Some(Operation::Bisect));
    let mut turns = 0;
    while b.found.is_none() {
        let n: u32 = std::fs::read_to_string(r.dir.join("n.txt"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_eq!(b.commits.iter().filter(|c| c.current).count(), 1);
        let m = if n >= 6 {
            BisectMark::Bad
        } else {
            BisectMark::Good
        };
        b = r.g.bisect_mark(&r.dir, &g, m).unwrap().unwrap();
        turns += 1;
        assert!(turns < 6);
    }
    assert_eq!(b.found.unwrap().hash, all[6]);
    r.g.op_abort(&r.dir, Operation::Bisect).unwrap();
    assert_eq!(Git::operation(&g), None);
    assert_eq!(r.g.head(&r.dir).unwrap(), Head::Branch("main".into()));

    // 飛ばしたコミットだけが残る
    let mut b =
        r.g.bisect_start(&r.dir, &g, "HEAD", &all[6])
            .unwrap()
            .unwrap();
    assert_eq!(b.total, 2);
    b =
        r.g.bisect_mark(&r.dir, &g, BisectMark::Skip)
            .unwrap()
            .unwrap_or(b);
    assert!(b.only_skipped && b.found.is_none());
    r.g.bisect_reset(&r.dir).unwrap();
}

#[test]
fn patches_from_commits() {
    let Some(r) = repo("patch") else { return };
    first_commit(&r);
    commit(&r, "日本 語.txt", "a\r\nb\r\nc\r\n", "二つ目");
    let c3 = commit(&r, "日本 語.txt", "a\r\nB\r\nc\r\n", "三つ目");
    let g = git_dir(&r);
    let out = r.dir.join("out");
    let one = r.g.format_patch(&r.dir, &g, "HEAD", &out).unwrap();
    assert_eq!(one.len(), 1);
    std::assert_matches!(
        r.g.format_patch(&r.dir, &g, "HEAD~2..HEAD", &r.dir.join("out2"))
            .map(|v| v.len()),
        Ok(2)
    );
    // 同じ名前があれば書かない
    std::assert_matches!(
        r.g.format_patch(&r.dir, &g, "HEAD", &out),
        Err(Error::Exists(_))
    );
    let info = r.g.patch_info(&r.dir, &one[0]).unwrap();
    assert!(info.mail && info.commits == 1);
    assert_eq!(info.files, ["日本 語.txt"]);

    // 前に戻して、コミットとして当てる
    git(&r.dir, &["reset", "-q", "--hard", "HEAD~1"]);
    write(&r.dir, "staged.txt", "x\n");
    git(&r.dir, &["add", "staged.txt"]);
    assert_eq!(r.g.patch_am(&r.dir, &g, &one[0]), Err(Error::HasStaged));
    assert_eq!(Git::operation(&g), None);
    git(&r.dir, &["rm", "-q", "-f", "staged.txt"]);
    r.g.patch_am(&r.dir, &g, &one[0]).unwrap();
    assert_eq!(
        std::fs::read_to_string(r.dir.join("日本 語.txt")).unwrap(),
        "a\r\nB\r\nc\r\n"
    );
    let subject = git(&r.dir, &["log", "-1", "--format=%s"]);
    assert_eq!(subject.trim(), "三つ目");

    // 競合して止まり、やめると元に戻る
    git(&r.dir, &["reset", "-q", "--hard", &format!("{c3}~1")]);
    let head = commit(&r, "日本 語.txt", "a\r\nX\r\nc\r\n", "別");
    assert_eq!(r.g.patch_am(&r.dir, &g, &one[0]), Err(Error::Conflicts));
    let op = Git::operation(&g).unwrap();
    assert_eq!(op, Operation::Am(1, 1));
    r.g.op_abort(&r.dir, op).unwrap();
    assert_eq!(Git::operation(&g), None);
    assert_eq!(git(&r.dir, &["rev-parse", "HEAD"]).trim(), head);

    // 飛ばす
    let _ = r.g.patch_am(&r.dir, &g, &one[0]);
    r.g.op_skip(&r.dir, Operation::Am(1, 1)).unwrap();
    assert_eq!(Git::operation(&g), None);

    // 変更だけを当てる。当たらなければ何も変えない
    std::assert_matches!(
        r.g.patch_apply(&r.dir, &one[0], false),
        Err(Error::PatchFailed(_))
    );
    assert!(r.g.status(&r.dir).unwrap().staged.is_empty());
    assert_eq!(
        r.g.patch_apply(&r.dir, &one[0], true),
        Err(Error::Conflicts)
    );
}

#[test]
fn patches_from_changes() {
    let Some(r) = repo("diffpatch") else { return };
    let a = first_commit(&r);
    let name = a.file_name().unwrap().to_str().unwrap().to_string();
    let old = std::fs::read_to_string(&a).unwrap();
    let file = r.dir.join("x.patch");
    assert!(!r.g.diff_patch(&r.dir, PatchSource::Both, &file).unwrap());
    assert!(!file.exists());
    write(&r.dir, &name, &format!("{old}more\n"));
    assert!(!r.g.diff_patch(&r.dir, PatchSource::Staged, &file).unwrap());
    assert!(
        r.g.diff_patch(&r.dir, PatchSource::Unstaged, &file)
            .unwrap()
    );
    std::assert_matches!(
        r.g.diff_patch(&r.dir, PatchSource::Both, &file),
        Err(Error::Exists(_))
    );
    let info = r.g.patch_info(&r.dir, &file).unwrap();
    assert!(!info.mail);
    assert_eq!(info.files, std::slice::from_ref(&name));
    write(&r.dir, &name, &old);
    r.g.patch_apply(&r.dir, &file, false).unwrap();
    assert_eq!(std::fs::read_to_string(&a).unwrap(), format!("{old}more\n"));
    let bad = write(&r.dir, "bad.patch", "hello\n");
    assert!(r.g.patch_info(&r.dir, &bad).is_err());
}

#[test]
fn sparse_checkout() {
    let Some(r) = repo("sparse") else { return };
    write(&r.dir, "root.txt", "r\n");
    write(&r.dir, ".gitignore", ".env\n");
    write(&r.dir, "a/x/1.txt", "1\n");
    write(&r.dir, "a/日本/2.txt", "2\n");
    commit(&r, "b/3.txt", "3\n", "all");
    write(&r.dir, "b/.env", "secret\n");
    let s = r.g.sparse(&r.dir).unwrap();
    assert_eq!(s.dirs, ["a", "a/x", "a/日本", "b"]);
    assert_eq!(s.chosen, None);

    let want = vec!["a/日本".to_string()];
    assert_eq!(
        r.g.sparse_ignored(&r.dir, &want).unwrap(),
        [r.dir.join("b").join(".env")]
    );
    r.g.sparse_set(&r.dir, &want).unwrap();
    assert!(r.dir.join("a/日本/2.txt").exists());
    assert!(r.dir.join("root.txt").exists());
    assert!(!r.dir.join("a/x").exists() && !r.dir.join("b/3.txt").exists());
    let s = r.g.sparse(&r.dir).unwrap();
    assert_eq!(s.chosen.as_deref(), Some(&want[..]));
    assert!(!s.patterns);
    r.g.sparse_set(&r.dir, &[]).unwrap();
    assert!(!r.dir.join("a").exists());
    assert_eq!(r.g.sparse(&r.dir).unwrap().chosen, Some(Vec::new()));
    r.g.sparse_disable(&r.dir).unwrap();
    assert!(r.dir.join("a/x/1.txt").exists());
    assert_eq!(r.g.sparse(&r.dir).unwrap().chosen, None);

    git(&r.dir, &["sparse-checkout", "set", "--no-cone", "*.txt"]);
    assert!(r.g.sparse(&r.dir).unwrap().patterns);
}

#[test]
fn partial_clone() {
    let Some(r) = repo("partial") else { return };
    write(&r.dir, "root.txt", "r\n");
    commit(&r, "a/1.txt", "1\n", "all");
    git(&r.dir, &["config", "uploadpack.allowFilter", "true"]);
    let url = file_url(&r.dir);
    let (mut p, c) = quiet();
    let parent = r.dir.join("clones");
    std::fs::create_dir_all(&parent).unwrap();
    let full =
        r.g.clone_with(&parent, &url, "full", CloneMode::Full, &mut p, &c)
            .unwrap();
    assert!(!Git::is_partial(&full.join(".git")));
    let sp =
        r.g.clone_with(&parent, &url, "sp", CloneMode::Sparse, &mut p, &c)
            .unwrap();
    assert!(Git::is_partial(&sp.join(".git")));
    assert!(sp.join("root.txt").exists() && !sp.join("a").exists());
    r.g.sparse_set(&sp, &["a".into()]).unwrap();
    // 改行は PC の `core.autocrlf` で変わるので、中身だけを比べる
    let text = std::fs::read_to_string(sp.join("a/1.txt")).unwrap();
    assert_eq!(text.replace("\r\n", "\n"), "1\n");
}

#[test]
fn lfs_track_and_pull() {
    let Some(r) = repo("lfs") else { return };
    first_commit(&r);
    match r.g.lfs(&r.dir) {
        Ok(s) => assert!(s.patterns.is_empty() && s.files.is_empty()),
        // git-lfs がない環境では、わけだけを確かめる
        Err(e) => return assert_eq!(e, Error::NoLfs),
    }
    r.g.lfs_install(&r.dir).unwrap();
    r.g.lfs_track(&r.dir, "*.bin", true).unwrap();
    let data = "x".repeat(2000);
    commit(&r, "日 本.bin", &data, "bin");
    let s = r.g.lfs(&r.dir).unwrap();
    assert!(s.installed);
    assert_eq!(s.patterns, ["*.bin"]);
    assert_eq!(s.files.len(), 1);
    assert_eq!(s.files[0].path, r.dir.join("日 本.bin"));
    assert!(s.files[0].downloaded);

    // 中身を取らずに clone して、後から取る
    let bare = r.dir.join("remote.git");
    git(&r.dir, &["init", "-q", "--bare", "remote.git"]);
    git(&r.dir, &["remote", "add", "origin", &file_url(&bare)]);
    git(&r.dir, &["push", "-q", "origin", "main"]);
    let c = r.dir.join("c");
    let out = Command::new("git")
        .current_dir(&r.dir)
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .args(["clone", "-q", "-b", "main", &file_url(&bare), "c"])
        .output()
        .unwrap();
    assert!(out.status.success());
    git(&c, &["lfs", "install", "--local", "--skip-smudge"]);
    assert!(!r.g.lfs(&c).unwrap().files[0].downloaded);
    let (mut p, stop) = quiet();
    r.g.lfs_pull(&c, &mut p, &stop).unwrap();
    assert!(r.g.lfs(&c).unwrap().files[0].downloaded);
    assert_eq!(std::fs::read_to_string(c.join("日 本.bin")).unwrap(), data);

    r.g.lfs_track(&r.dir, "*.bin", false).unwrap();
    assert!(r.g.lfs(&r.dir).unwrap().patterns.is_empty());
}

//! Git の内容と文を、UTF-8 でない文字コードでも読めるか (04 §10.7、ADR-0099)。
//! 一時フォルダのリポジトリで、本物の git を使う (なければ飛ばす)。

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use evo_app::git;
use evo_core::encoding::{TextEncoding, encode_all};
use evo_core::jobs::{DiffResult, JobOutcome};
use evo_text::Text;
use evo_vcs::Git;

struct Repo {
    dir: PathBuf,
    git: Git,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn enc(label: &str) -> TextEncoding {
    TextEncoding::from_label(label).expect("知っている")
}

fn bytes(label: &str, s: &str) -> Vec<u8> {
    encode_all(&Text::from_str(s), enc(label), false).expect("表せる")
}

impl Repo {
    fn new(name: &str) -> Option<Repo> {
        Command::new("git").arg("--version").output().ok()?;
        let base = std::env::var_os("EVO_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("evo-git-enc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("作れる");
        let git = Git::locate(
            None,
            std::env::var_os("PATH").as_deref(),
            Arc::new(evo_platform::OsProcessSpawner::new()),
        )
        .expect("git")
        .with_text_decoder(git::output_text);
        let r = Repo { dir, git };
        r.run(&["init", "-q", "-b", "main"]);
        for (k, v) in [
            ("user.name", "Tester"),
            ("user.email", "tester@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            r.run(&["config", k, v]);
        }
        Some(r)
    }

    fn run(&self, args: &[&str]) -> Vec<u8> {
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.dir)
            .args(args)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    }

    fn write(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.dir.join(name);
        std::fs::write(&p, data).expect("書ける");
        p
    }

    fn diff(&self, path: &Path, hint: &str, staged: bool, text: &str) -> DiffResult {
        match git::diff(
            &self.git,
            &self.dir,
            path,
            enc(hint),
            staged,
            &Text::from_str(text),
        ) {
            JobOutcome::Diff(r) => *r,
            o => panic!("{o:?}"),
        }
    }
}

const OLD: &str = "設定の説明です。\n名前と住所を書きます。\n";
const NEW: &str = "設定の説明です。\n名前と電話番号を書きます。\n";

/// 開いていないファイルのステージした変更は、文書の文字コードが分からない (UTF-8 が渡る)。
#[test]
fn staged_changes_of_unopened_files() {
    let Some(r) = Repo::new("staged") else { return };
    for label in ["shift_jis", "euc-jp", "utf-8"] {
        let name = format!("{label}.txt");
        let p = r.write(&name, &bytes(label, OLD));
        r.run(&["add", &name]);
        r.run(&["commit", "-q", "-m", "x"]);
        r.write(&name, &bytes(label, NEW));
        r.run(&["add", &name]);
        let d = r.diff(&p, "utf-8", true, "");
        assert_eq!(d.left.to_string_lossless(), OLD, "{label}");
        assert_eq!(
            d.right.map(|t| t.to_string_lossless()).as_deref(),
            Some(NEW)
        );
        // ステージの取り消しで index に書き戻すときの文字コード
        assert_eq!(d.right_encoding, Some((enc(label), false)));
    }
}

/// 文字コードを変えた後も、前の版と比べられる。
#[test]
fn a_file_converted_after_the_commit() {
    let Some(r) = Repo::new("converted") else {
        return;
    };
    let p = r.write("a.txt", &bytes("shift_jis", OLD));
    r.run(&["add", "a.txt"]);
    r.run(&["commit", "-q", "-m", "x"]);
    r.write("a.txt", NEW.as_bytes());
    let base = git::base(&r.git, &r.dir, &p, enc("utf-8")).expect("読める");
    assert_eq!(base.map(|t| t.to_string_lossless()).as_deref(), Some(OLD));
    let d = r.diff(&p, "utf-8", false, NEW);
    assert_eq!((d.view.added, d.view.removed), (1, 1));
    let text = Text::from_str(NEW);
    match git::diff_revision(&r.git, &r.dir, &p, "HEAD", enc("utf-8"), &text) {
        JobOutcome::Diff(d) => assert_eq!(d.left.to_string_lossless(), OLD),
        o => panic!("{o:?}"),
    }
}

/// `working-tree-encoding` を付けたファイルは、Git の中では UTF-8、作業ツリーでは Shift_JIS。
#[test]
fn working_tree_encoding_is_respected() {
    let Some(r) = Repo::new("wte") else { return };
    r.write(
        ".gitattributes",
        b"*.txt text eol=lf working-tree-encoding=SJIS\n",
    );
    let p = r.write("a.txt", &bytes("shift_jis", OLD));
    r.run(&["add", "."]);
    assert_eq!(r.run(&["cat-file", "-p", ":a.txt"]), OLD.as_bytes());
    let base = git::base(&r.git, &r.dir, &p, enc("shift_jis")).expect("読める");
    assert_eq!(base.map(|t| t.to_string_lossless()).as_deref(), Some(OLD));
}

/// git の設定や、古いコミットの文字コードに左右されずに、メッセージを読み書きする。
#[test]
fn messages_in_other_encodings() {
    let Some(r) = Repo::new("messages") else {
        return;
    };
    // 出力もコミットも CP932 に決めている利用者
    r.run(&["config", "i18n.logOutputEncoding", "CP932"]);
    r.run(&["config", "i18n.commitEncoding", "CP932"]);
    // 文字コードの印があるコミット
    r.write("m.txt", &bytes("shift_jis", "一つ目の変更を入れる\n"));
    r.run(&["commit", "-q", "--allow-empty", "-F", "m.txt"]);
    // 印のない CP932 のコミット (古い道具で作ったもの)
    r.write("m.txt", &bytes("shift_jis", "二つ目の変更を入れる\n"));
    r.run(&[
        "-c",
        "i18n.commitEncoding=UTF-8",
        "commit",
        "-q",
        "--allow-empty",
        "-F",
        "m.txt",
    ]);
    r.git
        .commit_with(&r.dir, "三つ目の変更", true, true)
        .expect("直せる");
    let last = r.git.head_message(&r.dir).expect("読める");
    assert_eq!(last, "三つ目の変更");
    let raw = r.run(&["cat-file", "commit", "HEAD"]);
    assert!(
        raw.ends_with("三つ目の変更\n".as_bytes()),
        "{:?}",
        String::from_utf8_lossy(&raw)
    );
    r.run(&["commit", "-q", "--allow-empty", "-F", "m.txt"]);
    let subjects: Vec<String> = r
        .git
        .log(&r.dir, None, &evo_vcs::LogFilter::default(), 10)
        .expect("読める")
        .into_iter()
        .filter_map(|l| l.commit.map(|c| c.subject))
        .collect();
    assert_eq!(
        subjects,
        [
            "二つ目の変更を入れる",
            "三つ目の変更",
            "一つ目の変更を入れる"
        ]
    );
}

/// UTF-8 と Shift_JIS の行が混ざった出力 (フックが呼ぶ道具など)。
#[test]
fn mixed_output_lines() {
    let mut b = "確かめています\n".as_bytes().to_vec();
    b.extend(bytes("shift_jis", "エラー: 行の終わりに空白があります\n"));
    assert_eq!(
        git::output_text(&b),
        "確かめています\nエラー: 行の終わりに空白があります\n"
    );
}

/// 「髙」を既定と違う番号で書いたファイルの一部だけをステージしても、ほかの行の番号が変わらない
/// (ADR-0103)。
#[test]
fn codes_of_both_sides_are_kept_in_the_index() {
    let Some(r) = Repo::new("codes") else { return };
    let mut old = b"\xEE\xE0\r\n".to_vec(); // 髙
    old.extend(bytes("shift_jis", OLD));
    let p = r.write("a.txt", &old);
    r.run(&["add", "a.txt"]);
    r.run(&["commit", "-q", "-m", "x"]);
    // 作業ツリーでは「髙」の行を消した
    let d = r.diff(&p, "shift_jis", false, NEW);
    let (e, _) = d.right_encoding.expect("ある");
    assert_eq!(
        encode_all(&Text::from_str("髙"), e, false).unwrap(),
        b"\xEE\xE0"
    );
    // index で消した行を HEAD から戻すときも同じ
    r.write("a.txt", &bytes("shift_jis", NEW));
    r.run(&["add", "a.txt"]);
    let d = r.diff(&p, "shift_jis", true, "");
    let (e, _) = d.right_encoding.expect("ある");
    assert_eq!(
        encode_all(&Text::from_str("髙"), e, false).unwrap(),
        b"\xEE\xE0"
    );
}

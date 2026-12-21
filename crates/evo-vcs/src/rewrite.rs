//! v0.6.3 の履歴を書き換える操作 (04 §10.7.6)。
//!
//! rebase (対話の rebase も)、cherry-pick、revert、reset。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::ops::{NO_EDITOR, SEP, all_text, classify, text};
use super::{Error, Git, Result};

/// reset のやり方 (04 §10.7.6)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    /// HEAD だけを動かす (index と作業ツリーはそのまま)
    Soft,
    /// HEAD と index を動かす (作業ツリーはそのまま)
    Mixed,
    /// HEAD、index、作業ツリーを動かす (変更を捨てる)
    Hard,
}

/// 対話の rebase の予定の1行 (古い順)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoCommit {
    /// 短いハッシュ
    pub hash: String,
    /// 件名
    pub subject: String,
}

/// 対話の rebase で git が止まった所 (`rebase-merge/done` の最後の行)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseStop {
    /// 最後に行った予定の言葉 (`edit`、`pick` など)
    pub word: String,
    /// その予定の元のハッシュ (書き換える前)
    pub hash: String,
}

/// 対話の rebase の予定で使える言葉 (短い形も。04 §10.7.6)。
pub const TODO_WORDS: &[(&str, &str)] = &[
    ("pick", "p"),
    ("reword", "r"),
    ("edit", "e"),
    ("squash", "s"),
    ("fixup", "f"),
    ("drop", "d"),
];

/// 予定の言葉を長い形にする (知らない言葉なら `None`)。
pub fn todo_word(w: &str) -> Option<&'static str> {
    let w = w.to_ascii_lowercase();
    TODO_WORDS
        .iter()
        .find(|(long, short)| *long == w || *short == w)
        .map(|(long, _)| *long)
}

/// `GIT_SEQUENCE_EDITOR` に渡すコマンド。git は最後に予定のファイルのパスを足して動かす。
/// `exe` (evoeditor 自身) は `--git-sequence-editor <src>` で、`src` を予定のファイルに写す。
pub fn sequence_editor_command(exe: &Path, src: &Path) -> String {
    // git は sh で動かすので、`/` の形にして二重引用符で囲む (Windows のパスも通る)
    let q = |p: &Path| {
        let s = p.to_string_lossy().replace('\\', "/");
        format!("\"{}\"", s.replace('"', "\\\""))
    };
    format!("{} --git-sequence-editor {}", q(exe), q(src))
}

impl Git {
    /// `git rebase <先>` (エディタは開かせない)。
    pub fn rebase(&self, workdir: &Path, onto: &str) -> Result<String> {
        self.run_op(workdir, &["rebase", "--end-of-options", onto])
    }

    /// 対話の rebase の予定の一覧 (`<元>..HEAD` を古い順。マージのコミットは除く)。
    pub fn rebase_todo(&self, workdir: &Path, base: &str) -> Result<Vec<TodoCommit>> {
        let fmt = format!("--format=%h{SEP}%s");
        let range = format!("{base}..HEAD");
        let out = self.run_ok(
            workdir,
            &[
                "log",
                "--reverse",
                "--no-merges",
                &fmt,
                "--end-of-options",
                &range,
            ],
        )?;
        Ok(text(&out)
            .lines()
            .filter_map(|l| {
                let (h, s) = l.split_once(SEP)?;
                Some(TodoCommit {
                    hash: h.to_string(),
                    subject: s.to_string(),
                })
            })
            .collect())
    }

    /// 対話の rebase。`todo` は直した予定の一覧のファイル。`exe` は evoeditor 自身。
    pub fn rebase_interactive(
        &self,
        workdir: &Path,
        base: &str,
        todo: &Path,
        exe: &Path,
    ) -> Result<String> {
        let editor = sequence_editor_command(exe, todo);
        let mut env: Vec<(&str, &str)> = NO_EDITOR.to_vec();
        env.push(("GIT_SEQUENCE_EDITOR", &editor));
        let args: Vec<OsString> = ["rebase", "-i", "--end-of-options", base]
            .iter()
            .map(OsString::from)
            .collect();
        let out = self.run_raw(Some(workdir), &args, None, &env, None)?;
        if !out.ok() {
            return Err(classify(&out));
        }
        Ok(super::tail(&all_text(&out), 20))
    }

    /// 対話の rebase が止まった所 (`rebase-merge/done` の最後の予定)。rebase 中でなければ `None`。
    pub fn rebase_stop(git_dir: &Path) -> Option<RebaseStop> {
        let done = std::fs::read_to_string(git_dir.join("rebase-merge").join("done")).ok()?;
        let last = done
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))?;
        let mut it = last.split_whitespace();
        let word = todo_word(it.next()?).unwrap_or("pick").to_string();
        let hash = it.next()?.to_string();
        Some(RebaseStop { word, hash })
    }

    /// rebase の止まった所で HEAD の件名を直し (2行目からは元のまま)、続ける (v0.6.4)。
    pub fn reword_continue(&self, workdir: &Path, subject: &str) -> Result<String> {
        let msg = self.head_message(workdir)?;
        let rest = msg.split_once('\n').map_or("", |(_, r)| r);
        let new = if rest.trim().is_empty() {
            subject.to_string()
        } else {
            format!("{subject}\n{rest}")
        };
        self.commit_with(workdir, &new, true, true)?;
        self.op_continue(workdir, super::Operation::Rebase(0, 0))
    }

    /// `git cherry-pick <コミット>`。
    pub fn cherry_pick(&self, workdir: &Path, rev: &str) -> Result<String> {
        self.run_op(workdir, &["cherry-pick", "--end-of-options", rev])
    }

    /// `git revert --no-edit <コミット>`。マージのコミットは1番目の親を主にする (`-m 1`)。
    pub fn revert(&self, workdir: &Path, rev: &str) -> Result<String> {
        let parents = self.run_ok(
            workdir,
            &["rev-list", "--parents", "-n", "1", "--end-of-options", rev],
        )?;
        let merge = text(&parents).split_whitespace().count() > 2;
        let mut args = vec!["revert", "--no-edit"];
        if merge {
            args.extend(["-m", "1"]);
        }
        args.extend(["--end-of-options", rev]);
        self.run_op(workdir, &args)
    }

    /// `git reset --soft|--mixed|--hard <コミット>`。
    pub fn reset(&self, workdir: &Path, mode: ResetMode, rev: &str) -> Result<String> {
        let m = match mode {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Hard => "--hard",
        };
        // `reset` は `--end-of-options` の後の版を受け付けない (git 2.43)。`-` で始まる版を断り、`--` で版と決める
        if rev.starts_with('-') {
            return Err(Error::Other("revision starts with '-'".into()));
        }
        self.run_op(workdir, &["reset", "-q", m, rev, "--"])
    }

    /// `reset --hard <コミット>` で中身が変わる、作業ツリーにある追跡のファイル。
    pub fn reset_touched(&self, workdir: &Path, rev: &str) -> Result<Vec<PathBuf>> {
        let out = self.run_ok(
            workdir,
            &["diff", "--name-only", "-z", "--end-of-options", rev],
        )?;
        Ok(text(&out)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(|s| workdir.join(s))
            .collect())
    }

    /// `<元>..HEAD` のコミットのどれかが upstream に入っているか (書き換えると強制の push が
    /// 要るか)。upstream がなければ `false`。
    pub fn range_pushed(&self, workdir: &Path, base: &str) -> bool {
        let range = format!("{base}..HEAD");
        let Ok(out) = self.run_ok(
            workdir,
            &["rev-list", "--reverse", "--end-of-options", &range],
        ) else {
            return false;
        };
        let t = text(&out);
        let Some(oldest) = t.lines().next() else {
            return false;
        };
        self.run(
            workdir,
            &["merge-base", "--is-ancestor", oldest.trim(), "@{upstream}"],
        )
        .is_ok_and(|o| o.ok())
    }

    /// 版の名前をコミットにできるか。
    pub fn rev_exists(&self, workdir: &Path, rev: &str) -> bool {
        let r = format!("{rev}^{{commit}}");
        self.run(
            workdir,
            &["rev-parse", "--verify", "-q", "--end-of-options", &r],
        )
        .is_ok_and(|o| o.ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(todo_word("p"), Some("pick"));
        assert_eq!(todo_word("Reword"), Some("reword"));
        assert_eq!(todo_word("f"), Some("fixup"));
        assert_eq!(todo_word("exec"), None);
    }

    #[test]
    fn sequence_editor() {
        let c = sequence_editor_command(
            Path::new(r"C:\Program Files\evo\evoeditor.exe"),
            Path::new(r"E:\repo\.git\evoeditor-todo"),
        );
        assert_eq!(
            c,
            "\"C:/Program Files/evo/evoeditor.exe\" --git-sequence-editor \"E:/repo/.git/evoeditor-todo\""
        );
    }
}

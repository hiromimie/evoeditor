//! ワークスペースの信頼 (06 §6.6、NFR-302、ADR-0056)。
//!
//! 信頼の一覧は設定の場所の `trust.toml` に置き、起動のときに evo-app が読んで渡す。
//! 変えたら、ジョブで書き直す。

use std::path::{Path, PathBuf};

use evo_ui::{Message, Notice};

use crate::core::{Core, JobPurpose};
use crate::jobs::JobKind;
use crate::paths::{same, within};
use crate::sanitize::sanitize;
use crate::ui::{ConfirmAction, ConfirmState};

/// 信頼の確認で選んだもの (v0.5。06 §6.6、05 §2.10)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TrustAnswer {
    /// このフォルダか親を信頼して `trust.toml` に書く (信頼するフォルダ、尋ねたフォルダ)
    Save(PathBuf, PathBuf),
    /// その起動の間だけ信頼する
    Once(PathBuf),
    /// 信頼しない (その起動の間は尋ねない)
    Decline(PathBuf),
}

/// 信頼を待っている操作 (v0.5)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TrustWait {
    /// Git のリポジトリを探す (探すフォルダ)
    Git(PathBuf),
    /// 言語サーバーにつなぐ (信頼したら開いている文書をすべて渡すので、ここでは何もしない)
    Lsp,
    /// タスクを動かす (v0.6.16。04 §12.2)
    Task(Box<crate::tasks::TaskSpec>),
    /// 外部コマンドに通す (文書とコマンド。v0.6.16。04 §2.6)
    Filter(crate::jobs::DocId, String),
}

/// 信頼の確認画面の状態 (v0.5。06 §6.6)。
#[derive(Debug, Default)]
pub(crate) struct TrustRun {
    /// その起動の間だけ信頼したフォルダ
    once: Vec<PathBuf>,
    /// その起動の間は尋ねないフォルダ
    declined: Vec<PathBuf>,
    /// 尋ねているフォルダ
    asking: Option<PathBuf>,
    /// 信頼を待っている操作 (フォルダ、操作)
    waits: Vec<(PathBuf, TrustWait)>,
    /// ユーザーのホームのフォルダ (親として出さない)
    pub home: Option<PathBuf>,
}

/// 一覧のどれかが `dir` を信頼しているか (親を信頼すれば下も信頼する)。
pub fn is_trusted(list: &[PathBuf], dir: &Path) -> bool {
    list.iter().any(|t| within(dir, t))
}

/// `dir` を信頼しているもの (`dir` 自身か親)。
fn trusting<'a>(list: &'a [PathBuf], dir: &Path) -> Option<&'a PathBuf> {
    list.iter().find(|t| within(dir, t))
}

/// 一覧に `dir` を足すか (`trusted`)、`dir` とその下の記録を外す。変わったら真。
/// 画面の一覧と `trust.toml` の両方に同じ決まりを当てる (ADR-0090)。
pub fn set_trusted(list: &mut Vec<PathBuf>, dir: &Path, trusted: bool) -> bool {
    if trusted && is_trusted(list, dir) {
        return false;
    }
    let before = list.len();
    // 足すときも、下のフォルダの記録は `dir` に含まれるので外す
    list.retain(|t| !within(t, dir));
    if trusted {
        list.push(dir.to_path_buf());
        return true;
    }
    list.len() != before
}

impl Core {
    /// 信頼の一覧を渡す (起動のとき。evo-app が `trust.toml` から読む)。
    pub fn set_trust_list(&mut self, list: Vec<PathBuf>) {
        self.trust = list;
    }

    /// ユーザーのホームのフォルダ (信頼の確認で、親として出さない。v0.5)。
    pub fn set_home_dir(&mut self, home: Option<PathBuf>) {
        self.trust_run.home = home;
    }

    /// 信頼の一覧。
    pub fn trust_list(&self) -> &[PathBuf] {
        &self.trust
    }

    /// 開いているフォルダ。
    pub fn workspace_root(&self) -> Option<PathBuf> {
        self.tree_root().map(Path::to_path_buf)
    }

    /// 開いているフォルダを信頼しているか。フォルダを開いていなければ `None`。
    pub fn workspace_trusted(&self) -> Option<bool> {
        let root = self.tree_root()?;
        Some(self.trusted_now(root))
    }

    /// `dir` を信頼しているか (今回だけの信頼を含む)。
    pub(crate) fn trusted_now(&self, dir: &Path) -> bool {
        is_trusted(&self.trust, dir) || is_trusted(&self.trust_run.once, dir)
    }

    /// `dir` を信頼するかを、まだ尋ねていない (尋ねている途中でも、断られた後でもない)。
    pub(crate) fn trust_can_ask(&self, dir: &Path) -> bool {
        self.trust_run.asking.is_none() && !is_trusted(&self.trust_run.declined, dir)
    }

    /// 信頼が要る操作の前に呼ぶ (06 §6.6。子プロセスを起こす前の確認はここに1か所)。
    /// 信頼していれば真。していなければ、まだ尋ねていないときだけ確認画面を出し、
    /// 信頼したら `wait` を行う。
    pub(crate) fn require_trust(&mut self, dir: &Path, wait: TrustWait) -> bool {
        if self.trusted_now(dir) {
            return true;
        }
        if is_trusted(&self.trust_run.declined, dir) {
            return false;
        }
        if !self.trust_run.waits.iter().any(|(_, w)| *w == wait) {
            self.trust_run.waits.push((dir.to_path_buf(), wait));
        }
        if self.trust_run.asking.is_some() {
            return false;
        }
        self.trust_run.asking = Some(dir.to_path_buf());
        self.ask_trust(dir.to_path_buf());
        false
    }

    /// 信頼するかを尋ねる (05 §2.10)。
    fn ask_trust(&mut self, dir: PathBuf) {
        let show = sanitize(&dir.to_string_lossy());
        let parent = dir.parent().filter(|p| {
            p.parent().is_some() && !self.trust_run.home.as_ref().is_some_and(|h| same(h, p))
        });
        let mut choices = vec![(
            "choice-trust-folder",
            ConfirmAction::Trust(TrustAnswer::Save(dir.clone(), dir.clone())),
        )];
        let mut parent_choice = None;
        if let Some(p) = parent {
            parent_choice = Some(
                Message::new("choice-trust-parent").arg("path", sanitize(&p.to_string_lossy())),
            );
            choices.push((
                "choice-trust-parent",
                ConfirmAction::Trust(TrustAnswer::Save(p.to_path_buf(), dir.clone())),
            ));
        }
        choices.push((
            "choice-trust-once",
            ConfirmAction::Trust(TrustAnswer::Once(dir.clone())),
        ));
        choices.push((
            "choice-trust-no",
            ConfirmAction::Trust(TrustAnswer::Decline(dir.clone())),
        ));
        let mut c = ConfirmState::new(Message::new("confirm-trust").arg("path", show), choices);
        if let Some(m) = parent_choice {
            c.choices[1].0 = m;
        }
        c.details = vec![
            self.labels
                .get("confirm-trust-detail")
                .cloned()
                .unwrap_or_else(|| {
                    "git, language servers, tasks and external commands will run in this folder."
                        .into()
                }),
        ];
        self.push_confirm(c);
    }

    /// 確認で選んだ (05 §2.10)。
    pub(crate) fn trust_answered(&mut self, a: TrustAnswer) {
        self.trust_run.asking = None;
        match a {
            TrustAnswer::Save(dir, _asked) => {
                if self.change_trust(&dir, true) {
                    self.notify(Notice::info(
                        Message::new("notice-trust-added")
                            .arg("path", sanitize(&dir.to_string_lossy())),
                    ));
                }
            }
            TrustAnswer::Once(dir) => self.trust_run.once.push(dir),
            TrustAnswer::Decline(dir) => {
                self.trust_run.declined.push(dir);
                self.git.waiting = None;
            }
        }
        self.redraw = true;
        // 待っていた操作のうち、信頼したものを行う。断ったものは捨てる
        let waits = std::mem::take(&mut self.trust_run.waits);
        let mut rest = Vec::new();
        for (dir, w) in waits {
            if self.trusted_now(&dir) {
                self.run_trust_wait(w);
            } else if !is_trusted(&self.trust_run.declined, &dir) {
                rest.push((dir, w));
            }
        }
        // 別のフォルダが待っていれば、続けて尋ねる
        if let Some((dir, _)) = rest.first().cloned() {
            self.trust_run.asking = Some(dir.clone());
            self.ask_trust(dir);
        }
        self.trust_run.waits = rest;
        // 言語サーバーを始める (04 §11.1)
        self.lsp_open_all();
    }

    /// 「信頼しない」を忘れる (コマンドで選び直したとき)。
    pub(crate) fn trust_run_forget_decline(&mut self, dir: &Path) {
        self.trust_run.declined.retain(|t| !within(dir, t));
    }

    fn run_trust_wait(&mut self, w: TrustWait) {
        match w {
            TrustWait::Git(dir) => self.git_discover_trusted(dir),
            TrustWait::Lsp => {}
            TrustWait::Task(spec) => self.task_trusted(*spec),
            TrustWait::Filter(doc, command) => {
                if self.docs.contains_key(&doc) {
                    self.with_doc(doc, |c| c.filter_start(&command));
                }
            }
        }
    }

    /// `workspace.trust`。
    pub(crate) fn cmd_trust(&mut self) {
        let Some(root) = self.work_root() else {
            return;
        };
        if !self.change_trust(&root, true) {
            self.info("notice-trust-already");
            return;
        }
        self.trust_run.declined.retain(|t| !within(t, &root));
        self.notify(Notice::info(
            Message::new("notice-trust-added").arg("path", sanitize(&root.to_string_lossy())),
        ));
        // 信頼が要る機能を始める (v0.5)
        if self.tree_root().is_none() {
            self.git.root = Some(root.clone());
        }
        self.git_discover(root);
        self.lsp_open_all();
    }

    /// `workspace.untrust`。開いているフォルダと、その下の記録を外す。親を信頼していれば外せない。
    pub(crate) fn cmd_untrust(&mut self) {
        let Some(root) = self.work_root() else {
            return;
        };
        let changed = self.change_trust(&root, false);
        if let Some(parent) = trusting(&self.trust, &root) {
            let m = Message::new("notice-trust-parent")
                .arg("path", sanitize(&parent.to_string_lossy()));
            self.notify(Notice::warning(m));
            return;
        }
        if !changed {
            self.info("notice-trust-not-trusted");
            return;
        }
        self.notify(Notice::info(
            Message::new("notice-trust-removed").arg("path", sanitize(&root.to_string_lossy())),
        ));
        self.trust_run.once.retain(|t| !within(t, &root));
        // 信頼しなくなったので git と言語サーバーを止める (v0.5。ADR-0068、ADR-0069)
        self.git_restrict();
        self.lsp_untrusted(&root);
        self.tasks_untrusted();
    }

    /// 一覧を変え、`trust.toml` にも同じ変更を当てるジョブを出す。変わらなければ偽。
    fn change_trust(&mut self, dir: &Path, trusted: bool) -> bool {
        if !set_trusted(&mut self.trust, dir, trusted) {
            return false;
        }
        let doc = self.main_id();
        self.start_job(
            doc,
            JobKind::UpdateTrust {
                dir: dir.to_path_buf(),
                trusted,
            },
            JobPurpose::WriteTrust,
        );
        self.redraw = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:{}", s.replace('/', "\\")))
        } else {
            PathBuf::from(s)
        }
    }

    #[test]
    fn parent_trusts_children() {
        let list = vec![p("/w/a")];
        assert!(is_trusted(&list, &p("/w/a")));
        assert!(is_trusted(&list, &p("/w/a/b/c")));
        assert!(!is_trusted(&list, &p("/w/ab")));
        assert!(!is_trusted(&list, &p("/w")));
        assert!(!is_trusted(&[], &p("/w")));
    }

    #[cfg(windows)]
    #[test]
    fn case_insensitive_on_windows() {
        let list = vec![PathBuf::from(r"C:\Work\A")];
        assert!(is_trusted(&list, Path::new(r"c:\work\a\b")));
    }
}

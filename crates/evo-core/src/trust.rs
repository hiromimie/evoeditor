//! ワークスペースの信頼 (06 §6.6、NFR-302、ADR-0056)。
//!
//! 信頼の一覧は設定の場所の `trust.toml` に置き、起動のときに evo-app が読んで渡す。
//! 変えたら、ジョブで書き直す。

use std::path::{Path, PathBuf};

use evo_ui::{Message, Notice};

use crate::core::{Core, JobPurpose};
use crate::jobs::JobKind;
use crate::sanitize::sanitize;

/// パスを比べるための形 (Windows は大文字と小文字を区別しない)。
fn key(p: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(p.to_string_lossy().to_lowercase())
    } else {
        p.to_path_buf()
    }
}

/// `dir` が `base` と同じか、その下にあるか。
fn within(dir: &Path, base: &Path) -> bool {
    key(dir).starts_with(key(base))
}

/// 一覧のどれかが `dir` を信頼しているか (親を信頼すれば下も信頼する)。
pub fn is_trusted(list: &[PathBuf], dir: &Path) -> bool {
    list.iter().any(|t| within(dir, t))
}

/// `dir` を信頼しているもの (`dir` 自身か親)。
fn trusting<'a>(list: &'a [PathBuf], dir: &Path) -> Option<&'a PathBuf> {
    list.iter().find(|t| within(dir, t))
}

impl Core {
    /// 信頼の一覧を渡す (起動のとき。evo-app が `trust.toml` から読む)。
    pub fn set_trust_list(&mut self, list: Vec<PathBuf>) {
        self.trust = list;
    }

    /// 信頼の一覧。
    pub fn trust_list(&self) -> &[PathBuf] {
        &self.trust
    }

    /// 開いているフォルダを信頼しているか。フォルダを開いていなければ `None`。
    pub fn workspace_trusted(&self) -> Option<bool> {
        let root = self.tree_root()?;
        Some(is_trusted(&self.trust, root))
    }

    /// `workspace.trust`。
    pub(crate) fn cmd_trust(&mut self) {
        let Some(root) = self.tree_root().map(Path::to_path_buf) else {
            return;
        };
        if is_trusted(&self.trust, &root) {
            self.info("notice-trust-already");
            return;
        }
        // 下のフォルダの記録は、親の記録に含まれるので外す
        self.trust.retain(|t| !within(t, &root));
        self.trust.push(root.clone());
        self.save_trust();
        self.notify(Notice::info(
            Message::new("notice-trust-added").arg("path", sanitize(&root.to_string_lossy())),
        ));
    }

    /// `workspace.untrust`。開いているフォルダと、その下の記録を外す。親を信頼していれば外せない。
    pub(crate) fn cmd_untrust(&mut self) {
        let Some(root) = self.tree_root().map(Path::to_path_buf) else {
            return;
        };
        let before = self.trust.len();
        self.trust.retain(|t| !within(t, &root));
        if let Some(parent) = trusting(&self.trust, &root) {
            let m = Message::new("notice-trust-parent")
                .arg("path", sanitize(&parent.to_string_lossy()));
            if self.trust.len() != before {
                self.save_trust();
            }
            self.notify(Notice::warning(m));
            return;
        }
        if self.trust.len() == before {
            self.info("notice-trust-not-trusted");
            return;
        }
        self.save_trust();
        self.notify(Notice::info(
            Message::new("notice-trust-removed").arg("path", sanitize(&root.to_string_lossy())),
        ));
    }

    /// 一覧を書くジョブを出す。
    fn save_trust(&mut self) {
        let doc = self.main_id();
        self.start_job(
            doc,
            JobKind::WriteTrust(self.trust.clone()),
            JobPurpose::WriteTrust,
        );
        self.redraw = true;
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

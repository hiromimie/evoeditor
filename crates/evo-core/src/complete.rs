//! パスの入力欄の補完 (05 §2.13、v0.6.9。ADR-0088)。
//!
//! 欄が1つのパスの入力欄で Tab を押すと、フォルダの中を裏のジョブで調べ、続きを補う。

use std::path::PathBuf;

use crate::core::{Core, Env, JobPurpose};
use crate::jobs::{JobId, JobKind, JobOutcome};
use crate::paths::from_input;
use crate::ui::{InputPurpose, InputState};

/// 並べる候補の数。
const SHOWN: usize = 200;

/// 補完の状態。欄の文字が変わったら捨てる。
#[derive(Debug, Clone, Default)]
pub(crate) struct Completion {
    /// 調べているジョブ
    job: Option<JobId>,
    /// 並べる候補 (欄に入れる文字列)
    pub list: Vec<String>,
}

/// 最後の区切りまでと、その後ろの名前に分ける。
fn split_last(text: &str) -> (&str, &str) {
    let at = text
        .rfind(|c| c == '/' || (cfg!(windows) && c == '\\'))
        .map_or(0, |i| i + 1);
    text.split_at(at)
}

/// 名前の大文字と小文字を区別しない OS か。
const FOLD_CASE: bool = cfg!(any(windows, target_os = "macos"));

fn fold(c: char, fold_case: bool) -> char {
    if fold_case {
        c.to_lowercase().next().unwrap_or(c)
    } else {
        c
    }
}

/// フォルダの項目から、打った文字に続く候補を選ぶ (`FileSystem::list_dir` の結果。ジョブで使う)。
pub fn matching_names(
    entries: impl IntoIterator<Item = (String, bool)>,
    prefix: &str,
    folders_only: bool,
) -> Vec<(String, bool)> {
    let prefix = &*crate::paths::compose(prefix);
    let starts = |name: &str| {
        let name = crate::paths::compose(name);
        let mut n = name.chars();
        prefix.chars().all(|c| {
            n.next()
                .is_some_and(|x| fold(x, FOLD_CASE) == fold(c, FOLD_CASE))
        })
    };
    let mut out: Vec<_> = entries
        .into_iter()
        .filter(|(name, is_dir)| {
            (*is_dir || !folders_only)
                && starts(name)
                && (!name.starts_with('.') || prefix.starts_with('.'))
                && !name.chars().any(char::is_control)
        })
        .collect();
    out.sort_by_cached_key(|(n, _)| (n.to_lowercase(), n.clone()));
    out
}

/// 候補に共通の始まり。
fn common_prefix(names: &[(String, bool)], fold_case: bool) -> &str {
    let Some((first, _)) = names.first() else {
        return "";
    };
    let mut end = first.len();
    for (n, _) in &names[1..] {
        let same = first
            .char_indices()
            .zip(n.chars())
            .take_while(|((_, a), b)| fold(*a, fold_case) == fold(*b, fold_case))
            .last()
            .map_or(0, |((i, a), _)| i + a.len_utf8());
        end = end.min(same);
    }
    &first[..end]
}

/// 補完できる欄なら、フォルダだけを候補にするか。
fn completes(input: &InputState) -> Option<bool> {
    if input.fields.len() != 1 {
        return None;
    }
    match input.purpose {
        InputPurpose::Open
        | InputPurpose::SaveAs(_)
        | InputPurpose::DiffFile
        | InputPurpose::TreeMove(_)
        | InputPurpose::GitPatchChanges(_)
        | InputPurpose::GitPatchApply => Some(false),
        InputPurpose::OpenFolder | InputPurpose::TreeMoveMany(_) => Some(true),
        _ => None,
    }
}

impl Core {
    /// パスの欄で Tab を押したとき。補完できる欄でなければ false。
    pub(crate) fn complete_path(&mut self) -> bool {
        let Some(input) = self.input.as_ref() else {
            return false;
        };
        let Some(folders_only) = completes(input) else {
            return false;
        };
        let (base, prefix) = split_last(&input.fields[0].text);
        let prefix = prefix.to_owned();
        let dir: PathBuf = match &input.purpose {
            InputPurpose::TreeMove(from) => from_input(base, from.parent()),
            InputPurpose::TreeMoveMany(list) => {
                from_input(base, list.first().and_then(|p| p.parent()))
            }
            _ => self.input_path(base),
        };
        let old = self
            .input
            .as_mut()
            .and_then(|i| i.completion.take())
            .and_then(|c| c.job);
        if let Some(j) = old {
            self.cancel_job(j);
        }
        if dir.as_os_str().is_empty() {
            self.info("notice-no-completion");
            return true;
        }
        let job = self.start_job(
            self.main_id(),
            JobKind::CompletePath {
                dir,
                prefix,
                folders_only,
            },
            JobPurpose::CompletePath,
        );
        if let Some(i) = self.input.as_mut() {
            i.candidate = None;
            i.completion = Some(Completion {
                job: Some(job),
                list: Vec::new(),
            });
        }
        self.redraw = true;
        true
    }

    /// 調べ終えた。欄の文字が変わっていれば、結果は使わない。
    pub(crate) fn completion_done(&mut self, id: JobId, outcome: JobOutcome, _env: &Env<'_>) {
        let JobOutcome::PathNames(names) = outcome else {
            return;
        };
        let Some(input) = self
            .input
            .as_mut()
            .filter(|i| i.completion.as_ref().is_some_and(|c| c.job == Some(id)))
        else {
            return;
        };
        self.redraw = true;
        let base = split_last(&input.fields[0].text).0.to_owned();
        let sep = match base.chars().last() {
            Some(c) if c == '/' || c == '\\' => c,
            _ => std::path::MAIN_SEPARATOR,
        };
        let full = |(name, is_dir): &(String, bool)| {
            let mut s = format!("{base}{name}");
            if *is_dir {
                s.push(sep);
            }
            s
        };
        match names.as_slice() {
            [] => {
                input.completion = None;
                self.info("notice-no-completion");
            }
            [one] => {
                let text = full(one);
                input.completion = None;
                input.field().set(text);
            }
            many => {
                let text = format!("{base}{}", common_prefix(many, FOLD_CASE));
                input.completion = Some(Completion {
                    job: None,
                    list: many.iter().take(SHOWN).map(full).collect(),
                });
                input.field().set(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<(String, bool)> {
        list.iter()
            .map(|n| (n.trim_end_matches('/').to_owned(), n.ends_with('/')))
            .collect()
    }

    #[test]
    fn picks_names() {
        let all = names(&["main.rs", "mail/", ".git/", "other", "mai\u{1b}"]);
        assert_eq!(
            matching_names(all.clone(), "ma", false),
            names(&["mail/", "main.rs"])
        );
        assert_eq!(matching_names(all.clone(), "ma", true), names(&["mail/"]));
        assert_eq!(matching_names(all.clone(), "", false).len(), 3);
        assert_eq!(matching_names(all, ".", false), names(&[".git/"]));
    }

    #[test]
    fn common_part() {
        let n = names(&["まとめ1.txt", "まとめ2.txt"]);
        assert_eq!(common_prefix(&n, false), "まとめ");
        let n = names(&["Readme", "README.md"]);
        assert_eq!(common_prefix(&n, true), "Readme");
        assert_eq!(common_prefix(&n, false), "R");
        assert_eq!(split_last("a/b/c"), ("a/b/", "c"));
        assert_eq!(split_last("c"), ("", "c"));
    }
}

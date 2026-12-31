//! 状態表示とタブの文 (05 §2.13、§7)。並べ方と色はフロントエンドが決める。

use evo_i18n::Translator;
use evo_ui::{Message, StatusItem, TabModel};

/// 状態表示の、右側の部分1つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusPart {
    /// 文
    pub text: String,
    /// 押したときに使うコマンド (05 §2.13)
    pub command: Option<&'static str>,
}

/// 状態表示の文。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatusText {
    /// 左側 (名前と、その文書の状態)
    pub left: Vec<String>,
    /// 右側 (位置、文字コードなど)
    pub right: Vec<StatusPart>,
}

/// 状態表示の文を作る。
pub fn status_text(tr: &Translator, items: &[StatusItem]) -> StatusText {
    let mut left: Vec<String> = Vec::new();
    let mut right: Vec<String> = Vec::new();
    let mut commands: Vec<Option<&'static str>> = Vec::new();
    for it in items {
        commands.resize(right.len(), None);
        let command = match it {
            StatusItem::Branch(_) => Some("git.branches"),
            StatusItem::Language { .. } => Some("view.set_language"),
            StatusItem::Encoding { .. } => Some("file.choose_encoding"),
            StatusItem::Eol { .. } => Some("file.set_eol"),
            _ => None,
        };
        match it {
            StatusItem::FileName(n) => left.push(n.clone()),
            StatusItem::Untitled => left.push(tr.id("tui-status-untitled")),
            StatusItem::DiffTitle(m) => left.push(tr.tr(m)),
            StatusItem::Modified => left.push(format!("[{}]", tr.id("tui-status-modified"))),
            StatusItem::ReadOnly(m) => left.push(format!("[{}]", tr.tr(m))),
            StatusItem::Loading { done, total } => {
                let pct = if *total == 0 { 100 } else { done * 100 / total };
                left.push(tr.tr(&Message::new("tui-status-loading").arg("percent", pct)));
            }
            StatusItem::LowConfidence => {
                left.push(format!("[{}]", tr.id("tui-status-low-confidence")));
            }
            StatusItem::Restricted => {
                right.push(format!("[{}]", tr.id("tui-status-restricted")));
            }
            StatusItem::Branch(b) => {
                right.push(tr.tr(&Message::new("tui-status-branch").arg("name", b.as_str())));
            }
            StatusItem::GitAheadBehind { ahead, behind } => {
                let mut s = String::new();
                if *ahead > 0 {
                    s.push_str(&format!("↑{ahead}"));
                }
                if *behind > 0 {
                    if !s.is_empty() {
                        s.push(' ');
                    }
                    s.push_str(&format!("↓{behind}"));
                }
                right.push(s);
            }
            StatusItem::GitUnavailable => right.push(tr.id("tui-status-git-unavailable")),
            StatusItem::GitRestricted => right.push(tr.id("tui-status-git-restricted")),
            StatusItem::Job(m) => left.push(tr.tr(m)),
            StatusItem::SwapUnavailable => {
                left.push(format!("[{}]", tr.id("tui-status-swap-unavailable")));
            }
            StatusItem::LanguageServer { starting } => {
                // 言語の名前 (直前の項目) の横に印を付ける (05 §2.9)
                let mark = if *starting { "…" } else { "!" };
                match right.last_mut() {
                    Some(l) => l.push_str(mark),
                    None => right.push(mark.to_string()),
                }
            }
            StatusItem::Diagnostics { errors, warnings } => {
                let mut s = Vec::new();
                if *errors > 0 {
                    s.push(format!("E{errors}"));
                }
                if *warnings > 0 {
                    s.push(format!("W{warnings}"));
                }
                right.push(s.join(" "));
            }
            StatusItem::DiagnosticHere(_, text) => left.push(text.clone()),
            StatusItem::Language { name, stopped } => {
                if *stopped {
                    right.push(tr.tr(
                        &Message::new("tui-status-language-stopped").arg("name", name.as_str()),
                    ));
                } else {
                    right.push(name.clone());
                }
            }
            StatusItem::Search {
                current,
                total,
                capped,
            } => {
                let m = if *capped {
                    Message::new("tui-status-search-capped").arg("total", *total)
                } else if let Some(c) = current {
                    Message::new("tui-status-search")
                        .arg("current", *c)
                        .arg("total", *total)
                } else {
                    Message::new("tui-status-search-total").arg("total", *total)
                };
                right.push(tr.tr(&m));
            }
            StatusItem::Cursors(n) => {
                right.push(tr.tr(&Message::new("tui-status-cursors").arg("count", *n)));
            }
            StatusItem::Position { line, column } => right.push(
                tr.tr(&Message::new("tui-status-position")
                    .arg("line", *line)
                    .arg("column", *column)),
            ),
            StatusItem::Encoding { name, bom } => {
                if *bom {
                    right.push(format!("{name} {}", tr.id("tui-status-bom")));
                } else {
                    right.push(name.clone());
                }
            }
            StatusItem::Eol { name, mixed } => {
                let name = name.to_ascii_uppercase();
                if *mixed {
                    right.push(tr.tr(&Message::new("tui-status-eol-mixed").arg("eol", name)));
                } else {
                    right.push(name);
                }
            }
            _ => {}
        }
        if command.is_some() && right.len() > commands.len() {
            commands.resize(right.len(), command);
        }
    }
    commands.resize(right.len(), None);
    let right = right
        .into_iter()
        .zip(commands)
        .map(|(text, command)| StatusPart { text, command })
        .collect();
    StatusText { left, right }
}

/// タブの名前。変更していれば、後ろに `*` を付ける。
pub fn tab_title(tr: &Translator, t: &TabModel) -> String {
    let mut s = match (&t.diff_title, &t.title) {
        (Some(d), _) => tr.tr(d),
        (None, Some(n)) => n.clone(),
        (None, None) => tr.id("tui-status-untitled"),
    };
    if t.modified {
        s.push_str(" *");
    }
    s
}

/// 入りきらないときに出すタブの範囲 (先頭と、終わりの次)。前に出ているタブが必ず入る。
/// `mark` は、隠れたタブの数を示す印の幅。隠れたタブがある側には、その分を空ける。
pub fn tab_window(
    widths: &[u32],
    active: usize,
    avail: u32,
    mark: &dyn Fn(usize) -> u32,
) -> (usize, usize) {
    let n = widths.len();
    let mark = |hidden: usize| if hidden == 0 { 0 } else { mark(hidden) };
    let mut first = 0;
    loop {
        let mut used = mark(first);
        let mut end = first;
        while end < n && used + widths[end] + mark(n - end - 1) <= avail {
            used += widths[end];
            end += 1;
        }
        if active < end || first >= active {
            return (first, end.max(first + 1).min(n));
        }
        first += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evo_i18n::Lang;

    #[test]
    fn tab_windows() {
        let window = |widths: &[u32], active, avail| {
            tab_window(widths, active, avail, &|n| n.to_string().len() as u32 + 2)
        };
        assert_eq!(window(&[5, 5, 5], 2, 15), (0, 3));
        // 入りきらない: 右の印 (3桁) を残す
        assert_eq!(window(&[5, 5, 5, 5], 0, 15), (0, 2));
        assert_eq!(window(&[5, 5, 5, 5], 3, 15), (2, 4));
        assert_eq!(window(&[5, 5, 5, 5], 2, 11), (2, 3));
        // 1つも入らない幅でも、前に出ているタブは出す
        assert_eq!(window(&[50, 50], 1, 10), (1, 2));
    }

    /// 押せる部分だけに、コマンドが付く。
    #[test]
    fn status_commands_belong_to_their_parts() {
        let tr = Translator::new(Lang::Ja);
        let s = status_text(
            &tr,
            &[
                StatusItem::FileName("a.rs".into()),
                StatusItem::Language {
                    name: "Rust".into(),
                    stopped: false,
                },
                StatusItem::LanguageServer { starting: true },
                StatusItem::Position { line: 1, column: 2 },
                StatusItem::Eol {
                    name: "lf".into(),
                    mixed: false,
                },
            ],
        );
        assert_eq!(s.left, ["a.rs"]);
        let right: Vec<_> = s.right.iter().map(|p| p.command).collect();
        assert_eq!(
            right,
            [Some("view.set_language"), None, Some("file.set_eol")]
        );
        assert_eq!(s.right[0].text, "Rust…");
        assert_eq!(s.right[2].text, "LF");
    }
}

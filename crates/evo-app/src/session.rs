//! セッションの読み書き (04 §8.7。ADR-0063)。PC ごとの場所の `session.toml`。

use std::path::{Path, PathBuf};

use evo_core::session::{Session, SessionLayout, SessionPane, SessionTab};
use evo_platform::FileSystem;
use evo_ui::{Message, SplitDir};
use toml::{Table, Value as Toml};

use crate::util::write_atomic;

/// ファイルの名前。
pub const SESSION_FILE: &str = "session.toml";
/// 形式の版。
const VERSION: i64 = 1;

fn is_dir(fs: &dyn FileSystem, p: &Path) -> bool {
    fs.metadata(p).is_ok_and(|m| m.is_dir)
}

fn is_file(fs: &dyn FileSystem, p: &Path) -> bool {
    fs.metadata(p).is_ok_and(|m| !m.is_dir)
}

/// 置き場所。
pub fn session_path(local: &Path) -> PathBuf {
    local.join(SESSION_FILE)
}

fn layout_toml(l: &SessionLayout) -> Toml {
    let mut t = Table::new();
    match l {
        SessionLayout::Pane(i) => {
            t.insert("pane".into(), Toml::Integer(*i as i64));
        }
        SessionLayout::Split {
            dir,
            children,
            sizes,
        } => {
            let d = match dir {
                SplitDir::Horizontal => "horizontal",
                _ => "vertical",
            };
            t.insert("split".into(), Toml::String(d.into()));
            t.insert(
                "children".into(),
                Toml::Array(children.iter().map(layout_toml).collect()),
            );
            if !sizes.is_empty() {
                t.insert(
                    "sizes".into(),
                    Toml::Array(sizes.iter().map(|w| Toml::Integer(i64::from(*w))).collect()),
                );
            }
        }
    }
    Toml::Table(t)
}

fn layout_from(v: &Toml, depth: usize) -> Option<SessionLayout> {
    if depth > 32 {
        return None;
    }
    let t = v.as_table()?;
    if let Some(i) = t.get("pane") {
        return Some(SessionLayout::Pane(usize::try_from(i.as_integer()?).ok()?));
    }
    let dir = match t.get("split")?.as_str()? {
        "horizontal" => SplitDir::Horizontal,
        "vertical" => SplitDir::Vertical,
        _ => return None,
    };
    let children = t
        .get("children")?
        .as_array()?
        .iter()
        .map(|c| layout_from(c, depth + 1))
        .collect::<Option<Vec<_>>>()?;
    // 数が合わない、範囲の外の大きさは等分にする (04 §8.7)
    let sizes = t
        .get("sizes")
        .and_then(Toml::as_array)
        .and_then(|a| {
            a.iter()
                .map(|v| {
                    v.as_integer()
                        .and_then(|i| u32::try_from(i).ok())
                        .filter(|i| (1..=1000).contains(i))
                })
                .collect::<Option<Vec<u32>>>()
        })
        .filter(|s| s.len() == children.len())
        .unwrap_or_default();
    Some(SessionLayout::Split {
        dir,
        children,
        sizes,
    })
}

/// 中身を作る。
pub fn session_toml(s: &Session) -> String {
    let mut t = Table::new();
    t.insert("version".into(), Toml::Integer(VERSION));
    t.insert("focus".into(), Toml::Integer(s.focus as i64));
    if let Some((root, shown)) = &s.tree {
        let mut tree = Table::new();
        tree.insert(
            "root".into(),
            Toml::String(root.to_string_lossy().into_owned()),
        );
        tree.insert("shown".into(), Toml::Boolean(*shown));
        t.insert("tree".into(), Toml::Table(tree));
    }
    if let Some(v) = &s.tree_sort {
        t.insert("tree_sort".into(), Toml::String(v.clone()));
    }
    if let Some(w) = s.tree_width {
        t.insert("tree_width".into(), Toml::Integer(i64::from(w)));
    }
    if let Some(l) = &s.layout {
        t.insert("layout".into(), layout_toml(l));
    }
    let panes = s
        .panes
        .iter()
        .map(|p| {
            let mut pt = Table::new();
            pt.insert("active".into(), Toml::Integer(p.active as i64));
            let tabs = p
                .tabs
                .iter()
                .map(|tab| {
                    let mut tt = Table::new();
                    tt.insert(
                        "path".into(),
                        Toml::String(tab.path.to_string_lossy().into_owned()),
                    );
                    if let Some(e) = &tab.encoding {
                        tt.insert("encoding".into(), Toml::String(e.clone()));
                    }
                    tt.insert("line".into(), Toml::Integer(tab.line as i64));
                    tt.insert("column".into(), Toml::Integer(tab.column as i64));
                    tt.insert("top".into(), Toml::Integer(tab.top as i64));
                    tt.insert("wrap".into(), Toml::Boolean(tab.wrap));
                    tt.insert("whitespace".into(), Toml::Boolean(tab.whitespace));
                    Toml::Table(tt)
                })
                .collect();
            pt.insert("tabs".into(), Toml::Array(tabs));
            Toml::Table(pt)
        })
        .collect();
    t.insert("panes".into(), Toml::Array(panes));
    let mut out = String::from(
        "# 前回の終了のときのタブ (evoeditor が書く。04 §8.7)\n# Tabs at the last exit (written by evoeditor)\n",
    );
    out.push_str(&toml::to_string(&t).unwrap_or_default());
    out
}

fn uint(t: &Table, k: &str) -> usize {
    t.get(k)
        .and_then(Toml::as_integer)
        .and_then(|i| usize::try_from(i).ok())
        .unwrap_or(0)
}

/// 中身を読む。読めないか、版が新しければ `Err` (警告の文言)。
pub fn parse_session(src: &str) -> Result<Session, Message> {
    let bad = || Message::new("notice-session-unreadable");
    let t: Table = src.parse().map_err(|_| bad())?;
    match t.get("version").and_then(Toml::as_integer) {
        Some(VERSION) => {}
        _ => return Err(bad()),
    }
    let tree = t.get("tree").and_then(Toml::as_table).and_then(|tr| {
        let root = tr.get("root")?.as_str()?;
        let shown = tr.get("shown").and_then(Toml::as_bool).unwrap_or(true);
        Some((evo_core::paths::from_input(root, None), shown))
    });
    let layout = match t.get("layout") {
        Some(v) => Some(layout_from(v, 0).ok_or_else(bad)?),
        None => None,
    };
    let mut panes = Vec::new();
    for p in t.get("panes").and_then(Toml::as_array).ok_or_else(bad)? {
        let p = p.as_table().ok_or_else(bad)?;
        let mut tabs = Vec::new();
        for tab in p.get("tabs").and_then(Toml::as_array).ok_or_else(bad)? {
            let tab = tab.as_table().ok_or_else(bad)?;
            let Some(path) = tab.get("path").and_then(Toml::as_str) else {
                return Err(bad());
            };
            tabs.push(SessionTab {
                path: evo_core::paths::from_input(path, None),
                encoding: tab
                    .get("encoding")
                    .and_then(Toml::as_str)
                    .map(str::to_string),
                line: uint(tab, "line"),
                column: uint(tab, "column"),
                top: uint(tab, "top"),
                wrap: tab.get("wrap").and_then(Toml::as_bool).unwrap_or(false),
                whitespace: tab
                    .get("whitespace")
                    .and_then(Toml::as_bool)
                    .unwrap_or(false),
            });
        }
        panes.push(SessionPane {
            active: uint(p, "active"),
            tabs,
        });
    }
    Ok(Session {
        tree,
        layout,
        panes,
        focus: uint(&t, "focus"),
        tree_width: t
            .get("tree_width")
            .and_then(Toml::as_integer)
            .and_then(|i| u32::try_from(i).ok())
            .map(|w| w.clamp(16, 200)),
        tree_sort: t
            .get("tree_sort")
            .and_then(Toml::as_str)
            .filter(|v| evo_core::settings::valid_tree_sort(v))
            .map(str::to_owned),
    })
}

/// 書く (原子的に、本人だけが読めるファイルで)。
pub fn write_session(fs: &dyn FileSystem, local: &Path, s: &Session) -> Result<(), String> {
    write_atomic(
        fs,
        &session_path(local),
        session_toml(s).as_bytes(),
        false,
        true,
    )
    .map_err(|e| e.message)
}

/// 読んで、見つからないファイルとフォルダを除く。なければ `Ok(None)`。
/// 返す数は除いたファイルの数。
pub fn read_session(
    fs: &dyn FileSystem,
    local: &Path,
) -> Result<Option<(Session, usize)>, Message> {
    let path = session_path(local);
    if !fs.exists(&path) {
        return Ok(None);
    }
    let mut h = fs
        .open_read(&path)
        .map_err(|_| Message::new("notice-session-unreadable"))?;
    let mut buf = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let n = h
            .read(&mut chunk)
            .map_err(|_| Message::new("notice-session-unreadable"))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > 4 * 1024 * 1024 {
            return Err(Message::new("notice-session-unreadable"));
        }
    }
    let src = String::from_utf8(buf).map_err(|_| Message::new("notice-session-unreadable"))?;
    let mut s = parse_session(&src)?;
    if s.tree.as_ref().is_some_and(|(r, _)| !is_dir(fs, r)) {
        s.tree = None;
    }
    let mut missing = 0;
    for p in &mut s.panes {
        let before = p.tabs.len();
        let active = p.tabs.get(p.active).map(|t| t.path.clone());
        p.tabs.retain(|t| is_file(fs, &t.path));
        missing += before - p.tabs.len();
        p.active = active
            .and_then(|a| p.tabs.iter().position(|t| t.path == a))
            .unwrap_or(0);
    }
    Ok(Some((s, missing)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Session {
        Session {
            tree: Some((PathBuf::from("C:\\work"), true)),
            layout: Some(SessionLayout::Split {
                dir: SplitDir::Horizontal,
                children: vec![SessionLayout::Pane(0), SessionLayout::Pane(1)],
                sizes: vec![300, 700],
            }),
            panes: vec![
                SessionPane {
                    tabs: vec![
                        SessionTab {
                            path: PathBuf::from("C:\\work\\a.txt"),
                            encoding: Some("shift_jis".into()),
                            line: 3,
                            column: 2,
                            top: 1,
                            wrap: true,
                            whitespace: false,
                        },
                        SessionTab {
                            path: PathBuf::from("C:\\work\\b.rs"),
                            ..SessionTab::default()
                        },
                    ],
                    active: 1,
                },
                SessionPane {
                    tabs: vec![SessionTab {
                        path: PathBuf::from("C:\\work\\b.rs"),
                        whitespace: true,
                        ..SessionTab::default()
                    }],
                    active: 0,
                },
            ],
            focus: 1,
            tree_width: Some(40),
            tree_sort: Some("size-desc".into()),
        }
    }

    #[test]
    fn round_trip() {
        let s = sample();
        assert_eq!(parse_session(&session_toml(&s)).unwrap(), s);
        let one = Session {
            panes: vec![SessionPane::default()],
            ..Session::default()
        };
        assert_eq!(parse_session(&session_toml(&one)).unwrap(), one);
    }

    #[test]
    fn rejects_bad_files() {
        assert!(parse_session("version = 2\npanes = []\n").is_err());
        assert!(parse_session("not toml [").is_err());
        assert!(parse_session("version = 1\n").is_err());
        assert!(
            parse_session(
                "version = 1\npanes = []\nlayout = { split = \"diagonal\", children = [] }\n"
            )
            .is_err()
        );
    }
}

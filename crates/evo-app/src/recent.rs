//! 最近のファイルの読み書き (04 §8.8、v0.6.9。ADR-0088)。PC ごとの場所の `recent-files.toml`。

use std::path::{Path, PathBuf};

use evo_core::paths::same;
use evo_platform::FileSystem;
use toml::{Table, Value as Toml};

use crate::config::read_text;
use crate::util::write_atomic;

/// ファイルの名前。
pub const RECENT_FILE: &str = "recent-files.toml";

/// 読む。なければ空。読めない中身は、なかったものとみなす (名前の控えなので、起動は止めない)。
pub fn read_recent(fs: &dyn FileSystem, local: &Path) -> Vec<PathBuf> {
    let Some(src) = read_text(fs, &local.join(RECENT_FILE)) else {
        return Vec::new();
    };
    let Ok(t) = src.parse::<Table>() else {
        log::warn!("{RECENT_FILE} を読めない");
        return Vec::new();
    };
    t.get("files")
        .and_then(Toml::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Toml::as_str)
                .map(|s| evo_core::paths::from_input(s, None))
                .filter(|p| p.is_absolute())
                .collect()
        })
        .unwrap_or_default()
}

/// 今の中身に、この起動の分を合わせて書く (原子的に、本人だけが読めるファイルで)。
pub fn update_recent(
    fs: &dyn FileSystem,
    local: &Path,
    opened: &[PathBuf],
    gone: &[PathBuf],
    limit: usize,
) -> Result<(), String> {
    let old = read_recent(fs, local);
    let mut files: Vec<PathBuf> = opened.to_vec();
    for p in &old {
        if !files.iter().chain(gone).any(|x| same(x, p)) {
            files.push(p.clone());
        }
    }
    files.truncate(limit);
    if files == old {
        return Ok(());
    }
    let mut t = Table::new();
    t.insert("version".into(), Toml::Integer(1));
    t.insert(
        "files".into(),
        Toml::Array(
            files
                .iter()
                .map(|p| Toml::String(p.to_string_lossy().into_owned()))
                .collect(),
        ),
    );
    let mut s = String::from(
        "# 最近のファイル (evoeditor が書く。04 §8.8)\n# Recent files (written by evoeditor)\n",
    );
    s.push_str(&toml::to_string(&t).unwrap_or_default());
    write_atomic(fs, &local.join(RECENT_FILE), s.as_bytes(), false, true).map_err(|e| e.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_with_the_file() {
        let fs = evo_testkit::FakeFs::new();
        let (dir, p): (&Path, fn(&str) -> PathBuf) = if cfg!(windows) {
            (Path::new("C:\\local"), |n| {
                PathBuf::from(format!("C:\\w\\{n}"))
            })
        } else {
            (Path::new("/local"), |n| PathBuf::from(format!("/w/{n}")))
        };
        fs.create_dir_all(dir, true).unwrap();
        assert!(read_recent(&fs, dir).is_empty());
        update_recent(&fs, dir, &[p("a"), p("b")], &[], 10).unwrap();
        // 別のプロセスが足した分を残し、なくなったものを外す
        update_recent(&fs, dir, &[p("c"), p("b")], &[p("a")], 10).unwrap();
        assert_eq!(read_recent(&fs, dir), [p("c"), p("b")]);
        update_recent(&fs, dir, &[p("d")], &[], 2).unwrap();
        assert_eq!(read_recent(&fs, dir), [p("d"), p("c")]);
        // 残さない設定なら、残っていた分も消す
        update_recent(&fs, dir, &[], &[], 0).unwrap();
        assert!(read_recent(&fs, dir).is_empty());
    }
}

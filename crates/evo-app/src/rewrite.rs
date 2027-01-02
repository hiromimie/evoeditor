//! `config.toml` の1項目だけを書き換える (06 §6.5.1、ADR-0118)。ほかの行、注釈、並び、改行は変えない。
//!
//! 値の場所は TOML の読み取りで求め、そこだけを文字列として置き換える。書き換えたものは読み直し、
//! 変わったのがその項目だけかを確かめる。確かめられなければ `Err` にして、書かない。

use std::ops::Range;

use toml::de::{DeTable, DeValue};
use toml::{Spanned, Table, Value as Toml};

const BOM: char = '\u{feff}';

fn parse(src: &str) -> Result<Table, String> {
    src.parse::<Table>().map_err(|e| e.to_string())
}

/// `key` (`editor.tab_width` など) を `value` にする。
pub(crate) fn put(src: &str, key: &str, value: &Toml) -> Result<String, String> {
    let (bom, src) = split_bom(src);
    let old = parse(src)?;
    let path: Vec<&str> = key.split('.').collect();
    if get(&old, &path) == Some(value) {
        return Ok(format!("{bom}{src}"));
    }
    let mut want = old;
    insert(&mut want, &path, value.clone());
    prune(&mut want);
    let good = |new: &String| parse(new).is_ok_and(|t| pruned(t) == want);
    let tried = if let Some((_, at)) = find(src, &path)? {
        vec![replaced(src, at, &value.to_string())]
    } else {
        // 節の見出しの下、同じ節のほかの項目の次、ファイルの最後の順に試す
        let text = value.to_string();
        [
            under_header(src, &path, &text),
            beside(src, &path, &text)?,
            Some(at_end(src, &path, &text)),
        ]
        .into_iter()
        .flatten()
        .collect()
    };
    let new = tried.into_iter().find(good).ok_or_else(|| key.to_owned())?;
    Ok(format!("{bom}{new}"))
}

/// `key` を消して、既定に戻す。同じ行に注釈があれば、行を消さずに注釈にする。
pub(crate) fn remove(src: &str, key: &str) -> Result<String, String> {
    let (bom, src) = split_bom(src);
    let mut want = parse(src)?;
    let path: Vec<&str> = key.split('.').collect();
    let Some((name, value)) = find(src, &path)? else {
        return Ok(format!("{bom}{src}"));
    };
    take(&mut want, &path);
    prune(&mut want);
    let lines = line_start(src, name.start)..line_end(src, value.end);
    let text = &src[lines.clone()];
    let noted = text.contains('#');
    let new = if noted {
        let lines: Vec<String> = text
            .split_inclusive('\n')
            .map(|l| format!("# {l}"))
            .collect();
        lines.concat()
    } else {
        String::new()
    };
    let new = replaced(src, lines, &new);
    if parse(&new).is_ok_and(|t| pruned(t) == want) {
        Ok(format!("{bom}{new}"))
    } else {
        Err(key.to_owned())
    }
}

fn split_bom(src: &str) -> (&str, &str) {
    let n = if src.starts_with(BOM) {
        BOM.len_utf8()
    } else {
        0
    };
    src.split_at(n)
}

fn replaced(src: &str, at: Range<usize>, text: &str) -> String {
    let mut out = src.to_owned();
    out.replace_range(at, text);
    out
}

fn line_start(src: &str, at: usize) -> usize {
    src[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// 次の行の頭。
fn line_end(src: &str, at: usize) -> usize {
    src[at..].find('\n').map_or(src.len(), |i| at + i + 1)
}

// ---- 読んだものの中の場所 ----

/// 項目の名前の場所と、値の場所。
type Spans = (Range<usize>, Range<usize>);

fn find(src: &str, path: &[&str]) -> Result<Option<Spans>, String> {
    let root = DeTable::parse(src).map_err(|e| e.to_string())?;
    let Some((last, front)) = path.split_last() else {
        return Ok(None);
    };
    Ok(descend(root.get_ref(), front).and_then(|t| {
        let (k, v) = entry(t, last)?;
        Some((k.span(), v.span()))
    }))
}

type Entry<'a, 'i> = (
    &'a Spanned<toml::de::DeString<'i>>,
    &'a Spanned<DeValue<'i>>,
);

fn entry<'a, 'i>(t: &'a DeTable<'i>, name: &str) -> Option<Entry<'a, 'i>> {
    t.iter().find(|(k, _)| k.get_ref() == name)
}

fn descend<'a, 'i>(mut t: &'a DeTable<'i>, path: &[&str]) -> Option<&'a DeTable<'i>> {
    for name in path {
        t = entry(t, name)?.1.get_ref().as_table()?;
    }
    Some(t)
}

/// 中にある値のうち、一番後ろの終わり。
fn last_value(t: &DeTable<'_>) -> Option<usize> {
    let end = |v: &Spanned<DeValue<'_>>| match v.get_ref().as_table() {
        Some(t) => last_value(t),
        None => Some(v.span().end),
    };
    t.iter().filter_map(|(_, v)| end(v)).max()
}

// ---- 足す場所 ----

fn eol(src: &str) -> &'static str {
    if src.contains("\r\n") { "\r\n" } else { "\n" }
}

/// `at` (行の頭) に1行足す。
fn with_line(src: &str, at: usize, line: &str) -> String {
    let eol = eol(src);
    // 最後の行に改行がなければ、先に足す
    let before = if at > 0 && !src[..at].ends_with('\n') {
        eol
    } else {
        ""
    };
    replaced(src, at..at, &format!("{before}{line}{eol}"))
}

/// 見出しの行なら、その名前。
fn header(line: &str) -> Option<Vec<String>> {
    let head = line.trim().split('#').next()?.trim();
    let name = head.strip_circumfix('[', ']')?;
    // `[[...]]` は配列なので、入れない
    (!name.starts_with('[')).then(|| {
        name.split('.')
            .map(|p| p.trim().trim_matches(['"', '\'']).to_owned())
            .collect()
    })
}

/// 節の見出しの下。注釈にした同じ項目の行があれば、そのすぐ後ろ。
fn under_header(src: &str, path: &[&str], text: &str) -> Option<String> {
    let (last, front) = path.split_last()?;
    let commented = |l: &str| {
        let rest = l.trim_start().strip_prefix('#');
        let rest = rest.and_then(|r| r.trim_start().strip_prefix(last));
        rest.is_some_and(|r| r.trim_start().starts_with('='))
    };
    let (mut at, mut inside, mut end) = (None, false, 0);
    for l in src.split_inclusive('\n') {
        end += l.len();
        if l.trim_start().starts_with('[') {
            inside = at.is_none() && header(l).is_some_and(|h| h == front);
            if inside {
                at = Some(end);
            }
        } else if inside && commented(l) {
            at = Some(end);
            break;
        }
    }
    Some(with_line(src, at?, &format!("{last} = {text}")))
}

/// 同じ節のほかの項目の次の行 (`editor.tab_width = 4` のように、見出しなしで書いてあるとき)。
fn beside(src: &str, path: &[&str], text: &str) -> Result<Option<String>, String> {
    let root = DeTable::parse(src).map_err(|e| e.to_string())?;
    let front = &path[..path.len() - 1];
    // 一番近い節から探す
    let near = (1..=front.len()).rev().find_map(|n| {
        let t = descend(root.get_ref(), &front[..n])?;
        last_value(t)
    });
    let Some(end) = near else { return Ok(None) };
    // その行がある見出しの分は、名前から省く
    let head = src[..end].lines().rev().find_map(header);
    let head = head.unwrap_or_default();
    let skip = if path.len() > head.len() && head.iter().zip(path).all(|(a, b)| a == b) {
        head.len()
    } else {
        return Ok(None);
    };
    let line = format!("{} = {text}", path[skip..].join("."));
    Ok(Some(with_line(src, line_end(src, end), &line)))
}

/// ファイルの最後に、節ごと足す。
fn at_end(src: &str, path: &[&str], text: &str) -> String {
    let (last, front) = path.split_last().unwrap_or((&"", &[]));
    let eol = eol(src);
    let head = format!("{eol}[{}]{eol}{last} = {text}", front.join("."));
    with_line(src, src.len(), &head)
}

// ---- 読み直して比べるためのもの ----

pub(crate) fn get<'a>(t: &'a Table, path: &[&str]) -> Option<&'a Toml> {
    let (last, front) = path.split_last()?;
    let t = front
        .iter()
        .try_fold(t, |t, name| t.get(*name)?.as_table())?;
    t.get(*last)
}

fn insert(t: &mut Table, path: &[&str], value: Toml) {
    match path {
        [] => {}
        [last] => {
            t.insert((*last).to_owned(), value);
        }
        [first, rest @ ..] => {
            let inner = t
                .entry((*first).to_owned())
                .or_insert_with(|| Toml::Table(Table::new()));
            if let Some(t) = inner.as_table_mut() {
                insert(t, rest, value);
            }
        }
    }
}

fn take(t: &mut Table, path: &[&str]) {
    match path {
        [] => {}
        [last] => {
            t.remove(*last);
        }
        [first, rest @ ..] => {
            if let Some(t) = t.get_mut(*first).and_then(Toml::as_table_mut) {
                take(t, rest);
            }
        }
    }
}

/// 空の節を外す (見出しだけが残っても、意味は同じ)。
fn prune(t: &mut Table) {
    for (_, v) in t.iter_mut() {
        if let Some(t) = v.as_table_mut() {
            prune(t);
        }
    }
    t.retain(|_, v| v.as_table().is_none_or(|t| !t.is_empty()));
}

fn pruned(mut t: Table) -> Table {
    prune(&mut t);
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(n: i64) -> Toml {
        Toml::Integer(n)
    }

    #[test]
    fn a_written_value_is_replaced_alone() {
        for (src, want) in [
            // 後ろの注釈、字下げ、改行の種類は残す
            (
                "[editor]\r\n  tab_width = 2 # 短く\r\nauto_close = false\r\n",
                "[editor]\r\n  tab_width = 8 # 短く\r\nauto_close = false\r\n",
            ),
            ("editor.tab_width = 2\n", "editor.tab_width = 8\n"),
            (
                "editor = { tab_width = 2, auto_close = false }",
                "editor = { tab_width = 8, auto_close = false }",
            ),
            (
                "\u{feff}[editor]\ntab_width=2",
                "\u{feff}[editor]\ntab_width=8",
            ),
            (
                "[editor]\n\"tab_width\" = 2\n",
                "[editor]\n\"tab_width\" = 8\n",
            ),
            // 形の違う値も、値の所だけを替える
            (
                "[editor]\ntab_width = [\n  1, # 一\n]\nx = 1\n",
                "[editor]\ntab_width = 8\nx = 1\n",
            ),
            // もう同じなら変えない
            ("[editor]\ntab_width = 0x8\n", "[editor]\ntab_width = 0x8\n"),
        ] {
            let got = put(src, "editor.tab_width", &int(8));
            assert_eq!(got.as_deref(), Ok(want), "{src:?}");
        }
    }

    #[test]
    fn a_new_value_goes_to_its_section() {
        for (src, want) in [
            (
                "[editor]\n# tab_width = 4  # 幅\n# x = 1\n[git]\n",
                "[editor]\n# tab_width = 4  # 幅\ntab_width = 8\n# x = 1\n[git]\n",
            ),
            ("[ editor ] # 編集", "[ editor ] # 編集\ntab_width = 8\n"),
            ("", "\n[editor]\ntab_width = 8\n"),
            // 別の節の注釈には足さない
            (
                "[git]\r\n# tab_width = 4\r\n",
                "[git]\r\n# tab_width = 4\r\n\r\n[editor]\r\ntab_width = 8\r\n",
            ),
            // 見出しなしで書いてあれば、同じ形で足す
            (
                "version = 1\neditor.auto_close = false # 切\n[git]\n",
                "version = 1\neditor.auto_close = false # 切\neditor.tab_width = 8\n[git]\n",
            ),
            // 長い文字列の中の、見出しに見える行
            (
                "a = \"\"\"\n[editor]\n\"\"\"\n[editor]\nx = 1\n",
                "a = \"\"\"\n[editor]\n\"\"\"\n[editor]\nx = 1\ntab_width = 8\n",
            ),
        ] {
            let got = put(src, "editor.tab_width", &int(8));
            assert_eq!(got.as_deref(), Ok(want), "{src:?}");
        }
        // 深い節
        let font = Toml::String("BIZ \"UD\"".into());
        for (src, want) in [
            ("[pro.gui]\n", "[pro.gui]\nfont = 'BIZ \"UD\"'\n"),
            (
                "[pro]\ngui.font_size = 12\n",
                "[pro]\ngui.font_size = 12\ngui.font = 'BIZ \"UD\"'\n",
            ),
            ("[pro]\nx = 1\n", "[pro]\nx = 1\ngui.font = 'BIZ \"UD\"'\n"),
        ] {
            assert_eq!(put(src, "pro.gui.font", &font).as_deref(), Ok(want));
        }
        // 1行の表の中には足せない
        for src in [
            "editor = { auto_close = false }\n",
            "editor = 1\n",
            "[editor\n",
        ] {
            assert!(put(src, "editor.tab_width", &int(8)).is_err(), "{src:?}");
        }
    }

    #[test]
    fn removing_keeps_notes() {
        for (src, want) in [
            ("[editor]\ntab_width = 2\nx = 1\n", "[editor]\nx = 1\n"),
            ("[editor]\ntab_width = 2", "[editor]\n"),
            ("editor.tab_width = 2\n", ""),
            // 利用者の注釈は消さない
            (
                "[editor]\ntab_width = 2 # 短く\n",
                "[editor]\n# tab_width = 2 # 短く\n",
            ),
            (
                "[editor]\ntab_width = [\n  1, # 一\n]\n",
                "[editor]\n# tab_width = [\n#   1, # 一\n# ]\n",
            ),
            ("[editor]\nx = 1\n", "[editor]\nx = 1\n"),
        ] {
            assert_eq!(remove(src, "editor.tab_width").as_deref(), Ok(want));
        }
        let one = remove("editor = { tab_width = 2 }\n", "editor.tab_width");
        assert_eq!(one.as_deref(), Ok(""));
        // 1行の表の中の1つだけは消せない
        let two = "editor = { tab_width = 2, x = 1 }\n";
        assert!(remove(two, "editor.tab_width").is_err());
    }
}

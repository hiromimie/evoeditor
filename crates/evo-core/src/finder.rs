//! ファイル名で開く (05 §3.2.3。ADR-0061)。
//!
//! コマンドパレットと同じ枠を使う。開いたときに、根の下のファイルの一覧を裏のジョブで集め、
//! 打った文字であいまいに絞り込む。閉じたら一覧を捨てる (ADR-0039)。

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::Arc;

use evo_ui::{Message, PaletteItem};

use crate::core::{Core, Env, JobPurpose};
use crate::fold::{fold, fold_with_map};
use crate::jobs::{DocId, JobId, JobKind, JobOutcome, ListFiles};
use crate::palette::PaletteState;
use crate::paths::{self, relative, same};
use crate::sanitize::sanitize;

/// 集めるファイルの数の上限。
pub const FINDER_CAP: usize = 100_000;
/// 候補として渡す数の上限 (画面に出るのは一部だけ)。
const SHOWN: usize = 200;
/// ファイル名の部分で一致しなかったときに足す点 (小さいほどよい)。
const NOT_IN_NAME: u32 = 100;

/// 一覧の1件。
#[derive(Debug, Clone)]
struct FileEntry {
    /// 根からの相対のパス (表示用。OS の区切り)
    rel: Box<str>,
    /// 絞り込み用 (正規化して、区切りを `/` にしたもの)
    key: Box<str>,
    /// `key` の中でファイル名が始まる位置 (文字の数)
    name_at: usize,
}

/// ファイル名で開くの状態 (パレットが持つ)。
#[derive(Debug, Clone)]
pub(crate) struct FinderState {
    /// 集めるフォルダ
    root: PathBuf,
    /// 集めたファイル
    files: Vec<FileEntry>,
    /// 集めているジョブ
    job: Option<JobId>,
    /// 上限で打ち切った
    capped: bool,
    /// 前に並べた結果。同じ条件なら使い回す
    ranked: RefCell<Option<(RankKey, Arc<Ranked>)>>,
}

/// よい順の候補 (`files` の番号と、ファイル名の中で一致した位置)。
type Ranked = Vec<(usize, Vec<usize>)>;

/// 並べ方を決めるもの (05 §3.2.3)。
#[derive(Debug, Clone, PartialEq, Eq)]
struct RankKey {
    query: String,
    files: usize,
    /// 先に出すファイル (開いた新しい順、続けて開いているもの)
    recent: Vec<PathBuf>,
    /// `recent` のうち、開いた順のあるものの数
    ordered: usize,
}

impl FileEntry {
    fn new(rel: &Path) -> Self {
        let rel: Box<str> = rel.to_string_lossy().into();
        let key = fold(&rel).replace('\\', "/");
        let name_at = key.rfind('/').map_or(0, |i| key[..i].chars().count() + 1);
        Self {
            rel,
            key: key.into(),
            name_at,
        }
    }

    /// ファイル名とフォルダ (表示用)。
    fn split(&self) -> (&str, &str) {
        match self.rel.rfind(['/', '\\']) {
            Some(i) => (&self.rel[i + 1..], &self.rel[..i]),
            None => (&self.rel, ""),
        }
    }
}

/// 1つの語を `hay[from..]` にあいまいに合わせる。点 (小さいほどよい) と一致した位置。
/// `hay` は文字の並び。ASCII だけのパスはバイトのまま渡し、文字に直さない。
fn match_token<T: Copy + Into<u32>>(
    tok: &[char],
    hay: &[T],
    from: usize,
) -> Option<(u32, Vec<usize>)> {
    let at_is = |i: usize, c: char| -> bool { hay[i].into() == u32::from(c) };
    let first = *tok.first()?;
    let mut best: Option<(u32, Vec<usize>)> = None;
    let mut tried = 0;
    for s in from..hay.len() {
        if !at_is(s, first) {
            continue;
        }
        tried += 1;
        if tried > 16 {
            break;
        }
        let mut pos = Vec::with_capacity(tok.len());
        pos.push(s);
        let mut at = s + 1;
        let mut ok = true;
        for &q in &tok[1..] {
            match (at..hay.len()).find(|&i| at_is(i, q)) {
                Some(i) => {
                    pos.push(i);
                    at = i + 1;
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            break; // これより後ろから始めても合わない
        }
        let gaps: u32 = pos.windows(2).map(|w| (w[1] - w[0] - 1) as u32).sum();
        let word_start = s == from || ['/', ' ', '.', '_', '-'].iter().any(|c| at_is(s - 1, *c));
        let score = gaps * 4 + if word_start { 0 } else { 8 };
        if best.as_ref().is_none_or(|(b, _)| score < *b) {
            best = Some((score, pos));
        }
    }
    best
}

/// 語の並びを1件に合わせる。点と、ファイル名の中で一致した位置 (`key` の位置)。
fn match_entry(tokens: &[Vec<char>], e: &FileEntry) -> Option<(u32, Vec<usize>)> {
    if e.key.is_ascii() {
        match_tokens(tokens, e.key.as_bytes(), e.name_at)
    } else {
        let hay: Vec<char> = e.key.chars().collect();
        match_tokens(tokens, &hay, e.name_at)
    }
}

fn match_tokens<T: Copy + Into<u32>>(
    tokens: &[Vec<char>],
    hay: &[T],
    name_at: usize,
) -> Option<(u32, Vec<usize>)> {
    let mut total = 0;
    let mut in_name = Vec::new();
    for t in tokens {
        if let Some((s, pos)) = match_token(t, hay, name_at) {
            total += s;
            in_name.extend(pos);
        } else {
            let (s, _) = match_token(t, hay, 0)?;
            total += s + NOT_IN_NAME;
        }
    }
    Some((total, in_name))
}

/// 入力を語に分ける (正規化し、区切りを `/` にする)。
/// 入力の後ろの `:行` か `:行:桁` を分ける (ADR-0062)。行と桁は1から。
pub fn split_goto(query: &str) -> (&str, Option<(usize, Option<usize>)>) {
    fn number(s: &str) -> Option<usize> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok().filter(|n| *n > 0)
    }
    let q = query.trim_end();
    let Some(i) = q.rfind(':') else {
        return (query, None);
    };
    let Some(last) = number(&q[i + 1..]) else {
        return (query, None);
    };
    let head = &q[..i];
    if let Some(j) = head.rfind(':')
        && let Some(line) = number(&head[j + 1..])
    {
        return (&head[..j], Some((line, Some(last))));
    }
    (head, Some((last, None)))
}

fn tokens(query: &str) -> Vec<Vec<char>> {
    fold(query)
        .split_whitespace()
        .map(|w| w.chars().map(|c| if c == '\\' { '/' } else { c }).collect())
        .collect()
}

impl FinderState {
    /// 絞り込んで、よい順に並べる。
    fn rank(&self, key: &RankKey) -> Ranked {
        let toks = tokens(&key.query);
        // 根の下の、先に出すファイル (相対のパスと順番)
        let mut order: HashMap<PathBuf, usize> = HashMap::new();
        for (i, p) in key.recent.iter().enumerate() {
            if let Some(rel) = relative(p, &self.root) {
                order.entry(paths::key(&rel)).or_insert(i.min(key.ordered));
            }
        }
        let recent = |e: &FileEntry| -> usize {
            if order.is_empty() {
                return usize::MAX;
            }
            let found = order.get(&paths::key(Path::new(&*e.rel)));
            found.copied().unwrap_or(usize::MAX)
        };
        let mut found: Vec<(u32, usize, usize, Vec<usize>)> = Vec::new();
        for (i, e) in self.files.iter().enumerate() {
            let Some((score, pos)) = match_entry(&toks, e) else {
                continue;
            };
            found.push((score, 0, i, pos));
        }
        // 点が同じものの中で、開いたもの、短いもの、名前の順
        if toks.is_empty() {
            for x in &mut found {
                x.1 = recent(&self.files[x.2]);
            }
            found.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
        } else {
            found.sort_by(|a, b| {
                a.0.cmp(&b.0).then_with(|| {
                    let (x, y) = (&self.files[a.2], &self.files[b.2]);
                    x.rel
                        .len()
                        .cmp(&y.rel.len())
                        .then_with(|| x.rel.cmp(&y.rel))
                })
            });
            // 上位だけ、開いた新しさを優先する
            let top = found.len().min(SHOWN);
            for x in &mut found[..top] {
                x.1 = recent(&self.files[x.2]);
            }
            found[..top].sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        }
        found.truncate(SHOWN);
        found.into_iter().map(|(_, _, i, pos)| (i, pos)).collect()
    }
}

impl Core {
    /// `file.find`。開いていれば閉じる。
    pub(crate) fn cmd_file_find(&mut self) {
        if self.palette.as_ref().is_some_and(|p| p.finder.is_some()) {
            self.close_palette();
            return;
        }
        let root = self.tree_root().map(Path::to_path_buf).or_else(|| {
            let d = self.main();
            d.is_normal()
                .then(|| d.path.as_ref()?.parent().map(Path::to_path_buf))
                .flatten()
        });
        let Some(root) = root else {
            self.info("notice-finder-no-folder");
            return;
        };
        self.close_palette();
        self.menu = None;
        self.help = None;
        let job = self.start_job(
            DocId(0),
            JobKind::ListFiles(Box::new(ListFiles {
                root: root.clone(),
                exclude: self.settings.tree_exclude.clone(),
                cap: FINDER_CAP,
            })),
            JobPurpose::Finder,
        );
        self.palette = Some(PaletteState {
            finder: Some(Box::new(FinderState {
                root,
                files: Vec::new(),
                job: Some(job),
                capped: false,
                ranked: RefCell::default(),
            })),
            ..PaletteState::default()
        });
        self.redraw = true;
    }

    /// パレットを閉じる (ファイルの一覧を集めていれば止める)。
    pub(crate) fn close_palette(&mut self) {
        if let Some(p) = self.palette.take()
            && let Some(f) = p.finder
            && let Some(j) = f.job
        {
            self.cancel_job(j);
        }
        self.redraw = true;
    }

    /// ファイルの一覧のジョブの途中の結果と終わり。
    pub(crate) fn finder_outcome(&mut self, id: JobId, outcome: JobOutcome) {
        let Some(f) = self
            .palette
            .as_mut()
            .and_then(|p| p.finder.as_mut())
            .filter(|f| f.job == Some(id))
        else {
            self.cancel_job(id);
            return;
        };
        match outcome {
            JobOutcome::FileList(batch) => {
                f.files.extend(batch.iter().map(|p| FileEntry::new(p)));
            }
            JobOutcome::FileListDone(capped) => {
                f.job = None;
                f.capped = capped;
                if capped {
                    self.notify(evo_ui::Notice::info(
                        Message::new("notice-finder-truncated").arg("count", FINDER_CAP as u64),
                    ));
                }
            }
            _ => {}
        }
        self.redraw = true;
    }

    /// 絞り込んだ候補。条件が前と同じなら、並べ直さない。
    fn finder_ranked(&self, p: &PaletteState) -> Arc<Ranked> {
        let Some(f) = &p.finder else {
            return Arc::default();
        };
        // この起動の間にここから開いたもの、最近のファイル (前の起動の分を含む)、開いている文書
        let mut recent = self.finder_recent.clone();
        recent.extend_from_slice(self.recent_files());
        let ordered = recent.len();
        let open = self.docs.values().filter(|d| d.is_normal());
        recent.extend(open.filter_map(|d| d.path.clone()));
        let key = RankKey {
            query: split_goto(&p.query.text).0.to_owned(),
            files: f.files.len(),
            recent,
            ordered,
        };
        let mut cache = f.ranked.borrow_mut();
        if let Some((k, r)) = cache.as_ref()
            && *k == key
        {
            return r.clone();
        }
        let r = Arc::new(f.rank(&key));
        *cache = Some((key, r.clone()));
        r
    }

    /// パレットの枠に渡す候補。
    pub(crate) fn finder_items(&self, p: &PaletteState) -> Vec<PaletteItem> {
        let Some(f) = &p.finder else {
            return Vec::new();
        };
        self.finder_ranked(p)
            .iter()
            .map(|(i, pos)| {
                let e = &f.files[*i];
                let (name, folder) = e.split();
                // ファイル名の中の位置を、元の文字の番号に直す
                let (_, map) = fold_with_map(name);
                let matched = pos
                    .iter()
                    .filter_map(|k| k.checked_sub(e.name_at))
                    .filter_map(|k| map.get(k).copied())
                    .collect();
                let folder = if folder.is_empty() {
                    String::new()
                } else {
                    format!("{folder}{MAIN_SEPARATOR}")
                };
                PaletteItem {
                    command: "file.open".into(),
                    label: Message::new("finder-item").arg("name", sanitize(name)),
                    category: Message::new("finder-folder").arg("folder", sanitize(&folder)),
                    key: None,
                    matched,
                    enabled: true,
                    ..Default::default()
                }
            })
            .collect()
    }

    /// 選んでいる候補を開く。
    pub(crate) fn finder_accept(&mut self, p: PaletteState, env: &Env<'_>) {
        let ranked = self.finder_ranked(&p);
        let Some(f) = p.finder else {
            return;
        };
        if let Some(j) = f.job {
            self.cancel_job(j);
        }
        let Some((i, _)) = ranked.get(p.selected.min(ranked.len().saturating_sub(1))) else {
            return;
        };
        let path = f.root.join(&*f.files[*i].rel);
        self.finder_recent.retain(|r| !same(r, &path));
        self.finder_recent.insert(0, path.clone());
        self.finder_recent.truncate(50);
        // ツリーにフォーカスがあっても、開いた文書へ移す
        self.tree_unfocus();
        self.nav_push();
        self.request_open(path, None, false, env);
        if let Some((line, col)) = split_goto(&p.query.text).1 {
            let at = (line - 1, col.map(|c| c - 1));
            if self.main().is_loading() {
                self.main_mut().pending_goto_char = Some(at);
            } else {
                self.goto_line_char(at.0, at.1, env);
            }
        }
        self.redraw = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(s: &str) -> FileEntry {
        FileEntry::new(Path::new(s))
    }

    #[test]
    fn name_matches_come_first() {
        let t = tokens("main");
        let a = match_entry(&t, &entry("src/main.rs")).unwrap();
        let b = match_entry(&t, &entry("main/lib.rs")).unwrap();
        assert!(a.0 < b.0);
        assert_eq!(a.1, vec![4, 5, 6, 7]);
    }

    #[test]
    fn line_suffix_is_split() {
        assert_eq!(split_goto("main.rs:12"), ("main.rs", Some((12, None))));
        assert_eq!(split_goto("main:12:5 "), ("main", Some((12, Some(5)))));
        assert_eq!(split_goto("main.rs"), ("main.rs", None));
        assert_eq!(split_goto("main:"), ("main:", None));
        assert_eq!(split_goto("main:0"), ("main:0", None));
        assert_eq!(split_goto("a:b:3"), ("a:b", Some((3, None))));
    }

    #[test]
    fn tokens_and_separators() {
        let t = tokens("src\\ma  rs");
        assert_eq!(t.len(), 2);
        assert!(match_entry(&t, &entry("src/main.rs")).is_some());
        assert!(match_entry(&t, &entry("lib/main.rs")).is_none());
    }

    #[test]
    fn width_and_kana_are_folded() {
        let t = tokens("ﾒﾓ");
        assert!(match_entry(&t, &entry("docs/めも.md")).is_some());
        let t = tokens("ＲＥＡＤ");
        assert!(match_entry(&t, &entry("README.md")).is_some());
    }

    #[test]
    fn contiguous_is_better() {
        let t = tokens("abc");
        let a = match_entry(&t, &entry("abc.txt")).unwrap();
        let b = match_entry(&t, &entry("a_b_c.txt")).unwrap();
        assert!(a.0 < b.0);
    }
}

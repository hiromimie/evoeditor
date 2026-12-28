//! 競合の塊 (v0.6.0。04 §10.7.3、ADR-0076)。
//!
//! git が書く競合の印 (`<<<<<<<`、`|||||||`、`=======`、`>>>>>>>`) の組を塊として見つけ、
//! 片側か両方を選ぶ。3方向マージの画面 (FR-504) は有償版で、ここは印の行だけを扱う。

use evo_text::Text;

/// 印の文字の数の既定 (`merge.conflictMarkerSize`)。
pub const MARKER_SIZE: usize = 7;

/// 1つの競合の塊 (行の番号。0 から)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    /// `<<<<<<<` の行
    pub start: usize,
    /// `|||||||` の行 (diff3 の形のときだけ)
    pub base: Option<usize>,
    /// `=======` の行
    pub sep: usize,
    /// `>>>>>>>` の行
    pub end: usize,
}

/// 塊の中の行の役目 (色を付けるため)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// 印の行
    Marker,
    /// 今の側
    Ours,
    /// 元 (diff3)
    Base,
    /// 取り込む側
    Theirs,
}

impl Role {
    /// スタイルの名前 (05 §2.8.1)。
    pub fn style(self) -> &'static str {
        match self {
            Role::Marker => "conflict.marker",
            Role::Ours => "conflict.ours",
            Role::Base => "conflict.base",
            Role::Theirs => "conflict.theirs",
        }
    }
}

/// 選ぶ側。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// 今の側
    Ours,
    /// 取り込む側
    Theirs,
    /// 両方 (今の側、取り込む側の順)
    Both,
    /// 元 (diff3 のときだけ)
    Base,
}

/// 行の頭の印の文字 (印の文字が `size` 個並び、その後は空白か行の終わり)。印の行でなければ `None`。
/// バイトのまま見るので、文字の途中で切ることも、長い行を写すこともない (ADR-0106)。
fn marker(text: &Text, line: usize, size: usize) -> Option<u8> {
    let (start, end) = (text.line_start(line), text.line_end(line));
    let ch = text.byte(start);
    let after = start + size;
    (matches!(ch, b'<' | b'|' | b'=' | b'>')
        && after <= end
        && (start..after).all(|i| text.byte(i) == ch)
        && (after == end || matches!(text.byte(after), b' ' | b'\t' | b'\r' | b'\n')))
    .then_some(ch)
}

/// 本文から塊を探す (前から順)。組がそろわないものは塊にしない。
pub fn find(text: &Text, size: usize) -> Vec<Block> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut base: Option<usize> = None;
    let mut sep: Option<usize> = None;
    for i in 0..text.len_lines() {
        let Some(ch) = marker(text, i, size) else {
            continue;
        };
        if ch == b'<' {
            start = Some(i);
            base = None;
            sep = None;
        } else if start.is_some() && sep.is_none() && base.is_none() && ch == b'|' {
            base = Some(i);
        } else if start.is_some() && sep.is_none() && ch == b'=' {
            sep = Some(i);
        } else if let (Some(s), Some(m)) = (start, sep)
            && ch == b'>'
        {
            out.push(Block {
                start: s,
                base,
                sep: m,
                end: i,
            });
            start = None;
            base = None;
            sep = None;
        }
    }
    out
}

/// その行の役目。塊の外なら `None`。`blocks` は前から順。
pub fn role_at(blocks: &[Block], line: usize) -> Option<Role> {
    let i = blocks.partition_point(|b| b.end < line);
    let b = blocks.get(i)?;
    if line < b.start {
        return None;
    }
    if line == b.start || line == b.sep || line == b.end || Some(line) == b.base {
        return Some(Role::Marker);
    }
    let ours_end = b.base.unwrap_or(b.sep);
    Some(if line < ours_end {
        Role::Ours
    } else if line < b.sep {
        Role::Base
    } else {
        Role::Theirs
    })
}

/// カーソルの行を含む塊の番号。
pub fn block_at(blocks: &[Block], line: usize) -> Option<usize> {
    blocks.iter().position(|b| b.start <= line && line <= b.end)
}

/// 塊を選んだ側で置き換える編集 (本文のバイトの範囲と、入れる文字列)。
/// `Base` を選んだのに diff3 でなければ `None`。
pub fn resolve(text: &Text, b: &Block, take: Take) -> Option<(std::ops::Range<usize>, String)> {
    let lines = |from: usize, to: usize| -> String {
        if from >= to {
            return String::new();
        }
        text.slice_to_string(text.line_start(from)..text.line_start(to))
    };
    let ours_end = b.base.unwrap_or(b.sep);
    let ours = lines(b.start + 1, ours_end);
    let theirs = lines(b.sep + 1, b.end);
    let new = match take {
        Take::Ours => ours,
        Take::Theirs => theirs,
        Take::Both => {
            let mut s = ours;
            s.push_str(&theirs);
            s
        }
        Take::Base => lines(b.base? + 1, b.sep),
    };
    let start = text.line_start(b.start);
    // 最後の印の行の改行まで含める (ファイルの最後の行なら行の終わりまで)
    let end = if b.end + 1 < text.len_lines() {
        text.line_start(b.end + 1)
    } else {
        text.len_bytes()
    };
    Some((start..end, new))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn t(s: &str) -> Text {
        Text::from_str(s)
    }

    const TWO: &str = "a\n<<<<<<< HEAD\nmine\n=======\ntheirs\n>>>>>>> topic\nz\n";
    const DIFF3: &str = "<<<<<<< ours\nm\n||||||| base\nb\n=======\nt\n>>>>>>> theirs\n";

    #[test]
    fn finds_blocks_and_roles() {
        let text = t(TWO);
        let bs = find(&text, MARKER_SIZE);
        assert_eq!(
            bs,
            vec![Block {
                start: 1,
                base: None,
                sep: 3,
                end: 5
            }]
        );
        let roles: Vec<Option<Role>> = (0..7).map(|i| role_at(&bs, i)).collect();
        assert_eq!(
            roles,
            vec![
                None,
                Some(Role::Marker),
                Some(Role::Ours),
                Some(Role::Marker),
                Some(Role::Theirs),
                Some(Role::Marker),
                None
            ]
        );
        let d = t(DIFF3);
        let bs = find(&d, MARKER_SIZE);
        assert_eq!(bs[0].base, Some(2));
        assert_eq!(role_at(&bs, 3), Some(Role::Base));
        // 印の数が違うもの、組がそろわないものは塊にしない
        assert!(find(&t("<<<<<<<< x\n=======\n>>>>>>> y\n"), MARKER_SIZE).is_empty());
        assert!(find(&t("<<<<<<< x\nfoo\n"), MARKER_SIZE).is_empty());
        assert_eq!(find(&t("<<<<< a\n=====\n>>>>> b\n"), 5).len(), 1);
    }

    /// 行の頭の8バイト目が文字の途中になる行があっても、塊を見つける (v0.6.24、ADR-0106)。
    #[test]
    fn finds_blocks_among_multibyte_lines() {
        // 1行の頭に置く、2〜4バイトの文字。1〜3文字の半角の後ろにも置いて、境目をずらす
        for wide in ["é", "あ", "漢字かな", "😀", "か\u{3099}"] {
            for pad in 0..=MARKER_SIZE {
                let line = format!("{}{}", "x".repeat(pad), wide.repeat(8));
                let s = format!(
                    "{line}\n<<<<<<< HEAD\n{line}\n=======\n{line}\n>>>>>>> {line}\n{line}"
                );
                let text = t(&s);
                let bs = find(&text, MARKER_SIZE);
                assert_eq!(bs.len(), 1, "{line}");
                assert_eq!((bs[0].start, bs[0].sep, bs[0].end), (1, 3, 5), "{line}");
                let (_, ours) = resolve(&text, &bs[0], Take::Ours).unwrap();
                assert_eq!(ours, format!("{line}\n"));
            }
        }
        // 印のすぐ後ろに空白でない文字が続く行は、印ではない
        assert!(find(&t("<<<<<<<あ\n=======\n>>>>>>> b\n"), MARKER_SIZE).is_empty());
    }

    #[test]
    fn resolves_each_side() {
        let text = t(TWO);
        let b = find(&text, MARKER_SIZE)[0];
        let apply = |take| {
            let (r, s) = resolve(&text, &b, take).unwrap();
            let mut x = text.clone();
            x.remove(r.clone());
            x.insert(r.start, &s);
            x.to_string_lossless()
        };
        assert_eq!(apply(Take::Ours), "a\nmine\nz\n");
        assert_eq!(apply(Take::Theirs), "a\ntheirs\nz\n");
        assert_eq!(apply(Take::Both), "a\nmine\ntheirs\nz\n");
        assert!(resolve(&text, &b, Take::Base).is_none());
        let d = t(DIFF3);
        let b = find(&d, MARKER_SIZE)[0];
        let (r, s) = resolve(&d, &b, Take::Base).unwrap();
        assert_eq!((r, s.as_str()), (0..d.len_bytes(), "b\n"));
    }

    proptest! {
        /// 塊は前から並び、重ならず、どれを解いても印が1組ずつ減る。
        #[test]
        fn blocks_are_ordered_and_resolve_removes_one(
            parts in proptest::collection::vec(0u8..8, 0..30),
        ) {
            // 塊の中身には印を入れない (中身に印があると、解いた後に新しい組ができうる)
            let words = [
                "x\n",
                "<<<<<<< a\nm\n=======\nt\n>>>>>>> b\n",
                "<<<<<<< a\nm\n||||||| c\nb\n=======\nt\n>>>>>>> b\n",
                "=======\n",
                ">>>>>>> b\n",
                "||||||| c\n",
                "日本語の行\n",
                "<<<<<<< 枝\n今の側の行\n=======\n取り込む側の行\n>>>>>>> 枝\n",
            ];
            let s: String = parts.iter().map(|i| words[*i as usize]).collect();
            let text = t(&s);
            let bs = find(&text, MARKER_SIZE);
            for w in bs.windows(2) {
                prop_assert!(w[0].end < w[1].start);
            }
            for b in &bs {
                prop_assert!(b.start < b.sep && b.sep < b.end);
                let (r, new) = resolve(&text, b, Take::Both).unwrap();
                let mut x = text.clone();
                x.remove(r.clone());
                x.insert(r.start, &new);
                prop_assert_eq!(find(&x, MARKER_SIZE).len(), bs.len() - 1);
            }
        }
    }
}

//! 組み込みのテーマの色 (05 §5.4、ADR-0089)。
//!
//! テーマごとに決めるのは、役目を持つ30色あまりだけ。スタイルの名前への割り当て ([`Palette::styles`])
//! はどのテーマでも同じにして、部品の見え方をそろえる。色の対比などの決まりは `theme.rs` の試験で確かめる。

use super::{BOLD, ITALIC, UNDERLINE};

/// 1つのテーマの色 (`0xrrggbb`)。
#[derive(Debug, Clone, Copy)]
pub(super) struct Palette {
    // 地。面積の大きい順に、彩度を低く保つ
    /// 本文の地 (フォーカスのあるツリーと編集の区画)
    pub ground: u32,
    /// 奥まった面 (フォーカスのないツリーと編集の区画)
    pub panel: u32,
    /// 手前の面 (タブの帯、メニュー、パレット、入力欄の区画)
    pub bar: u32,
    /// さらに手前の面 (状態表示、欄、フォーカスのない選択)
    pub raised: u32,
    /// カーソルのある行
    pub line: u32,
    /// 選んだ文字
    pub select: u32,
    /// カーソルのある名前と同じ名前。青緑は、選択、検索、差分のどの地とも重ならない
    pub word: u32,
    // 文字
    /// 本文
    pub text: u32,
    /// 補助の文 (案内、開いていないタブ)
    pub dim: u32,
    /// 行番号など
    pub faint: u32,
    /// 記号と仕切り (目立たせない)
    pub ghost: u32,
    // アクセント。塗り (`focus`) は、いまキーが届く所だけに使う
    /// 見出しとキーの文字
    pub accent: u32,
    /// フォーカスの塗り
    pub focus: u32,
    /// フォーカスの塗りの上の文字
    pub on_focus: u32,
    // 構文
    /// キーワード
    pub keyword: u32,
    /// 関数
    pub function: u32,
    /// 文字列
    pub string: u32,
    /// 数と定数
    pub number: u32,
    /// 型と属性
    pub kind: u32,
    /// コメント
    pub comment: u32,
    // 意味のある色
    /// 誤り、削除
    pub red: u32,
    /// 追加
    pub green: u32,
    /// 警告、変更
    pub yellow: u32,
    /// 削除の淡い地
    pub red_tint: u32,
    /// 追加の淡い地
    pub green_tint: u32,
    /// 変更の淡い地
    pub yellow_tint: u32,
    /// 競合の取り込む側、置換の範囲の淡い地
    pub blue_tint: u32,
    /// 検索の一致
    pub found: u32,
    /// 今の一致
    pub hit: u32,
    /// 今の一致の上の文字
    pub on_hit: u32,
    /// スクロールバーのつまみ
    pub thumb: u32,
}

/// (名前, 前景, 背景, 書体)
pub(super) type Row = (&'static str, Option<u32>, Option<u32>, u8);

impl Palette {
    /// 紫みのある暗い配色 (`default`)。
    pub const DEFAULT: Self = Self {
        ground: 0x231f2c,
        panel: 0x130f1a,
        bar: 0x2c2735,
        raised: 0x363141,
        line: 0x292532,
        select: 0x423855,
        word: 0x154b5a,
        text: 0xd5d2dc,
        dim: 0xa39fad,
        faint: 0x7d7987,
        ghost: 0x494553,
        accent: 0xc1a9ed,
        focus: 0x8064af,
        on_focus: 0xfdfdfe,
        keyword: 0xc9abec,
        function: 0x99bbf8,
        string: 0x94cb95,
        number: 0xe5ae78,
        kind: 0x68cecd,
        comment: 0x948f9e,
        red: 0xe88384,
        green: 0x8bd0a3,
        yellow: 0xe9ca80,
        red_tint: 0x53282a,
        green_tint: 0x24463b,
        yellow_tint: 0x443922,
        blue_tint: 0x263a4e,
        found: 0x5d4a29,
        hit: 0xedbb64,
        on_hit: 0x201a10,
        thumb: 0x5d5769,
    };

    /// 夜の青 (`midnight`)。
    pub const MIDNIGHT: Self = Self {
        ground: 0x19202f,
        panel: 0x0a101c,
        bar: 0x202939,
        raised: 0x293345,
        line: 0x1e2736,
        select: 0x283e5b,
        word: 0x0f4d53,
        text: 0xcfd4de,
        dim: 0x98a2b3,
        faint: 0x737c8c,
        ghost: 0x3f4858,
        accent: 0x8dbaf5,
        focus: 0x3f73b4,
        on_focus: 0xfdfdfe,
        keyword: 0x91bef7,
        function: 0x68cdd3,
        string: 0x8ecc9a,
        number: 0xe5ae78,
        kind: 0xc4adef,
        comment: 0x8993a3,
        red: 0xe88384,
        green: 0x8bd0a3,
        yellow: 0xe9ca80,
        red_tint: 0x522629,
        green_tint: 0x234539,
        yellow_tint: 0x433820,
        blue_tint: 0x24384d,
        found: 0x5b4827,
        hit: 0xedbb64,
        on_hit: 0x201a10,
        thumb: 0x4e5a6e,
    };

    /// 深い緑 (`forest`)。
    pub const FOREST: Self = Self {
        ground: 0x1a241f,
        panel: 0x0b1410,
        bar: 0x212d28,
        raised: 0x2a3831,
        line: 0x1f2b25,
        select: 0x274639,
        word: 0x174c5b,
        text: 0xcdd7d2,
        dim: 0x99a59f,
        faint: 0x737f79,
        ghost: 0x3f4b45,
        accent: 0x89c7ab,
        focus: 0x338163,
        on_focus: 0xfcfefd,
        keyword: 0x85ccad,
        function: 0x83c4ea,
        string: 0xb8c182,
        number: 0xe1b080,
        kind: 0xcbace4,
        comment: 0x8a9590,
        red: 0xe88384,
        green: 0x8bd0a3,
        yellow: 0xe9ca80,
        red_tint: 0x53282a,
        green_tint: 0x24463b,
        yellow_tint: 0x443922,
        blue_tint: 0x263a4e,
        found: 0x5d4a29,
        hit: 0xedbb64,
        on_hit: 0x201a10,
        thumb: 0x505f58,
    };

    /// 色を抑えた暗い灰色 (`graphite`)。
    pub const GRAPHITE: Self = Self {
        ground: 0x222325,
        panel: 0x121314,
        bar: 0x2a2b2d,
        raised: 0x343538,
        line: 0x28292b,
        select: 0x35414e,
        word: 0x004c5d,
        text: 0xd3d4d6,
        dim: 0xa0a1a4,
        faint: 0x7b7c7e,
        ghost: 0x47484a,
        accent: 0x97bbe2,
        focus: 0x4e77a2,
        on_focus: 0xfdfdfe,
        keyword: 0xb7b7da,
        function: 0x9cc0d6,
        string: 0xb0c1a0,
        number: 0xd0b698,
        kind: 0x95c5c4,
        comment: 0x919294,
        red: 0xe88384,
        green: 0x8bd0a3,
        yellow: 0xe9ca80,
        red_tint: 0x55292b,
        green_tint: 0x25483c,
        yellow_tint: 0x453a23,
        blue_tint: 0x273b50,
        found: 0x5e4b2a,
        hit: 0xedbb64,
        on_hit: 0x201a10,
        thumb: 0x5b5c5f,
    };

    /// 紫みのある明るい配色 (`light`)。
    pub const LIGHT: Self = Self {
        ground: 0xfaf8fd,
        panel: 0xe6e4ec,
        bar: 0xedeaf2,
        raised: 0xd9d7df,
        line: 0xf2f0f7,
        select: 0xddd7f4,
        word: 0x92e2f0,
        text: 0x2d2934,
        dim: 0x5a5563,
        faint: 0x7f7b89,
        ghost: 0xbfbbc8,
        accent: 0x5b3a9b,
        focus: 0x6b4cae,
        on_focus: 0xfcfbfe,
        keyword: 0x6b3e95,
        function: 0x2953a5,
        string: 0x1b6a14,
        number: 0x8b3f03,
        kind: 0x02646d,
        comment: 0x65616e,
        red: 0x97182b,
        green: 0x1e7049,
        yellow: 0x815903,
        red_tint: 0xfecfd4,
        green_tint: 0xcbf6de,
        yellow_tint: 0xfbe7b7,
        blue_tint: 0xd0e6fe,
        found: 0xfce49b,
        hit: 0xf5ae4b,
        on_hit: 0x281d0f,
        thumb: 0xb1abbc,
    };

    /// 紙のような温かい明るい配色 (`paper`)。
    pub const PAPER: Self = Self {
        ground: 0xf8f3e8,
        panel: 0xe8dfcc,
        bar: 0xeee5d3,
        raised: 0xdad2c0,
        line: 0xf3ebdd,
        select: 0xf5ccba,
        word: 0x92e2f0,
        text: 0x302b20,
        dim: 0x5e574a,
        faint: 0x837d6f,
        ghost: 0xc3bdb1,
        accent: 0x823b15,
        focus: 0x954c28,
        on_focus: 0xfefbfa,
        keyword: 0x883f2d,
        function: 0x225b90,
        string: 0x3d6523,
        number: 0x7b4c01,
        kind: 0x71437c,
        comment: 0x696355,
        red: 0x97182b,
        green: 0x1e7049,
        yellow: 0x815903,
        red_tint: 0xf9c9ce,
        green_tint: 0xc6f1d8,
        yellow_tint: 0xf5e1b2,
        blue_tint: 0xcbe1f8,
        found: 0xf6de96,
        hit: 0xf5ae4b,
        on_hit: 0x281d0f,
        thumb: 0xb5a88c,
    };

    /// 青みのある明るい配色 (`mist`)。
    pub const MIST: Self = Self {
        ground: 0xeff6fa,
        panel: 0xd7e3e9,
        bar: 0xdee9f0,
        raised: 0xcbd5dc,
        line: 0xe6eff4,
        select: 0xc2daf3,
        word: 0x93e5e9,
        text: 0x222d34,
        dim: 0x4d5a63,
        faint: 0x718089,
        ghost: 0xb3c0c8,
        accent: 0x015493,
        focus: 0x1666aa,
        on_focus: 0xfafcfe,
        keyword: 0x225899,
        function: 0x634590,
        string: 0x0f6a31,
        number: 0x874300,
        kind: 0x016569,
        comment: 0x58666e,
        red: 0x97182b,
        green: 0x1e7049,
        yellow: 0x815903,
        red_tint: 0xfbcacf,
        green_tint: 0xc7f2d9,
        yellow_tint: 0xf6e2b3,
        blue_tint: 0xcce2f9,
        found: 0xf7df97,
        hit: 0xf5ae4b,
        on_hit: 0x281d0f,
        thumb: 0x9aadba,
    };

    /// 暗い高コントラスト (`contrast-dark`)。
    pub const CONTRAST_DARK: Self = Self {
        ground: 0x0a0a0e,
        panel: 0x26262e,
        bar: 0x1c1c24,
        raised: 0x3a3a48,
        line: 0x1c1c24,
        select: 0x263e6e,
        word: 0x144f58,
        text: 0xf2f2f2,
        dim: 0xc8c8d0,
        faint: 0xa0a0aa,
        ghost: 0x767682,
        accent: 0xe7d17a,
        focus: 0xecd065,
        on_focus: 0x0a0a0e,
        keyword: 0xd9c6fe,
        function: 0x9ddafe,
        string: 0xa7e2b2,
        number: 0xfbc592,
        kind: 0x85e4e3,
        comment: 0xbcbcc6,
        red: 0xffa28a,
        green: 0x8fd5fd,
        yellow: 0xf3df7e,
        red_tint: 0x572317,
        green_tint: 0x153758,
        yellow_tint: 0x3f3813,
        blue_tint: 0x372d49,
        found: 0x473d13,
        hit: 0xffffff,
        on_hit: 0x0a0a0e,
        thumb: 0xa0a0aa,
    };

    /// 明るい高コントラスト (`contrast-light`)。
    pub const CONTRAST_LIGHT: Self = Self {
        ground: 0xffffff,
        panel: 0xe8e8f0,
        bar: 0xe8e8ee,
        raised: 0xd4d4e0,
        line: 0xeeeef4,
        select: 0xb5d8fe,
        word: 0x84d3e1,
        text: 0x101014,
        dim: 0x3c3c44,
        faint: 0x5f5f69,
        ghost: 0x82828c,
        accent: 0x0f3a90,
        focus: 0x03379a,
        on_focus: 0xffffff,
        keyword: 0x502775,
        function: 0x153a83,
        string: 0x004e10,
        number: 0x672c00,
        kind: 0x03494f,
        comment: 0x44444c,
        red: 0x760a03,
        green: 0x02468b,
        yellow: 0x624602,
        red_tint: 0xfdd4c6,
        green_tint: 0xc3e2fe,
        yellow_tint: 0xf5ecbf,
        blue_tint: 0xe4ddf6,
        found: 0xf6e697,
        hit: 0x101014,
        on_hit: 0xffffff,
        thumb: 0x6e6e78,
    };

    /// スタイルの名前への割り当て (05 §5.4 の表)。
    pub fn styles(&self) -> Vec<Row> {
        let p = self;
        let fg = |name, c| (name, Some(c), None, 0);
        let bg = |name, c| (name, None, Some(c), 0);
        let on = |name, f, b| (name, Some(f), Some(b), 0);
        let focus = |name| (name, Some(p.on_focus), Some(p.focus), BOLD);
        vec![
            // 画面の部品
            on("ui.text", p.text, p.ground),
            bg("ui.text.inactive", p.panel),
            fg("ui.gutter", p.faint),
            fg("ui.gutter.blame", p.dim),
            fg("ui.gutter.fold", p.accent),
            ("ui.gutter.current", Some(p.accent), None, BOLD),
            fg("ui.nontext", p.ghost),
            fg("ui.separator", p.ghost),
            on("ui.tabbar", p.dim, p.bar),
            on("ui.tab.active", p.text, p.ground),
            focus("ui.tab.focused"),
            on("ui.statusbar", p.text, p.raised),
            on("ui.menubar", p.text, p.bar),
            ("ui.menubar.open", Some(p.accent), Some(p.raised), BOLD),
            on("ui.menu", p.text, p.bar),
            focus("ui.menu.selected"),
            on("ui.palette", p.text, p.bar),
            focus("ui.palette.selected"),
            on("ui.popup", p.text, p.bar),
            focus("ui.popup.selected"),
            on("ui.popup.detail", p.dim, p.bar),
            on("ui.popup.code", p.accent, p.bar),
            (
                "ui.popup.active",
                Some(p.accent),
                Some(p.bar),
                BOLD | UNDERLINE,
            ),
            on("ui.tree", p.text, p.panel),
            ("ui.tree.title", Some(p.accent), None, BOLD),
            (
                "ui.tree.title.focused",
                Some(p.accent),
                Some(p.raised),
                BOLD,
            ),
            bg("ui.tree.focused", p.ground),
            focus("ui.tree.selected"),
            on("ui.tree.selected.inactive", p.text, p.raised),
            fg("ui.tree.dim", p.dim),
            on("ui.panel", p.text, p.bar),
            focus("ui.title"),
            fg("ui.hint", p.dim),
            fg("ui.disabled", p.faint),
            fg("ui.key", p.accent),
            bg("ui.field", p.raised),
            bg("ui.field.active", p.ground),
            focus("ui.field.label"),
            focus("ui.choice.selected"),
            bg("ui.scrollbar", p.bar),
            bg("ui.scrollbar.thumb", p.thumb),
            ("ui.notice.error", Some(p.red), None, BOLD),
            ("ui.notice.warning", Some(p.yellow), None, BOLD),
            // 装飾
            bg("selection", p.select),
            on("ui.cursor.secondary", p.ground, p.accent),
            bg("current_line", p.line),
            focus("list.current"),
            on("list.current.inactive", p.text, p.raised),
            ("bracket.match", Some(p.text), Some(p.select), BOLD),
            bg("word.match", p.word),
            ("snippet.stop", Some(p.accent), None, UNDERLINE),
            bg("search.scope", p.blue_tint),
            on("search.match", p.text, p.found),
            ("search.current", Some(p.on_hit), Some(p.hit), BOLD),
            fg("whitespace", p.ghost),
            fg("fold.summary", p.dim),
            fg("table.separator", p.faint),
            fg("control", p.kind),
            ("control.bidi", Some(p.ground), Some(p.red), BOLD),
            (
                "diagnostic.unencodable",
                Some(p.text),
                Some(p.red_tint),
                UNDERLINE,
            ),
            // 差分と診断 (色のほかに、印と書体でも分かるようにする)
            fg("diff.added", p.green),
            fg("diff.removed", p.red),
            fg("diff.changed", p.yellow),
            ("diff.inline.added", Some(p.text), Some(p.green_tint), BOLD),
            ("diff.inline.removed", Some(p.text), Some(p.red_tint), BOLD),
            (
                "diff.inline.changed",
                Some(p.text),
                Some(p.yellow_tint),
                BOLD,
            ),
            ("diagnostic.error", Some(p.red), None, UNDERLINE),
            ("diagnostic.warning", Some(p.yellow), None, UNDERLINE),
            ("diagnostic.info", None, None, UNDERLINE),
            ("diagnostic.gutter.error", Some(p.red), None, BOLD),
            ("diagnostic.gutter.warning", Some(p.yellow), None, BOLD),
            fg("diagnostic.gutter.info", p.dim),
            fg("diff.gutter.added", p.green),
            fg("diff.gutter.removed", p.red),
            fg("diff.gutter.modified", p.yellow),
            fg("tree.git.modified", p.yellow),
            fg("tree.git.added", p.green),
            fg("tree.git.untracked", p.green),
            fg("tree.git.conflicted", p.red),
            fg("tree.git.contains", p.yellow),
            fg("tree.git.submodule", p.accent),
            fg("tree.marked", p.accent),
            fg("suggestion", p.faint),
            // 競合の塊。行の地の色で側を分ける
            ("conflict.marker", Some(p.accent), Some(p.raised), BOLD),
            bg("conflict.ours", p.green_tint),
            bg("conflict.base", p.yellow_tint),
            bg("conflict.theirs", p.blue_tint),
            // 構文。色相は5つまで
            fg("syntax.keyword", p.keyword),
            fg("syntax.string", p.string),
            fg("syntax.string.escape", p.number),
            fg("syntax.character", p.string),
            fg("syntax.number", p.number),
            fg("syntax.constant", p.number),
            ("syntax.comment", Some(p.comment), None, ITALIC),
            fg("syntax.function", p.function),
            fg("syntax.type", p.kind),
            fg("syntax.property", p.text),
            fg("syntax.attribute", p.kind),
            fg("syntax.label", p.kind),
            fg("syntax.tag", p.keyword),
            ("syntax.markup.heading", Some(p.accent), None, BOLD),
            ("syntax.markup.link", Some(p.function), None, UNDERLINE),
        ]
    }
}

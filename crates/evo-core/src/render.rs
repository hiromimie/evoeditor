//! 表示モデルとシェルのモデルを作る (05 §4、§7)。

use std::hash::{Hash, Hasher};

use evo_text::Text;
use evo_text::layout::{ControlKind, Glyph, layout_range};
use evo_ui::{
    ConfirmModel, ControlCharKind, CursorShape, Decoration, DiffKind, DisplayLine, Gutter,
    HelpModel, HelpRow, InputField, InputKind, InputModel, InputToggle, MenuGroup, MenuItem,
    MenuModel, Message, PaneModel, ScrollInfo, Segment, ShellModel, StatusItem, TabModel,
    ViewCursor, ViewId, ViewModel, ViewRequest,
};

use crate::commands::{Context, MenuGroupId, command_label_id};
use crate::core::{Core, Env};
use crate::diff::LineKind;
use crate::document::{DocState, Document};
use crate::sanitize::{sanitize, sanitize_with_cursor};

/// 行と列 (どちらも 1 から。列は書記素単位。04 §1.2)。
pub fn line_col(text: &Text, pos: usize) -> (u64, u64) {
    let pos = pos.min(text.len_bytes());
    let line = text.line_of(pos);
    let mut p = text.line_start(line);
    let mut col = 1u64;
    while p < pos {
        let n = evo_text::next_grapheme_boundary(text, p);
        if n <= p {
            break;
        }
        p = n;
        col += 1;
    }
    (line as u64 + 1, col)
}

fn control_kind(k: &ControlKind) -> ControlCharKind {
    match k {
        ControlKind::C0 => ControlCharKind::C0,
        ControlKind::C1 => ControlCharKind::C1,
        ControlKind::Bidi => ControlCharKind::Bidi,
        ControlKind::ZeroWidth => ControlCharKind::ZeroWidth,
        ControlKind::Invalid => ControlCharKind::Invalid,
    }
}

fn digits(mut n: usize) -> u32 {
    let mut d = 1;
    while n >= 10 {
        n /= 10;
        d += 1;
    }
    d
}

struct LineBuilder {
    segments: Vec<Segment>,
    cur: Option<Segment>,
}

impl LineBuilder {
    fn push(
        &mut self,
        text: &str,
        source: std::ops::Range<usize>,
        width: u32,
        decos: Vec<Decoration>,
        is_virtual: bool,
    ) {
        // 本文と同じ文字列の区間だけをつなぐ (タブの空白はつながない。フロントエンドが
        // 区間の中の位置を書記素で数えられるように)
        if !is_virtual
            && text.len() == source.len()
            && let Some(c) = self.cur.as_mut()
            && !c.is_virtual
            && c.decorations == decos
            && c.source
                .as_ref()
                .is_some_and(|s| s.end == source.start && s.len() == c.text.len())
        {
            c.text.push_str(text);
            c.width += width;
            if let Some(s) = c.source.as_mut() {
                s.end = source.end;
            }
            return;
        }
        self.flush();
        let seg = Segment {
            text: text.to_string(),
            source: Some(source),
            width,
            decorations: decos,
            is_virtual,
        };
        if is_virtual {
            self.segments.push(seg);
        } else {
            self.cur = Some(seg);
        }
    }

    fn push_virtual(
        &mut self,
        text: String,
        width: u32,
        decos: Vec<Decoration>,
        source: Option<std::ops::Range<usize>>,
    ) {
        self.flush();
        self.segments.push(Segment {
            text,
            source,
            width,
            decorations: decos,
            is_virtual: true,
        });
    }

    fn flush(&mut self) {
        if let Some(c) = self.cur.take() {
            self.segments.push(c);
        }
    }
}

/// 見えている範囲の表示モデル。
pub(crate) fn view_model(core: &Core, req: &ViewRequest, env: &Env<'_>) -> ViewModel {
    let Some(view) = core.views.get(&req.view) else {
        return ViewModel {
            view: req.view,
            ..Default::default()
        };
    };
    let Some(doc) = core.docs.get(&view.doc) else {
        return ViewModel::default();
    };
    let text = &doc.text;
    let opts = core.display_options();
    let m = env.layout.measure();
    let total = text.len_lines();
    let first = view.scroll_line.min(total.saturating_sub(1));
    let rows = req.rows.max(1) as usize;
    let left = view.scroll_col;
    let right = left + core.pane_of(view.id).map_or(80, |p| p.width);
    let sel = &view.selection;
    let primary = sel.primary();
    let matches = if view.search_highlight {
        doc.matches
            .as_ref()
            .filter(|(v, _)| *v == doc.version)
            .map(|(_, m)| &m.ranges[..])
    } else {
        None
    };
    let mut opts_hash = std::collections::hash_map::DefaultHasher::new();
    opts.hash(&mut opts_hash);
    let opts_h = opts_hash.finish();

    let mut cols = doc.cols(&opts);
    let mut lines = Vec::new();
    for line in first..(first + rows).min(total) {
        let start = text.line_start(line);
        let end = text.line_end(line);
        let mut b = LineBuilder {
            segments: Vec::new(),
            cur: None,
        };
        let line_matches: &[std::ops::Range<usize>] = matches
            .map(|ms| {
                let lo = ms.partition_point(|r| r.end <= start);
                let hi = ms.partition_point(|r| r.start < end.max(start + 1));
                &ms[lo..hi.max(lo)]
            })
            .unwrap_or(&[]);
        let mut preedit_done = false;
        let emit_preedit = |b: &mut LineBuilder, at: usize| {
            if let Some((p, _)) = &view.preedit
                && at == primary.head
            {
                let s = sanitize(p);
                let w = m.width(&s);
                b.push_virtual(s, w, vec![Decoration::Preedit], None);
                return true;
            }
            false
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        opts_h.hash(&mut hasher);
        // 長い行は、見えている桁の近くの目印から並べる (NFR-205)
        let (from, from_col) = cols.seek(text, line, left, &opts, m);
        let mut seen_end = from;
        let mut buf = String::new();
        layout_range(text, from..end, from_col, &opts, m, |g| {
            if g.col >= right {
                return false;
            }
            seen_end = g.start + g.len;
            if !preedit_done && g.start >= primary.head {
                preedit_done = emit_preedit(&mut b, g.start);
            }
            if g.col + g.width <= left && g.width > 0 {
                return true;
            }
            let range = g.start..g.start + g.len;
            let mut decos = Vec::new();
            if sel
                .ranges()
                .iter()
                .any(|r| !r.is_empty() && r.start() <= range.start && range.end <= r.end())
            {
                decos.push(Decoration::Selection);
            }
            if let Some(mr) = line_matches
                .iter()
                .find(|r| r.start <= range.start && range.end <= r.end)
            {
                if mr.start == primary.start() && mr.end == primary.end() {
                    decos.push(Decoration::SearchCurrent);
                } else {
                    decos.push(Decoration::SearchMatch);
                }
            }
            if g.col < left {
                // 左の端で切れた幅の広い文字は空白で埋める
                let w = g.col + g.width - left;
                b.push_virtual(" ".repeat(w as usize), w, decos, Some(range));
                return true;
            }
            match &g.glyph {
                Glyph::Text => {
                    buf.clear();
                    for c in text.chunks(range.clone()) {
                        buf.push_str(c);
                    }
                    b.push(&buf, range, g.width, decos, false);
                }
                Glyph::Tab => {
                    b.push(&" ".repeat(g.width as usize), range, g.width, decos, false);
                }
                Glyph::Control { repr, kind } => {
                    decos.push(Decoration::ControlChar(control_kind(kind)));
                    b.push_virtual(repr.clone(), g.width, decos, Some(range));
                }
                Glyph::Eol | Glyph::Hidden => {}
            }
            true
        });
        if !preedit_done && primary.head >= start && primary.head <= end {
            emit_preedit(&mut b, primary.head);
        }
        b.flush();
        let (line_decorations, gutter) = match &doc.diff_lines {
            Some(kinds) => {
                let (kind, nums) = kinds
                    .get(line)
                    .copied()
                    .unwrap_or((LineKind::Same, (None, None)));
                let dk = match kind {
                    LineKind::Same => None,
                    LineKind::Added => Some(DiffKind::Added),
                    LineKind::Removed => Some(DiffKind::Removed),
                };
                let number = match kind {
                    LineKind::Removed => nums.0,
                    _ => nums.1,
                };
                (
                    dk.map(|k| vec![Decoration::DiffLine(k)])
                        .unwrap_or_default(),
                    Gutter {
                        number: number.map(|n| n as u64),
                        diff: dk,
                    },
                )
            }
            None => (
                Vec::new(),
                Gutter {
                    number: Some(line as u64 + 1),
                    diff: None,
                },
            ),
        };
        if let Some(k) = line_decorations.first() {
            k.hash(&mut hasher);
        }
        // 行の版は、描いた範囲の本文と始まりの桁から作る (長い行でも行全体をなぞらない)
        (from, from_col, left, end - start).hash(&mut hasher);
        for chunk in text.chunks(from..seen_end.max(from)) {
            chunk.hash(&mut hasher);
        }
        lines.push(DisplayLine {
            line: line as u64,
            range: start..end,
            version: hasher.finish(),
            start_col: left,
            segments: b.segments,
            line_decorations,
            gutter,
        });
    }
    let cursors = sel
        .ranges()
        .iter()
        .enumerate()
        .map(|(i, r)| ViewCursor {
            pos: r.head,
            primary: i == sel.primary_index(),
        })
        .collect();
    ViewModel {
        view: view.id,
        version: doc.version,
        lines,
        cursors,
        cursor_shape: if doc.diff_lines.is_some() {
            CursorShape::Block
        } else {
            CursorShape::Bar
        },
        scroll: ScrollInfo {
            total_lines: total as u64,
            first_line: first as u64,
        },
        gutter_digits: digits(total),
    }
}

fn status_items(core: &Core) -> Vec<StatusItem> {
    let view = core.cur_view();
    let doc: &Document = &core.docs[&view.doc];
    let main = core.main();
    let mut items = Vec::new();
    if let Some(t) = &doc.diff_title {
        items.push(StatusItem::DiffTitle(t.clone()));
    } else {
        match main.file_name() {
            Some(n) => items.push(StatusItem::FileName(sanitize(&n))),
            None => items.push(StatusItem::Untitled),
        }
        if main.is_modified() {
            items.push(StatusItem::Modified);
        }
    }
    items.push(StatusItem::Encoding {
        name: main.encoding.name().to_string(),
        bom: main.bom,
    });
    items.push(StatusItem::Eol {
        name: main.eol.name().to_string(),
        mixed: main.eol_mixed,
    });
    if let DocState::Loading { done, total, .. } = main.state {
        items.push(StatusItem::Loading { done, total });
    } else if let Some(r) = &main.read_only {
        items.push(StatusItem::ReadOnly(r.message()));
    }
    if main.low_confidence {
        items.push(StatusItem::LowConfidence);
    }
    if main.swap_unavailable {
        items.push(StatusItem::SwapUnavailable);
    }
    if core.cur_view().search_highlight
        && let Some((current, total, capped)) = core.match_position()
    {
        items.push(StatusItem::Search {
            current,
            total,
            capped,
        });
    }
    let head = view.selection.primary().head.min(doc.text.len_bytes());
    let line = doc.text.line_of(head) as u64 + 1;
    let column = doc
        .cols(&core.display_options())
        .graphemes_at(&doc.text, head)
        + 1;
    items.push(StatusItem::Position { line, column });
    items
}

fn input_model(core: &Core) -> Option<InputModel> {
    let i = core.input.as_ref()?;
    let title = Message::new(match i.kind {
        InputKind::Find => "input-title-find",
        InputKind::Replace => "input-title-replace",
        InputKind::OpenPath => "input-title-open",
        InputKind::SavePath => "input-title-save-as",
        InputKind::DiffPath => "input-title-diff",
        InputKind::Encoding => match i.purpose {
            crate::ui::InputPurpose::Reopen => "input-title-reopen",
            _ => "input-title-save-encoding",
        },
        _ => "input-title-find",
    });
    let fields = i
        .fields
        .iter()
        .map(|f| {
            let (text, cursor) = sanitize_with_cursor(&f.text, f.cursor);
            InputField {
                label: Message::new(f.label),
                text,
                cursor,
            }
        })
        .collect();
    let key = |cmd: &str| {
        core.keymap
            .keys_for(Context::Input, cmd)
            .first()
            .map(ToString::to_string)
    };
    let toggles = if matches!(i.kind, InputKind::Find | InputKind::Replace) {
        let q = &core.search.query;
        vec![
            InputToggle {
                label: Message::new("toggle-case"),
                command: "search.toggle_case".into(),
                key: key("search.toggle_case"),
                on: q.case_sensitive,
            },
            InputToggle {
                label: Message::new("toggle-word"),
                command: "search.toggle_word".into(),
                key: key("search.toggle_word"),
                on: q.whole_word,
            },
            InputToggle {
                label: Message::new("toggle-regex"),
                command: "search.toggle_regex".into(),
                key: key("search.toggle_regex"),
                on: q.regex,
            },
        ]
    } else {
        Vec::new()
    };
    let hint = match (&i.error, i.kind) {
        (Some(e), InputKind::Encoding) => {
            Some(Message::new("input-unknown-encoding").arg("name", e.clone()))
        }
        (Some(e), _) => Some(Message::new("input-pattern-error").arg("error", sanitize(e))),
        (None, InputKind::Replace) => Some(
            Message::new("input-hint-replace")
                .arg("all", key("search.replace_all").unwrap_or_default()),
        ),
        _ => None,
    };
    Some(InputModel {
        kind: i.kind,
        title,
        fields,
        active: i.active,
        toggles,
        hint,
        candidates: i.candidates(),
    })
}

/// コマンドを今使えるか。
fn enabled(core: &Core, id: &str) -> bool {
    if !core.command_enabled(id) {
        return false;
    }
    let main = core.main();
    let in_diff = core.cur_doc().diff_lines.is_some();
    match id {
        "file.cancel_load" => main.is_loading(),
        "file.enable_editing" => matches!(
            main.read_only,
            Some(crate::document::ReadOnly::OtherProcess)
        ),
        "view.close_diff" => in_diff,
        "file.save" | "file.save_as" => !main.is_loading(),
        "file.reload" | "file.reopen_with_encoding" | "diff.with_saved" => main.path.is_some(),
        "edit.undo" => core.cur_doc().is_editable() && main.history.can_undo(),
        "edit.redo" => core.cur_doc().is_editable() && main.history.can_redo(),
        "edit.cut" | "edit.paste" | "edit.indent" | "edit.outdent" | "search.replace"
        | "search.replace_all" => core.cur_doc().is_editable(),
        _ => true,
    }
}

fn menu_model(core: &Core) -> Option<MenuModel> {
    let m = core.menu?;
    let groups = MenuGroupId::ALL
        .iter()
        .map(|g| MenuGroup {
            label: Message::new(g.label_id()),
            items: core
                .menu_items(*g)
                .into_iter()
                .map(|id| MenuItem {
                    label: Message::new(command_label_id(&id)),
                    key: core
                        .keymap
                        .keys_for(Context::Editor, &id)
                        .first()
                        .map(ToString::to_string),
                    enabled: enabled(core, &id),
                    command: id,
                })
                .collect(),
        })
        .collect();
    Some(MenuModel {
        groups,
        open: m.open,
        selected: m.selected,
    })
}

fn help_model(core: &Core) -> Option<HelpModel> {
    let h = core.help?;
    let rows = core
        .registry
        .all()
        .iter()
        .filter(|s| s.listed && !s.extension)
        .map(|s| HelpRow {
            label: Message::new(command_label_id(&s.id)),
            command: s.id.clone(),
            keys: core
                .keymap
                .keys_for(Context::Editor, &s.id)
                .iter()
                .map(ToString::to_string)
                .collect(),
        })
        .collect();
    Some(HelpModel {
        rows,
        scroll: h.scroll,
        footer: core.help_footer.clone(),
    })
}

/// タブの名前。同じファイル名が並ぶときは、違いが分かるところまで親のフォルダ名を足す (05 §2.5.3)。
fn tab_titles(core: &Core, views: &[ViewId]) -> Vec<Option<String>> {
    let paths: Vec<Option<std::path::PathBuf>> = views
        .iter()
        .map(|v| {
            core.views
                .get(v)
                .and_then(|v| core.docs.get(&v.doc))
                .and_then(|d| d.path.clone())
        })
        .collect();
    let name_at = |p: &std::path::Path, depth: usize| -> String {
        let comps: Vec<String> = p
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let start = comps.len().saturating_sub(depth + 1);
        comps[start..].join(std::path::MAIN_SEPARATOR_STR)
    };
    paths
        .iter()
        .map(|p| {
            let p = p.as_ref()?;
            let mut depth = 0;
            loop {
                let mine = name_at(p, depth);
                let clash = paths
                    .iter()
                    .flatten()
                    .any(|q| q != p && name_at(q, depth) == mine);
                if !clash || depth >= p.components().count() {
                    return Some(sanitize(&mine));
                }
                depth += 1;
            }
        })
        .collect()
}

fn pane_models(core: &Core) -> Vec<PaneModel> {
    let all: Vec<ViewId> = core.panes.values().flat_map(|p| p.tabs.clone()).collect();
    let titles = tab_titles(core, &all);
    let title_of = |v: ViewId| {
        all.iter()
            .position(|x| *x == v)
            .and_then(|i| titles[i].clone())
    };
    crate::workspace::panes(&core.layout)
        .into_iter()
        .filter_map(|id| {
            let p = core.panes.get(&id)?;
            let tabs = p
                .tabs
                .iter()
                .filter_map(|v| {
                    let view = core.views.get(v)?;
                    let doc = core.docs.get(&view.doc)?;
                    let source = view.source.and_then(|s| core.docs.get(&s));
                    Some(TabModel {
                        view: *v,
                        title: title_of(*v),
                        diff_title: doc.diff_title.clone(),
                        modified: source.unwrap_or(doc).is_modified(),
                        read_only: doc.read_only.is_some() || doc.is_loading(),
                        external_changed: false,
                    })
                })
                .collect();
            Some(PaneModel {
                id,
                tabs,
                active: p.active,
            })
        })
        .collect()
}

/// 画面全体の構成。
pub(crate) fn shell_model(core: &Core) -> ShellModel {
    ShellModel {
        editor: core.active_view(),
        layout: core.layout.clone(),
        panes: pane_models(core),
        focus: core.focus,
        status: status_items(core),
        input: input_model(core),
        confirm: core.confirms.front().map(|c| ConfirmModel {
            message: c.message.clone(),
            details: c.details.clone(),
            choices: c
                .choices
                .iter()
                .map(|(m, _)| (m.clone(), "confirm.accept".to_string()))
                .collect(),
            selected: c.selected,
        }),
        notice: core.notice.clone(),
        menu: menu_model(core),
        help: help_model(core),
    }
}

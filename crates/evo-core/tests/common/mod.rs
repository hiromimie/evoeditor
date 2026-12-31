//! Core の試験の土台 (ADR-0092)。サービスの結果は試験が手で返す。
//!
//! 試験のファイルごとに別のプログラムになり、使う物が違うので、使わない物の警告は出さない。
#![allow(dead_code)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use evo_core::commands::Keymap;
use evo_core::encoding::TextEncoding;
use evo_core::jobs::{
    FileRecord, GitChange, GitChangeKind, GitHead, GitInfo, GitRepo, JobKind, JobOutcome,
    JobRequest, Loaded, ServiceEffect, ServiceEvent, TimerId,
};
use evo_core::settings::Settings;
use evo_core::{Core, CoreEffect, CoreEvent, Env, LayoutQuery};
use evo_text::layout::{CellMeasure, Measure};
use evo_text::{EolCounts, Selection, Text};
use evo_ui::{
    Capabilities, CommandRequest, Effect, Event, Invoker, KeyCode, KeyEvent, Modifiers,
    PointerEvent, ScrollAmount, Value,
};

/// 端末の桁の `0` 倍で数える計測。GUI のように、桁でない単位で数えても同じに動くことを確かめる。
#[derive(Debug, Clone, Copy)]
pub struct Scaled(pub u32);

impl Measure for Scaled {
    fn width(&self, s: &str) -> u32 {
        CellMeasure::default().width(s) * self.0
    }
}

impl LayoutQuery for Scaled {
    fn measure(&self) -> &dyn Measure {
        self
    }
    fn cells(&self) -> Option<CellMeasure> {
        (self.0 == 1).then(CellMeasure::default)
    }
}

/// Core と、それを動かすのに要るもの。
pub struct H {
    pub core: Core,
    pub now: Instant,
    pub layout: Scaled,
    /// これまでに出た効果
    pub effects: Vec<CoreEffect>,
    /// 画面の入力のたびに進める時間 (入力のまとまりを切りたいとき)
    pub step: Duration,
}

impl H {
    pub fn new() -> Self {
        Self::with(Settings::default())
    }

    pub fn with(settings: Settings) -> Self {
        Self {
            core: Core::new(settings, Keymap::defaults(), Capabilities::default()),
            now: Instant::now(),
            layout: Scaled(1),
            effects: Vec::new(),
            step: Duration::ZERO,
        }
    }

    /// 名前と本文を決めて、ファイルを1つ開いた状態にする。
    pub fn opened(settings: Settings, name: &str, text: &str) -> Self {
        let mut h = Self::with(settings);
        h.open_first(name, text);
        h
    }

    /// 画面の大きさを決めて、ファイルを1つ開く。
    pub fn open_first(&mut self, name: &str, text: &str) {
        let h = self;
        h.ui(Event::Resize {
            pane: None,
            rows: 10,
            width: 40,
        });
        let arg = Value::object([("path", Value::from(path(name).to_string_lossy().as_ref()))]);
        let out = h.cmd_args("file.open", arg);
        let load = job_of(&out, |k| matches!(k, JobKind::Load(_))).expect("読み込み");
        h.done(&load, loaded(text));
        h.effects.clear();
    }

    /// 選択を (起点、頭) の組で決める。主選択は最初のもの。
    pub fn select(&mut self, ranges: &[(usize, usize)]) {
        let r = ranges
            .iter()
            .map(|&(a, b)| evo_text::Range::new(a, b))
            .collect();
        self.core.set_selection_for_test(Selection::new(r, 0));
    }

    /// 本文に、カーソルを `|`、選択を `<` `>` で書き込んだもの (選択の頭の側は見ない)。
    pub fn marked(&self) -> String {
        let mut s = self.text();
        for r in self.sel().ranges().iter().rev() {
            if r.is_empty() {
                s.insert(r.head, '|');
            } else {
                s.insert(r.end(), '>');
                s.insert(r.start(), '<');
            }
        }
        s
    }

    pub fn send(&mut self, e: CoreEvent) -> Vec<CoreEffect> {
        let env = Env {
            layout: &self.layout,
            now: self.now,
        };
        let out = self.core.handle(e, &env);
        self.effects.extend(out.clone());
        out
    }

    /// 画面の入力。幅と桁は端末の桁で書いてよい (計測の単位に直す)。
    pub fn ui(&mut self, mut e: Event) -> Vec<CoreEffect> {
        match &mut e {
            Event::Resize { width, .. } => *width = (*width).max(1) * self.layout.0,
            Event::Scroll {
                amount: ScrollAmount::Columns(n),
                ..
            } => *n *= self.layout.0 as i32,
            Event::Pointer(PointerEvent { col: Some(c), .. }) => *c *= self.layout.0,
            _ => {}
        }
        self.now += self.step;
        self.send(CoreEvent::Ui(e))
    }

    pub fn key(&mut self, code: KeyCode, mods: Modifiers) -> Vec<CoreEffect> {
        self.ui(Event::Key(KeyEvent::new(code, mods)))
    }

    pub fn typ(&mut self, s: &str) {
        for c in s.chars() {
            self.key(KeyCode::Char(c), Modifiers::NONE);
        }
    }

    pub fn cmd(&mut self, id: &str) -> Vec<CoreEffect> {
        self.ui(Event::Command(CommandRequest::user(id, Invoker::Palette)))
    }

    pub fn cmd_args(&mut self, id: &str, args: Value) -> Vec<CoreEffect> {
        self.ui(Event::Command(
            CommandRequest::user(id, Invoker::External).with_args(args),
        ))
    }

    pub fn doc(&self) -> &evo_core::Document {
        self.core.document(self.core.main_document()).unwrap()
    }

    pub fn text(&self) -> String {
        self.doc().text.to_string_lossless()
    }

    pub fn modified(&self) -> bool {
        self.doc().is_modified()
    }

    pub fn sel(&self) -> &Selection {
        &self
            .core
            .view_state(self.core.active_view())
            .unwrap()
            .selection
    }

    pub fn done(&mut self, j: &JobRequest, outcome: JobOutcome) -> Vec<CoreEffect> {
        self.send(CoreEvent::Service(ServiceEvent::JobDone {
            id: j.id,
            doc: j.doc,
            version: j.version,
            outcome,
        }))
    }

    /// 出たジョブ。パスが決まるたびに出る `.editorconfig` の読み込みは除く (別に試す)。
    pub fn jobs(out: &[CoreEffect]) -> Vec<JobRequest> {
        Self::all_jobs(out)
            .into_iter()
            .filter(|j| !matches!(j.kind, JobKind::EditorConfig(_)))
            .collect()
    }

    pub fn all_jobs(out: &[CoreEffect]) -> Vec<JobRequest> {
        out.iter()
            .filter_map(|e| match e {
                CoreEffect::Service(ServiceEffect::Job(j)) => Some(j.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn confirm_message(&self) -> Option<String> {
        self.core.shell().confirm.map(|c| c.message.id)
    }

    pub fn notice(&self) -> Option<evo_ui::Message> {
        self.core.shell().notice.map(|n| n.message)
    }

    pub fn choose(&mut self, index: i64) -> Vec<CoreEffect> {
        self.cmd_args(
            "confirm.accept",
            Value::object([("index", Value::Int(index))]),
        )
    }
}

/// 作業フォルダの下のパス。
pub fn path(name: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { "C:\\w" } else { "/w" }).join(name)
}

/// 出たジョブのうち、条件に合う最後のもの。
pub fn job_of(out: &[CoreEffect], f: impl Fn(&JobKind) -> bool) -> Option<JobRequest> {
    H::all_jobs(out).into_iter().rev().find(|j| f(&j.kind))
}

/// 出たジョブのうち、条件に合う最初のもの。
pub fn first_job(out: &[CoreEffect], f: impl Fn(&JobKind) -> bool) -> Option<JobRequest> {
    out.iter().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Job(j)) if f(&j.kind) => Some(j.clone()),
        _ => None,
    })
}

pub fn timer(out: &[CoreEffect]) -> Option<(TimerId, Instant)> {
    out.iter().find_map(|e| match e {
        CoreEffect::Service(ServiceEffect::Timer { id, at }) => Some((*id, *at)),
        _ => None,
    })
}

/// 読み込みの結果 (UTF-8)。
pub fn loaded(text: &str) -> JobOutcome {
    let mut eols = EolCounts::default();
    let mut cr = false;
    eols.scan(text.as_bytes(), &mut cr);
    JobOutcome::Loaded(Box::new(Loaded {
        text: Text::from_str(text),
        encoding: TextEncoding::Utf8,
        bom: false,
        eols,
        record: FileRecord::default(),
        low_confidence: false,
        roundtrip_error: None,
        mixed_codes: None,
        other_process: false,
        max_line_len: 10,
        reload_changes: None,
    }))
}

pub fn has_quit(out: &[CoreEffect]) -> bool {
    out.iter()
        .any(|e| matches!(e, CoreEffect::Ui(Effect::Quit)))
}

/// ステージした変更が1つある、開いたリポジトリ。
pub fn git_repo() -> H {
    let mut h = H::new();
    let root = path("");
    h.core.set_trust_list(vec![root.clone()]);
    let arg =
        |p: &std::path::Path| Value::object([("path", Value::from(p.to_string_lossy().as_ref()))]);
    let out = h.cmd_args("file.open_folder", arg(&root));
    let probe = job_of(&out, |k| matches!(k, JobKind::GitProbe(_))).expect("`.git` を見る");
    let out = h.done(&probe, JobOutcome::GitProbe(true));
    let disc = job_of(&out, |k| matches!(k, JobKind::GitDiscover(_))).expect("探す");
    let out = h.done(
        &disc,
        JobOutcome::GitRepo(Ok(Some(GitRepo {
            workdir: root.clone(),
            git_dir: root.join(".git"),
            common_dir: root.join(".git"),
        }))),
    );
    git_status(&mut h, &out);
    let out = h.cmd_args("file.open", arg(&path("a.txt")));
    let load = job_of(&out, |k| matches!(k, JobKind::Load { .. })).expect("読み込み");
    h.done(&load, loaded("one\n"));
    h
}

/// 状態を求めるジョブに答える。
fn git_status(h: &mut H, out: &[CoreEffect]) {
    let st = job_of(out, |k| matches!(k, JobKind::GitStatus(_))).expect("状態を求める");
    h.done(
        &st,
        JobOutcome::GitStatus(Ok(GitInfo {
            head: GitHead::Branch("main".into()),
            ahead_behind: Some((0, 0)),
            staged: vec![GitChange {
                path: path("a.txt"),
                kind: GitChangeKind::Modified,
            }],
            unstaged: Vec::new(),
            operation: None,
            conflict_deleted: Default::default(),
            submodules: Vec::new(),
        })),
    );
}

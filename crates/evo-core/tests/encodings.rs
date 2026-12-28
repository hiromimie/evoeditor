//! 文字コードを取り違えないための流れ (04 §4.2、ADR-0099)。

mod common;

use common::*;
use evo_core::encoding::TextEncoding;
use evo_core::jobs::{
    DiffResult, GitCmd, JobKind, JobOutcome, LoadError, LoadRequest, Loaded, ServiceEvent,
};
use evo_core::{CoreEffect, CoreEvent};
use evo_text::Text;
use evo_ui::{Effect, Value};

fn enc(label: &str) -> TextEncoding {
    TextEncoding::from_label(label).unwrap()
}

fn arg(name: &str) -> Value {
    Value::object([("path", Value::from(path(name).to_string_lossy().as_ref()))])
}

fn load_of(out: &[CoreEffect]) -> (evo_core::jobs::JobRequest, LoadRequest) {
    let job = job_of(out, |k| matches!(k, JobKind::Load(_))).expect("読み込み");
    let JobKind::Load(req) = job.kind.clone() else {
        unreachable!()
    };
    (job, req)
}

fn loaded_as(text: &str, encoding: TextEncoding) -> Box<Loaded> {
    let JobOutcome::Loaded(mut l) = loaded(text) else {
        unreachable!()
    };
    l.encoding = encoding;
    l
}

fn notices(out: &[CoreEffect]) -> Vec<evo_ui::Message> {
    out.iter()
        .filter_map(|e| match e {
            CoreEffect::Ui(Effect::Notice(n)) => Some(n.message.clone()),
            _ => None,
        })
        .collect()
}

/// はっきりしないときは、候補を読み方の見本と並べ、選んだもので開く。
#[test]
fn unclear_encoding_offers_candidates_with_samples() {
    let mut h = H::new();
    let out = h.cmd_args("file.open", arg("a.txt"));
    let (job, req) = load_of(&out);
    assert_eq!((req.encoding, req.hint), (None, None));
    h.done(
        &job,
        JobOutcome::LoadFailed(LoadError::ConfirmEncoding(vec![
            (enc("euc-jp"), "氏名".into()),
            (enc("gbk"), "巡叹".into()),
        ])),
    );
    let c = h.core.shell().confirm.expect("確認");
    assert_eq!(c.message.id, "confirm-other-encoding");
    let ids: Vec<_> = c.choices.iter().map(|m| m.0.id.clone()).collect();
    assert_eq!(
        ids,
        [
            "choice-open-encoding",
            "choice-open-encoding",
            "choice-dont-open"
        ]
    );
    let out = h.choose(0);
    let (_, req) = load_of(&out);
    assert_eq!(req.encoding, Some(enc("euc-jp")));
    assert!(req.allow_other_encoding);
}

/// 外で文字コードが変わったら、前のものは手がかりにだけ使い、変わったことを知らせる。
#[test]
fn reload_uses_the_old_encoding_only_as_a_hint() {
    let mut h = H::new();
    let out = h.cmd_args("file.open", arg("a.txt"));
    let (job, _) = load_of(&out);
    h.done(
        &job,
        JobOutcome::Loaded(loaded_as("氏名\n", enc("shift_jis"))),
    );
    let out = h.cmd("file.reload");
    let (job, req) = load_of(&out);
    assert_eq!((req.encoding, req.hint), (None, Some(enc("shift_jis"))));
    let mut l = loaded_as("氏名\n", TextEncoding::Utf8);
    let t = Text::from_str("氏名\n");
    l.reload_changes = Some(evo_core::diff::changeset_from_hunks(
        &t,
        &t,
        &[],
        evo_text::Origin::External,
    ));
    let out = h.done(&job, JobOutcome::Loaded(l));
    assert_eq!(h.doc().encoding, TextEncoding::Utf8);
    assert!(!h.modified());
    assert!(
        notices(&out)
            .iter()
            .any(|m| m.id == "notice-reloaded-encoding")
    );
}

/// 文字コードを変えて保存した後のセッションの復元は、古い文字コードで読まない。
#[test]
fn session_keeps_the_current_encoding_as_a_hint() {
    let mut h = H::new();
    h.cmd_args("file.open", arg("a.txt"));
    let out = h.cmd_args(
        "file.reopen_with_encoding",
        Value::object([("encoding", Value::from("euc-jp"))]),
    );
    let (job, req) = load_of(&out);
    assert_eq!(req.encoding, Some(enc("euc-jp")));
    h.done(&job, JobOutcome::Loaded(loaded_as("氏名\n", enc("euc-jp"))));
    h.cmd_args(
        "file.set_save_encoding",
        Value::object([("encoding", Value::from("utf-8"))]),
    );
    assert_eq!(h.doc().encoding, TextEncoding::Utf8);
    let session = h.core.session_snapshot();

    let mut h = H::new();
    let out = h.send(CoreEvent::Service(ServiceEvent::RestoreSession(
        Box::new(session),
        0,
    )));
    let (_, req) = load_of(&out);
    assert_eq!((req.encoding, req.hint), (None, Some(TextEncoding::Utf8)));
}

/// 開いていないファイルの、ステージした差分から取り消すとき、index の文字コードと BOM で書く。
#[test]
fn unstaging_writes_back_in_the_encoding_of_the_index() {
    let mut h = git_repo();
    h.cmd("file.close");
    h.cmd("git.changes");
    // 案内と見出しの次が、ステージした a.txt
    let at = h.text().find("a.txt").unwrap();
    h.select(&[(at, at)]);
    let out = h.cmd("git.open_change");
    let job = job_of(&out, |k| matches!(k, JobKind::Diff { .. })).expect("差分");
    let (left, right) = (
        Text::from_str("一行\r\n名前\r\n"),
        Text::from_str("一行\r\n氏名\r\n"),
    );
    h.done(
        &job,
        JobOutcome::Diff(Box::new(DiffResult {
            view: evo_core::diff::build_view(&left, &right),
            title: evo_ui::Message::new("notice-diff-summary"),
            left,
            right: Some(right),
            right_encoding: Some((TextEncoding::Utf16Le, true)),
        })),
    );
    // 差分の右 (index の内容) は、改行も index のもの
    let right = h.core.view_state(h.core.active_view()).unwrap().source;
    let right = h.core.document(right.unwrap()).unwrap();
    assert_eq!(right.eol, evo_text::Eol::CrLf);
    h.key(evo_ui::KeyCode::Down, evo_ui::Modifiers::NONE);
    let out = h.cmd("git.unstage_hunk");
    let run = job_of(&out, |k| matches!(k, JobKind::GitRun { .. })).expect("取り消し");
    let JobKind::GitRun { cmd, .. } = run.kind else {
        unreachable!()
    };
    let GitCmd::StageText {
        text,
        encoding,
        bom,
        ..
    } = *cmd
    else {
        panic!("{cmd:?}")
    };
    assert_eq!(text.to_string_lossless(), "一行\r\n名前\r\n");
    assert_eq!((encoding, bom), (TextEncoding::Utf16Le, true));
}

/// 同じ文字が違う番号で書いてあるファイルは、読み取り専用で開き、選べば編集できる (ADR-0103)。
#[test]
fn mixed_codes_open_read_only_until_enabled() {
    let mut h = H::new();
    let out = h.cmd_args("file.open", arg("a.txt"));
    let (job, _) = load_of(&out);
    let mut l = loaded_as("髙\n髙\n", enc("shift_jis"));
    l.mixed_codes = Some("髙\n".len());
    let out = h.done(&job, JobOutcome::Loaded(l));
    let n = notices(&out);
    assert_eq!(n[0].id, "notice-mixed-codes");
    assert_eq!(
        h.doc().read_only,
        Some(evo_core::ReadOnly::MixedCodes { line: 2, column: 1 })
    );
    let out = h.cmd("file.save");
    assert!(job_of(&out, |k| matches!(k, JobKind::Save(_))).is_none());
    let out = h.cmd("file.enable_editing");
    assert_eq!(notices(&out)[0].id, "notice-mixed-codes-enabled");
    assert!(h.doc().is_editable());
}

/// 同じ文字コードを選び直しても、番号の選び方は残る。
#[test]
fn choosing_the_same_encoding_keeps_the_codes() {
    let sjis = enc("shift_jis").with_codes_text("9ad9=eee0");
    let mut h = H::new();
    let out = h.cmd_args("file.open", arg("a.txt"));
    let (job, _) = load_of(&out);
    h.done(&job, JobOutcome::Loaded(loaded_as("髙\n", sjis)));
    let set = |h: &mut H, e: &str| {
        h.cmd_args(
            "file.set_save_encoding",
            Value::object([("encoding", Value::from(e))]),
        );
        h.doc().encoding.codes_text()
    };
    assert_eq!(set(&mut h, "shift_jis"), "9ad9=eee0");
    assert_eq!(set(&mut h, "utf-8"), "");
    assert_eq!(set(&mut h, "shift_jis"), "");
}

/// 表せない文字の後ろに日本語が続いていても、その文字を選ぶ (v0.6.24、ADR-0106)。
#[test]
fn the_next_unencodable_character_is_selected_before_long_japanese() {
    // 選んだ文字の後ろの 64 バイト目が、文字の途中になる並びを含める
    for pad in ["", "x", "xx"] {
        for (bad, len) in [("😀", 4), ("👨\u{200d}👩\u{200d}👧\u{200d}👦", 25)] {
            let mut h = H::new();
            let out = h.cmd_args("file.open", arg("a.txt"));
            let (job, _) = load_of(&out);
            let text = format!("あ{bad}{pad}{}\n", "日本語".repeat(20));
            h.done(&job, JobOutcome::Loaded(loaded_as(&text, enc("shift_jis"))));
            let out = h.cmd("search.next_unencodable");
            let job = job_of(&out, |k| matches!(k, JobKind::FindUnencodable { .. })).expect("探す");
            h.done(&job, JobOutcome::Unencodable(Some("あ".len())));
            let p = h.sel().primary();
            assert_eq!((p.start(), p.end()), (3, 3 + len), "{bad}{pad}");
        }
    }
}

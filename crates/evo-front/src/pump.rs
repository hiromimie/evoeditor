//! 入力を渡して、返ってきた効果を処理する (05 §3、§6.1)。

use evo_ui::{ClipboardRequest, Effect, Event, Host, PasteSource};

/// 続けて渡し直す回数の上限 (クリップボードの読み出しが続いても、描く番が回るように)。
const ROUNDS: usize = 8;

/// 処理した結果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[must_use]
pub struct Pumped {
    /// 終わる
    pub quit: bool,
    /// 描き直しが要る
    pub redraw: bool,
    /// 選ばれた、画面の側の操作 (ID)。順に行う
    pub commands: Vec<String>,
}

/// たまった入力 `pending` を渡し、効果を処理する。読み出したクリップボードの中身は、
/// 続けて貼り付けとして渡す。入力がなくても呼ぶ (ジョブの結果を受け取るため)。
///
/// `clipboard` は書き込みか読み出しを行い、読み出したときだけ中身を返す。
pub fn pump(
    host: &mut dyn Host,
    pending: &mut Vec<Event>,
    mut clipboard: impl FnMut(ClipboardRequest) -> Option<String>,
) -> Pumped {
    let mut out = Pumped::default();
    for _ in 0..ROUNDS {
        for e in host.handle(std::mem::take(pending)) {
            match e {
                Effect::Clipboard(c) => {
                    pending.extend(clipboard(c).map(|text| Event::Paste {
                        text,
                        source: PasteSource::Clipboard,
                    }));
                }
                Effect::Command(id) => out.commands.push(id),
                Effect::Quit => out.quit = true,
                Effect::Redraw(_) => out.redraw = true,
                _ => {}
            }
        }
        if pending.is_empty() {
            break;
        }
    }
    out
}

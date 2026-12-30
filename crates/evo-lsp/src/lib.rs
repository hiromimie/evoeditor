//! evoeditor の言語サーバーとのやり取り (v0.5。04 §11、ADR-0068)。
//!
//! JSON-RPC の枠、位置の変換 (UTF-8 と UTF-16)、`file:` の URI、組み込みの言語サーバーの表、
//! 子プロセスとのつながり、送る中身と届いた中身の変換を置く。どの文書をいつ送るか、
//! 結果をどう見せるかは evo-app と evo-core が決める。tokio は使わない。

pub mod client;
pub mod coding;
pub mod pos;
pub mod protocol;
pub mod rpc;
pub mod servers;
pub mod uri;

pub use client::{Connection, ExitReport, Incoming, ResponseError};
pub use lsp_types::{Position, Range};
pub use pos::PosEncoding;
pub use protocol::{CompletionEntry, Diagnostic, ServerCaps, Severity, SyncKind};

#[cfg(test)]
mod tests;

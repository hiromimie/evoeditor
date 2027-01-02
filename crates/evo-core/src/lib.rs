//! evo-core: 編集の芯。I/O とスレッドを持たない状態機械 (02 §2、05 §2.2)。
//!
//! フロントエンドからの入力とサービスからのイベントを受け、効果を返す。
//! 文字コード (evo-encoding) と行単位の差分 (evo-diff) は、切り出すまでここに置く (02 §1.2)。

mod about;
mod autoclose;
mod blame;
mod brackets;
mod broken;
mod carry;
pub mod charcheck;
mod charlist;
pub mod chars;
mod column;
pub mod commands;
mod complete;
pub use complete::matching_names;
pub mod conflict;
pub mod convert;
mod core;
pub mod diff;
mod diffedit;
mod diffview;
mod dispatch;
mod document;
mod edit;
pub mod editorconfig;
pub mod edits;
pub mod encoding;
mod events;
pub mod extract;
mod field;
mod files;
pub mod filter;
mod find;
mod finder;
pub mod fold;
mod folding;
pub mod follow;
mod ime;
mod indent;
pub use finder::split_goto;
pub mod git;
mod gitcmd;
pub(crate) mod github;
mod gitlog;
mod gitmore;
mod gitops;
mod gitrepo;
mod gitrewrite;
mod gitsparse;
pub mod history;
pub mod jobs;
pub mod keys;
pub mod language;
mod lineops;
mod lists;
mod localhistory;
pub mod locate;
pub(crate) mod lsp;
mod lspcode;
mod lspquery;
mod macros;
pub mod menu;
mod mouse;
mod multicursor;
pub mod names;
mod nav;
mod occurrences;
pub use occurrences::name_range;
pub mod output;
mod palette;
pub mod paths;
mod picks;
mod project;
mod query;
mod recent;
mod reload;
pub use reload::Reloaded;
mod render;
pub mod sanitize;
mod scroll;
pub mod search;
pub mod session;
pub mod settings;
mod signature;
pub mod snippet;
mod snippets;
mod stdin;
pub use trust::{is_trusted, set_trusted};
mod symbols;
pub(crate) mod syntax;
mod table;
mod tabs;
pub mod tasks;
pub mod themes;
mod tidy;
mod tree;
mod trust;
mod ui;
mod update;
pub mod words;
mod workspace;

pub use crate::core::{CellLayout, Core, CoreEffect, CoreEvent, Env, LayoutQuery};
pub use document::{DocState, Document, ReadOnly, View};
pub use files::LONG_LINE_BYTES;
pub use lspquery::PrefixMatcher;
pub use query::{DocumentInfo, Query, QueryResult};
pub use render::line_col;

/// 上限を超えたファイルの大きさ (UTF-8 にした後。ADR-0033。M1 で見直す)。
pub const LARGE_FILE_BYTES: usize = 10 * 1024 * 1024;

/// フォルダごとの設定を置くフォルダの名前 (06 §6.5)。
pub const WORKSPACE_DIR: &str = ".evoeditor";

/// 定型文のファイルの名前 (設定の場所と、フォルダごとの設定の中。04 §2.7)。
pub const SNIPPETS_FILE: &str = "snippets.toml";

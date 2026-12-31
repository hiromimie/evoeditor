//! evoeditor のテキスト: ロープ、位置、書記素、変更セット、選択 (04 §1)。
//!
//! 本文は ropey のロープを [`Text`] で包み、ropey の型を外に出さない。
//! 位置はすべて UTF-8 のバイト位置で表す (04 §1.2)。改行は CR、LF、CRLF だけで、
//! 正規化しない (04 §1.1)。
//!
//! evo-layout を切り出すまでは、折り返しと表示桁の計算を [`layout`] に置く (02 §1.2)。

mod change;
pub mod colcache;
mod eol;
mod grapheme;
pub mod layout;
mod reader;
mod selection;
pub mod table;
mod text;
pub mod wrap;

pub use change::{Assoc, ChangeSet, ChangeSetBuilder, Edit, Op, Origin, PosMapper};
pub use eol::{Eol, EolCounts};
pub use grapheme::{
    WordClass, first_grapheme, grapheme_indices, graphemes, is_grapheme_boundary,
    next_grapheme_boundary, next_word_boundary, prev_grapheme_boundary, prev_word_boundary,
    word_class,
};
pub use reader::{LineSpan, Reader};
pub use selection::{Range, Selection};
pub use text::{Chunks, LineToken, Text, TextBuilder};

//! evo-front: 端末にも GUI にも要る、画面の決まり (02 §1.1、05 §2.20、ADR-0114)。
//!
//! 描かず、端末にもフォントにも触れない。長さは計測の単位で受け取るので、桁でも画素でも使える。
//! フロントエンドは、入力を集めて [`pump`] で渡し、[`Fit::frame`] で受け取ったものを描く。

#![warn(missing_docs)]

mod frame;
mod place;
mod pump;
mod scroll;
mod split;
mod text;

pub use frame::{Fit, Frame, PaneSize, Sizes};
pub use place::{caret_column, column_of, pos_at};
pub use pump::{Pumped, pump};
pub use scroll::{SmoothScroll, Thumb, Track};
pub use split::{Boundary, Gaps, Rect, Splits, split};
pub use text::{StatusPart, StatusText, status_text, tab_title, tab_window};

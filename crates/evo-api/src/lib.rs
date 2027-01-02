//! 別の画面の実行ファイルや拡張が使ってよい、公開側のクレートの窓口 (02 §5、ADR-0045、ADR-0116)。
//!
//! 再公開だけで、処理は持たない。ここにないものは、いつでも形が変わる。
//!
//! 画面を作る側は [`front`] だけを使い、実行ファイルの組み立てに [`app`] を使う。

/// 画面を作る側が使うもの。
pub mod front {
    /// 境界の型と、画面が使う `Host`。
    pub use evo_ui as ui;

    /// 画面に共通の部品: 効果の処理、区画の置き方、スクロール、位置の変換、状態表示の文。
    pub use evo_front as parts;

    /// 文言の翻訳。
    pub use evo_i18n as i18n;

    /// 画面の側が自分で行う操作の登録 (`App` に渡す。名前は文言の翻訳に足す)。
    pub mod commands {
        pub use evo_app::{Context, FrontCommand, MenuGroupId, MenuPlace};
    }

    /// 設定の項目の一覧。画面から1項目ずつ変えるためのもの (`App::settings_state`、`App::change_setting`)。
    pub mod settings {
        pub use evo_app::{SettingItem, SettingKind, SettingStart, SettingsState};
    }

    /// テーマ。
    pub use evo_theme as theme;

    /// OS の窓口。
    pub use evo_platform as platform;

    /// 文字の幅の測り方。端末のセルの幅は `CellMeasure`、フォントなら `Measure` を自分で実装する。
    pub mod layout {
        pub use evo_app::{CellLayout, LayoutQuery};
        pub use evo_text::layout::{CellMeasure, Measure};
    }
}

/// 実行ファイルの組み立てに使うもの。
///
/// 順序は、[`cli::launch`](app::cli::launch) で引数を読み、
/// [`Startup`](app::startup::Startup) で設定を読んで [`App`](app::App) を作り、画面に渡す。
pub mod app {
    pub use evo_app::{
        AmbiguousWidth, App, AppOptions, BUILTIN_THEMES, CLOSE_WAIT, Clock, LayoutFactory, Product,
        Settings, TextEncoding, UiLanguage, sanitize,
    };
    pub use evo_app::{about, cli, look, startup};
}

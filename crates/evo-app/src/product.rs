//! 製品の情報 (ADR-0109)。実行ファイルが起動時に渡し、公開側のクレートには値を書かない。

/// 製品の情報。
///
/// どの項目も必ず書かせる。項目を足したときに、書き忘れた実行ファイルが、ほかの製品の値で
/// 動かないようにするため (ADR-0109)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Product {
    /// 名前。配布物と実行ファイルの名前、パッケージの印の置き場所、名乗りに使う
    pub name: &'static str,
    /// 版 (`0.6.27`)
    pub version: &'static str,
    /// 製品のページ (通信の名乗りに入れる)
    pub homepage: &'static str,
    /// 最新のリリースを調べる URL。応答は GitHub の Releases の API の形 (06 §6.9)
    pub latest_url: &'static str,
    /// リリースの一覧のページ
    pub releases_page: &'static str,
    /// `SHA256SUMS` の署名を確かめる公開鍵 (minisign の形)。`None` なら更新を断る
    pub public_key: Option<&'static str>,
    /// GitHub の OAuth アプリのクライアント ID (06 §6.10)
    pub github_client_id: &'static str,
    /// GitHub のトークンの、資格情報ストアでの名前
    pub github_secret: &'static str,
    /// 資格情報ストアに置けなかったとき、git に渡すトークンの環境変数
    pub github_token_env: &'static str,
}

impl Product {
    /// HTTP の名乗り。
    pub(crate) fn user_agent(&self) -> String {
        format!("{}/{} (+{})", self.name, self.version, self.homepage)
    }

    /// 試験用の値。通信する先は、どこにもつながらない名前にする。
    #[doc(hidden)]
    pub const fn for_test() -> Self {
        Self {
            name: "evoeditor",
            version: env!("CARGO_PKG_VERSION"),
            homepage: "https://example.invalid/evoeditor",
            latest_url: "https://example.invalid/latest",
            releases_page: "https://example.invalid/releases",
            public_key: None,
            github_client_id: "test-client",
            github_secret: "evoeditor:github.com",
            github_token_env: "EVOEDITOR_GITHUB_TOKEN",
        }
    }
}

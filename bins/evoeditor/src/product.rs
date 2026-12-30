//! 無償版の製品の情報 (ADR-0109)。公開側のほかのクレートには、これらの値を書かない。

use evo_app::Product;

/// 無償版 evoeditor。
pub(crate) const PRODUCT: Product = Product {
    name: "evoeditor",
    version: env!("CARGO_PKG_VERSION"),
    homepage: "https://github.com/hiromimie/evoeditor",
    latest_url: "https://api.github.com/repos/hiromimie/evoeditor/releases/latest",
    releases_page: "https://github.com/hiromimie/evoeditor/releases",
    // 秘密鍵は作者の PC だけに置く (06 §6.9)。鍵 ID は 467FBD94B197EF9B
    public_key: Some("RWSb75exlL1/RgN9JB8RW3WkLsa/DKC3f7o4O5m8Ij8ygdsqttbSfBiw"),
    // hiromimie が登録した OAuth アプリ。device flow は秘密を使わない (06 §6.10)
    github_client_id: "Ov23liPN5jq7ipSRXhDa",
    github_secret: "evoeditor:github.com",
    github_token_env: "EVOEDITOR_GITHUB_TOKEN",
};

#[cfg(test)]
mod tests {
    use super::*;
    use evo_app::update::{UpdateError, verify_signature};

    /// 値が変わると、前の版からの更新と、保存したサインインが使えなくなる。仕様書に書いた値と
    /// 同じことを確かめる (06 §6.9、§6.10)。
    #[test]
    fn values_are_the_documented_ones() {
        let docs = include_str!("../../../docs/06-platform.md");
        let security = include_str!("../../../SECURITY.md");
        for v in [
            PRODUCT.latest_url,
            PRODUCT.github_client_id,
            PRODUCT.github_secret,
            PRODUCT.github_token_env,
        ] {
            assert!(docs.contains(&format!("`{v}`")), "{v}");
        }
        assert!(security.contains(PRODUCT.public_key.unwrap()));
        assert_eq!(PRODUCT.name, env!("CARGO_PKG_NAME"));
        assert_eq!(PRODUCT.homepage, env!("CARGO_PKG_REPOSITORY"));
        assert_eq!(
            PRODUCT.releases_page,
            format!("{}/releases", PRODUCT.homepage)
        );
    }

    #[test]
    fn public_key_is_readable() {
        // 鍵が読めなければ NotSigned、読めれば署名の誤りになる
        assert_eq!(
            verify_signature(PRODUCT.public_key.unwrap(), b"", b""),
            Err(UpdateError::BadSignature)
        );
    }
}

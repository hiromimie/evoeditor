//! HTTP の窓口 (v0.5。06 §6.8、ADR-0071)。
//!
//! GitHub の API、サインイン、更新の確認が使う。ほかのクレートは [`HttpClient`] だけを使い、
//! 試験では偽物に差し替える。ルート証明書は OS の証明書ストア (rustls-platform-verifier)、
//! 暗号は ring を使う。プロキシは環境変数 (`HTTPS_PROXY`、`NO_PROXY`) に従う。
//! 通信は、利用者がコマンドを選んだとき (または設定で有効にしたとき) だけ行う (NFR-301)。

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// 応答。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// 状態のコード
    pub status: u16,
    /// 本体
    pub body: Vec<u8>,
}

/// 本体として受け取る最大の大きさ (`get` と `post_form`。落とすときは別)。
pub const BODY_MAX: u64 = 4 * 1024 * 1024;

/// HTTP の窓口。
pub trait HttpClient: Send + Sync {
    /// GET する。本体は [`BODY_MAX`] まで。
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> io::Result<HttpResponse>;
    /// フォームを POST する (`application/x-www-form-urlencoded`)。本体は [`BODY_MAX`] まで。
    fn post_form(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        form: &[(&str, &str)],
    ) -> io::Result<HttpResponse>;
    /// 落として `out` に書く。`progress` に (済んだ量, 全体の量) を渡す。`cancel` が立ったら止める。
    /// 返すのは状態のコード (200 でなければ何も書かない)。
    fn download(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64, Option<u64>),
        cancel: &AtomicBool,
    ) -> io::Result<u16>;
}

/// ureq で作る窓口。
#[derive(Debug)]
pub struct UreqClient {
    agent: ureq::Agent,
    user_agent: String,
}

/// フォームの値を `application/x-www-form-urlencoded` の形にする。
pub fn form_encode(form: &[(&str, &str)]) -> String {
    fn enc(s: &str) -> String {
        let mut o = String::new();
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    o.push(b as char)
                }
                b' ' => o.push('+'),
                _ => o.push_str(&format!("%{b:02X}")),
            }
        }
        o
    }
    form.iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn to_io(e: ureq::Error) -> io::Error {
    match e {
        ureq::Error::Io(e) => e,
        ureq::Error::Timeout(_) => io::Error::new(io::ErrorKind::TimedOut, e.to_string()),
        other => io::Error::other(other.to_string()),
    }
}

impl UreqClient {
    /// 作る。`user_agent` は `evoeditor/<版>` の形で渡す。
    pub fn new(user_agent: &str) -> Self {
        // 暗号の実装を ring に決める (2回目からは何もしない)。aws-lc-rs は C のビルドが要るので
        // 使わない (ADR-0071)。ring の提供者は耐量子の鍵交換を持たないことで非推奨の印が付いている
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            // 転送された先も含めて、https でなければ断る
            .https_only(true)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .user_agent(user_agent)
            .build()
            .into();
        Self {
            agent,
            user_agent: user_agent.to_string(),
        }
    }

    fn read_body(resp: ureq::http::Response<ureq::Body>) -> io::Result<HttpResponse> {
        let status = resp.status().as_u16();
        let mut body = Vec::new();
        resp.into_body()
            .into_reader()
            .take(BODY_MAX)
            .read_to_end(&mut body)?;
        Ok(HttpResponse { status, body })
    }
}

impl HttpClient for UreqClient {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> io::Result<HttpResponse> {
        let mut req = self.agent.get(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        Self::read_body(req.call().map_err(to_io)?)
    }

    fn post_form(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        form: &[(&str, &str)],
    ) -> io::Result<HttpResponse> {
        let mut req = self
            .agent
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        Self::read_body(req.send(form_encode(form)).map_err(to_io)?)
    }

    fn download(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64, Option<u64>),
        cancel: &AtomicBool,
    ) -> io::Result<u16> {
        let mut req = self.agent.get(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.call().map_err(to_io)?;
        let status = resp.status().as_u16();
        if status != 200 {
            return Ok(status);
        }
        let total = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        let mut r = resp.into_body().into_reader();
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            done += n as u64;
            progress(done, total);
        }
        Ok(status)
    }
}

impl UreqClient {
    /// User-Agent。
    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_is_encoded() {
        assert_eq!(
            form_encode(&[
                ("client_id", "abc"),
                ("scope", "repo read:user"),
                ("x", "a&b=c")
            ]),
            "client_id=abc&scope=repo+read%3Auser&x=a%26b%3Dc"
        );
    }

    /// 本物の GitHub に通信する (手で `--ignored` を付けて動かす。CI では動かさない)。
    #[test]
    #[ignore]
    fn real_github_api() {
        let c = UreqClient::new("evoeditor/test");
        let r = c
            .get(
                "https://api.github.com/repos/hiromimie/evoeditor/releases/latest",
                &[("Accept", "application/vnd.github+json")],
            )
            .expect("通信できる");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    }

    #[test]
    fn client_can_be_built() {
        let c = UreqClient::new("evoeditor/test");
        assert_eq!(c.user_agent(), "evoeditor/test");
    }
}

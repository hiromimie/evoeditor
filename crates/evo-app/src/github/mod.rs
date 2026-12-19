//! GitHub へのサインイン (v0.5。06 §6.10、ADR-0071)。
//!
//! OAuth の device flow でトークンを受け取り、OS の資格情報ストアに置く。
//! トークンは git の資格情報の仕組みの最後の候補として渡す (`--git-credential`)。

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use evo_core::jobs::{GithubAccount, GithubCode};
use evo_platform::{HttpClient, SecretStore, UreqClient};
use evo_ui::Message;
use serde_json::Value;

#[cfg(test)]
mod tests;

/// GitHub の OAuth アプリのクライアント ID (hiromimie が登録。device flow は秘密を使わない)。
pub const CLIENT_ID: &str = "Ov23liPN5jq7ipSRXhDa";

/// 資格情報ストアでの名前 (06 §6.10)。
pub const SECRET_NAME: &str = "evoeditor:github.com";

/// 資格情報ストアに置けなかったとき、git に渡すトークンの環境変数。
pub const TOKEN_ENV: &str = "EVOEDITOR_GITHUB_TOKEN";

/// 求める権限 (非公開のリポジトリへの push に要る)。
const SCOPE: &str = "repo";

const DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const USER_URL: &str = "https://api.github.com/user";
const DEVICE_PAGE: &str = "https://github.com/login/device";

/// 置くもの。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Saved {
    login: String,
    token: String,
    stored: bool,
}

impl Saved {
    fn to_json(&self) -> String {
        serde_json::json!({ "login": self.login, "token": self.token }).to_string()
    }

    fn from_json(s: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(s).ok()?;
        Some(Self {
            login: v.get("login")?.as_str()?.to_string(),
            token: v.get("token")?.as_str()?.to_string(),
            stored: true,
        })
    }

    fn account(&self) -> GithubAccount {
        GithubAccount {
            login: self.login.clone(),
            stored: self.stored,
        }
    }
}

/// サインインのジョブに渡すもの。
pub struct GithubService {
    http: OnceLock<Arc<dyn HttpClient>>,
    store: Arc<dyn SecretStore>,
    /// この起動の間に持つもの (保存できなかったときも)
    session: Mutex<Option<Saved>>,
    /// 資格情報の仕組みとして git から呼ばせる実行ファイル
    exe: Option<PathBuf>,
    /// 問い合わせの間隔の単位 (試験では短くする)
    tick: Duration,
}

impl std::fmt::Debug for GithubService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GithubService")
            .field("exe", &self.exe)
            .finish()
    }
}

/// サインインの失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    Network(String),
    BadResponse(String),
    Expired,
    Denied,
    Cancelled,
}

fn message(f: &Failure) -> Message {
    let reason = |s: &str| evo_core::sanitize::sanitize(s);
    match f {
        Failure::Network(s) => Message::new("notice-github-network").arg("reason", reason(s)),
        Failure::BadResponse(s) => {
            Message::new("notice-github-bad-response").arg("reason", reason(s))
        }
        Failure::Expired => Message::new("notice-github-expired"),
        Failure::Denied => Message::new("notice-github-denied"),
        Failure::Cancelled => Message::new("notice-github-cancelled"),
    }
}

fn json(body: &[u8]) -> Result<Value, Failure> {
    serde_json::from_slice(body).map_err(|e| Failure::BadResponse(e.to_string()))
}

fn field<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

impl GithubService {
    /// 作る。`exe` は git に資格情報の仕組みとして呼ばせる実行ファイル。
    pub fn new(store: Arc<dyn SecretStore>, exe: Option<PathBuf>) -> Self {
        Self {
            http: OnceLock::new(),
            store,
            session: Mutex::new(None),
            exe,
            tick: Duration::from_secs(1),
        }
    }

    /// 試験用: HTTP の窓口と、問い合わせの間隔の単位を決める。
    #[doc(hidden)]
    pub fn for_test(
        http: Arc<dyn HttpClient>,
        store: Arc<dyn SecretStore>,
        exe: Option<PathBuf>,
        tick: Duration,
    ) -> Self {
        let s = Self {
            tick,
            ..Self::new(store, exe)
        };
        let _ = s.http.set(http);
        s
    }

    fn http(&self) -> &dyn HttpClient {
        self.http
            .get_or_init(|| {
                Arc::new(UreqClient::new(&format!(
                    "evoeditor/{} (+https://github.com/hiromimie/evoeditor)",
                    env!("CARGO_PKG_VERSION")
                )))
            })
            .as_ref()
    }

    /// サインインする (device flow)。コードが届いたら `on_code` に渡す。
    pub fn sign_in(
        &self,
        on_code: &mut dyn FnMut(GithubCode),
        cancel: &AtomicBool,
    ) -> Result<GithubAccount, Message> {
        let saved = self.device_flow(on_code, cancel).map_err(|f| message(&f))?;
        let mut saved = saved;
        match self.store.set(SECRET_NAME, &saved.to_json()) {
            Ok(()) => saved.stored = true,
            Err(e) => {
                log::info!("GitHub のトークンを資格情報ストアに置けない: {e}");
                saved.stored = false;
            }
        }
        let account = saved.account();
        *self.session.lock().expect("サインイン") = Some(saved);
        Ok(account)
    }

    fn device_flow(
        &self,
        on_code: &mut dyn FnMut(GithubCode),
        cancel: &AtomicBool,
    ) -> Result<Saved, Failure> {
        let accept = [("Accept", "application/json")];
        let r = self
            .http()
            .post_form(
                DEVICE_CODE_URL,
                &accept,
                &[("client_id", CLIENT_ID), ("scope", SCOPE)],
            )
            .map_err(|e| Failure::Network(e.to_string()))?;
        if r.status != 200 {
            return Err(Failure::BadResponse(format!("HTTP {}", r.status)));
        }
        let v = json(&r.body)?;
        let (Some(device_code), Some(user_code)) =
            (field(&v, "device_code"), field(&v, "user_code"))
        else {
            return Err(Failure::BadResponse("device_code".into()));
        };
        // 示すのは決まったページだけ (応答の URL は使わない)
        let expires = v.get("expires_in").and_then(Value::as_u64).unwrap_or(900);
        let mut interval = v
            .get("interval")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .max(1);
        on_code(GithubCode {
            user_code: user_code.to_string(),
            uri: DEVICE_PAGE.to_string(),
        });
        let deadline = Instant::now() + self.tick * u32::try_from(expires).unwrap_or(900);
        let token = loop {
            self.wait(interval, cancel)?;
            if Instant::now() > deadline {
                return Err(Failure::Expired);
            }
            let r = self
                .http()
                .post_form(
                    TOKEN_URL,
                    &accept,
                    &[
                        ("client_id", CLIENT_ID),
                        ("device_code", device_code),
                        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ],
                )
                .map_err(|e| Failure::Network(e.to_string()))?;
            if r.status != 200 {
                return Err(Failure::BadResponse(format!("HTTP {}", r.status)));
            }
            let v = json(&r.body)?;
            if let Some(t) = field(&v, "access_token") {
                break t.to_string();
            }
            match field(&v, "error") {
                Some("authorization_pending") => {}
                Some("slow_down") => {
                    interval = v
                        .get("interval")
                        .and_then(Value::as_u64)
                        .unwrap_or(interval + 5);
                }
                Some("expired_token") => return Err(Failure::Expired),
                Some("access_denied") => return Err(Failure::Denied),
                Some(other) => return Err(Failure::BadResponse(other.to_string())),
                None => return Err(Failure::BadResponse("no token".into())),
            }
        };
        let login = self.login(&token)?;
        Ok(Saved {
            login,
            token,
            stored: false,
        })
    }

    /// `secs` 単位だけ待つ。途中でやめられたら止める。
    fn wait(&self, secs: u64, cancel: &AtomicBool) -> Result<(), Failure> {
        let total = self.tick * u32::try_from(secs).unwrap_or(5);
        let step = Duration::from_millis(100).min(total.max(Duration::from_millis(1)));
        let start = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::Cancelled);
            }
            let spent = start.elapsed();
            if spent >= total {
                return Ok(());
            }
            std::thread::sleep(step.min(total - spent));
        }
    }

    fn login(&self, token: &str) -> Result<String, Failure> {
        let auth = format!("Bearer {token}");
        let r = self
            .http()
            .get(
                USER_URL,
                &[
                    ("Accept", "application/vnd.github+json"),
                    ("Authorization", &auth),
                    ("X-GitHub-Api-Version", "2022-11-28"),
                ],
            )
            .map_err(|e| Failure::Network(e.to_string()))?;
        if r.status != 200 {
            return Err(Failure::BadResponse(format!("HTTP {}", r.status)));
        }
        let v = json(&r.body)?;
        field(&v, "login")
            .map(str::to_string)
            .ok_or_else(|| Failure::BadResponse("login".into()))
    }

    /// 今のサインイン (この起動で持つもの、なければ資格情報ストア)。
    fn current(&self) -> Result<Option<Saved>, io::Error> {
        if let Some(s) = self.session.lock().expect("サインイン").clone() {
            return Ok(Some(s));
        }
        match self.store.get(SECRET_NAME) {
            Ok(v) => Ok(v.as_deref().and_then(Saved::from_json)),
            Err(e) if e.kind() == io::ErrorKind::Unsupported => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// `github.status`。保存したものを読むだけで、通信しない。
    pub fn status(&self) -> Result<Option<GithubAccount>, Message> {
        self.current().map(|s| s.map(|s| s.account())).map_err(|e| {
            Message::new("notice-github-store-failed")
                .arg("reason", evo_core::sanitize::sanitize(&e.to_string()))
        })
    }

    /// `github.sign_out`。資格情報ストアから消す。
    pub fn sign_out(&self) -> Result<Option<GithubAccount>, Message> {
        *self.session.lock().expect("サインイン") = None;
        match self.store.delete(SECRET_NAME) {
            Ok(()) => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::Unsupported => Ok(None),
            Err(e) => Err(Message::new("notice-github-store-failed")
                .arg("reason", evo_core::sanitize::sanitize(&e.to_string()))),
        }
    }

    /// fetch と push で git に足すもの (06 §6.10)。サインインしていなければ何も足さない。
    pub fn git_auth(&self) -> evo_vcs::RemoteAuth {
        let (Some(exe), Ok(Some(saved))) = (&self.exe, self.current()) else {
            return evo_vcs::RemoteAuth::default();
        };
        let mut auth = evo_vcs::RemoteAuth {
            config: vec![format!("credential.helper={}", helper_command(exe))],
            env: Vec::new(),
        };
        if !saved.stored {
            // 資格情報ストアに置けなかったときは、呼ばれた evoeditor に環境変数で渡す
            auth.env.push((TOKEN_ENV.to_string(), saved.token));
        }
        auth
    }
}

/// `credential.helper` の値。git は `!` で始まる値をシェルで動かす。
pub fn helper_command(exe: &Path) -> String {
    let p = exe.to_string_lossy();
    // Windows の git のシェルにも通るよう、区切りを `/` にする
    let p = if cfg!(windows) {
        p.replace('\\', "/")
    } else {
        p.into_owned()
    };
    format!("!'{}' --git-credential", p.replace('\'', r"'\''"))
}

/// `evoeditor --git-credential <操作>` (06 §6.10)。
/// `get` で github.com の HTTPS のときだけトークンを返す。`store` と `erase` は何もしない。
pub fn credential_helper(
    op: &str,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    env_token: Option<String>,
    store: &dyn SecretStore,
) -> io::Result<()> {
    let mut protocol = String::new();
    let mut host = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once('=') {
            match k {
                "protocol" => protocol = v.to_string(),
                "host" => host = v.to_string(),
                _ => {}
            }
        }
    }
    if op != "get" || protocol != "https" || !host.eq_ignore_ascii_case("github.com") {
        return Ok(());
    }
    let token = match env_token.filter(|t| !t.is_empty()) {
        Some(t) => Some(t),
        None => store
            .get(SECRET_NAME)
            .ok()
            .flatten()
            .as_deref()
            .and_then(Saved::from_json)
            .map(|s| s.token),
    };
    if let Some(t) = token {
        writeln!(out, "username=x-access-token")?;
        writeln!(out, "password={t}")?;
    }
    Ok(())
}

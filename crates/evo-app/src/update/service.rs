//! 更新のジョブに渡すもの (v0.5。06 §6.9)。
//!
//! HTTP の窓口は最初に使うときに作る (起動の時間に響かないように)。試験では偽の窓口を渡す。

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use evo_core::jobs::UpdateFound;
use evo_platform::{HttpClient, UreqClient};
use evo_ui::Message;

use super::{PackageKind, Release, UpdateError, check, install, setup};
use crate::Product;

/// 起動のときの確認の間隔 (06 §6.9)。
const AUTO_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// 更新のジョブに渡すもの。
pub struct UpdateService {
    product: Product,
    http: OnceLock<Arc<dyn HttpClient>>,
    exe: Option<PathBuf>,
    state: PathBuf,
    key: Option<String>,
    current: String,
    last: Mutex<Option<Release>>,
    run_setup: setup::Runner,
}

impl std::fmt::Debug for UpdateService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateService")
            .field("exe", &self.exe)
            .field("state", &self.state)
            .finish()
    }
}

impl UpdateService {
    /// 作る。`exe` は入れ替える実行ファイル、`state` は前に調べた時刻を書くファイル。
    pub fn new(product: Product, exe: Option<PathBuf>, state: PathBuf) -> Self {
        Self {
            product,
            http: OnceLock::new(),
            exe,
            state,
            key: product.public_key.map(str::to_string),
            current: product.version.to_string(),
            last: Mutex::new(None),
            run_setup: evo_platform::run_setup,
        }
    }

    /// 試験用: HTTP の窓口、署名の鍵、今の版を決める。
    #[doc(hidden)]
    pub fn for_test(
        product: Product,
        http: Arc<dyn HttpClient>,
        exe: Option<PathBuf>,
        state: PathBuf,
        key: Option<String>,
        current: &str,
    ) -> Self {
        let s = Self {
            key,
            current: current.to_string(),
            ..Self::new(product, exe, state)
        };
        let _ = s.http.set(http);
        s
    }

    /// 試験用: インストーラーを動かすものを決める。
    #[cfg(all(test, windows))]
    pub(super) fn with_setup_runner(mut self, run: setup::Runner) -> Self {
        self.run_setup = run;
        self
    }

    fn http(&self) -> &dyn HttpClient {
        self.http
            .get_or_init(|| Arc::new(UreqClient::new(&self.product.user_agent())))
            .as_ref()
    }

    /// 起動のときの確認を今するか。するなら時刻を書く。
    fn due(&self, now: SystemTime) -> bool {
        let now_s = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let last = std::fs::read_to_string(&self.state)
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok());
        if let Some(t) = last
            && t <= now_s
            && now_s - t < AUTO_INTERVAL.as_secs()
        {
            return false;
        }
        if let Some(dir) = self.state.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.state, now_s.to_string());
        true
    }

    fn latest(&self) -> Result<Option<Release>, Message> {
        check(self.http(), &self.product, &self.current)
            .map_err(|e| message(&e, self.product.releases_page))
    }

    /// 新しい版があるかを調べる (`app.check_update`)。
    pub fn run_check(&self, auto: bool, now: SystemTime) -> Result<Option<UpdateFound>, Message> {
        if auto && !self.due(now) {
            return Ok(None);
        }
        let found = self.latest()?;
        let package = self
            .exe
            .as_deref()
            .and_then(|e| PackageKind::of(e, self.product.name));
        let out = found.as_ref().map(|r| UpdateFound {
            tag: r.tag.clone(),
            notes: r.notes.clone(),
            page: r.page.clone(),
            package_command: package.map(|k| k.command(self.product.name, r.version)),
        });
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = found;
        Ok(out)
    }

    /// 調べた版に更新する。
    pub fn run_install(
        &self,
        tag: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
        cancel: &AtomicBool,
    ) -> Result<String, Message> {
        let Some(exe) = &self.exe else {
            return Err(Message::new("notice-update-no-exe"));
        };
        let mut rel = self
            .last
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .filter(|r| r.tag == tag);
        if rel.is_none() {
            rel = self.latest()?;
        }
        let rel = match rel {
            Some(r) if r.tag == tag => r,
            _ => return Err(Message::new("notice-update-gone").arg("version", tag.to_string())),
        };
        let key = self.key.as_deref();
        if setup::installed(exe) {
            // PC ごとの場所の下に落とす (06 §6.1)
            let dir = self.state.with_file_name("update");
            let run = self.run_setup;
            setup::install(self.http(), &rel, exe, &dir, key, run, progress, cancel)
        } else {
            install(self.http(), &self.product, &rel, exe, key, progress, cancel)
        }
        .map_err(|e| message(&e, &rel.page))?;
        Ok(rel.tag)
    }
}

/// 失敗を知らせの文言にする。`page` は書けないときに示すページ。
pub fn message(e: &UpdateError, page: &str) -> Message {
    let reason = |s: &str| evo_core::sanitize::sanitize(s);
    match e {
        UpdateError::Network(s) => Message::new("notice-update-network").arg("reason", reason(s)),
        UpdateError::BadResponse(s) => {
            Message::new("notice-update-bad-response").arg("reason", reason(s))
        }
        UpdateError::NoAsset => Message::new("notice-update-no-asset"),
        UpdateError::NotSigned => Message::new("notice-update-not-signed"),
        UpdateError::BadSignature => Message::new("notice-update-bad-signature"),
        UpdateError::BadHash => Message::new("notice-update-bad-hash"),
        UpdateError::BadArchive(s) => {
            Message::new("notice-update-bad-archive").arg("reason", reason(s))
        }
        UpdateError::NotWritable(p) => Message::new("notice-update-not-writable")
            .arg("path", reason(&p.to_string_lossy()))
            .arg("url", page.to_string()),
        UpdateError::Packaged(c) => Message::new("notice-update-packaged")
            .arg("command", reason(c))
            .arg("url", page.to_string()),
        UpdateError::Replace(s) => {
            Message::new("notice-update-replace-failed").arg("reason", reason(s))
        }
        UpdateError::Cancelled => Message::new("notice-update-cancelled"),
    }
}

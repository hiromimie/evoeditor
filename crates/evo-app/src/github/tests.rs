use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::AtomicBool;

use evo_platform::{HttpResponse, MemorySecretStore};

use super::*;

/// 送ったもの (URL、ヘッダー、フォーム)。
type Sent = (String, Vec<(String, String)>, Vec<(String, String)>);

/// 決めた順に答える偽の HTTP の窓口。送られたものを覚える。
#[derive(Default)]
struct ScriptedHttp {
    answers: Mutex<VecDeque<(String, u16, String)>>,
    sent: Mutex<Vec<Sent>>,
}

impl ScriptedHttp {
    fn answer(self, url: &str, status: u16, body: &str) -> Self {
        self.answers
            .lock()
            .unwrap()
            .push_back((url.to_string(), status, body.to_string()));
        self
    }

    fn next(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        form: &[(&str, &str)],
    ) -> io::Result<HttpResponse> {
        let own = |v: &[(&str, &str)]| {
            v.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect::<Vec<_>>()
        };
        self.sent
            .lock()
            .unwrap()
            .push((url.to_string(), own(headers), own(form)));
        let (u, status, body) = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("答えが足りない");
        assert_eq!(u, url);
        Ok(HttpResponse {
            status,
            body: body.into_bytes(),
        })
    }
}

impl HttpClient for ScriptedHttp {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> io::Result<HttpResponse> {
        self.next(url, headers, &[])
    }

    fn post_form(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        form: &[(&str, &str)],
    ) -> io::Result<HttpResponse> {
        self.next(url, headers, form)
    }

    fn download(
        &self,
        _: &str,
        _: &[(&str, &str)],
        _: &mut dyn Write,
        _: &mut dyn FnMut(u64, Option<u64>),
        _: &AtomicBool,
    ) -> io::Result<u16> {
        Ok(404)
    }
}

const CODE: &str = r#"{"device_code":"dev1","user_code":"ABCD-1234","verification_uri":"https://example.com/elsewhere","expires_in":900,"interval":5}"#;

fn service(http: ScriptedHttp, store: Arc<dyn SecretStore>) -> (Arc<ScriptedHttp>, GithubService) {
    let http = Arc::new(http);
    let s = GithubService::for_test(
        http.clone(),
        store,
        Some(PathBuf::from("/opt/evo/evoeditor")),
        Duration::from_millis(1),
    );
    (http, s)
}

#[test]
fn signs_in_with_the_device_flow_and_stores_the_token() {
    let store = Arc::new(MemorySecretStore::default());
    let (http, s) = service(
        ScriptedHttp::default()
            .answer(DEVICE_CODE_URL, 200, CODE)
            .answer(TOKEN_URL, 200, r#"{"error":"authorization_pending"}"#)
            .answer(TOKEN_URL, 200, r#"{"error":"slow_down","interval":10}"#)
            .answer(
                TOKEN_URL,
                200,
                r#"{"access_token":"gho_x","token_type":"bearer"}"#,
            )
            .answer(USER_URL, 200, r#"{"login":"octo"}"#),
        store.clone(),
    );
    assert_eq!(s.status().unwrap(), None);
    assert!(s.git_auth().config.is_empty());
    let mut codes = Vec::new();
    let a = s
        .sign_in(&mut |c| codes.push(c), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(
        a,
        GithubAccount {
            login: "octo".into(),
            stored: true
        }
    );
    // 示すのは決まったページ (応答の URL は使わない)
    assert_eq!(
        codes,
        vec![GithubCode {
            user_code: "ABCD-1234".into(),
            uri: "https://github.com/login/device".into()
        }]
    );
    let sent = http.sent.lock().unwrap().clone();
    assert!(
        sent[0]
            .2
            .contains(&("client_id".into(), CLIENT_ID.to_string()))
    );
    assert!(sent[0].2.contains(&("scope".into(), "repo".into())));
    assert!(
        sent[4]
            .1
            .contains(&("Authorization".into(), "Bearer gho_x".into()))
    );
    let saved = store.get(SECRET_NAME).unwrap().unwrap();
    assert!(saved.contains("gho_x") && saved.contains("octo"));
    assert_eq!(s.status().unwrap().unwrap().login, "octo");
    // 資格情報ストアに置けたら、環境変数では渡さない
    let auth = s.git_auth();
    assert_eq!(
        auth.config,
        vec!["credential.helper=!'/opt/evo/evoeditor' --git-credential".to_string()]
    );
    assert!(auth.env.is_empty());
    // サインアウトで消える
    assert_eq!(s.sign_out().unwrap(), None);
    assert_eq!(store.get(SECRET_NAME).unwrap(), None);
    assert_eq!(s.status().unwrap(), None);
    assert!(s.git_auth().config.is_empty());
}

#[test]
fn keeps_the_token_for_the_session_when_the_store_is_missing() {
    let (_, s) = service(
        ScriptedHttp::default()
            .answer(DEVICE_CODE_URL, 200, CODE)
            .answer(TOKEN_URL, 200, r#"{"access_token":"gho_y"}"#)
            .answer(USER_URL, 200, r#"{"login":"octo"}"#),
        Arc::new(evo_platform::secret::Unsupported),
    );
    let a = s.sign_in(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert!(!a.stored);
    assert_eq!(s.status().unwrap().unwrap().login, "octo");
    let auth = s.git_auth();
    assert_eq!(auth.env, vec![(TOKEN_ENV.to_string(), "gho_y".to_string())]);
    assert_eq!(s.sign_out().unwrap(), None);
    assert_eq!(s.status().unwrap(), None);
}

#[test]
fn reports_denied_expired_and_cancelled() {
    let store: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let (_, s) = service(
        ScriptedHttp::default()
            .answer(DEVICE_CODE_URL, 200, CODE)
            .answer(TOKEN_URL, 200, r#"{"error":"access_denied"}"#),
        store.clone(),
    );
    let e = s.sign_in(&mut |_| {}, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(e.id, "notice-github-denied");
    let (_, s) = service(
        ScriptedHttp::default()
            .answer(DEVICE_CODE_URL, 200, CODE)
            .answer(TOKEN_URL, 200, r#"{"error":"expired_token"}"#),
        store.clone(),
    );
    let e = s.sign_in(&mut |_| {}, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(e.id, "notice-github-expired");
    let (_, s) = service(
        ScriptedHttp::default().answer(DEVICE_CODE_URL, 200, CODE),
        store.clone(),
    );
    let e = s.sign_in(&mut |_| {}, &AtomicBool::new(true)).unwrap_err();
    assert_eq!(e.id, "notice-github-cancelled");
    let (_, s) = service(
        ScriptedHttp::default().answer(DEVICE_CODE_URL, 401, "{}"),
        store.clone(),
    );
    let e = s.sign_in(&mut |_| {}, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(e.id, "notice-github-bad-response");
    assert_eq!(store.get(SECRET_NAME).unwrap(), None);
}

#[test]
fn the_credential_helper_answers_only_github_over_https() {
    let store = MemorySecretStore::default();
    let run = |op: &str, input: &str, env: Option<&str>, store: &MemorySecretStore| {
        let mut out = Vec::new();
        credential_helper(
            op,
            &mut input.as_bytes(),
            &mut out,
            env.map(str::to_string),
            store,
        )
        .unwrap();
        String::from_utf8(out).unwrap()
    };
    let gh = "protocol=https\nhost=github.com\n\n";
    assert_eq!(run("get", gh, None, &store), "");
    store
        .set(SECRET_NAME, r#"{"login":"octo","token":"gho_z"}"#)
        .unwrap();
    assert_eq!(
        run("get", gh, None, &store),
        "username=x-access-token\npassword=gho_z\n"
    );
    // 環境変数で渡されたものを先に使う
    assert_eq!(
        run("get", gh, Some("gho_env"), &store),
        "username=x-access-token\npassword=gho_env\n"
    );
    assert_eq!(
        run(
            "get",
            "protocol=https\r\nhost=GitHub.com\r\n\r\n",
            None,
            &store
        ),
        "username=x-access-token\npassword=gho_z\n"
    );
    assert_eq!(
        run("get", "protocol=http\nhost=github.com\n\n", None, &store),
        ""
    );
    assert_eq!(
        run("get", "protocol=https\nhost=example.com\n\n", None, &store),
        ""
    );
    assert_eq!(run("store", gh, None, &store), "");
    assert_eq!(run("erase", gh, None, &store), "");
    assert!(store.get(SECRET_NAME).unwrap().is_some());
}

#[test]
fn the_helper_command_quotes_the_path() {
    assert_eq!(
        helper_command(Path::new("/a b/it's/evoeditor")),
        r"!'/a b/it'\''s/evoeditor' --git-credential"
    );
}

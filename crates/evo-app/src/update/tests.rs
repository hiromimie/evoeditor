//! 更新の試験。偽の HTTP の窓口と一時のフォルダで行う (06 §6.9)。CI から GitHub に通信しない。

use super::*;
use std::collections::HashMap;
use std::sync::Mutex;

use evo_platform::HttpResponse;

const PRODUCT: Product = Product::for_test();

/// URL ごとに決めた応答を返す偽の窓口。
#[derive(Default)]
struct FakeHttp {
    pages: Mutex<HashMap<String, (u16, Vec<u8>)>>,
}

impl FakeHttp {
    fn put(&self, url: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.pages
            .lock()
            .unwrap()
            .insert(url.to_string(), (status, body.into()));
    }

    fn page(&self, url: &str) -> (u16, Vec<u8>) {
        self.pages
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .unwrap_or((404, Vec::new()))
    }
}

impl HttpClient for FakeHttp {
    fn get(&self, url: &str, _: &[(&str, &str)]) -> std::io::Result<HttpResponse> {
        let (status, body) = self.page(url);
        Ok(HttpResponse { status, body })
    }

    fn post_form(
        &self,
        url: &str,
        _: &[(&str, &str)],
        _: &[(&str, &str)],
    ) -> std::io::Result<HttpResponse> {
        self.get(url, &[])
    }

    fn download(
        &self,
        url: &str,
        _: &[(&str, &str)],
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64, Option<u64>),
        _: &AtomicBool,
    ) -> std::io::Result<u16> {
        let (status, body) = self.page(url);
        if status == 200 {
            out.write_all(&body)?;
            progress(body.len() as u64, Some(body.len() as u64));
        }
        Ok(status)
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::var_os("EVO_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("evo-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// この OS 向けの配布物を作る。
fn package(tag: &str, exe: &[u8]) -> (String, Vec<u8>) {
    let top = format!("evoeditor-{tag}{}", archive_suffix());
    let top = top.trim_end_matches(".zip").trim_end_matches(".tar.gz");
    let name = format!("evoeditor-{tag}{}", archive_suffix());
    let files: Vec<(String, Vec<u8>)> = vec![
        (format!("{top}/{}", exe_name(PRODUCT.name)), exe.to_vec()),
        (format!("{top}/LICENSE-MIT"), b"mit".to_vec()),
        (format!("{top}/evoeditor-config/.keep"), Vec::new()),
    ];
    let data = if cfg!(windows) {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (p, d) in &files {
            w.start_file(p.as_str(), zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap().into_inner()
    } else {
        let mut b = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::default(),
        ));
        for (p, d) in &files {
            let mut h = tar::Header::new_gnu();
            h.set_size(d.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            b.append_data(&mut h, p, d.as_slice()).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap()
    };
    (name, data)
}

fn sha_hex(d: &[u8]) -> String {
    sha2::Sha256::digest(d)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 偽のリリース (署名つき) を置く。返すのは公開鍵。
fn publish(http: &FakeHttp, tag: &str, exe: &[u8], break_hash: bool) -> String {
    let kp =
        minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    let (name, data) = package(tag, exe);
    let hash = if break_hash {
        "0".repeat(64)
    } else {
        sha_hex(&data)
    };
    let sums = format!("{hash}  {name}\n");
    let sig = minisign::sign(
        Some(&kp.pk),
        &kp.sk,
        std::io::Cursor::new(sums.as_bytes()),
        None,
        None,
    )
    .unwrap()
    .to_string();
    let base = "https://example.invalid/dl";
    http.put(&format!("{base}/{name}"), 200, data);
    http.put(&format!("{base}/SHA256SUMS"), 200, sums);
    http.put(&format!("{base}/SHA256SUMS.minisig"), 200, sig);
    let json = serde_json::json!({
        "tag_name": tag,
        "html_url": "https://github.com/hiromimie/evoeditor/releases/tag/x",
        "body": "## 変更\n- いろいろ",
        "assets": [
            {"name": name, "browser_download_url": format!("{base}/{name}")},
            {"name": "SHA256SUMS", "browser_download_url": format!("{base}/SHA256SUMS")},
            {"name": "SHA256SUMS.minisig", "browser_download_url": format!("{base}/SHA256SUMS.minisig")},
            {"name": "evil", "browser_download_url": "http://example.invalid/evil"},
        ],
    });
    http.put(PRODUCT.latest_url, 200, json.to_string());
    kp.pk.to_base64()
}

#[test]
fn versions() {
    assert_eq!(parse_version("v0.5.0"), Some((0, 5, 0)));
    assert_eq!(parse_version("0.4.10"), Some((0, 4, 10)));
    assert_eq!(parse_version("v0.5.0-rc1"), None);
    assert_eq!(parse_version("v1.2"), None);
    assert!(parse_version("v0.4.10") > parse_version("v0.4.9"));
}

#[test]
fn check_finds_only_newer_versions() {
    let http = FakeHttp::default();
    assert_eq!(check(&http, &PRODUCT, "0.5.0"), Ok(None)); // まだリリースがない
    publish(&http, "v0.5.1", b"new", false);
    let r = check(&http, &PRODUCT, "0.5.0").unwrap().expect("新しい版");
    assert_eq!(r.version, (0, 5, 1));
    assert!(r.archive.is_some() && r.sums.is_some() && r.signature.is_some());
    assert!(r.notes.contains("変更"));
    assert_eq!(check(&http, &PRODUCT, "0.5.1"), Ok(None));
    assert_eq!(check(&http, &PRODUCT, "0.6.0"), Ok(None)); // 古い版へは戻さない
    http.put(PRODUCT.latest_url, 500, "x");
    assert!(matches!(
        check(&http, &PRODUCT, "0.5.0"),
        Err(UpdateError::BadResponse(_))
    ));
}

#[test]
fn install_replaces_exe_and_keeps_config() {
    let dir = tmp("ok");
    let exe = dir.join(exe_name(PRODUCT.name));
    std::fs::write(&exe, b"old").unwrap();
    std::fs::create_dir_all(dir.join("evoeditor-config")).unwrap();
    std::fs::write(dir.join("evoeditor-config").join("config.toml"), b"mine").unwrap();
    let http = FakeHttp::default();
    let key = publish(&http, "v9.0.0", b"new-exe", false);
    let rel = check(&http, &PRODUCT, "0.5.0").unwrap().unwrap();
    let cancel = AtomicBool::new(false);
    let mut seen = 0;
    install(
        &http,
        &PRODUCT,
        &rel,
        &exe,
        Some(&key),
        &mut |d, _| seen = d,
        &cancel,
    )
    .unwrap();
    assert!(seen > 0);
    assert_eq!(std::fs::read(&exe).unwrap(), b"new-exe");
    assert_eq!(std::fs::read(dir.join("LICENSE-MIT")).unwrap(), b"mit");
    assert_eq!(
        std::fs::read(dir.join("evoeditor-config").join("config.toml")).unwrap(),
        b"mine"
    );
    assert!(!with_ext(&exe, ".new").exists());
    // 次の起動で前の exe を消す
    cleanup(&exe);
    assert!(!with_ext(&exe, ".old").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn install_refuses_bad_hash_signature_or_key() {
    let dir = tmp("bad");
    let exe = dir.join(exe_name(PRODUCT.name));
    std::fs::write(&exe, b"old").unwrap();
    let cancel = AtomicBool::new(false);
    let mut quiet = |_: u64, _: Option<u64>| {};
    // ハッシュが合わない
    let http = FakeHttp::default();
    let key = publish(&http, "v9.0.0", b"new", true);
    let rel = check(&http, &PRODUCT, "0.5.0").unwrap().unwrap();
    assert_eq!(
        install(&http, &PRODUCT, &rel, &exe, Some(&key), &mut quiet, &cancel),
        Err(UpdateError::BadHash)
    );
    // 別の鍵で署名した
    let other = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
        .unwrap()
        .pk
        .to_base64();
    let key = publish(&http, "v9.0.0", b"new", false);
    let rel = check(&http, &PRODUCT, "0.5.0").unwrap().unwrap();
    assert_eq!(
        install(
            &http,
            &PRODUCT,
            &rel,
            &exe,
            Some(&other),
            &mut quiet,
            &cancel
        ),
        Err(UpdateError::BadSignature)
    );
    // 鍵がまだない
    assert_eq!(
        install(&http, &PRODUCT, &rel, &exe, None, &mut quiet, &cancel),
        Err(UpdateError::NotSigned)
    );
    // 署名がない
    let mut unsigned = rel.clone();
    unsigned.signature = None;
    assert_eq!(
        install(
            &http,
            &PRODUCT,
            &unsigned,
            &exe,
            Some(&key),
            &mut quiet,
            &cancel
        ),
        Err(UpdateError::NotSigned)
    );
    // どれでも exe は変えない
    assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn archive_paths_are_checked() {
    assert_eq!(
        inner_name("top/evoeditor.exe"),
        Ok(Some("evoeditor.exe".into()))
    );
    assert_eq!(inner_name("top/sub/x"), Ok(None));
    assert!(inner_name("top/../x").is_err());
    assert!(inner_name("/abs/x").is_err());
    assert!(inner_name("C:/x/y").is_err());
}

#[cfg(unix)]
#[test]
fn not_writable_folder_is_refused_before_download() {
    use std::os::unix::fs::PermissionsExt;
    // root で動かしているときは書けてしまうので、確かめられない
    if std::fs::File::create("/root/.evo-probe").is_ok() {
        let _ = std::fs::remove_file("/root/.evo-probe");
        return;
    }
    let dir = tmp("ro");
    let exe = dir.join(exe_name(PRODUCT.name));
    std::fs::write(&exe, b"old").unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    assert!(matches!(
        check_writable(&exe),
        Err(UpdateError::NotWritable(_))
    ));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn service_checks_once_a_day_on_start_and_installs_the_checked_version() {
    use std::time::{Duration, SystemTime};
    let dir = tmp("service");
    let exe = dir.join(exe_name(PRODUCT.name));
    std::fs::write(&exe, b"old").unwrap();
    let http = std::sync::Arc::new(FakeHttp::default());
    let key = publish(&http, "v9.0.0", b"new-exe", false);
    let state = dir.join("local").join("update-checked");
    let s = UpdateService::for_test(
        PRODUCT,
        http.clone(),
        Some(exe.clone()),
        state.clone(),
        Some(key),
        "0.5.0",
    );
    let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    // 起動のとき: 1回目は調べ、24 時間の間は調べない
    assert_eq!(
        s.run_check(true, t0).unwrap().map(|f| f.tag).as_deref(),
        Some("v9.0.0")
    );
    assert!(state.exists());
    assert_eq!(s.run_check(true, t0 + Duration::from_secs(3600)), Ok(None));
    assert!(
        s.run_check(true, t0 + Duration::from_secs(25 * 3600))
            .unwrap()
            .is_some()
    );
    // コマンドからは、いつでも調べる
    assert!(s.run_check(false, t0).unwrap().is_some());
    // 調べた版に更新する
    let cancel = AtomicBool::new(false);
    assert_eq!(
        s.run_install("v9.0.0", &mut |_, _| {}, &cancel),
        Ok("v9.0.0".to_string())
    );
    assert_eq!(std::fs::read(&exe).unwrap(), b"new-exe");
    // なくなった版
    let e = s
        .run_install("v8.0.0", &mut |_, _| {}, &cancel)
        .unwrap_err();
    assert_eq!(e.id, "notice-update-gone");
    // 鍵がなければ断る
    let s2 = UpdateService::for_test(PRODUCT, http, Some(exe.clone()), state, None, "0.5.0");
    s2.run_check(false, t0).unwrap();
    let e = s2
        .run_install("v9.0.0", &mut |_, _| {}, &cancel)
        .unwrap_err();
    assert_eq!(e.id, "notice-update-not-signed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// deb と rpm で入れたとき (v0.6.12。ADR-0091): 落とさず、書き換えず、コマンドを案内する。
#[test]
fn packaged_exe_is_not_replaced() {
    let dir = tmp("package");
    let bin = dir.join("bin");
    let share = dir.join("share").join("evoeditor");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&share).unwrap();
    let exe = bin.join(exe_name(PRODUCT.name));
    std::fs::write(&exe, b"old").unwrap();
    // 印がない (tar.gz を置いた) とき
    assert_eq!(PackageKind::of(&exe, PRODUCT.name), None);
    std::fs::write(share.join("package-type"), "rpm\n").unwrap();
    assert_eq!(PackageKind::of(&exe, PRODUCT.name), Some(PackageKind::Rpm));
    std::fs::write(share.join("package-type"), "deb\n").unwrap();
    assert_eq!(PackageKind::of(&exe, PRODUCT.name), Some(PackageKind::Deb));

    let http = std::sync::Arc::new(FakeHttp::default());
    let key = publish(&http, "v9.0.0", b"new-exe", false);
    let s = UpdateService::for_test(
        PRODUCT,
        http,
        Some(exe.clone()),
        dir.join("update-checked"),
        Some(key),
        "0.5.0",
    );
    let command = "sudo apt install ./evoeditor_9.0.0-1_amd64.deb";
    let found = s
        .run_check(false, std::time::SystemTime::now())
        .unwrap()
        .expect("新しい版");
    assert_eq!(found.package_command.as_deref(), Some(command));
    // root で動かしていて書ける場所でも、入れ替えない
    let e = s
        .run_install("v9.0.0", &mut |_, _| {}, &AtomicBool::new(false))
        .unwrap_err();
    assert_eq!(e.id, "notice-update-packaged");
    assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 偽のインストーラーつきのリリースを置く。返すのは公開鍵。
fn publish_setup(http: &FakeHttp, tag: &str, setup: &[u8], hash: Option<&str>) -> String {
    let kp =
        minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    let name = format!("evoeditor-{tag}{SETUP_SUFFIX}");
    let hash = hash.map_or_else(|| sha_hex(setup), str::to_string);
    let sums = format!("{hash}  {name}\n");
    let sig = minisign::sign(
        Some(&kp.pk),
        &kp.sk,
        std::io::Cursor::new(sums.as_bytes()),
        None,
        None,
    )
    .unwrap()
    .to_string();
    let base = "https://example.invalid/dl";
    http.put(&format!("{base}/{name}"), 200, setup);
    http.put(&format!("{base}/SHA256SUMS"), 200, sums);
    http.put(&format!("{base}/SHA256SUMS.minisig"), 200, sig);
    let assets: Vec<_> = [name.as_str(), "SHA256SUMS", "SHA256SUMS.minisig"]
        .iter()
        .map(|n| serde_json::json!({"name": n, "browser_download_url": format!("{base}/{n}")}))
        .collect();
    let json = serde_json::json!({"tag_name": tag, "assets": assets});
    http.put(PRODUCT.latest_url, 200, json.to_string());
    kp.pk.to_base64()
}

/// 偽のインストーラー。渡されたファイルの中身を、`<作業フォルダ>/app` の exe に写す。
/// 中身が `fail` なら失敗し、`other` なら何も入れ替えずに成功する。
fn fake_setup(file: &Path, args: &[&str]) -> std::io::Result<Option<i32>> {
    assert!(args.contains(&"/VERYSILENT") && args.contains(&"/SUPPRESSMSGBOXES"));
    assert!(file.extension().is_some_and(|e| e == "exe"));
    let data = std::fs::read(file)?;
    match data.as_slice() {
        b"fail" => return Ok(Some(7)),
        b"other" => {}
        _ => {
            let root = file.parent().and_then(Path::parent).unwrap();
            std::fs::write(root.join("app").join(exe_name(PRODUCT.name)), data)?;
        }
    }
    Ok(Some(0))
}

/// インストーラーで入れたとき (v0.6.28。ADR-0110): 確かめたインストーラーを動かす。
#[test]
fn setup_is_verified_and_run() {
    let root = tmp("setup");
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let exe = app.join(exe_name(PRODUCT.name));
    let dir = root.join("update");
    let run = |content: &[u8], hash: Option<&str>, with_key: bool| {
        std::fs::write(&exe, b"old").unwrap();
        let http = FakeHttp::default();
        let key = publish_setup(&http, "v9.0.0", content, hash);
        let rel = check(&http, &PRODUCT, "0.6.28").unwrap().unwrap();
        let r = setup::install(
            &http,
            &rel,
            &exe,
            &dir,
            with_key.then_some(key.as_str()),
            fake_setup,
            &mut |_, _| {},
            &AtomicBool::new(false),
        );
        // 落としたものは、成否によらず残さない
        assert!(!dir.exists());
        (r, std::fs::read(&exe).unwrap())
    };
    assert_eq!(
        run(b"new-version", None, true),
        (Ok(()), b"new-version".to_vec())
    );
    let zeros = "0".repeat(64);
    let (r, now) = run(b"new-version", Some(&zeros), true);
    assert_eq!((r, now), (Err(UpdateError::BadHash), b"old".to_vec()));
    let (r, now) = run(b"new-version", None, false);
    assert_eq!((r, now), (Err(UpdateError::NotSigned), b"old".to_vec()));
    let (r, now) = run(b"fail", None, true);
    assert!(matches!(r, Err(UpdateError::Replace(s)) if s.contains('7')));
    assert_eq!(now, b"old");
    // 別の場所が更新されたとき (フォルダを写して使っている) は、成功と言わない
    let (r, _) = run(b"other", None, true);
    assert!(matches!(r, Err(UpdateError::Replace(_))));
    let _ = std::fs::remove_dir_all(&root);
}

/// インストーラーの印があるときだけ、インストーラーで更新する。
#[cfg(windows)]
#[test]
fn service_updates_a_setup_install_with_the_setup() {
    let root = tmp("setup-service");
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let exe = app.join(exe_name(PRODUCT.name));
    std::fs::write(&exe, b"old").unwrap();
    let http = std::sync::Arc::new(FakeHttp::default());
    let key = publish_setup(&http, "v9.0.0", b"new-version", None);
    let s = UpdateService::for_test(
        PRODUCT,
        http,
        Some(exe.clone()),
        root.join("update-checked"),
        Some(key),
        "0.6.28",
    )
    .with_setup_runner(fake_setup);
    let install = || s.run_install("v9.0.0", &mut |_, _| {}, &AtomicBool::new(false));
    // 印がなければ zip を探す (このリリースにはない)
    assert_eq!(install().unwrap_err().id, "notice-update-no-asset");
    std::fs::write(app.join("package-type"), "setup\n").unwrap();
    let found = s
        .run_check(false, std::time::SystemTime::now())
        .unwrap()
        .expect("新しい版");
    assert_eq!(found.package_command, None); // 「更新する」を選べる
    assert_eq!(install(), Ok("v9.0.0".to_string()));
    assert_eq!(std::fs::read(&exe).unwrap(), b"new-version");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn package_commands() {
    let v = (0, 6, 12);
    assert_eq!(
        PackageKind::Rpm.command_with(PRODUCT.name, v, false),
        "sudo dnf install ./evoeditor-0.6.12-1.x86_64.rpm"
    );
    assert_eq!(
        PackageKind::Rpm.command_with(PRODUCT.name, v, true),
        "sudo zypper install ./evoeditor-0.6.12-1.x86_64.rpm"
    );
}

/// 札の版と、配布物の名前の版が一致するものだけを使う。
#[test]
fn archive_name_matches_the_release() {
    let http = FakeHttp::default();
    publish(&http, "v0.5.1", b"x", false);
    let (_, body) = http.page(PRODUCT.latest_url);
    let mut v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    v["tag_name"] = "v0.6.0".into();
    let r = parse_release(v.to_string().as_bytes(), PRODUCT.name).unwrap();
    assert!(r.archive.is_none() && r.sums.is_some());
}

/// 落とす大きさに上限がある。
#[test]
fn downloads_are_capped() {
    let mut c = Capped {
        buf: Vec::new(),
        max: 4,
    };
    assert!(c.write_all(b"abcd").is_ok());
    assert!(c.write_all(b"e").is_err());
}

/// ほかの製品を渡すと、確認先、配布物と exe の名前、案内がすべてその値になる (ADR-0109)。
#[test]
fn another_product_uses_its_own_names() {
    let other = Product {
        name: "other",
        version: "2.0.0",
        latest_url: "https://example.invalid/other/latest",
        releases_page: "https://example.invalid/other/releases",
        ..PRODUCT
    };
    assert_eq!(
        other.user_agent(),
        "other/2.0.0 (+https://example.invalid/evoeditor)"
    );
    let dir = tmp("other");
    let (bin, share) = (dir.join("bin"), dir.join("share").join("other"));
    std::fs::create_dir_all(&bin).unwrap();
    let exe = bin.join(exe_name(other.name));
    let http = std::sync::Arc::new(FakeHttp::default());
    let service = |exe: &Path| {
        UpdateService::for_test(
            other,
            http.clone(),
            Some(exe.to_path_buf()),
            dir.join("update-checked"),
            None,
            other.version,
        )
    };
    let now = std::time::SystemTime::now();
    // evoeditor の更新は見えない
    publish(&http, "v9.0.0", b"new-exe", false);
    assert_eq!(service(&exe).run_check(false, now), Ok(None));
    http.put(other.latest_url, 500, "x");
    assert!(service(&exe).run_check(false, now).is_err());
    let json = serde_json::json!({
        "tag_name": "v2.1.0",
        "html_url": other.releases_page,
        "assets": [
            {"name": format!("evoeditor-v2.1.0{}", archive_suffix()), "browser_download_url": "https://a.invalid/1"},
            {"name": format!("other-v2.1.0{}", archive_suffix()), "browser_download_url": "https://a.invalid/2"},
        ],
    });
    http.put(other.latest_url, 200, json.to_string());
    let rel = check(&*http, &other, other.version).unwrap().unwrap();
    assert_eq!(rel.archive.unwrap().url, "https://a.invalid/2");
    // 印は、その製品の名前の場所のものだけを見る
    std::fs::create_dir_all(&share).unwrap();
    std::fs::write(share.join("package-type"), "deb").unwrap();
    assert_eq!(PackageKind::of(&exe, PRODUCT.name), None);
    let found = service(&exe).run_check(false, now).unwrap().unwrap();
    assert_eq!(
        found.package_command.as_deref(),
        Some("sudo apt install ./other_2.1.0-1_amd64.deb")
    );
    // 配布物の中の evoeditor は、この製品の exe ではない
    let (_, data) = package("v2.1.0", b"x");
    let r = if cfg!(windows) {
        unpack_zip(&data, &exe_name(other.name))
    } else {
        unpack_tar_gz(&data, &exe_name(other.name))
    };
    assert!(matches!(r, Err(UpdateError::BadArchive(_))));
    let _ = std::fs::remove_dir_all(&dir);
}

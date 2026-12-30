//! Windows のインストーラーで入れたときの更新 (v0.6.28。06 §6.9、ADR-0110)。
//!
//! 実行ファイルだけを入れ替えると、Windows と winget が覚えている版とずれる。確かめた新しい
//! インストーラーを静かに動かし、登録ごと更新する。

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use evo_platform::HttpClient;

use super::{Release, UpdateError, fetch_verified};

/// インストーラーを動かし、終わるまで待つもの (試験では偽物を渡す)。返すのは終了コード。
pub(super) type Runner = fn(&Path, &[&str]) -> std::io::Result<Option<i32>>;

/// 画面を出さず、再起動もさせない。付けるもの (PATH など) は前に選んだとおりになる。
const ARGS: &[&str] = &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"];

/// `exe` をインストーラーで入れたか。
pub(super) fn installed(exe: &Path) -> bool {
    cfg!(windows) && exe.parent().is_some_and(evo_platform::installed_by_setup)
}

/// 実行ファイルの大きさと更新の時刻。入れ替わったかを見る。
fn stamp(exe: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(exe).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// 更新する: インストーラーを `dir` に落として、確かめて、動かす。
#[allow(clippy::too_many_arguments)]
pub(super) fn install(
    http: &dyn HttpClient,
    rel: &Release,
    exe: &Path,
    dir: &Path,
    key: Option<&str>,
    run: Runner,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<(), UpdateError> {
    let asset = rel.setup.as_ref().ok_or(UpdateError::NoAsset)?;
    let data = fetch_verified(http, rel, asset, key, progress, cancel)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(UpdateError::Cancelled);
    }
    let fail = |e: std::io::Error| UpdateError::Replace(e.to_string());
    std::fs::create_dir_all(dir).map_err(fail)?;
    // 名前は版の数字から作る。リリースの応答の文字をパスに使わない
    let (a, b, c) = rel.version;
    let file = dir.join(format!("setup-{a}.{b}.{c}-{}.exe", std::process::id()));
    let before = stamp(exe);
    let result = (|| {
        let _ = std::fs::remove_file(&file);
        let mut f = std::fs::File::create_new(&file).map_err(fail)?;
        f.write_all(&data).map_err(fail)?;
        f.sync_all().map_err(fail)?;
        drop(f);
        match run(&file, ARGS).map_err(fail)? {
            Some(0) => Ok(()),
            code => Err(UpdateError::Replace(format!(
                "setup exit code {}",
                code.map_or_else(|| "?".to_string(), |c| c.to_string())
            ))),
        }
    })();
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(dir); // 空のときだけ消える
    result?;
    // フォルダごと別の場所に写したものを動かしていると、入れた場所のほうが新しくなる
    if stamp(exe) == before {
        return Err(UpdateError::Replace(format!(
            "{} was not updated",
            exe.display()
        )));
    }
    Ok(())
}

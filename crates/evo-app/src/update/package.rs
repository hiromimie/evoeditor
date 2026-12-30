//! deb と rpm で入れたかの判定と、入れ直すコマンド (v0.6.12。06 §6.9、ADR-0091)。
//!
//! パッケージのファイルはパッケージマネージャーのものなので、evoeditor は自分では入れ替えない。

use std::path::Path;

use super::Version;

/// 入れたパッケージの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    /// Debian、Ubuntu など
    Deb,
    /// Fedora、RHEL、openSUSE など
    Rpm,
}

impl PackageKind {
    /// exe から見た印のファイル `../share/<製品の名前>/package-type` を読む。
    ///
    /// 印は deb と rpm だけに入っている。tar.gz を `~/.local/bin` や `/usr/local/bin` に
    /// 置いたときは印がないので、今までどおり自分で入れ替える。
    pub fn of(exe: &Path, name: &str) -> Option<Self> {
        let mark = exe
            .parent()?
            .parent()?
            .join("share")
            .join(name)
            .join("package-type");
        match std::fs::read_to_string(mark).ok()?.trim() {
            "deb" => Some(Self::Deb),
            "rpm" => Some(Self::Rpm),
            _ => None,
        }
    }

    /// 落としたパッケージを入れるコマンド。
    ///
    /// 利用者がシェルに貼るので、ファイルの名前はリリースの応答からではなく版の数字から作る。
    pub fn command(self, name: &str, version: Version) -> String {
        self.command_with(name, version, Path::new("/usr/bin/zypper").exists())
    }

    pub(super) fn command_with(self, name: &str, (a, b, c): Version, zypper: bool) -> String {
        match self {
            Self::Deb => format!("sudo apt install ./{name}_{a}.{b}.{c}-1_amd64.deb"),
            Self::Rpm => {
                let tool = if zypper { "zypper" } else { "dnf" };
                format!("sudo {tool} install ./{name}-{a}.{b}.{c}-1.x86_64.rpm")
            }
        }
    }
}

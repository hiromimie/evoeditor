#!/usr/bin/env bash
# deb と rpm を作る (06 §9.4、ADR-0091)。CI の package-linux と release の release-linux が使う。
# 使い方: build.sh <実行ファイル> <THIRD-PARTY-NOTICES> <版 (vなし)> <出力のフォルダ>
# nfpm が PATH になければ、版を決めたものを落とし、SHA256 を確かめて使う。
set -euo pipefail
nfpm_version=2.49.2
nfpm_sha256=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15
exe=$1 notices=$2 version=$3 out=$4
root=$(cd "$(dirname "$0")/../.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

if ! command -v nfpm > /dev/null; then
  mkdir "$stage/tool"
  curl -fsSL --retry 3 -o "$stage/tool/nfpm.tar.gz" \
    "https://github.com/goreleaser/nfpm/releases/download/v${nfpm_version}/nfpm_${nfpm_version}_Linux_x86_64.tar.gz"
  echo "$nfpm_sha256  $stage/tool/nfpm.tar.gz" | sha256sum -c -
  tar -C "$stage/tool" -xzf "$stage/tool/nfpm.tar.gz" nfpm
  PATH="$stage/tool:$PATH"
fi

install -m 0755 "$exe" "$stage/evoeditor"
strip "$stage/evoeditor"
install -m 0644 "$notices" "$stage/THIRD-PARTY-NOTICES"
install -m 0644 "$root"/{README.md,README.ja.md,LICENSE-MIT,LICENSE-APACHE} "$stage/"
echo deb > "$stage/package-type.deb"
echo rpm > "$stage/package-type.rpm"
{
  echo "evoeditor is licensed under MIT OR Apache-2.0."
  echo "Source: https://github.com/hiromimie/evoeditor"
  echo "Licenses of the bundled libraries: THIRD-PARTY-NOTICES in this folder."
  for f in LICENSE-MIT LICENSE-APACHE; do
    printf '\n---- %s ----\n\n' "$f"
    cat "$root/$f"
  done
} > "$stage/copyright"

# 中のファイルの日時をコミットの日時にそろえ、同じ入力から同じパッケージができるようにする
SOURCE_DATE_EPOCH=$(git -C "$root" log -1 --format=%ct)
export SOURCE_DATE_EPOCH STAGE=$stage PKG_VERSION=$version
mkdir -p "$out"
nfpm package -f "$root/.github/package/nfpm.yaml" -p deb -t "$out/evoeditor_${version}-1_amd64.deb"
nfpm package -f "$root/.github/package/nfpm.yaml" -p rpm -t "$out/evoeditor-${version}-1.x86_64.rpm"

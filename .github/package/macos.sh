#!/usr/bin/env bash
# macOS の tar.gz を作り、展開して起動できるかを確かめる (06 §9.3、ADR-0101)。macOS で動かす。
#   macos.sh <実行ファイル> <THIRD-PARTY-NOTICES> <版> <出力のフォルダ>
set -euo pipefail

exe=$1 notices=$2 version=$3 out=$4
name="evoeditor-v$version-aarch64-apple-darwin"
rm -rf "${out:?}/$name"
mkdir -p "$out/$name"
cp "$exe" "$out/$name/evoeditor"
cp LICENSE-MIT LICENSE-APACHE README.md "$out/$name/"
cp "$notices" "$out/$name/THIRD-PARTY-NOTICES"
strip "$out/$name/evoeditor"
# Apple の署名はしない。Apple シリコンは署名のない実行ファイルを動かさないので、身元のない署名を付け直す
codesign --force --sign - --identifier evoeditor "$out/$name/evoeditor"
# 拡張属性を ._ のファイルとして入れない
COPYFILE_DISABLE=1 tar -C "$out" --uid 0 --gid 0 --no-xattrs -czf "$out/$name.tar.gz" "$name"
rm -rf "${out:?}/$name"

# ---- 確かめる ----
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -C "$work" -xzf "$out/$name.tar.gz"
bin="$work/$name/evoeditor"
test "$(lipo -archs "$bin")" = arm64
codesign --verify --strict "$bin"
# macOS に初めからあるライブラリだけを使う
if otool -L "$bin" | tail -n +2 | grep -vE '^\s+(/usr/lib/|/System/Library/)'; then
  echo "macOS に付いていないライブラリを使っている" >&2
  exit 1
fi
min=$(otool -l "$bin" | awk '$1 == "minos" { print $2; exit }')
test "$min" = "${MACOSX_DEPLOYMENT_TARGET:?}" || { echo "動く macOS の下限が $min になっている" >&2; exit 1; }
HOME="$work" "$bin" --version | tee /dev/stderr | grep -qF "evoeditor $version"
HOME="$work" "$bin" --version | grep -qF ".config/evoeditor"
# README に書いた入れ方のとおりに進められるか。ブラウザーで落としたときに付く印は、ここで付ける
(cd "$out" && shasum -a 256 "$name.tar.gz") > "$work/SHA256SUMS"
echo "$(printf '0%.0s' {1..64})  evoeditor-other.zip" >> "$work/SHA256SUMS"
cp "$out/$name.tar.gz" "$work/"
xattr -w com.apple.quarantine "0083;00000000;Safari;" "$work/$name.tar.gz"
(cd "$work" && shasum -a 256 -c --ignore-missing SHA256SUMS && tar -xzf "$name.tar.gz")
xattr "$bin" || true
xattr -p com.apple.quarantine "$bin" > /dev/null 2>&1 || xattr -w com.apple.quarantine "0083;00000000;Safari;" "$bin"
xattr -d com.apple.quarantine "$bin"
HOME="$work" "$bin" --version > /dev/null
echo "ok: $out/$name.tar.gz"

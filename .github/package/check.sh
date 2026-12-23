#!/usr/bin/env bash
# できた deb と rpm を、各ディストリビューションのコンテナに入れて確かめる (06 §9.4、ADR-0091)。
# 使い方: check.sh <パッケージのフォルダ> <版 (vなし)>
# 入れる、起動する、消す、を通信なしで行う。docker が要る。
set -euo pipefail
dir=$(cd "$1" && pwd) version=$2

check() { # <イメージ> <deb か rpm> <入れるコマンド> <消すコマンド>
  echo "::group::$1"
  docker pull -q "$1"
  docker run --rm --network none -v "$dir:/pk:ro" "$1" bash -euc "
    $3
    evoeditor --version | grep -qx 'evoeditor $version'
    test \"\$(cat /usr/share/evoeditor/package-type)\" = $2
    $4
    for p in /usr/bin/evoeditor /usr/share/evoeditor /usr/share/doc/evoeditor /usr/share/licenses/evoeditor; do
      test ! -e \$p || { echo \"消した後に残った: \$p\"; exit 1; }
    done"
  echo "::endgroup::"
}

apt_in="apt-get install -y --no-install-recommends /pk/evoeditor_${version}-1_amd64.deb"
apt_out="apt-get remove -y evoeditor"
rpm=/pk/evoeditor-${version}-1.x86_64.rpm
check debian:stable-slim deb "$apt_in" "$apt_out"
check ubuntu:22.04 deb "$apt_in" "$apt_out"
check fedora:latest rpm "dnf install -y --disablerepo='*' $rpm" "dnf remove -y evoeditor"
check almalinux:8 rpm "dnf install -y --disablerepo='*' $rpm" "dnf remove -y evoeditor"
# zypper はコンテナの設定のままだと一覧の更新で通信するので、一覧を外して試す
check opensuse/tumbleweed rpm "rm -f /etc/zypp/repos.d/*.repo /etc/zypp/services.d/*
    zypper --non-interactive install --no-recommends --allow-unsigned-rpm $rpm" "rpm -e evoeditor"
echo "deb と rpm の確認が終わった"

# Windows のインストーラーを作る (06 §9.5、ADR-0110)。CI の package-windows と release が使う。
#   windows-setup.ps1 <実行ファイル> <THIRD-PARTY-NOTICES> <版 (vなし)> <出力のフォルダ>
# Inno Setup は、版を決めたものを落とし、SHA256 と発行元の署名を確かめて使う。
param([string]$Exe, [string]$Notices, [string]$Version, [string]$Out)
$ErrorActionPreference = "Stop"
$innoVersion = "7.1.1"
$innoSha256 = "8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0"

$root = (Resolve-Path "$PSScriptRoot/../..").Path
$work = Join-Path ([IO.Path]::GetTempPath()) "evo-setup-$PID"
$stage = "$work/stage"
New-Item -ItemType Directory -Force $stage, $Out | Out-Null
$Out = (Resolve-Path $Out).Path
try {
  $tool = "$work/inno-setup.exe"
  $tag = "is-" + $innoVersion.Replace(".", "_")
  Invoke-WebRequest -MaximumRetryCount 3 -RetryIntervalSec 5 -OutFile $tool `
    "https://github.com/jrsoftware/issrc/releases/download/$tag/innosetup-$innoVersion-x64.exe"
  $hash = (Get-FileHash -Algorithm SHA256 $tool).Hash
  if ($hash -ne $innoSha256) { throw "Inno Setup の SHA256 が違う: $hash" }
  $sig = Get-AuthenticodeSignature $tool
  if ($sig.Status -ne "Valid" -or $sig.SignerCertificate.Subject -notmatch "CN=Pyrsys B\.V\.") {
    throw "Inno Setup の署名が違う: $($sig.Status) $($sig.SignerCertificate.Subject)"
  }
  # 登録を残さない形で入れる
  $p = Start-Process -Wait -PassThru $tool -ArgumentList `
    "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CURRENTUSER", "/PORTABLE=1", "/DIR=`"$work\inno`""
  if ($p.ExitCode -ne 0) { throw "Inno Setup を入れられない: $($p.ExitCode)" }

  Copy-Item $Exe "$stage/evoeditor.exe"
  Copy-Item $Notices "$stage/THIRD-PARTY-NOTICES"
  Copy-Item "$root/LICENSE-MIT", "$root/LICENSE-APACHE", "$root/README.md" $stage
  # インストーラーで入れた印 (設定の場所と更新の扱いを変える)
  [IO.File]::WriteAllText("$stage/package-type", "setup`n")

  $name = "evoeditor-v$Version-x86_64-pc-windows-msvc-setup"
  & "$work/inno/ISCC.exe" /Qp "/DAppVersion=$Version" "/DStage=$stage" "/DOut=$Out" "/DName=$name" "$PSScriptRoot/windows.iss"
  if ($LASTEXITCODE -ne 0) { throw "インストーラーを作れない: $LASTEXITCODE" }
} finally {
  Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

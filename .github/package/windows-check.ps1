# できたインストーラーで、入れる、上書きする、消す、を確かめる (06 §9.5、ADR-0110)。
#   windows-check.ps1 <インストーラー> <版 (vなし)>
# 利用者の PATH と設定の場所を書き換えるので、使い捨ての CI の環境だけで動かす。
param([string]$Setup, [string]$Version)
$ErrorActionPreference = "Stop"
if (-not $env:CI) { throw "CI の環境だけで動かす" }
$Setup = (Resolve-Path $Setup).Path
$app = "$env:LOCALAPPDATA\Programs\evoeditor"
$exe = "$app\evoeditor.exe"
$config = "$env:APPDATA\evoeditor"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{06F1E931-7A49-475F-9E0D-699E5D453F20}_is1"
$menus = "HKCU:\Software\Classes\*\shell\evoeditor", "HKCU:\Software\Classes\Directory\shell\evoeditor"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\evoeditor.lnk"

function Check([string]$what, [bool]$ok) {
  if (-not $ok) { throw "合わない: $what" }
  Write-Host "ok: $what"
}
function Run([string]$file, [string[]]$more) {
  # evoeditor の更新 (evo-app の update) と同じ引数
  $list = @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART") + $more
  (Start-Process -Wait -PassThru $file -ArgumentList $list).ExitCode
}
function UserPath {
  $k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment")
  $k.GetValue("Path", "", "DoNotExpandEnvironmentNames")
}
function SetUserPath([string]$v) {
  $k = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("Environment")
  $k.SetValue("Path", $v, "ExpandString")
}
function InPath { @((UserPath).Split(";") | Where-Object { $_ -eq $app }).Count }
function Menus { @($menus | Where-Object { Test-Path -LiteralPath "$_\command" }).Count }
# アンインストーラーは自分の写しを起こして先に終わるので、登録が消えるまで待つ
function Uninstall {
  $code = Run "$app\unins000.exe" @()
  for ($i = 0; $i -lt 60 -and $code -eq 0 -and ((Test-Path $uninstallKey) -or (Test-Path $app)); $i++) {
    Start-Sleep -Milliseconds 500
  }
  $code
}

# ほかの項目の書き方 (変数、空の項目、日本語) が変わらないことも見る
$before = "%USERPROFILE%\bin;;C:\道具;" + (UserPath)
SetUserPath $before

Write-Host "--- 入れる"
Check "入れられる" ((Run $Setup @()) -eq 0)
Check "登録の版" ((Get-ItemProperty $uninstallKey).DisplayVersion -eq $Version)
Check "PATH に1つだけ入る" ((InPath) -eq 1)
Check "PATH のほかの項目が変わらない" ((UserPath).StartsWith($before.TrimEnd(";")))
Check "スタートメニューに入る" (Test-Path $link)
Check "右クリックのメニューは付けない" ((Menus) -eq 0)
$v = & $exe --version | Out-String
Write-Host $v
Check "版" ($v -match "evoeditor $([regex]::Escape($Version))\s")
Check "設定の場所が %APPDATA%" ($v.Contains($config) -and -not $v.Contains("evoeditor-config"))

Write-Host "--- 動いている間に上書きする"
New-Item -ItemType Directory -Force $config | Out-Null
Set-Content "$config\config.toml" "[ui]`nlanguage = `"ja`""
$running = Start-Process -PassThru $exe
Start-Sleep 2
Check "evoeditor が動いている" (-not $running.HasExited)
Check "消すのは断る" ((Run "$app\unins000.exe" @()) -ne 0)
Check "断った後も残る" ((Test-Path $exe) -and (Test-Path $uninstallKey) -and (InPath) -eq 1)
Check "上書きできる" ((Run $Setup @("/TASKS=path,menu")) -eq 0)
Check "動いている evoeditor を閉じない" (-not $running.HasExited)
Check "前の実行ファイルは .old になる" ((Test-Path "$exe.old") -and (Test-Path $exe))
Check "右クリックのメニューが付く" ((Menus) -eq 2)
Check "PATH は1つのまま" ((InPath) -eq 1)

Write-Host "--- 前の版も今の版も動いているときは、何も変えずに断る"
$second = Start-Process -PassThru $exe
Start-Sleep 2
Check "2つ目が動いている" (-not $second.HasExited -and -not $running.HasExited)
Check "上書きを断る" ((Run $Setup @()) -eq 7)
Check "実行ファイルが残る" ((Test-Path $exe) -and (Test-Path "$exe.old"))
$running, $second | Stop-Process -Force
$running, $second | Wait-Process -ErrorAction SilentlyContinue

Write-Host "--- 選んだものを覚えて上書きする"
Check "上書きできる" ((Run $Setup @()) -eq 0)
Check "右クリックのメニューが残る" ((Menus) -eq 2)
Check "選び直すと外れる" ((Run $Setup @("/TASKS=")) -eq 0 -and (Menus) -eq 0 -and (InPath) -eq 0)
Check "PATH が元に戻る" ((UserPath).TrimEnd(";") -eq $before.TrimEnd(";"))
Check "もう一度付ける" ((Run $Setup @("/TASKS=path,menu")) -eq 0 -and (Menus) -eq 2 -and (InPath) -eq 1)
Check "設定が残る" ((Get-Content -Raw "$config\config.toml") -match 'language = "ja"')

Write-Host "--- 消す"
Check "消せる" ((Uninstall) -eq 0)
Check "ファイルが残らない" (-not (Test-Path $app))
Check "登録が残らない" (-not (Test-Path $uninstallKey) -and -not (Test-Path $link) -and (Menus) -eq 0)
Check "PATH が元に戻る" ((UserPath).TrimEnd(";") -eq $before.TrimEnd(";"))
Check "設定は残る" (Test-Path "$config\config.toml")
Write-Host "インストーラーの確認が終わった"

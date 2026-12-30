; Windows のインストーラー (06 §9.5、ADR-0110)。windows-setup.ps1 が ISCC に渡す。
; 渡すもの: AppVersion (vなしの版)、Stage (入れるファイルのフォルダ)、Out (出力のフォルダ)、Name (出力の名前)
#define Root AddBackslash(SourcePath) + "..\.."

[Setup]
; この番号を変えると、前の版の上書きにならず別のアプリになる。変えない
AppId={{06F1E931-7A49-475F-9E0D-699E5D453F20}
AppName=evoeditor
AppVersion={#AppVersion}
AppPublisher=hiromimie
AppPublisherURL=https://evoeditor.evoref.com/
AppSupportURL=https://github.com/hiromimie/evoeditor/issues
AppUpdatesURL=https://github.com/hiromimie/evoeditor/releases
AppCopyright=Copyright (c) 2026 hiromimie
VersionInfoVersion={#AppVersion}
; 利用者ごとに入れる。管理者の権限を求めない
PrivilegesRequired=lowest
DefaultDirName={autopf}\evoeditor
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; 動いている evoeditor を閉じさせない (未保存の文書があるため)。入れ替え方は下の PrepareToInstall
CloseApplications=no
ChangesEnvironment=yes
ChangesAssociations=yes
UninstallDisplayName=evoeditor
UninstallDisplayIcon={app}\evoeditor.exe
SetupIconFile={#Root}\bins\evoeditor\evoeditor.ico
WizardStyle=modern
ShowLanguageDialog=no
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Out}
OutputBaseFilename={#Name}

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"

[CustomMessages]
en.TaskPath=Add evoeditor to PATH, so that you can type "evoeditor" in a terminal
ja.TaskPath=端末で「evoeditor」と入力して起動できるようにする (PATH に加える)
en.TaskMenu=Add "Open with evoeditor" to the right-click menu of files and folders
ja.TaskMenu=ファイルとフォルダの右クリックのメニューに「evoeditor で開く」を加える
en.OpenWith=Open with evoeditor
ja.OpenWith=evoeditor で開く
en.CloseFirst=evoeditor is running and its program file cannot be replaced. Close every evoeditor window, and then try again.
ja.CloseFirst=evoeditor が動いているため、実行ファイルを入れ替えられません。evoeditor をすべて閉じてから、もう一度やり直してください。
en.CloseBeforeUninstall=evoeditor is running. Close every evoeditor window, and then uninstall it again.
ja.CloseBeforeUninstall=evoeditor が動いています。evoeditor をすべて閉じてから、もう一度アンインストールしてください。

[Tasks]
Name: "path"; Description: "{cm:TaskPath}"
Name: "menu"; Description: "{cm:TaskMenu}"; Flags: unchecked

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\evoeditor"; Filename: "{app}\evoeditor.exe"; WorkingDir: "{%USERPROFILE}"

[Registry]
; 上書きのときに選択を外したら、前に付けたものを消す
Root: HKCU; Subkey: "Software\Classes\*\shell\evoeditor"; ValueType: none; Flags: deletekey dontcreatekey; Tasks: not menu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\evoeditor"; ValueType: none; Flags: deletekey dontcreatekey; Tasks: not menu
Root: HKCU; Subkey: "Software\Classes\*\shell\evoeditor"; ValueType: string; ValueData: "{cm:OpenWith}"; Flags: uninsdeletekey; Tasks: menu
Root: HKCU; Subkey: "Software\Classes\*\shell\evoeditor"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\evoeditor.exe"; Tasks: menu
Root: HKCU; Subkey: "Software\Classes\*\shell\evoeditor\command"; ValueType: string; ValueData: """{app}\evoeditor.exe"" ""%1"""; Tasks: menu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\evoeditor"; ValueType: string; ValueData: "{cm:OpenWith}"; Flags: uninsdeletekey; Tasks: menu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\evoeditor"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\evoeditor.exe"; Tasks: menu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\evoeditor\command"; ValueType: string; ValueData: """{app}\evoeditor.exe"" ""%1"""; Tasks: menu

[UninstallDelete]
Type: files; Name: "{app}\evoeditor.exe.old"

[Code]
var
  Exe, Old: String;
  Moved: Boolean;

{ 動いている実行ファイルは、書き込みで開けない }
function InUse(const Name: String): Boolean;
var
  S: TFileStream;
begin
  Result := False;
  if not FileExists(Name) then
    Exit;
  try
    S := TFileStream.Create(Name, fmOpenReadWrite or fmShareExclusive);
    S.Free;
  except
    Result := True;
  end;
end;

{ 動いている evoeditor を閉じずに入れ替える。動いている実行ファイルも名前は変えられるので、
  .old にして場所を空ける。.old は evoeditor が次に起動したときに消す (06 §6.9) }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  Exe := ExpandConstant('{app}\evoeditor.exe');
  Old := Exe + '.old';
  DeleteFile(Old);
  if InUse(Exe) then begin
    { 前の版もまだ動いていると .old が残り、名前を変えられない }
    Moved := RenameFile(Exe, Old);
    if not Moved then
      Result := CustomMessage('CloseFirst');
  end;
end;

{ 途中でやめたか失敗して新しい実行ファイルがなければ、元に戻す }
procedure DeinitializeSetup();
begin
  if Moved then
    if not FileExists(Exe) then
      RenameFile(Old, Exe);
end;

{ 利用者の PATH を変える。ほかの項目は、並びも書き方も変えない }
procedure ChangePath(const Add: Boolean);
var
  Dir, Paths: String;
  P: Integer;
begin
  Dir := ExpandConstant('{app}');
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Paths) then begin
    { 値はあるのに読めないときは、消してしまわないよう何もしない }
    if RegValueExists(HKCU, 'Environment', 'Path') then
      Exit;
    Paths := '';
  end;
  P := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';');
  if Add and (P = 0) then begin
    if Paths <> '' then
      if Copy(Paths, Length(Paths), 1) <> ';' then
        Paths := Paths + ';';
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Paths + Dir);
  end else if not Add and (P > 0) then begin
    if P > 1 then
      Delete(Paths, P - 1, Length(Dir) + 1)
    else
      Delete(Paths, 1, Length(Dir) + 1);
    if Paths = '' then
      RegDeleteValue(HKCU, 'Environment', 'Path')
    else
      RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Paths);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    ChangePath(WizardIsTaskSelected('path'));
end;

function InitializeUninstall(): Boolean;
begin
  Exe := ExpandConstant('{app}\evoeditor.exe');
  Result := not InUse(Exe) and not InUse(Exe + '.old');
  if not Result then
    SuppressibleMsgBox(CustomMessage('CloseBeforeUninstall'), mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    ChangePath(False);
end;

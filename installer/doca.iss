; To build: cargo build --release && ISCC installer\doca.iss  ->  target\installer\Doca-Setup-<version>.exe
#define Version "0.15.0"

[Setup]
AppId={{7C0B8F5E-3D0A-4E0E-9E55-D0CA00000001}
AppName=Doca
AppVersion={#Version}
VersionInfoVersion={#Version}
; The same folder as `start::placement()`: outside it Doca does not start with Windows.
DefaultDirName={localappdata}\Programs\Doca
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.22000
CloseApplications=no
ChangesAssociations=yes
OutputDir=..\target\installer
OutputBaseFilename=Doca-Setup-{#Version}
SetupIconFile=doca.ico
UninstallDisplayIcon={app}\doca.ico
WizardStyle=modern
; The one of Windows; without a translation, the first in the list.
ShowLanguageDialog=no
SolidCompression=yes

[Languages]
; Only newer versions of Inno Setup bring Chinese; this is the same file.
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "zh"; MessagesFile: "ChineseSimplified.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"

[CustomMessages]
en.OpenNow=Open Doca now
ptbr.OpenNow=Abrir a Doca agora
es.OpenNow=Abrir Doca ahora
fr.OpenNow=Ouvrir Doca maintenant
de.OpenNow=Doca jetzt öffnen
ja.OpenNow=今すぐ Doca を開く
zh.OpenNow=立即打开 Doca
ko.OpenNow=지금 Doca 열기
en.DidNotClose=The running Doca did not close. Quit it from the right-click menu and try again.
ptbr.DidNotClose=A Doca que está aberta não fechou. Saia dela pelo menu do botão direito e tente de novo.
es.DidNotClose=La Doca abierta no se cerró. Sal de ella desde el menú del botón derecho e inténtalo de nuevo.
fr.DidNotClose=La Doca ouverte ne s'est pas fermée. Quittez-la depuis le menu du clic droit et réessayez.
de.DidNotClose=Die laufende Doca wurde nicht beendet. Beenden Sie sie über das Rechtsklickmenü und versuchen Sie es erneut.
ja.DidNotClose=実行中の Doca が終了しませんでした。右クリック メニューから終了して、もう一度お試しください。
zh.DidNotClose=正在运行的 Doca 未关闭。请从右键菜单退出后重试。
ko.DidNotClose=실행 중인 Doca가 닫히지 않았습니다. 마우스 오른쪽 단추 메뉴에서 종료한 후 다시 시도하세요.
en.NothingRemoved=Doca did not close, or the Windows taskbar did not come back. Nothing was removed; try again.
ptbr.NothingRemoved=A Doca não fechou ou a barra do Windows não voltou. Nada foi removido; tente de novo.
es.NothingRemoved=Doca no se cerró o la barra de Windows no volvió. No se quitó nada; inténtalo de nuevo.
fr.NothingRemoved=Doca ne s'est pas fermée ou la barre de Windows n'est pas revenue. Rien n'a été supprimé ; réessayez.
de.NothingRemoved=Doca wurde nicht beendet oder die Windows-Taskleiste ist nicht zurückgekehrt. Es wurde nichts entfernt; versuchen Sie es erneut.
ja.NothingRemoved=Doca が終了しなかったか、Windows のタスクバーが元に戻りませんでした。何も削除していません。もう一度お試しください。
zh.NothingRemoved=Doca 未关闭，或 Windows 任务栏未恢复。未删除任何内容，请重试。
ko.NothingRemoved=Doca가 닫히지 않았거나 Windows 작업 표시줄이 복원되지 않았습니다. 아무것도 제거하지 않았습니다. 다시 시도하세요.

[Files]
Source: "..\target\release\doca.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "doca.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\compose\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\compose\fonts\VT323-OFL.txt"; DestDir: "{app}"; Flags: ignoreversion

; Only for whoever installed it. Opening a .doca shows the item in the store and installs nothing.
[Registry]
Root: HKCU; Subkey: "Software\Classes\.doca"; ValueType: string; ValueData: "Doca.Item"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Doca.Item"; ValueType: string; ValueData: "Doca"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Doca.Item\DefaultIcon"; ValueType: string; ValueData: "{app}\doca.ico"
Root: HKCU; Subkey: "Software\Classes\Doca.Item\shell\open\command"; ValueType: string; ValueData: """{app}\doca.exe"" ""%1"""

[Icons]
Name: "{autoprograms}\Doca"; Filename: "{app}\doca.exe"; IconFilename: "{app}\doca.ico"

[Run]
Filename: "{app}\doca.exe"; Description: "{cm:OpenNow}"; Flags: nowait postinstall

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\Doca"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  ExtractTemporaryFile('doca.exe');
  if not Exec(ExpandConstant('{tmp}\doca.exe'), '--sair', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    Result := CustomMessage('DidNotClose');
end;

var
  Installed: Boolean;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then
    Installed := True;
end;

// In an update Doca is already closed: if something failed, the one that was there comes back and tells the person.
procedure DeinitializeSetup();
var
  Code: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{localappdata}\Programs\Doca\doca.exe');
  if WizardSilent and not Installed and FileExists(Exe) then
    Exec(Exe, '--nao-atualizou', '', SW_SHOWNORMAL, ewNoWait, Code);
end;

// Before deleting anything: without this the person could be left with no taskbar at all.
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Code: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\doca.exe');
  if (Step = usUninstall) and FileExists(Exe) then
    if not Exec(Exe, '--desinstalar', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    begin
      SuppressibleMsgBox(CustomMessage('NothingRemoved'), mbError, MB_OK, IDOK);
      Abort;
    end;
end;

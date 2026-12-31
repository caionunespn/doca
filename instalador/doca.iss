; Gerar: cargo build --release && ISCC instalador\doca.iss  ->  target\instalador\Doca-Setup-<versão>.exe
#define Versao "0.15.0"

[Setup]
AppId={{7C0B8F5E-3D0A-4E0E-9E55-D0CA00000001}
AppName=Doca
AppVersion={#Versao}
VersionInfoVersion={#Versao}
; O mesmo lugar de `inicio::lugar()`: fora dele a Doca não se liga ao início do Windows.
DefaultDirName={localappdata}\Programs\Doca
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.22000
CloseApplications=no
ChangesAssociations=yes
OutputDir=..\target\instalador
OutputBaseFilename=Doca-Setup-{#Versao}
SetupIconFile=doca.ico
UninstallDisplayIcon={app}\doca.ico
WizardStyle=modern
; A do Windows; sem tradução, a primeira da lista.
ShowLanguageDialog=no
SolidCompression=yes

[Languages]
; O chinês vem com o Inno Setup só nas versões mais novas; este é o mesmo arquivo.
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "zh"; MessagesFile: "ChineseSimplified.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"

[CustomMessages]
en.Abrir=Open Doca now
ptbr.Abrir=Abrir a Doca agora
es.Abrir=Abrir Doca ahora
fr.Abrir=Ouvrir Doca maintenant
de.Abrir=Doca jetzt öffnen
ja.Abrir=今すぐ Doca を開く
zh.Abrir=立即打开 Doca
ko.Abrir=지금 Doca 열기
en.NaoFechou=The running Doca did not close. Quit it from the right-click menu and try again.
ptbr.NaoFechou=A Doca que está aberta não fechou. Saia dela pelo menu do botão direito e tente de novo.
es.NaoFechou=La Doca abierta no se cerró. Sal de ella desde el menú del botón derecho e inténtalo de nuevo.
fr.NaoFechou=La Doca ouverte ne s'est pas fermée. Quittez-la depuis le menu du clic droit et réessayez.
de.NaoFechou=Die laufende Doca wurde nicht beendet. Beenden Sie sie über das Rechtsklickmenü und versuchen Sie es erneut.
ja.NaoFechou=実行中の Doca が終了しませんでした。右クリック メニューから終了して、もう一度お試しください。
zh.NaoFechou=正在运行的 Doca 未关闭。请从右键菜单退出后重试。
ko.NaoFechou=실행 중인 Doca가 닫히지 않았습니다. 마우스 오른쪽 단추 메뉴에서 종료한 후 다시 시도하세요.
en.NadaRemovido=Doca did not close, or the Windows taskbar did not come back. Nothing was removed; try again.
ptbr.NadaRemovido=A Doca não fechou ou a barra do Windows não voltou. Nada foi removido; tente de novo.
es.NadaRemovido=Doca no se cerró o la barra de Windows no volvió. No se quitó nada; inténtalo de nuevo.
fr.NadaRemovido=Doca ne s'est pas fermée ou la barre de Windows n'est pas revenue. Rien n'a été supprimé ; réessayez.
de.NadaRemovido=Doca wurde nicht beendet oder die Windows-Taskleiste ist nicht zurückgekehrt. Es wurde nichts entfernt; versuchen Sie es erneut.
ja.NadaRemovido=Doca が終了しなかったか、Windows のタスクバーが元に戻りませんでした。何も削除していません。もう一度お試しください。
zh.NadaRemovido=Doca 未关闭，或 Windows 任务栏未恢复。未删除任何内容，请重试。
ko.NadaRemovido=Doca가 닫히지 않았거나 Windows 작업 표시줄이 복원되지 않았습니다. 아무것도 제거하지 않았습니다. 다시 시도하세요.

[Files]
Source: "..\target\release\doca.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "doca.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENCAS.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\compose\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\compose\fonts\VT323-OFL.txt"; DestDir: "{app}"; Flags: ignoreversion

; Só para quem instalou; abrir um .doca mostra o item na loja e não instala nada.
[Registry]
Root: HKCU; Subkey: "Software\Classes\.doca"; ValueType: string; ValueData: "Doca.Item"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Doca.Item"; ValueType: string; ValueData: "Doca"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Doca.Item\DefaultIcon"; ValueType: string; ValueData: "{app}\doca.ico"
Root: HKCU; Subkey: "Software\Classes\Doca.Item\shell\open\command"; ValueType: string; ValueData: """{app}\doca.exe"" ""%1"""

[Icons]
Name: "{autoprograms}\Doca"; Filename: "{app}\doca.exe"; IconFilename: "{app}\doca.ico"

[Run]
Filename: "{app}\doca.exe"; Description: "{cm:Abrir}"; Flags: nowait postinstall

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\Doca"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Codigo: Integer;
begin
  ExtractTemporaryFile('doca.exe');
  if not Exec(ExpandConstant('{tmp}\doca.exe'), '--sair', '', SW_HIDE, ewWaitUntilTerminated, Codigo) or (Codigo <> 0) then
    Result := CustomMessage('NaoFechou');
end;

var
  Instalou: Boolean;

procedure CurStepChanged(Passo: TSetupStep);
begin
  if Passo = ssPostInstall then
    Instalou := True;
end;

// Numa atualização a Doca já foi fechada: se algo falhou, volta a que estava, que avisa a pessoa.
procedure DeinitializeSetup();
var
  Codigo: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{localappdata}\Programs\Doca\doca.exe');
  if WizardSilent and not Instalou and FileExists(Exe) then
    Exec(Exe, '--nao-atualizou', '', SW_SHOWNORMAL, ewNoWait, Codigo);
end;

// Antes de apagar qualquer coisa: sem isto a pessoa poderia ficar sem barra nenhuma.
procedure CurUninstallStepChanged(Passo: TUninstallStep);
var
  Codigo: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\doca.exe');
  if (Passo = usUninstall) and FileExists(Exe) then
    if not Exec(Exe, '--desinstalar', '', SW_HIDE, ewWaitUntilTerminated, Codigo) or (Codigo <> 0) then
    begin
      SuppressibleMsgBox(CustomMessage('NadaRemovido'), mbError, MB_OK, IDOK);
      Abort;
    end;
end;

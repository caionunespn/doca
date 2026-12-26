; Gerar: cargo build --release && ISCC instalador\doca.iss  ->  target\instalador\Doca-Setup-<versão>.exe
#define Versao "0.11.0"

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
OutputDir=..\target\instalador
OutputBaseFilename=Doca-Setup-{#Versao}
SetupIconFile=doca.ico
UninstallDisplayIcon={app}\doca.ico
WizardStyle=modern
SolidCompression=yes

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Files]
Source: "..\target\release\doca.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "doca.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENCAS.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\compose\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Doca"; Filename: "{app}\doca.exe"; IconFilename: "{app}\doca.ico"

[Run]
Filename: "{app}\doca.exe"; Description: "Abrir a Doca agora"; Flags: nowait postinstall

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\Doca"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Codigo: Integer;
begin
  ExtractTemporaryFile('doca.exe');
  if not Exec(ExpandConstant('{tmp}\doca.exe'), '--sair', '', SW_HIDE, ewWaitUntilTerminated, Codigo) or (Codigo <> 0) then
    Result := 'A Doca que está aberta não fechou. Saia dela pelo menu do botão direito e tente de novo.';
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
      SuppressibleMsgBox('A Doca não fechou ou a barra do Windows não voltou. Nada foi removido; tente de novo.', mbError, MB_OK, IDOK);
      Abort;
    end;
end;

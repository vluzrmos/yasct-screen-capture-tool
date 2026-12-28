#ifndef MyAppVersion
  #define MyAppVersion "0.2.0"
#endif

#define MyAppName "YASCT — Yet Another Screen Capture Tool"
#define MyAppShortName "YASCT"
#define MyAppPublisher "vluzrmos"
#define MyAppURL "https://github.com/vluzrmos/yasct-screen-capture-tool"
#define MyAppExeName "yasct.exe"

[Setup]
AppId={{6D4A9C12-8F3B-4E7A-A219-5C8B3E4D7F10}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppShortName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\Programs\YASCT
DefaultGroupName={#MyAppShortName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=yasct-setup-x64
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
AppMutex=Local\YasctSingleInstanceMutex
CloseApplications=yes
RestartApplications=yes

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "startup"; Description: "Iniciar com o Windows"; GroupDescription: "Opções adicionais:"
Name: "desktopicon"; Description: "Criar atalho na Área de Trabalho"; GroupDescription: "Opções adicionais:"; Flags: unchecked

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppShortName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppShortName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; O app lê StartWithWindows ao abrir e sincroniza a chave Run. A escolha feita aqui precisa ser
; gravada nos dois lugares, senão o app reativaria a inicialização na primeira execução.
Root: HKCU; Subkey: "Software\YASCT"; ValueType: dword; ValueName: "StartWithWindows"; ValueData: "1"; Tasks: startup; Check: ShouldApplyStartupChoice
Root: HKCU; Subkey: "Software\YASCT"; ValueType: dword; ValueName: "StartWithWindows"; ValueData: "0"; Tasks: not startup; Check: ShouldApplyStartupChoice
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "YASCT"; ValueData: """{app}\{#MyAppExeName}"""; Tasks: startup; Check: ShouldApplyStartupChoice
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "YASCT"; Flags: deletevalue; Tasks: not startup; Check: ShouldApplyStartupChoice
; Remove a inicialização automática ao desinstalar, mesmo quando ativada pelo menu do app
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "YASCT"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Abrir {#MyAppShortName} na bandeja do sistema"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#MyAppExeName}"; Flags: nowait skipifnotsilent

[Code]
var
  ApplyStartupChoice: Boolean;

function InitializeSetup(): Boolean;
begin
  // Atualizações silenciosas preservam a preferência já definida no app.
  // Calculado uma única vez: as próprias entradas de [Registry] criam o valor consultado.
  ApplyStartupChoice := (not WizardSilent()) or
    (not RegValueExists(HKEY_CURRENT_USER, 'Software\YASCT', 'StartWithWindows'));
  Result := True;
end;

function ShouldApplyStartupChoice(): Boolean;
begin
  Result := ApplyStartupChoice;
end;

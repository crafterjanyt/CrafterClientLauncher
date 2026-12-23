; Inno Setup Script für den Crafter Launcher
#define AppName "Crafter Launcher"
#ifndef AppVersion
  #define AppVersion "0.7.0"
#endif
#define AppExe "crafter-launcher.exe"

[Setup]
AppId={{B7C1E3A2-5D4F-4E8A-9C21-0A1B2C3D4E5F}
AppName={#AppName}
AppVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=output
OutputBaseFilename=CrafterLauncher-Setup-{#AppVersion}
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\icon.ico
Compression=zip
SolidCompression=no
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "Desktop-Verknüpfung erstellen"; GroupDescription: "Zusätzliche Symbole:"; Check: IsFreshInstall

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion nocompression
Source: "..\assets\icon.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; Ist der Launcher schon installiert, bleiben vorhandene Verknüpfungen unangetastet (auch umbenannte oder gelöschte auf dem Desktop)
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\icon.ico"; Check: NeedStartMenuIcon
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\icon.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{#AppName} starten"; Flags: nowait postinstall skipifsilent
; Nach einem automatischen Update (Launcher ruft Setup mit /UPDATE=1 auf) den Launcher wieder starten
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser; Check: IsAutoUpdate

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{B7C1E3A2-5D4F-4E8A-9C21-0A1B2C3D4E5F}_is1';

var
  WasInstalled: Boolean;

function InitializeSetup: Boolean;
begin
  // vor der Installation merken, ob es schon eine gibt (für alle Benutzer oder nur diesen)
  WasInstalled := RegKeyExists(HKCU, UninstallKey) or RegKeyExists(HKLM, UninstallKey);
  Result := True;
end;

function IsFreshInstall: Boolean;
begin
  Result := not WasInstalled;
end;

// Der Startmenü-Eintrag wird bei einem Update nur neu angelegt, wenn er fehlt
function NeedStartMenuIcon: Boolean;
begin
  Result := IsFreshInstall or not FileExists(ExpandConstant('{group}\{#AppName}.lnk'));
end;

function IsAutoUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

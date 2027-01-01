#ifndef MyAppVersion
  #define MyAppVersion "0.4.0"
#endif
#ifndef MyBinaryPath
  #define MyBinaryPath "..\target\release\tinyasr-studio.exe"
#endif

[Setup]
AppId={{8F6A9C31-4C5E-4B12-9B2D-7C8A6E1F2A90}
AppName=TinyASR Studio
AppVersion={#MyAppVersion}
AppVerName=TinyASR Studio v{#MyAppVersion}
AppPublisher=TinyASR Studio Contributors
AppPublisherURL=https://github.com/b1mabrouk/tinyasr-studio
AppSupportURL=https://github.com/b1mabrouk/tinyasr-studio/issues
AppUpdatesURL=https://github.com/b1mabrouk/tinyasr-studio/releases
DefaultDirName={autopf}\TinyASR Studio
DefaultGroupName=TinyASR Studio
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\tinyasr-studio.exe
OutputDir=..\dist
OutputBaseFilename=TinyASR-Studio-Setup-x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "arabic"; MessagesFile: "compiler:Languages\Arabic.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#MyBinaryPath}"; DestDir: "{app}"; DestName: "tinyasr-studio.exe"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\TinyASR Studio"; Filename: "{app}\tinyasr-studio.exe"
Name: "{autodesktop}\TinyASR Studio"; Filename: "{app}\tinyasr-studio.exe"; Tasks: desktopicon
Name: "{autoprograms}\Uninstall TinyASR Studio"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\tinyasr-studio.exe"; Description: "{cm:LaunchProgram,TinyASR Studio}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\tinyasr-studio.exe"; Flags: nowait postinstall runasoriginaluser; Check: IsAutoUpdate

[Code]
function IsAutoUpdate: Boolean;
begin
  Result := ExpandConstant('{param:AUTOUPDATE|0}') = '1';
end;

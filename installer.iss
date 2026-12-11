
#define MyAppName "Screen Time"
#define MyAppVersion "2.0.0"

[Setup]
AppId={{9B44A021-7A62-4E2D-91C1-5F83E2A4D610}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher=Screen Time
DefaultDirName={localappdata}\Programs\ScreenTime
DefaultGroupName=Screen Time
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=installer
OutputBaseFilename=ScreenTime-v2-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
[Files]
Source: "target\release\screentime.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "redist\VC_redist.x64.exe"; DestDir: "{tmp}"; Flags: deleteafterinstall

[Icons]
Name: "{autoprograms}\Screen Time"; Filename: "{app}\screentime.exe"
Name: "{autodesktop}\Screen Time"; Filename: "{app}\screentime.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "ScreenTime"; ValueData: """{app}\screentime.exe"" --background"; Flags: uninsdeletevalue

[Run]
Filename: "{tmp}\VC_redist.x64.exe"; Parameters: "/install /quiet /norestart"; StatusMsg: "Installing Microsoft Visual C++ Runtime..."; Flags: waituntilterminated
Filename: "{app}\screentime.exe"; Description: "Launch Screen Time"; Flags: postinstall nowait skipifsilent

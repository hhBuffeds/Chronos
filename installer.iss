; Build with Inno Setup, after: cargo build --release
[Setup]
AppId=ChronosTimeTracker
AppName=Chronos
AppVersion=1.0.0
DefaultDirName={localappdata}\Programs\Chronos
DefaultGroupName=Chronos
PrivilegesRequired=lowest
AppMutex=ChronosTracker
SetupIconFile=assets\chronos.ico
UninstallDisplayIcon={app}\chronos.exe
OutputDir=dist
OutputBaseFilename=Chronos-Setup-1.0.0

[Tasks]
Name: "startup"; Description: "Start Chronos with Windows"
Name: "desktop"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "target\release\chronos.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "assets\Inter-LICENSE.txt"; DestDir: "{app}"

[Icons]
Name: "{group}\Chronos"; Filename: "{app}\chronos.exe"
Name: "{userdesktop}\Chronos"; Filename: "{app}\chronos.exe"; Tasks: desktop

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Chronos"; ValueData: """{app}\chronos.exe"""; Tasks: startup
; Remove the startup entry on uninstall, however it was turned on.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Chronos"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\chronos.exe"; Description: "Start Chronos"; Flags: nowait postinstall skipifsilent

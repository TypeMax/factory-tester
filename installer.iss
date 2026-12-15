; Windows installer for the factory key tester (Inno Setup 6).
; Built by .github/workflows/factory-tester.yml:
;   iscc /DAppVersion=1.0.1 /DExeDir=<folder with the exe> installer.iss
;
; Installs for the current Windows user, so no administrator password is
; needed: %LOCALAPPDATA%\Programs\TypeMax Factory Tester. Start menu and
; desktop shortcuts; optionally starts with Windows. Uninstall from
; Settings > Apps. Test logs stay in Documents\TypeMax test logs.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef ExeDir
  #define ExeDir "target\x86_64-pc-windows-msvc\release"
#endif

[Setup]
; Task texts are in Chinese and English (the file is saved as UTF-8 with a BOM so Inno Setup reads it as UTF-8).
AppId={{6F1C2A57-8E3B-4C1D-9A7E-2B5D3F4E8C10}
AppName=TypeMax Factory Tester
AppVersion={#AppVersion}
AppPublisher=TypeMax
DefaultDirName={autopf}\TypeMax Factory Tester
DefaultGroupName=TypeMax
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
OutputBaseFilename=TypeMax-Factory-Tester-Setup-{#AppVersion}
OutputDir=pkg-installer
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\typemax-factory-tester.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Tasks]
Name: "desktopicon"; Description: "桌面快捷方式 Desktop shortcut"; GroupDescription: "快捷方式 Shortcuts:"
Name: "startup"; Description: "开机自动启动 Start the tester when Windows starts"; GroupDescription: "快捷方式 Shortcuts:"

[Files]
Source: "{#ExeDir}\typemax-factory-tester.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\TypeMax Factory Tester"; Filename: "{app}\typemax-factory-tester.exe"
Name: "{autodesktop}\TypeMax Factory Tester"; Filename: "{app}\typemax-factory-tester.exe"; Tasks: desktopicon
Name: "{userstartup}\TypeMax Factory Tester"; Filename: "{app}\typemax-factory-tester.exe"; Tasks: startup

[Run]
Filename: "{app}\typemax-factory-tester.exe"; Description: "立即启动 Start the tester now"; Flags: nowait postinstall skipifsilent

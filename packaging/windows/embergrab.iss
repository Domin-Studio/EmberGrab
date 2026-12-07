; Inno Setup script for the EmberGrab Windows installer.
; Built by .github/workflows/release.yml:
;   ISCC /DAppVersion=0.1.0 /DIconFile=<path to embergrab.ico> /DOutputDir=<dist> embergrab.iss
;
; Installs per user (no admin rights needed) into %LOCALAPPDATA%\Programs\EmberGrab,
; adds a Start-menu shortcut and an uninstaller. Settings, history and downloaded
; components in %APPDATA% / %LOCALAPPDATA%\Domin-Studio\EmberGrab are kept on uninstall.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\target\release"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

[Setup]
AppId={{8E3B1C52-5D2A-4C1E-9B7F-3A6E2D4F1B90}
AppName=EmberGrab
AppVersion={#AppVersion}
AppVerName=EmberGrab {#AppVersion}
AppPublisher=Domin-Studio
AppPublisherURL=https://github.com/Domin-Studio/EmberGrab
AppSupportURL=https://github.com/Domin-Studio/EmberGrab/issues
AppUpdatesURL=https://github.com/Domin-Studio/EmberGrab/releases
VersionInfoVersion={#AppVersion}
VersionInfoCompany=Domin-Studio
VersionInfoDescription=EmberGrab installer
DefaultDirName={autopf}\EmberGrab
DefaultGroupName=EmberGrab
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutputDir}
OutputBaseFilename=EmberGrab-{#AppVersion}-setup-x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\..\LICENSE-MIT
UninstallDisplayIcon={app}\embergrab.exe
UninstallDisplayName=EmberGrab
CloseApplications=yes
#ifdef IconFile
SetupIconFile={#IconFile}
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "polish"; MessagesFile: "compiler:Languages\Polish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\embergrab.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENCES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\EmberGrab"; Filename: "{app}\embergrab.exe"
Name: "{autodesktop}\EmberGrab"; Filename: "{app}\embergrab.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\embergrab.exe"; Description: "{cm:LaunchProgram,EmberGrab}"; Flags: nowait postinstall skipifsilent

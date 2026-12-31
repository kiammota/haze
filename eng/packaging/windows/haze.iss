; Copyright (C) 2026 ItsAlphaNeon
; Copyright (C) 2026 Kiam Mota
; SPDX-License-Identifier: GPL-3.0-or-later
; This file is part of Haze.
;
; Per-user Windows installer for Haze and Haze Nightly built with Inno Setup 6.

#ifndef Channel
  #define Channel "stable"
#endif
#ifndef DisplayVersion
  #error "DisplayVersion must be defined"
#endif
#ifndef NumericVersion
  #error "NumericVersion must be defined"
#endif
#ifndef SourceDir
  #error "SourceDir must be defined"
#endif
#ifndef PluginsDir
  #error "PluginsDir must be defined"
#endif
#ifndef IconFile
  #error "IconFile must be defined"
#endif
#ifndef DesktopIconFile
  #error "DesktopIconFile must be defined"
#endif
#ifndef OutputDir
  #error "OutputDir must be defined"
#endif
#ifndef OutputBase
  #error "OutputBase must be defined"
#endif

#if Channel == "nightly"
  #define AppName "Haze Nightly"
  #define AppExe "HazeNightly.exe"
  #define RecordName "Nightly"
  #define AppUserModelId "Haze.HazeNightly"
  #define ProgId "HazeNightly.Project"
  #define AppGuid "{2E4337A8-4755-406E-B644-58F9643D3A61}"
  #define AppIdValue "{{2E4337A8-4755-406E-B644-58F9643D3A61}"
  #define AppIdReg "{{2E4337A8-4755-406E-B644-58F9643D3A61}"
#else
  #define AppName "Haze"
  #define AppExe "Haze.exe"
  #define RecordName "Stable"
  #define AppUserModelId "Haze.Haze"
  #define ProgId "Haze.Project"
  #define AppGuid "{C84F2340-EA3B-43D2-B7D3-8A86CC5C4A0C}"
  #define AppIdValue "{{C84F2340-EA3B-43D2-B7D3-8A86CC5C4A0C}"
  #define AppIdReg "{{C84F2340-EA3B-43D2-B7D3-8A86CC5C4A0C}"
#endif

[Setup]
AppId={#AppIdValue}
AppName={#AppName}
AppVersion={#DisplayVersion}
AppVerName={#AppName} {#DisplayVersion}
AppPublisher=Haze
AppPublisherURL=https://github.com/kiammota/haze
AppSupportURL=https://github.com/kiammota/haze/issues
AppUpdatesURL=https://github.com/kiammota/haze/releases
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UsePreviousAppDir=yes
UsePreviousTasks=yes
UsePreviousGroup=yes
UsePreviousSetupType=yes
UsePreviousLanguage=yes
ChangesAssociations=yes
SetupIconFile={#IconFile}
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
VersionInfoVersion={#NumericVersion}
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#DisplayVersion}
VersionInfoDescription={#AppName} Installer
VersionInfoCompany=The Haze contributors
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
CloseApplicationsFilter=*.exe
RestartApplications=no
WizardStyle=modern
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBase}
#ifdef SignToolSpec
SignTool=haze
SignedUninstaller=yes
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "associatehz"; Description: "Associate .hz project files with {#AppName}"; GroupDescription: "File associations:"
Name: "installplugins"; Description: "Install VST3 and CLAP plugins for other DAWs"; GroupDescription: "Plugins:"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#PluginsDir}\VST3\*"; DestDir: "{localappdata}\Programs\Common\VST3"; Flags: ignoreversion recursesubdirs createallsubdirs; Tasks: installplugins
Source: "{#PluginsDir}\CLAP\*"; DestDir: "{localappdata}\Programs\Common\CLAP"; Flags: ignoreversion recursesubdirs createallsubdirs; Tasks: installplugins

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; AppUserModelID: "{#AppUserModelId}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; IconFilename: "{#DesktopIconFile}"; AppUserModelID: "{#AppUserModelId}"; Tasks: desktopicon

[Registry]
; Record installation metadata for Haze and its updater (never touches %APPDATA%\Haze).
Root: HKA; Subkey: "Software\Haze\Install\{#RecordName}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Haze\Install\{#RecordName}"; ValueType: string; ValueName: "Installer"; ValueData: "inno"
Root: HKA; Subkey: "Software\Haze\Install\{#RecordName}"; ValueType: dword; ValueName: "Layout"; ValueData: "1"
Root: HKA; Subkey: "Software\Haze\Install\{#RecordName}"; ValueType: string; ValueName: "Version"; ValueData: "{#DisplayVersion}"
Root: HKA; Subkey: "Software\Haze\Install\{#RecordName}"; ValueType: string; ValueName: "UninstallKey"; ValueData: "Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppIdReg}_is1"
Root: HKA; Subkey: "Software\Haze\Install\{#RecordName}"; ValueType: dword; ValueName: "Plugins"; ValueData: "1"; Tasks: installplugins
Root: HKA; Subkey: "Software\Haze\Install\Plugins"; ValueType: string; ValueName: "VST3"; ValueData: "{localappdata}\Programs\Common\VST3"; Tasks: installplugins
Root: HKA; Subkey: "Software\Haze\Install\Plugins"; ValueType: string; ValueName: "CLAP"; ValueData: "{localappdata}\Programs\Common\CLAP"; Tasks: installplugins

; Associate .hz project files with Haze.
Root: HKA; Subkey: "Software\Classes\.hz"; ValueType: string; ValueName: ""; ValueData: "{#ProgId}"; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: associatehz
Root: HKA; Subkey: "Software\Classes\.hz\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: associatehz
Root: HKA; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueName: ""; ValueData: "Haze project"; Flags: uninsdeletekey; Tasks: associatehz
Root: HKA; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"",0"; Tasks: associatehz
Root: HKA; Subkey: "Software\Classes\{#ProgId}\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"; Tasks: associatehz
Root: HKA; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: associatehz

[UninstallDelete]
; Clean up temporary files left beside the executable by self-updates; user data in %APPDATA%\Haze is preserved.
Type: files; Name: "{app}\*.old"
Type: files; Name: "{app}\.*.new"

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

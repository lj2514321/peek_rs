#ifndef MyAppVersion
  #define MyAppVersion "0.1.5"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\PEeK-rs-x64"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "PEeK-windows-x64-setup"
#endif
#ifndef IconFile
  #define IconFile "..\assets\icons\peek.ico"
#endif

[Setup]
AppId={{B4E7F8C2-9A3D-4E15-8C6A-1D2E3F4A5B6C}}
AppName=PEeK
AppVersion={#MyAppVersion}
AppVerName=PEeK {#MyAppVersion}
AppPublisher=PEeK
AppPublisherURL=https://github.com/lj2514321/peek_rs
AppSupportURL=https://github.com/lj2514321/peek_rs/issues
DefaultDirName={autopf}\PEeK
DefaultGroupName=PEeK
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
SetupIconFile={#IconFile}
UninstallDisplayIcon={app}\PEeK.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Excludes: "\Data\*"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\PEeK"; Filename: "{app}\PEeK.exe"
Name: "{autodesktop}\PEeK"; Filename: "{app}\PEeK.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\PEeK.exe"; Description: "{cm:LaunchProgram,PEeK}"; Flags: nowait postinstall

; Windows installer for Leaf (Inno Setup 6). Built by .github/workflows/release.yml:
;   iscc /DVersion=<x.y.z> /DSource=<folder with leaf.exe> packaging\windows\leaf.iss
; Installs for the current user (no admin prompt), with a Start menu entry.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Source
  #define Source "..\..\target\release"
#endif

[Setup]
AppId={{8E2C4A17-3B9D-4F61-A0C5-7D1E6B2F9A43}
AppName=Leaf
AppVersion={#Version}
AppVerName=Leaf {#Version}
AppPublisher=webhookstudios
AppPublisherURL=https://webhookstudioapps.netlify.app
AppSupportURL=https://github.com/webhookstudios/leaf/issues
DefaultDirName={autopf}\Leaf
DefaultGroupName=Leaf
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=Leaf-{#Version}-windows-x64-setup
SetupIconFile=..\icons\leaf.ico
UninstallDisplayIcon={app}\Leaf.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Files]
Source: "{#Source}\leaf.exe"; DestDir: "{app}"; DestName: "Leaf.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"

[Icons]
Name: "{autoprograms}\Leaf"; Filename: "{app}\Leaf.exe"
Name: "{autodesktop}\Leaf"; Filename: "{app}\Leaf.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Put Leaf on the desktop"; Flags: unchecked

[Run]
Filename: "{app}\Leaf.exe"; Description: "Open Leaf"; Flags: nowait postinstall skipifsilent

[Registry]
; Leaf adds itself here when "Start at login" is on; take it away on uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Leaf"; Flags: uninsdeletevalue dontcreatekey

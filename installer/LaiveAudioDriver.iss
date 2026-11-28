; Script opcional para Inno Setup 6 (caso deseje gerar instalador assinado com wizard clássico)
[Setup]
AppName=Laive Audio Driver
AppVersion=0.1.0
DefaultDirName={localappdata}\LaiveAudioDriver
DefaultGroupName=Laive Audio Driver
OutputDir=..\dist
OutputBaseFilename=LaiveAudioDriver-InnoSetup-0.1.0-x64
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Files]
Source: "..\target\release\laive-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\LaiveAudioASIO.dll"; DestDir: "{app}"; Flags: ignoreversion regserver
Source: "..\ui\dist\*"; DestDir: "{app}\ui"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autodesktop}\Laive Audio Driver"; Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File ""{app}\launch-laive.ps1"""
Name: "{group}\Laive Audio Driver"; Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File ""{app}\launch-laive.ps1"""

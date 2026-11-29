#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef PayloadDir
  #define PayloadDir "..\target\release"
#endif
#ifndef UiDir
  #define UiDir "..\ui\dist"
#endif

[Setup]
AppId=LaiveAudioDriver
AppName=Laive Audio Driver
AppVersion={#AppVersion}
AppPublisher=Laive Audio
DefaultDirName={autopf}\LaiveAudioDriver
DefaultGroupName=Laive Audio Driver
DisableDirPage=yes
UsePreviousAppDir=no
PrivilegesRequired=admin
OutputDir=..\dist\windows
OutputBaseFilename=LaiveAudioDriver-Setup-{#AppVersion}-x64
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
#if Defined(SignBuild)
SignTool=laive_windows_release
SignedUninstaller=yes
#endif

[Files]
Source: "{#PayloadDir}\laive-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\laive-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\LaiveAudioASIO.dll"; DestDir: "{app}"; Flags: ignoreversion regserver
Source: "{#UiDir}\*"; DestDir: "{app}\ui"; Flags: ignoreversion recursesubdirs createallsubdirs

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Icons]
Name: "{autodesktop}\Laive Audio Driver"; Filename: "{app}\laive-desktop.exe"; WorkingDir: "{app}"
Name: "{group}\Laive Audio Driver"; Filename: "{app}\laive-desktop.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\laive-desktop.exe"; Description: "Abrir Laive Audio Driver"; Flags: postinstall nowait skipifsilent runasoriginaluser

[Code]
function InitializeSetup(): Boolean;
begin
  Result := not RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\LaiveAudioDriver');
  if not Result then
    SuppressibleMsgBox(
      'Desinstale a versão anterior do Laive em Aplicativos Instalados antes de continuar.',
      mbError, MB_OK, IDOK);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if CompareText(RemoveBackslashUnlessRoot(ExpandConstant('{app}')),
      ExpandConstant('{autopf}\LaiveAudioDriver')) <> 0 then
    Result := 'Instale o Laive na pasta protegida padrão em Program Files.';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
  Netsh: String;
begin
  if CurStep <> ssInstall then
    Exit;
  Netsh := ExpandConstant('{sys}\netsh.exe');
  if not Exec(Netsh, 'advfirewall firewall show rule name="Laive Audio Driver"',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    RaiseException('Não foi possível verificar a regra anterior de firewall.');
  if ResultCode <> 0 then
    Exit;
  if not Exec(Netsh, 'advfirewall firewall delete rule name="Laive Audio Driver"',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode) or (ResultCode <> 0) then
    RaiseException('Não foi possível remover a regra anterior de firewall.');
end;

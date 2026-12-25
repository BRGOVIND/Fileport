#ifndef FileportVersion
  #define FileportVersion "0.2.0"
#endif

#define FileportId "{2C689B35-E0C1-4608-B77D-43444D329091}"

[Setup]
AppId={{2C689B35-E0C1-4608-B77D-43444D329091}
AppName=Fileport
AppVersion={#FileportVersion}
AppPublisher=Fileport
DefaultDirName={localappdata}\Programs\Fileport
DefaultGroupName=Fileport
DisableWelcomePage=yes
DisableStartupPrompt=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
UsePreviousTasks=yes
PrivilegesRequired=lowest
SetupArchitecture=x64
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.14393
WizardStyle=modern dark polar includetitlebar
WizardSmallImageFile=..\assets\fileport.png
SetupIconFile=..\assets\fileport.ico
UninstallDisplayIcon={app}\Fileport.exe
UninstallDisplayName=Fileport
OutputDir=..\target\package
OutputBaseFilename=Fileport-{#FileportVersion}-win-x64-Setup
Compression=lzma2
SolidCompression=yes
CloseApplications=no
RestartApplications=no
VersionInfoVersion={#FileportVersion}.0
VersionInfoProductName=Fileport
VersionInfoDescription=Fileport Windows Installer

[Tasks]
Name: "startup"; Description: "Start Fileport when I sign in"; Flags: unchecked

[Files]
Source: "..\target\release\fileport.exe"; DestDir: "{app}"; DestName: "Fileport.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\Michroma-LICENSE.txt"; DestDir: "{app}\assets"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Fileport"; Filename: "{app}\Fileport.exe"; WorkingDir: "{app}"; Comment: "The file you just made, one shortcut away"
Name: "{userstartup}\Fileport"; Filename: "{app}\Fileport.exe"; Parameters: "--tray"; WorkingDir: "{app}"; Tasks: startup

[InstallDelete]
Type: files; Name: "{userstartup}\Fileport.lnk"; Tasks: not startup

[Run]
Filename: "{app}\Fileport.exe"; Description: "Open Fileport"; Flags: nowait postinstall skipifsilent

[Messages]
WizardSelectTasks=Set up Fileport
SelectTasksLabel2=Choose whether Fileport should be ready in the tray each time you sign in.
FinishedHeadingLabel=Fileport is ready
FinishedLabel=Open an Attach or Open dialog and press Ctrl+Alt+F to pick a recent file.%n%nYou can change the shortcut in Settings, or open Fileport any time from Start.

[Code]
function StopFileport(const Directory: String): Boolean;
var
  Executable: String;
  ExitCode: Integer;
begin
  Executable := AddBackslash(Directory) + 'Fileport.exe';
  if not FileExists(Executable) then
    Result := True
  else
    Result := Exec(Executable, '--quit', Directory, SW_HIDE, ewWaitUntilTerminated, ExitCode) and (ExitCode = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Existing: String;
begin
  Result := '';
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#FileportId}_is1', 'InstallLocation', Existing) and
     (CompareText(RemoveBackslashUnlessRoot(Existing), RemoveBackslashUnlessRoot(ExpandConstant('{app}'))) = 0) and
     not StopFileport(Existing) then
    Result := 'Quit Fileport from its tray icon, then run Setup again.';
end;

function InitializeUninstall(): Boolean;
begin
  Result := StopFileport(ExpandConstant('{app}'));
  if not Result then
    SuppressibleMsgBox('Quit Fileport from its tray icon, then try uninstalling again.', mbError, MB_OK, IDOK);
end;

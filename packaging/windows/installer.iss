; Makes the installer for Windows, with Inno Setup: iscc /DVersion=1.0.0 packaging\windows\installer.iss
[Setup]
AppId={{6E0D7C52-3B0B-4C1B-9B0E-5C6B3A5B1F47}
AppName=PadCuts
AppVersion={#Version}
AppPublisher=Cavid Quluzadə
AppPublisherURL=https://github.com/javid-guluzada/padcuts
; For this user only, so that nobody is asked for an administrator
PrivilegesRequired=lowest
DefaultDirName={autopf}\PadCuts
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
CloseApplications=no
WizardStyle=modern
SetupIconFile=packaging\windows\icon.ico
UninstallDisplayIcon={app}\padcuts.exe
SourceDir=..\..
OutputDir=dist
OutputBaseFilename=padcuts-{#Version}-setup
Compression=lzma2/max
SolidCompression=yes

[Files]
Source: "target\release\padcuts.exe"; DestDir: "{app}"
Source: "LICENSE"; DestDir: "{app}"; DestName: "License.txt"
Source: "target\LIBRARIES.txt"; DestDir: "{app}"; DestName: "LIBRARIES.txt"

[Icons]
Name: "{autoprograms}\PadCuts"; Filename: "{app}\padcuts.exe"

[Run]
Filename: "{app}\padcuts.exe"; Parameters: "background"; Flags: nowait; Check: DidRun
Filename: "{app}\padcuts.exe"; Description: "Open PadCuts"; Flags: nowait postinstall skipifsilent

[Code]
var
  Stopped: Boolean;

// Windows cannot replace or remove a program while it runs.
procedure Stop;
var
  Code: Integer;
begin
  Stopped := Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM padcuts.exe', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
  if Stopped then Sleep(500);
end;

function DidRun: Boolean;
begin
  Result := Stopped;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Stop;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then begin
    Stop;
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'PadCuts'); // the program made it
  end;
end;

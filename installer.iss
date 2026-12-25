; Per-user installer: no admin rights, installs to %LOCALAPPDATA%\Programs\Screenhall, adds a Start menu
; entry (found by Windows search) and a desktop icon. The window the user sees is Screenhall's own
; (src/setup.rs); the pages of Inno Setup are only the way out where that cannot run. Built by .github/workflows/release.yml:
;   ISCC /DAppVersion=0.4.0 installer.iss   (expects target\release\screenhall.exe)

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{F8C57608-F44B-4828-B584-4F07F2FAC15D}
AppName=Screenhall
AppVersion={#AppVersion}
AppPublisher=Bartis-Dev
AppPublisherURL=https://github.com/Bartis-Dev/screenhall
DefaultDirName={autopf}\Screenhall
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=assets\screenhall.ico
UninstallDisplayIcon={app}\screenhall.exe
OutputDir=dist
OutputBaseFilename=screenhall-setup-{#AppVersion}
WizardStyle=modern
SolidCompression=yes
CloseApplications=yes

; The question for the language would come before our own window.
ShowLanguageDialog=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[CustomMessages]
en.DeleteData=Also delete Screenhall's data (sign-ins, settings, open tabs)?
de.DeleteData=Auch die Daten von Screenhall löschen (Anmeldungen, Einstellungen, offene Tabs)?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "target\release\screenhall.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; Same path Screenhall's own "Show in Start menu" switch uses, so the switch shows it as on.
; The AppUserModelID is the one in src/shortcut.rs; without it Windows does not let Screenhall ask to be pinned.
; An update keeps the user's choice: the entry comes back only if it is still there.
Name: "{autoprograms}\Screenhall"; Filename: "{app}\screenhall.exe"; AppUserModelID: "BartisDev.Screenhall"; Check: not IsUpdate or StartMenuEntryExists
Name: "{autodesktop}\Screenhall"; Filename: "{app}\screenhall.exe"; AppUserModelID: "BartisDev.Screenhall"; Tasks: desktopicon

[Run]
Filename: "{app}\screenhall.exe"; Description: "{cm:LaunchProgram,Screenhall}"; Flags: nowait postinstall skipifsilent
; An update from 0.1.13 or older runs silently with /UPDATE=1: start Screenhall again. Newer ones have
; a window (/UI=1) that does it.
Filename: "{app}\screenhall.exe"; Flags: nowait; Check: IsUpdate and not HasWindow

[UninstallDelete]
; Written by Screenhall's "Start with Windows" switch, not by the installer.
Type: files; Name: "{userstartup}\Screenhall.lnk"

[Code]
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

// Screenhall's own window runs this setup and starts Screenhall afterwards.
function HasWindow: Boolean;
begin
  Result := ExpandConstant('{param:ui|0}') = '1';
end;

function IsInstalled: Boolean;
begin
  Result := RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{F8C57608-F44B-4828-B584-4F07F2FAC15D}_is1');
end;

// Shows Screenhall's own window, which runs this setup again, silently, with /UI=1. If the window
// cannot run (no WebView2, for example) it ends with another code than 0 and the usual pages follow.
function InitializeSetup: Boolean;
var
  Params: String;
  Code: Integer;
begin
  Result := True;
  if WizardSilent or HasWindow then
    exit;
  try
    ExtractTemporaryFile('screenhall.exe');
    Params := '--setup "' + ExpandConstant('{srcexe}') + '"';
    if IsInstalled then
      Params := Params + ' --installed';
    if Exec(ExpandConstant('{tmp}\screenhall.exe'), Params, '', SW_SHOW, ewWaitUntilTerminated, Code) and (Code = 0) then
      Result := False;
  except
    Log('No window of our own: ' + GetExceptionMessage);
  end;
end;

// Tells the window something, see read_progress in setup.rs.
procedure Tell(const Line: String);
var
  Lines: TArrayOfString;
begin
  if ExpandConstant('{param:progress|}') <> '' then
  begin
    SetArrayLength(Lines, 1);
    Lines[0] := Line;
    SaveStringsToUTF8FileWithoutBOM(ExpandConstant('{param:progress|}'), Lines, True);
  end;
end;

var
  LastPercent: Integer;

procedure CurInstallProgressChanged(CurProgress, MaxProgress: Integer);
var
  Percent: Integer;
begin
  if MaxProgress <= 0 then
    exit;
  Percent := Round(CurProgress / MaxProgress * 100);
  if Percent <> LastPercent then
  begin
    LastPercent := Percent;
    Tell(IntToStr(Percent));
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssDone then
    Tell('app=' + ExpandConstant('{app}\screenhall.exe'));
end;

function StartMenuEntryExists: Boolean;
begin
  Result := FileExists(ExpandConstant('{autoprograms}\Screenhall.lnk'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent and
     (MsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    DelTree(ExpandConstant('{localappdata}\Screenhall'), True, True, True);
end;

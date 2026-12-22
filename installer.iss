; Per-user installer: no admin rights, installs to %LOCALAPPDATA%\Programs\Screenhall, adds a Start menu
; entry (found by Windows search) and a desktop icon. Built by .github/workflows/release.yml:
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
; An update keeps the user's choice: the entry comes back only if it is still there.
Name: "{autoprograms}\Screenhall"; Filename: "{app}\screenhall.exe"; Check: not IsUpdate or StartMenuEntryExists
Name: "{autodesktop}\Screenhall"; Filename: "{app}\screenhall.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\screenhall.exe"; Description: "{cm:LaunchProgram,Screenhall}"; Flags: nowait postinstall skipifsilent
; An update started from inside Screenhall (update.rs) runs silently with /UPDATE=1: start it again.
Filename: "{app}\screenhall.exe"; Flags: nowait; Check: IsUpdate

[UninstallDelete]
; Written by Screenhall's "Start with Windows" switch, not by the installer.
Type: files; Name: "{userstartup}\Screenhall.lnk"

[Code]
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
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

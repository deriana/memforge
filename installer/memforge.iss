; Installer for Windows. Build it with installer\build.ps1.
; It installs for the current user only, so it needs no administrator.

#ifndef Version
  #error Pass the version with /DVersion=
#endif

[Setup]
AppId={{6F0B7C52-9A0E-4B7D-8E43-2D5B1C7A9F16}
AppName=MemForge
AppVersion={#Version}
AppVerName=MemForge {#Version}
AppPublisher=MemForge
AppPublisherURL=https://github.com/deriana/memforge
DefaultDirName={autopf}\MemForge
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SourceDir=..
OutputDir=target\installer
OutputBaseFilename=MemForge-Setup-{#Version}
LicenseFile=LICENSE
SetupIconFile=assets\logo.ico
UninstallDisplayIcon={app}\logo.ico
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
ChangesEnvironment=yes

[Tasks]
Name: desktop; Description: "Put an icon on the desktop"
Name: path; Description: "Make the command ""memforge"" available in every terminal"

[Files]
Source: "target\release\memforge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\memforge-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "assets\logo.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\installer\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\MemForge"; Filename: "{app}\memforge-gui.exe"; IconFilename: "{app}\logo.ico"
Name: "{autodesktop}\MemForge"; Filename: "{app}\memforge-gui.exe"; IconFilename: "{app}\logo.ico"; Tasks: desktop

[Run]
Filename: "{app}\memforge-gui.exe"; Description: "Open MemForge"; Flags: nowait postinstall skipifsilent

[Code]
const
  Environment = 'Environment';

function SameFolder(A, B: String): Boolean;
begin
  Result := CompareText(RemoveBackslashUnlessRoot(Trim(A)), RemoveBackslashUnlessRoot(Trim(B))) = 0;
end;

{ The search path of the user without our folder. All other entries stay as
  they are, also empty ones. }
function WithoutFolder(Path, Folder: String): String;
var
  Entry: String;
  Index: Integer;
  First: Boolean;
begin
  Result := '';
  First := True;
  while True do
  begin
    Index := Pos(';', Path);
    if Index = 0 then
      Entry := Path
    else
      Entry := Copy(Path, 1, Index - 1);
    if not SameFolder(Entry, Folder) then
    begin
      if not First then
        Result := Result + ';';
      Result := Result + Entry;
      First := False;
    end;
    if Index = 0 then
      Break;
    Delete(Path, 1, Index);
  end;
end;

procedure ChangePath(Add: Boolean);
var
  Old, New, Folder: String;
begin
  Folder := ExpandConstant('{app}');
  Old := '';
  if RegValueExists(HKCU, Environment, 'Path')
    and not RegQueryStringValue(HKCU, Environment, 'Path', Old) then
  begin
    Log('The search path cannot be read, so it is not changed.');
    Exit;
  end;
  New := WithoutFolder(Old, Folder);
  if Add then
  begin
    if (New <> '') and (New[Length(New)] <> ';') then
      New := New + ';';
    New := New + Folder;
  end;
  if (New <> Old) and not RegWriteExpandStringValue(HKCU, Environment, 'Path', New) then
    Log('The search path cannot be changed.');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    ChangePath(WizardIsTaskSelected('path'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    ChangePath(False);
end;

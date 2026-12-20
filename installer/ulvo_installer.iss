; ULVO Windows x64 Inno Setup 6 Installer Script
; Authoritative per-user installer for ULVO CLI, Agent, and Desktop Control Center.
; Preserves historical AppId for clean in-place upgrades and never deletes user vaults.

#ifndef AppVersion
  #define AppVersion "1.6.5"
#endif

#define AppName "ULVO"
#define AppPublisher "Voidwalker-AT"
#define AppURL "https://github.com/Voidwalker-AT/ULVO"
#define AppExeName "ulvo-desktop.exe"

[Setup]
AppId={{A6E2D9C4-7B51-4F3A-9C8E-1140ULVO1400}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
DefaultDirName={autopf}\ULVO
DefaultGroupName={#AppName}
AllowNoIcons=yes
LicenseFile=..\LICENSE
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\apps\ulvo-desktop\src-tauri\icons\icon.ico
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName} {#AppVersion}
OutputDir=..\dist
OutputBaseFilename=ULVO-v{#AppVersion}-windows-x64-setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=yes
CloseApplications=yes
RestartApplications=no
DisableProgramGroupPage=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "addtopath"; Description: "Add ULVO CLI (ulvo, ulvo-agent) to your user PATH"; GroupDescription: "Command-line integration:"; Flags: checkedonce
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist\stage\ulvo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\stage\ulvo-agent.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\stage\ulvo-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\stage\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\dist\stage\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\stage\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\stage\TERMS_OF_USE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\stage\PRIVACY_POLICY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\stage\TELEMETRY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\stage\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}\ULVO Control Center"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"
Name: "{autoprograms}\{#AppName}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\ULVO Control Center"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,ULVO Control Center}"; Flags: nowait postinstall skipifsilent

[Code]
function IsWebView2Installed(): Boolean;
var
  Ver: String;
begin
  Result := False;
  if RegQueryStringValue(HKLM64, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0') then
    Result := True
  else if RegQueryStringValue(HKLM32, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0') then
    Result := True
  else if RegQueryStringValue(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0') then
    Result := True;
end;

function NormalizeDir(const S: String): String;
begin
  Result := Trim(S);
  while (Length(Result) > 1) and (Result[Length(Result)] = '\') do
    Delete(Result, Length(Result), 1);
  Result := Lowercase(Result);
end;

const
  InstallerStateKey = 'Software\\Voidwalker-AT\\ULVO\\InstallerState';

procedure AddDirToUserPath(const DirToAdd: String);
var
  CurrentPath, Remaining, Entry, NormTarget, NewPath, PrevOwnedDir: String;
  P: Integer;
  PrevOwned: Cardinal;
  Found, AlreadyOwned, WriteOk: Boolean;
begin
  NormTarget := NormalizeDir(DirToAdd);
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', CurrentPath) then
    CurrentPath := '';

  AlreadyOwned := False;
  if RegQueryDWordValue(HKCU, InstallerStateKey, 'PathOwnedByInstaller', PrevOwned) and
     (PrevOwned = 1) and
     RegQueryStringValue(HKCU, InstallerStateKey, 'OwnedPathDir', PrevOwnedDir) and
     (NormalizeDir(PrevOwnedDir) = NormTarget) then
    AlreadyOwned := True;

  Found := False;
  Remaining := CurrentPath;
  NewPath := '';
  while Remaining <> '' do
  begin
    P := Pos(';', Remaining);
    if P > 0 then
    begin
      Entry := Copy(Remaining, 1, P - 1);
      Delete(Remaining, 1, P);
    end
    else
    begin
      Entry := Remaining;
      Remaining := '';
    end;
    if Trim(Entry) <> '' then
    begin
      if NormalizeDir(Entry) = NormTarget then
        Found := True;
      if NewPath <> '' then
        NewPath := NewPath + ';';
      NewPath := NewPath + Trim(Entry);
    end;
  end;

  if not Found then
  begin
    if NewPath <> '' then
      NewPath := NewPath + ';';
    NewPath := NewPath + DirToAdd;
    WriteOk := RegWriteExpandStringValue(HKCU, 'Environment', 'Path', NewPath);
    if WriteOk then
    begin
      if (not RegWriteDWordValue(HKCU, InstallerStateKey, 'PathOwnedByInstaller', 1)) or
         (not RegWriteStringValue(HKCU, InstallerStateKey, 'OwnedPathDir', NormTarget)) then
      begin
        Log('ERROR: Failed to persist PATH ownership metadata for ' + NormTarget + '; rolling back HKCU\Environment\Path');
        if RegWriteExpandStringValue(HKCU, 'Environment', 'Path', CurrentPath) then
        begin
          RegWriteDWordValue(HKCU, InstallerStateKey, 'PathOwnedByInstaller', 0);
          RegWriteStringValue(HKCU, InstallerStateKey, 'OwnedPathDir', '');
          Log('PATH rolled back cleanly after ownership metadata persistence failure.');
        end
        else
        begin
          if SaveStringToFile(ExpandConstant('{app}\path_recovery_pending.txt'),
            'RECOVERY_REQUIRED: PATH mutated to add ' + DirToAdd + ' but ownership metadata and rollback both failed.' + #13#10, False) then
            Log('RECOVERY_REQUIRED: PATH rollback failed; wrote path_recovery_pending.txt')
          else
            Log('CRITICAL_RECOVERY_REQUIRED: PATH rollback failed AND failed to write path_recovery_pending.txt for ' + DirToAdd);
        end;
      end;
    end
    else
    begin
      Log('WARNING: Failed to update HKCU\Environment\Path for ' + DirToAdd);
      RegWriteDWordValue(HKCU, InstallerStateKey, 'PathOwnedByInstaller', 0);
    end;
  end
  else if AlreadyOwned then
  begin
    RegWriteDWordValue(HKCU, InstallerStateKey, 'PathOwnedByInstaller', 1);
    RegWriteStringValue(HKCU, InstallerStateKey, 'OwnedPathDir', NormTarget);
  end
  else
  begin
    // Pre-existing user or external channel PATH entry: preserve ownership as external
    RegWriteDWordValue(HKCU, InstallerStateKey, 'PathOwnedByInstaller', 0);
    RegWriteStringValue(HKCU, InstallerStateKey, 'OwnedPathDir', '');
  end;
end;

procedure RemoveDirFromUserPath(const DirToRemove: String);
var
  CurrentPath, Remaining, Entry, NormTarget, NewPath, OwnedDir: String;
  P: Integer;
  OwnedFlag: Cardinal;
begin
  NormTarget := NormalizeDir(DirToRemove);
  if (not RegQueryDWordValue(HKCU, InstallerStateKey, 'PathOwnedByInstaller', OwnedFlag)) or
     (OwnedFlag <> 1) or
     (not RegQueryStringValue(HKCU, InstallerStateKey, 'OwnedPathDir', OwnedDir)) or
     (NormalizeDir(OwnedDir) <> NormTarget) then
  begin
    Log('Skipping PATH removal for ' + DirToRemove + ' (entry not owned by installer).');
    RegDeleteKeyIncludingSubkeys(HKCU, InstallerStateKey);
    Exit;
  end;

  if not RegQueryStringValue(HKCU, 'Environment', 'Path', CurrentPath) then
  begin
    RegDeleteKeyIncludingSubkeys(HKCU, InstallerStateKey);
    Exit;
  end;

  Remaining := CurrentPath;
  NewPath := '';
  while Remaining <> '' do
  begin
    P := Pos(';', Remaining);
    if P > 0 then
    begin
      Entry := Copy(Remaining, 1, P - 1);
      Delete(Remaining, 1, P);
    end
    else
    begin
      Entry := Remaining;
      Remaining := '';
    end;
    if (Trim(Entry) <> '') and (NormalizeDir(Entry) <> NormTarget) then
    begin
      if NewPath <> '' then
        NewPath := NewPath + ';';
      NewPath := NewPath + Trim(Entry);
    end;
  end;

  if NewPath <> CurrentPath then
  begin
    if RegWriteExpandStringValue(HKCU, 'Environment', 'Path', NewPath) then
      RegDeleteKeyIncludingSubkeys(HKCU, InstallerStateKey)
    else
      Log('WARNING: Failed to remove owned PATH entry for ' + DirToRemove + '; preserving ownership metadata for recovery');
  end
  else
    RegDeleteKeyIncludingSubkeys(HKCU, InstallerStateKey);
end;

function InitializeSetup(): Boolean;
begin
  Result := True;
  if (not WizardSilent()) and (not IsWebView2Installed()) then
  begin
    MsgBox(
      'Microsoft Edge WebView2 Runtime was not detected on this machine.' + #13#10 + #13#10 +
      'ULVO CLI and Agent will work immediately, and ULVO Control Center requires WebView2 Runtime.' + #13#10 +
      'You can install it anytime from https://developer.microsoft.com/microsoft-edge/webview2/',
      mbInformation, MB_OK
    );
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddDirToUserPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveDirFromUserPath(ExpandConstant('{app}'));
end;

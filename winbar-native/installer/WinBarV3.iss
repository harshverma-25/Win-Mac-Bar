; Inno Setup 6 Installer Script for WinBar 3.0 Native (DRAFT — ISCC.exe not yet installed locally)
; Preserves exact WinBar v2 AppId for seamless in-place upgrade when approved for release.
#define MyAppName "Infinity Bar"
#define MyAppVersion "3.0.12"
#define MyAppPublisher "Harsh Verma"
#define MyAppURL "https://github.com/harshverma-25/infinity-bar"
#define MyAppExeName "winbar-native.exe"

[Setup]
AppId={{8D6E4A2B-7A1E-4C4B-9F22-6D1C2B3A4E5F}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\Programs\{#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\target\installer
OutputBaseFilename=InfinityBar-Setup-v{#MyAppVersion}
SetupIconFile=..\..\assets\infinity-bar.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
AppMutex=WinBar_V3_Dev_Mutex

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "Launch Infinity Bar automatically when Windows starts"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "WinBar"; ValueData: """{app}\{#MyAppExeName}"""; Flags: uninsdeletevalue; Tasks: autostart

[UninstallDelete]
Type: files; Name: "{localappdata}\Programs\{#MyAppName}\*.log"

[Code]
function FindWindow(lpClassName, lpWindowName: String): HWND;
  external 'FindWindowW@user32.dll stdcall';
function PostMessage(hWnd: HWND; Msg: Cardinal; wParam, lParam: Longint): BOOL;
  external 'PostMessageW@user32.dll stdcall';

function InitializeUninstall(): Boolean;
var
  BarHwnd: HWND;
  ResultCode: Integer;
begin
  Result := True;
  // Request graceful shutdown via WM_CLOSE (0x0010) before any forced termination fallback.
  BarHwnd := FindWindow('WinBarV3UnifiedTopBar', '');
  if BarHwnd <> 0 then
  begin
    PostMessage(BarHwnd, $0010, 0, 0);
    Sleep(1200);
  end;
  if CheckForMutexes('WinBar_V3_Dev_Mutex') then
  begin
    Exec('taskkill.exe', '/F /IM {#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'WinBar');
    if not UninstallSilent then
    begin
      if MsgBox('Remove Infinity Bar settings, data, and downloaded Music components?'#13#10 +
                'Choose No to keep your preferences for a future reinstall.',
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      begin
        DelTree(ExpandConstant('{localappdata}\InfinityBar'), True, True, True);
      end;
    end;
  end;
end;

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#MyAppExeName}"; Parameters: "--restart-wait-ms 1500"; Flags: nowait skipifnotsilent


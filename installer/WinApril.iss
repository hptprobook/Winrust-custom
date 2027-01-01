; WinApril installer (Inno Setup 6.7.4). Packs a finished dist folder; it does not build.
; Windows:  ISCC.exe /DPayload=C:\path\WinApril installer\WinApril.iss
; Linux:    installer/build-installer.sh <portable.zip>
#define AppVersion "0.11.0"
#ifndef Payload
  #define Payload "..\dist\WinApril"
#endif
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"

[Setup]
AppId={{7C0B6E0E-5B8E-4C2B-9B43-2C6E2F4A9D11}
AppName=WinApril
AppVersion={#AppVersion}
AppVerName=WinApril {#AppVersion}
AppPublisherURL=https://github.com/hptprobook/Winrust-custom
; per user: no administrator rights
PrivilegesRequired=lowest
DefaultDirName={autopf}\WinApril
DefaultGroupName=WinApril
DisableDirPage=no
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputBaseFilename=WinApril-Setup-x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ShowLanguageDialog=yes
SetupIconFile=winapril.ico
UninstallDisplayIcon={app}\WinApril.exe
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "vi"; MessagesFile: "Vietnamese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
vi.AutostartTask=Khởi động WinApril cùng Windows
en.AutostartTask=Start WinApril with Windows
vi.StillRunning=Không đóng được WinApril đang chạy. Hãy chọn Thoát ở biểu tượng khay hệ thống (hoặc chạy WinApril.exe --restore) rồi thử lại.
en.StillRunning=WinApril is still running and could not be closed. Choose Exit from its tray icon (or run WinApril.exe --restore), then try again.

vi.Bridge=Cho phép tiện ích WinApril gửi liên kết từ Chrome và Edge
en.Bridge=Allow the WinApril extension to queue links from Chrome and Edge

[Tasks]
Name: "bridge"; Description: "{cm:Bridge}"; Flags: unchecked
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
; offered only before the app has settings: later, its own switch decides
Name: "autostart"; Description: "{cm:AutostartTask}"; Flags: unchecked; Check: FreshSettings

[Files]
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Registry]
Root: HKCU; Subkey: "Software\Google\Chrome\NativeMessagingHosts\org.winapril.downloads"; ValueType: string; ValueName: ""; ValueData: "{app}\native.json"; Flags: uninsdeletekey; Tasks: bridge; Check: not InAppUpdate
Root: HKCU; Subkey: "Software\Microsoft\Edge\NativeMessagingHosts\org.winapril.downloads"; ValueType: string; ValueName: ""; ValueData: "{app}\native.json"; Flags: uninsdeletekey; Tasks: bridge; Check: not InAppUpdate

[Icons]
Name: "{group}\WinApril"; Filename: "{app}\WinApril.exe"
Name: "{group}\{cm:UninstallProgram,WinApril}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\WinApril"; Filename: "{app}\WinApril.exe"; Tasks: desktopicon

; yt-dlp, Deno and ffmpeg, which WinApril fetched itself for videos
[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\WinApril\Downloads\tools"

[Run]
Filename: "{app}\WinApril.exe"; Description: "{cm:LaunchProgram,WinApril}"; Flags: nowait postinstall skipifsilent; AfterInstall: ShowPanelOnFirstRun
; the in-app update is silent: open WinApril again once it is installed
Filename: "{app}\WinApril.exe"; Flags: nowait; Check: InAppUpdate

[Code]
const
  WM_CLOSE_MSG = $0010;

var
  WroteSettings: Boolean;
  Stopped, Installed: Boolean;

{ Set by WinApril itself when its Updates page starts this installer. }
function InAppUpdate: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/WINAPRILUPDATE') = 0 then
      Result := True;
end;

function SettingsPath: String;
begin
  Result := ExpandConstant('{userappdata}\WinApril\settings.ini');
end;

function FreshSettings: Boolean;
begin
  Result := not FileExists(SettingsPath) and
    not FileExists(ExpandConstant('{userappdata}\DragonDesktop\settings.ini'));
end;

function HostWindow: HWND;
begin
  Result := FindWindowByClassName('WinAprilHost');
  if Result = 0 then
    Result := FindWindowByClassName('DragonDesktopHost');
end;

function GetProp(Window: HWND; Name: String): THandle;
external 'GetPropW@user32.dll stdcall';

{ "Manage apps" is its own process. It ends with the host, but only after a running uninstall or
  quarantine, which must not be cut short. False: it is still working. }
function AppsWindowIdle: Boolean;
var
  I: Integer;
  Window: HWND;
begin
  for I := 1 to 600 do
  begin
    Window := FindWindowByClassName('WinAprilApps04');
    if (Window = 0) or (GetProp(Window, 'WinAprilBusy') = 0) then
      break;
    Sleep(200);
  end;
  Window := FindWindowByClassName('WinAprilApps04');
  Result := (Window = 0) or (GetProp(Window, 'WinAprilBusy') = 0);
end;

{ The app's own way out: it gives the taskbar and wallpaper back before it ends. }
function QuitHost: Boolean;
var
  I: Integer;
begin
  if HostWindow <> 0 then
  begin
    Log('WinApril: asking the running app to close');
    PostMessage(HostWindow, WM_CLOSE_MSG, 0, 0);
    for I := 1 to 100 do
    begin
      if HostWindow = 0 then
        break;
      Sleep(200);
    end;
  end;
  Result := HostWindow = 0;
end;

procedure RestoreWindows(Dir: String);
var
  Code: Integer;
begin
  if FileExists(Dir + '\WinApril.exe') then
  begin
    if Exec(Dir + '\WinApril.exe', '--restore', Dir, SW_HIDE, ewWaitUntilTerminated, Code) then
      Log('WinApril: --restore ended with code ' + IntToStr(Code))
    else
      Log('WinApril: --restore could not start');
  end;
end;

{ Ends what is left of this installation only; a portable copy elsewhere is not touched. }
procedure EndOwnProcesses(Dir: String);
var
  Locator, Service, Items, Item: Variant;
  I, Code: Integer;
  Path, Name, Root: String;
begin
  Root := Lowercase(AddBackslash(Dir));
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Items := Service.ExecQuery('SELECT ProcessId, ExecutablePath FROM Win32_Process');
    for I := 0 to Items.Count - 1 do
    begin
      Item := Items.ItemIndex(I);
      if not VarIsNull(Item.ExecutablePath) then
      begin
        Path := Item.ExecutablePath;
        Name := Lowercase(ExtractFileName(Path));
        if (Pos(Root, Lowercase(Path)) = 1) and
          ((Name = 'winapril.exe') or (Name = 'topbar.exe') or (Name = 'rust-explorer.exe') or
           (Name = 'frame-tools.exe') or (Name = 'flameshot.exe') or (Name = 'winaprilnative.exe')) then
        begin
          Log('WinApril: ending ' + Path);
          Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /PID ' + IntToStr(Item.ProcessId), '',
            SW_HIDE, ewWaitUntilTerminated, Code);
        end;
      end;
    end;
  except
    Log('WinApril: cannot list processes: ' + GetExceptionMessage);
  end;
end;

{ False: the app could not be closed, so no file may be changed. }
function StopApp(Dir: String): Boolean;
var
  Closed: Boolean;
begin
  Closed := QuitHost;
  if not Closed then
  begin
    RestoreWindows(Dir);
    Closed := HostWindow = 0;
  end;
  if Closed then
    Closed := AppsWindowIdle;
  if Closed then
  begin
    { the guard process gives Windows back after the host ends }
    Sleep(1500);
    EndOwnProcesses(Dir);
  end;
  Result := Closed;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if StopApp(ExpandConstant('{app}')) then
    Stopped := True
  else
    Result := CustomMessage('StillRunning');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    Installed := True;
  { The app owns the autostart entry and rewrites it from its settings, so both are written. }
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('autostart') and FreshSettings then
  begin
    ForceDirectories(ExtractFileDir(SettingsPath));
    if SaveStringToFile(SettingsPath, 'autostart=true' + #13#10, False) then
      WroteSettings := True;
    RegWriteStringValue(HKCU, '{#RunKey}', 'WinApril', '"' + ExpandConstant('{app}\WinApril.exe') + '"');
  end;
end;

{ The app opens its panel on a first run only; with settings written above, ask for it. }
procedure ShowPanelOnFirstRun;
var
  Code: Integer;
begin
  if WroteSettings then
  begin
    Sleep(2000);
    Exec(ExpandConstant('{app}\WinApril.exe'), '', ExpandConstant('{app}'), SW_SHOWNORMAL, ewNoWait, Code);
  end;
end;

{ An update that was cancelled or failed after closing WinApril starts the old one again. }
procedure DeinitializeSetup;
var
  Code: Integer;
begin
  if InAppUpdate and Stopped and not Installed then
    Exec(ExpandConstant('{app}\WinApril.exe'), '', ExpandConstant('{app}'), SW_SHOWNORMAL, ewNoWait, Code);
end;

{ The app can register the bridge itself: remove what points into this folder, nothing else. }
procedure RemoveBridge(const Vendor, Dir: String);
var
  Key, Value: String;
begin
  Key := 'Software\' + Vendor + '\NativeMessagingHosts\org.winapril.downloads';
  if RegQueryStringValue(HKCU, Key, '', Value) and
    (CompareText(Value, AddBackslash(Dir) + 'native.json') = 0) then
    RegDeleteKeyIncludingSubkeys(HKCU, Key);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Dir, Value: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    Dir := ExpandConstant('{app}');
    if not StopApp(Dir) then
    begin
      SuppressibleMsgBox(CustomMessage('StillRunning'), mbError, MB_OK, IDOK);
      Abort;
    end;
    RemoveBridge('Google\Chrome', Dir);
    RemoveBridge('Microsoft\Edge', Dir);
    { before any file is removed }
    RestoreWindows(Dir);
    EndOwnProcesses(Dir);
    { only the entry that points here; settings in %APPDATA%\WinApril stay }
    if RegQueryStringValue(HKCU, '{#RunKey}', 'WinApril', Value) and
      (Pos(Lowercase(AddBackslash(Dir)), Lowercase(Value)) > 0) then
      RegDeleteValue(HKCU, '{#RunKey}', 'WinApril');
  end;
end;

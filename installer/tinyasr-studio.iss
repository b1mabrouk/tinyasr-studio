#ifndef MyAppVersion
  #define MyAppVersion "0.5.1"
#endif
#ifndef MyBinaryPath
  #define MyBinaryPath "..\target\release\tinyasr-studio.exe"
#endif

[Setup]
AppId={{8F6A9C31-4C5E-4B12-9B2D-7C8A6E1F2A90}
AppName=TinyASR Studio
AppVersion={#MyAppVersion}
AppVerName=TinyASR Studio v{#MyAppVersion}
AppPublisher=TinyASR Studio Contributors
AppPublisherURL=https://github.com/b1mabrouk/tinyasr-studio
AppSupportURL=https://github.com/b1mabrouk/tinyasr-studio/issues
AppUpdatesURL=https://github.com/b1mabrouk/tinyasr-studio/releases
DefaultDirName={autopf}\TinyASR Studio
DefaultGroupName=TinyASR Studio
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\tinyasr-studio.exe
OutputDir=..\dist
OutputBaseFilename=TinyASR-Studio-Setup-x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "arabic"; MessagesFile: "compiler:Languages\Arabic.isl"

[CustomMessages]
english.InstallDepsTask=Auto-detect & install missing libraries (WebView2, VC++, FFmpeg, yt-dlp, Deno)
english.DepsSectionTitle=System Dependencies Check:
english.DepInstalled=Already installed
english.DepWillInstall=Missing - will be downloaded & installed automatically
english.DepSkipped=Missing (auto-install unchecked)
english.DownloadingDepsTitle=Downloading Missing Dependencies
english.DownloadingDepsDesc=Please wait while TinyASR Studio Setup downloads required missing components...
english.InstallingDepStatus=Installing %1...
english.DownloadWarnMsg=One or more optional dependencies could not be downloaded:%n%1%n%nTinyASR Studio will still be installed. You can install missing tools later or re-run Setup while online.

arabic.InstallDepsTask=التعرّف على المكتبات الناقصة وتثبيتها تلقائياً (WebView2, VC++, FFmpeg, yt-dlp, Deno)
arabic.DepsSectionTitle=فحص المكتبات المطلوبة للنظام:
arabic.DepInstalled=مثبّت مسبقاً
arabic.DepWillInstall=غير مثبّت — سيتم تحميله وتثبيته تلقائياً
arabic.DepSkipped=غير مثبّت (التثبيت التلقائي غير محدد)
arabic.DownloadingDepsTitle=جارٍ تحميل المكتبات الناقصة
arabic.DownloadingDepsDesc=يرجى الانتظار ريثما يقوم برنامج التثبيت بتحميل المكوّنات المطلوبة الناقصة...
arabic.InstallingDepStatus=جارٍ تثبيت %1...
arabic.DownloadWarnMsg=تعذّر تحميل مكتبة أو أكثر:%n%1%n%nسيكتمل تثبيت TinyASR Studio على أي حال. يمكنك تثبيت الأدوات الناقصة لاحقاً أو إعادة تشغيل التثبيت عند توفر الإنترنت.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "installdeps"; Description: "{cm:InstallDepsTask}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#MyBinaryPath}"; DestDir: "{app}"; DestName: "tinyasr-studio.exe"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\TinyASR Studio"; Filename: "{app}\tinyasr-studio.exe"
Name: "{autodesktop}\TinyASR Studio"; Filename: "{app}\tinyasr-studio.exe"; Tasks: desktopicon
Name: "{autoprograms}\Uninstall TinyASR Studio"; Filename: "{uninstallexe}"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\bin"

[Run]
Filename: "{app}\tinyasr-studio.exe"; Description: "{cm:LaunchProgram,TinyASR Studio}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\tinyasr-studio.exe"; Flags: nowait postinstall runasoriginaluser; Check: IsAutoUpdate

[Code]
var
  DownloadPage: TDownloadWizardPage;
  NeedWebView2: Boolean;
  NeedVCRedist: Boolean;
  NeedFFmpeg: Boolean;
  NeedYtDlp: Boolean;
  NeedDeno: Boolean;
  DownloadedWebView2: Boolean;
  DownloadedVCRedist: Boolean;
  DownloadedFFmpeg: Boolean;
  DownloadedYtDlp: Boolean;
  DownloadedDeno: Boolean;

function IsAutoUpdate: Boolean;
begin
  Result := ExpandConstant('{param:AUTOUPDATE|0}') = '1';
end;

function IsTestMissing: Boolean;
begin
  Result := ExpandConstant('{param:TESTMISSING|0}') = '1';
end;

function FindExeOnPath(const ExeName: String): Boolean;
var
  PathEnv: String;
  Dir: String;
  SepPos: Integer;
begin
  Result := False;
  PathEnv := GetEnv('PATH');
  while PathEnv <> '' do
  begin
    SepPos := Pos(';', PathEnv);
    if SepPos > 0 then
    begin
      Dir := Copy(PathEnv, 1, SepPos - 1);
      Delete(PathEnv, 1, SepPos);
    end
    else
    begin
      Dir := PathEnv;
      PathEnv := '';
    end;
    Dir := Trim(Dir);
    if (Length(Dir) >= 2) and (Dir[1] = '"') and (Dir[Length(Dir)] = '"') then
      Dir := Copy(Dir, 2, Length(Dir) - 2);
    if Dir <> '' then
    begin
      if FileExists(AddBackslash(Dir) + ExeName) then
      begin
        Result := True;
        Exit;
      end;
    end;
  end;
end;

function FindFileUpTo2(const RootDir, FileName: String; Depth: Integer): Boolean;
var
  FindRec: TFindRec;
  SubPath: String;
begin
  Result := False;
  if Depth < 0 then Exit;
  if FileExists(AddBackslash(RootDir) + FileName) then
  begin
    Result := True;
    Exit;
  end;
  if Depth = 0 then Exit;
  if FindFirst(AddBackslash(RootDir) + '*', FindRec) then
  begin
    try
      repeat
        if (FindRec.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0) and
           (FindRec.Name <> '.') and (FindRec.Name <> '..') then
        begin
          SubPath := AddBackslash(RootDir) + FindRec.Name;
          if FindFileUpTo2(SubPath, FileName, Depth - 1) then
          begin
            Result := True;
            Exit;
          end;
        end;
      until not FindNext(FindRec);
    finally
      FindClose(FindRec);
    end;
  end;
end;

function HasWingetFFmpeg: Boolean;
var
  PkgsDir: String;
  FindRec: TFindRec;
  SubDir: String;
begin
  Result := False;
  PkgsDir := ExpandConstant('{localappdata}\Microsoft\WinGet\Packages');
  if not DirExists(PkgsDir) then Exit;
  if FindFirst(AddBackslash(PkgsDir) + '*', FindRec) then
  begin
    try
      repeat
        if (FindRec.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0) and
           (Pos('ffmpeg', Lowercase(FindRec.Name)) > 0) then
        begin
          SubDir := AddBackslash(PkgsDir) + FindRec.Name;
          if FindFileUpTo2(SubDir, 'ffmpeg.exe', 2) then
          begin
            Result := True;
            Exit;
          end;
        end;
      until not FindNext(FindRec);
    finally
      FindClose(FindRec);
    end;
  end;
end;

function HasValidWebViewPv(const RootKey: Integer; const SubKey: String): Boolean;
var
  Pv: String;
begin
  Result := False;
  if RegQueryStringValue(RootKey, SubKey, 'pv', Pv) then
  begin
    Pv := Trim(Pv);
    if (Pv <> '') and (Pv <> '0.0.0.0') then
      Result := True;
  end;
end;

function IsWebView2Installed: Boolean;
var
  WV2Key64: String;
  WV2Key: String;
begin
  if IsTestMissing then begin Result := False; Exit; end;
  WV2Key64 := 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  WV2Key := 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  Result := HasValidWebViewPv(HKLM64, WV2Key64) or
            HasValidWebViewPv(HKLM, WV2Key) or
            HasValidWebViewPv(HKCU, WV2Key);
end;

function IsVCRedistInstalled: Boolean;
var
  Installed: Cardinal;
begin
  if IsTestMissing then begin Result := False; Exit; end;
  Result := False;
  if RegQueryDWordValue(HKLM64, 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64', 'Installed', Installed) then
  begin
    if Installed = 1 then
      Result := True;
  end;
  if (not Result) and FileExists(ExpandConstant('{sys}\vcruntime140_1.dll')) then
    Result := True;
end;

function IsFFmpegInstalled: Boolean;
var
  LocalBin: String;
begin
  if IsTestMissing then begin Result := False; Exit; end;
  LocalBin := AddBackslash(WizardDirValue) + 'bin\';
  Result := (FileExists(LocalBin + 'ffmpeg.exe') and FileExists(LocalBin + 'ffprobe.exe')) or
            (FindExeOnPath('ffmpeg.exe') and FindExeOnPath('ffprobe.exe')) or
            HasWingetFFmpeg;
end;

function IsYtDlpInstalled: Boolean;
var
  LocalBin: String;
begin
  if IsTestMissing then begin Result := False; Exit; end;
  LocalBin := AddBackslash(WizardDirValue) + 'bin\';
  Result := FileExists(LocalBin + 'yt-dlp.exe') or FindExeOnPath('yt-dlp.exe');
end;

function IsJsRuntimeInstalled: Boolean;
var
  LocalBin: String;
begin
  if IsTestMissing then begin Result := False; Exit; end;
  LocalBin := AddBackslash(WizardDirValue) + 'bin\';
  Result := FileExists(LocalBin + 'deno.exe') or
            FindExeOnPath('node.exe') or
            FindExeOnPath('deno.exe');
end;

function DepLine(const LabelStr: String; Installed, AutoInstall: Boolean; const Space: String): String;
begin
  if Installed then
    Result := Space + '✓ ' + LabelStr + ': ' + CustomMessage('DepInstalled')
  else if AutoInstall then
    Result := Space + '↓ ' + LabelStr + ': ' + CustomMessage('DepWillInstall')
  else
    Result := Space + '! ' + LabelStr + ': ' + CustomMessage('DepSkipped');
end;

procedure InitializeWizard;
begin
  DownloadPage := CreateDownloadPage(
    CustomMessage('DownloadingDepsTitle'),
    CustomMessage('DownloadingDepsDesc'),
    nil
  );
  DownloadPage.ShowBaseNameInsteadOfUrl := True;
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo,
  MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
var
  AutoInst: Boolean;
begin
  Result := '';
  if MemoUserInfoInfo <> '' then Result := Result + MemoUserInfoInfo + NewLine + NewLine;
  if MemoDirInfo <> '' then Result := Result + MemoDirInfo + NewLine + NewLine;
  if MemoTypeInfo <> '' then Result := Result + MemoTypeInfo + NewLine + NewLine;
  if MemoComponentsInfo <> '' then Result := Result + MemoComponentsInfo + NewLine + NewLine;
  if MemoGroupInfo <> '' then Result := Result + MemoGroupInfo + NewLine + NewLine;
  if MemoTasksInfo <> '' then Result := Result + MemoTasksInfo + NewLine + NewLine;

  AutoInst := WizardIsTaskSelected('installdeps') and (not IsAutoUpdate);
  Result := Result + CustomMessage('DepsSectionTitle') + NewLine;
  Result := Result + DepLine('WebView2 Runtime', IsWebView2Installed, AutoInst, Space) + NewLine;
  Result := Result + DepLine('VC++ Runtime x64', IsVCRedistInstalled, AutoInst, Space) + NewLine;
  Result := Result + DepLine('FFmpeg + FFprobe', IsFFmpegInstalled, AutoInst, Space) + NewLine;
  Result := Result + DepLine('yt-dlp', IsYtDlpInstalled, AutoInst, Space) + NewLine;
  Result := Result + DepLine('JS Runtime (Node / Deno)', IsJsRuntimeInstalled, AutoInst, Space) + NewLine;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  ErrorMsg: String;
  HaveAny: Boolean;
begin
  Result := True;
  if (CurPageID = wpReady) and WizardIsTaskSelected('installdeps') and (not IsAutoUpdate) and (not IsTestMissing) then
  begin
    NeedWebView2 := not IsWebView2Installed;
    NeedVCRedist := not IsVCRedistInstalled;
    NeedFFmpeg := not IsFFmpegInstalled;
    NeedYtDlp := not IsYtDlpInstalled;
    NeedDeno := not IsJsRuntimeInstalled;

    DownloadedWebView2 := False;
    DownloadedVCRedist := False;
    DownloadedFFmpeg := False;
    DownloadedYtDlp := False;
    DownloadedDeno := False;

    HaveAny := NeedWebView2 or NeedVCRedist or NeedFFmpeg or NeedYtDlp or NeedDeno;
    if not HaveAny then Exit;

    DownloadPage.Clear;
    if NeedWebView2 then
      DownloadPage.Add('https://go.microsoft.com/fwlink/p/?LinkId=2124703', 'MicrosoftEdgeWebview2Setup.exe', '');
    if NeedVCRedist then
      DownloadPage.Add('https://aka.ms/vs/17/release/vc_redist.x64.exe', 'vc_redist.x64.exe', '');
    if NeedFFmpeg then
      DownloadPage.Add('https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip', 'ffmpeg-essentials.zip', '');
    if NeedYtDlp then
      DownloadPage.Add('https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe', 'yt-dlp.exe', '');
    if NeedDeno then
      DownloadPage.Add('https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip', 'deno.zip', '');

    DownloadPage.Show;
    try
      try
        DownloadPage.Download;
        DownloadedWebView2 := NeedWebView2 and FileExists(ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe'));
        DownloadedVCRedist := NeedVCRedist and FileExists(ExpandConstant('{tmp}\vc_redist.x64.exe'));
        DownloadedFFmpeg := NeedFFmpeg and FileExists(ExpandConstant('{tmp}\ffmpeg-essentials.zip'));
        DownloadedYtDlp := NeedYtDlp and FileExists(ExpandConstant('{tmp}\yt-dlp.exe'));
        DownloadedDeno := NeedDeno and FileExists(ExpandConstant('{tmp}\deno.zip'));
        Result := True;
      except
        if DownloadPage.AbortedByUser then
        begin
          Log('Dependency download aborted by user.');
          Result := False;
        end
        else
        begin
          ErrorMsg := Format('%s: %s', [DownloadPage.LastBaseNameOrUrl, GetExceptionMessage]);
          Log('Dependency download warning: ' + ErrorMsg);
          SuppressibleMsgBox(
            FmtMessage(CustomMessage('DownloadWarnMsg'), [ErrorMsg]),
            mbError, MB_OK, IDOK
          );
          DownloadedWebView2 := NeedWebView2 and FileExists(ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe'));
          DownloadedVCRedist := NeedVCRedist and FileExists(ExpandConstant('{tmp}\vc_redist.x64.exe'));
          DownloadedFFmpeg := NeedFFmpeg and FileExists(ExpandConstant('{tmp}\ffmpeg-essentials.zip'));
          DownloadedYtDlp := NeedYtDlp and FileExists(ExpandConstant('{tmp}\yt-dlp.exe'));
          DownloadedDeno := NeedDeno and FileExists(ExpandConstant('{tmp}\deno.zip'));
          Result := True;
        end;
      end;
    finally
      DownloadPage.Hide;
    end;
  end;
end;

function ExtractZipTargets(const ZipPath, DestDir, MatchNames: String): Boolean;
var
  PsCmd: String;
  EscZip: String;
  EscDest: String;
  ResultCode: Integer;
begin
  Result := False;
  EscZip := ZipPath;
  StringChangeEx(EscZip, '''', '''''', True);
  EscDest := DestDir;
  StringChangeEx(EscDest, '''', '''''', True);
  PsCmd := '-NoProfile -ExecutionPolicy Bypass -Command "' +
    'Add-Type -AssemblyName System.IO.Compression.FileSystem; ' +
    '$names = @(' + MatchNames + '); ' +
    '$z = [System.IO.Compression.ZipFile]::OpenRead(''' + EscZip + '''); ' +
    'try { ' +
    'foreach ($e in $z.Entries) { ' +
    '  $fn = [System.IO.Path]::GetFileName($e.FullName).ToLower(); ' +
    '  if ($names -contains $fn) { ' +
    '    $out = Join-Path ''' + EscDest + ''' ([System.IO.Path]::GetFileName($e.FullName)); ' +
    '    [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, $out, $true) ' +
    '  } ' +
    '} ' +
    '} finally { $z.Dispose() }"';
  if Exec('powershell.exe', PsCmd, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    Result := (ResultCode = 0);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  BinDir: String;
  ResultCode: Integer;
  ExePath: String;
begin
  if CurStep <> ssPostInstall then Exit;

  BinDir := ExpandConstant('{app}\bin');
  if DownloadedFFmpeg or DownloadedYtDlp or DownloadedDeno then
    ForceDirectories(BinDir);

  if DownloadedWebView2 then
  begin
    WizardForm.StatusLabel.Caption := FmtMessage(CustomMessage('InstallingDepStatus'), ['WebView2 Runtime']);
    ExePath := ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe');
    Exec(ExePath, '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;

  if DownloadedVCRedist then
  begin
    WizardForm.StatusLabel.Caption := FmtMessage(CustomMessage('InstallingDepStatus'), ['VC++ Runtime x64']);
    ExePath := ExpandConstant('{tmp}\vc_redist.x64.exe');
    if not Exec(ExePath, '/install /quiet /norestart', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
      ShellExec('runas', ExePath, '/install /quiet /norestart', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;

  if DownloadedYtDlp then
  begin
    WizardForm.StatusLabel.Caption := FmtMessage(CustomMessage('InstallingDepStatus'), ['yt-dlp']);
    FileCopy(ExpandConstant('{tmp}\yt-dlp.exe'), AddBackslash(BinDir) + 'yt-dlp.exe', False);
  end;

  if DownloadedFFmpeg then
  begin
    WizardForm.StatusLabel.Caption := FmtMessage(CustomMessage('InstallingDepStatus'), ['FFmpeg + FFprobe']);
    ExtractZipTargets(
      ExpandConstant('{tmp}\ffmpeg-essentials.zip'),
      BinDir,
      '''ffmpeg.exe'',''ffprobe.exe'''
    );
  end;

  if DownloadedDeno then
  begin
    WizardForm.StatusLabel.Caption := FmtMessage(CustomMessage('InstallingDepStatus'), ['Deno']);
    ExtractZipTargets(
      ExpandConstant('{tmp}\deno.zip'),
      BinDir,
      '''deno.exe'''
    );
  end;
end;

; Build with ISCC /DAppVersion=0.1.0 /DAppBinary=<absolute path> TrendWave.iss.
#ifndef AppVersion
#define AppVersion "0.1.0"
#endif
#ifndef AppBinary
#define AppBinary "..\..\target\x86_64-pc-windows-msvc\release\trend-wave.exe"
#endif

[Setup]
AppId={{ADF8CFD7-DFD4-420D-BD4D-D26AE6A0E859}
AppName=Trend Wave
AppVersion={#AppVersion}
AppPublisher=Trend Wave
PrivilegesRequired=lowest
DefaultDirName={autopf}\Trend Wave
DefaultGroupName=Trend Wave
DisableProgramGroupPage=yes
DisableStartupPrompt=yes
ShowLanguageDialog=yes
LanguageDetectionMethod=none
UsePreviousLanguage=no
SetupIconFile=..\icons\trend-wave.ico
UninstallDisplayIcon={app}\trend-wave.exe
OutputDir=..\..\dist
OutputBaseFilename=trend-wave-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "vi"; MessagesFile: "Vietnamese.isl"

[Messages]
en.SelectLanguageTitle=Select Setup Language
en.SelectLanguageLabel=Choose your language for Trend Wave.
vi.SelectLanguageTitle=Select Setup Language
vi.SelectLanguageLabel=Choose your language for Trend Wave.

[Files]
Source: "{#AppBinary}"; DestDir: "{app}"; DestName: "trend-wave.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "language-en.txt"; DestDir: "{localappdata}\Trend Wave"; DestName: "language.txt"; Languages: en; Flags: ignoreversion uninsneveruninstall
Source: "language-vi.txt"; DestDir: "{localappdata}\Trend Wave"; DestName: "language.txt"; Languages: vi; Flags: ignoreversion uninsneveruninstall

[Icons]
Name: "{group}\Trend Wave"; Filename: "{app}\trend-wave.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\trend-wave.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,Trend Wave}"; Flags: postinstall nowait skipifsilent

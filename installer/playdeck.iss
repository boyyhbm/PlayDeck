; PlayDeck — установщик Inno Setup 6.
; Собирается вручную (workflow GitHub Actions менять нельзя, поэтому
; CI отдаёт только exe; exe при первом запуске сам создаёт ярлыки).
; Сборка: cargo build --release, затем python3 tools/make_icon.py --ico
; (генерирует assets\icon.ico из того же знака, что в exe; .ico в
; репозиторий не коммитится), затем открыть этот файл в Inno Setup
; и нажать Compile — получится Output\PlayDeck-Setup.exe.

#define MyAppName "PlayDeck"
#define MyAppVersion "0.6.3"
#define MyAppExeName "playdeck.exe"

[Setup]
AppId={{8E4B1C2A-5F3D-4A9E-B7C1-PlayDeck0001}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher=PlayDeck
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputBaseFilename=PlayDeck-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; Единый знак PlayDeck: иконка установщика из того же генератора,
; что иконка exe/окна/ярлыков (src/icon.rs, tools/make_icon.py).
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
PrivilegesRequired=lowest
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Ярлыки:"
Name: "startmenuicon"; Description: "Создать ярлык в меню «Пуск»"; GroupDescription: "Ярлыки:"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: startmenuicon
Name: "{group}\Удалить {#MyAppName}"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Запустить {#MyAppName}"; Flags: nowait postinstall skipifsilent

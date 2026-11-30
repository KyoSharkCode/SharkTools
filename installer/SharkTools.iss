; Instalador de SharkTools para Windows (Inno Setup 6).
;
; Lo compila la integración continua (.github/workflows/build.yml) a partir de la carpeta
; con el ejecutable y sus licencias:
;   iscc /DAppVersion=0.1.0 /DSourceDir=<carpeta instalada> /DOutputDir=<salida> SharkTools.iss
;
; Se instala para el usuario (sin permisos de administrador), así las actualizaciones que
; descarga SharkTools se instalan sin avisos de Windows. Al terminar (también en una
; actualización silenciosa) vuelve a abrirlo.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\SharkTools"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
; Identificador fijo: con él, una versión nueva sustituye a la anterior.
AppId={{B7A2E5C4-3D1F-4A68-9C0B-6E4F2D8A1C35}
AppName=SharkTools
AppVersion={#AppVersion}
AppVerName=SharkTools {#AppVersion}
AppPublisher=KyoSumiVT
AppCopyright=Copyright (C) 2026 KyoSumiVT
AppPublisherURL=https://github.com/KyoSharkCode/SharkTools
AppSupportURL=https://github.com/KyoSharkCode/SharkTools/issues
AppUpdatesURL=https://github.com/KyoSharkCode/SharkTools/releases
DefaultDirName={autopf}\SharkTools
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir={#OutputDir}
OutputBaseFilename=SharkTools-{#AppVersion}-Setup
SetupIconFile=..\assets\icons\sharktools.ico
UninstallDisplayIcon={app}\SharkTools.exe
UninstallDisplayName=SharkTools
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Cierra SharkTools si está abierto (al actualizar) y no lo reabre por su cuenta: lo hace
; la entrada de [Run].
CloseApplications=force
RestartApplications=no

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "escritorio"; Description: "Crear un acceso directo en el escritorio"; GroupDescription: "Accesos directos:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
; AppUserModelID: el mismo identificador con el que SharkTools envía sus notificaciones.
Name: "{autoprograms}\SharkTools"; Filename: "{app}\SharkTools.exe"; AppUserModelID: "KyoSumiVT.SharkTools"
Name: "{autodesktop}\SharkTools"; Filename: "{app}\SharkTools.exe"; AppUserModelID: "KyoSumiVT.SharkTools"; Tasks: escritorio

[Registry]
; Al desinstalar: fuera el inicio con Windows y el registro de las notificaciones.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "SharkTools"; Flags: dontcreatekey uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\KyoSumiVT.SharkTools"; Flags: dontcreatekey uninsdeletekey

[Run]
; Sin skipifsilent: tras una actualización silenciosa también se vuelve a abrir.
Filename: "{app}\SharkTools.exe"; Description: "Abrir SharkTools"; Flags: nowait postinstall

; Installateur de Music Compagnon (Inno Setup 6) — installation PAR UTILISATEUR, sans droits administrateur.
; Le programme va dans %LOCALAPPDATA%\Programs\Music Compagnon : l'application peut s'y mettre à jour toute seule
; (elle remplace son propre exécutable), comme avant. Compilation :
;   ISCC /DMyVersion=1.7.0 /DSourceExe=C:\chemin\music-compagnon.exe installer\music-compagnon.iss
; Résultat : dist\Music-Compagnon-Setup.exe

#ifndef MyVersion
  #define MyVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\music-compagnon.exe"
#endif

#define MyAppName "Music Compagnon"
#define MyExe "music-compagnon.exe"
#define MyUrl "https://github.com/Tickjo/music-compagnon"

[Setup]
; Identifiant stable de l'application : il permet les mises à jour par-dessus et la désinstallation propre. NE PAS CHANGER.
AppId={{6D2F1A0E-7B7C-4C8A-9E55-3A1C0F6B2D41}
AppName={#MyAppName}
AppVersion={#MyVersion}
AppVerName={#MyAppName} {#MyVersion}
AppPublisher=Tickjo
AppPublisherURL={#MyUrl}
AppSupportURL={#MyUrl}/issues
AppUpdatesURL={#MyUrl}/releases
VersionInfoVersion={#MyVersion}.0
VersionInfoProductName={#MyAppName}
VersionInfoDescription=Installation de {#MyAppName}
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#MyExe}
UninstallDisplayName={#MyAppName}
SetupIconFile=..\assets\logo.ico
OutputDir=..\dist
OutputBaseFilename=Music-Compagnon-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Même nom que le verrou « une seule instance » de l'application : l'installateur attend / propose de la fermer.
AppMutex=Local\MusicCompagnon-SingleInstance
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
french.TaskDesktop=Créer un raccourci sur le Bureau
english.TaskDesktop=Create a desktop shortcut
french.TaskStartup=Lancer Music Compagnon à l'ouverture de Windows (dans la zone de notification)
english.TaskStartup=Start Music Compagnon when Windows starts (in the notification area)
french.RunApp=Lancer {#MyAppName}
english.RunApp=Launch {#MyAppName}
french.AlreadyInstalledV={#MyAppName} %1 est déjà installé.
english.AlreadyInstalledV={#MyAppName} %1 is already installed.
french.AlreadyInstalled={#MyAppName} est déjà installé.
english.AlreadyInstalled={#MyAppName} is already installed.
french.Update=Mettre à jour
english.Update=Update
french.UpdateText=Mettre à jour vers la version {#MyVersion}, ou désinstaller ?
english.UpdateText=Update to version {#MyVersion}, or uninstall?
french.Repair=Réparer
english.Repair=Repair
french.RepairText=Réparer l'installation (réinstalle les fichiers, tes réglages sont conservés), ou désinstaller ?
english.RepairText=Repair the installation (reinstalls the files, your settings are kept), or uninstall?
french.Uninstall=Désinstaller
english.Uninstall=Uninstall
french.Cancel=Annuler
english.Cancel=Cancel
french.DeleteData=Supprimer aussi tes réglages et ton jeton (dossier .music-overlay) ?%nGarde-les si tu comptes réinstaller Music Compagnon.
english.DeleteData=Also delete your settings and token (.music-overlay folder)?%nKeep them if you plan to reinstall Music Compagnon.

[Tasks]
Name: "desktopicon"; Description: "{cm:TaskDesktop}"
Name: "startup"; Description: "{cm:TaskStartup}"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#MyExe}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyExe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyExe}"; Tasks: desktopicon

[Registry]
; Même entrée que celle de l'application (réglage « Lancer avec Windows ») : les deux restent cohérents.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "MusicCompagnon"; \
    ValueData: """{app}\{#MyExe}"" --minimized"; Tasks: startup; Flags: uninsdeletevalue

; Langue choisie à l'installation : l'application la présélectionne à son premier lancement.
Root: HKCU; Subkey: "Software\MusicCompagnon"; ValueType: string; ValueName: "Language"; ValueData: "{language}"; Flags: uninsdeletevalue uninsdeletekeyifempty

[Run]
Filename: "{app}\{#MyExe}"; Description: "{cm:RunApp}"; Flags: nowait postinstall skipifsilent

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

{ Déjà installé : on propose de réparer (ou mettre à jour) / désinstaller, au lieu de réinstaller sans rien demander.
  Pas de question en installation silencieuse (/SILENT, /VERYSILENT). }
function InitializeSetup(): Boolean;
var
  Key, Unins, Installed, Title, Text, Label1: String;
  Choice, Code: Integer;
begin
  Result := True;
  if WizardSilent then Exit;
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6D2F1A0E-7B7C-4C8A-9E55-3A1C0F6B2D41}_is1';
  if not RegQueryStringValue(HKCU, Key, 'UninstallString', Unins) then Exit;
  Unins := RemoveQuotes(Unins);
  if not FileExists(Unins) then Exit;
  if not RegQueryStringValue(HKCU, Key, 'DisplayVersion', Installed) then Installed := '';

  if (Installed <> '') and (Installed <> '{#MyVersion}') then
  begin
    Title := FmtMessage(CustomMessage('AlreadyInstalledV'), [Installed]);
    Label1 := CustomMessage('Update');
    Text := CustomMessage('UpdateText');
  end else
  begin
    Title := CustomMessage('AlreadyInstalled');
    Label1 := CustomMessage('Repair');
    Text := CustomMessage('RepairText');
  end;
  Choice := TaskDialogMsgBox(Title, Text, mbInformation, MB_YESNOCANCEL, [Label1, CustomMessage('Uninstall'), CustomMessage('Cancel')], 0);
  case Choice of
    IDYES: Result := True;                 { réparer / mettre à jour : l'installation continue }
    IDNO:                                  { désinstaller : on lance le désinstalleur d'Inno Setup, puis on quitte }
      begin
        Exec(Unins, '', '', SW_SHOWNORMAL, ewWaitUntilTerminated, Code);
        Result := False;
      end;
  else
    Result := False;
  end;
end;

{ L'application vit dans la zone de notification : « fermer » la réduit. Si elle tourne encore, on la termine pour pouvoir remplacer le fichier. }
procedure StopApp;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyExe}', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(500);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopApp;
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopApp;
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    { entrées de démarrage écrites par l'application elle-même }
    RegDeleteValue(HKCU, RunKey, 'MusicCompagnon');
    RegDeleteValue(HKCU, RunKey, 'DeezerCompagnon');
    if not UninstallSilent then
      if MsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(ExpandConstant('{%USERPROFILE}\.music-overlay'), True, True, True);
  end;
end;

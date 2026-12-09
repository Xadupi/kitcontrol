; Installeur graphique Windows de KitControl (NSIS, Modern UI 2).
;   makensis -DVERSION=1.6.0 -DSTAGE=target/windows-stage -DOUT=dist/kitcontrol-1.6.0-setup.exe packaging/windows/kitcontrol.nsi
; Silencieux : kitcontrol-setup.exe /S  (désinstallation : Uninstall.exe /S)

Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"

!define NOM "KitControl"
!define EDITEUR "Xadupi"
!define CLE_DESINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\KitControl"
; UpgradeCode des anciens .msi (≤ 1.6.0) : sert à les désinstaller avant de s'installer.
!define MSI_UPGRADE "{8C3B4E12-7A9D-4F1E-B2C6-5D8E9F0A1B2C}"

Name "${NOM} ${VERSION}"
OutFile "${OUT}"
InstallDir "$PROGRAMFILES64\${NOM}"
InstallDirRegKey HKLM "Software\${NOM}" "InstallDir"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
BrandingText "${NOM} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1036 "ProductName" "${NOM}"
VIAddVersionKey /LANG=1036 "CompanyName" "${EDITEUR}"
VIAddVersionKey /LANG=1036 "FileDescription" "Installation de ${NOM}"
VIAddVersionKey /LANG=1036 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1036 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1036 "LegalCopyright" "© ${EDITEUR} — MIT"

!define MUI_ICON "${STAGE}/kitcontrol.ico"
!define MUI_UNICON "${STAGE}/kitcontrol.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEFINISHPAGE_BITMAP "${STAGE}/../installeur-cote.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${STAGE}/../installeur-cote.bmp"
!define MUI_WELCOMEPAGE_TITLE "Installation de ${NOM} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "KitControl transforme un vieux téléphone Android branché en USB en écran de contrôle du PC : specs, lecteur de musique et boutons d'action.$\r$\n$\r$\nL'outil adb est fourni : rien d'autre à installer.$\r$\n$\r$\nCliquez sur Suivant pour continuer."
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Ouvrir les réglages de KitControl"
!define MUI_FINISHPAGE_RUN_FUNCTION Lancer
!define MUI_FINISHPAGE_TEXT "KitControl est installé.$\r$\n$\r$\nBranchez le téléphone en USB avec le débogage USB activé : l'appli s'y installe depuis les réglages (« Installer l'appli »)."

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "French"

; Arrête le serveur, les réglages et l'adb fourni, pour pouvoir remplacer ou supprimer les fichiers.
!macro ARRETER
    nsExec::Exec 'taskkill /f /im kitcontrol-admin.exe'
    nsExec::Exec 'taskkill /f /im kitcontrol.exe'
    ${If} ${FileExists} "$INSTDIR\platform-tools\adb.exe"
        nsExec::Exec '"$INSTDIR\platform-tools\adb.exe" kill-server'
    ${EndIf}
    Sleep 500
!macroend

Section "KitControl (requis)" SecMain
    SectionIn RO
    !insertmacro ARRETER
    SetOutPath "$INSTDIR"
    File "${STAGE}/kitcontrol.exe"
    File "${STAGE}/kitcontrol-admin.exe"
    File "${STAGE}/kitcontrol.apk"
    File "${STAGE}/kitcontrol.ico"
    SetOutPath "$INSTDIR\icons"
    File "${STAGE}/icons/*.*"
    SetOutPath "$INSTDIR\platform-tools"
    File "${STAGE}/platform-tools/*.*"
    ; OpenGL logiciel, utilisé seulement si le PC n'a pas de pilote OpenGL 2.0
    SetOutPath "$INSTDIR\mesa"
    File "${STAGE}/mesa/*.*"
    SetOutPath "$INSTDIR"

    SetShellVarContext all
    CreateShortcut "$SMPROGRAMS\KitControl.lnk" "$INSTDIR\kitcontrol-admin.exe" "" "$INSTDIR\kitcontrol.ico" 0 SW_SHOWNORMAL "" "Réglages de KitControl"

    WriteUninstaller "$INSTDIR\Uninstall.exe"
    WriteRegStr HKLM "Software\${NOM}" "InstallDir" "$INSTDIR"
    WriteRegStr HKLM "${CLE_DESINST}" "DisplayName" "${NOM}"
    WriteRegStr HKLM "${CLE_DESINST}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${CLE_DESINST}" "Publisher" "${EDITEUR}"
    WriteRegStr HKLM "${CLE_DESINST}" "DisplayIcon" "$INSTDIR\kitcontrol.ico"
    WriteRegStr HKLM "${CLE_DESINST}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKLM "${CLE_DESINST}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKLM "${CLE_DESINST}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKLM "${CLE_DESINST}" "NoModify" 1
    WriteRegDWORD HKLM "${CLE_DESINST}" "NoRepair" 1
SectionEnd

Section "Lancer le serveur à l'ouverture de session" SecStartup
    SetShellVarContext all
    CreateShortcut "$SMSTARTUP\KitControl (serveur).lnk" "$INSTDIR\kitcontrol.exe" "" "$INSTDIR\kitcontrol.ico" 0 SW_SHOWMINIMIZED "" "Serveur KitControl"
    ; (re)démarre le serveur tout de suite, sans les droits administrateur : sinon, après une
    ; mise à jour, le téléphone resterait « PC injoignable » jusqu'à la prochaine session
    Exec '"$WINDIR\explorer.exe" "$INSTDIR\kitcontrol.exe"'
SectionEnd

Section /o "Raccourci sur le bureau" SecDesktop
    SetShellVarContext all
    CreateShortcut "$DESKTOP\KitControl.lnk" "$INSTDIR\kitcontrol-admin.exe" "" "$INSTDIR\kitcontrol.ico"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Le serveur, la fenêtre de réglages, l'appli Android et adb."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecStartup} "Démarre le serveur KitControl à chaque ouverture de session Windows."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Ajoute un raccourci vers les réglages sur le bureau."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; Les réglages sont ouverts sans les droits administrateur (via l'Explorateur).
Function Lancer
    Exec '"$WINDIR\explorer.exe" "$INSTDIR\kitcontrol-admin.exe"'
FunctionEnd

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "KitControl nécessite Windows 64 bits."
        Abort
    ${EndIf}
    SetRegView 64
    ; Ancienne installation .msi : on la retire (elle se trouve au même endroit).
    StrCpy $3 0
    boucle:
        System::Call 'msi::MsiEnumRelatedProductsW(w "${MSI_UPGRADE}", i 0, i 0, w .r0) i .r2'
        ${If} $2 = 0
        ${AndIf} $3 < 5
            IntOp $3 $3 + 1
            nsExec::Exec 'taskkill /f /im kitcontrol.exe'
            ExecWait 'msiexec.exe /x $0 /qn /norestart'
            Goto boucle
        ${EndIf}
FunctionEnd

Section "Uninstall"
    SetRegView 64
    !insertmacro ARRETER
    SetShellVarContext all
    Delete "$SMPROGRAMS\KitControl.lnk"
    Delete "$SMSTARTUP\KitControl (serveur).lnk"
    Delete "$DESKTOP\KitControl.lnk"
    RMDir /r "$INSTDIR\icons"
    RMDir /r "$INSTDIR\platform-tools"
    RMDir /r "$INSTDIR\mesa"
    Delete "$INSTDIR\kitcontrol.exe"
    Delete "$INSTDIR\kitcontrol-admin.exe"
    Delete "$INSTDIR\kitcontrol.apk"
    Delete "$INSTDIR\kitcontrol.ico"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKLM "${CLE_DESINST}"
    DeleteRegKey HKLM "Software\${NOM}"
    ; La config de l'utilisateur (%APPDATA%\KitControl) est conservée.
SectionEnd

Function un.onInit
    SetRegView 64
FunctionEnd

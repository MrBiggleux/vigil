; Vigil's installer (NSIS 3), for the native version.
;
; Per user, without administrator rights: Vigil goes to
; %LOCALAPPDATA%\Programs\Vigil (like VS Code or Teams), so people on a
; managed work PC can install and update it themselves. Upgrades install over
; the previous version; settings and history (%APPDATA%\app.vigil.monitor) are
; kept, and only removed on uninstall if asked.
;
; Built by the release workflow (.github/workflows/release.yml):
;   makensis /DVERSION=0.4.0-beta.2 /DVIVERSION=0.4.0.0 /DEXE=path\to\vigil-native.exe
;            /DOUTFILE=Vigil-Setup-0.4.0-beta.2.exe packaging\windows\vigil.nsi
; makensis also runs on Linux and macOS (apt install nsis).

Unicode true
SetCompressor /SOLID lzma
ManifestDPIAware true
RequestExecutionLevel user

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef VIVERSION
  !define VIVERSION "0.0.0.0"
!endif
!ifndef EXE
  !error "Pass /DEXE=<path to vigil-native.exe>"
!endif
!ifndef OUTFILE
  !define OUTFILE "Vigil-Setup-${VERSION}.exe"
!endif

!define APP "Vigil"
!define PUBLISHER "MrBiggleux"
!define APP_EXE "Vigil.exe"
; Same key and value as the app's own "Start with Windows" setting
; (vigil-native/src/platform.rs, RUN_VALUE): one setting, two places to change it.
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUN_VALUE "Vigil (native)"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Vigil"
!define DATA_ID "app.vigil.monitor"

Name "${APP}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "Software\${APP}" "InstallDir"
BrandingText "${APP} ${VERSION}"

VIProductVersion "${VIVERSION}"
VIAddVersionKey /LANG=0 "ProductName" "${APP}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileDescription" "${APP} Setup"
VIAddVersionKey /LANG=0 "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=0 "LegalCopyright" "Copyright (c) 2026 ${PUBLISHER}. GNU GPL v3 or later."

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"
!include "FileFunc.nsh"

!define MUI_ICON "..\..\src-tauri\icons\icon.ico"
!define MUI_UNICON "..\..\src-tauri\icons\icon.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"

!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; The first language is the default; Windows' own language picks the other.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"

LangString SecApp ${LANG_ENGLISH} "Vigil"
LangString SecApp ${LANG_FRENCH} "Vigil"
LangString SecStartup ${LANG_ENGLISH} "Start with Windows (in the notification area)"
LangString SecStartup ${LANG_FRENCH} "Lancer avec Windows (dans la zone de notification)"
LangString SecDesktop ${LANG_ENGLISH} "Desktop shortcut"
LangString SecDesktop ${LANG_FRENCH} "Raccourci sur le Bureau"
LangString AskData ${LANG_ENGLISH} "Also delete Vigil's settings, activity and history?$\r$\n$\r$\nKeep them if you plan to install Vigil again."
LangString AskData ${LANG_FRENCH} "Supprimer aussi les réglages, l'activité et l'historique de Vigil ?$\r$\n$\r$\nGardez-les si vous comptez réinstaller Vigil."

; Vigil keeps running in the notification area, and the AI assistant's window
; is the same executable: close them all before replacing or removing it.
!macro StopVigil
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /T /IM ${APP_EXE}'
  Pop $0
  Sleep 800
!macroend

; An update started by Vigil itself (vigil-app/src/self_update.rs) passes
; /S /UPDATE: Vigil is closing by itself, and starts again at the end. Without
; /T: this installer is Vigil's child process and would be killed with it.
Var Update
!macro WaitForVigil
  Sleep 2500
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM ${APP_EXE}'
  Pop $0
  Sleep 800
!macroend

Section "!$(SecApp)" SEC_APP
  SectionIn RO
  ${If} $Update == 1
    !insertmacro WaitForVigil
  ${Else}
    !insertmacro StopVigil
  ${EndIf}
  SetOutPath "$INSTDIR"
  File "/oname=${APP_EXE}" "${EXE}"
  File "/oname=LICENSE.txt" "..\..\LICENSE"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${APP_EXE}"

  WriteRegStr HKCU "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ; Size in KB, for "Installed apps".
  SectionGetSize ${SEC_APP} $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
SectionEnd

Section "$(SecStartup)" SEC_STARTUP
  WriteRegStr HKCU "${RUN_KEY}" "${RUN_VALUE}" '"$INSTDIR\${APP_EXE}" --minimized'
SectionEnd

Section /o "$(SecDesktop)" SEC_DESKTOP
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${APP_EXE}"
SectionEnd

Function .onInstSuccess
  ${If} $Update == 1
    Exec '"$INSTDIR\${APP_EXE}" --updated'
  ${EndIf}
FunctionEnd

; The previous version is still there: bring it back.
Function .onInstFailed
  ${If} $Update == 1
  ${AndIf} ${FileExists} "$INSTDIR\${APP_EXE}"
    Exec '"$INSTDIR\${APP_EXE}" --updated'
  ${EndIf}
FunctionEnd

Function .onInit
  StrCpy $Update 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
  ; An update keeps the choices made since: if Vigil was installed and "Start
  ; with Windows" is now off, leave it off; same for the desktop shortcut.
  ReadRegStr $0 HKCU "Software\${APP}" "InstallDir"
  ${If} $0 != ""
    ReadRegStr $1 HKCU "${RUN_KEY}" "${RUN_VALUE}"
    ${If} $1 == ""
      !insertmacro UnselectSection ${SEC_STARTUP}
    ${EndIf}
    ${If} ${FileExists} "$DESKTOP\${APP}.lnk"
      !insertmacro SelectSection ${SEC_DESKTOP}
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "Uninstall"
  !insertmacro StopVigil
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\${APP}"
  ; Settings, journal, history, API key references: kept unless asked (and
  ; always kept in a silent uninstall). API keys themselves live in Windows'
  ; Credential Manager, not in these folders.
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(AskData)" /SD IDNO IDNO keep
    RMDir /r "$APPDATA\${DATA_ID}"
    RMDir /r "$LOCALAPPDATA\${DATA_ID}"
  keep:
SectionEnd

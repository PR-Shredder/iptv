; Maakt het installatieprogramma. Eerst target\PulseTv vullen met build.ps1, dan:
;   makensis -DVERSION=0.6.0 windows/setup.nsi
Unicode true
!include MUI2.nsh
!ifndef SOURCE
  !define SOURCE "..\target\PulseTv"
!endif
!ifndef OUTPUT
  !define OUTPUT "..\target\PulseTv-setup.exe"
!endif
; site/test.sh makes a version that installs next to the normal one.
!ifndef NAME
  !define NAME "PulseTv"
!endif
!ifndef FOURTH
  !define FOURTH 0
!endif
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"

Name "${NAME}"
OutFile "${OUTPUT}"
SetCompressor /SOLID lzma
; For this user only: no administrator needed, and the app can update itself there.
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
VIProductVersion "${VERSION}.${FOURTH}"
VIAddVersionKey ProductName "${NAME}"
VIAddVersionKey FileDescription "${NAME} setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright ""

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "setup.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "setup.bmp"
!define MUI_FINISHPAGE_RUN "$INSTDIR\mijn-iptv.exe"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Dutch"
LangString RUNNING ${LANG_ENGLISH} "${NAME} is still open. Close it and try again."
LangString RUNNING ${LANG_DUTCH} "${NAME} is nog open. Sluit de app en probeer het opnieuw."

; Windows does not let anyone write to a program that is running.
!macro CLOSED DIR
  ${If} ${FileExists} "${DIR}\mijn-iptv.exe"
    ${Do}
      ClearErrors
      FileOpen $0 "${DIR}\mijn-iptv.exe" a
      ${IfNot} ${Errors}
        FileClose $0
        ${Break}
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(RUNNING)" /SD IDCANCEL IDRETRY +2
      Abort
    ${Loop}
  ${EndIf}
!macroend

; Until 0.6.0 the app was called Mijn IPTV and had its own folder.
!define OLD "$LOCALAPPDATA\Programs\Mijn IPTV"

Section
  !insertmacro CLOSED "$INSTDIR"
!if "${NAME}" == "PulseTv"
  !insertmacro CLOSED "${OLD}"
  RMDir /r "${OLD}\libvlc"
  Delete "${OLD}\mijn-iptv.exe"
  Delete "${OLD}\mijn-iptv.old"
  Delete "${OLD}\mijn-iptv.new"
  Delete "${OLD}\icon.ico"
  Delete "${OLD}\uninstall.exe"
  RMDir "${OLD}"
  Delete "$SMPROGRAMS\Mijn IPTV.lnk"
  Delete "$DESKTOP\Mijn IPTV.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\MijnIPTV"
!endif
  RMDir /r "$INSTDIR\libvlc"
  SetOutPath "$INSTDIR"
  File "${SOURCE}\mijn-iptv.exe"
  File "icon.ico"
  File /r "${SOURCE}\libvlc"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\mijn-iptv.exe" "" "$INSTDIR\icon.ico"
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\mijn-iptv.exe" "" "$INSTDIR\icon.ico"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${KEY}" DisplayName "${NAME}"
  WriteRegStr HKCU "${KEY}" DisplayIcon "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${KEY}" UninstallString '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" NoModify 1
  WriteRegDWORD HKCU "${KEY}" NoRepair 1
SectionEnd

; Playlists and favorites are in %LOCALAPPDATA%\mijn-iptv and stay.
Section Uninstall
  !insertmacro CLOSED "$INSTDIR"
  RMDir /r "$INSTDIR\libvlc"
  Delete "$INSTDIR\mijn-iptv.exe"
  Delete "$INSTDIR\mijn-iptv.old"
  Delete "$INSTDIR\mijn-iptv.new"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${KEY}"
SectionEnd

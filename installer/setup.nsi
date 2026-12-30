; Per-user installer. Never asks for administrator rights.
; Build with: makensis /DVERSION=0.1.0 /DEXE=path\to\DesktopWidgets.exe installer\setup.nsi

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef EXE
  !define EXE "..\target\release\DesktopWidgets.exe"
!endif

!define NAME "Desktop Widgets"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\DesktopWidgets"

Name "${NAME}"
OutFile "..\dist\DesktopWidgets-${VERSION}-setup.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Desktop Widgets"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT License"

!define MUI_ICON "..\assets\app.ico"
!define MUI_UNICON "..\assets\app.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\DesktopWidgets.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Asks a running copy to save and quit, and waits up to five seconds for it.
!macro CloseApp
  StrCpy $1 0
  ${Do}
    FindWindow $0 "DesktopWidgetsControl"
    ${If} $0 == 0
    ${OrIf} $1 >= 20
      ${ExitDo}
    ${EndIf}
    ${If} $1 == 0
      SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=2000
    ${EndIf}
    Sleep 250
    IntOp $1 $1 + 1
  ${Loop}
  Sleep 300
!macroend

Section "Install"
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  File "/oname=DesktopWidgets.exe" "${EXE}"
  File "/oname=LICENSE.txt" "..\LICENSE"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\DesktopWidgets.exe"

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\DesktopWidgets.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Desktop Widgets contributors"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$INSTDIR\DesktopWidgets.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DesktopWidgets"
  DeleteRegKey HKCU "${UNINSTALL}"

  ; Notes and lists are the user's own work, so keep them unless told otherwise.
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 \
    "Also delete your widgets, notes and settings?" /SD IDNO IDNO keep
  Delete "$APPDATA\DesktopWidgets\config.json"
  Delete "$APPDATA\DesktopWidgets\config.damaged.json"
  RMDir "$APPDATA\DesktopWidgets"
  keep:
SectionEnd

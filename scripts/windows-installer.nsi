Unicode True

!include "MUI2.nsh"

!ifndef VERSION
  !error "VERSION define is required"
!endif
!ifndef VERSION_QUAD
  !error "VERSION_QUAD define is required"
!endif
!ifndef SOURCE_DIR
  !error "SOURCE_DIR define is required"
!endif
!ifndef OUTPUT_EXE
  !error "OUTPUT_EXE define is required"
!endif
!ifndef PAYLOAD_SHA256
  !error "PAYLOAD_SHA256 define is required"
!endif
!ifndef PAYLOAD_SIZE_KB
  !define PAYLOAD_SIZE_KB 0
!endif
!ifndef SIGNING_MODE
  !define SIGNING_MODE "unsigned"
!endif

!define APP_NAME "LawKB"
!define APP_ID "LawKB"
!define INSTALL_SUBDIR "app"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LawKB"

Name "${APP_NAME} ${VERSION}"
OutFile "${OUTPUT_EXE}"
InstallDir "$LOCALAPPDATA\Programs\LawKB"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
BrandingText "LawKB ${VERSION}"
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VERSION_QUAD}"
VIAddVersionKey /LANG=1033 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "FileDescription" "LawKB offline legal knowledge base installer"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "CompanyName" "LawKB"
VIAddVersionKey /LANG=1033 "LegalCopyright" "LawKB contributors; MIT"

!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Install LawKB ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "This installs the offline LawKB desktop app, CLI, worker, and bundled application resources.$\r$\n$\r$\nClose any running LawKB desktop before upgrading. User workspaces and backups are never stored in the installation directory and are not removed by this installer.$\r$\n$\r$\nSigning mode: ${SIGNING_MODE}"
!define MUI_DIRECTORYPAGE_TEXT_TOP "Choose the application installation directory. LawKB installs its files in the '${INSTALL_SUBDIR}' subdirectory. Your legal knowledge workspaces remain in directories you choose separately."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchLawKB
!define MUI_FINISHPAGE_RUN_TEXT "Launch LawKB"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Function LaunchLawKB
  ExecShell "open" "$INSTDIR\${INSTALL_SUBDIR}\bin\lawkb-desktop.exe"
FunctionEnd

Function .onInit
  SetShellVarContext current
FunctionEnd

Section "LawKB application" SecMain
  SetShellVarContext current

  ; Only the dedicated app subdirectory is replaced on upgrade. Arbitrary files
  ; under the user-selected installation root and all workspaces are preserved.
  RMDir /r "$INSTDIR\${INSTALL_SUBDIR}"
  CreateDirectory "$INSTDIR"
  SetOutPath "$INSTDIR\${INSTALL_SUBDIR}"
  File /r "${SOURCE_DIR}\*.*"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  !ifndef SKIP_SHORTCUTS
    CreateDirectory "$SMPROGRAMS\LawKB"
    CreateShortCut "$SMPROGRAMS\LawKB\LawKB.lnk" \
      "$INSTDIR\${INSTALL_SUBDIR}\bin\lawkb-desktop.exe" "" \
      "$INSTDIR\${INSTALL_SUBDIR}\bin\lawkb-desktop.exe" 0
    CreateShortCut "$DESKTOP\LawKB.lnk" \
      "$INSTDIR\${INSTALL_SUBDIR}\bin\lawkb-desktop.exe" "" \
      "$INSTDIR\${INSTALL_SUBDIR}\bin\lawkb-desktop.exe" 0
  !endif

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "LawKB contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" \
    "$INSTDIR\${INSTALL_SUBDIR}\bin\lawkb-desktop.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" \
    '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" \
    '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "PayloadTreeSha256" "${PAYLOAD_SHA256}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "SigningMode" "${SIGNING_MODE}"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" ${PAYLOAD_SIZE_KB}
SectionEnd

Section "Uninstall"
  SetShellVarContext current

  Delete "$DESKTOP\LawKB.lnk"
  Delete "$SMPROGRAMS\LawKB\LawKB.lnk"
  RMDir "$SMPROGRAMS\LawKB"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"

  ; Never remove user workspaces, APPDATA preferences, LOCALAPPDATA lock files,
  ; or arbitrary files outside the dedicated app subdirectory.
  RMDir /r "$INSTDIR\${INSTALL_SUBDIR}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd

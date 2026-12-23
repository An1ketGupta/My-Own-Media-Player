; Velour per-user installer. Built by scripts/package_windows.py, which passes:
;   VERSION, VERSION_NUMERIC (a.b.c.d), SOURCE_DIR (the assembled bundle), OUTFILE, ICON
; Installs to %LOCALAPPDATA%\Programs\Velour without administrator rights. It never changes file
; associations. Uninstall keeps settings, history and playlists unless the person ticks removal.
; The app was called Hushframe before 0.1.0-alpha.2. Setup removes that installation unless the
; person unticks it; the app itself takes over the saved data when it first starts.
; Checks can define PRODUCT and EARLIER to use names that no real installation has.
Unicode true
ManifestDPIAware true
; zlib keeps the whole stub under the zlib/libpng license (the LZMA module is CPL-1.0).
SetCompressor /SOLID zlib
RequestExecutionLevel user

!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef PRODUCT
  !define PRODUCT "Velour"
!endif
!ifndef EARLIER
  !define EARLIER "Hushframe"
!endif
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"
!define EARLIER_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${EARLIER}"

Name "${PRODUCT}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "${PRODUCT} ${VERSION}"

VIProductVersion "${VERSION_NUMERIC}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${PRODUCT} installer"
VIAddVersionKey "CompanyName" "Velour contributors"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\velour.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${PRODUCT}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${SOURCE_DIR}\licenses\Velour-GPL-3.0-or-later.txt"
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_DIRECTORYPAGE_TEXT_TOP "Choose a new or empty folder, or keep the folder where Velour is already installed."
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; Only a registered installation can contain the bundle directories we replace below.
Function CheckInstallDirectory
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  StrCmp $0 "" check_empty
  GetFullPathName $0 "$0"
  GetFullPathName $1 "$INSTDIR"
  StrCmp $0 $1 0 invalid
  IfFileExists "$INSTDIR\Uninstall.exe" 0 check_empty
  IfFileExists "$INSTDIR\BUILD_INFO.json" valid check_empty

check_empty:
  IfFileExists "$INSTDIR\*.*" 0 valid
  ClearErrors
  FindFirst $0 $1 "$INSTDIR\*"
  IfErrors invalid
next_entry:
  StrCmp $1 "" empty
  StrCmp $1 "." skip_entry
  StrCmp $1 ".." skip_entry
  FindClose $0
  Goto invalid
skip_entry:
  FindNext $0 $1
  Goto next_entry
empty:
  FindClose $0
valid:
  ClearErrors
  Return
invalid:
  SetErrors
FunctionEnd

Function .onVerifyInstDir
  Call CheckInstallDirectory
  IfErrors 0 +2
  Abort
FunctionEnd

Section "Velour (required)" SecApp
  SectionIn RO
  ; Silent installs skip the directory page, so check again before touching files.
  Call CheckInstallDirectory
  IfErrors 0 destination_ready
  MessageBox MB_OK|MB_ICONSTOP "Choose a new or empty folder, or use the existing Velour installation folder." /SD IDOK
  SetErrorLevel 2
  Abort
destination_ready:
  SetOutPath "$INSTDIR"
  ; An upgrade replaces the whole bundle so no stale engine file survives next to a new executable.
  RMDir /r "$INSTDIR\runtime"
  RMDir /r "$INSTDIR\licenses"
  File /r "${SOURCE_DIR}\*.*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Velour contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\velour.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
SectionEnd

Section "Start menu shortcut" SecStart
  CreateShortCut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\velour.exe"
SectionEnd

Section /o "Desktop shortcut" SecDesktop
  CreateShortCut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\velour.exe"
SectionEnd

Section "Remove ${EARLIER}" SecEarlier
  ReadRegStr $0 HKCU "${EARLIER_KEY}" "InstallLocation"
  StrCmp $0 "" earlier_done
  IfFileExists "$0\Uninstall.exe" 0 earlier_done
  IfFileExists "$0\hushframe.exe" 0 earlier_closed
  ; Windows refuses to write to an open program. Leave it whole instead of half removed.
  ClearErrors
  FileOpen $1 "$0\hushframe.exe" a
  IfErrors earlier_open
  FileClose $1
earlier_closed:
  ; "_?=" runs the uninstaller in place, so ExecWait really waits. Silent removal keeps saved data.
  ExecWait '"$0\Uninstall.exe" /S _?=$0'
  Delete "$0\Uninstall.exe"
  RMDir "$0"
  Goto earlier_done
earlier_open:
  MessageBox MB_OK|MB_ICONINFORMATION "${EARLIER} is open, so it was not removed. Close it, then remove it in Settings > Apps." /SD IDOK
earlier_done:
  ClearErrors
SectionEnd

; Offer the removal only where the earlier app is installed.
Function .onInit
  ReadRegStr $0 HKCU "${EARLIER_KEY}" "InstallLocation"
  StrCmp $0 "" hide_earlier
  IfFileExists "$0\Uninstall.exe" keep_earlier
hide_earlier:
  SectionSetFlags ${SecEarlier} 0
  SectionSetText ${SecEarlier} ""
keep_earlier:
  ClearErrors
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "The player, its playback engine and license notices."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStart} "Add ${PRODUCT} to the Start menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Add a ${PRODUCT} shortcut to the desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecEarlier} "${EARLIER} is the earlier name of this app. Your settings, history and playlists are kept."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "un.${PRODUCT}" UnSecApp
  SectionIn RO
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  Delete "$INSTDIR\velour.exe"
  Delete "$INSTDIR\BUILD_INFO.json"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt"
  RMDir /r "$INSTDIR\runtime"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\Uninstall.exe"
  ; Removes the folder only if nothing else was put there.
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd

Section /o "un.Also delete my settings, history and playlists" UnSecData
  RMDir /r "$APPDATA\${PRODUCT}"
  RMDir /r "$LOCALAPPDATA\${PRODUCT}"
SectionEnd

!insertmacro MUI_UNFUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecApp} "Remove the installed player and its shortcuts."
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecData} "Permanently delete saved settings, watch history, resume points and playlists. Your media files are never touched."
!insertmacro MUI_UNFUNCTION_DESCRIPTION_END

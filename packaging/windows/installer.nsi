; The installer for Windows, for one user and without an administrator. packaging/windows/package.sh
; runs it with VERSION, FILES (the folder to install), ICON and OUT.
;
;   setup.exe /S               installs without asking
;   setup.exe /S /D=C:\Folder  into another folder

; The programs are for 64 bits, so the installer is too: Wine without its 32-bit part can run it.
Target amd64-unicode
SetCompressor /SOLID lzma
!include MUI2.nsh
!include Sections.nsh
!include WinMessages.nsh

!define NAME "NoteBrace"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"

Name "${NAME}"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
ManifestDPIAware true
BrandingText "${NAME} ${VERSION}"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\notebrace-app.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${NAME}"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "Installer of ${NAME}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "The NoteBrace contributors"

; Windows does not let anybody replace a program that runs.
!macro WaitUntilClosed
  again:
  IfFileExists "$INSTDIR\notebrace-app.exe" 0 closed
  ClearErrors
  FileOpen $0 "$INSTDIR\notebrace-app.exe" a
  IfErrors 0 release
  MessageBox MB_RETRYCANCEL|MB_ICONINFORMATION "${NAME} is open. Close it, then choose Retry." /SD IDCANCEL IDRETRY again
  SetErrorLevel 2
  Quit
  release:
  FileClose $0
  closed:
!macroend

; Explorer keeps in mind who opens what until it hears this.
!macro TellExplorer
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

; New programs learn about a changed PATH from this.
!macro TellAboutPath
  SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
!macroend

Section "${NAME}" App
  SectionIn RO
  !insertmacro WaitUntilClosed
  ; One in another folder would stay without a way to remove it, and the command would go on starting it.
  ReadRegStr $1 HKCU "${UNINSTALL}" "InstallLocation"
  StrCmp $1 "" moved
  StrCmp $1 "$INSTDIR" moved
  IfFileExists "$1\uninstall.exe" 0 moved
  DetailPrint "Removing ${NAME} from $1"
  ExecWait '"$1\uninstall.exe" /S _?=$1'
  IfFileExists "$1\notebrace-app.exe" moved
  Delete "$1\uninstall.exe"
  RMDir "$1"
  moved:
  SetOutPath "$INSTDIR"
  File "${FILES}\notebrace-app.exe"
  File "${FILES}\notebrace.exe"
  SetOutPath "$INSTDIR\Licences"
  File "${FILES}\Licences\*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\notebrace-app.exe"

  DetailPrint "Adding ${NAME} to Open with"
  nsExec::ExecToLog '"$INSTDIR\notebrace-app.exe" --register-file-kinds'
  Pop $0
  !insertmacro TellExplorer

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\notebrace-app.exe,0"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "The NoteBrace contributors"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  SectionGetSize ${App} $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
SectionEnd

Section "The command notebrace" Command
  nsExec::ExecToLog '"$INSTDIR\notebrace-app.exe" --add-to-path'
  Pop $0
  !insertmacro TellAboutPath
SectionEnd

Section /o "Icon on the desktop" Desktop
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\notebrace-app.exe"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${App} "The editor, and its place in the Start menu and under Open with."
  !insertmacro MUI_DESCRIPTION_TEXT ${Command} "Opens files from a terminal: notebrace notes.txt"
  !insertmacro MUI_DESCRIPTION_TEXT ${Desktop} "Opens ${NAME} from the desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; Only what the installer has put there goes: the folder may hold other files.
Section "Uninstall"
  !insertmacro WaitUntilClosed
  nsExec::ExecToLog '"$INSTDIR\notebrace-app.exe" --unregister-file-kinds'
  Pop $0
  !insertmacro TellExplorer
  nsExec::ExecToLog '"$INSTDIR\notebrace-app.exe" --remove-from-path'
  Pop $0
  !insertmacro TellAboutPath
  Delete "$INSTDIR\notebrace-app.exe"
  Delete "$INSTDIR\notebrace.exe"
  Delete "$INSTDIR\Licences\OFL-Inter.txt"
  Delete "$INSTDIR\Licences\OFL-JetBrainsMono.txt"
  Delete "$INSTDIR\Licences\OTHERS.txt"
  Delete "$INSTDIR\Licences\mingw-w64.txt"
  Delete "$INSTDIR\Licences\RUST-STANDARD-LIBRARY.html"
  Delete "$INSTDIR\Licences\LICENSE-MIT"
  Delete "$INSTDIR\Licences\LICENSE-APACHE"
  Delete "$INSTDIR\Licences\NOTICE"
  Delete "$INSTDIR\Licences\THIRD-PARTY.md"
  RMDir "$INSTDIR\Licences"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd

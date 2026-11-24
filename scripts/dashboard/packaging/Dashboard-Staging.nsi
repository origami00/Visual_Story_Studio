Unicode true
Name "Visual Story Studio Dashboard (Staging)"
OutFile "${VSS_INSTALLER}"
InstallDir "$LOCALAPPDATA\Programs\VSS Dashboard Staging"
RequestExecutionLevel user
SetCompressor /SOLID lzma

VIProductVersion "${VSS_NUMERIC_VERSION}"
VIAddVersionKey "ProductName" "Visual Story Studio Dashboard (Staging)"
VIAddVersionKey "ProductVersion" "${VSS_DISPLAY_VERSION}"
VIAddVersionKey "FileDescription" "Visual Story Studio Dashboard Staging Test Setup"
VIAddVersionKey "FileVersion" "${VSS_NUMERIC_VERSION}"
VIAddVersionKey "LegalCopyright" "Visual Story Studio contributors"
VIAddVersionKey "OriginalFilename" "${VSS_INSTALLER}"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\VSSDashboardStaging"
!define START_SHORTCUT "$SMPROGRAMS\Visual Story Studio Dashboard Staging.lnk"

Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section "Dashboard (Staging)"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "payload\Start-Staging.cmd"
  File "payload\README.txt"

  SetOutPath "$INSTDIR\scripts\dashboard"
  File "payload\scripts\dashboard\start-dashboard.ps1"
  SetOutPath "$INSTDIR\dashboard\service\target\x86_64-pc-windows-msvc\release"
  File "payload\dashboard\service\target\x86_64-pc-windows-msvc\release\vss-dashboard.exe"
  SetOutPath "$INSTDIR\dashboard\web\dist"
  File "payload\dashboard\web\dist\index.html"
  SetOutPath "$INSTDIR\dashboard\web\dist\assets"
  File "payload\dashboard\web\dist\assets\app.js"
  File "payload\dashboard\web\dist\assets\app.css"

  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  StrCmp $0 $INSTDIR 0 new_shortcut
  IfFileExists "${START_SHORTCUT}" shortcut_ready
new_shortcut:
  CreateShortCut "${START_SHORTCUT}" "$INSTDIR\Start-Staging.cmd"
shortcut_ready:
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Visual Story Studio Dashboard (Staging)"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VSS_DISPLAY_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "${START_SHORTCUT}"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  Delete "$INSTDIR\Start-Staging.cmd"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\scripts\dashboard\start-dashboard.ps1"
  Delete "$INSTDIR\dashboard\service\target\x86_64-pc-windows-msvc\release\vss-dashboard.exe"
  Delete "$INSTDIR\dashboard\web\dist\index.html"
  Delete "$INSTDIR\dashboard\web\dist\assets\app.js"
  Delete "$INSTDIR\dashboard\web\dist\assets\app.css"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR\scripts\dashboard"
  RMDir "$INSTDIR\scripts"
  RMDir "$INSTDIR\dashboard\service\target\x86_64-pc-windows-msvc\release"
  RMDir "$INSTDIR\dashboard\service\target\x86_64-pc-windows-msvc"
  RMDir "$INSTDIR\dashboard\service\target"
  RMDir "$INSTDIR\dashboard\service"
  RMDir "$INSTDIR\dashboard\web\dist\assets"
  RMDir "$INSTDIR\dashboard\web\dist"
  RMDir "$INSTDIR\dashboard\web"
  RMDir "$INSTDIR\dashboard"
  RMDir "$INSTDIR"
SectionEnd

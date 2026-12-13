Unicode true
RequestExecutionLevel user
Name "Visual Story Studio Development fixture setup"
OutFile "vss-development-fixture-setup.exe"
InstallDir "$TEMP\vss-development-setup-${VSS_SETUP_ID}"
SilentInstall silent
CRCCheck force
VIProductVersion "${VSS_SETUP_VERSION}"
VIAddVersionKey "ProductName" "Visual Story Studio Development fixture setup"
VIAddVersionKey "FileDescription" "Isolated Development package intake"
VIAddVersionKey "FileVersion" "${VSS_SETUP_VERSION}"

Function .onInit
  ; Ignore the NSIS /D override. Only the disposable intake can supply readiness.
  StrCpy $INSTDIR "$TEMP\vss-development-setup-${VSS_SETUP_ID}"
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR")i.r0'
  StrCmp $0 "-1" reject
  IntOp $1 $0 & 0x410
  StrCmp $1 "16" 0 reject
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\.vss-ready")i.r0'
  StrCmp $0 "-1" reject
  IntOp $1 $0 & 0x410
  StrCmp $1 "0" 0 reject
  ClearErrors
  FileOpen $2 "$INSTDIR\.vss-ready" r
  IfErrors reject
  FileRead $2 $3
  FileClose $2
  StrCmp $3 "${VSS_SETUP_ID}" 0 reject
  IfFileExists "$INSTDIR\candidate.zip" reject 0
  Return

  reject:
    SetErrorLevel 17
    Abort
FunctionEnd

Section "Verified Development archive intake"
  SetOverwrite off
  ClearErrors
  SetOutPath "$INSTDIR"
  File "candidate.zip"
  IfErrors failure
  SetErrorLevel 0
  Goto complete
  failure:
    SetErrorLevel 18
  complete:
SectionEnd

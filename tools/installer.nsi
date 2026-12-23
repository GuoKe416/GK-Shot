Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\GK-Shot"
Name "GK-Shot ${VERSION}"
OutFile "${SETUP}"
InstallDir "$LOCALAPPDATA\Programs\GK-Shot"
InstallDirRegKey HKCU "${REGKEY}" "InstallLocation"
SetCompressor /SOLID lzma
SetCompressorDictSize 64
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "GK-Shot"
VIAddVersionKey "FileDescription" "GK-Shot Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GuoKe"
!define MUI_ICON "..\assets\gk-shot.ico"
!define MUI_UNICON "..\assets\gk-shot.ico"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\GK-Shot.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "GK-Shot"
    SetShellVarContext current
    SetOutPath "$INSTDIR"
    ; Remove the former bundled FFmpeg files when upgrading. Windows otherwise
    ; loads DLLs next to the native helpers before the new runtime cache in PATH.
    Delete "$INSTDIR\studio\resources\electron\native\bin\win32-x64\ffmpeg-shared.exe"
    Delete "$INSTDIR\studio\resources\electron\native\bin\win32-x64\avcodec-62.dll"
    Delete "$INSTDIR\studio\resources\electron\native\bin\win32-x64\avformat-62.dll"
    Delete "$INSTDIR\studio\resources\electron\native\bin\win32-x64\avutil-60.dll"
    Delete "$INSTDIR\studio\resources\electron\native\bin\win32-x64\swscale-9.dll"
    Delete "$INSTDIR\studio\resources\electron\native\bin\win32-x64\avdevice-62.dll"
    Delete "$INSTDIR\studio\resources\electron\native\bin\win32-x64\swresample-6.dll"
    Delete "$INSTDIR\studio\resources\electron\native\bin\win32-x64\avfilter-11.dll"
    File "${TREE}\GK-Shot.exe"
    File "${TREE}\README.md"
    File "${TREE}\LICENSE"
    File /r "${TREE}\assets"
    File /r "${TREE}\docs"
    File /r "${TREE}\ocr"
    File /r "${TREE}\studio"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\GK-Shot.lnk" "$INSTDIR\GK-Shot.exe"
    CreateShortcut "$DESKTOP\GK-Shot.lnk" "$INSTDIR\GK-Shot.exe"
    WriteRegStr HKCU "${REGKEY}" "DisplayName" "GK-Shot"
    WriteRegStr HKCU "${REGKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${REGKEY}" "Publisher" "GuoKe"
    WriteRegStr HKCU "${REGKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\GK-Shot.exe"
    WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${REGKEY}" "URLInfoAbout" "https://github.com/GuoKe416/GK-Shot"
    WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
    StrCmp $0 "$INSTDIR" 0 files
    Delete "$SMPROGRAMS\GK-Shot.lnk"
    Delete "$DESKTOP\GK-Shot.lnk"
    DeleteRegKey HKCU "${REGKEY}"
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "GK-Shot"
    StrCmp $0 '"$INSTDIR\GK-Shot.exe"' 0 files
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "GK-Shot"
files:
    !include "${UNINSTALL_LIST}"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd

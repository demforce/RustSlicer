Unicode true
RequestExecutionLevel user
Name "OrcaRust offline 0.2.0-beta.1"
OutFile "OrcaRust-0.2.0-beta.1-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\OrcaRust"
SetCompressor /SOLID lzma
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles
Section
 SetShellVarContext current
 SetOutPath "$INSTDIR"
 File /r "portable\*"
 WriteUninstaller "$INSTDIR\Uninstall.exe"
 CreateShortcut "$SMPROGRAMS\OrcaRust.lnk" "$INSTDIR\orca-rust-desktop.exe"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OrcaRust" "DisplayName" "OrcaRust offline"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OrcaRust" "DisplayVersion" "0.2.0-beta.1"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OrcaRust" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
 SetShellVarContext current
 Delete "$SMPROGRAMS\OrcaRust.lnk"
 DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OrcaRust"
 !include "remove.nsh"
 Delete "$INSTDIR\Uninstall.exe"
 RMDir "$INSTDIR\calibration"
 RMDir "$INSTDIR"
SectionEnd

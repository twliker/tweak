; TWeak 설치 파일 (NSIS 3, 유니코드). 빌드는 tools/installer/build.ps1이 한다.
;
; 기존 TW-Overlay 설치(electron-builder NSIS oneClick)와 같은 방식:
; - 묻지 않고 현재 사용자 폴더(%LOCALAPPDATA%\Programs\TWeak)에 설치한다. 관리자 권한이 필요 없다.
; - 바탕 화면·시작 메뉴 바로가기, "앱 및 기능" 제거 항목을 만든다. 설치가 끝나면 TWeak을 켠다.
; - 자동 업데이트는 `설치파일 /S --updated`로 조용히 설치한 뒤 TWeak을 다시 켠다(updater.rs `launch_installer`).
;   업데이트 때는 사용자가 지운 바탕 화면 바로가기를 다시 만들지 않는다.
; - TWeak이 켜져 있으면: 직접 설치는 끄고 다시 시도하라고 묻고, 조용한 설치는 30초까지 꺼지기를 기다린 뒤 끈다.
; - 제거해도 사용자 데이터(%APPDATA%\TWeak)는 남긴다(기존 앱도 남겼다). Windows 시작 때 실행 등록은 지운다.
;
; 빌드 때 넘기는 값: VERSION(1.2.3 또는 1.2.3-beta.1), VI_VERSION(숫자 네 자리 1.2.3.0), SRC_EXE, SRC_ASSETS, ICON, OUT_FILE

Unicode true
!macro REQUIRE NAME
  !ifndef ${NAME}
    !error "${NAME}을 /D로 넘겨 주세요 (tools/installer/build.ps1)."
  !endif
!macroend
!insertmacro REQUIRE VERSION
!insertmacro REQUIRE VI_VERSION
!insertmacro REQUIRE SRC_EXE
!insertmacro REQUIRE SRC_ASSETS
!insertmacro REQUIRE ICON
!insertmacro REQUIRE OUT_FILE

!include LogicLib.nsh
!include FileFunc.nsh

!define APP "TWeak"
!define EXE "TWeak.exe"
!define UNINSTALLER "Uninstall TWeak.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\TWeak"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
; 업데이트 때 켜져 있던 TWeak이 꺼지기를 기다리는 시간 (0.5초 단위)
!define WAIT_TICKS 60

Name "${APP}"
Caption "${APP} ${VERSION} 설치"
UninstallCaption "${APP} 제거"
BrandingText "${APP} ${VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "${ICON}"
UninstallIcon "${ICON}"
ShowInstDetails nevershow
ShowUninstDetails nevershow
AutoCloseWindow true
ManifestDPIAware true

LoadLanguageFile "${NSISDIR}\Contrib\Language files\Korean.nlf"

VIProductVersion "${VI_VERSION}"
VIAddVersionKey /LANG=1042 "ProductName" "${APP}"
VIAddVersionKey /LANG=1042 "FileDescription" "${APP} 설치"
VIAddVersionKey /LANG=1042 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "CompanyName" "${APP}"
VIAddVersionKey /LANG=1042 "LegalCopyright" "${APP}"

Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Var Updated

; TWeak.exe를 쓸 수 있을 때까지 (켜져 있으면 잠겨 있다). $0 = 1이면 쓸 수 있음.
!macro TRY_UNLOCK
  StrCpy $0 1
  ${If} ${FileExists} "$INSTDIR\${EXE}"
    ClearErrors
    FileOpen $1 "$INSTDIR\${EXE}" a
    ${If} ${Errors}
      StrCpy $0 0
    ${Else}
      FileClose $1
    ${EndIf}
  ${EndIf}
!macroend

!macro CLOSE_APP UN
Function ${UN}CloseApp
  !insertmacro TRY_UNLOCK
  ${If} $0 == 1
    Return
  ${EndIf}
  ${If} ${Silent}
    ; 자동 업데이트: TWeak이 스스로 꺼지는 중이다.
    StrCpy $2 0
    ${DoWhile} $2 < ${WAIT_TICKS}
      Sleep 500
      !insertmacro TRY_UNLOCK
      ${If} $0 == 1
        Return
      ${EndIf}
      IntOp $2 $2 + 1
    ${Loop}
    nsExec::Exec 'taskkill /F /IM "${EXE}"'
    Pop $1
    Sleep 1500
    !insertmacro TRY_UNLOCK
    ${If} $0 == 1
      Return
    ${EndIf}
    SetErrorLevel 2
    Abort
  ${EndIf}
  ${Do}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "TWeak이 켜져 있습니다.$\r$\nTWeak을 끈 뒤 [다시 시도]를 눌러 주세요." IDRETRY retry
    Abort
    retry:
    !insertmacro TRY_UNLOCK
  ${LoopUntil} $0 == 1
FunctionEnd
!macroend
!insertmacro CLOSE_APP ""
!insertmacro CLOSE_APP "un."

Function .onInit
  StrCpy $Updated 0
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "--updated" $R1
  ${IfNot} ${Errors}
    StrCpy $Updated 1
  ${EndIf}
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"
  Call CloseApp

  ; 앞 버전에만 있던 파일이 남지 않게 assets는 통째로 바꾼다.
  RMDir /r "$INSTDIR\assets"
  File "/oname=${EXE}" "${SRC_EXE}"
  SetOutPath "$INSTDIR\assets"
  File /r "${SRC_ASSETS}\*.*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\${UNINSTALLER}"

  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
  ${If} $Updated == 0
    CreateShortCut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
  ${EndIf}

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${APP}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${UNINSTALLER}"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\${UNINSTALLER}" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$0"

  ; 직접 설치했거나 자동 업데이트면 켠다 (그냥 조용한 설치면 켜지 않는다).
  ${If} $Updated == 1
  ${OrIfNot} ${Silent}
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  Call un.CloseApp
  Delete "$INSTDIR\${EXE}"
  RMDir /r "$INSTDIR\assets"
  Delete "$INSTDIR\${UNINSTALLER}"
  ; 설치 폴더는 비었을 때만 지운다.
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegValue HKCU "${RUN_KEY}" "${APP}"
SectionEnd

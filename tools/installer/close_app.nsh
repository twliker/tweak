; 켜져 있는 TWeak을 끄는 부분 (설치·제거가 함께 쓴다). 쓰는 쪽에서 EXE를 정한다.
;
; TWeak은 관리자 권한이고 설치 프로그램은 일반 권한이라 taskkill로 끌 수 없다.
; TWeak이 만들어 둔 이벤트(crates/tw-win32/src/quit_signal.rs)로 알려 스스로 꺼지게 한다.
; 신호를 받지 못하는 TWeak(0.0.4까지)은 Windows에 권한을 요청해 끈다.

!include LogicLib.nsh
!include WordFunc.nsh

; 꺼지는 TWeak을 기다리는 시간 (0.5초 단위). 조용한 설치(자동 업데이트)는 30초, 직접 설치는 15초
!define WAIT_SILENT 60
!define WAIT_ASKED 30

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

; UN: 제거 쪽 함수면 "un.", WORK: 물음에 쓰는 말
!macro CLOSE_APP UN WORK
; 꺼지기를 $2번까지 기다린다. $0 = 1이면 꺼졌음.
Function ${UN}WaitUnlock
  ${Do}
    !insertmacro TRY_UNLOCK
    ${If} $0 == 1
    ${OrIf} $2 <= 0
      ${Break}
    ${EndIf}
    Sleep 500
    IntOp $2 $2 - 1
  ${Loop}
FunctionEnd

; 이 폴더의 TWeak에 꺼 달라고 알린다. $3 = 1이면 알렸음.
Function ${UN}AskQuit
  StrCpy $3 0
  StrCpy $4 "$INSTDIR\${EXE}"
  System::Call 'user32::CharLowerW(w r4 r4)'
  ${WordReplace} "$4" "\" "/" "+" $4
  System::Call 'kernel32::OpenEventW(i 2, i 0, w "Local\TWeak-quit:$4") p .r5'
  ${If} $5 P<> 0
    System::Call 'kernel32::SetEvent(p r5) i .r3'
    System::Call 'kernel32::CloseHandle(p r5)'
  ${EndIf}
FunctionEnd

Function ${UN}CloseApp
  !insertmacro TRY_UNLOCK
  ${If} $0 == 1
    Return
  ${EndIf}
  ${If} ${Silent}
    ; 자동 업데이트: TWeak이 스스로 꺼지는 중이다.
    StrCpy $2 ${WAIT_SILENT}
    Call ${UN}WaitUnlock
    ${If} $0 == 1
      Return
    ${EndIf}
    nsExec::Exec 'taskkill /F /IM "${EXE}"'
    Pop $1
    StrCpy $2 6
    Call ${UN}WaitUnlock
    ${If} $0 == 1
      Return
    ${EndIf}
    SetErrorLevel 2
    Abort
  ${EndIf}

  MessageBox MB_OKCANCEL|MB_ICONINFORMATION "TWeak이 켜져 있습니다.$\r$\n[확인]을 누르면 TWeak을 끄고 ${WORK}를 계속합니다." IDOK close
  Abort
  close:
  ${Do}
    Call ${UN}AskQuit
    ${If} $3 == 0
      ExecShellWait "runas" "$SYSDIR\taskkill.exe" '/F /IM "${EXE}"' SW_HIDE
    ${EndIf}
    StrCpy $2 ${WAIT_ASKED}
    Call ${UN}WaitUnlock
    ${If} $0 == 1
      Return
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "TWeak이 아직 꺼지지 않았습니다.$\r$\nTWeak에 저장할지 묻는 창이 있으면 먼저 답한 뒤 [다시 시도]를 눌러 주세요." IDRETRY retry
    Abort
    retry:
  ${Loop}
FunctionEnd
!macroend

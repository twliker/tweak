# 2단계: 앱 기반

## 이번에 만든 것 (2026-11-29)

| 항목 | 내용 | 위치 |
|---|---|---|
| 게임 창 추적 상태기 | hook 신호와 1초 폴링을 같은 규칙으로 처리. 상태가 바뀔 때만 `Found / Moved / Minimized / Restored / Lost`를 냄 | `tw-core/src/tracker.rs` |
| z-order 정책 | 기존 `zOrderController.ts`를 불변식과 함께 그대로 옮김. 게임·TWeak가 전경이면 Topmost, 외부 앱이 전경이면 게임 바로 위로 내림. 게임·외부 창에는 쓰지 않음 | `tw-core/src/zorder.rs`, `tw-win32/src/zorder.rs` |
| 단축키 표 | 동작(`HotkeyAction`)과 기본 조합을 tw-core에 두고, Win32 쪽은 표를 그대로 등록. Ctrl+Shift+T(클릭 투과), Ctrl+Shift+D(Dock) | `tw-core/src/hotkey.rs` |
| 오버레이 창 공통 처리 | 테두리 없는 `WS_POPUP`(0단계의 7px 테두리 해결), 게임 기준 위치, 최소화·종료 시 숨김, 클릭 투과, z-order 묶음 등록 | `tw-app/src/overlay.rs`, `tw-win32/src/overlay.rs` |
| Feature 등록 | 기능 하나 = 파일 하나 + 등록 한 줄. Dock·트레이가 목록을 그대로 씀 | `tw-app/src/feature.rs`, `features/mod.rs` |
| 창 관리 | 기능별 창 하나(다시 열면 앞으로), 닫으면 자동 정리, 오버레이 순서 = z-order 순서 | `tw-app/src/window_registry.rs` |
| 명령 | 단축키·트레이·Dock 버튼이 모두 `Command`로 바뀌어 한 곳에서 실행 | `tw-app/src/commands.rs` |
| Dock | 등록된 기능 버튼. 게임 아래 가운데. 눌러도 게임 포커스를 뺏지 않음 | `features/dock.rs` |
| 트레이 | 기능 열기 메뉴, "TWeak 종료". 창을 다 닫아도 트레이에 남음 | `tw-app/src/tray.rs` |
| 종료 처리 | 종료 요청 → z-order 해제 → hook·단축키 해제 → 앱 종료 | `tw-app/src/platform.rs` |

## 검증

자동:
- `cargo test --workspace`: 21개 통과 (추적 상태기 4, z-order 6, 위치 5, 단축키 2, 게임 판정 4)
- `cargo clippy --workspace`: 경고 없음

실행 확인 (실제 테일즈위버 클라이언트, 게임이 전경인 상태):
- 상태 HUD가 게임 오른쪽 위(여백 24, 48)에 붙음. DWM 기준 크기가 설정값과 같아져 7px 테두리 문제 해결
- Dock 408×56이 게임 아래 가운데(여백 16)에 붙고, 마우스 입력 없이 처음부터 버튼이 보임
- 게임이 전경일 때 HUD·Dock이 Topmost (정책의 game-active와 일치)
- 실제 게임 창에는 쓰기를 하지 않음 (읽기만)

## 사용자 확인 결과 (2026-11-29, 일반 권한 실행)

- [x] Alt+Tab: 다른 앱으로 넘어가면 HUD·Dock이 그 앱을 가리지 않고, 게임으로 돌아오면 다시 게임 위에 뜸
- [x] Dock 버튼으로 확인 창·웹 페이지 창 열고 닫기, 게임 포커스 유지
- [x] 트레이 메뉴로 기능 열기, "TWeak 종료" 뒤 오버레이가 남지 않음
- [x] 단축키: Ctrl+Shift+D로 Dock 숨기기·보이기, Ctrl+Shift+T로 클릭 투과 전환 모두 정상 (TW-Overlay를 끈 뒤, 자동 재등록 수정 후 확인)
- [ ] 관리자 권한으로 실행한 TWeak에서 z-order 실기 검사 (기존 수칙상 사용자가 관리자 권한으로 실행)

## 실기에서 발견해 고친 것

1. **Dock이 처음 뜰 때 버튼이 안 보임 (마우스를 대면 나타남).**
   오버레이 창을 화면 밖(-32000) 좌표로 만들었더니 GPUI가 창 크기를 기본값(1536×1095)으로 바꿨다.
   Dock은 버튼을 가운데 정렬하므로 실제 보이는 408×56 영역 밖에 그려졌다. HUD는 왼쪽 위부터 그려서 우연히 보였다.
   GPUI에는 창을 옮기는 API가 없어서 위치는 Win32로 옮기는데, 이때 GPUI가 크기 변경을 화면 배치에 바로 반영하지 않는다.
   → 처음부터 정확한 크기로, 게임 위치(모르면 화면 왼쪽 위)에 만들도록 고침. `tw-app/src/overlay.rs`
   **규칙:** 오버레이 창의 크기는 만들 때 정하고, 이후 Win32로는 위치만 옮긴다.
2. **두 앱 동시 실행 시 단축키 충돌.** 먼저 등록한 TW-Overlay만 단축키를 받는다. HUD가 어느 단축키를 못 쓰는지 이름으로 보여 주도록 바꿈.
   처음에는 시작할 때 한 번만 등록해서, TW-Overlay를 꺼도 TWeak을 다시 켜야 단축키가 동작했다(사용자 확인).
   → 등록에 실패한 단축키를 3초마다 다시 등록하고, 성공하면 HUD 경고를 지우도록 고침. `tw-win32/src/events.rs`
   확인: 다른 프로세스가 Ctrl+Shift+T를 먼저 잡은 상태로 TWeak을 켜고, 3초 뒤 놓아 주면 4초 안에 TWeak이 다시 등록함.
   신규 앱 출시 때 전환 안내에 "기존 앱을 끄면 단축키가 동작합니다"를 넣어야 한다.
3. 모든 오버레이 창에 레이어 창 속성(`WS_EX_LAYERED`)을 붙여 HUD와 Dock이 같은 방식으로 그려지게 함.
4. HUD 높이를 150으로 늘려 단축키 경고 줄이 잘리지 않게 함.

## 다음으로 할 것 (2단계 남은 부분)

- 창 위치 저장(`PlacementStore`)과 사용자가 옮긴 위치 기억 → `tw-store` crate 시작
- 창 스냅(`SnapEngine`)
- gpui-kit 테마 JSON으로 디자인 토큰 옮기기 (지금은 `theme.rs` 상수)
- 단축키를 설정에서 바꾸기 (지금은 기본값만)
- UI 테스트(`test-support`) 확인

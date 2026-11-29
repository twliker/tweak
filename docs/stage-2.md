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

## 2단계 두 번째 묶음 (2026-11-29)

| 항목 | 내용 | 위치 |
|---|---|---|
| 게임 기준 상대 위치 | 기존 `windowPositionPolicy.ts` 규칙. 기능마다 기준 모서리(왼쪽 위/오른쪽 위)를 정하고 오프셋으로 저장 | `tw-core/src/position.rs` |
| 창 스냅 | 기존 `shared/windowSnap.ts`를 그대로 옮김. 작업 영역 가장자리, 다른 창의 같은 변, 8px 간격 나란히 | `tw-core/src/snap.rs` |
| 설정 모델·포트 | `Settings`(위치, 단축키), `SettingsRepository`. 읽기는 실패하지 않고 어디서 읽었는지 알림 | `tw-core/src/settings.rs` |
| 설정 파일 | `%APPDATA%\TWeak\settings.json`. 임시 파일 + fsync + 바꾸기(원자적), `.bak` 한 단계 백업, 깨진 파일은 `.corrupt-<시각>`으로 보관 후 백업에서 복구, 모르는/잘못된 항목만 버림 | `tw-store/src/lib.rs` (새 crate) |
| 오버레이 끌어 옮기기 | 클릭 투과를 끄면 HUD를 끌어서 옮김. 놓을 때 스냅하고 게임 기준 위치로 저장. 게임이 움직이거나 다시 켜져도 그 자리 | `tw-app/src/overlay.rs` |
| 단축키 변경 | 환경 설정에서 "변경" → 키 입력. 입력받는 동안 전역 단축키를 잠시 해제. Ctrl/Alt 없는 조합·겹치는 조합은 이유를 보여 주고 거부. 바꾸면 바로 저장·다시 등록 | `tw-core/src/hotkey.rs`, `features/settings.rs`, `tw-win32/src/events.rs` |
| 환경 설정 화면 | 단축키, 오버레이 위치 초기화, 설정 파일 복구 안내·저장 실패 표시 | `features/settings.rs` |
| 테마 JSON | DESIGN_TOKENS 색을 gpui-kit 테마(`TWeak Dark`)로. 버튼·입력창 등은 테마가, 게임 위 유리 배경 같은 전용 토큰만 `theme.rs` | `assets/themes/tweak.json`, `theme.rs` |
| UI 테스트 | gpui-kit `test-support`로 환경 설정 화면을 실제 클릭·키 입력으로 검사 | `features/settings.rs` 테스트 |

### 검증

- `cargo test --workspace`: 45개 통과
  - tw-core 33 (위치 3, 스냅 5, 단축키 6 포함)
  - tw-store 8 (원자적 저장, 백업, 원본 없음·깨짐·둘 다 깨짐, 깨진 원본으로 좋은 백업을 덮지 않음, 모르는 항목, 겹치는 단축키)
  - tw-app 4 (UI 테스트 3: 단축키 변경, 겹침·보조키 없음 거부와 Esc 취소, 위치 초기화 / 테마 JSON 1)
- `cargo clippy --workspace --all-targets`: 경고 없음
- 실행 확인(실제 게임, 일반 권한): 테마가 적용되어 Dock에서 열린 기능 버튼이 브랜드 보라색으로 보임. Dock에 "환경 설정" 버튼 추가됨
- 발견: gpui-kit `test-support`를 켜면 `use super::*`로 `gpui_kit::test` 모듈이 들어와 기본 `#[test]`를 가려 매크로가 무한 재귀한다.
  **규칙:** 테스트 모듈에서는 `use super::*` 대신 필요한 이름만 가져온다.

### 사람이 확인해야 할 것

- [ ] Ctrl+Shift+T로 클릭 투과를 끄고 HUD를 끌어서 옮기기, 화면 가장자리·Dock 근처에서 맞춰지는지
- [ ] TWeak을 다시 켰을 때, 게임 창을 옮겼을 때 HUD가 옮겨 둔 자리에 있는지
- [ ] 환경 설정에서 단축키를 바꾸고 새 단축키가 바로 동작하는지, 겹치는 조합을 넣으면 안내가 나오는지
- [ ] "위치 초기화"로 HUD가 기본 위치로 돌아가는지
- [ ] 테마 색이 기존 TW-Overlay 느낌과 맞는지

## 2단계에서 아직 안 한 것

- 게임 따라가기를 끈 "화면 고정 좌표" 모드 (기존 TW-Overlay에 있는 설정)
- 일반 창(확인 창, 환경 설정 등)의 위치 기억 — 지금은 오버레이만 기억
- 관리자 권한 z-order 실기 검사

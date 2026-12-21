# 0단계 스파이크 결과

확인일: 2026-11-29 · gpui-kit 0.11.0 (gpui-pre 0.3.14) · wry 0.58.2 · rustc 1.100.1 · Windows 11 (2560×1440 모니터 2대)

## 결과 요약

| # | 확인 항목 | 결과 | 근거 |
|---|---|---|---|
| 1 | 투명, 클릭 투과, 항상-위 HUD | **통과** | `WindowKind::PopUp` + `Transparent` 배경에 `WS_EX_LAYERED \| WS_EX_TRANSPARENT`를 더해도 DirectComposition 렌더링이 정상. HUD 가운데 좌표의 `WindowFromPoint` 결과가 아래 게임 창으로 나옴 |
| 2 | 게임 창 추적 | **통과** | 픽스처 창을 옮기면 300ms 안에 HUD가 같은 오른쪽 위 위치로 따라감. 음수 좌표(왼쪽으로 벗어난 창)도 정상. **실제 테일즈위버 클라이언트**(`InphaseNXD`, 두 번째 모니터)도 같은 규칙으로 찾아서 붙음. 최소화하면 숨고 복원하면 다시 보이는 것을 사용자가 실제 게임으로 확인(2026-11-29) |
| 3 | 클릭 투과 전환 | **통과** | Ctrl+Shift+T(RegisterHotKey)로 켜고 끔. 끄면 HUD 가운데 아래 창이 TWeak으로 바뀜 |
| 4 | 다중 모니터, DPI 변경 | 일부 통과 | 두 번째 모니터의 실제 게임에 붙는 것은 확인. 배율이 다른 모니터 사이 이동과 배율 변경은 미확인(두 모니터 배율이 같음) |
| 5 | 한글 IME | **통과** | gpui-kit `Input`에서 조합 중 표시, 확정, 백스페이스, 조합 중 Esc 모두 정상 (사용자 확인, 2026-11-29) |
| 6 | 차트 | **통과** | `BarChart`로 일지 수익 모양 막대 그래프와 값 라벨 표시 |
| 7 | WebView2 | **통과 (수정 후)** | GPUI 창의 HWND에 wry `build_as_child`로 붙여 GitHub 페이지 표시 |
| 8 | 자원 사용량 | 참고값만 | release 빌드, 창 3개(HUD·확인·숨은 창): 작업 집합 77MB, 전용 74MB. 실행 파일 25MB. Electron 버전과 같은 조건 비교는 아직 안 함 |
| 9 | UI 테스트(`test-support`) | **미확인** | |
| 10 | 테마 | **통과** | DESIGN_TOKENS의 Panel Glass, 브랜드 보라, 성공 초록이 투명 HUD 위에서 의도대로 보임 |

## 발견한 것 (본 개발 규칙으로 옮길 것)

1. **WebView2는 GPUI 콜백 안에서 만들면 안 됩니다.** WebView2는 만들어지는 동안 메시지 루프를 안에서 한 번 더 돌립니다. 창 생성 클로저나 클릭 핸들러 안에서 만들면, 그 사이 들어온 GPUI 메시지가 이미 빌린 App을 다시 빌리려다 패닉합니다(`RefCell already borrowed`). 창만 먼저 열고 `cx.spawn`의 App을 빌리지 않은 구간에서 만들어야 합니다. → `crates/tw-app/src/webview.rs`
2. **PopUp 창에 7px 투명 테두리가 있습니다.** DWM 기준 보이는 크기가 300×120이 아니라 286×113입니다. HUD 위치 계산에서 이 테두리를 빼거나, 창 스타일에서 테두리를 없애야 합니다.
3. **z-order 샌드위치 정책이 아직 없습니다.** 지금 HUD는 항상 맨 위라서 게임이 아닌 다른 앱(WebView2 창 등)도 덮습니다. 기존 `zOrderController`처럼 게임이 활성일 때만 게임 위에 두는 정책을 2단계에서 옮겨야 합니다.
4. **게임 창이 여럿이면 z-order상 위에 있는 창을 먼저 잡습니다.** 실제 게임과 픽스처를 같이 띄우면 어느 쪽에 붙을지 바뀝니다. 실기 테스트 때는 실제 게임을 끄거나 픽스처만 쓰도록 안내가 필요합니다.
5. **관리자 권한 없이도 됩니다.** TWeak을 일반 권한으로 실행해도 관리자 권한으로 실행된 실제 게임의 창 위치와 실행 파일 경로를 읽고, 그 위에 HUD를 띄울 수 있었습니다. 다만 관리자 권한 창 바로 뒤에는 넣을 수 없어(액세스 거부), 2026-12-21에 항상 관리자 권한으로 실행하기로 정했습니다.
6. **`Window::window_handle()` 이름이 겹칩니다.** GPUI `Window`의 고유 메서드가 `raw-window-handle` trait 메서드를 가립니다. `HasWindowHandle::window_handle(window)`처럼 경로로 불러야 합니다. → `crates/tw-app/src/platform.rs`

## 사람이 확인해야 할 것

- [x] 확인 창 입력창에서 한글 입력 (조합 중 표시, 확정, 백스페이스, 조합 중 Esc)
- [x] 실제 게임 최소화·복원 시 HUD 숨김·표시
- [ ] 실제 게임 전체 화면(창 모드 전체 화면) 전환 시 HUD 위치
- [ ] 배율이 다른 모니터 사이로 게임을 옮길 때 HUD 크기·위치
- [ ] 관리자 권한으로 실행한 TWeak에서도 같은 동작인지

## 실행 방법

```powershell
cargo run -p tw-app --release
```

HUD는 게임 창 오른쪽 위에 붙습니다. 게임이 없으면 화면 왼쪽 위에 "게임 창을 찾는 중"으로 뜹니다.
자동 검증에는 tw-overlay의 `scripts/fixtures/FakeTalesWeaver` 픽스처를 썼습니다
(`__COMPAT_LAYER=RunAsInvoker`로 일반 권한 실행).

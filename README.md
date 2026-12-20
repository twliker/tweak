# TWeak (트윅)

테일즈위버 비공식 애드온. 채팅 로그만 읽으며 게임 파일과 메모리를 변경하지 않습니다.

TW-Overlay(Electron)를 Rust + GPUI(gpui-kit)로 다시 만드는 프로젝트입니다. 전환 계획은
tw-overlay 저장소의 `.agents/plan/20261129_gpui전환/`에 있습니다.

## 구조

```
crates/
  tw-core/   도메인 로직과 trait(포트). GPUI·windows·네트워크·직렬화 crate에 의존하지 않음
             chat(채팅 로그 한 줄 해석), game(게임 창 판정), tracker(게임 창 추적 상태기), zorder(z-order 정책),
             placement·position(오버레이 위치), snap(창 스냅), hotkey(단축키 표·변경 검증),
             settings(설정 모델·저장소 포트)
  tw-win32/  tw-core 포트의 Win32 구현. unsafe는 이 crate에만 둠
  tw-store/  tw-core 저장소 포트의 파일 구현 (settings.json, 원자적 쓰기, 백업)
  tw-app/    GPUI 앱
    main.rs            조립(composition root). 구체 구현을 고르는 유일한 곳
    platform.rs        플랫폼 pump: Win32 이벤트 → 게임 상태·z-order·명령, 단축키 등록 동기화
    app_settings.rs    설정 전역 상태 (바꾸면 바로 저장)
    game_model.rs      화면이 구독하는 게임·오버레이 상태
    commands.rs        단축키·트레이·Dock 버튼이 모두 거치는 명령
    feature.rs         Feature trait와 등록 목록
    window_registry.rs 기능별 창, 오버레이 묶음
    overlay.rs         게임에 붙는 오버레이 창 공통 처리
    tray.rs            트레이 아이콘과 메뉴
    features/          기능 하나당 파일 하나
```

의존 방향은 `tw-app → (tw-win32, tw-store) → tw-core` 한쪽뿐입니다. tw-win32와 tw-store는 서로 의존하지 않습니다.

사용자 데이터는 `%APPDATA%\TWeak`에 저장합니다(기존 TW-Overlay의 `%APPDATA%\twOverlay`와 별개).

## 새 기능 추가하기

1. `crates/tw-app/src/features/`에 파일을 만들고 `Feature`를 구현합니다.
   게임 위에 붙는 창이면 `overlay::open`, 일반 창이면 `gpui_kit::open_window`로 엽니다.
2. `features/mod.rs`의 `register_all`에 한 줄 추가합니다.

Dock 버튼, 트레이 메뉴, 창 관리는 등록 목록을 그대로 쓰므로 고칠 필요가 없습니다.

## 빌드와 실행

```powershell
cargo test --workspace
cargo run -p tw-app
```

창을 모두 닫아도 트레이에 남습니다. 종료는 트레이 메뉴의 "TWeak 종료"로 합니다.

## 설치 파일 만들기

```powershell
powershell -ExecutionPolicy Bypass -File tools\installer\build.ps1 -UpdateRepo owner/repo
```

릴리스 빌드 뒤 `dist\TWeak-Setup-<버전>.exe`를 만듭니다. 자세한 내용은 [docs/installer.md](docs/installer.md).

## 현재 상태

- 0단계 기술 검증 스파이크: [docs/spike-0.md](docs/spike-0.md)
- 1단계 핵심 로직: [docs/stage-1.md](docs/stage-1.md)
- 2단계 앱 기반: [docs/stage-2.md](docs/stage-2.md)

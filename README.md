# TWeak (트윅)

테일즈위버를 하면서 쓰는 비공식 Windows 도우미입니다. 게임이 남기는 채팅 로그를 읽어 경험치, 버프, 숙제, 모험 일지를 정리해 게임 위에 보여 줍니다.
TW-Overlay를 Rust와 GPUI로 새로 만든 앱입니다.

- 내려받기: [Microsoft Store](https://apps.microsoft.com/detail/9NMJLL75HPLQ)
- 사용 가이드: https://twliker.dev/tweak/guide/
- 버그 제보와 의견: [문의 양식](https://forms.gle/n5u4shgfF6unQR8N6) 또는 이 저장소의 Issues

## 안심하고 쓸 수 있도록

- **게임을 건드리지 않습니다.** 게임이 파일로 남기는 채팅 로그와 1:1 대화 기록을 읽을 뿐, 게임 파일과 메모리를 바꾸지 않습니다.
- **기록은 사용자 PC에 저장합니다.** 따로 운영하는 서버는 없습니다. 앱을 제거하면 Windows가 기록도 함께 지우므로, 남기려면 먼저 환경 설정 › 데이터에서 백업하세요.
- **사용 통계는 끌 수 있습니다.** 어떤 기능을 열었는지 같은 통계를 Google Analytics로 보냅니다. 채팅 내용과 캐릭터 이름은 보내지 않으며, 환경 설정 › 앱에서 끕니다.
- **관리자 권한을 묻는 이유:** 테일즈위버가 관리자 권한으로 실행되어서, 게임 위에 창을 올바른 순서로 띄우려면 같은 권한이 필요합니다.

앱이 연결하는 곳을 모두 적은 목록은 [개인정보처리방침](https://twliker.dev/tweak/privacy/)에 있습니다.

## 구조

```
crates/
  tw-core/   도메인 로직과 trait(포트). GPUI·windows·네트워크·직렬화 crate에 의존하지 않음
             chat(채팅 로그 한 줄 해석), game(게임 창 판정), tracker(게임 창 추적 상태기), zorder(z-order 정책),
             placement·position(오버레이 위치), snap(창 스냅), hotkey(단축키 표·변경 검증),
             settings(설정 모델·저장소 포트)
  tw-win32/  tw-core 포트의 Win32 구현. Windows API를 직접 부르는 코드는 되도록 여기에 둠
  tw-store/  tw-core 저장소 포트의 파일 구현 (settings.json, 원자적 쓰기, 백업)
  tw-import/ TW-Overlay 데이터 가져오기
  tw-sync/   Google Drive 동기화
  tw-startup/ Microsoft Store 패키지가 Windows 시작 때 쓰는 도우미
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

`tw-core`는 이 저장소의 다른 crate에 의존하지 않습니다. 화면과 조립은 `tw-app`에만 있습니다.

사용자 데이터는 `%APPDATA%\TWeak`에 저장합니다. Microsoft Store에서 받은 앱은 Windows가 이 폴더를 앱 전용 폴더로 돌립니다(기존 TW-Overlay의 `%APPDATA%\twOverlay`와 별개).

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

직접 빌드한 앱에는 Google 동기화와 사용 통계에 필요한 값이 없어 두 기능이 꺼져 있습니다. 넣는 방법은 [docs/installer.md](docs/installer.md)에 있습니다.

창을 모두 닫아도 트레이에 남습니다. 종료는 트레이 메뉴의 "TWeak 종료"로 합니다.

## 패키지 만들기

```powershell
powershell -ExecutionPolicy Bypass -File tools\installer\build.ps1 -StoreOnly
```

릴리스 빌드 뒤 Microsoft Store 패키지 `dist\TWeak-<버전>.msix`를 만듭니다. `-StoreOnly`를 빼면 직접 설치하는 `dist\TWeak-Setup-<버전>.exe`를 만듭니다. 자세한 내용은 [docs/installer.md](docs/installer.md).

## 개발 문서

- `docs/stage-*.md`: 단계별로 만든 내용과 확인한 방법
- [docs/renderer-parity.md](docs/renderer-parity.md): TW-Overlay와 화면·동작을 대조한 기록
- [docs/performance-compare.md](docs/performance-compare.md): 성능 비교
- `tools/golden/`: TW-Overlay의 결과와 같은지 확인하는 시험 자료를 만든 스크립트. 다시 만들려면 TW-Overlay 소스가 필요합니다. 만든 결과는 저장소에 있어 `cargo test`에는 필요 없습니다.

## 라이선스

소스 코드는 [MIT 라이선스](LICENSE)입니다.

`assets`, `site`, `docs`와 시험 자료에 있는 테일즈위버의 이미지·이름·소리, 그 밖에 다른 사람이 만든 이미지·소리는 MIT 라이선스에 포함되지 않으며 각 권리자에게 권리가 있습니다. 테일즈위버의 저작권은 ㈜넥슨코리아에 있습니다. 장비, 캐릭터, 스킬, 버프, 코어, 재료, 도핑, 콘텐츠 그림 일부는 [TalesDB](https://talesdb.xyz)가 정리한 자료와 게임에 들어 있는 그림을 썼습니다. 앱에 들어간 오픈소스는 [라이선스 고지](assets/docs/open-source-licenses.txt)에 있습니다.

## 책임 안내

TWeak은 무료로 제공하는 비공식 도구이며, 넥슨의 승인을 받지 않았습니다. 오류가 있을 수 있습니다.

TWeak 사용에 따른 책임은 사용자 본인에게 있으며, 사용 중 발생한 어떠한 문제에 대해서도 제작자는 책임을 지지 않습니다.

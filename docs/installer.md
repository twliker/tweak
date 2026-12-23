# 설치 파일과 Store 패키지

TWeak은 Microsoft Store로만 배포한다(2026-12-22 결정). 배포본은 `-Release -StoreOnly`로 만든 `.msix`다. 아래의 설치 파일은 Store로 내지 못할 때의 예비로 남긴다.

`tools/installer/build.ps1`이 릴리스 빌드를 하고 NSIS(`tools/installer/tweak.nsi`)로 `dist/TWeak-Setup-<버전>.exe`를 만든다.

## 만들기

```powershell
powershell -ExecutionPolicy Bypass -File tools\installer\build.ps1 -UpdateRepo owner/repo
```

| 선택 | 뜻 |
|---|---|
| `-UpdateRepo owner/repo` | 자동 업데이트가 볼 GitHub 저장소(`TWEAK_UPDATE_REPO`). 빼면 업데이트 확인을 하지 않는 빌드가 된다 |
| `-Store` | 같은 실행 파일로 Microsoft Store 패키지 `dist/TWeak-<버전>.msix`도 만든다 |
| `-StoreOnly` | 설치 파일 없이 Store 패키지만 만든다. NSIS가 없어도 된다 |
| `-Release` | 배포용. 설치 파일과 Store 패키지를 함께 만든다. 저장소를 `twliker/tweak`으로 정하고 버전·공지·릴리즈 글·동기화와 통계 값·커밋 상태를 확인해 빠진 것이 있으면 멈춘다 |
| `-SkipBuild` | 이미 만든 `target/release/TWeak.exe`로 설치 파일만 다시 만든다 |

- 버전은 작업 공간 `Cargo.toml`의 `version`이다. Store는 0으로 시작하는 버전과 이미 올린 버전을 받지 않는다. 릴리스 태그는 `v<버전>`, 올릴 파일은 `TWeak-Setup-<버전>.exe`(업데이트가 이름에 `setup`이 있는 `.exe`를 고른다).
- 구글 드라이브 동기화(`TWEAK_GOOGLE_CLIENT_ID`·`TWEAK_GOOGLE_CLIENT_SECRET`)와 사용 통계(`TWEAK_GA_MEASUREMENT_ID`·`TWEAK_GA_API_SECRET`)는
  빌드하는 창의 환경 변수에 있으면 들어간다. 스크립트는 값을 출력하지 않고 들어갔는지만 보인다.
- 배포본은 GitHub Actions(`.github/workflows/release.yml`)가 `-Release -StoreOnly`로 만든다. Actions secret 이름은 `TWEAK_`를 뺀 네 개다.
  Rust 버전은 그 파일의 `RUSTUP_TOOLCHAIN`에 적혀 있다. 개발 PC의 Rust를 올리면 함께 바꾼다.
- 실행 파일에 남는 소스 경로에서 사용자 폴더 이름을 빼고, 그래도 남아 있으면 설치 파일을 만들지 않는다.
- Visual C++ 런타임을 실행 파일에 넣는다(`crt-static`). 런타임이 없는 PC에서도 켜져야 하므로, 빠지면 만들지 않고 멈춘다.
- 콘솔 프로그램으로 빌드되었으면 만들지 않는다.
- `CARGO_TARGET_DIR`을 주면 그 폴더에서 빌드한다. TWeak이 켜져 있어도 설치 파일을 만들 수 있다.
- `makensis`는 `MAKENSIS` 환경 변수, PATH, Program Files의 NSIS, electron-builder 캐시(`%LOCALAPPDATA%\electron-builder\Cache\nsis`) 순서로 찾는다.
- 오픈소스 라이선스 고지(`assets/docs/open-source-licenses.txt`, 환경 설정 도움말의 "오픈소스 라이선스 › 보기")는 `tools/licenses.py`가 만든다.
  라이브러리를 더하거나 올렸으면 `python -X utf8 tools/licenses.py`로 다시 만든다. 다르면 설치 파일을 만들지 않고 멈춘다.
- 실행 파일 아이콘·버전 정보는 `crates/tw-app/build.rs`가 넣는다. 아이콘을 바꾸면 `python tools/installer/make_icon.py`로 `icon.ico`를 다시 만든다.

## 설치 동작 (기존 TW-Overlay 설치와 같은 방식)

- 묻지 않고 현재 사용자 폴더 `%LOCALAPPDATA%\Programs\TWeak`에 설치한다. 설치에는 관리자 권한이 필요 없다.
- TWeak 실행에는 기존 앱처럼 관리자 권한이 필요하다. 일반 권한으로 켜지면 스스로 권한을 요청해 다시 켠다(`tw-app/src/elevate.rs`).
  그래서 설치 파일은 TWeak을 그냥 실행하면 되고, 직접 설치하면 켜질 때 Windows 권한 확인 창이 뜬다.
  자동 업데이트는 관리자 권한인 TWeak이 설치 파일을 실행하므로 다시 묻지 않는다.
- 설치 폴더: `TWeak.exe`, `assets\`(소리·그림·글꼴·자료), `Uninstall TWeak.exe`. `assets`는 설치할 때마다 통째로 바꾼다.
- 바탕 화면·시작 메뉴 바로가기와 "앱 및 기능" 제거 항목(현재 사용자)을 만든다. 설치가 끝나면 TWeak을 켠다.
- TWeak이 켜져 있으면 "[확인]을 누르면 TWeak을 끄고 설치를 계속합니다"라고 묻고, 확인하면 끄고 이어서 설치한다(제거도 같다).
  - 설치 프로그램은 일반 권한이라 관리자 권한인 TWeak을 강제로 끌 수 없다. TWeak이 만들어 둔 이벤트로 알리면 TWeak이 스스로 끝난다
    (`tools/installer/close_app.nsh`, `crates/tw-win32/src/quit_signal.rs`). 같은 설치 폴더의 TWeak만 끈다.
  - 저장하지 않은 입력이 있으면 트레이의 종료처럼 TWeak이 먼저 묻는다. 15초 안에 꺼지지 않으면 다시 시도할지 묻는다.
  - 신호를 받지 못하는 0.0.4까지는 Windows 권한 확인을 받아 강제로 끈다.
- 자동 업데이트는 받은 설치 파일을 `/S --updated`로 조용히 실행한다. 설치 파일은 꺼지는 TWeak을 30초까지 기다리고(넘으면 끈다),
  설치한 뒤 TWeak을 다시 켠다. 사용자가 지운 바탕 화면 바로가기는 다시 만들지 않는다.
- `/S`만 주면 조용히 설치하고 켜지 않는다.

## 제거

- 실행 파일·`assets`·바로가기·제거 항목과 Windows 시작 때 실행 등록(현재 사용자 Run의 `TWeak`)을 지운다.
- 사용자 데이터(`%APPDATA%\TWeak`: 설정, 기록, 백업, AI 모델)는 남긴다. 기존 앱도 남겼다.
- `Uninstall TWeak.exe /S`로 조용히 지울 수 있다.

## 시험한 것 (2026-12-20, TWeak 0.0.1)

- `/S /D=<시험 폴더>`: 5초에 설치, `assets` 590개와 실행 파일이 빌드와 같음, 바로가기 2개와 제거 항목(크기·조용한 제거 명령 포함)이 생김, TWeak을 켜지 않음.
- TWeak을 켜 둔 채 `/S --updated`: 30초 기다린 뒤 끄고 설치, 설치 폴더의 TWeak을 다시 켬, 지운 바탕 화면 바로가기를 다시 만들지 않음, 종료 코드 0.
- `Uninstall TWeak.exe /S`: 4초에 설치 폴더·바로가기·제거 항목·시작 때 실행 등록이 모두 지워짐, 데이터 폴더는 남음.
- 직접 실행(창이 뜨는 설치)은 눈으로 확인하지 않았다.
- 켜져 있을 때의 물음 창(2026-12-22): `tools/installer/test_close_app.py`가 대역 프로그램으로 확인·취소·꺼지지 않음·꺼져 있음을 본다.
  관리자 권한 TWeak을 일반 권한 설치 파일로 끄는 것과 0.0.4까지의 권한 확인 길은 실제 설치로 확인해야 한다.

## 아직 없는 것

- 코드 서명: 서명하지 않은 설치 파일이라 처음 받으면 Windows SmartScreen이 경고할 수 있다(기존 앱도 서명하지 않았다).

## Microsoft Store 패키지

`tools/store/pack.ps1`이 만들고 `tools/store/verify.py`가 검사한다. 검사에 실패하면 파일을 남기지 않는다. Windows SDK(`makeappx`·`makepri`·`mt`)가 필요하다.

- 이름과 게시자는 `tools/store/identity.json`에 있다. Partner Center의 제품 ID 화면과 같아야 올릴 수 있다. 등록에 쓸 글과 그림은 `tools/store/listing`에 있다.
- 서명하지 않는다. Store가 심사 뒤 서명한다.
- 관리자 권한: 패키지에서는 `elevate.rs`가 동작하지 않는다. 패키지에 넣는 `TWeak.exe` 복사본에 `requireAdministrator`를 넣고 `allowElevation`을 선언한다.
- 자동 실행: Windows가 일반 권한으로 켜는 `TWeakStartup.exe`(`crates/tw-startup`)가 TWeak을 패키지 앱으로 실행한다.
- 업데이트는 Store만 쓴다(`Updater`의 `store_mode`). GitHub 설치 파일은 받지 않는다.
- Windows가 `%APPDATA%\TWeak` 쓰기를 패키지 전용 폴더로 돌리므로, 설치 파일로 설치한 TWeak과 데이터를 함께 쓰지 않는다. 제거하면 데이터도 지워진다.
- 타일 그림은 `python -X utf8 tools/store/make_tiles.py`로 다시 만든다.

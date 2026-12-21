# TWeak 1.0 출시 순서

TW-Overlay 3.4.3을 먼저 배포하고 TWeak을 나중에 낸다(2026-12-22 결정). 3.4.3은 TWeak이 나오기 전에는 전환 안내 없이 평소처럼 동작한다.
TWeak을 게시한 뒤 `tw-overlay-data`의 `main`에 `tweak-release.json`을 올리면 3.4.3이 안내 창을 띄우고 TWeak을 설치한다.
올리는 일(푸시·태그·릴리즈·페이지 설정)은 단계마다 사용자의 승인을 받고 한다.

## 정할 것

- [ ] 출시일. Store 심사가 끝난 뒤에 정한다
- [x] GitHub와 Microsoft Store에 같은 날 낸다(2026-12-22 결정). 심사를 먼저 받고 수동으로 게시한다
- [x] 코드 서명 없이 출시한다(2026-12-22 결정). SmartScreen 경고와 권한 확인 창의 "알 수 없는 게시자"가 보이며, 빠른 시작에 안내가 있다

소스는 공개한다(2026-12-22 결정). 이 저장소를 그대로 `twliker/tweak`에 올린다. 공개로 만들어져 있고 비어 있다.

2026-12-22에 전체 이력을 검사했다. 비밀 값, 토큰, 웹훅 주소, 실제 채팅 로그는 없다. 시험 자료에 있던 Windows 사용자 이름은 이력에서도 지웠다.
비밀 값과 실제 로그·기록은 앞으로도 커밋하지 않는다.

## 0. TW-Overlay 3.4.3 먼저 배포

TWeak 준비와 상관없이 언제든 할 수 있다. 확인할 것은 tw-overlay의 `.agents/release_workflow.md` 2.1에 있다.

- [ ] `tw-overlay-data`에 `tweak-release.json`이 없는지 확인한다. 있으면 받자마자 안내가 뜬다
- [ ] tw-overlay `main`과 태그 `v3.4.3`을 올린다 → Actions가 만든 초안을 확인하고 게시한다
- [ ] `npm run dist:appx`로 `dist_electron/twOverlay-3.4.3.appx`를 다시 만들고, Partner Center의 TW-Overlay에 필수 업데이트로 제출한다. 올리지 않으면 Store로 설치한 사용자는 전환 안내를 받지 못한다
- [ ] 3.4.2에서 3.4.3으로 자동 업데이트되고, 전환 안내 없이 평소처럼 켜지는지 확인

## 1. 마지막 확인

- [ ] `docs/final-check.md` 실기 확인이 끝났다
- [ ] `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` 통과
  (`cargo test`에 부하 테스트 `tw-app/src/load_tests.rs`와 실제 창 z-order 시험 `tw-win32/tests/zorder_windows.rs`가 들어 있다. Actions도 같은 검사를 돌린다)

## 2. 날짜와 버전

- [ ] `Cargo.toml` `version = "1.0.0"` (그 뒤 `cargo check`로 `Cargo.lock`도 맞춘다)
- [ ] `assets/docs/notice.md` `date`
- [ ] `release-note/v1.0.0.md` 내용 확인. 앱의 업데이트 안내에도 이 글이 보인다
- [ ] `site/build.py` `PRIVACY_DATE`, `python -X utf8 site/build.py`

## 3. TWeak 설치 파일

TW-Overlay처럼 GitHub Actions가 만든다(`.github/workflows/release.yml`, 2026-12-22 결정). 태그를 올리면 서식·clippy·전체 테스트를 거쳐
설치 파일을 만들고 릴리즈 초안에 올린다. Store 패키지(`.msix`)는 그 실행의 Artifacts에서 받는다.

- [ ] `twliker/tweak`의 Settings → Secrets and variables → Actions에 4개를 등록한다. 값은 TW-Overlay와 같다. 하나라도 없으면 시작하자마자 멈춘다
  - `GA_API_SECRET`, `GA_MEASUREMENT_ID`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`
- [ ] 이 저장소의 `main`을 `twliker/tweak`에 올린다 (`main`만)
- [ ] Actions 탭 → Build/Release → Run workflow로 한 번 만들어 본다. 릴리즈는 만들지 않고 파일만 남는다
  - "업데이트 확인을 켠 시험 빌드"를 고르면 `twliker/tweak` 릴리즈로 업데이트를 확인하는 0.x 시험 빌드를 만든다. 자동 업데이트 시험은 이 빌드를 설치하고 더 높은 0.x 버전을 정식(초안·시험판 아님) 릴리즈로 올려 본 뒤, 그 릴리즈와 태그를 지운다
- [ ] 태그 `v1.0.0`을 올린다 → 릴리즈 초안과 Artifacts가 생긴다. 초안은 심사가 끝날 때까지 게시하지 않는다
- [ ] 심사 뒤 코드를 고쳤으면 초안과 태그를 지우고 다시 만든다. GitHub와 Store는 같은 실행 파일이어야 한다

이 PC에서 만들 때는 `TWEAK_GOOGLE_*`, `TWEAK_GA_*` 환경 변수를 넣은 창에서 `tools\installer\build.ps1 -Release`를 실행한다.

초안의 설치 파일로 확인한다.

- [ ] 새로 설치, TW-Overlay 데이터 가져오기, 자동 실행, 제거
- [ ] Windows Defender로 설치 파일 검사

## 4. Microsoft Store 심사

올릴 파일은 Artifacts의 `TWeak-1.0.0.msix`다. 붙여 넣을 글과 스크린샷은 `tools/store/listing`에 있다.

- [ ] `twliker.dev/tweak/privacy/`가 열려야 심사를 받을 수 있다. 다운로드 링크는 아직 없으므로 `site/public`에서 개인정보처리방침 쪽과 거기에 쓰는 그림·CSS만 먼저 올린다
- [ ] 비공개 배포(package flight 또는 비공개 대상)로 먼저 받아 확인한다: 설치, 권한 확인 창, 켜기, TW-Overlay 데이터 가져오기, 자동 실행 켜고 끄기와 다시 로그인, 백업 복구 뒤 다시 켜지기, 제거
- [ ] TWeak을 Store로 설치하면 TW-Overlay 3.4.3이 알아보고 Google 동기화를 멈추는지 확인
- [ ] 제출. 게시 시기는 "수동으로 게시"
- [ ] 심사 통과. 심사 뒤 실행 파일을 고치면 다시 제출해야 한다

## 5. 게시

- [ ] Actions가 만든 릴리즈 `v1.0.0` 초안의 글과 `TWeak-Setup-1.0.0.exe`를 확인하고 게시한다
- [ ] Partner Center에서 TWeak을 게시하고, Store 페이지가 열리는지 확인
- [ ] `site/public` 내용만 `gh-pages` 브랜치에 올리고 Pages를 켠다 → `twliker.dev/tweak/`
- [ ] `twliker.github.io`의 `main`을 올린다 → `twliker.dev/`
- [ ] 다운로드 버튼, 개인정보처리방침, `twliker.github.io/tweak/privacy/`에서 새 주소로 넘어가는지 확인
- [ ] Google 동의 화면의 홈페이지·개인정보처리방침 주소를 새 주소로 바꾼다 (사용자가 Google Cloud에서 직접)

### 전환 안내 켜기

`tw-overlay-data`의 `main`에 `tweak-release.json`을 올린다. 3.4.3은 켤 때와 3시간마다 읽는다.

```json
{ "version": 1, "github": true, "store": true, "downloadEndDate": "출시일 + 3개월, 예: 2027-04-30" }
```

- [ ] GitHub 릴리즈가 게시됐고 `TWeak-Setup-1.0.0.exe`가 받아지는 것을 확인한 뒤 `github`를 `true`로 올린다
- [ ] TWeak의 Store 페이지에서 설치할 수 있는 것을 확인한 뒤 `store`를 `true`로 올린다. 심사가 늦으면 그동안 `false`로 둔다
- [ ] GitHub로 설치한 3.4.3: 안내 창 → 설치 → TW-Overlay가 꺼지고 TWeak이 켜짐 → 저절로 가져오기 → 결과 창
- [ ] Store로 설치한 3.4.3: 안내 창 → Store 페이지 → 설치 뒤 "TWeak으로 옮기기" → 가져오기
- [ ] 문제가 있으면 값을 `false`로 바꾸거나 파일을 지운다. 안내가 멈춘다
- [ ] tw-overlay의 로컬 브랜치 `tweak-launch-docs`를 `main`에 합쳐 올린다. 홈페이지·가이드·개인정보 페이지에 TWeak 안내가 붙는다

자동 업데이트는 1.0.0이 첫 버전이라 다음 버전(1.0.1)을 낼 때 처음 확인할 수 있다. 1.0.1을 게시하기 전에 시험용 저장소로 먼저 확인한다.

## 6. 3개월 뒤

- [ ] TW-Overlay의 Store 등록을 내리거나 안내 주소를 TWeak 사이트로 바꾼다
- [ ] `tw-overlay` 저장소를 비공개로 바꾼다 (`tw-overlay-data`는 TWeak이 에타 랭킹을 읽으므로 공개로 둔다)
- [ ] `twliker.github.io`의 로컬 브랜치 `tw-overlay-redirect`를 `main`에 합쳐 올린다. 예전 주소가 TWeak 페이지로 넘어간다.
  비공개로 바꾼 뒤에 올린다. 그 전에는 `tw-overlay` 저장소의 페이지가 먼저 보인다

# TWeak 1.0 출시 순서

TW-Overlay 3.4.3을 먼저 배포하고 TWeak을 나중에 낸다(2026-12-22 결정). 3.4.3은 TWeak이 나오기 전에는 전환 안내 없이 평소처럼 동작한다.
TWeak을 게시한 뒤 `tw-overlay-data`의 `main`에 `tweak-release.json`을 올리면 3.4.3이 안내 창을 띄우고 TWeak의 Store 페이지를 연다.
올리는 일(푸시·태그·릴리즈·페이지 설정)은 단계마다 사용자의 승인을 받고 한다.

## 정할 것

- [ ] 출시일. Store 심사가 끝난 뒤에 정한다
- [x] Microsoft Store로만 배포한다(2026-12-22 결정). GitHub에는 소스만 공개하고 설치 파일은 올리지 않는다. 심사를 먼저 받고 수동으로 게시한다
- [x] 코드 서명은 Store가 한다
- [ ] 심사에서 `allowElevation`이 거절되면 아래 "Store로 내지 못할 때"를 따른다

소스는 공개한다(2026-12-22 결정). `twliker/tweak`에 올라가 있다.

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

Store는 0으로 시작하는 버전과 이미 올린 버전을 받지 않는다. 그래서 비공개 시험판이 1.0.0, 업데이트 시험이 1.0.1이고, 공개판은 그다음 버전이다(시험에서 고칠 것이 없으면 1.0.1을 그대로 공개한다).

- [x] 비공개 시험판: `Cargo.toml` `version = "1.0.0"` (그 뒤 `cargo check`로 `Cargo.lock`도 맞춘다)
- [x] 업데이트 시험판: 1.0.1 (2026-12-25에 버전·공지·릴리즈 글을 맞췄다)
- [x] 두 번째 시험판: 1.0.2 (업데이트 진행률 수정). 1.0.3으로 올리며 진행률을 확인했다(2026-12-25 정상)
- [x] 세 번째 시험판: 1.0.3 (업데이트 뒤 다시 켜기 수정). 1.0.4로 올리며 다시 켜지는지 확인하고, 문제가 없으면 1.0.4를 공개한다(2026-12-25 결정)
- [x] 네 번째 시험판: 1.0.4 (기능은 1.0.3과 같다). 비공개로 올려 1.0.3에서 업데이트하며 다시 켜기를 확인했다(2026-12-25 정상). Windows의 다시 켜기는 이번에도 실패했고, 예약 작업이 약 20초 뒤에 켰다
- [x] 공개 후보: 1.0.5 (기능은 1.0.4와 같다. 공지·릴리즈 글·스토어 글에서 시험판 내용을 빼고 처음 받는 사용자에게 맞췄다)
- [x] 공개판: 1.0.5. `Cargo.toml` 버전, `assets/docs/notice.md`의 `version`·제목·`date`, `release-note/v<버전>.md`를 같은 버전으로 맞춘다
- [ ] 릴리즈 글 내용 확인. 앱의 업데이트 안내에도 이 글이 보인다
- [x] `site/build.py` `PRIVACY_DATE`(2026년 12월 23일, 먼저 올린 개인정보처리방침과 같은 글), `python -X utf8 site/build.py`

## 3. Store 패키지

GitHub Actions가 만든다(`.github/workflows/release.yml`). 서식·clippy·전체 테스트를 거쳐 `TWeak-<버전>.msix`를 만들고, 그 실행의 Artifacts에 30일 동안 남긴다.

- [x] `twliker/tweak`의 Actions secret 4개(`GA_API_SECRET`, `GA_MEASUREMENT_ID`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`)를 등록했다
- [ ] 비공개 배포로 확인할 때는 Actions 탭 → Build/Release → Run workflow로 만든다. 태그는 필요 없다. Store는 같은 버전을 다시 받지 않으므로 올릴 때마다 버전을 올린다
- [ ] 공개판은 태그 `v<버전>`을 올려 만든다. 버전·공지·릴리즈 글이 맞지 않으면 멈춘다. 릴리즈는 만들지 않는다
- [ ] 심사 뒤 코드를 고쳤으면 버전을 올려 다시 만들고 다시 제출한다

이 PC에서 만들 때는 `TWEAK_GOOGLE_*`, `TWEAK_GA_*` 환경 변수를 넣은 창에서 `tools\installer\build.ps1 -Release -StoreOnly`를 실행한다.

## 4. Microsoft Store 심사

올릴 파일은 Artifacts의 `TWeak-<버전>.msix`다. 붙여 넣을 글과 스크린샷은 `tools/store/listing`에 있다.

- [x] `twliker.dev/tweak/privacy/`가 열려야 심사를 받을 수 있다. 출시 전에는 `python -X utf8 site/build.py --privacy-only`로 만든 한 쪽만 `gh-pages`에 올린다. 그동안 등록 자료의 웹 사이트 칸은 비워 둔다
- [ ] 첫 제출은 가격 및 사용 가능 여부 › 표시 유형에서 **비공개 대상**(Private audience)을 고르고, 시험할 사람의 개인 Microsoft 계정 이메일을 그룹에 넣는다. 게시 시기는 심사가 끝나는 대로.
  **한 번이라도 공개 대상으로 내면 비공개 대상으로 돌아갈 수 없다.** 패키지 플라이트는 이미 게시한 앱에만 쓸 수 있다
  ([표시 유형](https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/visibility-options))
- [ ] 비공개로 받아 확인한다: 설치, 권한 확인 창, 켜기, TW-Overlay 데이터 가져오기, 자동 실행 켜고 끄기와 다시 로그인, 백업 복구 뒤 다시 켜지기, Store 업데이트, 제거
  (제거하면 기록도 지워진다. 시험한 PC의 GitHub용 0.0.x는 Store판으로 업데이트되지 않으므로 먼저 지운다)
- [ ] TWeak을 Store로 설치하면 TW-Overlay 3.4.3이 알아보고 Google 동기화를 멈추는지 확인
- [x] 공개 대상으로 바꿔 제출. 게시 시기는 "수동으로 게시" (사용자가 2026-12-25에 1.0.5를 제출했다. 웹 사이트 칸에 `https://twliker.dev/tweak/`를 넣어서, 게시 전 사이트를 `--coming-soon`으로 만들어 먼저 올렸다)
- [ ] 심사 통과. 심사 뒤 실행 파일을 고치면 다시 제출해야 한다

## 5. 게시

- [ ] Partner Center에서 TWeak을 게시하고, Store 페이지가 열리는지 확인
- [ ] `python -X utf8 site/build.py`로 다시 만들어(`--coming-soon` 없이) `site/public` 내용만 `gh-pages` 브랜치에 올린다 → `twliker.dev/tweak/`. Pages는 `gh-pages`의 `/`를 올리도록 2026-12-23에 정했다(`main`의 `docs`로 바꾸면 개발 문서가 공개된다)
- [ ] `twliker.github.io`의 `main`을 올린다 → `twliker.dev/`
- [ ] 다운로드 버튼, 개인정보처리방침, `twliker.github.io/tweak/privacy/`에서 새 주소로 넘어가는지 확인
- [ ] Google 동의 화면의 홈페이지·개인정보처리방침 주소를 새 주소로 바꾼다 (사용자가 Google Cloud에서 직접)

### 전환 안내 켜기

`tw-overlay-data`의 `main`에 `tweak-release.json`을 올린다. 3.4.3은 켤 때와 3시간마다 읽는다.

```json
{ "version": 1, "github": false, "store": true, "downloadEndDate": "출시일 + 3개월, 예: 2027-04-30" }
```

- [ ] TWeak의 Store 페이지에서 설치할 수 있는 것을 확인한 뒤 올린다. `store`가 `true`면 GitHub로 설치한 3.4.3도 Store 페이지로 안내한다
- [ ] GitHub로 설치한 3.4.3과 Store로 설치한 3.4.3에서: 안내 창 → Store 페이지 → 설치 뒤 "TWeak으로 옮기기" → 저절로 가져오기 → 결과 창
- [ ] 문제가 있으면 값을 `false`로 바꾸거나 파일을 지운다. 안내가 멈춘다
- [ ] tw-overlay의 로컬 브랜치 `tweak-launch-docs`를 `main`에 합쳐 올린다. 홈페이지·가이드·개인정보 페이지에 TWeak 안내가 붙는다

## Store로 내지 못할 때

심사를 통과하지 못하거나 Store를 쓸 수 없으면 GitHub 설치 파일로 낼 수 있다. 3.4.3을 다시 배포하지 않아도 된다.

1. Run workflow에서 "GitHub용 설치 파일도 만들기"를 골라 만든다. 자동 업데이트도 켜진 `TWeak-Setup-<버전>.exe`가 Artifacts에 생긴다.
2. GitHub 릴리즈를 만들어 올리고 정식으로 게시한다. 릴리즈의 태그가 배포본 만들기를 한 번 더 시작하지만 결과에는 영향이 없다.
3. `tweak-release.json`의 `github`를 `true`로 올린다. GitHub로 설치한 3.4.3이 그 파일을 받아 설치한다.
4. 사이트·README의 다운로드 안내에 GitHub 릴리즈를 더한다.

## 첫 공개 뒤의 업데이트: GitHub Actions에서 Store에 제출하기

첫 출시는 Partner Center에서 직접 해야 하고, 공개된 뒤의 업데이트는 Actions가 Microsoft Store Developer CLI(`msstore`)로 제출할 수 있다. 심사는 그대로 거친다.
([GitHub Actions](https://learn.microsoft.com/windows/apps/publish/msstore-dev-cli/github-actions), [준비할 것](https://learn.microsoft.com/windows/apps/publish/msstore-dev-cli/overview#prerequisites))

- [ ] 첫 공개판이 Store에 공개되었다
- [ ] (사용자) Partner Center 계정에 Microsoft Entra ID 테넌트를 연결한다. 없으면 Partner Center에서 만든다
- [ ] (사용자) Partner Center의 사용자 화면에서 Entra 애플리케이션을 더하고 Manager 역할을 준다. Client secret을 만든다(만료되면 다시 만든다)
- [ ] (사용자) GitHub 저장소에 승인자를 둔 Environment `store`를 만들고, 거기에 Tenant ID·Client ID·Client secret·Seller ID를 secret으로 넣는다
- [ ] `release.yml`에 태그로 만든 배포본만, 승인받은 뒤 제출하는 단계를 더한다. 저장소가 공개라 제출은 저절로 시작하지 않게 한다

## 6. 3개월 뒤

- [ ] TW-Overlay의 Store 등록을 내리거나 안내 주소를 TWeak 사이트로 바꾼다
- [ ] `tw-overlay` 저장소를 비공개로 바꾼다 (`tw-overlay-data`는 TWeak이 에타 랭킹을 읽으므로 공개로 둔다)
- [ ] `twliker.github.io`의 로컬 브랜치 `tw-overlay-redirect`를 `main`에 합쳐 올린다. 예전 주소가 TWeak 페이지로 넘어간다.
  비공개로 바꾼 뒤에 올린다. 그 전에는 `tw-overlay` 저장소의 페이지가 먼저 보인다

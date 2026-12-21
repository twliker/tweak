# TWeak 1.0 출시 순서

TWeak을 먼저 게시하고 TW-Overlay 3.4.3을 나중에 게시한다. 3.4.3의 다운로드 버튼이 TWeak 릴리즈를 열기 때문이다.
올리는 일(푸시·태그·릴리즈·페이지 설정)은 단계마다 사용자의 승인을 받고 한다.

## 정할 것

- [ ] 출시일
- [ ] 소스 공개 여부. 어느 쪽이든 설치 파일·업데이트·사이트 주소는 `twliker/tweak`으로 같다
  - 공개: 이 저장소를 그대로 `twliker/tweak`에 올린다
  - 비공개: 소스는 새 비공개 저장소에 올리고, `twliker/tweak`에는 안내 README·릴리즈·사이트만 둔다
- [ ] 코드 서명 여부 (하지 않으면 SmartScreen 경고와 권한 확인 창의 "알 수 없는 게시자"가 보인다)

`twliker/tweak`은 이미 공개로 만들어져 있고 비어 있다(2026-12-22 확인). 소스를 비공개로 할 거면 이 저장소의 `main`을 그대로 푸시하면 안 된다.

2026-12-22에 전체 이력을 검사했다. 구글·통계 비밀 값, 토큰, 웹훅 주소는 없다. 시험 자료 한 개에 있던 Windows 사용자 이름은 지웠지만 앞선 커밋에는 남아 있다.
저장소에는 게임 이미지·소리도 들어 있다(기존 공개 저장소도 같다).

## 1. 마지막 확인

- [ ] `docs/final-check.md` 실기 확인이 끝났다
- [ ] `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` 통과

## 2. 날짜와 버전

- [ ] `Cargo.toml` `version = "1.0.0"` (그 뒤 `cargo check`로 `Cargo.lock`도 맞춘다)
- [ ] `assets/docs/notice.md` `date`
- [ ] `release-note/v1.0.0.md` 내용 확인. 앱의 업데이트 안내에도 이 글이 보인다
- [ ] `site/build.py` `PRIVACY_DATE`, `python -X utf8 site/build.py`
- [ ] tw-overlay `src/shared/tweakTransition.ts` `DOWNLOAD_END_DATE`(출시일 + 3개월), `notice.json`의 `date`, README의 `출시 예정`

## 3. TWeak 설치 파일

`TWEAK_GOOGLE_*`, `TWEAK_GA_*` 환경 변수를 넣은 창에서 만든다. 빠진 것이 있으면 빌드 전에 멈춘다.

```powershell
powershell -ExecutionPolicy Bypass -File tools\installer\build.ps1 -Release
```

- [ ] 새로 설치, TW-Overlay 데이터 가져오기, 자동 실행, 제거
- [ ] Windows Defender로 설치 파일 검사

## 4. 게시

- [ ] `twliker/tweak`에 첫 커밋을 올린다 (빈 저장소에는 릴리즈를 만들 수 없다)
- [ ] 릴리즈 `v1.0.0`을 초안으로 만들고 `TWeak-Setup-1.0.0.exe`와 `release-note/v1.0.0.md`를 넣어 확인한 뒤 게시한다
- [ ] `site/public` 내용만 `gh-pages` 브랜치에 올리고 Pages를 켠다 → `twliker.dev/tweak/`
- [ ] `twliker.github.io`의 `main`을 올린다 → `twliker.dev/`
- [ ] 다운로드 버튼, 개인정보처리방침, `twliker.github.io/tweak/privacy/`에서 새 주소로 넘어가는지 확인
- [ ] Google 동의 화면의 홈페이지·개인정보처리방침 주소를 새 주소로 바꾼다 (사용자가 Google Cloud에서 직접)
- [ ] tw-overlay `main`과 태그 `v3.4.3`을 올린다 → Actions가 만든 초안을 확인하고 게시한다
- [ ] 3.4.2에서 3.4.3으로 자동 업데이트되고, 안내 창의 다운로드 버튼이 TWeak 릴리즈를 여는지 확인

자동 업데이트는 1.0.0이 첫 버전이라 다음 버전(1.0.1)을 낼 때 처음 확인할 수 있다. 1.0.1을 게시하기 전에 시험용 저장소로 먼저 확인한다.

## 5. 3개월 뒤

- [ ] TW-Overlay의 Store 등록을 내리거나 안내 주소를 TWeak 사이트로 바꾼다
- [ ] `tw-overlay` 저장소를 비공개로 바꾼다 (`tw-overlay-data`는 TWeak이 에타 랭킹을 읽으므로 공개로 둔다)
- [ ] `twliker.github.io`의 로컬 브랜치 `tw-overlay-redirect`를 `main`에 합쳐 올린다. 예전 주소가 TWeak 페이지로 넘어간다.
  비공개로 바꾼 뒤에 올린다. 그 전에는 `tw-overlay` 저장소의 페이지가 먼저 보인다

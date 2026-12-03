# 3단계: 데이터 가져오기 (`tw-import`)

기존 TW-Overlay의 데이터를 TWeak으로 가져온다. 계획 문서(`04-transition.md`)의 "신규 앱의 데이터 가져오기"를 따른다.

## 기존 앱 데이터 (이 PC에서 확인, 2026-12-03)

| 설치본 | 위치 | 내용 |
|---|---|---|
| GitHub(NSIS) | `%APPDATA%\twOverlay` | `app-data.db`(+`-wal`·`-shm`), `config.json`, `app-settings.json`, `device-state.json`, `analytics.json`, `chat-log-sync-state.json`, `cloud-sync-state.json`, `diary.db`(이전 형식, 이미 `app-data.db`로 옮겨짐), `custom_sounds`, `custom_fonts`, `backups`, `google_auth.enc`, Chromium 저장소(`Local Storage`·`IndexedDB` 등)와 캐시 |
| Store(MSIX) | `%LOCALAPPDATA%\Packages\FilbertLab.TW-Overlay_*\LocalCache\Roaming\` 아래 | 계획 문서의 `twOverlay`가 아니라 `tw-overlay` 폴더가 있었다(설정 파일·캐시만). 두 이름을 모두 찾고, `app-data.db`가 있는 쪽을 원본 후보로 본다 |

## 원칙

- 원본은 읽기만 한다. SQLite도 원본 파일을 열지 않고 파일째 복사한 사본을 연다(WAL을 열면 원본 옆에 파일이 생길 수 있다).
- 기존 앱이 실행 중이면 가져오지 않는다(복사하는 동안 DB가 바뀔 수 있다). 복사 전후로 원본 파일의 크기·수정 시각이 같아야 한다.
- 가져오기 전에 원본 전체를 백업 ZIP으로 남긴다. 다시 만들 수 있는 Chromium 캐시만 뺀다.
- 원본은 기존 앱 3.4.x가 한 번 이상 실행되어 `app-data.db`로 옮긴 상태여야 한다(`app_meta.legacy_migration_complete`). 아니면 3.4.3을 한 번 실행하라고 안내한다.
  기존 앱 3.4.3은 필수 업데이트라 대부분 이 상태다. 이전 형식(`diary.db`·설정 JSON)을 TWeak이 직접 옮기지는 않는다.
- 다시 실행할 수 있다. 같은 원본을 다시 가져오면 아무것도 바꾸지 않고, 다른 원본이면 TWeak 데이터를 백업한 뒤 바꾼다(사용자 확인).
- Google Drive 연결은 가져오지 않는다(`google_auth.enc`). TWeak에서 다시 로그인한다.

## 묶음

1. **원본 찾기·읽기 전용 스냅샷·백업 ZIP**: 후보 폴더 찾기, 기존 앱 실행 확인, DB 사본 만들기(WAL 반영·무결성 검사·이전 완료 확인), 원본 백업 ZIP
2. **일지·프로필 DB 설치**: 스냅샷 검증(스키마, 프로필 저장소로 열기) → TWeak 데이터 폴더에 넣기, 같은 원본 다시 가져오기 판정, 결과 요약(프로필 수·일지 기간)
3. **기기 설정·파일**: `config.json` 등 기기 설정 → TWeak 설정(지금 TWeak이 쓰는 값부터), 나머지는 원본 그대로 보관해 설정 단계에서 쓴다. 사용자 사운드·폰트 복사
4. **화면 저장 값과 마무리**: 3.4.3이 내보낸 `migration/renderer-storage.json`, 그것이 없을 때 기존 앱 백업 ZIP 경로, 가져오지 못한 항목 요약, 기존 앱 제거 도우미(제거 프로그램·자동 실행 등록 찾기, 실행은 사용자 확인 뒤)

화면(가져오기 마법사)은 4단계 화면 이식에서 붙인다.

## 첫 번째 묶음: 원본 찾기·읽기 전용 스냅샷·백업 ZIP (2026-12-03)

새 crate `tw-import`를 만들었다.

| 모듈 | 내용 |
|---|---|
| `sources` | GitHub·Store 설치본 폴더 찾기(Store는 `twOverlay`·`tw-overlay` 둘 다), DB·설정 유무와 마지막 수정 시각. DB가 있는 것, 최근에 쓴 것 순 |
| `snapshot` | 기존 앱 실행 확인 → 원본 `app-data.db`·`-wal` 파일째 복사(원본 DB는 열지 않음) → 복사 전후 원본 크기·수정 시각 비교 → 사본에 WAL 반영·한 파일로 만들기·무결성 검사·이전 완료 표시 확인 |
| `backup` | 원본 폴더 백업 ZIP(UTF-8 이름, Deflate). Chromium 캐시 폴더·실행 중 표시 파일·맞춤법 사전은 뺀다. 읽지 못한 파일은 목록으로 돌려준다. 임시 이름으로 쓰고 다 쓴 뒤 바꾼다 |
| `tw_win32::running_process_names` | 실행 중인 프로세스 이름(기존 앱 `twOverlay.exe` 확인). 확인하지 못하면 실행 중으로 본다 |

### 검증

- 합성 폴더 테스트 5개: 후보 찾기·정렬, 실행 확인, WAL에만 기록이 있는 DB를 연결을 연 채로 스냅샷(원본 폴더의 파일 목록·크기·수정 시각이 그대로인지 확인),
  이전 형식·실행 중·DB 없음 거부, ZIP 내용·CRC·캐시 제외·덮어쓰기 거부.
- 이 PC의 실제 데이터(`inspect_legacy` 예제, 개수·크기만 출력, 만든 사본과 ZIP은 지움): 후보 2개(GitHub 설치본 DB 78MB, Store 설치본은 설정만)를 찾았다.
  기존 앱이 실행 중이어서 스냅샷은 설계대로 거부했다(앱은 끄지 않았다). 백업 ZIP은 파일 415개 178MB → 49MB로 약 4초에 만들었고,
  Python `zipfile` 검사로 정상이었다. 실행 중인 기존 앱이 잠근 파일 5개는 읽지 못했다.
- 기존 앱을 끈 상태(사용자가 종료)에서 다시 확인했다: 실행 확인 통과, 스냅샷은 스키마 9·73MB·이전 완료 표시 있음, 무결성 검사 통과,
  프로필 2개·일지 112일·활동 7,337건을 읽었다(약 1.4초). 백업 ZIP은 파일 417개, 읽지 못한 파일 0개였고 Python `zipfile` 검사 정상이었다.
  가져오기 전후로 원본 폴더의 파일 목록·크기·수정 시각이 그대로였다. 만든 사본과 ZIP은 지웠다.

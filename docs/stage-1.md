# 1단계: 핵심 로직 이식

기존 TW-Overlay(TypeScript)의 도메인 로직을 UI 없이 Rust로 옮긴다. 결과가 기존과 같은지는
**골든 테스트**로 확인한다: 같은 입력을 기존 TS 구현에 실제로 넣어 기대값을 만들고, Rust 구현의 결과와 비교한다.

## 진행 순서

1. 채팅 로그 한 줄 해석과 기본 이벤트 ← **첫 묶음 완료**
2. 채팅 파서의 콘텐츠 규칙(숙제·보스·발굴지·어벤던로드·마정석 등), 버프 사용 감지
3. 경험치·버프·어벤던로드·발굴지·보급 추적기
4. 모험 일지 DB(`diaryDb`)
5. 프로필, 숙제, 동기화 모델

## 첫 묶음: 채팅 로그 한 줄 해석 (2026-11-29)

| 이식한 것 | 기존 | Rust |
|---|---|---|
| HTML 제거, 글자색, 시각, 날짜 헤더, 한국어 숫자(억·만) | `chatParser.ts` | `tw-core/src/chat/line.rs` |
| 채널 색상, 외치기 무료·유료·공지 분류, NPC 발신자 | `shared/chatChannels.ts`, `shared/chatConstants.ts` | `tw-core/src/chat/channels.rs` |
| 아이템 획득 문구 해석 (20여 가지 문구, 여러 아이템 나열, 다른 사람 획득) | `modules/itemAcquisition.ts` | `tw-core/src/chat/items.rs` |
| 줄 → 이벤트: 보상 표시, 아이템 획득, SEED, 경험치(증가·감소), 외치기, 클럽·팀·귓속말·일반 대화, 시스템 메시지 | `chatParser.ts`의 `parseLine` | `tw-core/src/chat/parser.rs` |

`parser.rs` 맨 위의 기능 계약에 기존 파서의 처리 순서 12단계를 적고, 아직 옮기지 않은 단계를 표시했다.
다음 묶음은 그 자리에 규칙을 넣는다.

### 골든 테스트

- 예시 줄: `crates/tw-core/tests/fixtures/chat_corpus.tsv` — 합성한 88줄. 실제 로그는 담지 않는다.
  경험치(증가·상승·감소·차감, 룬·클럽 경험치, 대화 속 언급), SEED(보상·자동·펫·대화 속 언급·지불),
  아이템 획득 문구 전 종류, ELSO, 금화 주머니, 여러 아이템, 외치기 3종, 채널별 대화, NPC, 날짜 헤더,
  HTML 엔티티, 시각 형식 변형, 시각 없는 줄, 빈 본문을 덮는다.
- 기대값 생성: `node tools/golden/gen-chat-golden.js <tw-overlay 경로>` (tw-overlay에서 먼저 `npm run build`)
  → `fixtures/chat_golden.json`
- 비교: `cargo test -p tw-core --test chat_golden -- --nocapture`
- 결과: **81줄 비교, 전부 일치** (이벤트 이름·순서·날짜·시각·금액·아이템 이름·수량·출처·발신자·색상)
- 제외 7줄: 아직 옮기지 않은 규칙(마정석 획득, 어벤던로드 입장료, 이클립스 보스, 이터널 플로어, 버프 사용,
  특별 몬스터 출현)이 처리하는 줄. 규칙을 옮기면 테스트의 `PORTED`에 이벤트 이름을 더해 비교 대상으로 넣는다.

### 옮기면서 맞춘 JS와 Rust 정규식 차이

- JS `\d`는 ASCII 숫자만이다. Rust `regex`의 `\d`는 유니코드 숫자 전체라서 모두 `[0-9]`로 썼다.
- Rust `regex`에는 앞보기(`(?!\d)`)가 없다. 여러 아이템을 쉼표로 나눌 때 "쉼표 뒤가 숫자면 천 단위 쉼표"를
  직접 검사한다(`items.rs`의 `split_items`).
- 문자열을 바이트 위치로 자르면 한글 경계에서 터진다. 정규식 치환이나 `char` 단위 처리만 쓴다.

### 실제 채팅 로그 전체 비교 (2026-11-29, 로컬 전용)

실제 로그는 저장소에도 디스크에도 저장하지 않는다. TS 파서 결과를 파이프로 바로 Rust 비교 도구에 넘긴다.

```powershell
node tools/golden/dump-real-logs.js ..\tw-overlay C:\Nexon\TalesWeaver\ChatLog | cargo run -p tw-core --release --example compare_chat
```

- 줄 나누기·인코딩 판별은 과거 로그 복원(`chatLogFileReader.ts`)과 같은 TS 함수로 해서, 파서만 비교한다.
- 결과: 파일 134개(2026-04-22 ~ 11-29, 816MB), 줄 6,276,685개
  - **비교 6,167,381줄, 전부 일치 (불일치 0줄)**
  - 제외 109,304줄(1.7%): 아직 옮기지 않은 규칙이 처리한 줄
- 제외된 줄이 많은 규칙 (다음 묶음 우선순위 참고):

| 이벤트 | 줄 수 |
|---|---:|
| MAGIC_STONE_GAIN (마정석 획득) | 80,789 |
| ABANDONED_NU_ACQUISITION (어벤던로드 누 획득) | 8,663 |
| BUFF_USED (버프 사용) | 2,777 |
| DIGSITE_* (발굴지 입장·보상·포탈) | 3,900 |
| CORE_MASTER_CLEAR, MERCURIAL_BOSS_CLEAR, ECLIPSE_* (보스·코어) | 약 4,000 |
| WAVE_MONSTER_WARNING, ABYSS_APOSTLE_PATTERN, LOKAGOS_PATTERN (기믹 알림) | 1,840 |
| ABANDONED_ENTRY / ABANDONED_FEE | 834 / 834 |
| SUPPLY_RECAPTURE (보급 재탈환) | 557 |
| 그 밖의 숙제 클리어 등 30여 종 | 각 3~470 |

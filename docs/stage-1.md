# 1단계: 핵심 로직 이식

기존 TW-Overlay(TypeScript)의 도메인 로직을 UI 없이 Rust로 옮긴다. 결과가 기존과 같은지는
**골든 테스트**로 확인한다: 같은 입력을 기존 TS 구현에 실제로 넣어 기대값을 만들고, Rust 구현의 결과와 비교한다.

## 진행 순서

1. 채팅 로그 한 줄 해석과 기본 이벤트 ← **첫 묶음 완료**
2. 채팅 파서의 콘텐츠 규칙(숙제·보스·발굴지·어벤던로드·마정석 등), 버프 사용 감지 ← **두 번째 묶음 완료. 채팅 파서 전체 이식 끝**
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

## 두 번째 묶음: 콘텐츠 규칙과 버프 사용 (2026-11-29)

| 이식한 것 | 기존 | Rust |
|---|---|---|
| 숙제·보스 클리어 30여 종(이클립스, 머큐리얼, 코어 마스터, 렐릭 성소, 수르트, 보물창고, 보급품·별동대, 지하요새, 테시스, 신조, 어비스, 프라바, 오를리, 카타콤, 시오칸하임, 달여왕, 유적, 아페티리아, 청소 알바, 에타 상자, 클럽 포인트, 감정 균형·색을 잃은 땅, 설계자 광산, 골고다·최후의 결전, 기쁨·슬픔) | `chatParser.ts` `parseLine` | `chat/content.rs` `content_rules` |
| 발굴지(입장·지역 상자·포탈 이동·포탈 상자·이공간 상자), 어벤던로드(입장료·도전 횟수·누 획득), 피타(입장·클리어), 마정석(획득·펫·빼앗김) | 〃 | 〃 |
| 기믹 알림(특별 몬스터, 골고다 강적, 에토스 암호, 심연의 제2사도, 웨이브, 로카고스 구역) | 〃 | 〃 |
| 파멸의 기원 시작·종료, 보급품 탈환 안내(시작·암호 3종·종료) | `shared/bossEntry.ts`, `shared/supplyRecapture.ts` | `chat/content.rs` `early_rules` |
| 버프 사용(고정 메시지·내 사용·파티원 아이템·효과 발동, 완전·포함 일치) | `_detectBuffUsed`, `_lookupTrigger` | `chat/buffs.rs` |

- 콘텐츠 이벤트는 이름과 필드 목록을 가진 하나의 형식(`ContentEvent`)으로 낸다. 이름·필드 이름은 기존 TS 이벤트와 같다.
  이후 추적기(경험치·버프·어벤던로드 등)는 이름으로 골라 쓴다.
- 버프 트리거는 코드에 넣지 않고 데이터로 받는다: 워크스페이스 `assets/data/buffs.json`(기존 TW-Overlay와 같은 내용)
  → `BuffTriggers` → `ChatParser::with_buff_triggers`.
- JS `\b`(ASCII 단어 경계)는 Rust에서 `(?-u:\b)`로 썼다. 유니코드 경계로 두면 "남은 공격 횟수 : 1회"처럼 숫자 뒤에
  한글이 오는 줄을 다르게 판정한다.

### 검증

- 합성 예시 174줄(콘텐츠·버프 규칙 86줄 추가) — **전부 일치**
- 실제 채팅 로그 134개 파일 6,276,981줄 — **전부 일치 (제외 없음, 불일치 0줄)**
  - TS 기준 이벤트 56종. 많은 순: REWARD_CHAT 465만, XP_CHANGED 256만, ITEM_LOOTED 209만, NORMAL_CHAT 159만,
    MAGIC_STONE_GAIN 8만, TRADE_SHOUT 2만, ABANDONED_NU_ACQUISITION 8,666, SEED_GAINED 4,766, BUFF_USED 2,777
- 기존 파서의 `parseLine` 전체가 옮겨졌다. 다음은 3단계(경험치·버프·어벤던로드·발굴지·보급 추적기)다.

## 세 번째 묶음: 추적기의 순수한 핵심 (2026-11-29)

기존 추적기 클래스에는 Electron 창 메시지, 설정 읽기, 타이머, 기록 재생이 섞여 있다. 이 묶음은 이미 순수 함수로
분리되어 있던 상태 계산부터 옮겼다. 현재 시각과 설정 값은 바깥에서 받고, 만료는 시각 필드로만 들고 있다.

| 이식한 것 | 기존 | Rust |
|---|---|---|
| 발굴지 현황판 (일반 8·포탈 4·포탈 방문·이공간 1, 5분 표시, 최대치·만료 규칙) | `digsiteTracker.ts` `applyDigsiteBoardEvent` | `trackers/digsite.rs` |
| 보급품 탈환 암호 안내 (30분 판, 10초 색 순서, 판 밖 암호 무시) | `shared/supplyRecapture.ts` `SupplyRun` | `trackers/supply.rs` |
| 경험의 정수 교환 판정, 자동 교환 미감지 경고 누적 (100억 배수, 10억 여유, 110억·210억… 경계) | `shared/experienceEssence.ts` | `trackers/essence.rs` |
| 사냥 효율 감소 감지 (5분 평균, 30회 표본·중앙값 필터, 1분 준비, 3회 연속, 60초 간격) | `shared/xpEfficiency.ts` `XpEfficiencyMonitor` | `trackers/efficiency.rs` |
| 숙제 초기화 주기 (한국 시각 기준 일간·주간 경계) | `shared/homeworkResetCycle.ts` | `trackers/reset_cycle.rs` |

### 골든 테스트

- 기대값: `node tools/golden/gen-tracker-golden.js <tw-overlay 경로>` → `fixtures/tracker_golden.json`.
  고정 시드 난수로 만든 시나리오를 TS 함수에 넣고, 입력과 결과를 같이 저장한다.
- 비교: `cargo test -p tw-core --test tracker_golden` — **5종 전부 일치**
  - 발굴지 20판·800단계, 보급 10판·300단계, 정수 400건(교환 88·경고 7), 사냥 효율 12판·1,920단계
    (상태 5종 모두 등장, 경고 15회), 초기화 주기 300건
- TS 쪽 `digsiteTracker.js`는 앱 모듈을 따라 Electron을 띄우므로, 생성기에서 그 모듈이 부르는 앱 모듈만
  대역으로 바꿨다. 비교 대상 함수는 그 모듈을 쓰지 않는다.
- JS `Math.round`(0.5는 +∞ 쪽)와 Rust `round`(0에서 먼 쪽)는 음수에서 다르다. `efficiency.rs`의 `js_round`로 맞췄다.

### 다음 묶음

클래스 안에 상태와 부수 효과가 섞여 있는 추적기다. 상태기를 떼어 내고, TS 클래스는 Electron 위에서 돌려 골든을 만든다.

- 경험치 세션 (`xpTracker.ts`): 총량·사냥 경험치·처치 수·EPM·분별 히스토리·자동 휴식·늦게 읽힌 기록·도전과제
- 버프 타이머 (`buffTimerManager.ts`): 활성 버프, 갱신, 만료 경고, 절전 중 놓친 경고
- 어벤던로드 (`abandonedTracker.ts`): 주간 도전 횟수, 입장료 매칭(15초), 자동 숨김

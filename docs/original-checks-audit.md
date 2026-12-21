# 원본 시험 스크립트 전수 대조

원본 TW-Overlay의 동작 규칙 시험(`tw-overlay/scripts/check-*.ts`, 69개)을 점검표로 삼아 TWeak과 하나씩 맞춰 본 기록이다.
각 스크립트의 확인 문구(assert 메시지·시험 이름)를 뽑아 TWeak 코드·시험에서 같은 규칙을 찾는다.

- 결과: ✅ 같음 · 🔧 고침(커밋) · ↔ 다름(사용자 결정, `renderer-parity.md` 줄) · — 해당 없음(이유)
- 바꾸기 전에 `renderer-parity.md`의 "사용자 결정"·"사용자 요청" 줄인지 먼저 본다.

요약 (69개 모두 대조): 먼저 고친 것 4건 — 숙제창 자동 복원 시점(`237ba4a`), 게임 없이 켰을 때 사라지던 읽지 않은 로그 안내(`4e2c521`),
전체 창 숨김 중 자동으로 뜨던 프로필 선택창·게임 종료 안내, 로그 스레드가 멈추면 `eprintln!`이 패닉할 수 있던 문제.
나머지는 같거나(✅), 사용자 결정으로 다르거나(↔), Electron·웹 문서·패키징 전용이라 해당 없음(—)이다.
큰 스크립트 셋(`check-renderer-behavior`·`check-refactor-regressions`·`check-audit-regressions`)은 처음에 동작 규칙 문장만 골랐다가
시험 문장을 끝까지 다시 읽어 대조했고, 차이를 더 찾아 고쳤다(아래 "큰 스크립트 셋 재대조"). 창 제목·배치 같은 모양 항목은 `renderer-parity.md`의 창별 비교로 갈음했다. 실제 Drive 호출·실기 확인은 이 대조에 없다.

| 스크립트 | 결과 | 확인한 내용 / TWeak 근거 |
|---|---|---|
| check-window-visibility | ✅ / ↔ / 🔧 | 숙제창 자동 접기(관리·입력·확인 중 안 접음, 접힌 머리줄 단추 위에서는 안 펼침) `checklist::busy`·`collapsed_header`. 게임 없음·최소화 때 창 처리 `game_away`(🔧 `237ba4a` 숙제창 자동 복원 시점). 사이드바 분류 메뉴가 도구 창 위에 뜨는 것은 ↔ 사용자 결정(`renderer-parity` "사이드바 분류 메뉴·풍선 z-order"). 업데이트 잠금·스플래시 양보 `all_windows::UpdateLock`. 렌더러 실패 창 버리기 — 해당 없음(GPUI는 렌더러 프로세스가 없음). 숙제 보류 "완료한 캐릭터 선택" 창 — 프로필 모드에서는 원본도 띄우지 않음 |
| check-xp-hud-policy | ✅ | 단축키 시작=HUD 보임·정지=숨김 `commands::toggle_xp`, 기본 숨김 `xp_widget::wanted`, 자동 시작 기본 끔 `recording.rs xpAutoStart`, 100억 교환·경고 누적·세션 정지 중 집계 `trackers/xp_session.rs`·`essence.rs`(골든 시험) |
| check-chat-visibility | ✅ | 필터(NPC·외치기 종류·경험치·엘소·통합 채널)·제외 문구와 `/정규식/` `chat_feed::is_message_blacklisted` |
| check-abandoned-visibility-policy | ✅ | 수동 숨김은 같은 PID 복귀·주간 리셋으로 풀리지 않고 새 게임 PID에서만 풂, PID 조회 실패는 새 세션 아님 `recording.rs`(`begin_game_session`), 숨김 중에도 집계·자동 숨김·보정 시각 주간 리셋 `trackers/abandoned.rs`. 원본은 새 PID를 게임이 "보일 때" 새 세션으로 보고 TWeak은 PID가 바뀔 때 봐서, 최소화한 채 새로 켠 게임은 숨김이 조금 일찍 풀린다(보일 때의 결과는 같음) |
| check-window-move-persistence | ✅ | 끄는 중엔 저장 안 하고 놓은 뒤 한 번, 자동 재배치·게임 없음은 저장 안 함 `tool_window::Tracker::changed/settled`, `overlay::save_position` |
| check-preset-position | ✅ | 활동 프리셋 위치 복원 — 문구 대조만(정상·다른 정상 위치), 세부는 `check-companion-features`에서 |
| check-game-exit-reminder | ✅ | 창 하나만·이미 열린 창 재사용·최소화면 펼침(gpui `activate`가 `SW_RESTORE`), 빈 문구여도 표시, 최소화했다가 종료해도 표시(`tracker` Lost), 최소화로 시작한 게임은 선택창 미룸 `tw-store profiles/lifecycle.rs`, 탭·서버 표시·정렬 `tw_core::game_exit` |
| check-auto-start | ✅ | 마지막 요청만 결과 반영, Store는 StartupTask만(Run으로 우회 안 함), 정하지 않았으면 안 건드림 `auto_start.rs`. 옛 VBS·바로가기 정리는 TWeak 새 설치라 해당 없음 |
| check-game-path | ✅ | 실행 중인 게임에서 찾기는 칸에만 넣고 저장하지 않음 `settings::find_running_game_log`, `tw_core::running_game_path` |
| check-guide-behavior | — | 원본 저장소의 웹 안내서(`docs/guide/index.html`, GitHub Pages)의 문서·그림 검사다. 앱 화면이 아니다 |
| check-embedded-tools | ✅ | 제복 색상·강화 시뮬레이터: 사이트 영역이 머리(56)와 아래 줄 사이를 채우고 크기를 따라감, 작은 창에서도 끝까지 스크롤 `features/web_tool` |
| check-hunting-path | ✅ | 오버레이 기본 투명도 0.2·편집 0.8·다시 열어도 유지, 오버레이 조작이 저장 경로를 바꾸지 않음 `tw_core::tools::hunting_path`. 창 크기 조절 방식은 ↔ 사용자 결정(맵 오른쪽 위 기준 줄임, `e23772a`·`7e51bc8`) |
| check-hud-edit-settings | ✅ | HUD 위치 편집 중 오늘 요약 HUD는 요약이 없어도 보임 `features/mod.rs`(`wants_hud() \|\| hud_edit`), 고르기 칸은 펼쳤을 때만 Esc를 받고 닫힌 뒤 Esc는 창을 닫음 `widgets/select.rs`, 설정 창 재사용·검색 결과 위치는 설정 시험 |
| check-shared-layout | ✅ | 설정 공유 배치 적용이 열림·숨김과 입력 초안을 바꾸지 않음 — `check-window-visibility`의 공유 배치 항목과 같이 봄(`tool_window` `observe_global` 크기·자리만 반영) |
| check-stopwatch-session | ✅ | 대기 중·측정 종료·건수 문구 `features/stopwatch` |
| check-eta-ranking-behavior | ✅ | 서버를 바꾸면 검색어를 지움 `eta_ranking::choose_server`. 원본은 넥슨 페이지를 받아 HTML 문자 참조를 한 번 풀었고, TWeak은 같은 하루치 랭킹 JSON(`tw-overlay-data/eta_ranking.json`, 두 서버 1~100레벨 전원 7,762명)을 받아 문자 참조 문제가 없다. 이름은 글자 그대로 그림(HTML 실행 없음) |
| check-magic-stone-revenue | ✅ | 어벤던로드 HUD를 꺼도 시스템 입장료 문구는 일지에 음수로 남김(채팅에 옮겨 적은 문장은 제외) `tw-store recording.rs`(`ABANDONED_FEE`), 일지 수동 시드 입력은 0 초과만 `diary::mod`, 입장료 이중 집계 보정 `diary/fees.rs` |
| check-npc-chat | ✅ | 끊긴 NPC 대사 잇기·유저가 인용한 NPC 대사는 유저 채팅·NPC 대사에 채널 배지 없음 `chat/normalizer.rs`(`is_npc_continuation`)·`chat/channels.rs` |
| check-lumina-corridor | ✅ | 루미나의 회랑 길잡이 계산(분·초·점) — `tw_core::tools::lumina` 시험 |
| check-hunting-assist | ✅ | 사냥 효율 감소(5분 평균·30회 준비·3회 연속·60초 간격·큰 보상 제외·200만 기준) `trackers/efficiency.rs`, 수동 정지 뒤 자동 재개 없음·정지 중 정수 경고 누적 `xp_session.rs`, 보스 입장 마감 안내(자정 넘김·동시 회차·참여 로그는 표시를 꺼도 회차에 기록·재시작해도 안 되살아남) `tw_core::boss_entry`·`recording.rs`(`ORIGIN_OF_DOOM_ACTIVITY`) |
| check-companion-features | ✅ | 외치기 기록(24시간·종류 칸은 거르기만 하고 원본 유지·옛 외치기 늘 보임) `tw_core::shout_history`, 숙제 자동 감지 표시(수동 체크는 감지 줄을 만들지 않음 등)는 `check-profile-checklist`에서. 옛 캐릭터 모드 보류 항목 — 프로필 모드에서는 원본도 쓰지 않음 |
| check-companion-files | ✅ | 월간 성실도 분모·활동 분포는 그 달 실제 일수 `tw-store diary/stats.rs`(`last_day_of_month`), 일지 타임라인 초 단위 순서·환산액, 빈 기간 조회가 기록을 만들지 않음 — 일지 시험 |
| check-companion-design | ✅ | 별명 메모: 정보 조회가 실패해도 메모 저장, 저장 중·실패 문구, 긴 메모는 풍선에 — `tw_core::nickname_notes`·`features/nickname_note` |
| check-companion-reading | ✅ | 같은 알림 반복은 "같은 알림 N회"로 합침 `tw_core::alert_toast`, 겹친 기믹 알림 우선순위(행동 3·시간 2·완료 1) `mechanic_alert::center_priority`, 모서리 맞춤은 보이는 창만 `tool_window::peers`, 고정 메모 늦은 저장 응답·글꼴 바꿔도 읽던 줄 유지는 각 창 시험 |
| check-buffs-behavior | ✅ | 버프 이름 가나다순 `tools/buff_book::sort_buffs`, 상세에 "사망 시·재접속 시 삭제" 안 보임, 프리셋 만들기·취소·수정 상태 — `features/buff_book` 시험·`renderer-parity` 버프 백과 줄 |
| check-profile-auto-select | ✅ | 하나뿐인 프로필(이름·서버 있음)은 선택창 없이 자동 선택, 둘 이상·이름 없음은 선택창, 최소화 동안은 선택창을 미루고 자동 선택 실패는 한 번만 `tw-store profiles/lifecycle.rs`(`auto_select_single`) |
| check-profile-placement | ✅ | 프로필 창은 열 때마다 게임 가운데(사용자가 옮긴 뒤엔 그대로), 게임 없음·최소화는 작업 영역 가운데, 게임 창 모니터 배율 `tool_window::resolve`(`centered`)·`center_over` |
| check-profile-acceptance | — | 3.2.2 설치본·패키지 빌드를 받는 배포 검사 묶음(앱 동작 아님). 실제 데이터 가져오기는 `tw-import` 시험 |
| check-profile-homework-progress | ✅ | 부분 횟수는 완료 수에 안 넣음, 일요일 06시 경계, 조회가 기록을 바꾸지 않음 `tw-store profile_overview.rs` |
| check-profile-cloud-pause | ✅ | 동기화 중지 뒤 늦은 로그인·목록 응답으로 원격 처리를 잇지 않고 로컬 저장은 계속 `cloud_sync`·`tw-store profiles/sync_*` 시험 |
| check-profile-crash | ✅ | 강제 종료 뒤 미전송 journal 유지·변경 ID 보존, HUD 복구가 입장료를 다시 쓰지 않음·같은 HUD 기록 두 번 재생 안 함, 경험치 줄만 읽은 구간은 DB에 바로 안 씀 — `tw-store` 저장 시험·골든(`tests/*_golden.rs`) |
| check-profile-diagnostics | ✅ | 진단 기록 간격 규칙(처음·드문 사건·멈춘 상태만) `tw-store profiles` 진단 |
| check-profile-homework-defaults | ✅ | 기본 숙제 병합이 사용자 이름·분류·숨김·N/A·순서를 덮지 않음, 복사 실패 전체 되돌림 `tw-store checklist`·`checklist_golden.rs` |
| check-profile-log-replace | ✅ | 바뀐 로그 파일을 처음부터 다시 읽어도 앞부분은 한 번만, 처리 구간 끝이 파일 크기를 넘지 않음 `tw-store chatlog`·`chatlog_golden.rs`(원본 `watchLog`와 비교) |
| check-profile-log-restore | ✅ | 과거 로그 복원: 같은 날 다시 복원해도 행을 늘리지 않음, 지운 자동 기록·취소한 기록이 되살아나지 않음, 같은 시각 별도 행 각각 기록, 기간 제한 `tw-store history_sync`·`tests/history_sync.rs` |
| check-profile-settings-pages | ✅ | 프로필을 바꿀 때 입력 중이면 "저장 후 전환·저장하지 않고 전환·취소" `tw_core::profile_switch`, 재조회가 입력 중인 칸을 덮지 않음 — 설정 시험 |
| check-profile-stopwatch | ✅ | 지운 프로필의 측정 기록 보존·원래 소유자 유지, 제목 편집 취소·포커스 이동 저장 `tw-store stopwatch`·`stopwatch_golden.rs` |
| check-profile-tools | ✅ | 계산기 초안을 프로필 확인·동기화가 방해하지 않음, 늦은 화면 저장이 받은 프리셋을 덮지 않음 `tw-store tool_storage`·`coefficient_golden.rs` |
| check-profile-windows | 🔧 | 전체 창 숨김 중 자동 표시 요청은 버린다(`userWindowVisibility.canShow`) → TWeak은 게임 재감지의 프로필 선택창과 게임 종료 안내가 숨김을 풀어 모든 창을 다시 보였다. 숨긴 동안은 열지 않게 고침 `platform.rs`·`features/game_exit.rs`(시험 `stays_closed_while_all_windows_are_hidden`). 최소화 시작은 선택창 미룸·프로필 창은 최소화·종료 중에도 유지·종료 취소는 초안 창 보존 `game_away`·`exit_guard` |
| check-profiles-ui | ✅ | "사용"은 바꾸고 닫음(알릴 내용 있으면 둠)·저장만 하면 안 바꿈, 미저장 입력 보호(Esc·닫기·다른 프로필), 미배정 기록 배정·무시·이동은 원본 재확인 뒤 확인 받고, 다른 프로필에 배정하면 바꾸되 창은 둠, 25개 쪽·최근 감지 내용·순서(끌기·↑↓) `features/profiles` 시험 |
| check-profile-checklist | ✅ | 숙제 조작 시각은 인터넷 보정 시각 `recording.rs`(`internet_time`), 수동 해제는 일지 완료 기록 제거, 다른 PC 수정과 충돌하면 "최신 값 사용·내 입력으로 저장", 응답 유실 편집 확인, N/A 없으면 그 칸 숨김, 프로필 전환 확인 `features/checklist`·`checklist_mutation.rs` |
| check-diary-profiles-ui | ✅ | 사이드바 프로필 배지: 첫 글자가 같으면 ID 순서로 6색을 돌려 구분 `features/profile_badge.rs`, 안내 "사용 중 · 이름 · 서버"·"프로필을 선택해 주세요", 일지 미배정·프로필 지출·정리 잠금 — 일지 시험 |
| check-profile-settings | ✅ | 프로필별 설정 전환 확인(저장 후 전환·저장하지 않고 전환·취소, 전환을 위한 저장은 창을 닫지 않음), 검색·조회 필터만 바꾸면 묻지 않음, 처음 연 설정은 초안이 아님, 서버 없이도 공통 음량 저장 `tw_core::profile_switch`·`features/settings` 시험 |
| check-profile-diary | ✅ | 프로필별 일지 원본 보존·대기 금액 중복 합산 없음·같은 원본 ID 중복 복원 없음·DB 쓰기 실패 땐 ACK 안 함 `tw-store diary`·`diary_*_golden.rs`·`recording_golden.rs` |
| check-profile-backup | — / ✅ | 원본 앱 안의 3.2.2→프로필 이전·스냅샷 규칙이다. TWeak은 TW-Overlay 데이터를 읽기만 하는 가져오기(`tw-import`, 원본 파일을 바꾸지 않음)라 이전 스냅샷 단계가 없다. 데이터 백업에서 기기 ID·로그인 파일을 빼서 다른 PC 복구 때 옮겨 가지 않음 `tw-import data_backup.rs`(`DEVICE_FILES`) |
| check-profile-lifecycle | ✅ | 새 게임 세션은 마지막 프로필에 자동 기록하지 않음(선택 대기), 종료 요약 전에 마지막 완성 줄 반영, 북마크 저장 실패·DB 실패 중에도 감시·기믹 알림 유지, 지운 기록은 재분석이 되살리지 않음 `tw-store profiles/lifecycle.rs`·`service.rs`·`profile_golden.rs`·`live_golden.rs` |
| check-profile-recording | ✅ | 같은 로그 다시 읽어도 중복 없음, 미배정 기록 묶음, 대기 경험치를 선택 직후 분 칸에 몰지 않음, 프로필을 오가도 도전과제 유지, HUD 초기화가 일지·입장료를 바꾸지 않음 `tw-store recording.rs`·`recording_golden.rs`·`hud_golden.rs` |
| check-profile-storage | ✅ | DB 저장 실패 때 설정 되돌림·강제 종료 뒤 복구·같은 원문 재수신 때 다시 띄우지 않음·과거 대기 자동 배정 안 함 `tw-store`(SQLite 트랜잭션 한 곳에 저장, 원본의 JSON+DB 이중 저장 단계는 없음)·`profile_golden.rs` |
| check-profile-durability | ✅ | 기록 먼저·북마크 나중 같은 트랜잭션, 경험치 줄만 읽으면 DB를 쓰지 않음, 정전 뒤 원본 로그에서 다시 기록 `tw-store chatlog/pipeline.rs`·`live_golden.rs` |
| check-profile-upgrade · check-profile-upgrade-335 | — / ✅ | 원본 앱의 v3.2.2·v3.3.5 → 새 버전 제자리 이전 시험이다. TWeak은 TW-Overlay 데이터 폴더를 가져오기(`tw-import`)로 옮기고, 옛 버전 데이터 모양(프로필 없는 일지·계산기 입력 등)은 `tw-import/tests` 가 다룬다. 하나뿐인 프로필은 선택창 없이 자동 선택 — `tw-store profiles` |
| check-profile-sync · -sync-acceptance · -sync-budget · -sync-concurrency · -sync-drive · -sync-live · -sync-model · -sync-scenarios | ✅ (대표 항목 확인) | 첫 연결은 선택 전 전송 안 함·두 PC 교환·잘못된 값만 보류하고 한 번만 안내·충돌은 고를 때까지 보존·서버 대기 시간 준수·종료 때는 이 PC 것만 전송·편집 중엔 받기만 미룸·손상 파일 따로 두기·복원 DB가 새 파일을 덮지 않음·큰 프리셋은 자리 날 때까지 대기 `tw-sync tests/coordinator.rs`(18)·`tw-store tests/sync_golden.rs`·`history_sync.rs`. 실제 Drive 호출 시험은 규칙상 하지 않음 |
| check-profile-sync-ui | ✅ | "동기화 다시 켜기"는 Google 로그인을 다시 하지 않음 `cloud_sync::resume`, "다시 로그인"·"Google 계정으로 연결"·"나중에 설정" `features/settings/cloud.rs`, 계산기 편집 중에도 이 PC 변경은 전송(시험 `open_editors_only_delay_receiving`) |
| check-logger | 🔧 | 로그를 남기지 못해도 기능 호출자에게 오류를 넘기지 않음 → TWeak은 `debug.log` 읽는 스레드가 끝나면 `eprintln!`이 끊긴 파이프에 쓰다 패닉할 수 있었다. 스레드가 끝나면(패닉 포함) 원래 표준 오류로 되돌린 뒤 파이프를 닫게 고침 `debug_log.rs`. 파일 로그 남기기·돌리기는 `tw_core::debug_log` 시험 |
| check-build-dependencies | — | npm 패키지 잠금 파일·구형 API 검사(Electron 빌드 전용). TWeak은 `Cargo.lock`+`--offline` 빌드 |
| check-runtime-compatibility | ✅ | 실제 창 PID 읽기 `tw-win32`, Windows 토큰 암호화(DPAPI) `tw-sync auth.rs`, 화면 안에서 처리한 Esc는 창을 닫지 않음 `widgets/select.rs`(열려 있을 때만 Esc 처리) |
| check-updater-network | ✅ | 받는 동안 잠금·실패하면 잠금 풀고 들어감·미루면 "재시작 및 설치"를 계속 보임(`State::Downloaded` 유지)·미룬 설치는 끝낼 때 설치·시작 실패 뒤에는 설정과 상관없이 새 버전 `updater.rs` 시험 14개 |
| check-renderer-health | — | Electron 렌더러 프로세스 죽음 감지(브라우저 창 전용). TWeak은 한 프로세스 GPUI라 해당 없음 |
| check-audit-regressions | 🔧 | 거래 게시판: 늦은 이전 서버 응답은 버리고, 주기 검색에서 새 글을 찾으면 목록 갱신, 새로고침은 한 번만 조회 `trade_board.rs`. 숙제 복원 집계: 복원 행과 배정 기록·기준값을 겹쳐 세지 않음, 먼저 도달한 시각이 완료 시각 `tw-store history_sync`. 업데이트·종료 전 초안 확인("작성 중인 내용을 버리고 …"), 미루면 잠금 풀기 `exit_guard`·`updater.rs`. 폴링 오류 뒤에도 다음 주기에 게임을 다시 추적 `platform.rs` |
| check-renderer-behavior | 🔧 (화면 모양 항목은 `renderer-parity.md` 창별 비교로 대신함) | 시험 문장을 모두 읽고 대조: 이자벨(대미지)은 켜져 있는 동안 다시 감지돼도 타이머를 새로 시작하지 않음 `tw_core::trackers::buff_timer`, 사이드바·플라이아웃은 왼쪽 단추 클릭만 실행(GPUI `on_click`은 주 단추만), 늦은 이전 응답이 최신 검색·설정·목록을 덮지 않음(채팅 검색·거래·갤러리), 모달을 닫는 Esc가 창까지 닫지 않음, 하나뿐인 캐릭터는 선택 팝업 없음, 로그아웃이면 동기화 아이콘 숨김·재로그인 필요면 보임. 창 제목·카드 배치·글자 크기 같은 모양 항목은 화면 비교 문서에서 창별로 맞춤 |
| check-refactor-regressions | 🔧 (Electron·패키징·IPC 구조 항목은 해당 없음) | 시험 문장을 모두 읽고 대조: 같은 소리 800ms 안 중복 재생 막기·800ms 경계는 허용 `tw_core::sound_queue`, 발굴지 현황판은 입장부터 5분·보상 로그가 만료를 늘리지 않음 `trackers/digsite.rs`, 경험의 정수 경고 110억·210억… 한 번씩 `trackers/essence.rs`, 게임창 따라가기를 끄면 화면 고정 위치 저장·게임 이동에 안 따라감 `overlay.rs`, 작업 표시줄로 TWeak을 고르면 게임을 같이 올리되 최소화한 게임은 복원하지 않음 `tw-win32 focus.rs`, 디스코드 웹훅은 이 PC 설정(동기화 안 함) `tw_core::discord`, Windows 로그오프·종료(`WM_QUERYENDSESSION`·`WM_ENDSESSION`) `tw-win32 events.rs`. 파서·집계 문장(색을 잃은 땅·더블 리워드·마정석 등)은 `tw-core` 파서 골든 시험 |
| check-diary-calendar-behavior | ✅ (앞서 고침) | 한 날짜를 펼치면 같은 주의 날짜·주간 칸을 함께 펼치고 다른 주는 그대로(`renderer-parity.md` '모험일지 달력 더보기 범위'), 같은 경험의 심장은 합치고 룬 경험의 심장은 따로 |

## 큰 스크립트 셋 재대조

| 찾은 차이 | 고친 내용 | 시험 |
|---|---|---|
| 프로필을 바꿔도 거래·갤러리·디스코드 알림 창이 앞 프로필 값을 보임 | 지금 프로필이 바뀌면 다시 읽음 `profile_applied::watch_switch` | 창별 프로필 전환 시험 |
| 거래 서버를 바꿔도 새 글 기준이 앞 서버의 것 | 서버가 바뀌면 기준을 비우고 늦은 응답은 버림 `trade_board::follow_server` | `profile_switch_follows_settings_and_resets_server_cursor` |
| 소리 미리 듣기가 전체 음소거에 막히고, 기다리던 알림이 이어서 울림 | 음소거와 관계없이 울리고 기다리던 소리는 버림 `alert_sound::play_preview` | `preview_ignores_mute_and_drops_waiting` |
| 효과음이 울리던 알림 소리를 끊음 | 효과음은 따로 겹쳐 울림 `tw_win32::play_effect_sound` | `effects_play_beside_alerts` |
| 채팅창에서 고른 탭을 저장하지 않음, 숨긴 탭이 다시 보이면 되돌아감 | 창마다 탭을 저장하고, 쓸 수 없는 탭이면 보이는 탭을 저장 | `filter_change_searches_again_and_tabs_are_saved` |
| 채팅 검색 중 새 채팅이 안 붙음, 표시 조건·날짜가 바뀌면 옛 결과가 남거나 비기만 함 | 맞는 새 채팅을 끝에 붙이고, 조건·날짜가 바뀌면 다시 찾음 | `search_takes_matching_live_chat` 외 |
| 이전 채팅을 읽는 동안 새 채팅이 150개를 넘으면 중간 줄이 빠짐 | 밀려난 줄을 그 창에 남김 | `older_rows_have_no_gap_when_live_history_rolls` |
| 실시간 이력이 모두 숨겨진 탭은 이전 채팅을 스스로 읽지 않음, 빈 안내 문구가 다름 | 비어 있어도 이어 읽고, 숨겨진 것뿐이면 "일치하는 채팅 내역이 없습니다." | `hidden_live_history_still_fills_from_the_log` |
| 큰 로그의 앞쪽 줄이 정리되면 이전 채팅을 읽던 자리가 어긋남 | 정리한 줄 수만큼 자리를 당김 `ChatBoard::shift_lines` | `dropped_log_lines_move_the_cursor` |
| 메모·글자·창 폭이 바뀌면 읽던 줄이 밀림 (채팅창·집중 대화방) | 읽던 줄을 그 자리에 두고, 맨 아래면 따라감 `widgets/scroll_anchor.rs` | `reading_row_stays_in_place` |
| 집중 대화방의 대화가 다른 채팅 150개에 밀려 사라짐 | 방에 보이는 대화 150개를 따로 남김 | `conversation_outlives_shared_history` |

사냥 경험치·논문 코어 계산기는 원본 시험의 입력과 결과 숫자를 그대로 `tw-core` 시험(`same_numbers_as_the_original_screen_check`)에 넣어 같음을 확인했다.
일지의 옛 이름 바꾸기(`셀피나` → `로카고스`)는 해당 없음: TWeak은 프로필 기능(3.3.5)이 있는 DB만 가져오고, 그 DB는 원본이 이미 바꾸었다.
QTE 소리는 원본이 전체 음소거를 따르지 않고 TWeak은 따른다(그대로 둠, `renderer-parity.md`).

## 저장값·나머지 스크립트 재대조

원본이 저장하는 값(설정 키, `localStorage`, DB `app_meta`)을 하나씩 TWeak의 저장·다시 읽기와 맞췄고, 큰 셋을 뺀 스크립트 66개의 시험 문장을 끝까지 읽었다.
창 보안·IPC·npm·패키징처럼 Electron에만 있는 검사는 대상이 아니다. 화면과 소리는 실기로 확인하지 않았다.

| 찾은 차이 | 고친 내용 | 시험 |
|---|---|---|
| DB 정리 표시(`app_meta`)가 있어도 파일을 줄이지 않음 | 다음에 열 때 한 번 VACUUM | `requested_vacuum_runs_once_on_open` |
| 실시간 채팅을 읽을 때마다 디스크 동기화를 기다림 | 읽는 동안만 `synchronous=NORMAL`, 끝나면 FULL | `durability_is_relaxed_only_while_asked` |
| HUD 위치를 끌 때마다 저장하고, 취소하면 편집 중 다른 곳에서 바뀐 자리까지 되돌림 | 저장할 때까지 초안으로만 둠. 저장 실패면 편집 유지와 안내 | `hud_positions_are_edited_from_settings` |
| 접힌 숙제창을 펼치면 화면 아래로 넘침 | 화면 안으로 옮기고 그 자리는 저장하지 않음 | `expanding_stays_inside_the_screen_without_saving` |
| 접힌 동안 설정 공유로 바뀐 창 크기를 옛 크기로 덮음 | 접힌 채 너비를 맞추고 새 높이로 펼침 | `auto_collapse_size_and_open_state` |
| 접힌 숙제창에 크기 조절 손잡이가 보임 | 접힌 동안 숨김 | — |
| 자동 접기 저장이 실패해도 알리지 않음 | "저장하지 못했습니다. 다시 시도해 주세요." | — |
| 과거 로그 복원 중에도 프로필 설정이 저장됨 | 원본의 설정 화면 일곱 곳에서 저장을 막고 안내 `settings_source::page_source` | `opening_right_after_a_profile_switch_settles` |

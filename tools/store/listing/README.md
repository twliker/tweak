# Microsoft Store 등록 자료

Partner Center의 각 칸에 붙여 넣을 글입니다. 앱 이름과 제품 ID는 `../identity.json`, 스크린샷은 `screenshots/`에 있습니다.

## 속성

| 칸 | 값 |
|---|---|
| 범주 | 유틸리티 및 도구 |
| 개인 정보에 액세스하거나 수집·전송하나요 | 예 |
| 개인정보처리방침 URL | `https://twliker.dev/tweak/privacy/` |
| 웹 사이트 | `https://twliker.dev/tweak/` (사이트를 올리기 전인 비공개 시험판에서는 비워 둡니다) |
| 지원 연락처 | `https://forms.gle/n5u4shgfF6unQR8N6` |
| 가격 | 무료, 앱 내 구매 없음 |
| 언어 | 한국어 |

## 짧은 설명

테일즈위버 채팅 로그를 읽어 경험치, 숙제, 득템, 버프 시간을 기록하고 게임 화면 위에 보여 주는 무료 비공식 도구입니다.

## 설명

TWeak(트윅)은 테일즈위버를 하면서 쓰는 비공식 Windows 도우미입니다. 게임이 저장하는 채팅 로그를 읽어 경험치, 버프, 숙제, 모험 일지를 정리하고 게임 화면 위에 보여 줍니다. TW-Overlay를 새로 만든 앱이며, 쓰던 기록과 설정을 그대로 옮길 수 있습니다.

■ 플레이 기록
• 번 시드, 얻은 아이템, 끝낸 숙제가 모험 일지 달력에 쌓입니다.
• 던전을 클리어하면 숙제가 저절로 체크되고, 매일·매주 자동으로 초기화됩니다.
• 캐릭터마다 프로필을 만들어 숙제와 설정을 따로 관리합니다.

■ 게임 위에 보여 주는 정보
• 경험치, 버프 남은 시간, 오늘의 요약, 메모, 채팅을 원하는 자리에 띄웁니다.
• 필드보스가 나타나기 전에 소리와 화면으로 알려 줍니다.

■ 계산기와 사전
• 계수와 명중, 진화 재료 비용, 강화 기댓값, 사냥 경험치를 계산합니다.
• 장비 능력치를 찾아 비교합니다.

■ 채팅과 거래
• 채팅을 채널별로 나눠 보고, 지나간 외치기를 24시간까지 검색합니다.
• 거래 게시판에 찾는 글이 올라오면 알려 줍니다.

■ 쓰기 전에 알아 두세요
• 테일즈위버의 채팅 로그 설정을 켜야 자동으로 기록합니다.
• 켤 때 Windows가 관리자 권한을 묻습니다. 테일즈위버가 관리자 권한으로 실행되어서, 게임 위에 창을 올바른 순서로 띄우려면 같은 권한이 필요합니다.
• 게임 파일과 게임 메모리를 바꾸지 않습니다.
• 기록은 사용자 PC에 저장합니다. 앱을 제거하면 기록도 함께 지워지니, 제거하기 전에 환경 설정 › 데이터에서 백업하세요.
• 이름을 알 수 없는 사용 통계를 Google Analytics로 보냅니다. 환경 설정 › 앱에서 끌 수 있습니다.

TWeak은 넥슨과 무관한 비공식 팬 제작 도구입니다. TWeak 사용에 따른 책임은 사용자 본인에게 있으며, 사용 중 발생한 어떠한 문제에 대해서도 제작자는 책임을 지지 않습니다.

## 이 버전의 새로운 기능

TW-Overlay를 새로 만든 TWeak의 첫 버전입니다. 켜지는 시간과 메모리 사용이 크게 줄었습니다. TW-Overlay의 프로필, 숙제, 모험 일지, 설정을 가져올 수 있습니다.

## 제품 기능 (한 줄씩 추가)

- 채팅 로그로 경험치와 득템 자동 기록
- 숙제 자동 체크와 매일·매주 초기화
- 날짜별 모험 일지
- 게임 위에 띄우는 경험치·버프·채팅·메모
- 필드보스와 버프 종료 알림
- 계수·진화·강화·사냥 경험치 계산기
- 장비 사전
- 외치기 검색과 거래 게시판 알림
- TW-Overlay 기록과 설정 가져오기

## 검색어 (한 줄씩 추가)

- 트윅
- TWeak
- TW-Overlay
- 오버레이
- 숙제 체크리스트
- 경험치 측정
- 버프 타이머

## 스크린샷 설명

| 파일 | 설명 |
|---|---|
| 1-hud.png | 채팅, 오늘의 요약, 경험치를 게임 위에 표시 |
| 2-diary.png | 날짜별로 쌓이는 모험 일지 |
| 3-homework.png | 숙제 체크리스트와 프로필 |
| 4-alerts.png | 필드보스와 버프 알림 설정 |
| 5-coefficient.png | 계수와 명중 계산기 |
| 6-equipment.png | 장비 사전 |
| 7-calculators.png | 강화 기댓값과 사냥 경험치 계산기 |
| 8-shout.png | 지나간 외치기 검색 |

## Microsoft Store 로고

`logos/`의 두 장을 올립니다(`make_logos.py`가 만듭니다). 300×300, 150×150, 71×71 칸은 비워 둡니다. 비워 두면 패키지 안의 아이콘을 씁니다.

| 칸 | 파일 |
|---|---|
| 9:16 포스터 아트 | poster-720x1080.png |
| 1:1 박스 아트 | box-1080x1080.png |

## 제한된 기능을 쓰는 이유

제출할 때 `runFullTrust`와 `allowElevation`의 이유를 각각 묻습니다. 영어로 붙여 넣습니다.

### runFullTrust

> TWeak is a native Win32 desktop application written in Rust. It reads the chat log files that the game TalesWeaver writes to its own install folder, follows the position of the game window, shows overlay windows above it and registers global hotkeys. These Win32 features are not available to a sandboxed app.

### allowElevation

> TalesWeaver always runs elevated (as administrator). Windows does not let a non-elevated process place its windows directly behind an elevated window: SetWindowPos fails with access denied. TWeak's overlays must stay above the game but below any other window the user brings to the front, so TWeak has to run at the same integrity level as the game. Without elevation the overlays cover unrelated windows or disappear behind the game.
>
> Elevation is also used by one optional feature, "Fast Ping". It is off by default and changes the Windows TCP acknowledgement settings (TcpAckFrequency, TCPNoDelay) only when the user turns it on. Turning it off removes both values, which returns Windows to its default behavior.
>
> TWeak does not read or modify the game's memory or files, does not install drivers or services, and does not run other programs elevated without the user's action. Our existing Store app TW-Overlay (FilbertLab.TW-Overlay), which TWeak replaces, uses the same capability for the same reason.

## 인증 담당자 참고 사항

> TWeak is an unofficial companion app for the Korean PC game TalesWeaver. The user interface is in Korean. No account is required.
>
> How to test without the game:
> 1. Start TWeak and accept the Windows User Account Control prompt.
> 2. In the setup window choose any server and press "지금 바로 시작하기" (start now). A missing chat log folder is expected when the game is not installed.
> 3. Right-click the TWeak icon in the notification area (system tray) and open any feature, for example the adventure diary, the homework checklist, the coefficient calculator or the settings.
> 4. To quit, right-click the tray icon and choose "TWeak 종료".
>
> The overlay windows only appear while the game window is open, so nothing is drawn on the screen when the game is not running. This is by design.
>
> Optional feature "사기꾼 탐지" (scam detection): only when the user presses the download button, TWeak downloads an open-source AI model from Hugging Face and the open-source llama.cpp runtime from GitHub, and analyses the user's own chat text locally. Nothing is uploaded. The rest of the app works without it.
>
> Updates come only from Microsoft Store in this package.

## 제출 설정

- 패키지: `dist\TWeak-<버전>.msix`. 서명하지 않은 파일을 그대로 올립니다.
- 비공개 시험판: 표시 유형은 **비공개 대상**, 게시 시기는 심사가 끝나는 대로. 공개 대상으로 한 번 내면 비공개로 되돌릴 수 없습니다.
- 공개판의 게시 시기: **수동으로 게시**(지금 게시를 누를 때까지 게시하지 않음). 심사가 끝나도 바로 공개되지 않게 해서 TW-Overlay의 전환 안내와 때를 맞춥니다.
- 연령 등급 질문지에는 앱이 하는 일을 기준으로 답합니다. 사용자끼리 대화하는 기능은 없고, 웹 브라우저 창으로 외부 사이트를 열 수 있습니다.

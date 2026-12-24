# TWeak 사이트

`twliker.dev/tweak/`에 올릴 정적 사이트입니다. 외부 스크립트·글꼴·추적 도구를 쓰지 않습니다.

```powershell
python site/build.py          # site/public 에 만든다
python site/build.py --serve  # http://127.0.0.1:4173/tweak/ 에서 본다
python site/build.py --privacy-only  # 출시 전에 올릴 개인정보처리방침 한 쪽만 만든다
python site/build.py --coming-soon   # Store에 게시하기 전에 올릴 사이트. Store 버튼을 "곧 나옵니다"로 바꾼다
```

- `pages/`: 소개(`index.html`), 옮기기(`move.html`), 개인정보처리방침(`privacy.html`). 첫 줄 주석에 제목과 설명을 적는다.
- `guide/`: 기능별 설명서(Markdown). 파일 하나가 `/guide/<이름>/` 주소 하나가 된다. 순서와 분류는 `build.py`의 `GUIDE`.
- `static/`: 그대로 복사한다. 캡처는 지어낸 데이터로 찍은 TWeak 실제 화면만 쓴다. 실제 닉네임·기록·PC 경로를 넣지 않는다.

## 구조 (2026-12-21 사용자 결정)

| 저장소 | 주소 |
|---|---|
| `twliker.github.io` | `twliker.dev/` 홈과 Google 권한 설명 |
| `tweak` | `twliker.dev/tweak/` 소개, `guide/`, `move/`, `privacy/` |
| `tw-overlay` | `twliker.dev/tw-overlay/` 출시 후 3개월 유지, 그 뒤 비공개 |

디자인은 앱 아이콘에서 가져온 밝은 톤(하늘·노랑·잎사귀)입니다. 어두운 앱 화면이 하늘 위에 떠 보이게 합니다.

## 올리기 전에

- [ ] Microsoft Store에 TWeak 1.0 게시(다운로드 버튼이 Store 페이지를 연다)
- [ ] 게시한 뒤에는 `--coming-soon` 없이 다시 만들어 올린다. 그래야 Store 버튼과 검색 노출이 살아난다
- [ ] `build.py`의 `PRIVACY_DATE`에 시행일 넣기
- [ ] 올리는 것은 `site/public`의 내용뿐이다. 소스를 공개할지는 따로 정한다.

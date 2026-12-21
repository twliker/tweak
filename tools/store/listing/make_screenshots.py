"""Store 등록용 스크린샷(1920×1080 PNG)을 만든다. 앱 화면은 사이트에 쓰는 시험 데이터 캡처(`site/static/img`)다.

쓰는 법: python -X utf8 tools/store/listing/make_screenshots.py  (Microsoft Edge 필요)
"""

import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
IMG = HERE.parents[2] / "site" / "static" / "img"
OUT = HERE / "screenshots"
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"

# 파일 이름, 제목, 설명, [(그림, 너비)]
SHOTS = [
    ("1-hud", "게임 화면 위에서 바로 확인", "채팅, 오늘 번 시드, 경험치를 게임 위에 띄웁니다.",
     [("hud-chat", 860), ("hud-today", 400), ("hud-xp", 260)]),
    ("2-diary", "하루 기록이 저절로 쌓이는 모험 일지", "번 시드와 끝낸 숙제를 날짜별로 봅니다.", [("diary", 1260)]),
    ("3-homework", "던전을 돌면 숙제가 저절로 체크", "캐릭터마다 프로필을 나눠 따로 관리합니다.",
     [("checklist", 465), ("profiles", 900)]),
    ("4-alerts", "보스와 버프를 놓치지 않게", "알림 시점과 소리를 하나씩 고릅니다.", [("boss", 480), ("buff-timer", 860)]),
    ("5-coefficient", "내 장비의 계수와 명중 계산", "콘텐츠별로 얼마나 모자란지 보여 줍니다.", [("coefficient", 1360)]),
    ("6-equipment", "장비를 찾아 비교하는 장비 사전", "고른 장비는 계수 계산기로 바로 보냅니다.", [("equipment", 1150)]),
    ("7-calculators", "강화와 사냥도 미리 계산", "목표까지 드는 횟수와 시간당 경험치를 확인합니다.",
     [("enhance", 880), ("hunting-exp", 880)]),
    ("8-shout", "지나간 외치기도 다시 검색", "거래 글과 채팅을 놓쳐도 다시 찾을 수 있습니다.", [("shout", 620), ("hud-chat", 860)]),
]

PAGE = """<!doctype html><meta charset="utf-8"><style>
* {{ box-sizing: border-box; margin: 0; }}
body {{ width: 1920px; height: 1080px; overflow: hidden; padding: 56px 80px 0; color: #12304a; word-break: keep-all;
  background: linear-gradient(#9edbf5, #e8f7fc 75%); font-family: "Noto Sans KR", "Malgun Gothic", sans-serif; }}
h1 {{ font-size: 62px; font-weight: 900; letter-spacing: -.045em; line-height: 1.2; }}
p {{ font-size: 28px; margin-top: 6px; color: #2b4a61; }}
div {{ display: flex; gap: 40px; align-items: center; justify-content: center; height: 836px; margin-top: 18px; }}
img {{ display: block; max-height: 836px; min-width: 0; object-fit: contain; }}
</style><h1>{title}</h1><p>{text}</p><div>{images}</div>"""


def shoot(shot: tuple, temp: Path) -> str:
    name, title, text, images = shot
    tags = "".join(f'<img src="{(IMG / f"{i}.webp").as_uri()}" width="{w}">' for i, w in images)
    page = temp / f"{name}.html"
    page.write_text(PAGE.format(title=title, text=text, images=tags), "utf-8")
    out = OUT / f"{name}.png"
    out.unlink(missing_ok=True)
    # Edge가 파일을 쓰기 전에 끝나거나 아무것도 찍지 않을 때가 있어 다시 해 본다.
    for attempt in range(4):
        subprocess.run(
            [EDGE, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
             f"--user-data-dir={temp / f'{name}-{attempt}'}", "--window-size=1920,1080", f"--screenshot={out}",
             page.as_uri()],
            check=True, capture_output=True, timeout=50,
        )
        for _ in range(20):
            if out.is_file() and out.stat().st_size:
                break
            time.sleep(0.1)
        else:
            continue
        break
    else:
        raise SystemExit(f"{name}을 찍지 못했습니다.")
    return f"{out.name} {out.stat().st_size // 1024}KB"


def main() -> None:
    OUT.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t, ThreadPoolExecutor(3) as pool:
        for line in pool.map(lambda s: shoot(s, Path(t)), SHOTS):
            print(line)


if __name__ == "__main__":
    main()

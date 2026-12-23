"""Store 등록용 로고(9:16 포스터 720×1080, 1:1 박스 1080×1080, 앱 타일 아이콘 300·150·71 PNG)를 만든다.

쓰는 법: python -X utf8 tools/store/listing/make_logos.py  (Microsoft Edge와 Pillow 필요)

아이콘 원본이 256px뿐이라 더 큰 크기(1440×2160, 2160×2160)로는 만들지 않는다. 흐려진다.
"""

import subprocess
import tempfile
import time
from pathlib import Path

from PIL import Image

from make_screenshots import EDGE, HERE, IMG

OUT = HERE / "logos"
ICON = HERE.parents[2] / "crates" / "tw-app" / "assets" / "icon.png"

STYLE = """<!doctype html><meta charset="utf-8"><style>
* { box-sizing: border-box; margin: 0; }
body { overflow: hidden; color: #12304a; text-align: center; word-break: keep-all;
  background: linear-gradient(#9edbf5, #e8f7fc 860px) no-repeat #e8f7fc; font-family: "Noto Sans KR", "Malgun Gothic", sans-serif; }
h1 { font-weight: 900; letter-spacing: -.015em; line-height: 1; }
p { color: #2b4a61; font-weight: 500; }
img { display: block; margin: 0 auto; }
.icon { filter: drop-shadow(0 14px 28px rgb(18 48 74 / .22)); }
</style>"""

LOGOS = [
    ("poster-720x1080", (720, 1080), """<img class="icon" src="{icon}" width="380" style="margin-top:84px">
<h1 style="font-size:138px;margin-top:44px">TWeak</h1>
<p style="font-size:35px;margin-top:22px">테일즈위버 채팅 로그 도우미</p>
<img src="{diary}" width="1000" style="margin:56px 0 0 52px;max-width:none">"""),
    ("box-1080x1080", (1080, 1080), """<img class="icon" src="{icon}" width="540" style="margin-top:130px">
<h1 style="font-size:200px;margin-top:66px">TWeak</h1>"""),
]


def main() -> None:
    OUT.mkdir(exist_ok=True)
    icon = Image.open(ICON).convert("RGBA")
    for side in (300, 150, 71):
        icon.resize((side, side), Image.LANCZOS).save(OUT / f"tile-{side}x{side}.png", optimize=True)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        for name, (w, h), body in LOGOS:
            page = Path(temp) / f"{name}.html"
            body = body.replace("{icon}", ICON.as_uri()).replace("{diary}", (IMG / "diary.webp").as_uri())
            page.write_text(STYLE + body, "utf-8")
            shot = Path(temp) / f"{name}.png"
            # 창이 화면보다 낮아져 아래가 잘리지 않게 넉넉히 찍고 자른다.
            for attempt in range(4):
                subprocess.run(
                    [EDGE, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
                     f"--user-data-dir={Path(temp) / f'{name}-{attempt}'}", f"--window-size={w},{h + 200}",
                     f"--screenshot={shot}", page.as_uri()],
                    check=True, capture_output=True, timeout=50,
                )
                for _ in range(20):
                    if shot.is_file() and shot.stat().st_size:
                        break
                    time.sleep(0.1)
                else:
                    continue
                break
            image = Image.open(shot).convert("RGB").crop((0, 0, w, h))
            image.save(OUT / f"{name}.png", optimize=True)
            print(name, image.size)


if __name__ == "__main__":
    main()

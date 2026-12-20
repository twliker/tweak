"""TWeak 아이콘(`crates/tw-app/assets/icon.png`)으로 실행 파일·설치 파일 아이콘(`icon.ico`)을 만든다.

쓰는 법: python tools/installer/make_icon.py  (Pillow 필요)
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "crates" / "tw-app" / "assets" / "icon.png"
OUT = ROOT / "crates" / "tw-app" / "assets" / "icon.ico"
SIZES = [(16, 16), (20, 20), (24, 24), (32, 32), (40, 40), (48, 48), (64, 64), (128, 128), (256, 256)]


def main() -> None:
    image = Image.open(SRC).convert("RGBA")
    image.save(OUT, format="ICO", sizes=SIZES)
    print(f"{OUT} ({OUT.stat().st_size} bytes)")


if __name__ == "__main__":
    main()

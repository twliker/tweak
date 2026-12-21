"""TWeak 아이콘(`crates/tw-app/assets/icon.png`)으로 Store 패키지의 타일 그림(`tools/store/tiles`)을 만든다.

쓰는 법: python -X utf8 tools/store/make_tiles.py  (Pillow 필요)
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "crates" / "tw-app" / "assets" / "icon.png"
OUT = ROOT / "tools" / "store" / "tiles"


def tile(icon: Image.Image, size: tuple[int, int], part: float) -> Image.Image:
    """투명한 바탕 가운데에 아이콘을 짧은 변의 `part`만큼 넣는다."""
    side = round(min(size) * part)
    canvas = Image.new("RGBA", size, (0, 0, 0, 0))
    canvas.alpha_composite(
        icon.resize((side, side), Image.LANCZOS),
        ((size[0] - side) // 2, (size[1] - side) // 2),
    )
    return canvas


def main() -> None:
    icon = Image.open(SRC).convert("RGBA")
    OUT.mkdir(exist_ok=True)
    for name, size, part in [
        ("StoreLogo", (50, 50), 1.0),
        ("Square44x44Logo", (44, 44), 1.0),
        ("Square150x150Logo", (150, 150), 0.72),
        ("Wide310x150Logo", (310, 150), 0.72),
    ]:
        for scale in (100, 200):
            big = (size[0] * scale // 100, size[1] * scale // 100)
            tile(icon, big, part).save(OUT / f"{name}.scale-{scale}.png", optimize=True)
    # 작업 표시줄·시작 메뉴 목록: 바탕판 없이 아이콘만 보이게 한다.
    for side in (16, 24, 32, 48, 256):
        for form in ("unplated", "lightunplated"):
            tile(icon, (side, side), 1.0).save(
                OUT / f"Square44x44Logo.targetsize-{side}_altform-{form}.png", optimize=True
            )
    print(f"{OUT}: {len(list(OUT.glob('*.png')))}개")


if __name__ == "__main__":
    main()

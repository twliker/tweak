"""TWeak 사이트를 만든다. 외부 패키지 없이 pages/*.html과 guide/*.md를 공통 틀에 넣어 public/에 쓴다."""
import html
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).parent
OUT = ROOT / "public"
SITE = "https://twliker.dev/tweak/"
STORE = "https://apps.microsoft.com/detail/9NMJLL75HPLQ"
# 비어 있으면 "TWeak 1.0 출시일"로 보인다. 올리기 전에 "2027년 1월 5일"처럼 넣는다.
PRIVACY_DATE = "2026년 12월 23일"

# (분류, [(파일 이름, 메뉴 이름)])
GUIDE = [
    ("시작하기", [("quickstart", "빠른 시작"), ("profiles", "프로필"), ("shortcuts", "단축키"), ("settings", "환경 설정")]),
    ("플레이 기록", [("contents-checker", "숙제 체크리스트"), ("diary", "모험 일지"), ("experience-hud", "경험치 HUD"),
                ("stopwatch", "시간 측정과 던전 기록"), ("hud", "HUD와 메모")]),
    ("채팅과 거래", [("chat-overlay", "채팅 오버레이"), ("focused-chat", "집중 대화방"), ("shout-history", "외치기 히스토리"),
                ("trade", "거래 게시판"), ("gallery", "갤러리 모니터"), ("scam-detector", "사칭과 사기 경고")]),
    ("알림", [("boss-settings", "필드보스 알림"), ("intelligent-buff-timer", "버프 타이머"),
            ("gimmick-alerts", "보스와 콘텐츠 도우미"), ("word-alarm", "지정 단어 알림"),
            ("custom-alert", "커스텀 알림"), ("discord-alarm", "디스코드 알림")]),
    ("계산기", [("coefficient-calculator", "계수 및 명중"), ("buffs", "버프 백과"), ("evolution-calculator", "진화 재료 비용"),
             ("hunting-exp-calculator", "사냥 경험치"), ("equipment-simulator", "강화·인챈트 기댓값"),
             ("relic-calculator", "렐릭 강화"), ("thesis-core-calculator", "테시스 코어"),
             ("magic-stone-calculator", "마정석"), ("eta-calculator", "에타 재료"), ("redistribution", "재분배"),
             ("siena-aura", "시에나의 기운")]),
    ("정보와 도구", [("equipment-dic", "장비 사전"), ("abbreviation", "약어 사전"), ("eta-ranking", "에타 랭킹"),
                ("hunting-path-simulator", "사냥터 동선"), ("lumina", "루미나의 회랑"),
                ("web-browser", "웹 브라우저"), ("mini-games", "제복 색상과 미니게임")]),
    ("데이터", [("google-drive-sync", "Google Drive 동기화"), ("backup", "백업과 과거 기록 복원")]),
]

INLINE = [
    (re.compile(r"!\[([^\]]*)\]\(([^)]+)\)"), r'<img src="\2" alt="\1" loading="lazy">'),
    (re.compile(r"\[([^\]]+)\]\(([^)]+)\)"), r'<a href="\2">\1</a>'),
    (re.compile(r"\*\*(.+?)\*\*"), r"<strong>\1</strong>"),
    (re.compile(r"`([^`]+)`"), r"<kbd>\1</kbd>"),
]


def inline(text):
    text = html.escape(text, quote=False)
    for pattern, to in INLINE:
        text = pattern.sub(to, text)
    return text


def slug(text):
    return re.sub(r"[^\w가-힣]+", "-", text).strip("-").lower()


def markdown(source):
    """설명서에 쓰는 만큼만: 제목, 문단, 목록(한 단계), 표, 인용, 그림. 돌려주는 값은 (본문, 소제목 목록)."""
    out, heads, lines, i = [], [], source.split("\n"), 0
    while i < len(lines):
        line = lines[i].rstrip()
        if not line:
            i += 1
        elif line.startswith(":::warning "):  # 눈에 띄는 안내 상자. ":::"로 닫는다
            text, end = line.removeprefix(":::warning "), i + 1
            while lines[end].strip() != ":::":
                end += 1
            heads.append((slug(text), text))
            out.append(f'<section class="warning" aria-labelledby="{slug(text)}"><h2 id="{slug(text)}">{inline(text)}</h2>'
                       + markdown("\n".join(lines[i + 1:end]))[0] + "</section>")
            i = end + 1
        elif m := re.match(r"(#{1,4}) (.+)", line):
            level, text = len(m[1]), m[2]
            if level == 2:
                heads.append((slug(text), text))
            out.append(f'<h{level} id="{slug(text)}">{inline(text)}</h{level}>')
            i += 1
        elif re.match(r"(-|\d+\.) ", line):
            tag = "ul" if line[0] == "-" else "ol"
            items = []
            while i < len(lines) and (lines[i].startswith("  ") or re.match(r"(-|\d+\.) ", lines[i])):
                if m := re.match(r"(?:-|\d+\.) (.+)", lines[i]):
                    items.append(m[1])
                else:
                    items[-1] += " " + lines[i].strip()
                i += 1
            out.append(f"<{tag}>" + "".join(f"<li>{inline(t)}</li>" for t in items) + f"</{tag}>")
        elif line.startswith("|"):
            rows = []
            while i < len(lines) and lines[i].startswith("|"):
                rows.append([c.strip() for c in lines[i].strip().strip("|").split("|")])
                i += 1
            head, body = rows[0], rows[2:]
            out.append('<div class="table"><table><thead><tr>' + "".join(f"<th>{inline(c)}</th>" for c in head)
                       + "</tr></thead><tbody>"
                       + "".join("<tr>" + "".join(f"<td>{inline(c)}</td>" for c in r) + "</tr>" for r in body)
                       + "</tbody></table></div>")
        elif line.startswith(">"):
            quote = []
            while i < len(lines) and lines[i].startswith(">"):
                quote.append(lines[i][1:].strip())
                i += 1
            out.append(f'<p class="note">{inline(" ".join(quote))}</p>')
        elif m := re.fullmatch(r"!\[([^\]]*)\]\(([^)]+)\)", line):
            out.append(f'<figure>{inline(line)}<figcaption>{html.escape(m[1])}</figcaption></figure>')
            i += 1
        else:
            text = [line]
            i += 1
            while i < len(lines) and lines[i].strip() and not re.match(r"[#>|]|(-|\d+\.) |!\[", lines[i]):
                text.append(lines[i].strip())
                i += 1
            out.append(f"<p>{inline(' '.join(text))}</p>")
    return "\n".join(out), heads


def layout(title, description, body, path, extra_class=""):
    """path: 사이트 뿌리에서 본 폴더 주소("", "move/", "guide/quickstart/")"""
    up = "../" * path.count("/") or "./"
    current = lambda p: ' aria-current="page"' if path.startswith(p) else ""
    page = f"""<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title)}</title>
<meta name="description" content="{html.escape(description)}">
<link rel="canonical" href="{SITE}{path}">
<meta property="og:type" content="website">
<meta property="og:locale" content="ko_KR">
<meta property="og:title" content="{html.escape(title)}">
<meta property="og:description" content="{html.escape(description)}">
<meta property="og:url" content="{SITE}{path}">
<meta property="og:image" content="{SITE}img/icon.png">
<meta name="theme-color" content="#9edbf5">
<link rel="icon" type="image/png" href="{up}img/icon.png">
<link rel="stylesheet" href="{up}site.css">
</head>
<body class="{extra_class}">
<a class="skip" href="#main">본문으로 건너뛰기</a>
<header class="top">
  <a class="brand" href="{up}"><img src="{up}img/icon.png" alt="" width="36" height="36">TWeak</a>
  <nav aria-label="주 메뉴">
    <a href="{up}guide/quickstart/"{current("guide/")}>사용 가이드</a>
    <a href="{up}move/"{current("move/")}>TW-Overlay에서 옮기기</a>
    <a href="{up}privacy/"{current("privacy/")}>개인정보처리방침</a>
  </nav>
</header>
<main id="main">
{body}
</main>
<footer class="bottom">
  <p>TWeak은 넥슨과 관계없는 비공식 팬 제작 도구입니다. 테일즈위버의 저작권은 ㈜넥슨코리아에 있습니다.<br>
  TWeak 사용에 따른 책임은 사용자 본인에게 있으며, 사용 중 발생한 어떠한 문제에 대해서도 제작자는 책임을 지지 않습니다. <a href="{up}guide/quickstart/#사용하기-전에-꼭-읽어-주세요">자세히</a></p>
  <p><a href="https://twliker.dev/">twliker.dev</a> <a href="{up}privacy/">개인정보처리방침</a>
  <a href="https://forms.gle/n5u4shgfF6unQR8N6">버그 제보와 건의</a> <a href="https://github.com/twliker/tweak">GitHub</a></p>
</footer>
</body>
</html>
"""
    page = page.replace("{{up}}", up).replace("{{store}}", STORE)
    page = page.replace("{{privacy_date}}", PRIVACY_DATE or "TWeak 1.0 출시일")
    target = OUT / path / "index.html"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(page, encoding="utf-8", newline="\n")


def build():
    if OUT.exists():
        shutil.rmtree(OUT)
    shutil.copytree(ROOT / "static", OUT)
    pages = []
    for file in sorted((ROOT / "pages").glob("*.html")):
        first, body = file.read_text(encoding="utf-8").split("\n", 1)
        title, description = re.fullmatch(r"<!-- (.+?) \| (.+) -->", first).groups()
        path = "" if file.stem == "index" else f"{file.stem}/"
        layout(title, description, body, path, "home" if not path else "doc")
        pages.append(path)
    order = [(name, label) for _, docs in GUIDE for name, label in docs]
    index = []
    for n, (name, label) in enumerate(order):
        body, heads = markdown((ROOT / "guide" / f"{name}.md").read_text(encoding="utf-8"))
        index.append([name, label, html.unescape(re.sub(r"\s+", " ", re.sub(r"<[^>]+>", " ", body))).strip()])
        body = body.replace('src="img/', 'src="{{up}}img/')
        menu = "".join(
            f"<h2>{group}</h2><ul>" + "".join(
                f'<li><a href="{{{{up}}}}guide/{d}/"{" aria-current=page" if d == name else ""}>{t}</a></li>' for d, t in docs) + "</ul>"
            for group, docs in GUIDE)
        toc = "".join(f'<li><a href="#{s}">{html.escape(t)}</a></li>' for s, t in heads)
        nextdoc = f'<p class="next">다음: <a href="{{{{up}}}}guide/{order[n + 1][0]}/">{order[n + 1][1]}</a></p>' if n + 1 < len(order) else ""
        first = re.search(r"<p>(.+?)</p>", re.sub(r'(?s)<section class="warning".*?</section>', "", body))
        layout(f"{label} - TWeak 사용 가이드", re.sub(r"<[^>]+>", "", first[1])[:120] if first else label,
               f'<div class="guide"><details class="menu" open><summary>가이드 메뉴</summary><label class="find">가이드 검색<input type="search" id="find" autocomplete="off"></label><ul id="found" aria-live="polite" hidden></ul><nav aria-label="가이드">{menu}</nav></details>'
               f'<article class="prose">{body}{nextdoc}</article><aside><h2>이 페이지에서</h2><ul>{toc}</ul></aside></div>'
               '<script src="../search-index.js"></script><script src="../../search.js"></script>',
               f"guide/{name}/", "doc")
        pages.append(f"guide/{name}/")
    (OUT / "guide" / "search-index.js").write_text("const DOCS=" + json.dumps(index, ensure_ascii=False) + ";\n", encoding="utf-8", newline="\n")
    # /guide/ 는 빠른 시작으로 보낸다
    (OUT / "guide" / "index.html").write_text(
        '<!DOCTYPE html><meta charset="utf-8"><title>TWeak 사용 가이드</title><meta http-equiv="refresh" content="0;url=quickstart/">'
        '<a href="quickstart/">빠른 시작으로 이동</a>\n', encoding="utf-8", newline="\n")
    (OUT / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
        + "".join(f"<url><loc>{SITE}{p}</loc></url>\n" for p in pages) + "</urlset>\n", encoding="utf-8", newline="\n")
    check()
    print(f"{len(pages)}쪽을 {OUT}에 만들었습니다.")


def check():
    """안쪽 링크·그림이 모두 있는지 본다."""
    missing = []
    for file in OUT.rglob("*.html"):
        for url in re.findall(r'(?:href|src)="?([^"\s>]+)', file.read_text(encoding="utf-8")):
            if re.match(r"https?:|#|mailto:|data:", url):
                continue
            target = (file.parent / url.split("#")[0]).resolve()
            if target.is_dir():
                target /= "index.html"
            if not target.is_file():
                missing.append(f"{file.relative_to(OUT)}: {url}")
    if missing:
        sys.exit("없는 링크:\n" + "\n".join(missing))


def privacy_only():
    """출시 전에 먼저 올리는 개인정보처리방침 한 쪽(Store 심사용). 아직 없는 쪽으로 가는 링크를 빼고 검색에 나오지 않게 한다."""
    layout_html = (OUT / "privacy" / "index.html").read_text(encoding="utf-8")
    for pattern, to in [
        (r'(?s)\n  <nav aria-label="주 메뉴">.*?</nav>', ""),
        (r'<a class="brand" href="\.\./">(.*?)</a>', r'<span class="brand">\1</span>'),
        (r' <a href="\.\./guide/quickstart/[^"]*">자세히</a>', ""),
        (r'(<meta name="theme-color")', r'<meta name="robots" content="noindex">\n\1'),
    ]:
        layout_html, n = re.subn(pattern, to, layout_html)
        assert n == 1, pattern
    shutil.rmtree(OUT)
    (OUT / "privacy").mkdir(parents=True)
    (OUT / "img").mkdir()
    (OUT / "privacy" / "index.html").write_text(layout_html, encoding="utf-8", newline="\n")
    shutil.copy(ROOT / "static" / "img" / "icon.png", OUT / "img" / "icon.png")
    shutil.copy(ROOT / "static" / "site.css", OUT / "site.css")
    check()
    print("개인정보처리방침 한 쪽만 남겼습니다.")


def coming_soon():
    """Store에 게시하기 전에 올리는 사이트. 아직 열리지 않는 Store 링크를 글로 바꾸고 검색에 나오지 않게 한다."""
    buttons = links = 0
    for file in OUT.rglob("*.html"):
        page = file.read_text(encoding="utf-8")
        page, n = re.subn(rf'<a class="jelly" href="{re.escape(STORE)}">.*?</a>',
                          '<span class="jelly soon">곧 Microsoft Store에 나옵니다</span>', page)
        buttons += n
        page, n = re.subn(rf'<a href="{re.escape(STORE)}">(.*?)</a>', r"\1", page)
        links += n
        assert STORE not in page, file
        page = page.replace('<meta name="theme-color"', '<meta name="robots" content="noindex">\n<meta name="theme-color"')
        # 첫 화면은 버튼이 알려 주고, 개인정보처리방침은 이미 시행 중이다
        if file.parent not in (OUT, OUT / "privacy"):
            page = page.replace('<main id="main">', '<main id="main">\n<p class="soon-note">TWeak은 출시를 준비하고 있습니다. Microsoft Store에 나오면 받을 수 있습니다.</p>')
        file.write_text(page, encoding="utf-8", newline="\n")
    assert buttons and links
    (OUT / "sitemap.xml").unlink()
    check()
    print("게시 전에 올릴 사이트로 바꿨습니다.")


def serve():
    from functools import partial
    from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

    class Handler(SimpleHTTPRequestHandler):
        def translate_path(self, path):
            return super().translate_path(path.removeprefix("/tweak"))

    print("http://127.0.0.1:4173/tweak/")
    ThreadingHTTPServer(("127.0.0.1", 4173), partial(Handler, directory=OUT)).serve_forever()


if __name__ == "__main__":
    build()
    if "--privacy-only" in sys.argv:
        privacy_only()
    if "--coming-soon" in sys.argv:
        coming_soon()
    if "--serve" in sys.argv:
        serve()

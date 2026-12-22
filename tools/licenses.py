"""설치 파일에 든 오픈소스의 라이선스 고지를 만든다: assets/docs/open-source-licenses.txt

  python -X utf8 tools/licenses.py           다시 만들기 (라이브러리를 더하거나 올린 뒤)
  python -X utf8 tools/licenses.py --check   지금 라이브러리와 맞는지만 확인 (build.ps1이 부른다)

- Windows용 TWeak에 들어가는 라이브러리만 `cargo tree`로 고르고, 글은 각 라이브러리가 배포한 파일을 그대로 쓴다.
- MIT를 고를 수 있으면 MIT로 받는다. 같은 글은 한 번만 싣고 쓰는 라이브러리를 모아 적는다.
- 라이선스 파일을 싣지 않은 라이브러리는 표준 글과 만든이 이름을 적는다. 고를 수 없는 라이선스가 나오면 멈춘다.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets/docs/open-source-licenses.txt"
TARGET = "x86_64-pc-windows-msvc"
RULE = "=" * 78

# 배포할 때 고지(또는 원본 위치 안내)만 하면 되는 라이선스
ACCEPTED = {
    "MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "Zlib", "0BSD", "CC0-1.0",
    "Unlicense", "Unicode-3.0", "BSL-1.0", "ISC", "MPL-2.0", "LLVM-exception",
}
NAME = re.compile(r"(?i)^(un)?licen[sc]e|^copying|^copyright|^notice|-licen[sc]e")
SKIP = re.compile(r"(?i)\.(spdx|rs|html)$")
OTHER_CHOICE = re.compile(r"(?i)apache|^unlicense|zlib|boost|bsl|0bsd|cc0|^copying$")

MIT = """MIT License

Copyright (c) {who}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""

# webview2-com-sys가 정적으로 묶는 Microsoft WebView2 로더 (라이브러리에 글이 들어 있지 않다)
WEBVIEW2 = """Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def cargo(*args):
    r = subprocess.run(["cargo", *args, "--offline", "--locked"], cwd=ROOT, capture_output=True, encoding="utf-8")
    if r.returncode:
        sys.exit(r.stderr.strip())
    return r.stdout


def read(path):
    text = path.read_bytes().decode("utf-8-sig", "replace").replace("\r\n", "\n")
    return "\n".join(line.rstrip() for line in text.split("\n")).strip("\n")


def patched(p):
    """vendor에 두고 고쳐 쓰는 라이브러리"""
    return Path(p["manifest_path"]).is_relative_to(ROOT / "vendor")


def libraries():
    tree = cargo("tree", "-p", "tw-app", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}")
    wanted = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    meta = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))
    found = [p for p in meta["packages"] if (p["source"] or patched(p)) and (p["name"], "v" + p["version"]) in wanted]
    return sorted(found, key=lambda p: (p["name"], p["version"]))


def texts(p, apache):
    """한 라이브러리에 실을 글들"""
    kind = p["license"] or ""
    unknown = set(re.findall(r"[\w.-]+", kind)) - ACCEPTED - {"OR", "AND", "WITH"}
    if not kind or unknown:
        sys.exit(f"{p['name']}: 확인하지 않은 라이선스입니다: {kind or '없음'}")
    folder = Path(p["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and NAME.search(f.name) and not SKIP.search(f.name))
    has_mit = any(re.search(r"(?i)mit", f.name) for f in files)
    if has_mit and "AND" not in kind:
        files = [f for f in files if not OTHER_CHOICE.search(f.name)]
    out = [read(f) for f in files]
    if not out:
        who = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in p["authors"]) or f"the {p['name']} authors"
        out = [MIT.format(who=who) if "MIT" in kind else f"{who}\n\n{apache}"]
    return [t for t in out if t]


def build():
    libs = libraries()
    folder = {p["name"]: Path(p["manifest_path"]).parent for p in libs}
    apache = read(folder["gpui-pre"] / "LICENSE-APACHE")
    groups = {}

    def add(label, text):
        key = re.sub(r"\s+", " ", text)
        groups.setdefault(key, (text, []))[1].append(label)

    for p in libs:
        for text in texts(p, apache):
            add(f"{p['name']} {p['version']}", text)
    add("Inter 글꼴 (TWeak Inter로 고쳐 씀)", read(ROOT / "assets/fonts/Inter-LICENSE.txt"))
    add("Microsoft Edge WebView2 Loader", WEBVIEW2)
    add("Rust 표준 라이브러리", MIT.format(who="The Rust Project Developers"))

    head = [
        "TWeak 오픈소스 라이선스",
        "",
        "TWeak은 아래 오픈소스를 사용합니다. 각 저작권은 만든이에게 있습니다.",
        "앞부분은 목록, 뒷부분은 라이선스 원문입니다.",
        "SQLite는 퍼블릭 도메인입니다 (https://sqlite.org/copyright.html).",
        "MPL-2.0 라이브러리는 고치지 않고 쓰며, 소스는 목록의 주소에서 받을 수 있습니다.",
        "",
        RULE,
        "",
    ]
    for p in libs:
        url = p["repository"] or f"https://crates.io/crates/{p['name']}"
        head.append(f"{p['name']} {p['version']}  ({p['license']})  {url}{'  (고쳐 씀)' if patched(p) else ''}")
    body = []
    for text, users in sorted(groups.values(), key=lambda g: (-len(g[1]), g[1][0])):
        body += ["", RULE, ", ".join(users), RULE, "", text]
    return "\n".join(head + body) + "\n"


def main():
    text = build()
    if "--check" in sys.argv:
        old = OUT.read_bytes().decode("utf-8").replace("\r\n", "\n") if OUT.exists() else ""
        if old.removeprefix("\ufeff") != text:
            sys.exit("오픈소스 라이선스 고지가 지금 라이브러리와 다릅니다. python -X utf8 tools/licenses.py 로 다시 만드세요.")
        print("오픈소스 라이선스 고지: 최신")
        return
    OUT.write_bytes(text.encode("utf-8"))
    print(f"{OUT.relative_to(ROOT)}: {len(text) // 1024}KB")


if __name__ == "__main__":
    main()

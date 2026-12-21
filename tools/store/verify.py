"""Store 패키지(.msix)가 제출할 수 있는 상태인지 본다 (기존 `verify-appx-package.ts`).

쓰는 법: python -X utf8 tools/store/verify.py dist/TWeak-1.0.0.msix 1.0.0
"""

import hashlib
import json
import os
import re
import struct
import sys
import urllib.parse
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
NS = {
    "f": "http://schemas.microsoft.com/appx/manifest/foundation/windows10",
    "uap": "http://schemas.microsoft.com/appx/manifest/uap/windows10",
    "desktop": "http://schemas.microsoft.com/appx/manifest/desktop/windows10",
    "rescap": "http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities",
}


def check(ok: object, message: str) -> None:
    if not ok:
        raise SystemExit(f"Store 패키지 검사 실패: {message}")


def check_exe(data: bytes, name: str, level: str) -> None:
    check(data[:2] == b"MZ", f"{name}이 실행 파일이 아닙니다.")
    pe = struct.unpack_from("<I", data, 60)[0]
    check(struct.unpack_from("<H", data, pe + 24 + 68)[0] == 2, f"{name}을 켜면 콘솔 창이 뜹니다.")
    levels = re.findall(rb'requestedExecutionLevel\s+level="(\w+)"', data)
    check(levels == [level.encode()], f"{name}의 실행 권한이 {level}이 아닙니다: {levels}")
    check(b"VCRUNTIME140" not in data, f"{name}에 Visual C++ 런타임이 따로 필요합니다.")
    user = os.environ.get("USERPROFILE", "")
    check(not user or user.lower().encode() not in data.lower(), f"{name}에 사용자 폴더 경로가 있습니다.")


def main() -> None:
    path, version = Path(sys.argv[1]), sys.argv[2]
    identity = json.loads((ROOT / "tools/store/identity.json").read_text("utf-8"))
    with zipfile.ZipFile(path) as z:
        check(z.testzip() is None, "압축이 깨졌습니다.")
        files = {urllib.parse.unquote(n): n for n in z.namelist()}
        read = lambda name: z.read(files[name])
        root = ET.fromstring(read("AppxManifest.xml"))

        got = root.find("f:Identity", NS).attrib
        for key, want in {
            "Name": identity["name"],
            "Publisher": identity["publisher"],
            "Version": f"{version}.0",
            "ProcessorArchitecture": "x64",
        }.items():
            check(got[key] == want, f"Identity {key}: {got[key]} (바른 값 {want})")
        check(root.findtext("f:Properties/f:DisplayName", None, NS) == identity["displayName"], "앱 이름이 다릅니다.")
        check(
            root.findtext("f:Properties/f:PublisherDisplayName", None, NS) == identity["publisherDisplayName"],
            "게시자 이름이 다릅니다.",
        )
        capabilities = {c.attrib["Name"] for c in root.find("f:Capabilities", NS)}
        check(capabilities == {"runFullTrust", "allowElevation"}, f"권한 선언: {capabilities}")

        app = root.find("f:Applications/f:Application", NS)
        check(app.attrib["Executable"] == "TWeak.exe", "실행 파일이 TWeak.exe가 아닙니다.")
        extension = app.find("f:Extensions/desktop:Extension", NS)
        task = extension.find("desktop:StartupTask", NS)
        source = (ROOT / "crates/tw-app/src/auto_start.rs").read_text("utf-8")
        task_id = re.search(r'STARTUP_TASK_ID: &str = "(\w+)"', source).group(1)
        check(task.attrib["TaskId"] == task_id, "시작 작업 이름이 auto_start.rs와 다릅니다.")
        check(task.attrib["Enabled"] == "false", "자동 실행은 꺼진 채 설치되어야 합니다.")
        check(extension.attrib["Executable"] == "TWeakStartup.exe", "시작 도우미가 아닙니다.")

        check_exe(read("TWeak.exe"), "TWeak.exe", "requireAdministrator")
        check_exe(read("TWeakStartup.exe"), "TWeakStartup.exe", "asInvoker")

        assets = ROOT / "assets"
        want = {f.relative_to(ROOT).as_posix(): f for f in assets.rglob("*") if f.is_file()}
        have = {n for n in files if n.startswith("assets/")}
        check(have == set(want), f"assets가 다릅니다: {sorted(have ^ set(want))[:5]}")
        for name, f in want.items():
            check(read(name) == f.read_bytes(), f"{name} 내용이 다릅니다.")
        check("resources.pri" in files, "타일 그림 색인(resources.pri)이 없습니다.")
        tiles = {f"Tiles/{f.name}" for f in (ROOT / "tools/store/tiles").glob("*.png")}
        check(tiles <= set(files), "타일 그림이 빠졌습니다.")
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    print(f"\nStore 패키지: {path}")
    print(f"  이름    {identity['displayName']} ({identity['name']} {version}.0)")
    print(f"  크기    {path.stat().st_size / 1048576:.1f} MB, assets {len(want)}개")
    print(f"  SHA-256 {digest}")


if __name__ == "__main__":
    main()

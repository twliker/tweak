"""close_app.nsh 시험: 켜져 있는 TWeak을 [확인]으로 끄고 이어 가는지 본다.

    cargo build -p tw-win32 --example quit_listener
    python -X utf8 tools/installer/test_close_app.py <makensis.exe> <quit_listener.exe>

설치하지 않는다. 임시 폴더의 대역 프로그램(quit_listener)을 끄는 작은 설치 파일을 만들고,
화면에 보이지 않는 데스크톱에서 물음 창의 단추를 눌러 본다. Windows 권한을 요청하는 길은 시험하지 않는다.
"""
import ctypes as C
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes as W

u = C.WinDLL("user32", use_last_error=True)
u.CreateDesktopW.restype = W.HANDLE
u.CreateDesktopW.argtypes = [W.LPCWSTR, C.c_void_p, C.c_void_p, W.DWORD, W.DWORD, C.c_void_p]
u.SetThreadDesktop.argtypes = [W.HANDLE]
ENUM = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
u.EnumDesktopWindows.argtypes = [W.HANDLE, ENUM, W.LPARAM]
u.EnumChildWindows.argtypes = [W.HWND, ENUM, W.LPARAM]
u.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]

NAME = "tweak-installer-test"
desk = u.CreateDesktopW(NAME, None, None, 0, 0x10000000, None)
assert desk and u.SetThreadDesktop(desk), C.get_last_error()

NSI = """Unicode true
Name "test"
OutFile "{out}"
RequestExecutionLevel user
AutoCloseWindow true
!define EXE "TWeak.exe"
!include "{nsh}"
Page instfiles
!insertmacro CLOSE_APP "" "설치"
Section
  StrCpy $INSTDIR "{dir}"
  Call CloseApp
  FileOpen $9 "{dir}\\done" w
  FileClose $9
SectionEnd
"""


def text(h):
    b = C.create_unicode_buffer(600)
    u.GetWindowTextW(h, b, 600)
    return b.value


def dialog(pid):
    """설치 파일이 띄운 물음 창과 그 글"""
    found = []

    def each(h, _):
        p, c = W.DWORD(), C.create_unicode_buffer(20)
        u.GetWindowThreadProcessId(h, C.byref(p))
        u.GetClassNameW(h, c, 20)
        if p.value == pid and c.value == "#32770" and u.IsWindowVisible(h):
            parts = []
            u.EnumChildWindows(h, ENUM(lambda k, _: parts.append(text(k)) or True), 0)
            if any("TWeak이" in t for t in parts):
                found.append((h, " | ".join(t for t in parts if t)))
        return True

    u.EnumDesktopWindows(desk, ENUM(each), 0)
    return found[0] if found else None


def wait(f, seconds):
    end = time.time() + seconds
    while time.time() < end:
        r = f()
        if r:
            return r
        time.sleep(0.05)
    return None


def start(*args):
    # subprocess.STARTUPINFO에는 lpDesktop이 없어 직접 만든다.
    class SI(C.Structure):
        _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desktop", W.LPWSTR), ("title", W.LPWSTR)] + [
            (f"d{i}", W.DWORD) for i in range(8)
        ] + [("show", W.WORD), ("r2", W.WORD), ("r3", C.c_void_p)] + [(f"h{i}", W.HANDLE) for i in range(3)]

    class PI(C.Structure):
        _fields_ = [("process", W.HANDLE), ("thread", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]

    s, i = SI(), PI()
    s.cb, s.desktop = C.sizeof(SI), NAME
    line = C.create_unicode_buffer(subprocess.list2cmdline([str(a) for a in args]))
    ok = C.windll.kernel32.CreateProcessW(None, line, None, None, False, 0x08000000, None, None, C.byref(s), C.byref(i))
    assert ok, C.GetLastError()
    return i


def code(i):
    c = W.DWORD()
    C.windll.kernel32.GetExitCodeProcess(W.HANDLE(i.process), C.byref(c))
    return None if c.value == 259 else c.value


def press(h, button):
    u.PostMessageW(h, 0x0111, button, 0)


def main():
    makensis, listener = sys.argv[1], sys.argv[2]
    nsh = pathlib.Path(__file__).with_name("close_app.nsh")
    root = pathlib.Path(tempfile.mkdtemp(prefix="tweak-close-"))
    running = []
    try:
        def case(name, app=True, deaf=False):
            d = root / name
            d.mkdir()
            shutil.copy(listener, d / "TWeak.exe")
            (d / "t.nsi").write_text(NSI.format(out=d / "t.exe", nsh=nsh, dir=d), encoding="utf-8")
            r = subprocess.run([makensis, "/V2", "/INPUTCHARSET", "UTF8", str(d / "t.nsi")], capture_output=True)
            assert r.returncode == 0, r.stdout.decode("utf-8", "replace") + r.stderr.decode("utf-8", "replace")
            a = start(d / "TWeak.exe", *(["--deaf"] if deaf else [])) if app else None
            if a:
                running.append(a)
                time.sleep(0.5)
            i = start(d / "t.exe")
            running.append(i)
            return d / "done", a, i

        done, _, i = case("꺼짐", app=False)
        assert wait(done.exists, 5) and not dialog(i.pid)
        print("꺼져 있으면 묻지 않음: 통과")

        done, a, i = case("확인 Path")
        h, t = wait(lambda: dialog(i.pid), 5)
        print("  물음:", t)
        assert code(a) is None, "묻기 전에는 끄지 않는다"
        press(h, 1)
        assert wait(done.exists, 8), "확인 뒤 이어서 설치한다"
        assert code(a) == 0, "신호를 받고 스스로 끝난다"
        print("[확인]: 스스로 꺼지고 이어서 설치: 통과")

        done, a, i = case("취소")
        h, _ = wait(lambda: dialog(i.pid), 5)
        press(h, 2)
        time.sleep(1.5)
        assert code(a) is None and not done.exists()
        print("[취소]: 끄지 않고 설치하지 않음: 통과")

        done, a, i = case("안꺼짐", deaf=True)
        h, _ = wait(lambda: dialog(i.pid), 5)
        press(h, 1)
        h, t = wait(lambda: (lambda x: x if x and "아직" in x[1] else None)(dialog(i.pid)), 20)
        print("  물음:", t)
        C.windll.kernel32.TerminateProcess(W.HANDLE(a.process), 0)
        press(h, 4)
        assert wait(done.exists, 5)
        print("꺼지지 않으면 다시 묻고 [다시 시도]: 통과")
    finally:
        for p in running:
            if code(p) is None:
                C.windll.kernel32.TerminateProcess(W.HANDLE(p.process), 1)
        time.sleep(0.5)
        shutil.rmtree(root, ignore_errors=True)


main()

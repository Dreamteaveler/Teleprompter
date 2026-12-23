"""Measure the actual Windows GUI process without enabling a WebView2 debugger.

An isolated copy is used for every target. The measured interval runs from
CreateProcess to a visible, titled main window after the first library query.
Only windows and descendants belonging to the process we started are inspected.
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import json
import os
import shutil
import sqlite3
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from build import DEST, environment, inspect_exe


def recording(tmp: Path, name: str, source: Path, seed: Path | None, auto):
    import psutil
    import win32con
    import win32gui
    import win32process

    w = tmp / "window_probe" / name
    w.mkdir(parents=True, exist_ok=True)
    exe = w / "提词器.exe"
    if (
        not exe.exists()
        or hashlib.sha256(exe.read_bytes()).digest()
        != hashlib.sha256(source.read_bytes()).digest()
    ):
        shutil.copyfile(source, exe)
    if seed:
        (w / "data").mkdir(exist_ok=True)
        db = w / "data/library.sqlite3"
        if not db.exists():
            shutil.copyfile(seed, db)
    env = os.environ.copy()
    env.pop("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", None)
    env["TELEPROMPTER_CACHE"] = str(tmp / "window_probe" / "cache" / name)
    t = time.perf_counter()
    child = subprocess.Popen([str(exe)], cwd=w, env=env)
    core = psutil.Process(child.pid)
    seen = set()
    procs = set()
    ids = {child.pid}
    hwnd = None
    first = None
    close = False

    def visible(h, _):
        nonlocal hwnd, first
        pid = win32process.GetWindowThreadProcessId(h)[1]
        if pid not in ids or not win32gui.IsWindowVisible(h):
            return
        try:
            x1, y1, x2, y2 = win32gui.GetWindowRect(h)
        except win32gui.error:
            return
        k = win32gui.GetClassName(h)
        if not (x2 > x1 and y2 > y1) and "Console" not in k:
            return
        title = win32gui.GetWindowText(h)
        seen.add((k, title[:26], x2 - x1, y2 - y1))
        if pid == child.pid and title == "提词器" and k == "Window Class" and not hwnd:
            first = time.perf_counter() - t
            hwnd = h

    try:
        cycles = 0
        while child.poll() is None and time.perf_counter() - t < 28:
            if cycles % 3 == 0:
                for p in core.children(recursive=True):
                    with contextlib.suppress(psutil.Error):
                        ids.add(p.pid)
                        procs.add(p.name())
            win32gui.EnumWindows(visible, None)
            if first and (time.perf_counter() - t) - first > 0.55:
                break
            with contextlib.suppress(subprocess.TimeoutExpired):
                child.wait(timeout=0.02)
            cycles += 1
        if not first:
            raise RuntimeError((child.poll(), seen))
        print("first", name, round(first, 3), seen, procs, flush=True)
        native = auto.ControlFromHandle(hwnd)
        win32gui.PostMessage(hwnd, win32con.WM_CLOSE, 0, 0)
        end = native.ButtonControl(searchDepth=21, Name="退出")
        if end.Exists(6, 0.25):
            end.GetInvokePattern().Invoke()
            with contextlib.suppress(subprocess.TimeoutExpired):
                child.wait(timeout=1.3)
            if child.poll() is None:
                ui = []
                win32gui.EnumChildWindows(
                    hwnd, lambda h, l: ui.append((h, win32gui.GetClassName(h))), None
                )
                # The first accessibility activation can be ignored during initial focus.
                if end.Exists(0.3):
                    for h, k in ui:
                        if k == "Chrome_RenderWidgetHostHWND" and win32gui.IsChild(
                            hwnd, h
                        ):
                            win32gui.PostMessage(
                                h, win32con.WM_KEYDOWN, win32con.VK_RETURN, 0x1C0001
                            )
                            win32gui.PostMessage(
                                h, win32con.WM_KEYUP, win32con.VK_RETURN, 0xC01C0001
                            )
                            break
            del end
            child.wait(timeout=15)
            close = child.returncode == 0
        if not close:
            print(
                "Exit dialog not found",
                [(o.ControlTypeName, o.Name[:30]) for o in native.GetChildren()],
            )
        assert close
        assert not any(
            p.casefold()
            in (
                "cmd.exe",
                "conhost.exe",
                "powershell.exe",
                "pwsh.exe",
                "python.exe",
                "pythonw.exe",
            )
            for p in procs
        )
        assert not any("Console" in v[0] or "Terminal" in v[0] for v in seen)
        assert len([w for w in seen if w[0] == "Window Class"]) == 1
        return {
            "fixture": name,
            "seconds": round(first, 4),
            "windows": sorted(seen),
            "children": sorted(procs),
            "shutdown": close,
        }
    finally:
        if child.poll() is None:
            with contextlib.suppress(subprocess.TimeoutExpired):
                child.wait(timeout=2)
            if child.poll() is None:
                assert str(exe.resolve()) == str(
                    Path(core.exe()).resolve()
                ) and exe.resolve().is_relative_to((tmp / "window_probe").resolve())
                child.terminate()
                child.wait(timeout=4)


def main():
    if not __debug__:
        raise RuntimeError("Run with assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path)
    parser.add_argument("--binary", type=Path, default=DEST)
    parser.add_argument(
        "--library",
        type=Path,
        help="Closed benchmark library from verify_desktop or measure",
    )
    parser.add_argument("--runs", default=4, type=int, choices=range(2, 11))
    args = parser.parse_args()
    src = args.binary.absolute()
    fingerprint = inspect_exe(src)
    scratch = environment(args.scratch)
    tmp = Path(tempfile.mkdtemp(prefix="launch-", dir=scratch))
    if args.library:
        folder = tmp / "seed.sqlite3"
        uri = args.library.absolute().as_uri() + "?mode=ro"
        with (
            contextlib.closing(sqlite3.connect(uri, uri=True)) as srcdb,
            contextlib.closing(sqlite3.connect(folder)) as dstdb,
        ):
            srcdb.backup(dstdb)
    else:
        example = Path(os.environ["CARGO_TARGET_DIR"]) / "release/examples/measure.exe"
        if not example.is_file():
            raise FileNotFoundError(
                "Run tools/build.py --desktop first or supply --library"
            )
        subprocess.run([example, tmp / "seed"], check=True)
        folder = tmp / "seed/library.sqlite3"
    with contextlib.closing(
        sqlite3.connect(folder.as_uri() + "?mode=ro", uri=True)
    ) as db:
        count = db.execute("SELECT count(*) FROM docs WHERE deleted=0").fetchone()[0]
    os.chdir(tmp)
    import uiautomation as auto

    results = []
    print("Startup test directory", tmp, flush=True)
    for iteration in range(args.runs):
        for mode, seed in [("blank", None), ("full", folder)]:
            item = recording(tmp, mode, src, seed, auto)
            item.update(mode=mode, fresh=iteration == 0)
            results.append(item)
            (tmp / "startup.json").write_text(
                json.dumps(
                    {"bin": fingerprint, "count": count, "trials": results},
                    ensure_ascii=False,
                    indent=2,
                ),
                encoding="utf-8",
            )
    for mode in ("blank", "full"):
        times = [k["seconds"] for k in results if k["mode"] == mode]
        print(mode, "fresh", times[0], "median reuse", statistics.median(times[1:]))


if __name__ == "__main__":
    main()

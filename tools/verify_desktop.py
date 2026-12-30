"""Interactive Windows smoke tests for an isolated copy of the release executable.

Run with 'python -X utf8 tools/verify_desktop.py'. Requires pywin32 and
Playwright. The launcher never opens the user's live library. Its local-only
debug interface is enabled on the test process and destroyed on exit.
"""

from __future__ import annotations

import argparse
import contextlib
import ctypes
import itertools
import json
import os
import shutil
import socket
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time
import traceback
import urllib.request
import zipfile
import zlib
from pathlib import Path

import win32api
import win32con
import win32gui
import win32process
from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parents[1]
base: Path
binary: Path
samples: Path


def read(file):
    return Path(file).read_text(encoding="utf-8")


def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def windows(pid):
    ws = []

    def one(hwnd, _):
        if win32process.GetWindowThreadProcessId(hwnd)[1] == pid:
            ws.append(
                (
                    hwnd,
                    win32gui.GetClassName(hwnd),
                    win32gui.GetWindowText(hwnd),
                    bool(win32gui.IsWindowVisible(hwnd)),
                )
            )

    win32gui.EnumWindows(one, None)
    return ws


def snap(page, name):
    page.screenshot(path=str(base / (name + ".png")), scale="css", timeout=12000)


def say(*a):
    print(*a, flush=True)


def start(name, seed=None, executable=None):
    d = base / name
    d.mkdir(exist_ok=True, parents=True)
    exe = d / "提词器.exe"
    src = executable or binary
    if not exe.is_file() or exe.read_bytes() != src.read_bytes():
        shutil.copy2(src, exe)
    env = os.environ.copy()
    n = port()
    env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = (
        f"--remote-debugging-port={n} --remote-debugging-address=127.0.0.1 --disable-background-networking --no-first-run"
    )
    env["TELEPROMPTER_CACHE"] = str(base / "runtime" / name)
    if seed:
        (d / "data").mkdir(exist_ok=True)
        db = d / "data/library.sqlite3"
        if not db.exists():
            shutil.copy2(seed, db)
    t = time.perf_counter()
    proc = subprocess.Popen(
        [str(exe)], cwd=d, env=env, creationflags=subprocess.CREATE_NO_WINDOW
    )
    return proc, n, t


@contextlib.contextmanager
def desktop(name, seed=None, executable=None):
    with sync_playwright() as pw:
        proc, n, t = start(name, seed, executable)
        browser = None
        page = None
        errors = []
        try:
            url = f"http://127.0.0.1:{n}"
            t0 = None
            logs = {}
            pages = []
            # An isolated WebView profile on a busy network drive can take
            # longer than 30 s before CDP listens. Measure startup separately.
            while time.perf_counter() - t < 90 and proc.poll() is None:
                for w in windows(proc.pid):
                    if w[3] and w[1] == "Window Class" and t0 is None:
                        t0 = time.perf_counter() - t
                    logs[w[:3]] = w[3]
                try:
                    with urllib.request.urlopen(url + "/json/list", timeout=0.3) as r:
                        pages = json.load(r)
                    if any("index.html" in x.get("url", "") for x in pages):
                        break
                except OSError:
                    pass
                time.sleep(0.04)
            say(
                "START",
                name,
                proc.pid,
                proc.poll(),
                logs,
                "time",
                t0,
                "urls",
                [(x.get("title"), x.get("url", "")[:62]) for x in pages],
            )
            browser = pw.chromium.connect_over_cdp(url, timeout=7000)
            ctx = browser.contexts[0]
            page = next((v for v in ctx.pages if "index.html" in v.url), ctx.pages[0])
            page.set_default_timeout(8000)

            def attach(tab):
                tab.on(
                    "console",
                    lambda m: (
                        errors.append(
                            m.type + ": " + m.text[:225] + " " + str(m.location)[:125]
                        )
                        if m.type in ("error", "warning")
                        else None
                    ),
                )
                tab.on(
                    "pageerror",
                    lambda err: errors.append("pageerror: " + str(err)[:260]),
                )

            attach(page)
            ctx.on("page", attach)
            # CDP can attach to about:blank while the new WebView profile is
            # still opening. Time the library only after its HTML has arrived.
            connected = time.perf_counter()
            page.wait_for_selector("#library", state="attached", timeout=60000)
            dom = time.perf_counter()
            page.wait_for_selector(".lib-total", state="attached", timeout=14000)
            say(
                "STARTUP",
                name,
                "CDP to HTML",
                round(dom - connected, 3),
                "HTML to library",
                round(time.perf_counter() - dom, 3),
            )
            say(
                "READY",
                round(time.perf_counter() - t, 3),
                page.title(),
                page.url,
                page.evaluate("[innerWidth,innerHeight,devicePixelRatio]"),
                windows(proc.pid),
            )
            yield page, proc, ctx, errors
            assert not errors, errors
        except BaseException:
            say("WINDOWS", [w for w in windows(proc.pid) if w[3]])
            if page is not None:
                with contextlib.suppress(Exception):
                    say("BODY", page.locator("body").inner_text(timeout=800)[:235])
                with contextlib.suppress(Exception):
                    snap(page, name + "-error")
            raise
        finally:
            say("CONSOLE", errors[:9])
            if page is not None and proc.poll() is None:
                with contextlib.suppress(Exception):
                    page.evaluate(
                        "window.ipc.postMessage(JSON.stringify({cmd:'quit'}))"
                    )
            if browser:
                with contextlib.suppress(Exception):
                    browser.close()
            try:
                proc.wait(timeout=12)
            except subprocess.TimeoutExpired:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait(timeout=6)
            say("EXIT", proc.returncode)
        assert proc.returncode == 0


def until(page, predicate, seconds=8):
    deadline = time.perf_counter() + seconds
    while time.perf_counter() < deadline:
        if page.evaluate(predicate):
            return
        page.wait_for_timeout(100)
    raise AssertionError(predicate)


def dialog_path(page, proc, path, timeout=22):
    until_time = time.monotonic() + timeout

    def dialogs():
        return [h for h, k, t, v in windows(proc.pid) if k == "#32770" and v]

    while time.monotonic() < until_time and not dialogs():
        page.wait_for_timeout(90)
    assert dialogs(), windows(proc.pid)
    h = dialogs()[0]
    sub = []

    def window_info(hwnd, _):
        if win32gui.IsWindowVisible(hwnd):
            sub.append((hwnd, win32gui.GetClassName(hwnd), win32gui.GetDlgCtrlID(hwnd)))

    win32gui.EnumChildWindows(h, window_info, None)
    edits = [
        wnd for wnd, cls, num in sub if cls == "Edit" and num in [1148, 1001, 1152]
    ]
    if not edits:
        edits = [wnd for wnd, cls, num in sub if cls == "Edit"]
    assert edits, (sub[:30], win32gui.GetWindowText(h))
    target = edits[-1]
    page.wait_for_timeout(220)
    win32gui.SendMessage(target, win32con.WM_SETTEXT, 0, str(path))
    buf = ctypes.create_unicode_buffer(2048)
    ctypes.windll.user32.SendMessageW(
        ctypes.c_void_p(target), win32con.WM_GETTEXT, len(buf), buf
    )
    assert buf.value == str(path), (buf.value, edits)
    say("native picker", win32gui.GetWindowText(h), Path(path).name)
    win32gui.PostMessage(h, win32con.WM_COMMAND, 1, win32gui.GetDlgItem(h, 1))
    page.wait_for_timeout(450)
    if Path(path).is_dir() and win32gui.IsWindow(h) and win32gui.IsWindowVisible(h):
        heads = [
            win32gui.GetWindowText(w)
            for w, c, i in sub
            if c == "ToolbarWindow32" and win32gui.IsWindow(w)
        ]
        if any(t.rstrip(chr(92)).endswith(str(path).rstrip(chr(92))) for t in heads):
            if win32gui.IsWindow(target):
                win32gui.SendMessage(target, win32con.WM_SETTEXT, 0, "")
            page.wait_for_timeout(220)
            win32gui.PostMessage(h, win32con.WM_COMMAND, 1, win32gui.GetDlgItem(h, 1))
        else:
            raise AssertionError(("folder picker path not confirmed", heads))
    while (
        time.monotonic() < until_time
        and win32gui.IsWindow(h)
        and win32gui.IsWindowVisible(h)
    ):
        page.wait_for_timeout(100)
    if win32gui.IsWindow(h) and win32gui.IsWindowVisible(h):
        win32gui.PostMessage(h, win32con.WM_CLOSE, 0, 0)
        raise AssertionError(("dialog still open", sub[-12:], windows(proc.pid)))
    page.wait_for_timeout(330)


def fixtures():
    """Generate ordinary PNG and OOXML samples without relying on Word."""

    def chunk(kind, data):
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data))
        )

    raw = bytes([0, 10, 100, 200, 100, 30, 80, 32, 60, 120, 200, 230, 250])
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 4, 1, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )
    (base / "math.png").write_bytes(png)
    (base / "legacy").mkdir()
    with contextlib.closing(
        sqlite3.connect(base / "legacy" / "teleprompter.db")
    ) as legacy:
        legacy.executescript("""CREATE TABLE manuscripts (id INTEGER PRIMARY KEY, title TEXT, content TEXT,created_at TEXT,updated_at TEXT);
          INSERT INTO manuscripts VALUES (1,'旧版不等式','x<y 且 z>0','2026-01-01','2026-01-02');
          INSERT INTO manuscripts VALUES (2,'旧版图式','<p><img class="formula" alt="x^2"></p>','2026-01-01','2026-01-02');""")
    if samples.parent != base:
        return
    samples.mkdir()
    for name, formulas, pics in [
        ("重心-讲稿", 5, 0),
        ("测试", 87, 0),
        ("人间烟火与山河远阔", 0, 3),
    ]:
        title = "科学符号的语言万花筒" if formulas == 87 else name
        content = f"<w:p><w:r><w:t>{title}</w:t></w:r></w:p>"
        content += "".join(
            f"<w:p><m:oMath><m:f><m:num><m:r><m:t>{i + 1}</m:t></m:r></m:num><m:den><m:r><m:t>x</m:t></m:r></m:den></m:f></m:oMath></w:p>"
            for i in range(formulas)
        )
        content += (
            '<w:p><w:r><w:drawing><a:blip r:embed="rId1"/></w:drawing></w:r></w:p>'
            * pics
        )
        with zipfile.ZipFile(
            samples / (name + ".docx"), "x", zipfile.ZIP_DEFLATED
        ) as z:
            z.writestr(
                "word/document.xml",
                '<w:document xmlns:w="w" xmlns:m="m" xmlns:r="r" xmlns:a="a"><w:body>'
                + content
                + "</w:body></w:document>",
            )
            if pics:
                z.writestr(
                    "word/_rels/document.xml.rels",
                    '<Relationships><Relationship Id="rId1" Type="example/image" Target="media/p.png"/></Relationships>',
                )
                z.writestr("word/media/p.png", png)


def seed_library():
    example = Path(os.environ["CARGO_TARGET_DIR"]) / "release/examples/measure.exe"
    if not example.is_file():
        raise FileNotFoundError("Build the release measure example first")
    paths = [
        samples / (n + ".docx") for n in ("人间烟火与山河远阔", "测试", "重心-讲稿")
    ]
    subprocess.run([example, base / "indexed", *paths], cwd=root, check=True)


def docflow():
    with desktop("documents" + str(time.time_ns())[-8:]) as (page, _proc, _ctx, errors):
        L = page.locator

        def click(sel):
            L(sel).first.click()

        def key(k):
            page.keyboard.press(k)
            page.wait_for_timeout(100)

        def wait(s):
            page.wait_for_selector(s)

        def rows(n):
            until(
                page,
                f"document.querySelectorAll('.lib-row:not(.is-dir)').length==={n} && !document.querySelector('#library').classList.contains('is-busy')",
            )

        key("Control+n")
        wait("#editor:not([hidden])")
        L("#ed-title").fill("工程力学 · 01 <a> & 记录")
        click("#ed-body")
        page.keyboard.insert_text("认识重心")
        key("Enter")
        page.keyboard.insert_text("坐标与受力分析")
        key("Control+Shift+m")
        wait(".tex-entry")
        L(".tex-entry").fill(r"\frac{\sum_i P_i x_i}{\sum_i P_i}")
        click(".dialog-foot .primary")
        wait("#ed-body .katex")
        say("formula", L("#ed-body [data-tex]").count())
        click("#ed-body .katex")
        L(".tex-entry").fill(r"G = \frac{1}{2}mv^{2}")
        click(".dialog-foot .primary")
        until(
            page,
            "document.querySelector('#ed-body [data-tex]').dataset.tex.includes('mv')",
        )
        L("#ed-body").focus()
        key("Control+End")
        key("Enter")
        click('[data-cmd="table"]')
        wait("dialog[open]")
        click(".dialog-foot .primary")
        wait("#ed-body table")
        assert L("#ed-body tr").count() == 3
        click("#ed-body th")
        page.keyboard.insert_text("质量")
        click("#ed-body td")
        L(
            ".ed-pop button",
        ).filter(has_text="下方加行").click()
        until(page, "document.querySelectorAll('#ed-body tr').length===4")
        click("#ed-body td")
        L(".ed-pop button").filter(has_text="右侧加列").click()
        until(page, "document.querySelectorAll('#ed-body tr:last-child td').length===4")
        L("#ed-body").focus()
        key("Control+End")
        key("Enter")
        click('[data-cmd="symbol"]')
        page.get_by_role("button", name="Ω", exact=True).last.click()
        L("#ed-body").focus()
        key("Control+End")
        key("Enter")
        click('[data-cmd="markdown"]')
        L(".md-entry").fill("**推导**\n\n示例 $c=\\lambda\\nu$")
        click(".dialog-foot .primary")
        until(page, "document.querySelectorAll('#ed-body .katex').length===2")
        key("Control+s")
        until(page, "document.querySelector('#ed-save-status').textContent==='已保存'")
        say(
            "editor structure",
            L("#ed-body").evaluate(
                "n=>[n.innerText.slice(0,180),n.querySelectorAll('tr').length,n.innerHTML.length]"
            ),
        )
        snap(page, "edit-rich")
        key("Escape")
        wait("#library:not([hidden])")
        rows(1)
        assert "<a>" in L(".lib-txt strong").first.inner_text()
        click('[data-act="new-folder"]')
        wait("#modal[open]")
        L("#modal input").fill("第一章")
        click("#modal .primary")
        wait(".is-dir")
        click('.lib-row [data-act="star"]')
        wait(".lib-row .lib-star.is-on")
        click('.lib-row [data-act="sel-doc"]')
        click('[data-act="bulk-move"]')
        L(".lib-opt").filter(has_text="第一章").click()
        click('[data-d="ok"]')
        until(
            page,
            "document.querySelector('.lib-row:not(.is-dir) .c-where').textContent.includes('第一章')",
        )
        click('[data-act="open-dir"]')
        until(page, "document.querySelector('.lib-crumb h1').textContent==='第一章'")
        click('[data-act="edit"]')
        wait("#editor:not([hidden]) #ed-body .katex")
        say(
            "roundtrip",
            L("#ed-body .katex").count(),
            L("#ed-body tr").count(),
            L("#ed-body img").count(),
        )
        assert L("#ed-body .katex").count() == 2 and L("#ed-body tr").count() == 4
        key("Control+Enter")
        wait("#player:not([hidden]) .stage-script .katex")
        assert L("#player table tr").count() == 4
        key("Escape")
        wait("#library:not([hidden])")
        click('.lib-row [data-act="sel-doc"]')
        click('[data-act="bulk-trash"]')
        click("#modal .danger")
        rows(0)
        click('[data-view="trash"]')
        wait('[data-act="restore"]')
        click('[data-act="restore"]')
        rows(0)
        click('[data-view="all"]')
        rows(1)
        say("SUCCESS docs", errors)

        click('.lib-row [data-act="sel-dir"]')
        click('[data-act="bulk-trash"]')
        click("#modal .danger")
        rows(0)
        click('[data-view="trash"]')
        wait('[data-act="restore"]')
        assert "第一章" in L(".lib-row .c-where").text_content()
        click('[data-act="restore"]')
        rows(0)
        click('[data-view="all"]')
        rows(1)
        until(
            page,
            "document.querySelector('.lib-row:not(.is-dir) .c-where').textContent.includes('第一章')",
        )
        assert L(".lib-row.is-dir").count() == 1
        click('[data-act="more-menu"]')
        L(".lib-mi").filter(has_text="关于与数据位置").click()
        L(".about-pane button").click()
        until(
            page,
            "document.querySelector('.credits').textContent.includes('GNU GENERAL PUBLIC LICENSE')",
        )
        key("Escape")
        say("folder and offline licenses OK")


def pastecheck():
    case = "paste" + str(time.time_ns())[-8:]
    with desktop(case) as (page, _proc, _ctx, errors):
        L = page.locator
        kb = page.keyboard
        kb.press("Control+n")
        L("#ed-title").fill("光学与力学")
        L("#ed-body").focus()

        def paste(html, txt=""):
            L("#ed-body").evaluate(
                """(target,[html,txt])=>{
              const data=new DataTransfer();
              if(html)data.setData('text/html',html);
              if(txt)data.setData('text/plain',txt);
              target.dispatchEvent(new ClipboardEvent('paste',{bubbles:true,cancelable:true,clipboardData:data}));
            }""",
                [html, txt],
            )

        paste(
            '<div class="ignore" id="gone"><strong>课堂演示</strong><font color="#112288">蓝色笔记</font></div><p><img class="formula" data-latex="x&lt;y" alt="legacy"></p><p><img class="formula" alt="E=mc^2"></p><table><tr><td>p</td><td>q</td></tr></table><p>化学式 $\\ce{CO2 + H2O -> H2CO3}$</p>'
        )
        until(page, "document.querySelectorAll('#ed-body .katex').length===3")
        kb.insert_text("保留三式之后的输入")
        assert "保留三式之后的输入" in L("#ed-body").inner_text()
        assert L("#ed-body .ignore, #gone, #ed-body [data-latex]").count() == 0
        assert L("#ed-body [data-tex]").first.get_attribute("data-tex") == "x<y"
        kb.press("Enter")
        paste(
            "<!-- [if false] -->"
            + "<!--[if gte msEquation 12]><m:oMath><m:f><m:num><m:r><m:t>1</m:t></m:r></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f></m:oMath><![endif]-->"
        )
        until(page, "document.querySelectorAll('#ed-body .katex').length===4")
        kb.press("Control+End")
        kb.press("Enter")
        L("[data-cmd=markdown]").click()
        L(".md-entry").fill("取极限 $\\lim_{x\\to0}\\frac{\\sin x}{x}$")
        L(".dialog-foot .primary").click()
        until(page, "document.querySelectorAll('#ed-body .katex').length===5")
        kb.insert_text("则有极限值")
        assert "则有极限值" in L("#ed-body").inner_text()
        paste("", "，且 x<y & z>0")
        until(
            page,
            "document.querySelector('#ed-body').innerText.includes('且 x<y & z>0')",
        )
        kb.press("Control+s")
        until(page, "document.querySelector('#ed-save-status').innerText==='已保存'")
        snap(page, "paste")
        kb.press("Control+Enter")
        page.wait_for_selector("#player .katex")
        page.wait_for_timeout(460)
        assert L("#player .math-bad").count() == 0 and L("#player .katex").count() == 5
        assert L("#player .script-ink").count() >= 1
        assert "则有极限值" in L("#player .stage-script").inner_text()
        kb.press("Escape")
        page.wait_for_selector("#library:not([hidden])")
        L('.lib-row [data-act="edit"]').first.click()
        page.wait_for_selector("#ed-body .katex")
        assert L("#ed-body .katex").count() == 5
        assert L("#ed-body tr").count() == 1
        assert "且 x<y & z>0" in L("#ed-body").inner_text()
        say(
            "Pasted",
            L("#ed-body [data-tex]").evaluate_all("ns=>ns.map(n=>n.dataset.tex)"),
            errors,
        )
        assert not errors


def themecheck():
    """Legacy dark palette, paper colors and high-contrast output in both windows."""
    with desktop("palette") as (page, _proc, ctx, errors):
        L = page.locator
        kb = page.keyboard
        black = "rgb(0, 0, 0)"
        white = "rgb(255, 255, 255)"
        gold = "rgb(219, 157, 22)"
        transparent = "rgba(0, 0, 0, 0)"

        def css(tab, selector, prop="color"):
            return tab.locator(selector).first.evaluate(
                "(e, prop) => getComputedStyle(e)[prop]", prop
            )

        assert css(page, ".library", "backgroundColor") == "rgb(13, 13, 13)"
        assert css(page, ".lib-side", "backgroundColor") == "rgb(20, 20, 20)"
        assert css(page, ".lib-top .lib-btn.primary", "backgroundColor") == gold
        assert css(page, ".lib-top .lib-btn.primary") == black
        kb.press("Control+n")
        L("#ed-title").fill("光的反射 · 对比度检查")
        assert css(page, ".ed-paper", "backgroundColor") == "rgb(20, 20, 20)"
        L("#ed-body").focus()
        L("#ed-body").evaluate(r"""target=>{
          const picture=(color)=>{
            const canvas=document.createElement('canvas');
            canvas.width=210;canvas.height=62;
            const g=canvas.getContext('2d');
            g.strokeStyle=color;g.lineWidth=3;
            g.beginPath();g.moveTo(18,10);g.lineTo(102,51);g.lineTo(190,10);
            g.moveTo(102,4);g.lineTo(102,57);g.moveTo(5,51);g.lineTo(205,51);g.stroke();
            return '<img src="'+canvas.toDataURL()+'" alt="'+color+'">';
          };
          const data=new DataTransfer();
          data.setData("text/html",String.raw`<p style="background-color: beige">正文 <font color="#112288">深蓝色字</font> <span style="color:#222">深灰字</span> <mark>高亮</mark></p>
          <p>对照 <span style="background-color:yellow;color:navy">浅底深字</span> <span style="background-color:#222"><font color="red">深底红字</font></span></p>
          <p>折射率 $\textcolor{black}{n}=\frac{c}{v}$，其中 $v$ 为光速。</p>
          <table style="background-color:lightgray"><tr><th style="background-color:gray">透明黑线</th><th>透明白线</th></tr><tr><td>`+picture('black')+'</td><td>'+picture('white')+'</td></tr></table>');
          target.dispatchEvent(new ClipboardEvent('paste',{bubbles:true,clipboardData:data,cancelable:true}));
        }""")
        page.wait_for_selector("#ed-body img.needs-paper")
        assert L("#ed-body .needs-paper").count() == 1
        assert (
            css(page, "#ed-body font[color]", "webkitTextFillColor")
            != "rgb(17, 34, 136)"
        )
        for sel in (
            "span[style*='background-color:']",
            "span[style*='background-color:'] font",
        ):
            assert css(page, "#ed-body " + sel, "webkitTextFillColor") == white
        # Exercise the copy/cut event handlers with in-memory data only. Never
        # touch the real Windows clipboard during a test.
        clip = L("#ed-body").evaluate("""body=>{
            const select=node=>{
              const r=document.createRange();r.selectNodeContents(node);
              const s=getSelection();s.removeAllRanges();s.addRange(r);
            };
            const transfer=type=>{
              const data=new DataTransfer();
              body.dispatchEvent(new ClipboardEvent(type,{bubbles:true,clipboardData:data,cancelable:true}));
              return [data.getData("text/html"),data.getData("text/plain")];
            };
            select(body);const full=transfer('copy');
            const blue=body.querySelector('font[color]');
            select(blue.firstChild);const colored=transfer('copy');
            const cut=transfer('cut');
            const removed=!body.innerText.includes('深蓝色字');
            document.execCommand('undo');
            const restored=body.innerText.includes('深蓝色字');
            getSelection().collapseToEnd();
            return {full,colored,cut,removed,restored};
        }""")
        html, plain = clip["full"]
        assert "rgb(242, 242, 242)" not in html and "webkit-text-fill" not in html
        assert "rgb(20, 20, 20)" not in html and "needs-paper" not in html
        assert "background-color: beige" in html and "#112288" in html
        assert "data-tex" in html and r"\frac{c}{v}" in plain and "〔图片〕" in plain
        assert clip["colored"] == clip["cut"] and clip["cut"][1] == "深蓝色字"
        assert "#112288" in clip["colored"][0] and clip["removed"] and clip["restored"]
        snap(page, "theme-editor")
        kb.press("Control+s")
        until(page, "document.querySelector('#ed-save-status').innerText==='已保存'")
        kb.press("Control+Enter")
        page.wait_for_selector("#player:not([aria-busy]) .stage-script .katex")

        def check_surface(tab):
            assert css(tab, ".stage", "backgroundColor") == black
            assert css(tab, ".stage-guide", "backgroundColor") == transparent
            assert css(tab, ".stage-guide i", "borderLeftColor") == white
            assert css(tab, ".stage-script") == white
            assert css(tab, ".stage-script font[color]") == white
            assert css(tab, ".stage-script th") == white
            for tag in ("p", "table"):
                assert (
                    css(tab, ".stage-script " + tag, "backgroundColor") == transparent
                )
            assert css(tab, ".stage-script th", "backgroundColor") == black
            assert css(tab, ".stage-script .katex [style*='color:']") == white
            assert css(tab, ".stage-script img[alt=black]", "backgroundColor") == white
            assert (
                css(tab, ".stage-script img[alt=white]", "backgroundColor")
                == transparent
            )
            marks = tab.locator(
                ".stage-script mark, .stage-script [style*='background-color:']"
            )
            assert marks.count() == 3
            for i in range(marks.count()):
                pair = marks.nth(i).evaluate(
                    "n=>[getComputedStyle(n).color,getComputedStyle(n).backgroundColor]"
                )
                assert pair == [black, white], pair
            assert css(tab, ".stage-script [style*='background-color:'] font") == black

        check_surface(page)
        kb.press("s")
        themes = L("[data-option=theme]")
        for name, ink in (
            ("warm", "rgb(255, 233, 189)"),
            ("yellow", "rgb(255, 223, 112)"),
            ("white", white),
        ):
            themes.select_option(name)
            until(
                page, "document.querySelector('.stage').dataset.theme==='" + name + "'"
            )
            assert css(page, ".stage-script") == ink
            assert css(page, ".stage-script .katex [style*='color:']") == ink
            assert css(page, ".stage-script [style*='background-color:'] font") == black
        kb.press("Escape")
        kb.press("m")
        for _ in range(80):
            if any("mirror.html" in tab.url for tab in ctx.pages):
                break
            page.wait_for_timeout(150)
        out = next(tab for tab in ctx.pages if "mirror.html" in tab.url)
        out.wait_for_selector(".stage[data-theme=white] .katex", timeout=14000)
        check_surface(out)
        snap(out, "theme-mirror")
        kb.press("m")
        kb.press("Escape")
        page.wait_for_selector(".lib-row")
        saved = page.evaluate("""async()=>{
            const {call}=await import('./bridge.js');
            const list=await call('list',{});
            return (await call('get',{id:list.items[0].id})).html;
        }""")
        assert "#112288" in saved and "background-color: yellow" in saved
        assert "needs-paper" not in saved and "script-ink" not in saved
        assert "background-color: beige" in saved and "background-color: gray" in saved
        assert r"\textcolor{black}{n}" in saved
        say(
            "Dark library and editor, monochrome reading and mirror, original colors retained"
        )
        assert not errors


def panelcheck():
    """Exercise the visible controller against an actual secondary WebView."""
    with desktop("panel") as (page, proc, ctx, _errors):
        L = page.locator
        L('.lib-side [data-act="sample"]').click()
        page.wait_for_selector(
            "#player:not([hidden]):not([aria-busy]) .stage-script .katex"
        )
        page.wait_for_timeout(280)

        def pressed(selector):
            return L(selector).get_attribute("aria-pressed") == "true"

        def expect_output(opened, full):
            until(
                page,
                f"""() => {{
                    const expected = {json.dumps([opened, full])};
                    return ['mirror', 'screenFull'].every((key, i) =>
                        document.querySelector('.p-' + key).ariaPressed === String(expected[i])
                        && document.querySelector('[data-option=' + key + ']').checked === expected[i]);
                }}""",
            )

        def check_layout():
            overflow = page.evaluate("""() => {
              const problems = [];
              for (const sel of ['.p-actions','.p-bottom','.p-seekrow','.p-drawer','.p-setbody',
                                  '.p-group','.p-slider','.p-switch','.p-bottom button','.p-drawer select']) {
                for (const node of document.querySelectorAll(sel)) {
                  const r = node.getBoundingClientRect();
                  if (!r.width || node.scrollWidth > node.clientWidth + 1 ||
                      r.x < 0 || r.right > innerWidth || r.y < 0 || r.bottom > innerHeight) {
                    problems.push([sel, node.className, r.toJSON(), node.scrollWidth,node.clientWidth]);
                  }
                  if (node.matches('button,select') &&
                      !node.contains(document.elementFromPoint(r.x+r.width/2, r.y+r.height/2))) {
                    problems.push([sel, node.className, 'covered by',
                        document.elementFromPoint(r.x+r.width/2, r.y+r.height/2)?.className]);
                  }
                }
              }
              const panel = document.querySelector('.p-drawer').getBoundingClientRect();
              const dock = document.querySelector('.p-bottom').getBoundingClientRect();
              // The panel shares one border with the dock. Fractional DPI rounds its edges.
              if (Math.abs(panel.bottom-dock.y)>1.1 || Math.abs(panel.width-dock.width)>1.1)
                problems.push(['dock',panel.toJSON(),dock.toJSON()]);
              if (document.querySelector('.p-actions').getBoundingClientRect().height>50)
                problems.push(['controls wrapped',innerWidth]);
              return problems;
            }""")
            assert not overflow, overflow
            for action, label in (
                ("guide", "引导框"),
                ("settings", "控制面板"),
                ("mirror", "镜像输出"),
                ("full", "主屏全屏"),
                ("screenFull", "镜像全屏"),
            ):
                b = L(".p-bottom .p-" + action)
                assert b.is_visible() and b.inner_text().strip() == label
                assert b.locator("span").is_visible()

        def output_screen():
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                for tab in ctx.pages:
                    if "mirror.html" in tab.url:
                        tab.wait_for_selector(".stage-script .katex", timeout=13000)
                        assert tab.locator(".p-bottom,.p-drawer,.p-header").count() == 0
                        return tab
                page.wait_for_timeout(100)
            raise AssertionError("没有打开镜像窗口")

        def window_state(tab, full):
            is_full = """() => Math.abs(innerWidth-screen.width)<=1 &&
                        Math.abs(innerHeight-screen.height)<=1"""
            until(tab, "(" + is_full + ")() === " + json.dumps(full))
            say(
                "panel screen",
                tab.url,
                tab.evaluate("[innerWidth,innerHeight,screen.width,screen.height]"),
            )

        def check_monitors():
            views = {
                title: hwnd
                for hwnd, cls, title, visible in windows(proc.pid)
                if cls == "Window Class" and visible
            }
            owner = views["提词器"]
            target = views["提词器 · 镜像输出"]
            main_screen = win32api.MonitorFromWindow(
                owner, win32con.MONITOR_DEFAULTTONEAREST
            )
            other_screen = win32api.MonitorFromWindow(
                target, win32con.MONITOR_DEFAULTTONEAREST
            )
            if len(win32api.EnumDisplayMonitors()) > 1:
                assert main_screen != other_screen
            bounds = win32api.GetMonitorInfo(other_screen)["Monitor"]
            actual = win32gui.GetWindowRect(target)
            say("mirror native bounds", actual, "screen", bounds)
            assert all(abs(a - b) <= 1 for a, b in zip(actual, bounds))

        snap(page, "panel")
        assert L(".p-actions .p-screenFull").is_visible()
        assert not L(".p-drawer").is_visible()
        expect_output(False, False)
        assert "Shift + F11" in L(".p-screenFull").get_attribute("title")
        L(".p-larger").click()
        assert L(".p-size").inner_text() == "78 px"
        L(".p-smaller").click()
        assert L(".p-size").inner_text() == "76 px"
        L(".p-settings").click()
        check_layout()
        snap(page, "panel-expanded")
        L("[data-option=line]").focus()
        page.keyboard.press("Tab")
        tabbed = L("[data-option=showGuide]")
        assert tabbed.evaluate("n=>n===document.activeElement")
        page.keyboard.press("Space")
        assert not tabbed.is_checked() and L(".p-flag").inner_text() == "已暂停"
        page.keyboard.press("Space")
        assert tabbed.is_checked() and L(".p-flag").inner_text() == "已暂停"
        assert L(".p-settings").get_attribute("aria-expanded") == "true"
        page.keyboard.press("F1")
        page.keyboard.press("F1")
        page.wait_for_timeout(250)
        assert not L(".p-drawer").is_visible()
        assert L(".p-settings").get_attribute("aria-expanded") == "false"

        # Starting from no output must not require an extra click or fullscreen the main window.
        L(".p-screenFull").click()
        out = output_screen()
        window_state(out, True)
        expect_output(True, True)
        assert not pressed(".p-full")
        window_state(page, False)
        check_monitors()
        snap(page, "panel-output")
        snap(out, "panel-mirror")
        L(".p-screenFull").click()
        window_state(out, False)
        expect_output(True, False)
        page.keyboard.press("Shift+F11")
        window_state(out, True)
        expect_output(True, True)
        out.keyboard.press("Escape")
        window_state(out, False)
        expect_output(True, False)
        L(".p-full").click()
        window_state(page, True)
        window_state(out, False)
        assert pressed(".p-full")
        page.keyboard.press("Escape")
        window_state(page, False)
        assert not pressed(".p-full")

        # Keep the last output mode, but show no active fullscreen after a close.
        L(".p-settings").click()
        # Pointer interaction must leave Space free to play, including when
        # clicking the label rather than the switch itself.
        L(".p-switch:has([data-option=screenFull]) span").click()
        window_state(out, True)
        expect_output(True, True)
        page.keyboard.press("Space")
        until(page, "document.querySelector('.p-flag').textContent==='提词中'")
        until(page, "Number(document.getElementById('p-seek').value)>0")
        expect_output(True, True)
        page.keyboard.press("Space")
        assert L(".p-flag").inner_text() == "已暂停"
        with out.expect_event("close", timeout=8000):
            L(".p-mirror").click()
        expect_output(False, False)
        L(".p-screenFull").click()
        out = output_screen()
        window_state(out, True)
        expect_output(True, True)
        out.keyboard.press("Escape")
        window_state(out, False)
        # Escape destroys the output on keydown, before a keyup can be delivered.
        with out.expect_event("close", timeout=8000):
            out.keyboard.down("Escape")
        expect_output(False, False)

        # Check narrow windows with large values and a remapped shortcut.
        page.keyboard.press("/")
        L('[data-bind="screenFull"]').click()
        page.keyboard.press("Shift+F9")
        L(".dialog-foot .primary").click()
        until(
            page,
            "'Shift + F9'===document.querySelector('[data-key=screenFull]').textContent",
        )
        assert "Shift + F9" in L(".p-screenFull").get_attribute("title")
        # Saving a shortcut should not block the controls even momentarily.
        saved = L("#toasts .notice.success").last
        saved.wait_for(state="visible")
        rect = saved.bounding_box()
        assert rect["y"] + rect["height"] < L(".p-bottom").bounding_box()["y"]
        page.keyboard.press("Shift+F11")
        page.wait_for_timeout(150)
        expect_output(False, False)
        page.keyboard.press("Shift+F9")
        out = output_screen()
        window_state(out, True)
        expect_output(True, True)
        with out.expect_event("close", timeout=8000):
            page.keyboard.press("m")
        expect_output(False, False)
        L(".p-mirror").click()
        out = output_screen()
        window_state(out, True)
        expect_output(True, True)
        # Close the native output window itself, not via a controller action.
        target = next(
            hwnd
            for hwnd, cls, title, visible in windows(proc.pid)
            if visible and cls == "Window Class" and title == "提词器 · 镜像输出"
        )
        with out.expect_event("close", timeout=8000):
            win32gui.PostMessage(target, win32con.WM_CLOSE, 0, 0)
        expect_output(False, False)
        if not L(".p-drawer").is_visible():
            page.keyboard.press("s")
        for option in ("size", "speed"):
            L(f"[data-option={option}]").evaluate(
                "e=>{e.value=e.max;e.dispatchEvent(new Event('input',{bubbles:true}))}"
            )
        for width in (1100, 1061, 1060, 991, 990, 951, 901, 900, 840):
            page.set_viewport_size({"width": width, "height": 560})
            page.wait_for_timeout(170)
            check_layout()
        snap(page, "panel-compact")
        L("#p-defaults").click()
        page.keyboard.press("Escape")
        assert not L(".p-drawer").is_visible()
        snap(page, "panel-compact-bar")
        assert proc.poll() is None


def playercheck():
    with desktop("blank") as (page, proc, ctx, errors):
        L = page.locator

        def hit(k, delay=120):
            page.keyboard.press(k)
            page.wait_for_timeout(delay)

        def pos():
            return int(L("#p-seek").input_value())

        def wait(s):
            page.wait_for_selector(s)

        def live():
            return L(".p-flag").inner_text() == "提词中"

        page.locator('.lib-side [data-act="sample"]').click()
        wait("#player:not([hidden]) .stage-script .katex")
        page.wait_for_timeout(450)
        snap(page, "player")
        assert L(".p-settings").is_visible()
        hit("s")
        assert L(".p-drawer").is_visible()
        snap(page, "settings")
        checkbox = L('input[data-option="showGuide"]')
        checkbox.focus()
        hit("Space")
        assert not checkbox.is_checked() and not live()
        hit("Space")
        assert checkbox.is_checked() and not live()
        hit("Escape")
        assert not L(".p-drawer").is_visible()
        hit("F1")
        assert not L(".p-bottom").is_visible(timeout=800) or L("#player").evaluate(
            'x=>x.classList.contains("no-panel")'
        )
        hit("F1", 280)
        assert L(".p-bottom").is_visible()
        hit("F2")
        assert not L(".stage-guide").is_visible()
        hit("F2")
        assert L(".stage-guide").is_visible()

        def speed():
            return int(L(".p-rate b").inner_text())

        s = speed()
        hit("Shift+=")
        assert speed() == s + 10
        hit("NumpadSubtract")
        assert speed() == s
        hit("NumpadAdd")
        hit("-")
        assert speed() == s
        hit("0")
        assert not live()
        hit("Numpad0", 420)
        assert live() and pos() > 0
        hit("Space")
        assert not live()
        hit("r")
        assert pos() == 0
        page.keyboard.down("ArrowDown")
        page.wait_for_timeout(570)
        page.keyboard.up("ArrowDown")
        down = pos()
        page.wait_for_timeout(260)
        say("KEYS/hold", s, down, pos())
        assert down > 0 and abs(down - pos()) < 24
        hit("ArrowUp")
        assert pos() < down
        hit("End")
        assert pos() == 10000
        assert L(".p-flag").inner_text() == "已读完"
        assert L("#p-progress").inner_text() == "100%"
        hit("Home")
        assert pos() == 0
        hit("ArrowRight")
        assert pos() > 0
        hit("ArrowLeft")
        assert pos() == 0
        hit("PageDown")
        d = pos()
        assert d > 0
        hit("PageUp")
        assert pos() == 0
        hit("]")
        assert "78" in L(".p-size").inner_text()
        hit("[")
        assert "76" in L(".p-size").inner_text()
        hit("F11", 580)
        say("FULL", page.evaluate("[innerWidth,innerHeight]"))
        assert L(".p-full").get_attribute("aria-pressed") == "true"
        hit("Escape", 450)
        assert L(".p-full").get_attribute("aria-pressed") == "false"
        hit("/", 200)
        wait("dialog[open]")
        snap(page, "keys")
        L('[data-bind="reset"]').click()
        hit("m")
        assert "镜像" in L(".keyinfo").inner_text()
        hit("Escape")
        assert L("dialog").is_visible()
        hit("Escape")
        assert not L("dialog").is_visible()
        say("player main keys ok")
        hit("m", 1700)
        say("MIRROR", [(t.url) for t in ctx.pages], windows(proc.pid))
        for _ in range(40):
            if any("mirror.html" in v.url for v in ctx.pages):
                break
            page.wait_for_timeout(150)
        out = next(t for t in ctx.pages if "mirror.html" in t.url)
        out.wait_for_selector(".stage .katex", timeout=12000)
        page.wait_for_timeout(570)
        snap(out, "mirror")
        assert out.locator(".stage-script .katex").count() == 4

        def st(t):
            return t.locator(".stage-script").evaluate(
                "e=>[e.offsetWidth,e.offsetHeight,e.style.transform,e.parentNode.style.transform]"
            )

        say("stages", st(page), st(out))
        assert st(out)[:3] == st(page)[:3]
        out.keyboard.press("Space")
        page.wait_for_timeout(640)
        assert live()
        out.keyboard.press("Numpad0")
        page.wait_for_timeout(380)
        assert not live()
        assert st(out)[:3] == st(page)[:3]
        # Releasing a manual scroll must stop it even when the release
        # arrives with different modifiers, or during text composition.
        for mod in ("Control", "Alt", "Shift"):
            out.keyboard.press("Home")
            page.wait_for_timeout(150)
            out.keyboard.down("ArrowDown")
            page.wait_for_timeout(230)
            out.keyboard.down(mod)
            out.keyboard.up("ArrowDown")
            out.keyboard.up(mod)
            page.wait_for_timeout(280)
            landed = pos()
            page.wait_for_timeout(560)
            say("mirror keyup", mod, landed, pos())
            assert 0 < landed < 10000 and landed == pos()
        out.evaluate("""()=>{
          window.dispatchEvent(new KeyboardEvent('keydown',{
            key:'Escape',code:'Escape',isComposing:true,bubbles:true
          }));
        }""")
        page.wait_for_timeout(200)
        assert L(".p-mirror").get_attribute("aria-pressed") == "true"
        hit("Home")
        for k in ["h", "v", "h", "v"]:
            t = st(out)[3]
            hit(k, 270)
            assert st(out)[3] != t
        hit("Shift+F11", 420)
        say("mirror resolution", out.evaluate("[innerWidth,innerHeight]"))
        hit("Shift+F11", 450)
        hit("PageDown")
        d = pos()
        hit("e", 550)
        wait("#editor:not([hidden])")
        L("#ed-body").focus()
        page.keyboard.press("Control+End")
        page.keyboard.type(" m r 0 + - test")
        assert (
            not live()
            and L("#editor").is_visible()
            and "m r 0 + - test" in L("#ed-body").inner_text()
        )
        hit("Control+s", 300)
        assert "已保存" in L("#ed-save-status").inner_text()
        hit("Control+Enter", 600)
        wait("#player:not([hidden])")
        say("edit restore", d, pos(), st(page), st(out))
        assert abs(d - pos()) < 140 and st(out)[:3] == st(page)[:3]
        out.keyboard.down("ArrowDown")
        page.wait_for_timeout(280)
        # M closes the output on keydown. A second event sent to the destroyed
        # WebView can fail before we get to inspect the surviving controller.
        with out.expect_event("close", timeout=8000):
            out.keyboard.down("m")
        assert out.is_closed() and not page.is_closed() and proc.poll() is None
        page.wait_for_timeout(300)
        landed = pos()
        page.wait_for_timeout(460)
        assert landed == pos(), (landed, pos())
        say("mirror closed with arrow held", landed)
        assert L(".p-mirror").get_attribute("aria-pressed") != "true"
        hit("Escape")
        wait("#library:not([hidden])")
        wait(".lib-row")
        snap(page, "stored")
        assert not errors
        say("PASS all", errors)


def persistence():
    case = "state" + str(time.time_ns())[-7:]
    with desktop(case) as (page, proc, _ctx, errors):
        L = page.locator

        def hit(k, t=80):
            page.keyboard.press(k)
            page.wait_for_timeout(t)

        hit("F1")
        L(".keytabs button").first.click()
        L('[data-bind="toggle"]').click()
        hit("KeyP")
        assert "P" in L('[data-bind="toggle"]').inner_text()
        L(".dialog-foot .primary").click()
        page.wait_for_timeout(250)
        hit("Control+n")
        L("#ed-title").fill("流体力学：基本概念")
        L("#ed-body").focus()
        hit("Control+b")
        page.keyboard.insert_text("不可压缩流体")
        hit("Control+b")
        hit("Enter")
        page.keyboard.insert_text("连续性方程：")
        hit("Control+Shift+m")
        L(".tex-entry").fill(r"A_1 v_1=A_2 v_2")
        hit("Control+Enter")
        until(page, "document.querySelector('#ed-body [data-tex]')")
        page.keyboard.type(" m r p 0 ")
        hit("Numpad0")
        hit("Enter")
        page.keyboard.insert_text("当密度不变时，体积流量保持不变。" * 12)
        say(
            "typed",
            L("#ed-body").inner_text()[:82],
            L("#ed-body b,#ed-body strong").count(),
        )
        assert "m r p 0" in L("#ed-body").inner_text()
        assert L("#ed-body b,#ed-body strong").count() >= 1
        hit("Control+f")
        L("#ed-find input").fill("密度")
        page.wait_for_timeout(230)
        assert "12" in L("#ed-find span").inner_text()
        hit("Escape")
        page.evaluate("""()=>{
          const f=document.querySelector('#ed-body');f.focus();
          for(let i=0;i<9;i++){
            document.execCommand('insertText',false,'字');
            f.dispatchEvent(new KeyboardEvent('keydown',{code:'KeyS',key:'s',ctrlKey:true,bubbles:true,cancelable:true}));
          }
        }""")
        until(page, "document.querySelector('#ed-save-status').innerText==='已保存'")
        assert "冲突" not in L("#ed-save-status").inner_text()
        hit("Control+Enter", 500)
        until(page, "document.querySelector('.p-flag').textContent==='已暂停'")
        hit("Space")
        assert L(".p-flag").inner_text() == "已暂停"
        hit("p", 380)
        assert L(".p-flag").inner_text() == "提词中"
        hit("p")
        assert L(".p-flag").inner_text() == "已暂停"
        hit("s")
        L('[data-option="size"]').evaluate(
            "n=>{n.value='96';n.dispatchEvent(new Event('input',{bubbles:true}))}"
        )
        hit("Escape")
        hit("PageDown", 900)
        pos = int(L("#p-seek").input_value())
        say("saved", pos, L(".p-size").inner_text())
        assert pos > 0 and L(".p-size").inner_text() == "96 px"
        hwnd = next(w[0] for w in windows(proc.pid) if w[1] == "Window Class")
        win32gui.PostMessage(hwnd, win32con.WM_CLOSE, 0, 0)
        page.wait_for_selector("#modal[open]")
        assert "退出提词器" in L("#dialog-title").inner_text()
        hit("Escape")
        assert proc.poll() is None and L("#player").is_visible()
        win32gui.PostMessage(hwnd, win32con.WM_CLOSE, 0, 0)
        page.wait_for_selector("#modal[open]")
        with contextlib.suppress(Exception):
            L("#modal .primary").click(timeout=1500)
        proc.wait(timeout=5)
        assert proc.returncode == 0
    with desktop(case) as (page, proc, _ctx, errors):
        L = page.locator
        assert L(".lib-row").count() == 1
        L(".lib-btn[data-act=play]").first.click()
        page.wait_for_selector("#player .katex")
        page.wait_for_timeout(460)
        restored = int(L("#p-seek").input_value())
        assert abs(pos - restored) <= 10
        assert L(".p-size").inner_text() == "96 px"
        hit("p", 440)
        assert L(".p-flag").inner_text() == "提词中"
        hit("p")
        hit("e", 440)
        assert L("#editor").is_visible()
        assert L("#ed-body").inner_text().count("字") == 9
        say("verified", restored, L("#ed-body .katex").count(), errors)


def bigcheck():
    with desktop("bulk", base / "indexed/library.sqlite3") as (
        page,
        _proc,
        _ctx,
        errors,
    ):
        loc = page.locator
        say(
            "bulk",
            loc(".lib-total").inner_text(),
            loc(".lib-row").count(),
            loc(".lib-pager").inner_text(),
            page.evaluate(
                "performance.getEntriesByType('navigation')[0].domContentLoadedEventEnd"
            ),
        )
        assert loc(".lib-row").count() == 40
        snap(page, "bulk")
        loc('button[data-dir="1"]').click()
        until(page, "document.querySelector('.lib-pager').innerText.includes('第 2 /')")
        page.keyboard.press("Control+g")
        page.keyboard.type("251")
        page.keyboard.press("Enter")
        until(
            page,
            "document.querySelector('.lib-pager').innerText.includes('第 251 /') && document.querySelectorAll('.lib-row').length===3",
        )
        page.keyboard.press("Control+f")
        assert loc("[data-q]").evaluate("x=>x===document.activeElement")
        t = time.perf_counter()
        loc("[data-q]").fill("常见应用")
        page.keyboard.press("Enter")
        until(
            page,
            "document.querySelector('.lib-total').innerText.replaceAll(',','').includes('10000')",
        )
        say("SEARCH", round(time.perf_counter() - t, 3))
        loc("[data-q]").fill("重心")
        page.keyboard.press("Enter")
        until(
            page,
            "document.querySelector('.lib-txt strong')?.textContent.includes('重心')",
        )
        loc(".lib-row .lib-btn.primary").first.click()
        loc("#player .katex").first.wait_for()
        page.wait_for_timeout(450)
        say(
            "real formulas",
            loc(".stage-script [data-tex]").count(),
            loc(".stage-script .katex").count(),
        )
        assert loc(".stage-script .katex").count() == 5
        loc("#p-seek").evaluate(
            "e=>{e.value='4400';e.dispatchEvent(new Event('input',{bubbles:true}))}"
        )
        page.keyboard.press("F1")
        page.wait_for_timeout(320)
        snap(page, "real-view")
        page.keyboard.press("F1")
        page.keyboard.press("Escape")
        loc("#library").wait_for()
        loc("[data-q]").fill("科学符号的语言万花筒")
        page.keyboard.press("Enter")
        until(page, "document.querySelector('.lib-txt strong')?.textContent==='测试'")
        loc('[data-act="edit"]').first.click()
        loc("#ed-body .katex").first.wait_for()
        page.wait_for_timeout(550)
        say(
            "real 87",
            loc("#ed-body .katex").count(),
            loc("#ed-body .math-bad").count(),
            loc("#ed-body").evaluate("e=>[e.clientWidth,e.scrollWidth]"),
        )
        assert loc("#ed-body .katex").count() == 87
        page.keyboard.press("Escape")
        loc("#library").wait_for()
        loc("[data-q]").fill("人间烟火")
        page.keyboard.press("Enter")
        until(
            page,
            "document.querySelector('.lib-txt strong')?.textContent.includes('人间烟火')",
        )
        loc('[data-act="edit"]').first.click()
        loc("#ed-body img").first.wait_for()
        until(
            page,
            "Array.from(document.querySelectorAll('#ed-body img')).filter(e=>e.naturalWidth>0).length===3",
        )
        say("images", loc("#ed-body img").count())
        page.keyboard.press("Escape")
        loc("#library").wait_for()
        page.keyboard.press("Escape")
        until(page, "document.querySelectorAll('.lib-row').length===40")
        say("PASS bulk", errors)


def smallcheck():
    with desktop("compact", base / "indexed/library.sqlite3") as (
        page,
        _proc,
        _ctx,
        errors,
    ):
        L = page.locator
        page.set_viewport_size({"width": 840, "height": 560})
        page.wait_for_timeout(460)
        snap(page, "compact-home")
        say(
            "compact",
            page.evaluate(
                """()=>Object.fromEntries(['.lib-main','.lib-top','.lib-list','.lib-row','.lib-scroll'].map(s=>{const n=document.querySelector(s);return [s,[n.scrollWidth,n.clientWidth]]}))"""
            ),
        )
        assert not page.evaluate(
            "['.lib-top','.lib-scroll','.lib-crumb h1'].some(s=>{const n=document.querySelector(s);return n.scrollWidth>n.clientWidth+1})"
        )
        L('[data-act="sel-doc"]').first.click()
        page.wait_for_timeout(200)
        snap(page, "compact-bar")
        page.keyboard.press("Escape")
        L(".lib-side [data-act=sample]").click()
        page.wait_for_selector("#player .katex")
        page.wait_for_timeout(500)
        page.keyboard.press("s")
        page.wait_for_timeout(150)
        snap(page, "compact-player")
        page.keyboard.press("Escape")
        page.keyboard.press("KeyE")
        page.wait_for_selector("#editor .katex")
        page.wait_for_timeout(300)
        snap(page, "compact-edit")
        say(
            "editor checks",
            page.evaluate(
                """()=>Object.fromEntries(['.ed-head','.ed-toolbar','.ed-paper','#ed-body','.ed-foot'].map(s=>{const n=document.querySelector(s);return [s,[n.scrollWidth,n.clientWidth]]}))"""
            ),
        )
        assert not page.evaluate(
            "['.ed-head','.ed-toolbar','.ed-paper','#ed-body','.ed-foot'].some(s=>{const n=document.querySelector(s);return n.scrollWidth>n.clientWidth+1})"
        )
        page.keyboard.press("Control+Shift+m")
        page.wait_for_selector("dialog[open]")
        snap(page, "compact-dialog")
        assert L(".dialog-foot .primary").is_visible()
        say("small console", errors)


def filedropcheck():
    """Require Windows OLE targets before any picker opens, then check TXT.

    This reads the registration flags only. Explorer drag gestures are checked
    separately so automated runs never move the user's mouse or drop on other apps.
    """
    with desktop("filedrop") as (page, proc, _ctx, _errors):
        main = next(
            h
            for h, cls, name, visible in windows(proc.pid)
            if cls == "Window Class" and name == "提词器" and visible
        )
        prop = ctypes.WinDLL("user32").GetPropW
        prop.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p]
        prop.restype = ctypes.c_void_p

        def check_targets():
            # Use the OLE property only as a diagnostic. Never dereference the
            # returned pointer, which belongs to a different process.
            def registered(h):
                return bool(prop(h, "OleDropTargetInterface"))

            children = []

            def collect(h, _):
                if (
                    win32gui.IsWindowVisible(h)
                    and win32process.GetWindowThreadProcessId(h)[1] == proc.pid
                ):
                    children.append((win32gui.GetClassName(h), registered(h)))

            win32gui.EnumChildWindows(main, collect, None)
            say("OLE registration", registered(main), children)
            assert registered(main) or any(active for _, active in children), (
                "Missing Windows OLE drop target"
            )

        total = page.locator(".lib-total")
        assert total.inner_text() == "0 篇"
        check_targets()
        f = base / "中文讲稿.TXT"
        f.write_text(
            "第一段，山川湖海。\r\n\r\nA&B，2 < 3，α + β = γ。",
            encoding="utf-8",
            newline="",
        )
        page.locator('.lib-card[data-act="import-files"]').click()
        dialog_path(page, proc, f)
        page.wait_for_selector(".lib-row")
        assert total.inner_text() == "1 篇"
        check_targets()
        page.locator('.lib-row [data-act="edit"]').first.click()
        page.wait_for_selector("#editor:not([hidden]) #ed-body p")
        paragraphs = page.locator("#ed-body p").all_text_contents()
        assert paragraphs == ["第一段，山川湖海。", "", "A&B，2 < 3，α + β = γ。"], (
            paragraphs
        )


def filesmoke():
    case = "picker" + str(time.time_ns())[-8:]
    with desktop(case) as (page, proc, _ctx, errors):
        L = page.locator

        def click(sel):
            L(sel).first.click()

        def item(text):
            L(".lib-mi").filter(has_text=text).first.click()

        def choose(path):
            dialog_path(page, proc, path)

        def idle():
            until(
                page,
                "!document.querySelector('dialog').open && !document.querySelector('#library').classList.contains('is-busy')",
                15,
            )

        test = base / case
        page.keyboard.press("Control+o")
        choose(samples / "重心-讲稿.docx")
        idle()
        page.wait_for_selector(".lib-row")
        say("picker word", L(".lib-txt strong").first.inner_text())
        click('.lib-row [data-act="edit"]')
        page.wait_for_selector("#ed-body .katex")
        assert L("#ed-body .katex").count() == 5
        L("#ed-body").focus()
        page.keyboard.press("Control+End")
        page.keyboard.press("Enter")
        click('[data-cmd="image"]')
        choose(base / "math.png")
        until(page, "document.querySelector('#ed-body img')?.naturalWidth>0")
        page.keyboard.press("Control+s")
        page.wait_for_timeout(380)
        click("#ed-export")
        click("#modal .primary")
        choose(test / "课件.html")
        idle()
        assert (test / "课件.html").stat().st_size > 800
        out = read(test / "课件.html")
        say("HTML", out.count("<math"), out.count("data:image/"), len(out))
        assert out.count("<math") >= 5 and out.count("data:image/") == 1
        click("#ed-export")
        L("#modal select").select_option("txt")
        click("#modal .primary")
        choose(test / "课件.txt")
        idle()
        plain = read(test / "课件.txt")
        assert "〔图片〕" in plain and "base64" not in plain and "<span" not in plain
        assert plain.count(r"\(") + plain.count(r"\[") >= 5
        say("Text export", len(plain))
        page.keyboard.press("Escape")
        page.wait_for_selector("#library:not([hidden])")
        click('[data-act="more-menu"]')
        item("备份稿库")
        choose(test / "选取.sqlite3")
        idle()

        with contextlib.closing(
            sqlite3.connect(
                (test / "选取.sqlite3").as_uri() + "?mode=ro&immutable=1", uri=True
            )
        ) as c:
            assert c.execute("pragma quick_check").fetchone()[0] == "ok"
            say("backup size", c.execute("select length(html) from bodies").fetchone())
        click('[data-act="import-menu"]')
        item("迁入旧版")
        choose(base / "legacy/teleprompter.db")
        idle()
        until(page, "document.querySelectorAll('.lib-row:not(.is-dir)').length===3")
        say("migration", L(".lib-total").inner_text(), errors)
        click('[data-act="import-menu"]')
        item("导入文件夹")
        choose(samples)
        idle()
        until(
            page,
            f"document.querySelector('.lib-row.is-dir')?.innerText.includes({json.dumps(samples.name)})",
        )
        say(
            "folder", L(".lib-total").inner_text(), L(".lib-row.is-dir").count(), errors
        )


def realfiles():
    case = "ingest" + str(time.time_ns())[-9:]
    tree = base / "讲义批量测试"
    if not tree.exists():
        for i in range(1, 1001):
            d = tree / f"单元{(i - 1) // 40 + 1:02}"
            if i % 40 == 1:
                d.mkdir(exist_ok=True, parents=True)
            (d / f"第{i:04}讲.md").write_text(
                f"# 流体的连续性 {i}\n\n"
                + (
                    "在封闭系统中，质量守恒。下面我们把截面上的速度和面积代入。\n\n$$ A_1 v_1 = A_2 v_2 $$\n\n"
                    * 16
                )
                + "|区域|速度|\n|---|---|\n|A|1|\n",
                encoding="utf-8",
            )
    assert len(list(tree.rglob("*.md"))) == 1000
    with desktop(case) as (page, proc, _ctx, errors):
        L = page.locator
        L('[data-act="import-menu"]').first.click()
        L(".lib-mi").filter(has_text="导入文件夹").click()
        t = time.perf_counter()
        dialog_path(page, proc, tree)
        until(
            page,
            "document.querySelector('.lib-total').textContent.includes('1,000')",
            420,
        )
        total = time.perf_counter() - t
        say(
            "SPEED INCLUDING PICKER",
            round(total, 3),
            "s",
            L(".lib-row").count(),
            L(".lib-row.is-dir").count(),
            L(".lib-total").text_content(),
        )
        page.wait_for_timeout(450)
        snap(page, "bulk-import")
        assert (
            L(".lib-row:not(.is-dir)").count() == 40
            and L(".lib-row.is-dir").count() == 1
            and not errors
        )
        L('[data-act="open-dir"]').first.click()
        until(page, "document.querySelectorAll('.lib-row.is-dir').length===25")
        L('[data-act="open-dir"]').first.click()
        until(page, "document.querySelectorAll('.lib-row:not(.is-dir)').length===40")
        L('.lib-row [data-act="play"]').first.click()
        until(page, "document.querySelectorAll('#player .katex').length===16")
        assert L("#player table").count() == 1
        say(
            "bulk verification",
            L("#player .katex").count(),
            L("#player table").count(),
            errors,
        )


def native_doccheck():
    """Optional binary DOC fixtures and existing, independently saved DOCX controls."""
    from xml.etree import ElementTree

    samples_dir = Path(os.environ["TP_SAMPLES"]).absolute()
    controls = Path(os.environ["TP_CONTROLS"]).absolute()
    corpus = os.environ.get("TP_DOC_CORPUS")
    fixtures = [
        (samples_dir / "simple.doc", 0, 0),
        (samples_dir / "simple-table.doc", 2, 6),
        (samples_dir / "信息公开申请表.DOC", 15, 43),
    ]
    if corpus:
        fixtures.extend(
            (Path(corpus).absolute() / name, 0, 0)
            for name in ("two_images.doc", "equation.doc")
        )

    def compact(text):
        return "".join(text.replace("\u200b", "").split())

    for no, (sample, rows, cells) in enumerate(fixtures):
        case = f"native-doc-{no}"
        source = sample.read_bytes()
        assert source.startswith(bytes.fromhex("d0cf11e0a1b11ae1"))
        expected = None
        if sample.parent == samples_dir:
            with zipfile.ZipFile(controls / (sample.stem + ".docx")) as z:
                xml = ElementTree.fromstring(z.read("word/document.xml"))
            expected = compact(
                "".join(
                    node.text or ""
                    for node in xml.iter(
                        "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}t"
                    )
                )
            )
            assert expected

        def check(page, selector):
            page.wait_for_selector(selector)
            body = page.locator(selector).first
            if expected:
                assert compact(body.text_content()) == expected, sample.name
                assert body.locator("tr").count() == rows
                assert body.locator("td,th").count() == cells
                if rows == 15:
                    assert body.locator('td[rowspan="12"]').count()
                    assert body.locator("td[colspan]").count()
                    assert body.locator('p[align="center"] strong').count()
                    table = body.locator("table").first
                    widths = table.locator("col").evaluate_all(
                        "cols => cols.map(c => c.style.width)"
                    )
                    assert len(widths) == 7 and widths[0] == "7.14%", widths
                    geometry = table.evaluate("""t => {
                        const cells = [...t.querySelectorAll('td,th')];
                        const label = cells.find(c => c.textContent.trim()==='工作单位');
                        return {
                            width: t.clientWidth,
                            overflow: cells.filter(c => c.scrollWidth > c.clientWidth + 2).length,
                            labelWidth: label.clientWidth,
                            lineHeight: parseFloat(getComputedStyle(label).lineHeight),
                            labelHeight: label.querySelector('p').offsetHeight,
                        };
                    }""")
                    say("Table layout", selector, widths, geometry)
                    assert geometry["overflow"] == 0, geometry
                    if selector.startswith("#editor"):
                        assert geometry["labelHeight"] <= geometry["lineHeight"] + 1
            elif sample.name == "two_images.doc":
                until(page, f"""(() => {{
                    const imgs = document.querySelectorAll('{selector} img');
                    return imgs.length === 2 && [...imgs].every(i =>
                        i.complete && i.naturalWidth > 0 && i.naturalHeight > 0);
                }})()""")
            else:
                page.wait_for_selector(selector + " .katex")
                assert body.locator(".math-bad").count() == 0
                assert body.locator("[data-tex]").first.get_attribute("data-tex") == (
                    "{a}^{n}+{b}^{n}={c}^{n};n>2"
                )

        with desktop(case) as (page, proc, _ctx, _errors):
            assert page.locator(".lib-total").inner_text() == "0 篇"
            page.locator('.lib-card[data-act="import-files"]').click()
            dialog_path(page, proc, sample)
            page.wait_for_selector(".lib-row")
            assert page.locator(".lib-total").inner_text() == "1 篇"
            assert page.locator(".lib-txt strong").first.inner_text() == sample.stem
            page.locator('.lib-row [data-act="edit"]').first.click()
            check(page, "#editor:not([hidden]) #ed-body")
            if rows == 15:
                # A repeated save should preserve valid column widths without
                # accepting absolute lengths, arbitrary styles, or TD widths.
                stable, widths, other = page.evaluate("""async () => {
                    const {cleanHtml} = await import(new URL('./rich.js', location.href).href);
                    const sample = '<table><colgroup style="color:blue">' +
                        ['7.14%', '0%', '125%', '10px', '1.111%', 'calc(4% + 8px)', '100%']
                        .map(w => '<col style="width:' + w + ';color:blue">').join('') +
                        '</colgroup><tbody><tr><td style="width:80%">A</td></tr></tbody></table>';
                    const safe = cleanHtml(sample);
                    const node = document.createElement('div');
                    node.innerHTML = safe;
                    return [safe === cleanHtml(safe),
                        [...node.querySelectorAll('col')].map(c => c.style.width),
                        node.querySelector('colgroup[style],td[style],col[style*=color]') !== null];
                }""")
                assert stable and not other
                assert widths == ["7.14%", "", "", "", "", "", "100%"]
            snap(page, case + "-editor")
            page.keyboard.press("Control+Enter")
            check(page, "#player:not([hidden]) .stage-script")
            if rows == 15:
                page.locator("#p-seek").evaluate("""s => {
                    s.value = '1100';
                    s.dispatchEvent(new Event('input', {bubbles:true}));
                }""")
                page.wait_for_timeout(250)
            snap(page, case + "-player")
        assert sample.read_bytes() == source
        db_path = base / case / "data/library.sqlite3"
        with contextlib.closing(
            sqlite3.connect(db_path.as_uri() + "?mode=ro", uri=True)
        ) as db:
            assert db.execute("PRAGMA quick_check").fetchone()[0] == "ok"
            saved = db.execute("SELECT title,source FROM docs").fetchall()
            assert len(saved) == 1 and saved[0][0] == sample.stem
            assert Path(saved[0][1]) == sample
        say("Native DOC picker, editor, reader, stored source OK", sample.name)


def shutdowncheck():
    with desktop("shutdown") as (page, proc, _ctx, _errors):
        # Simulate closing the window immediately after the last queued IPC write.
        page.evaluate("""()=>{
           for (let i=1;i<=18;i++)window.ipc.postMessage(JSON.stringify({cmd:'setSettings',payload:{speed:200+i}}));
           window.ipc.postMessage(JSON.stringify({cmd:'quit'}));
        }""")
        proc.wait(timeout=18)
        assert proc.returncode == 0
    library = base / "shutdown/data/library.sqlite3"
    assert not (library.parent / "library.sqlite3-journal").exists()
    with contextlib.closing(
        sqlite3.connect(library.as_uri() + "?mode=ro", uri=True)
    ) as db:
        assert db.execute("PRAGMA quick_check").fetchone()[0] == "ok"
        data = json.loads(
            db.execute("select value from preferences where key='settings'").fetchone()[
                0
            ]
        )
        assert data["speed"] == 218
    say("SQLite queue drained", data["speed"])


def authorcheck():
    case = "author" + str(time.time_ns())[-8:]
    with desktop(case) as (page, _proc, _ctx, errors):
        L = page.locator
        kb = page.keyboard

        def key(k, t=130):
            kb.press(k)
            page.wait_for_timeout(t)

        def click(s):
            L(s).first.click()

        def press_menu(s):
            L(".ed-pop button").filter(has_text=s).first.click()
            page.wait_for_timeout(130)

        key("Control+n")
        L("#ed-title").fill("分子生物学 · 第一讲")
        click("#ed-body")
        kb.insert_text("**林奈分类法**")
        key("Control+a")
        click('[data-cmd="markdown"]')
        assert "**林奈分类法**" == L(".md-entry").input_value()
        click(".dialog-foot .primary")
        until(page, "document.querySelector('#ed-body strong, #ed-body b')")
        key("Control+End")
        key("Enter")
        L("#ed-body").evaluate("""target=>{
            const board=document.createElement('canvas');board.width=380;board.height=155;
            const p=board.getContext('2d');p.fillStyle='#147964';p.fillRect(0,0,380,155);
            p.font='26px sans-serif';p.fillStyle='#fff';p.fillText('教学插图示例',50,85);
            const data=new DataTransfer();data.setData('text/html','<p><img src="'+board.toDataURL()+'"></p>');
            target.dispatchEvent(new ClipboardEvent('paste',{bubbles:true,cancelable:true,clipboardData:data}));
        }""")
        until(page, "document.querySelector('#ed-body img')?.naturalWidth===380")
        click("#ed-body img")
        press_menu("50%")
        until(page, "document.querySelector('#ed-body img')?.dataset.width==='50'")
        key("Control+s")
        click("#ed-body img")
        press_menu("删除图片")
        assert L("#ed-body img").count() == 0
        key("Control+z")
        assert L("#ed-body img").count() == 1
        L("#ed-body").focus()
        key("Control+End")
        key("Enter")
        click("[data-cmd=table]")
        click("#modal .primary")
        page.wait_for_selector("#ed-body table")
        click("#ed-body td")
        press_menu("删行")
        assert L("#ed-body tr").count() == 2
        click("#ed-body td")
        press_menu("删列")
        assert L("#ed-body tr").first.locator("th,td").count() == 2
        click("#ed-body td")
        press_menu("删除表格")
        click("#modal .danger")
        assert L("#ed-body table").count() == 0
        key("Control+z")
        assert L("#ed-body table").count() == 1
        L("#ed-body").focus()
        key("Control+End")
        key("Enter")
        key("Control+Shift+m")
        for i in range(L(".snippet-list button").count()):
            L(".tex-entry").fill("")
            L(".snippet-list button").nth(i).click()
            assert L(".eq-preview .katex").count() == 1, L(".tex-entry").input_value()
        L(".tex-entry").fill(r"\frac{")
        click("#modal .primary")
        until(
            page,
            "document.querySelector('#modal[open] .form-error').textContent.includes('语法')",
        )
        key("Escape")
        key("Control+s")
        key("Escape")
        page.wait_for_selector(".lib-row")
        key("Control+f")
        key("ArrowDown")
        assert page.evaluate("!!document.activeElement.closest('.lib-row')")
        key("F2")
        L("#modal input").fill("遗传学基础")
        key("Enter")
        until(
            page,
            "document.querySelector('.lib-txt strong')?.textContent==='遗传学基础'",
        )
        key("Control+f")
        key("ArrowDown")
        key("Control+a")
        assert L('.lib-row [data-act="sel-doc"]').first.is_checked()
        key("Delete")
        page.wait_for_selector("#modal[open] .danger")
        key("Escape")
        assert L(".lib-row").count() == 1
        key("Escape")
        assert not L(".lib-row [data-act=sel-doc]").is_checked()
        click('.lib-row [data-act="edit"]')
        page.wait_for_selector("#ed-body img")
        assert (
            L("#ed-body img").get_attribute("data-width") == "50"
            and L("#ed-body tr").count() == 2
        )
        say(
            "Authoring commands, clipboard, undo, templates and library keys ok", errors
        )


def speedcheck():
    """Exercise the controller through real WebView keyboard and pointer routes."""
    with desktop("speed") as (page, proc, ctx, _errors):
        kb, L = page.keyboard, page.locator
        L('.lib-side [data-act="sample"]').click()
        page.wait_for_selector("#player:not([aria-busy]) .stage-script .katex")
        slider = L("[data-option=speed]")

        def speed():
            return int(L(".p-rate b").inner_text())

        def stable(delay=360):
            expected = speed()
            page.wait_for_timeout(delay)
            assert expected == speed() == int(slider.input_value())
            return expected

        def set_speed(value):
            slider.evaluate(
                "(n,v)=>{n.value=v;n.dispatchEvent(new Event('input',{bubbles:true}))}",
                value,
            )
            assert speed() == value

        assert speed() == 220
        kb.press("=")
        assert speed() == 230
        kb.press("-")
        kb.press("Control+=")
        assert speed() == 220
        L(".p-faster").click()
        assert speed() == 230
        L(".p-slower").focus()
        kb.press("Enter")
        assert speed() == 220
        # The system can send auto-repeat almost immediately. These events
        # must not count as taps or re-arm the delay.
        page.evaluate("""()=>{
          for(let i=0;i<30;i++)window.dispatchEvent(new KeyboardEvent('keydown',{
            key:'=',code:'Equal',bubbles:true,cancelable:true,repeat:i>0
          }));
          window.dispatchEvent(new KeyboardEvent('keyup',{key:'=',code:'Equal'}));
        }""")
        assert stable() == 230
        kb.down("NumpadSubtract")
        page.wait_for_timeout(670)
        kb.up("NumpadSubtract")
        assert 150 < stable() < 214
        assert L("#p-seek").input_value() == "0"
        assert L(".p-flag").inner_text() == "已暂停"
        start = speed()
        b = L(".p-faster").bounding_box()
        page.mouse.move(b["x"] + b["width"] / 2, b["y"] + b["height"] / 2)
        page.mouse.down()
        page.mouse.move(10, 180)
        page.wait_for_timeout(650)
        page.mouse.up()
        assert stable() > start + 15
        set_speed(220)
        kb.down("=")
        kb.down("-")
        kb.up("=")
        page.wait_for_timeout(600)
        kb.up("-")
        assert stable() < 215
        kb.down("=")
        page.evaluate("window.dispatchEvent(new Event('blur'))")
        stable(550)
        kb.up("=")
        kb.press("s")
        slider.click()
        assert slider.evaluate("n=>document.activeElement===n")
        set_speed(219)
        kb.press("ArrowRight")
        assert speed() == 220 and L("#p-seek").input_value() == "0"
        kb.press("Escape")
        kb.press("ArrowRight")
        assert speed() == 220 and int(L("#p-seek").input_value()) > 0
        kb.press("Home")
        kb.press("s")
        set_speed(698)
        kb.press("NumpadAdd")
        assert speed() == 700
        set_speed(4)
        kb.press("-")
        assert speed() == 2
        L("#p-defaults").click()
        assert speed() == 220
        kb.press("Escape")
        kb.press("/")
        L('[data-bind="faster"]').click()
        kb.press("Shift+q")
        L(".dialog-foot .primary").click()
        page.wait_for_selector("dialog[open]", state="hidden")
        kb.press("=")
        assert speed() == 220
        kb.down("Shift")
        kb.down("q")
        kb.up("Shift")
        page.wait_for_timeout(670)
        kb.up("q")
        remapped = stable()
        assert remapped > 235
        say("Speed controls, hold, blur, limits and rebound key", remapped)

        main_hwnd = next(
            w[0]
            for w in windows(proc.pid)
            if w[1] == "Window Class" and w[2] == "提词器"
        )
        kb.press("m")
        for _ in range(100):
            if any("mirror.html" in tab.url for tab in ctx.pages):
                break
            page.wait_for_timeout(120)
        out = next(tab for tab in ctx.pages if "mirror.html" in tab.url)
        out.wait_for_selector(".stage .katex", timeout=16000)
        out.keyboard.press("Space")
        until(page, "Number(document.querySelector('#p-seek').value)>0")
        assert win32process.GetWindowThreadProcessId(main_hwnd)[1] == proc.pid
        win32gui.ShowWindow(main_hwnd, win32con.SW_MINIMIZE)
        try:
            page.wait_for_timeout(300)
            assert win32gui.IsIconic(main_hwnd)
            pos = int(L("#p-seek").input_value())
            out.keyboard.down("NumpadAdd")
            page.wait_for_timeout(700)
            out.keyboard.down("Control")
            out.keyboard.up("NumpadAdd")
            out.keyboard.up("Control")
            page.wait_for_timeout(200)
            remote = stable()
            assert remote > remapped + 15
            assert int(L("#p-seek").input_value()) > pos
            out.keyboard.press("Space")
            until(page, "document.querySelector('.p-flag').textContent==='已暂停'")
            page.wait_for_timeout(200)
            assert L(".stage-script").evaluate("x=>x.style.transform") == out.locator(
                ".stage-script"
            ).evaluate("x=>x.style.transform")
        finally:
            win32gui.ShowWindow(main_hwnd, win32con.SW_RESTORE)
        out.keyboard.down("NumpadSubtract")
        page.wait_for_timeout(600)
        with out.expect_event("close", timeout=8000):
            out.keyboard.down("m")
        page.wait_for_timeout(200)
        stopped = stable(730)
        assert stopped < remote - 15
        say("Mirror speed, modifier release and close", remote, stopped)
    dbfile = base / "speed/data/library.sqlite3"
    with contextlib.closing(
        sqlite3.connect(dbfile.as_uri() + "?mode=ro", uri=True)
    ) as db:
        stored = json.loads(
            db.execute("select value from preferences where key='settings'").fetchone()[
                0
            ]
        )
        assert stored["speed"] == stopped and stored["keys"]["faster"] == "Shift+KeyQ"


def smoothcheck():
    """Track the actual text, not only the number on the control bar."""
    with desktop("motion") as (page, _proc, _ctx, _errors):
        kb, L = page.keyboard, page.locator
        kb.press("Control+n")
        L("#ed-title").fill("调速跟随测试")
        L("#ed-body").focus()
        # One long paragraph keeps text density constant for the comparison.
        kb.insert_text("四时风物春夏秋冬山川湖海日月星辰" * 32)
        kb.press("Control+Enter")
        page.wait_for_selector("#player:not([hidden]):not([aria-busy]) .stage-script p")
        kb.press("Space")
        page.wait_for_timeout(350)
        points = page.evaluate("""async()=>{
          const rate=document.querySelector('.p-rate b');
          const text=document.querySelector('.stage-script');
          const next=()=>new Promise(requestAnimationFrame);
          const key=type=>window.dispatchEvent(new KeyboardEvent(type,{
            key:'=',code:'Equal',bubbles:true,cancelable:true
          }));
          const samples=[], start=await next();
          let down=0, up=0;
          while(!up||performance.now()-up<780){
            const t=await next();
            if(!down&&t-start>=600){key('keydown');down=t;}
            if(down&&!up&&t-down>=1000){key('keyup');up=t;}
            samples.push([t-start,-new DOMMatrix(text.style.transform).m42,Number(rate.textContent)]);
          }
          return samples;
        }""")
        kb.press("Space")
        changed = next(i for i, row in enumerate(points) if row[2] != 220)
        assert points[changed][2] == 230
        assert all(b[1] >= a[1] and b[2] >= a[2] for a, b in itertools.pairwise(points))
        final = points[-1][2]
        assert 268 <= final <= 282
        assert all(row[2] == final for row in points if row[0] > points[-1][0] - 500)

        def px_per_second(rows):
            a, b = rows[0], rows[-1]
            return 1000 * (b[1] - a[1]) / (b[0] - a[0])

        before = px_per_second(points[:changed])
        after = px_per_second([row for row in points if row[0] > points[-1][0] - 425])
        say(
            "SPEED MOTION",
            len(points),
            "frames",
            220,
            "to",
            final,
            "before/after px/s",
            round(before, 3),
            round(after, 3),
        )
        assert before > 0 and abs(after / before - final / 220) < 0.04
        assert L(".p-flag").inner_text() == "已暂停"


def pacecheck():
    with desktop("pace") as (page, _proc, _ctx, _errors):
        kb = page.keyboard
        L = page.locator
        kb.press("Control+n")
        L("#ed-title").fill("定速读稿")
        L("#ed-body").focus()
        kb.insert_text("山川湖海" * 6)
        kb.press("Control+Enter")
        page.wait_for_selector("#player:not([hidden]) .stage-script p")
        kb.press("s")
        assert L(".p-drawer").is_visible()
        L("[data-option=speed]").evaluate(
            "n=>{n.value='360';n.dispatchEvent(new Event('input',{bubbles:true}))}"
        )
        kb.press("Escape")
        assert "00:04" in L("#p-left").inner_text()
        start = time.monotonic()
        kb.press("Space")
        until(page, "document.querySelector('.p-flag').textContent==='提词中'")
        until(
            page,
            "document.querySelector('#p-seek').value==='10000' && document.querySelector('.p-flag').textContent==='已读完'",
            9,
        )
        elapsed = time.monotonic() - start
        say("PACING", round(elapsed, 3), "s for 24 Han characters at 360 per minute")
        assert 3.65 < elapsed < 5.7
        assert "00:00" in L("#p-left").inner_text()
        assert L("#p-progress").inner_text() == "100%"
        kb.press("Home")
        assert L(".p-flag").inner_text() == "已暂停"
        kb.down("ArrowDown")
        until(page, "document.querySelector('#p-seek').value==='10000'")
        kb.up("ArrowDown")
        assert L(".p-flag").inner_text() == "已读完"
        kb.press("Space")
        page.wait_for_timeout(240)
        assert 0 < int(L("#p-seek").input_value()) < 5000
        kb.press("Space")
        kb.press("Escape")
        page.wait_for_selector("#library:not([hidden])")
        L("[data-view=recent]").click()
        until(
            page,
            "document.querySelector('.lib-crumb h1').textContent.includes('最近提词') && !!document.querySelector('.lib-prog')",
        )
        assert L(".lib-row").count() == 1


def draftcheck():
    with desktop("drafts") as (page, _proc, _ctx, _errors):
        kb = page.keyboard
        L = page.locator
        kb.press("Control+n")
        L("#ed-title").fill("空白提纲")
        kb.press("Control+Enter")
        until(
            page,
            "document.querySelector('#toasts').innerText.includes('请输入正文') || document.querySelector('#toasts').innerText.includes('请先输入正文')",
        )
        assert L("#editor").is_visible()
        kb.press("Control+s")
        until(page, "document.querySelector('#ed-save-status').innerText==='已保存'")
        kb.press("Escape")
        page.wait_for_selector(".lib-row")
        L(".lib-row .lib-btn.primary").first.click()
        until(
            page, "document.querySelector('#toasts').innerText.includes('还没有正文')"
        )
        assert L("#editor").is_visible()
        L("#ed-body").focus()
        kb.insert_text("原有内容。")
        kb.press("Control+s")
        until(page, "document.querySelector('#ed-save-status').innerText==='已保存'")
        # Simulate a newer saved revision while the editor has a copy.
        page.evaluate("""async()=>{
          const {call}=await import('./bridge.js');
          const id=(await call('list',{})).items[0].id;
          const old=await call('get',{id});
          await call('save',{...old,title:'已保留的不同版本',html:'<p>另一处的修改。</p>'});
        }""")
        L("#ed-body").focus()
        kb.press("Control+End")
        kb.insert_text("我的修改。")
        kb.press("Control+s")
        until(
            page,
            "document.querySelector('#ed-save-status').textContent.includes('保全')",
        )
        assert "我的修改。" in L("#ed-body").inner_text()
        L("#ed-save-status").click()
        page.wait_for_selector("#modal[open]")
        L("#modal .primary").click()
        until(page, "document.querySelector('#ed-save-status').innerText==='已保存'")
        kb.press("Escape")
        until(page, "document.querySelectorAll('.lib-row:not(.is-dir)').length===2")
        bodies = page.evaluate("""async()=>{
            const {call}=await import('./bridge.js');
            const page=await call('list',{});
            return Promise.all(page.items.map(async item=>(await call('get',{id:item.id})).html));
        }""")
        assert (
            len(bodies) == 2
            and any("我的修改。" in h for h in bodies)
            and any("另一处的修改。" in h for h in bodies)
        )
        say("Title-only draft and conflicting saves preserved")


CASES = {
    "themecheck": themecheck,
    "draftcheck": draftcheck,
    "authorcheck": authorcheck,
    "speedcheck": speedcheck,
    "smoothcheck": smoothcheck,
    "pacecheck": pacecheck,
    "docflow": docflow,
    "pastecheck": pastecheck,
    "panelcheck": panelcheck,
    "playercheck": playercheck,
    "persistence": persistence,
    "bigcheck": bigcheck,
    "smallcheck": smallcheck,
    "filedropcheck": filedropcheck,
    "filesmoke": filesmoke,
    "realfiles": realfiles,
    "shutdowncheck": shutdowncheck,
    "native_doccheck": native_doccheck,
}


def main():
    global base, binary, samples
    if sys.platform != "win32" or not __debug__:
        raise RuntimeError("Run these tests on Windows without -O")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=root / "dist/提词器/提词器.exe")
    parser.add_argument("--scratch", type=Path, help="Override scratch directory")
    parser.add_argument(
        "--corpus",
        type=Path,
        help="Optional directory of the three original local Word regression samples",
    )
    parser.add_argument("--cases", nargs="+", choices=list(CASES))
    args = parser.parse_args()
    from build import environment

    scratch = environment(args.scratch)
    base = Path(tempfile.mkdtemp(prefix="desktop-", dir=scratch))
    binary = args.binary.absolute()
    samples = args.corpus.absolute() if args.corpus else base / "用于测试的文档"
    if not binary.is_file():
        raise FileNotFoundError(binary)
    say("Isolated test folder", base, "binary", binary)
    # Real DOC samples are supplied separately. Default tests need no corpus.
    selection = args.cases or [name for name in CASES if name != "native_doccheck"]
    fixtures()
    if any(n in selection for n in ("bigcheck", "smallcheck")):
        seed_library()
    results = {}
    for name in selection:
        try:
            CASES[name]()
            results[name] = "ok"
            say("SUCCESS", name)
        except Exception:  # noqa: BLE001 - log the traceback and run independent checks
            traceback.print_exc()
            results[name] = "failed"
            say("FAIL", name)
    (base / "result.json").write_text(
        json.dumps(results, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    raise SystemExit(int("failed" in results.values()))


if __name__ == "__main__":
    main()

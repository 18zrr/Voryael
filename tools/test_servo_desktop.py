"""Verify Browser on a standalone ISO through QEMU input and framebuffer pixels."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from data_image import create_data_image
import tempfile
import threading
import time
import sqlite3

from test_desktop_polish import boot, fixture_file


class Fixture(BaseHTTPRequestHandler):
    body = (b"<!doctype html><style>body{margin:0;min-height:100vh;background:#a53245}</style>"
                b"<script>addEventListener('click',()=>document.body.style.background='#275bd6');"
                b"addEventListener('keydown',event=>{if(event.key==='k')"
                b"document.body.style.background='#2ac794'})</script>")
    def do_GET(self):
        body = self.body
        path = self.path.split("?", 1)[0]
        if path == "/cancel.html":
            body = body.replace(b"#a53245", b"#448822")
        elif path == "/error.html":
            body = body.replace(b"#a53245", b"#664488")
        elif path == "/preferences":
            body = (b"<!doctype html><style>body{height:400vh}html{background:#ff0066}"
                    b"@media(prefers-reduced-motion:reduce){html{background:#118855}}</style>"
                    b"<script>addEventListener('scroll',()=>document.documentElement.style.backgroundColor="
                    b"scrollY>0?'#0066ff':'')</script>")
        count = self.server.counts.get(path, 0) + 1
        self.server.counts[path] = count
        slow = path == "/cancel.html" and count == 2
        failed = path == "/error.html" and count == 2
        self.send_response(404 if failed else 200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if slow:
            self.server.waiting.set()
            self.server.resume.wait(timeout=10)
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def log_message(self, *_):
        pass


def expect_page(vm, color):
    until = time.monotonic() + 40
    while True:
        image = vm.shot()
        x, y = image.width // 2, image.height // 2
        if image.getpixel((x + 60, y + 30)) == color:
            return x, y
        if time.monotonic() >= until:
            raise RuntimeError(f"Expected page color {color}; got {image.getpixel((x + 60, y + 30))}; "
                               + (vm.work / "serial").read_text(errors="replace")[-1400:])


def enter_address(vm, shortcut, address):
    names = {":": "shift-semicolon", "/": "slash", ".": "dot", "-": "minus"}
    vm.keys(shortcut, *(names.get(c, c) for c in address), "ret")


def exercise(iso, work, memory, cpus=1):
    machine = ["-m", str(memory), "-cpu", "max", "-smp", str(cpus)]
    disk = work / "scratch.img"
    create_data_image(disk, 32)
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.counts = {}
        server.waiting, server.resume = threading.Event(), threading.Event()
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            with boot(iso, work, disk, machine, nic="user,model=e1000") as vm:
                assert f"[smp] online={cpus}\n" in (work / "serial").read_text() or cpus == 1
                started = time.monotonic()
                vm.launch("browser")
                expect_page(vm, (25, 32, 51))
                print(f"Launchpad shortcut to first start-page sample: {time.monotonic() - started:.2f} s")
                address = f"http://10.0.2.2:{server.server_port}/article.html"
                enter_address(vm, "ctrl-l", address)
                x, y = expect_page(vm, (165, 50, 69))
                vm.click(x, y)
                expect_page(vm, (39, 91, 214))
                vm.keys("k")
                expect_page(vm, (42, 199, 148))
                vm.keys("ctrl-d", "ctrl-s", "ctrl-t")
                expect_page(vm, (25, 32, 51))
                vm.keys("ctrl-tab")
                expect_page(vm, (42, 199, 148))
                vm.keys("ctrl-r")
                expect_page(vm, (165, 50, 69))
                # The solid response covers the complete content area. Locate
                # its bounds without assuming the firmware's desktop resolution.
                im = vm.shot()
                color = (165, 50, 69)
                right = max(i for i in range(im.width) if im.getpixel((i, y + 30)) == color)
                top = min(i for i in range(im.height) if im.getpixel((x + 60, i)) == color)
                vm.click(right - 60, top - 96)  # maximize
                expect_page(vm, color)
                until = time.monotonic() + 15
                while vm.shot().getpixel((32, 200)) != color:
                    if time.monotonic() > until:
                        raise RuntimeError("Browser did not repaint its maximized viewport")
                vm.click(im.width - 22, 18)
                vm.launch("browser")
                expect_page(vm, (25, 32, 51))
                vm.launch("explorer")
                vm.keys("ctrl-l", "ctrl-a", "slash", "shift-d", *"ownloads", "ret", "ret")
                expect_page(vm, color)
                print("PASS: launcher, guest HTTP, frame, DOM input, tabs, reload, maximize, close and reopen")
                print("PASS: Explorer opened the downloaded HTML in Browser")
                # Exercise a second download to the same name and then navigate
                # via Search; origin changes must not grant access to the disk.
                vm.click(x, y)
                expect_page(vm, (39, 91, 214))
                enter_address(vm, "ctrl-l", address)
                expect_page(vm, color)
                vm.keys("ctrl-s")
                slow = address.replace("article.html", "cancel.html")
                enter_address(vm, "meta_l-spc", slow)
                expect_page(vm, (68, 136, 34))
                vm.keys("ctrl-s")
                assert server.waiting.wait(10), "Download did not reach the server"
                vm.keys("ctrl-s")
                server.resume.set()
                enter_address(vm, "ctrl-l", address.replace("article.html", "error.html"))
                expect_page(vm, (102, 68, 136))
                vm.keys("ctrl-s")
                until = time.monotonic() + 15
                while server.counts.get("/error.html", 0) < 2:
                    if time.monotonic() >= until: raise AssertionError("Error download did not run")
                    time.sleep(.1)
            assert fixture_file(disk, "Downloads/article.html") == Fixture.body
            assert fixture_file(disk, "Downloads/1-article.html") == Fixture.body
            for name in ("cancel.html", "error.html"):
                try:
                    fixture_file(disk, "Downloads/" + name)
                except AssertionError as e:
                    if "File missing" not in str(e): raise
                else:
                    raise AssertionError(f"Unexpected download: {name}")
            with sqlite3.connect(":memory:") as db:
                db.deserialize(fixture_file(disk, "BrowserData/browser.sqlite"))
                for table in ("bookmarks", "history"):
                    assert db.execute(f"SELECT count(*) FROM {table} WHERE url=?", (address,)).fetchone() == (1,)
            print("PASS: downloaded bytes and persisted bookmark/history on the guest volume")
            for attached in (disk, None):
                with boot(iso, work, attached, machine, nic="user,model=e1000") as vm:
                    vm.launch("browser")
                    expect_page(vm, (25, 32, 51))
                    if attached is None:
                        enter_address(vm, "ctrl-l", address)
                        expect_page(vm, (165, 50, 69))
                        vm.keys("ctrl-d")
                    vm.keys("ctrl-b")
                    expect_page(vm, (18, 24, 41))
                    vm.keys("tab", "ret")
                    expect_page(vm, (165, 50, 69))
            print("PASS: saved bookmark reopened after reboot and in a diskless session")
            with boot(iso, work, None, machine, nic="user,model=e1000") as vm:
                address = f"http://10.0.2.2:{server.server_port}/preferences"
                enter_address(vm, "meta_l-spc", address)
                x, y = expect_page(vm, (255, 0, 102))
                vm.move(x, y)
                for direction, color in [("down", (0, 102, 255)), ("up", (255, 0, 102))]:
                    for down in (True, False):
                        vm.cmd("input-send-event", events=[{"type": "btn", "data": {
                            "button": "wheel-" + direction, "down": down}}])
                    expect_page(vm, color)
                vm.keys("meta_l-spc", *"appearance", "ret", "m")
                enter_address(vm, "meta_l-spc", address)
                expect_page(vm, (17, 136, 85))
            print("PASS: cold Search URL, wheel scrolling and CSS reduced-motion preference on navigation")
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("--memory", type=int, default=512)
    parser.add_argument("--cpus", type=int, default=1)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        exercise(args.iso.resolve(), Path(work), args.memory, args.cpus)

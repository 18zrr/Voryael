"""Interrupt an installed Browser request on a dual-NAT QEMU snapshot.

Two independent NAT networks expose the same loopback HTTP endpoint.
Check both the rendered pages and the request paths on the two virtual
cables so a successful fetch over the wrong interface cannot pass.
"""

import argparse
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from test_desktop_polish import boot
from test_installer import FIRST_PASSWORD, wait
from test_servo_desktop import enter_address, expect_page


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        palette = {"/primary": "45568a", "/backup": "235943", "/again": "7e4153"}
        if self.path == "/interrupt":
            self.server.waiting.set()
            self.server.release.wait(timeout=60)
            self.close_connection = True
            return
        if self.path not in palette:
            self.send_error(404)
            return
        body = (
            f"<!doctype html><style>body{{margin:0;min-height:100vh;background:#{palette[self.path]};color:white}}</style>"
            f"<h1>Browser test: {self.path[1:]}</h1>"
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


def navigate(vm, work, server):
    base = f"http://10.0.2.2:{server.server_port}/"

    def page(name, color):
        enter_address(vm, "ctrl-l", base + name)
        expect_page(vm, color)
        vm.shot().save(work / (name + ".png"))

    vm.enter("alice")
    vm.enter(FIRST_PASSWORD)
    wait(work, "voryael> ")
    vm.keys("meta_l-ret")
    wait(work, "DHCP lease acquired", 2, timeout=15)
    vm.enter("net list")
    vm.launch("browser")
    expect_page(vm, (25, 32, 51))
    page("primary", (69, 86, 138))
    enter_address(vm, "ctrl-l", base + "interrupt")
    assert server.waiting.wait(timeout=15), "request never reached server"
    vm.hmp("set_link nic1 off")
    wait(work, "[net] 1 link down", timeout=5)
    page("backup", (35, 89, 67))
    server.release.set()
    vm.hmp("set_link nic1 on")
    wait(work, "DHCP lease acquired", 3, timeout=15)
    page("again", (126, 65, 83))


def verify(disk, work, tcg=False):
    if not disk.is_file() or disk.is_symlink() or "," in str(disk):
        raise ValueError("use a regular, stopped QA image")
    work.mkdir(parents=True)
    args = ["-m", "2048", "-snapshot", "-accel", "tcg" if tcg else "kvm", "-cpu", "max" if tcg else "host"]
    captures = {}
    for i, model in enumerate(["e1000e", "virtio-net-pci"]):
        captures[model] = work / (model + ".pcap")
        args += [
            "-netdev",
            f"user,id=lan{i},net=10.0.2.0/24,dhcpstart=10.0.2.{15 + i}",
            "-device",
            f"{model},netdev=lan{i},id=nic{i},mac=52:54:00:12:34:0{i + 1}",
            "-object",
            f"filter-dump,id=cap{i},netdev=lan{i},file={captures[model]}",
        ]

    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.waiting, server.release = threading.Event(), threading.Event()
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            with boot(
                None,
                work,
                disk,
                args,
                boot_media=["-boot", "c"],
                rtc="base=utc",
                prompt=b"Voryael Login",
                boot_timeout=120,
            ) as vm:
                try:
                    navigate(vm, work, server)
                except Exception:
                    vm.shot().save(work / "failure.png")
                    raise
        finally:
            server.release.set()
            server.shutdown()
            thread.join()

    for model, path in captures.items():
        capture = path.read_bytes()
        for request in ("primary", "interrupt", "backup", "again"):
            observed = f"GET /{request} HTTP/".encode() in capture
            expected = "e1000e" if request == "backup" else "virtio-net-pci"
            print(model, request, observed)
            assert observed == (model == expected), (model, request)
    print(
        "PASS: Browser switched to E1000e after link loss and back to VirtIO after DHCP"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("disk", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--tcg", action="store_true")
    opts = parser.parse_args()
    verify(opts.disk, opts.work, opts.tcg)

"""Voryael NIC gates. Use disposable snapshots and the real guest stack."""

import argparse
import hashlib
import json
import os
import random
import re
import shutil
import socket
import subprocess
import threading
import time
from contextlib import contextmanager
from pathlib import Path

from servo_network_test import verify_guest_fetch
from qemu_cpu import CpuTime
from system_update import ESP, digest, extra_bytes
from test_desktop_polish import boot
from test_graphics_stage import serial
from test_installer import FIRST_PASSWORD, wait


@contextmanager
def guest(
    disk, work, models, prompt=b"Voryael Login", rtc="base=utc", forward="", peer=None,
    open_terminal=True,
):
    if disk.is_symlink() or not disk.is_file() or "," in str(disk):
        raise ValueError("use a regular, stopped QA image")
    work.mkdir(parents=True, exist_ok=True)
    args = [
        "-m",
        "2048",
        "-snapshot",
        "-drive",
        f"file={disk},format=raw,if=ide,index=0",
    ]
    args += ["-cpu", "max"] if opts.tcg else ["-accel", "kvm", "-cpu", "host"]
    for i, model in enumerate(models):
        backend = f"user,id=lan{i},net=10.0.{i + 2}.0/24{forward}"
        if peer:
            i = peer[0]
            backend = f"socket,id=lan{i},{peer[1]}"
        args += [
            "-netdev",
            backend,
            "-device",
            f"{model},netdev=lan{i},id=nic{i},mac=52:54:00:12:34:{86 + i:02x}",
        ]
    with boot(
        None,
        work,
        None,
        args,
        boot_media=["-boot", "c"],
        prompt=prompt,
        rtc=rtc,
        boot_timeout=120,
        open_terminal=open_terminal,
    ) as vm:
        if prompt == b"Voryael Login":
            vm.enter("alice")
            vm.enter(FIRST_PASSWORD)
            wait(work, "voryael> ")
            if open_terminal:
                vm.keys("meta_l-ret")
        yield vm


def desktop(models):
    work = opts.work / "-".join(models)
    with guest(opts.disk, work, models) as vm:
        if models == ["vmxnet3"]:
            vm.enter("net")
            log = serial(vm)
            assert "VMXNET3 unsupported" in log and "No interfaces registered" in log
            assert "DHCP lease acquired" not in log
            print("PASS: VMXNET3 identified, unsupported, no false link")
            return
        wait(work, "DHCP lease acquired", len(models), timeout=12)
        vm.enter("net")
        log = serial(vm)
        for i, model in enumerate(models):
            driver = "virtio-net" if model.startswith("virtio") else model.split("-")[0]
            assert f"[net] {i} {driver} registered" in log, log[-1200:]
            assert f"10.0.{2 + i}.15/" in log, log[-1200:]
        first = 1 if len(models) == 2 else 0
        assert f"ip: 10.0.{2 + first}.15" in log, log[-1200:]
        vm.enter(f"ping 10.0.{2 + first}.2")
        wait(work, "Reply from", timeout=5)
        vm.hmp(f"set_link nic{first} off")
        wait(work, f"[net] {first} link down", timeout=5)
        vm.enter("net")
        expect = "10.0.2.15" if len(models) == 2 else "0.0.0.0"
        assert f"ip: {expect}" in serial(vm)[len(log) :], serial(vm)[-1300:]
        vm.hmp(f"set_link nic{first} on")
        wait(work, "DHCP lease acquired", len(models) + 1, timeout=15)
        if len(models) == 2:
            vm.enter("ping 10.0.2.2")
            wait(work, "Reply from 10.0.2.2", timeout=5)
            vm.enter("net priority 0 99")
            vm.enter("net")
            assert "ip: 10.0.2.15" in serial(vm).rsplit("mac: ", 1)[-1]
            vm.enter("ping 10.0.3.2")
            wait(work, "Reply from 10.0.3.2", 2, timeout=5)
        if models == ["virtio-net-pci"]:
            vm.enter("net static 0 10.0.2.17/24 10.0.2.2 10.0.2.3")
            assert "10.0.2.17/24" in serial(vm), serial(vm)[-1200:]
            vm.enter("ping 10.0.2.2")
            wait(work, "Reply from", 2, timeout=5)
            vm.enter("net dhcp 0")
            wait(work, "DHCP lease acquired", 3, timeout=10)
            vm.enter("wifi scan")
            assert "No supported Intel Gen3 adapter" in serial(vm)
            vm.enter("nslookup example.com")
            wait(work, "example.com A ", timeout=12)
            vm.keys("meta_l-spc", *"network", "ret")
            time.sleep(0.6)
            vm.shot().save(work / "network.png")
            vm.click(445, 402)
            wait(work, "[net] 0 link down", 2, timeout=5)
            vm.click(445, 402)
            wait(work, "DHCP lease acquired", 4, timeout=10)
            vm.click(750, 467)
            wait(work, "Wi-Fi network", timeout=5)
            vm.enter("test")
            wait(work, "Wi-Fi security", timeout=5)
            vm.enter("2")
            wait(work, "Wi-Fi password", timeout=5)
            canary = "maskedinput"
            vm.keys(*canary)
            vm.shot().save(work / "masked.png")
            vm.keys("ret")
            time.sleep(0.5)
            assert canary not in serial(vm)
            vm.shot().save(work / "returned.png")
        print("PASS:", models, "DHCP, ICMP, link down/up", flush=True)


def isolated():
    """Two guests on one point-to-point Ethernet, no router or host DHCP."""
    with socket.socket() as reserve:
        reserve.bind(("127.0.0.1", 0))
        address = "127.0.0.1:" + str(reserve.getsockname()[1])
    a, b = opts.work / "peer-a", opts.work / "peer-b"
    with (
        guest(opts.disk, a, ["virtio-net-pci"], peer=(0, "listen=" + address)) as left,
        guest(opts.disk, b, ["e1000e"], peer=(1, "connect=" + address)) as right,
    ):
        for i, vm in enumerate((left, right), 1):
            vm.enter(f"net static 0 192.168.7.{i}/24 0.0.0.0 0.0.0.0")
            assert f"192.168.7.{i}/24" in serial(vm), serial(vm)[-800:]
        left.enter("ping 192.168.7.2")
        wait(a, "Reply from 192.168.7.2", timeout=6)
        right.enter("ping 192.168.7.1")
        wait(b, "Reply from 192.168.7.1", timeout=6)
        left.enter("traceroute 192.168.7.2")
        wait(a, "1  192.168.7.2", timeout=15)
        right.enter("net static 0 192.168.7.2/24 10.1.1.1 0.0.0.0")
        wait(b, "Invalid address or off-link gateway", timeout=5)
        left.enter("ping 192.168.7.2")
        wait(a, "Reply from 192.168.7.2", 2, timeout=6)
    print(
        "PASS: isolated Ethernet, static addresses, bidirectional ICMP, one hop and invalid route refusal"
    )


def installer(iso):
    """No target disk. Exercise the normal setup UI and credential boundary."""
    work = opts.work / "setup"
    work.mkdir(parents=True, exist_ok=True)
    args = ["-cpu", "max"] if opts.tcg else ["-accel", "kvm", "-cpu", "host"]
    with boot(
        iso,
        work,
        None,
        ["-m", "1024", *args],
        nic="user,model=virtio-net-pci",
        prompt=b"Welcome to Voryael",
    ) as vm:
        wait(work, "DHCP lease acquired", timeout=12)
        vm.keys("ret", "ret")
        wait(work, "NetworkScreen", timeout=5)
        vm.shot().save(work / "network.png")
        vm.keys("3")
        wait(work, ": Wi-Fi\n", timeout=5)
        vm.keys("1")
        vm.shot().save(work / "no-radio.png")
        vm.keys("2")
        wait(work, "Hidden network", timeout=5)
        vm.enter("test")
        vm.keys("2")
        wait(work, "Wi-Fi password", timeout=5)
        vm.keys(*"secretcanary")
        vm.shot().save(work / "masked.png")
        vm.keys("esc", "esc")
        wait(work, "NetworkScreen", 2, timeout=5)
        assert "secretcanary" not in serial(vm)
        vm.keys("5")
        wait(work, "[net] 0 link down", timeout=5)
        wait(work, "No destination disk", timeout=5)
    print(
        "PASS: installer DHCP before network screen, radio absent, masked input and cancellation"
    )


def packages():
    """Run the Browser save and guest package verifier on a private disk.

    A loopback HTTP fixture tests the binary hand-off separately from TLS.
    No fixture CA, key or URL goes into production builds.
    """
    import tempfile
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    from test_servo_desktop import enter_address, expect_page
    from test_update_stage import cmd, sign

    work = (opts.work / "packages").resolve()
    work.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        keys = Path(tmp)
        root = sign("keygen", keys / "root")
        delegate = sign("keygen", keys / "package")
        expires = int(time.time()) + 86400
        sign("delegate", keys / "root", delegate, "packages", 1, expires, keys / "cert")
        (work / "manifest.json").write_text(
            '[{"name":"network-test","version":1,"files":{"note":"note"}}]'
        )
        (work / "note").write_text("Downloaded package readback")
        sign(
            "sign",
            keys / "package",
            keys / "cert",
            work / "manifest.json",
            work / "update.vup",
            1,
            expires,
            "Browser download",
        )
    binary = work / "system.bin"
    cmd(
        "make",
        "-C",
        "kernel",
        "image-limine",
        f"BUILD_DIR={work}/obj",
        f"LIMINE_IMAGE={binary}",
        "CARGO_BUILD_FLAGS=--locked --features installed-system",
        env=dict(os.environ, VORYAEL_UPDATE_ROOT=root),
    )
    disk = work / "desk.img"
    shutil.copyfile(opts.disk, disk)
    cmd("mcopy", "-o", "-i", f"{disk}@@{ESP}", binary, "::system.bin")
    requests = [threading.Event(), threading.Event()]
    body = (work / "update.vup").read_bytes()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path != "/update.vup":
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            requests[int(requests[0].is_set())].set()

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            with guest(disk, work, ["virtio-net-pci"]) as vm:
                vm.enter("browser")
                expect_page(vm, (25, 32, 51))
                enter_address(
                    vm, "ctrl-l", f"http://10.0.2.2:{server.server_port}/update.vup"
                )
                assert requests[0].wait(15)
                time.sleep(1)
                vm.keys("ctrl-s")
                assert requests[1].wait(15), (
                    "Download did not fetch the selected binary"
                )
                time.sleep(1)
                vm.shot().save(work / "saved.png")
                vm.keys("meta_l-ret")
                vm.enter("pkg downloads")
                wait(work, "staged readback verified", timeout=15)
                vm.enter("pkg commit")
                wait(work, "Committed package set 1", timeout=10)
                vm.enter("pkg read network-test/note")
                wait(work, "Downloaded package readback", timeout=10)
                vm.enter("pkg downloads")
                wait(work, "Stale sequence or signing epoch", timeout=8)
        finally:
            server.shutdown()
            thread.join()
    print(
        "PASS: Browser binary save, signed package verification, commit, readback and replay refusal"
    )


def profiles(iso):
    """Interoperate with an independently sealed transfer on a fresh test disk.

    Requires host libsodium and OpenSSL 3.2+. No wireless device or association
    is emulated. Only this test's newly installed disk is ever modified.
    """
    import ctypes

    import system_update
    from test_ext4_installer import inspect
    from test_installer_media import confirm

    work = opts.work / "enrollment"
    work.mkdir(parents=True)
    disk = work / "enroll.img"
    with disk.open("xb") as f:
        f.truncate(system_update.SIZE)
    args = [
        "-m",
        "1024",
        "-accel",
        "kvm",
        "-cpu",
        "host",
        "-drive",
        f"file={disk},id=dest,format=raw,if=none",
        "-device",
        "ide-hd,drive=dest,bus=ide.0,unit=0,serial=target01",
    ]
    with boot(iso, work, None, args, prompt=b"Welcome to Voryael") as vm:
        confirm(vm, work)
        wait(work, "Installation complete", timeout=600)

    sodium = ctypes.CDLL("libsodium.so")
    assert sodium.sodium_init() >= 0

    def seal(password, salt, domain, nonce, plain):
        key = subprocess.check_output(
            [
                "openssl",
                "kdf",
                "-binary",
                "-keylen",
                "32",
                "-kdfopt",
                f"pass:{password}",
                "-kdfopt",
                f"hexsalt:{salt.hex()}",
                "-kdfopt",
                "memcost:19456",
                "-kdfopt",
                "iter:2",
                "-kdfopt",
                "lanes:1",
                "ARGON2ID",
            ]
        )
        out = ctypes.create_string_buffer(16 + len(plain))
        assert (
            sodium.crypto_aead_xchacha20poly1305_ietf_encrypt(
                out,
                None,
                plain,
                ctypes.c_ulonglong(len(plain)),
                domain,
                ctypes.c_ulonglong(len(domain)),
                None,
                nonce,
                key,
            )
            == 0
        )
        return nonce + out.raw

    code = "transfercanary"
    secret = os.urandom(16).hex().encode()
    plain = (
        bytes([2, 4, len(secret)]) + b"test".ljust(32, b"\0") + secret.ljust(63, b"\0")
    )
    salt = os.urandom(16)
    sealed = seal(code, salt, b"Voryael/wifi/install/1", os.urandom(24), plain)
    with disk.open("r+b") as f:
        f.seek(2048 * 512)
        locator = f.read(512)
        assert locator[:8] == b"VINITEXT"
        f.seek(system_update.EXT4_ROOT)
        root = work / "pending.ext4"
        root.write_bytes(f.read(system_update.ROOT_SIZE))
        record = subprocess.check_output(["debugfs", "-R", "cat /etc/accounts", root])
        assert record[:8] == b"VOOBE001" and record[308:] == bytes(204)
        assert hashlib.sha256(record).digest() == locator[24:56]
        block = int(
            subprocess.check_output(["debugfs", "-R", "bmap /etc/accounts 0", root])
        )
        assert 0 < block < system_update.ROOT_SIZE // 4096
        f.seek(system_update.EXT4_ROOT + block * 4096)
        assert f.read(512) == record
        pending = record[:308] + b"VWT1" + salt + sealed + record[466:]
        assert len(pending) == 512
        f.seek(-512, 1)
        f.write(pending)
        f.seek(2048 * 512 + 24)
        f.write(hashlib.sha256(pending).digest())

    with boot(
        None,
        work,
        None,
        args,
        boot_media=["-boot", "c"],
        nic="user,model=e1000",
        prompt=b"Set up Voryael",
    ) as vm:
        vm.keys("ret")
        wait(work, "Create local account")
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
        vm.enter(FIRST_PASSWORD)
        wait(work, "Computer name")
        vm.enter("profile-test")
        wait(work, "Personalize")
        vm.keys("ret", "4")
        wait(work, ": Wi-Fi\n", timeout=10)
        vm.keys("esc", "2", "ret", "ret")
        wait(work, "Import Wi-Fi", timeout=10)
        vm.enter("wrongcanarypass")
        wait(work, "Import Wi-Fi", 2, timeout=10)
        vm.shot().save(work / "retry.png")
        vm.enter(code)
        wait(work, "voryael> ")
        vm.keys("meta_l-ret")
        vm.enter("net")
        assert "[net] 0 link up" not in serial(vm) and "disabled" in serial(vm)
        vm.enter("logout")
        wait(work, "Voryael Login")
        assert all(
            word not in serial(vm)
            for word in (code, "wrongcanarypass", FIRST_PASSWORD, secret.decode())
        )
        shutil.copyfile(work / "serial", work / "first-run.log")

    def check(stage, expected):
        with disk.open("rb") as f:
            f.seek(2048 * 512)
            account = system_update.read_root(f, f.read(512), work / f"{stage}.ext4")
            assert account[308:] == bytes(204) and account[289] == 0
            inspect(f, work, account, 0, stage)
        volume = work / f"{stage}-1000.ext4"
        actual = subprocess.check_output(
            ["debugfs", "-R", "cat /profile/wifi.profiles", volume]
        )
        domain = b"Voryael/wifi/account/1"
        assert len(actual) == 40 + len(expected)
        assert actual == seal(
            FIRST_PASSWORD, domain + account[40:56], domain, actual[:24], expected
        )
        assert (
            secret not in volume.read_bytes()
            and code.encode() not in volume.read_bytes()
        )

    check("imported", plain)
    with boot(
        None, work, None, args, boot_media=["-boot", "c"], prompt=b"Voryael Login"
    ) as vm:
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
        wait(work, "voryael> ")
        vm.keys("meta_l-ret")
        vm.enter("wifi forget")
        wait(work, "Wi-Fi network", timeout=5)
        vm.enter("test")
        wait(work, "voryael> ", 2, timeout=10)
        vm.enter("logout")
        wait(work, "Voryael Login", 2)
    check("forgotten", b"")
    print(
        "PASS: independent VWT1 import, wrong passphrase, Ethernet opt-out, account reseal, login and forget"
    )


def prepare_native(work, modules=(), mode=""):
    """Boot the native QA kernel from a private test ESP instead of an ISO."""
    work.mkdir(parents=True, exist_ok=True)
    disk = work / "qa.img"
    if opts.disk.is_symlink() or not opts.disk.is_file() or disk.is_symlink():
        raise ValueError("use a regular, stopped QA image")
    # TLS may run several cases in the same directory. Replace the old
    # private copy without ever opening the source for writing.
    if disk.exists() and (not disk.is_file() or disk.samefile(opts.disk)):
        raise ValueError("need a separate QA image")
    if disk.exists():
        disk.unlink()
    with opts.disk.open("rb") as src, disk.open("xb") as dst:
        shutil.copyfileobj(src, dst)
    esp = ESP + extra_bytes(disk.stat().st_size)

    def put(src, name):
        subprocess.run(
            ["mcopy", "-o", "-i", f"{disk}@@{esp}", src, "::" + name], check=True
        )

    put(opts.kernel, "system.bin")
    conf = (
        "timeout: 0\n/Network QA\n    protocol: limine\n    kaslr: yes\n"
        "    randomise_hhdm_base: yes\n    kernel_path: boot():/system.bin\n    cmdline: voryael "
        + mode
        + "\n"
    )
    for name, src in modules:
        dest = "browser.elf" if name == "app" else name
        put(src, dest)
        conf += f"    module_path: boot():/{dest}\n"
    (work / "limine.conf").write_text(conf)
    put(work / "limine.conf", "limine.conf")
    return disk


def transfer(model):
    if not re.fullmatch(r"(?:virtio-net-pci(?:,vectors=[04])?|e1000e?)", model):
        raise ValueError("use a supported QEMU test NIC")
    work = opts.work / ("transfer-" + re.sub("[,=]", "-", model))
    work.mkdir(parents=True, exist_ok=False)
    disk = prepare_native(work, mode="net-echo")
    row = dict(model=model, kernel=digest(opts.kernel), disk=digest(disk),
               accel="tcg" if opts.tcg else "kvm", bursts=opts.bursts)
    with socket.socket() as reserve:
        reserve.bind(("127.0.0.1", 0))
        port = reserve.getsockname()[1]
    with guest(
        disk,
        work,
        [model],
        prompt=b"voryael> ",
        open_terminal=False,
        forward=f",hostfwd=tcp:127.0.0.1:{port}-:9999,hostfwd=udp:127.0.0.1:{port}-:9999",
    ) as vm:
        wait(work, "DHCP lease acquired", timeout=10)
        cpu = CpuTime(vm)
        # Exclude first paint, the DHCP toast and the Terminal animation
        # from the stationary desktop and first datagram measurements.
        wait(work, "[sched] tick=", 5, timeout=30)
        initial = cpu.sample()
        begin = time.monotonic()
        time.sleep(2)
        idle = [round(y - x, 3) for x, y in zip(initial, cpu.sample())]
        row.update(idle_cpu=sum(idle), idle_threads=idle, idle_wall=time.monotonic() - begin)
        print(
            model, "idle vCPU seconds per 2 s:", round(row["idle_cpu"], 3), flush=True
        )
        address = ("127.0.0.1", port)
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            udp.settimeout(4)
            request = bytes(range(240)) * 5
            start = time.monotonic()
            udp.sendto(request, address)
            assert udp.recv(1500) == request
            row["udp_seconds"] = time.monotonic() - start
            print(
                model,
                "UDP round trip ms",
                round(1000 * row["udp_seconds"], 2),
                flush=True,
            )
            if opts.bursts:
                # UDP is lossy. Record every missed datagram, and reject
                # corruption, duplication or an unresponsive stack.
                samples, received = [], set()
                for j in range(opts.bursts):
                    start = time.monotonic()
                    batch = set(range(j * 8, j * 8 + 8))
                    for seq in sorted(batch):
                        udp.sendto(seq.to_bytes(4, "big") + request, address)
                    while batch - received:
                        remaining = start + .20 - time.monotonic()
                        if remaining <= 0:
                            break
                        udp.settimeout(remaining)
                        try:
                            packet = udp.recv(1500)
                        except TimeoutError:
                            break
                        seq = int.from_bytes(packet[:4], "big")
                        assert packet[4:] == request and seq < (j + 1) * 8 and seq not in received
                        received.add(seq)
                    samples.append(dict(replies=len(batch & received), seconds=time.monotonic() - start))
                row.update(udp_batches=samples, udp_received=len(received), udp_sent=8 * opts.bursts)
                print(model, "UDP replies", len(received), "/", 8 * opts.bursts, flush=True)
                assert len(received) > 0
        data = random.Random(710).randbytes(opts.transfer_mib << 20)
        with socket.create_connection(address, timeout=60) as tcp:
            initial = cpu.sample()
            start = time.monotonic()
            sender = threading.Thread(target=tcp.sendall, args=(data,))
            sender.start()
            reply = bytearray()
            while len(reply) < len(data):
                part = tcp.recv(65536)
                assert part, len(reply)
                reply.extend(part)
            sender.join(timeout=10)
            elapsed = time.monotonic() - start
            assert not sender.is_alive()
            assert hashlib.sha256(reply).digest() == hashlib.sha256(data).digest()
            busy = [round(y - x, 3) for x, y in zip(initial, cpu.sample())]
            row.update(tcp_seconds=elapsed, tcp_mib=opts.transfer_mib,
                       tcp_sha256=hashlib.sha256(reply).hexdigest(),
                       tcp_mib_per_second=opts.transfer_mib / elapsed, tcp_cpu=sum(busy), tcp_threads=busy)
            print(
                "PASS:",
                model,
                opts.transfer_mib, "MiB TCP each direction",
                round(row["tcp_mib_per_second"], 3),
                "MiB/s each way",
                hashlib.sha256(reply).hexdigest(),
                flush=True,
            )
        vm.keys("meta_l-ret")
        vm.enter("net list")
        wait(work, "tx-drops=", timeout=8)
        vm.enter("devices")
        wait(work, "voryael> ", 3, timeout=8)
        text = serial(vm)
        counters = re.search(r" rx=(\d+) tx=(\d+) tx-drops=(\d+)", text)
        assert counters and min(int(counters[1]), int(counters[2])) >= len(data), text[-1600:]
        row.update(rx=int(counters[1]), tx=int(counters[2]), tx_drops=int(counters[3]))
        notifications = re.search(r"queue notifications rx=(\d+) tx=(\d+)", text)
        if notifications:
            row.update(rx_notifications=int(notifications[1]), tx_notifications=int(notifications[2]))
            assert "diagnostic echo active" in text
            assert min(row["rx_notifications"], row["tx_notifications"]) > 0
        irq = re.search(r"IRQs NVMe/xHCI=\d+ \d+ \d+ (\d+)", text)
        row["irqs"] = int(irq[1]) if irq else None
    row["serial"] = digest(work / "serial")
    (work / "transfer.json").write_text(json.dumps(row, indent=2) + "\n")
    if opts.require_bursts:
        assert row["udp_received"] == row["udp_sent"], row
        assert row["tx_drops"] == 0
        assert row["irqs"] is not None
        assert (row["irqs"] > 0) == (model not in ("e1000", "virtio-net-pci,vectors=0"))


def web(model):
    work = opts.work / ("web-" + model)
    work.mkdir(parents=True, exist_ok=True)
    binary = opts.bundle / "browser.elf"
    notices = opts.bundle / "notices.zip"

    def run(work, modules, expected, mode="", rtc="base=utc", **unused):
        disk = prepare_native(work, modules, "zenapp " + mode)
        with guest(disk, work, [model], prompt=b"voryael> ", rtc=rtc) as vm:
            log = serial(vm)
            dest = work / f"page-{len(list(work.glob('page-*.log')))}.log"
            dest.write_text(log)
            for phrase in expected:
                assert phrase in log, log[-1800:]
            print("PASS:", model, *expected, flush=True)

    if opts.tls:
        verify_guest_fetch(
            work.resolve(), binary, opts.kernel, notices, webview=True, runner=run
        )
    if opts.external:
        for scheme in ("http", "https"):
            (work / "url").write_text(f"{scheme}://example.com/")
            run(
                work,
                [("app", binary), ("url", work / "url")],
                ["Servo title: Example Domain", "[runelf] status=0"],
                mode="zenapp-network zenapp-url",
            )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("disk", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument(
        "--kernel", type=Path, help="native-run QA kernel for transfer/TLS"
    )
    parser.add_argument("--bundle", type=Path, help="built Browser bundle for TLS")
    parser.add_argument(
        "--models", nargs="+", default=["virtio-net-pci", "e1000", "e1000e"]
    )
    parser.add_argument("--installer", type=Path)
    parser.add_argument("--profiles", type=Path, metavar="ISO")
    parser.add_argument("--bursts", type=int, default=0, help="UDP batches of eight before TCP")
    parser.add_argument("--require-bursts", action="store_true", help="require every UDP reply in this controlled LAN")
    parser.add_argument("--transfer-mib", type=int, default=4, help="TCP bytes per direction in MiB")
    for flag in (
        "tcg",
        "transfer",
        "tls",
        "external",
        "failover",
        "isolated",
        "packages",
    ):
        parser.add_argument("--" + flag, action="store_true")
    opts = parser.parse_args()
    if opts.require_bursts and not (opts.transfer and opts.bursts):
        parser.error("--require-bursts needs --transfer and --bursts")
    if opts.transfer and (not opts.kernel or not 1 <= opts.transfer_mib <= 128 or not 0 <= opts.bursts <= 1024):
        parser.error("--transfer needs --kernel, 1..128 MiB and 0..1024 bursts")
    if opts.packages:
        packages()
    elif opts.profiles:
        profiles(opts.profiles)
    elif opts.installer:
        installer(opts.installer)
    elif opts.isolated:
        isolated()
    elif opts.failover:
        desktop(["e1000", "virtio-net-pci"])
    else:
        for model in opts.models:
            if opts.transfer:
                transfer(model)
            elif opts.tls or opts.external:
                web(model)
            else:
                desktop([model])

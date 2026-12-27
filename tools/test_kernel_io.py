"""Verify asynchronous ext4 transactions, IRQ delivery and cold reads on private disks."""
import argparse
import json
import re
import socketserver
import subprocess
import threading
from pathlib import Path

from bench_kernel import digest, fixture
from data_image import create_data_image
from test_desktop_polish import boot, fixture_file
from test_hardware import await_log, nvme
from test_native_run import ROOT, native_media


def capacity(kernel, work, tcg):
    """Test profile identity turnover, isolated DNS quotas and high TCP fds."""
    binary = fixture(work, "capacity")
    evidence = {"kernel": digest(kernel), "program": digest(binary), "tcg": tcg}
    for name, mode, count, policy in (
        ("denied", 0, 0, ""),
        ("profile", 1, 16, ""),
        ("many-files", 1, 144, "max-profile-files=144"),
        ("all-files", 1, 256, "max-profile-files=256"),
        ("queries", 2, 8, ""),
        ("many-queries", 2, 73, "max-queries=73"),
        ("all-queries", 2, 128, "max-queries=128"),
        ("dns-reset", 4, 2, "max-queries=2"),
        ("drain", 5, 1, "max-sockets=1"),
        ("legacy", 3, 8, ""),
        ("high-fd", 3, 73, "max-sockets=73"),
        ("maximum", 3, 256, "max-sockets=256"),
    ):
        folder = work / name
        folder.mkdir()
        replies = []

        class Echo(socketserver.BaseRequestHandler):
            def handle(self):
                self.request.settimeout(65)
                try:
                    if mode == 5:
                        data = bytearray()
                        while part := self.request.recv(64):
                            data.extend(part)
                            if len(data) > 6:
                                break
                        if data:
                            replies.append(bytes(data))
                        return
                    byte = self.request.recv(1)
                    if byte:
                        replies.append(byte)
                        self.request.sendall(byte.lower())
                except (ConnectionResetError, TimeoutError):
                    return

        class Server(socketserver.ThreadingTCPServer):
            request_queue_size = 512
            daemon_threads = True

        with Server(("127.0.0.1", 0), Echo) as server:
            doc = folder / "options"
            doc.write_bytes(bytes((mode, count & 255)) + server.server_address[1].to_bytes(2, "big"))
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            try:
                options = "zenapp-document " + policy
                memory = 96 if mode >= 3 else 192
                args = ["-m", str(memory), "-smp", "4", "-no-reboot", "-cpu", "max" if tcg else "host",
                        "-accel", "tcg,thread=multi" if tcg else "kvm"]
                if mode == 1:
                    options += " zenapp-profile profiletest"
                if mode >= 2:
                    options += " zenapp-network"
                    # The DNS case uses an isolated LAN. TCP only connects
                    # to this test's local ephemeral loopback listener.
                    args += ["-netdev", "user,id=n0" + (",restrict=on" if mode in (2, 4) else ""),
                             "-device", "virtio-net-pci,vectors=4,netdev=n0,id=nic0"]
                iso = native_media(folder, [("capacity", binary), ("options", doc)],
                                   "coretest zenapp", options, kernel)
                mark = b"pending resolver ticket" if mode == 4 else b"voryael> "
                with boot(iso, folder, None, args, prompt=mark, open_terminal=False, boot_timeout=120) as vm:
                    if mode == 4:
                        for seq in range(1, 5):
                            await_log(folder, mark.decode(), seq)
                            vm.hmp("set_link nic0 off")
                            await_log(folder, "[net] 0 link down", seq)
                            vm.hmp("set_link nic0 on")
                            await_log(folder, "DHCP lease acquired", seq + 1)
                        await_log(folder, "native frames before=")
                    text = (folder / "serial").read_text()
                    assert "[runelf] status=0\n" in text, text[-1800:]
                    assert "descriptor limits and access checks passed" in text
                    frames = re.search(r"native frames before=(\d+) after=(\d+)", text)
                    assert frames and frames[1] == frames[2], text[-1800:]
                    assert replies == {3: [b"S"], 5: [b"stream"] * 64}.get(mode, []), replies
                evidence[name] = {"media": digest(iso), "serial": digest(folder / "serial"),
                                  "quota": count, "ram_mib": memory, "restored": int(frames[1])}
                print("PASS:", name, "quota", count, "restored", frames[1])
                (work / "capacity.json").write_text(json.dumps(evidence, indent=2) + "\n")
            finally:
                server.shutdown()
                thread.join()


def network(kernel, work, tcg):
    binary = fixture(work, "netio")
    evidence = {"kernel": digest(kernel), "program": digest(binary), "tcg": tcg}
    # A default transitional NIC may have no MSI-X BAR. Exercise both paths
    # explicitly so the test is independent of QEMU's machine defaults.
    for model, device, route in (("none", None, None),
                                 ("virtio-net-pci", "virtio-net-pci,vectors=4", "MSI-X"),
                                 ("e1000e", "e1000e", "MSI"),
                                 ("virtio-poll", "virtio-net-pci,vectors=0", None),
                                 ("e1000", "e1000", None)):
        root = work / model
        root.mkdir()
        barrier = threading.Barrier(2)
        replies = []

        class Pair(socketserver.BaseRequestHandler):
            def handle(self):
                self.request.settimeout(15)
                try:
                    byte = self.request.recv(1)
                except ConnectionResetError:
                    return
                if byte:
                    replies.append(byte)
                    barrier.wait(timeout=15)
                    self.request.sendall(byte.lower())

        with socketserver.ThreadingTCPServer(("127.0.0.1", 0), Pair) as server:
            doc = root / "port"
            doc.write_bytes(server.server_address[1].to_bytes(2, "big"))
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            try:
                options = "zenapp-document max-io=24" + ("" if model == "none" else " zenapp-network")
                iso = native_media(root, [("netio", binary), ("port", doc)], "zenapp", options, kernel)
                args = ["-m", "1024", "-smp", "4", "-no-reboot", "-cpu", "max" if tcg else "host",
                        "-accel", "tcg,thread=multi" if tcg else "kvm"]
                if device:
                    args += ["-netdev", "user,id=n0", "-device", device + ",netdev=n0"]
                with boot(iso, root, None, args, boot_timeout=120) as vm:
                    text = (root / "serial").read_text()
                    if model == "none":
                        assert "[runelf] status=13\n" in text, text[-1800:]
                    else:
                        assert "[runelf] status=0\n" in text and "reuse and EOF passed" in text, text[-1800:]
                        assert sorted(replies) == [b"A", b"B"], replies
                        vm.enter("devices")
                        text = await_log(root, "waits/IRQs")
                        irq = re.search(r"IRQs NVMe/xHCI=\d+ \d+ \d+ (\d+)", text)
                        assert irq and (int(irq[1]) > 0) == bool(route), text[-1800:]
                        if route:
                            assert f"RX {route}\n" in text and "vector=Some(83)" in text, text[-1800:]
                        else:
                            assert "RX MSI" not in text and "vector=None" in text, text[-1800:]
                evidence[model] = {"media": digest(iso), "serial": digest(root / "serial"),
                                   "irq": int(irq[1]) if model != "none" else None}
                print("PASS:", model, "TCP completion and grants", evidence[model]["irq"])
                (work / "network.json").write_text(json.dumps(evidence, indent=2) + "\n")
            finally:
                server.shutdown()
                thread.join()


def verify(kernel, work, tcg, mapped=False):
    work.mkdir(parents=True, exist_ok=False)
    name = "mapped" if mapped else "aio"
    binary = fixture(work, name)
    evidence = {"kernel": digest(kernel), "program": digest(binary), "tcg": tcg}
    if mapped:
        expected = bytearray((i * 29 + 7) & 255 for i in range(16384))
        expected[4160:4164] = (2).to_bytes(4, "little")
        expected[8224], expected[12304], expected[4103], expected[4096] = 0x9b, 0x3c, 19, 0x57
        path, markers = "BrowserData/mapped", ("conditional commit and stale view passed", "mapped data survived cold boot")
        for case, status in (("denied", 13), ("readonly", 270)):
            trial = work / case
            trial.mkdir()
            check = binary
            if case == "readonly":
                check = trial / "ro"
                subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                                "-mno-red-zone", "-fno-stack-protector", "-DCHECK_RO", "-I", ROOT / "userland/include",
                                ROOT / "tools/fixtures/kernel_mapped.c", "-o", check], check=True)
            iso = native_media(trial, [(name, check)], "zenapp", "zenapp-profile" if status == 270 else "", kernel)
            args = ["-m", "512", "-smp", "4", "-no-reboot", "-cpu", "max" if tcg else "host",
                    "-accel", "tcg,thread=multi" if tcg else "kvm"]
            with boot(iso, trial, None, args, boot_timeout=90, open_terminal=False):
                text = (trial / "serial").read_text()
                assert f"[runelf] status={status}\n" in text, text[-1800:]
                if status == 270:
                    assert re.search(r"user fault vector=14 .* cpl=0x3 error=0x7\b", text), text[-1800:]
            evidence[case] = {"program": digest(check), "media": digest(iso), "serial": digest(trial / "serial")}
            print("PASS:", case, "file view access control")
    else:
        expected = bytes((13 * i + 19) & 255 for i in range(16384))
        path, markers = "BrowserData/ordered", ("CPU affinity passed", "async data survived cold boot")
    for kind in ("nvme", "ata"):
        root = work / kind
        root.mkdir()
        disk = root / "data.img"
        create_data_image(disk, 32)
        route = "disk=nvme@00:04.0/2 persist=local" if kind == "nvme" else ""
        iso = native_media(root, [(name, binary)], "zenapp", "zenapp-profile " + route, kernel)
        args = ["-m", "1024", "-smp", "4", "-no-reboot", "-cpu", "max" if tcg else "host",
                "-accel", "tcg,thread=multi" if tcg else "kvm"]
        if kind == "nvme":
            args += [*nvme(disk)]
        row = evidence[kind] = {"media": digest(iso), "initial": digest(disk)}
        for phase, marker in zip(("write", "read"), markers):
            trial = root / phase
            trial.mkdir()
            with boot(iso, trial, disk if kind == "ata" else None, args, boot_timeout=90) as vm:
                text = await_log(trial, marker)
                if mapped and phase == "write":
                    assert "profile refresh, dirty refusal, padding and truncation rollback passed\n" in text
                    assert "refresh revoked a parked word and cross-page join destination\n" in text
                assert "[smp] online=4\n" in text and "[runelf] status=0\n" in text, text[-1800:]
                assert f"boot count = 0x{1 if phase == 'write' else 2}" in text, text[-1800:]
                vm.enter("devices")
                text = await_log(trial, "waits/IRQs")
                if kind == "nvme":
                    irq = re.search(r"waits/IRQs (\d+)/(\d+)", text)
                    assert irq and all(int(v) > 0 for v in irq.groups()), text[-1600:]
                    row[phase + "_irq"] = list(map(int, irq.groups()))
                    wake = re.search(r"AP wake IPIs=(\d+)/(\d+)", text)
                    assert wake and (int(wake[1]) > 0) == (phase == "write" and not mapped), text[-1600:]
                    row[phase + "_ap"] = int(wake[1])
            assert fixture_file(disk, path) == expected
            row[phase] = {"serial": digest(trial / "serial"), "disk": digest(disk)}
            print("PASS:", kind, phase, "independent ext4 content check")
            (work / "evidence.json").write_text(json.dumps(evidence, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--tcg", action="store_true")
    tests = parser.add_mutually_exclusive_group()
    tests.add_argument("--network", action="store_true")
    tests.add_argument("--limits", action="store_true")
    tests.add_argument("--mapped", action="store_true")
    args = parser.parse_args()
    if args.network or args.limits:
        args.work.mkdir(parents=True, exist_ok=False)
        (capacity if args.limits else network)(args.kernel.resolve(), args.work.resolve(), args.tcg)
    else:
        verify(args.kernel.resolve(), args.work.resolve(), args.tcg, args.mapped)

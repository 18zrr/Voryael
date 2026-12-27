"""Verify login policy and resolver recovery on the two-account installer fixture."""

import argparse
import json
from pathlib import Path
import re

from test_desktop_polish import boot
from test_graphics_stage import serial
from test_installer import FIRST_PASSWORD, SECOND_PASSWORD, wait


def hotplug(disk, work, tcg=False):
    """Keep two new adapters unconfigured across login and a locked session.

    Start each account in a separate snapshot so a firmware reboot cannot
    enumerate the added devices as boot hardware. Exercise PIIX4 only.
    """
    from bench_kernel import digest
    from test_apps_stage import command
    from test_desktop_polish import installed_drive
    drive = installed_drive(disk)
    original = digest(disk)
    evidence = {}
    work.mkdir(parents=True, exist_ok=False)
    for user, password in (("blair", SECOND_PASSWORD), ("alice", FIRST_PASSWORD)):
        d = work / user
        d.mkdir()
        args = ["-M", "pc", "-m", "1024", "-smp", "4", "-snapshot", *drive,
                "-accel", "tcg,thread=multi" if tcg else "kvm", "-cpu", "max" if tcg else "host"]
        captures = [d / f"nic{i}.pcap" for i in range(3)]
        for i, cap in enumerate(captures):
            args += ["-netdev", f"user,id=n{i},net=10.0.{i+2}.0/24,restrict=on",
                     "-object", f"filter-dump,id=cap{i},netdev=n{i},file={cap}"]
        args += ["-device", "virtio-net-pci,id=nic0,addr=03.0,netdev=n0,romfile="]
        observations = []
        with boot(None, d, None, args, boot_media=["-boot", "c"], prompt=b"Voryael Login",
                  boot_timeout=120) as vm:
            assert "[pcihp] PIIX4" in serial(vm)

            def batch(op, *indices):
                vm.cmd("stop")
                try:
                    for i in indices:
                        if op == "insert":
                            vm.cmd("device_add", driver="e1000e" if i == 1 else "virtio-net-pci",
                                   addr=hex(i + 6), netdev=f"n{i}", bus="pci.0", id=f"nic{i}",
                                   romfile="", mac=f"52:54:00:ab:cd:0{i}")
                        else:
                            vm.cmd("device_del", id=f"nic{i}")
                finally:
                    vm.cmd("cont")

            def observe(stage, assigned):
                devs = {v["qdev_id"]: v for v in vm.cmd("query-pci")[0]["devices"]
                        if v.get("qdev_id", "").startswith("nic")}
                for i in (1, 2):
                    key = f"nic{i}"
                    if assigned is None:
                        assert key not in devs, (stage, devs)
                        continue
                    assert devs[key]["slot"] == 6 + i
                    mapped = [r["address"] for r in devs[key]["regions"] if r["type"] == "memory"]
                    assert mapped and all((a > 0) == assigned for a in mapped), (stage, mapped)
                observations.append(dict(stage=stage, pci=devs, pcap=[c.stat().st_size for c in captures]))

            def pending(stage):
                observe(stage, False)
                assert all(c.stat().st_size == 24 for c in captures[1:]), stage
                assert "00:07.0 assigned" not in serial(vm) and "00:08.0 assigned" not in serial(vm)

            def memory():
                stats = command(vm, "kstats", "stalls=0")
                values = {k: int(v) for k, v in re.findall(r"(free_frames|heap_live|committed)=(\d+)", stats)}
                assert len(values) == 3
                observations[-1]["memory"] = values
                return values

            def unlock(insert=False):
                prompts = serial(vm).count("voryael> ")
                locks = serial(vm).count("Session locked")
                vm.enter("lock")
                wait(d, "Session locked", locks + 1, timeout=10)
                if insert:
                    batch("insert", 1, 2)
                    observe("locked", False)
                vm.enter(user)
                vm.enter(password)
                wait(d, "voryael> ", prompts + 1, timeout=25)

            batch("insert", 2, 1)
            pending("login")
            vm.enter(user)
            assert captures[0].stat().st_size == 24
            vm.enter(password)
            wait(d, "voryael> ", timeout=25)
            vm.keys("meta_l-ret")
            wait(d, "DHCP lease acquired", timeout=20)
            wait(d, "[sched] tick=", 2, timeout=10)
            assert captures[0].stat().st_size > 24
            pending("desktop")
            assert command(vm, "net list", "priority=").count("priority=") == 1
            if user == "blair":
                for op in ("rescan", "up 1", "dhcp 2"):
                    command(vm, "net " + op, "Only the owner can change interface policy")
                pending("denied")
                batch("eject", 1, 2)
                wait(d, "00:08.0 ejected", timeout=10)
                observe("ejected", None)
            else:
                # Locking discards transient glass caches. Compare hardware
                # ownership with the same post-unlock desktop state.
                unlock()
                pending("first unlock")
                command(vm, "net rescan", "pending admissions=0")
                wait(d, "DHCP lease acquired", 3, timeout=20)
                wait(d, "[sched] tick=", 7, timeout=15)
                observe("admitted", True)
                for i in (1, 2):
                    assert captures[i].stat().st_size > 24
                    command(vm, f"ping 10.0.{i+2}.2", f"Reply from 10.0.{i+2}.2")
                before = memory()
                command(vm, "net down 1", "DMA retired")
                batch("eject", 2, 1)
                wait(d, "00:08.0 ejected", timeout=10)
                observe("ejected", None)
                assert memory()["free_frames"] == before["free_frames"] + 262
                assert command(vm, "net list", "removed").count("removed") == 2
                lengths = [cap.stat().st_size for cap in captures[1:]]
                unlock(insert=True)
                command(vm, "net list", "removed")
                observe("unlocked", False)
                assert lengths == [cap.stat().st_size for cap in captures[1:]]
                command(vm, "net rescan", "controller returned, enabled=false")
                wait(d, "DHCP lease acquired", 4, timeout=20)
                assert lengths[0] == captures[1].stat().st_size
                assert lengths[1] < captures[2].stat().st_size
                text = command(vm, "net list", "disabled")
                assert "1 e1000e [52, 54, 00, ab, cd, 01] disabled" in text
                assert "2 virtio-net [52, 54, 00, ab, cd, 02] up" in text
                command(vm, "net up 1", "controller restarted")
                wait(d, "DHCP lease acquired", 5, timeout=20)
                observe("restored", True)
                command(vm, "ping 10.0.3.2", "Reply from 10.0.3.2")
                assert memory() == before, observations[-1]["memory"]
                assert len(re.findall(r"\[net\] \d+ \S+ registered\n", serial(vm))) == 3
            command(vm, "ping 10.0.2.2", "Reply from 10.0.2.2")
        assert digest(disk) == original
        evidence[user] = dict(disk=original, tcg=tcg, serial=digest(d / "serial"), observations=observations,
                              captures=[digest(p) for p in captures])
        print("PASS:", user, "Ethernet admission, packet captures and simultaneous insertions/removals", flush=True)
    (work / "policy.json").write_text(json.dumps(evidence, indent=2) + "\n")


def verify(disk, work, tcg=False):
    if not disk.is_file() or disk.is_symlink() or "," in str(disk):
        raise ValueError("use a regular, stopped QA image")
    work.mkdir(parents=True)
    capture = work / "nic.pcap"
    args = [
        "-m",
        "1024",
        "-accel",
        "tcg" if tcg else "kvm",
        "-cpu",
        "max" if tcg else "host",
        "-snapshot",
        "-netdev",
        "user,id=nat",
        "-device",
        "virtio-net-pci,id=nic0,netdev=nat",
        "-object",
        f"filter-dump,id=cap,netdev=nat,file={capture}",
    ]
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
        # QEMU writes the 24-byte global PCAP header before any packets.
        assert capture.stat().st_size == 24
        vm.enter("blair")
        vm.enter(SECOND_PASSWORD)
        wait(work, "voryael> ", timeout=25)
        vm.keys("meta_l-ret")
        wait(work, "DHCP lease acquired", timeout=15)
        assert capture.stat().st_size > 24
        print("PASS: traffic begins after authentication", flush=True)

        changes = (
            "down 0",
            "priority 0 42",
            "dhcp 0",
            "static 0 10.0.2.17/24 10.0.2.2 10.0.2.3",
        )
        for i, op in enumerate(changes, 1):
            vm.enter("net " + op)
            wait(work, "Only the owner can change interface policy", i, timeout=5)
        vm.enter("net list")
        log = serial(vm)
        assert "priority=90 dhcp leases=1" in log and "10.0.2.15/24" in log
        assert "diagnostic echo active" not in log
        assert "[net] 0 link down" not in log
        vm.enter("ping 10.0.2.2")
        wait(work, "Reply from 10.0.2.2", timeout=6)
        print(
            "PASS: second account can use Ethernet but cannot change policy", flush=True
        )

        vm.enter("logout")
        wait(work, "Voryael Login", 2, timeout=75)
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
        wait(work, " - interactive shell", 2, timeout=25)
        vm.keys("meta_l-ret")
        wait(work, "DHCP lease acquired", 2, timeout=25)
        # An unused address on this private QEMU LAN supplies no DNS replies.
        vm.enter("net static 0 10.0.2.17/24 10.0.2.2 10.0.2.241")
        wait(work, "dns=10.0.2.241", timeout=5)
        vm.enter("nslookup example.com")
        wait(work, "DNS timeout", timeout=14)
        vm.enter("nslookup example.com")
        vm.hmp("set_link nic0 off")
        wait(work, "Network changed during lookup", timeout=5)
        vm.enter("ping 10.0.2.2")
        wait(work, "No IPv4 configuration", timeout=5)
        vm.enter("net dhcp 0")
        vm.hmp("set_link nic0 on")
        wait(work, "DHCP lease acquired", 3, timeout=15)
        vm.enter("nslookup example.com")
        wait(work, "example.com A ", timeout=12)
        print("PASS: DNS timeout, link loss mid-query and fresh DHCP/DNS")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("disk", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--tcg", action="store_true")
    parser.add_argument("--hotplug", action="store_true", help="PIIX4 owner admission and locked-session checks")
    args = parser.parse_args()
    (hotplug if args.hotplug else verify)(args.disk, args.work, args.tcg)

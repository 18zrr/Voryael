"""Verify login policy and resolver recovery on the two-account installer fixture."""

import argparse
from pathlib import Path

from test_desktop_polish import boot
from test_graphics_stage import serial
from test_installer import FIRST_PASSWORD, SECOND_PASSWORD, wait


def verify(disk, work):
    work.mkdir(parents=True)
    capture = work / "nic.pcap"
    args = [
        "-m",
        "1024",
        "-accel",
        "kvm",
        "-cpu",
        "host",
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
    args = parser.parse_args()
    verify(args.disk, args.work)

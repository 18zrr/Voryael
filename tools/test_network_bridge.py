"""Host-only and bridged Ethernet on an isolated Linux test-host network.

Run as an ordinary user. The bridge and TAP ports exist only inside a fresh
network namespace. The installed guest fixture is opened in snapshot mode.
"""

import argparse
import os
import subprocess
import sys
from contextlib import ExitStack
from pathlib import Path

from test_desktop_polish import boot
from test_installer import FIRST_PASSWORD, wait


def run(*args):
    subprocess.run(args, check=True)


def verify(disk, work):
    # sysfs can still describe the parent namespace. Check netlink instead.
    links = subprocess.check_output(["ip", "-o", "link", "show"]).splitlines()
    if len(links) != 1 or b": lo:" not in links[0]:
        raise RuntimeError("expected an empty network namespace")
    run("ip", "link", "add", "br0", "type", "bridge")
    run("ip", "addr", "add", "192.168.77.1/24", "dev", "br0")
    run("ip", "link", "set", "br0", "up")
    with ExitStack() as stack:
        peers = []
        for i, model in enumerate(("virtio-net-pci", "e1000e", "e1000"), 2):
            tap = f"tap{i}"
            run("ip", "tuntap", "add", tap, "mode", "tap")
            run("ip", "link", "set", tap, "master", "br0")
            run("ip", "link", "set", tap, "up")
            log = work / model
            log.mkdir(parents=True)
            vm = stack.enter_context(
                boot(
                    None,
                    log,
                    disk,
                    ["-m", "1024", "-accel", "kvm", "-cpu", "host", "-snapshot"],
                    nic=f"tap,ifname={tap},script=no,downscript=no,model={model},mac=52:54:00:12:34:0{i}",
                    boot_media=["-boot", "c"],
                    prompt=b"Voryael Login",
                    boot_timeout=120,
                )
            )
            vm.enter("alice")
            vm.enter(FIRST_PASSWORD)
            wait(log, "voryael> ")
            vm.keys("meta_l-ret")
            vm.enter(f"net static 0 192.168.77.{i}/24 0.0.0.0 0.0.0.0")
            wait(log, f"192.168.77.{i}/24")
            vm.enter("ping 192.168.77.1")
            wait(log, "Reply from 192.168.77.1", timeout=6)
            run("ping", "-c", "3", "-w", "6", f"192.168.77.{i}")
            run("ping", "-6", "-c", "3", "-w", "6", f"fe80::5054:ff:fe12:340{i}%br0")
            peers.append((vm, log))
        for src, (vm, log) in enumerate(peers, 2):
            for dest in range(2, 2 + len(peers)):
                if src != dest:
                    vm.enter(f"ping 192.168.77.{dest}")
                    wait(log, f"Reply from 192.168.77.{dest}", timeout=6)
    print(
        "PASS: TAP host-only IPv4, IPv6 link-local and bridged guest IPv4 in both directions"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("disk", type=Path)
    parser.add_argument("work", type=Path)
    args = parser.parse_args()
    if os.geteuid() != 0:
        os.execvp("unshare", ["unshare", "-Urn", sys.executable, *sys.argv])
    verify(args.disk, args.work)

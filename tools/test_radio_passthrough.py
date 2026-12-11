"""Probe an explicitly guest-owned AX211 or its USB Bluetooth controller.

Use the developer Live ISO. This does not bind devices, attach disks, select
an AP, pair a peer, or treat firmware intake as a working Wi-Fi link.
"""
import argparse
import os
from pathlib import Path
import re
import tempfile
import time

from test_desktop_polish import boot


def pci_target(bdf):
    if not re.fullmatch(r"0000:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]", bdf):
        raise ValueError("specify the complete PCI BDF on segment 0000")
    dev = Path("/sys/bus/pci/devices") / bdf
    fields = ("vendor", "device", "subsystem_vendor", "subsystem_device")
    ids = tuple(int((dev / field).read_text(), 16) for field in fields)
    if ids != (0x8086, 0x51f0, 0x8086, 0x4090):
        raise ValueError("not the selected AX211 platform")
    if (dev / "driver").resolve().name != "vfio-pci":
        raise ValueError(f"{bdf} is not assigned to vfio-pci")
    group = (dev / "iommu_group").resolve(strict=True)
    if {p.name for p in (group / "devices").iterdir()} != {bdf}:
        raise ValueError("IOMMU group is not isolated to this function")
    if not os.access(Path("/dev/vfio") / group.name, os.R_OK | os.W_OK):
        raise ValueError("VFIO group is not accessible")
    return ["-device", f"vfio-pci,host={bdf}"]


def usb_target(port):
    if not re.fullmatch(r"\d+-\d+(\.\d+)*", port):
        raise ValueError("specify the sysfs bus-port of the dedicated USB device")
    dev = Path("/sys/bus/usb/devices") / port
    if tuple((dev / k).read_text().strip() for k in ("idVendor", "idProduct")) != ("8087", "0033"):
        raise ValueError("not the selected Intel AX211 Bluetooth device")
    interfaces = list(dev.glob(f"{port}:*"))
    if not interfaces or any((iface / "driver").exists() for iface in interfaces):
        raise ValueError(f"{port} has no unclaimed interface set; host device left alone")
    bus, address = (int((dev / k).read_text()) for k in ("busnum", "devnum"))
    if not os.access(f"/dev/bus/usb/{bus:03}/{address:03}", os.R_OK | os.W_OK):
        raise ValueError("USB device is not accessible")
    return ["-device", "qemu-xhci,id=radio", "-device",
            f"usb-host,bus=radio.0,hostbus={bus},hostaddr={address},vendorid=0x8087,productid=0x0033"]


def probe(iso, wifi, bluetooth):
    args = ["-m", "1024", "-cpu", "max"]
    if wifi:
        args.extend(pci_target(wifi))
    if bluetooth:
        args.extend(usb_target(bluetooth))
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        serial = work / "serial"
        with boot(iso, work, None, args, nic="none") as vm:
            if wifi:
                text = serial.read_text()
                rev = re.search(r"\[wifi\] AX211 CSR_HW_REV=0x([a-f0-9]+)", text)
                if not rev or int(rev[1], 16) in (0, 0xffffffff):
                    raise ValueError("guest did not read a valid AX211 revision")
                if "[wifi] AX211 files: API 89 + PNVM present" not in text:
                    raise ValueError("guest did not accept the firmware containers")
                print(f"PASS: guest AX211 CSR revision 0x{rev[1]} and file intake only")
            if bluetooth:
                vm.enter("ble")
                if "HCI ready; no pairing" not in serial.read_text():
                    raise ValueError("no successful guest HCI version response")
                vm.enter("ble scan")
                deadline = time.monotonic() + 15
                while time.monotonic() < deadline:
                    vm.enter("ble")
                    text = serial.read_text()
                    result = re.search(r"Passive scan ended; advertising reports: ([0-9]+)", text)
                    if result:
                        if int(result[1]) == 0:
                            raise ValueError("scan ended without a report; an advertising peer is required")
                        print(f"PASS: physical USB HCI passive scan received {result[1]} reports")
                        return
                    if "HCI unavailable" in text:
                        break
                raise ValueError("guest did not complete the passive scan")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("--wifi", metavar="PCI_BDF")
    parser.add_argument("--bluetooth", metavar="USB_PORT")
    args = parser.parse_args()
    if not (args.wifi or args.bluetooth):
        parser.error("select an already guest-owned --wifi and/or --bluetooth device")
    try:
        probe(args.iso.resolve(strict=True), args.wifi, args.bluetooth)
    except (OSError, ValueError) as err:
        parser.exit(1, f"{err}\n")

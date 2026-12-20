"""Verify PCI discovery and AX200 firmware intake, without emulating a radio."""
import argparse
import hashlib
import tempfile
from pathlib import Path

import pycdlib

from make_iso import build
from test_desktop_polish import boot


def verify(iso, work):
    source = pycdlib.PyCdlib()
    source.open(str(iso))
    try:
        for name in ("kernel.bin", "ax200.ucode", "ax211.ucode", "ax211.pnvm", "iwl-license.txt",
                     "limine-bios.sys", "limine-bios-cd.bin"):
            with (work / name).open("wb") as file:
                source.get_file_from_iso_fp(file, iso_path="/" + name.upper() + ";1")
    finally:
        source.close()
    payload = (work / "ax200.ucode").read_bytes()
    assert hashlib.sha256(payload).hexdigest() == "19db22bb74427b2be3490ea3dcd19f1a4f1821233c9bfdec822be5a10cf8d335"
    runtime = (work / "ax211.ucode").read_bytes()
    pnvm = (work / "ax211.pnvm").read_bytes()
    assert hashlib.sha256(runtime).hexdigest() == "fb3025e8033cd3e5a2872f3edbd475dc7d8a046041def6aae01e8db8cc6f3795"
    assert hashlib.sha256(pnvm).hexdigest() == "1597d11ad821a8e0c313c8bcac6201522407b10f60c78740bc057fac7f148d62"
    fixed = ["kernel.bin", "limine-bios.sys", "limine-bios-cd.bin", "limine.conf"]
    for data, expected in [(None, "Missing boot module"), (payload[:-1], "Truncated TLV payload"),
                           (payload, "API 77 image present")]:
        files = fixed.copy()
        menu = ("timeout: 0\n/Test\n    protocol: limine\n    kernel_path: boot():/kernel.bin\n"
                 "    cmdline: voryael ax200-fw ax211-fw\n")
        if data is not None:
            # The normal Live ISO reserves slots 0 and 1 for Browser.
            for name in ("slot0", "slot1", "ax200.ucode"):
                (work / name).write_bytes(data if name == "ax200.ucode" else b"unused")
                files.append(name)
                menu += "    module_path: boot():/" + name + "\n"
            for name in ("ax211.ucode", "ax211.pnvm"):
                files.append(name)
                menu += "    module_path: boot():/" + name + "\n"
            (work / "ax211.pnvm").write_bytes(pnvm if data == payload else pnvm[:-1])
        (work / "limine.conf").write_text(menu)
        test_iso = work / "boot.iso"
        build(test_iso, [(name, str(work / name)) for name in files])
        # Two real emulated PCI functions behind a PCI bridge. Neither is Wi-Fi.
        extra = ["-device", "pci-bridge,id=bridge,chassis_nr=1",
                 "-device", "pci-testdev,bus=bridge,addr=03.0,multifunction=on",
                 "-device", "pci-testdev,bus=bridge,addr=03.1"]
        with boot(test_iso, work, None, extra) as vm:
            vm.enter("net")
            vm.enter("ble scan")
            serial = (work / "serial").read_text()
            assert "[wifi] AX200 firmware: " + expected in serial, serial[-2000:]
            ax211 = ("Missing boot module" if data is None else
                     "API 89 + PNVM present" if data == payload else "Truncated PNVM data")
            assert "[wifi] AX211 files: " + ax211 in serial, serial[-2000:]
            assert "No USB HCI controller" in serial, serial[-2000:]
            assert "Wi-Fi (PCI): No recognized PCI adapter" in serial
            assert "No supported radio" in serial
            assert "[pci] 0x1:0x3.0x1 vendor=0x1b36" in serial, serial
        print("PASS:", expected)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        verify(args.iso.resolve(), Path(work))

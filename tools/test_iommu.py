"""Verify Q35 DMA and hotplug with real emulated device transactions."""
import argparse
from pathlib import Path
import re
from test_hardware import await_log, boot, create_data_image, image, nvme


def verify(kernel, work, model):
    work.mkdir(parents=True, exist_ok=False)
    iso = image(work, kernel, "disk=nvme@00:04.0/2")
    disk = work / "data.img"
    create_data_image(disk, 32)
    devices = ["-M", "q35", "-cpu", "max", "-smp", "4", "-m", "1024",
               "-device", model + "-iommu,intremap=off",
               *nvme(disk), "-device", "qemu-xhci,addr=5,id=x",
               "-device", "usb-kbd,bus=x.0,id=kbd",
               "-netdev", "user,id=n0", "-device", "e1000e,netdev=n0,addr=6"]
    with boot(iso, work, None, devices) as vm:
        vm.enter("nvmecheck")
        await_log(work, "[nvme] concurrent PRP reads verified")
        await_log(work, "NVMe range and boundary reads passed")
        if model == "amd":
            await_log(work, "AMD IVRS; no OS DMA isolation")
        else:
            await_log(work, "VT-d translation active")
        await_log(work, "boot keyboard ready")
        vm.cmd("device_del", id="kbd")
        await_log(work, "device removed")
        vm.enter("net")
        await_log(work, "ip: 10.0.2.")
        vm.enter("devices")
        text = await_log(work, "IRQs NVMe/xHCI=")
        if model == "intel":
            stats = re.search(r"VT-d domains=(\d+) pages=(\d+) revoked=(\d+) FSTS=(\w+)", text)
            assert stats and int(stats[1]) >= 3 and int(stats[2]) > 6, text[-1800:]
            assert int(stats[3]) >= 6 and int(stats[4], 16) == 0, stats[0]
            print(stats[0])
        print("PASS:", model, "NVMe PRP, xHCI detach and Ethernet")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    args = parser.parse_args()
    for model in ("intel", "amd"):
        verify(args.kernel.resolve(), args.work.resolve() / model, model)

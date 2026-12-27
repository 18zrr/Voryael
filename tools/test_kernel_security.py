"""Verify user placement, static PIE fixups, guards and entropy fallback in QEMU."""
import argparse
import json
from pathlib import Path
import re
import subprocess
from bench_kernel import digest
from test_native_run import ROOT, native_media
from test_desktop_polish import boot


def verify(kernel, work, kvm):
    work.mkdir(parents=True, exist_ok=False)
    trials = {}
    for name, cpu, fault, runs in (
        ("layout", "host" if kvm else "max", None, 6),
        ("relro", "max", 7, 1),
        ("guard", "max", 6, 1),
        ("nx", "max", 0x15, 1),
        ("no_cpu_entropy", "max,-rdrand,-rdseed", None, 1),
        ("rdrand", "max,-rdseed", None, 1),
        *((("rdseed", "host,-rdrand", None, 1), ("both", "host", None, 1)) if kvm else ()),
        ("pair", "max", None, 1),
    ):
        folder = work / name
        folder.mkdir()
        binary = folder / "test"
        pair = name == "pair"
        source = "ipc_pair.c" if pair else "kernel_layout.c"
        subprocess.run(["cc", "-O2", "-nostdlib", "-ffreestanding", "-fPIE", "-static-pie",
                        "-Wl,-z,relro,-z,now,-z,separate-code", "-mno-red-zone", "-fno-stack-protector",
                        "-ftls-model=local-exec", "-I", ROOT / "userland/include", "-D" + name.upper(),
                        ROOT / "tools/fixtures" / source, "-o", binary], check=True)
        headers = subprocess.check_output(["readelf", "-Wlrd", binary], text=True)
        (folder / "headers").write_text(headers)
        assert binary.read_bytes()[16:20] == b"\x03\0>\0" and "INTERP" not in headers
        assert pair or "R_X86_64_RELATIVE" in headers
        modules = [("a", binary), ("b", binary)] if pair else [("test", binary)]
        iso = native_media(folder, modules, "coretest ipc-pair" if pair else "coretest zenapp", "", kernel)
        data = trials[name] = {"program": digest(binary), "media": digest(iso), "logs": [], "layouts": []}
        for i in range(runs):
            trial = folder / str(i)
            trial.mkdir()
            args = ["-m", "512", "-cpu", cpu, "-accel", "kvm" if cpu.startswith("host") else "tcg,thread=multi",
                    "-smp", "2", "-no-reboot"]
            with boot(iso, trial, None, args, open_terminal=False, boot_timeout=90):
                serial = (trial / "serial").read_text()
            data["logs"].append(digest(trial / "serial"))
            if pair:
                assert "[ipc] service=1 status=0" in serial and "[ipc] service=2 status=270" in serial, serial[-1500:]
                continue
            frames = re.search(r"native frames before=(\d+) after=(\d+)", serial)
            assert frames and frames[1] == frames[2], serial[-1500:]
            status = 270 if fault else 0
            assert f"[runelf] status={status}\n" in serial, serial[-1500:]
            if fault:
                assert re.search(rf"user fault vector=14 .* cpl=0x3 error={fault:#x}\b", serial), serial[-1500:]
            expected = {"no_cpu_entropy": 0, "rdrand": 1, "rdseed": 2, "both": 3}.get(name)
            if expected is not None:
                assert f"sources={expected:016x}\n" in serial, serial[-1500:]
                assert ("[random] CPU and loader layout seed" if expected else
                        "[random] loader-only layout seed; hardware entropy unavailable") in serial
            row = {key: int(value, 16) for key, value in
                   re.findall(r"^(text|tls|stack|heap|map)=([a-f0-9]{16})$", serial, re.M)}
            assert len(row) == 5 and 0x400000 <= row["text"] < row["heap"] < row["map"] < row["stack"] < row["tls"]
            data["layouts"].append(row)
        if runs > 1:
            for key in ("text", "heap", "stack", "tls", "map"):
                assert len({r[key] for r in data["layouts"]}) >= 4
            assert len({r["map"] - r["heap"] for r in data["layouts"]}) >= 4
        print("PASS:", name, cpu, runs, "boots", flush=True)
        (work / "evidence.json").write_text(json.dumps({"kernel": digest(kernel), "trials": trials}, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--kvm", action="store_true")
    args = parser.parse_args()
    verify(args.kernel.resolve(), args.work.resolve(), args.kvm)

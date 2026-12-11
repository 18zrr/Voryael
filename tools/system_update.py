"""Offline transactional updates of a stopped Voryael raw VM image (not block devices)."""

import argparse
import fcntl
import hashlib
import http.client
import json
import os
import re
import secrets
import selectors
import shutil
import ssl
import stat
import struct
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
ESP = 69632 * 512
ESP_SIZE = 321536 * 512
SIZE = 192 << 20
MARKER = b"VPKGST01" + bytes(472)
EMPTY = MARKER + hashlib.sha256(MARKER).digest()
SYSTEM_RECORD = 4029 * 512


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def sync(path):
    fd = os.open(path, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def save(home, state):
    with tempfile.NamedTemporaryFile(dir=home, mode="w", delete=False) as f:
        json.dump(state, f)
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, home / "state")
    sync(home)


def event(state, action):
    p = state.get("pending", state)
    history = state.get("history", [])
    state["history"] = (
        history
        + [
            {
                "action": action,
                "utc": int(time.time()),
                "sequence": p["sequence"],
                "epoch": p["epoch"],
            }
        ]
    )[-32:]


def fetch(url, dest, limit=8 << 20):
    u = urlsplit(url)
    if u.scheme != "https" or not u.hostname or u.username is not None or u.fragment:
        raise ValueError("use an explicit HTTPS URL without userinfo or fragment")
    conn = http.client.HTTPSConnection(
        u.hostname, u.port, timeout=20, context=ssl.create_default_context()
    )
    try:
        conn.request("GET", (u.path or "/") + ("?" + u.query if u.query else ""))
        r = conn.getresponse()
        if r.status != 200:
            raise ValueError("HTTPS request failed (redirects disabled)")
        expected = r.length
        if expected is not None and expected > limit:
            raise ValueError("oversized response")
        received = 0
        with dest.open("xb") as f:
            while chunk := r.read(128 << 10):
                received += len(chunk)
                if received > limit:
                    raise ValueError("oversized response")
                f.write(chunk)
                print(f"Downloaded {received}/{expected or '?'} bytes", file=sys.stderr)
        if expected is not None and expected != received:
            raise ValueError("incomplete response")
    finally:
        conn.close()


def layout(image):
    table = json.loads(subprocess.check_output(["sfdisk", "--json", image]))[
        "partitiontable"
    ]
    expected = [
        (34, 2014),
        (2048, 2048),
        (4096, 32768),
        (36864, 32768),
        (69632, 321536),
    ]
    types = (
        ["21686148-6449-6E6F-744E-656564454649"]
        + ["0FC63DAF-8483-4772-8E79-3D69D8477DE4"] * 3
        + ["C12A7328-F81F-11D2-BA4B-00A0C93EC93B"]
    )
    if (
        image.stat().st_size != SIZE
        or table["label"] != "gpt"
        or table["sectorsize"] != 512
        or [p["type"].upper() for p in table["partitions"]] != types
        or [(p["start"], p["size"]) for p in table["partitions"]] != expected
    ):
        raise ValueError("unsupported installed GPT layout")
    with image.open("rb") as f:
        f.seek(2048 * 512)
        if f.read(8) != b"VACCOUNT":
            raise ValueError("installed accounts required")


def init_store(image):
    # Migrate only the documented unused, entirely zero remainder of the
    # account partition. Never reinterpret unknown data as free space.
    with image.open("r+b") as f:
        f.seek(2049 * 512)
        area = f.read(2047 * 512)
        for offset in (0, (3970 - 2049) * 512):
            h = area[offset : offset + 512]
            if h[:8] == b"VPKGST01" and hashlib.sha256(h[:480]).digest() == h[480:]:
                return
        if any(area):
            raise ValueError("account partition extension is not blank")
        f.seek(2049 * 512)
        f.write(EMPTY)


def system_record(image):
    with image.open("rb") as f:
        f.seek(SYSTEM_RECORD)
        data = f.read(512)
    if data == bytes(512):
        return None
    if data[:8] != b"VUPSYST1" or hashlib.sha256(data[:480]).digest() != data[480:]:
        raise ValueError("unrecognized system record; migration refused")
    sequence, epoch, active = struct.unpack_from("<QQQ", data, 8)
    return {
        "sequence": sequence,
        "epoch": epoch,
        "active": active,
        "root": data[32:64].hex(),
    }


def record_candidate(image, state, sequence, epoch, active, notes):
    data = bytearray(512)
    data[:8] = b"VUPSYST1"
    struct.pack_into("<QQQ", data, 8, sequence, epoch, active)
    data[32:64] = bytes.fromhex(state["root"])
    text = notes.encode("ascii")
    data[64] = len(text)
    data[65 : 65 + len(text)] = text
    data[480:] = hashlib.sha256(data[:480]).digest()
    with image.open("r+b") as f:
        f.seek(SYSTEM_RECORD)
        f.write(data)


def provision_template(image):
    """Reserve store space in a new installer template and bind its explicit root."""
    init_store(image)
    root = os.environ.get("VORYAEL_UPDATE_ROOT")
    if root is not None:
        if (
            not re.fullmatch(r"[a-fA-F0-9]{64}", root)
            or system_record(image) is not None
        ):
            raise ValueError("invalid root or already provisioned installer template")
        record_candidate(image, {"root": root}, 0, 0, 0, "Initial installation")


def verify_bundle(root, role, sequence, epoch, bundle, output=None):
    args = [
        "cargo",
        "run",
        "--locked",
        "--quiet",
        "-p",
        "voryael-update",
        "--features",
        "host-cli",
        "--bin",
        "vup-verify",
        "--",
        root,
        role,
        str(sequence),
        str(epoch),
        bundle,
    ]
    if output is not None:
        args.append(output)
    result = subprocess.check_output(args, cwd=ROOT, text=True)
    fields, notes = result.rstrip("\n").split("\n", 1)
    seq, epoch, expires = map(int, fields.split())
    return seq, epoch, expires, notes


def firmware_args(mode, work):
    if mode == "bios":
        return []
    ovmf = Path("/usr/share/edk2/x64")
    variables = work / "vars.fd"
    shutil.copyfile(ovmf / "OVMF_VARS.4m.fd", variables)
    return [
        "-drive",
        f"if=pflash,readonly=on,format=raw,file={ovmf}/OVMF_CODE.4m.fd",
        "-drive",
        f"if=pflash,format=raw,file={variables}",
    ]


def trial(image, mode, timeout=60):
    args = [
        "qemu-system-x86_64",
        "-m",
        "1024",
        "-cpu",
        "max",
        "-display",
        "none",
        "-nic",
        "none",
        "-monitor",
        "none",
        "-no-reboot",
        "-serial",
        "stdio",
        "-drive",
        f"file={image},if=ide,index=0,format=raw,snapshot=on",
        "-boot",
        "c",
    ]
    with (
        tempfile.TemporaryDirectory(dir=image.parent) as tmp,
        subprocess.Popen(
            args + firmware_args(mode, Path(tmp)), stdout=subprocess.PIPE
        ) as vm,
    ):
        try:
            end = time.monotonic() + timeout
            tail = b""
            with selectors.DefaultSelector() as sel:
                sel.register(vm.stdout, selectors.EVENT_READ)
                while time.monotonic() < end and sel.select(
                    max(0, end - time.monotonic())
                ):
                    chunk = os.read(vm.stdout.fileno(), 4096)
                    if not chunk:
                        break
                    tail = (tail + chunk)[-8192:]
                    if b"Voryael Login\n" in tail.replace(b"\r", b""):
                        return
            raise ValueError(
                "trial did not reach installed login; original disk remains active"
            )
        finally:
            vm.kill()


@contextmanager
def locked_image(path):
    # QEMU uses POSIX/OFD byte-range locks. Keep an OFD lock across opens
    # by sfdisk/mtools, and a manager lock across atomic inode replacement.
    fd = os.open(path, os.O_RDWR | os.O_NOFOLLOW | os.O_NONBLOCK)
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_nlink != 1 or st.st_size != SIZE:
            raise ValueError(
                "one explicitly selected unaliased 192 MiB regular image required"
            )
        fcntl.fcntl(
            fd,
            fcntl.F_OFD_SETLK,
            struct.pack("@hhqqi", fcntl.F_WRLCK, os.SEEK_SET, 0, 0, 0),
        )
        yield
    finally:
        os.close(fd)


def prepare(image, home, state, source, rollback):
    if "pending" in state:
        raise ValueError("cancel or complete the pending transaction")
    layout(image)
    record = system_record(image)
    if record and any(
        record[k] != state[k] for k in ("sequence", "epoch", "root", "active")
    ):
        raise ValueError("image and enrolled system metadata disagree")
    if not record and state["sequence"]:
        raise ValueError("previously managed system record missing")
    with tempfile.TemporaryDirectory(dir=home) as tmp:
        work = Path(tmp)
        payload = work / "payload"
        if rollback:
            if source != state.get("recovery"):
                raise ValueError("type the recorded recovery kernel digest")
            shutil.copyfile(home / source, payload)
            if digest(payload) != source:
                raise ValueError("recovery kernel damaged")
            seq, epoch, expires = state["sequence"], state["epoch"], None
            notes = "Operator-authorized recovery"
        else:
            bundle = work / "bundle"
            if source.startswith("https://"):
                fetch(source, bundle)
            else:
                src = Path(source)
                if not src.is_file() or src.stat().st_size > 8 << 20:
                    raise ValueError("expected bounded regular bundle")
                shutil.copyfile(src, bundle)
            seq, epoch, expires, notes = verify_bundle(
                state["root"],
                "system",
                state["sequence"],
                state["epoch"],
                bundle,
                payload,
            )
        candidate = work / "trial.img"
        shutil.copy2(image, candidate)
        init_store(candidate)
        active = state["recovery_active"] if rollback else seq
        record_candidate(candidate, state, seq, epoch, active, notes)
        # Bound host FAT tools to this partition, including on corrupt input.
        spec = work / "esp"
        with candidate.open("rb") as src, spec.open("xb") as dst:
            src.seek(ESP)
            for _ in range(ESP_SIZE // (64 * 1024)):
                dst.write(src.read(64 * 1024))
        if spec.stat().st_size != ESP_SIZE:
            raise ValueError("short ESP")
        subprocess.run(["fsck.fat", "-n", spec], check=True)
        old = work / "previous"
        data = payload.read_bytes()
        (length,) = struct.unpack_from("<I", data, 8)
        if data[:8] != b"VORYIMG1" or length > len(data) - 12:
            raise ValueError("invalid system payload")
        previous_files = []
        for name, part in (
            ("system.bin", data[12 : 12 + length]),
            ("accounts.zip", data[12 + length :]),
        ):
            new = work / name
            new.write_bytes(part)
            original = work / ("old-" + name)
            subprocess.run(["mcopy", "-i", spec, "::" + name, original], check=True)
            previous_files.append(original.read_bytes())
            subprocess.run(["mcopy", "-o", "-i", spec, new, "::" + name], check=True)
            check = work / ("check-" + name)
            subprocess.run(["mcopy", "-i", spec, "::" + name, check], check=True)
            if check.read_bytes() != part:
                raise ValueError("candidate readback failed")
        subprocess.run(["fsck.fat", "-n", spec], check=True)
        if spec.stat().st_size != ESP_SIZE:
            raise ValueError("unexpected ESP length")
        with spec.open("rb") as src, candidate.open("r+b") as dst:
            dst.seek(ESP)
            shutil.copyfileobj(src, dst)
        old.write_bytes(
            b"VORYIMG1"
            + struct.pack("<I", len(previous_files[0]))
            + b"".join(previous_files)
        )
        previous = digest(old)
        os.replace(old, home / previous)
        sync(home / previous)
        sync(candidate)
        p = {
            "sequence": seq,
            "epoch": epoch,
            "active": active,
            "expires": expires,
            "notes": notes,
            "previous": previous,
            "base": digest(image),
            "candidate": digest(candidate),
            "healthy": False,
        }
        if not rollback:
            p["bundle"] = digest(bundle)
            os.replace(bundle, home / "system.vup")
            sync(home / "system.vup")
        os.replace(candidate, home / "candidate")
        state["pending"] = p
        event(state, "recovery staged" if rollback else "release staged")
        save(home, state)
        print(f"Staged {len(data)} verified bytes: {notes}")


def finalize(home, state):
    event(state, "confirmed")
    p = state.pop("pending")
    state.update(
        sequence=p["sequence"],
        epoch=p["epoch"],
        recovery_active=state["active"],
        active=p["active"],
        recovery=p["previous"],
    )
    save(home, state)


def interactive_review(home, state, display=None, qmp=None, serial=None):
    p = state["pending"]
    bundle = home / "system.vup"
    if not p.get("bundle") or digest(bundle) != p["bundle"]:
        raise ValueError("interactive review requires the staged signed bundle")
    with tempfile.TemporaryDirectory(dir=home) as tmp:
        work = Path(tmp)
        image = work / "review.img"
        shutil.copyfile(home / "candidate", image)
        ticket = bytearray(512)
        ticket[:8] = b"VUPTRIAL"
        ticket[16:32] = secrets.token_bytes(16)
        ticket[32:64] = bytes.fromhex(p["bundle"])
        struct.pack_into("<QQ", ticket, 64, state["sequence"], state["epoch"])
        ticket[480:] = hashlib.sha256(ticket[:480]).digest()
        with image.open("r+b", buffering=0) as disk:
            offset = 4030 * 512
            if os.pread(disk.fileno(), 512, offset) != bytes(512):
                raise ValueError("review sector not reserved")
            os.pwrite(disk.fileno(), ticket, offset)
            usb = work / "system-usb.img"
            with usb.open("xb") as f:
                f.write(b"VUPSYS01" + struct.pack("<I", bundle.stat().st_size))
                f.seek(512)
                with bundle.open("rb") as src:
                    shutil.copyfileobj(src, f)
                f.truncate(16 << 20)
            print(
                "Log in as the first account, then open Settings → Updater.", flush=True
            )
            args = [
                "qemu-system-x86_64",
                "-m",
                "1024",
                "-cpu",
                "max",
                "-nic",
                "none",
                "-boot",
                "c",
                "-drive",
                f"if=ide,index=0,file={image},format=raw",
                "-device",
                "qemu-xhci,id=x",
                "-drive",
                f"if=none,id=u,file={usb},format=raw,readonly=on",
                "-device",
                "usb-storage,bus=x.0,drive=u",
            ]
            if display:
                args += ["-display", display]
            if qmp:
                args += ["-qmp", f"unix:{qmp},server=on,wait=off"]
            if serial:
                args += ["-serial", f"file:{serial}"]
            return await_decision(
                args + firmware_args(state["firmware"], work), disk, offset, ticket
            )


def await_decision(args, disk, offset, ticket):
    with subprocess.Popen(args) as vm:
        try:
            while vm.poll() is None:
                record = os.pread(disk.fileno(), 512, offset)
                if (
                    record[8] in (1, 2)
                    and record[:8] == ticket[:8]
                    and record[9:480] == ticket[9:480]
                ) and record[480:] == hashlib.sha256(record[:480]).digest():
                    return record[8] == 1
                time.sleep(0.15)
            return False
        finally:
            if vm.poll() is None:
                vm.terminate()


def execute(image, home, a):
    if a.action == "enroll":
        if (home / "state").exists() or not re.fullmatch(
            r"[a-fA-F0-9]{64}", a.value or ""
        ):
            raise ValueError(
                "provide a 32-byte root hex for a previously unenrolled image"
            )
        layout(image)
        record = system_record(image)
        if record and record["root"] != a.value.lower():
            raise ValueError("root differs from previously enrolled image")
        enrolled = record or {
            "root": a.value.lower(),
            "sequence": 0,
            "epoch": 0,
            "active": 0,
        }
        enrolled["firmware"] = a.firmware or "bios"
        save(home, enrolled)
        return
    state = json.loads((home / "state").read_text())
    state.setdefault("firmware", "bios")
    candidate = home / "candidate"
    p = state.get("pending")
    if p and p.get("publishing"):
        # A crash can interrupt either directory sync after rename. The new
        # disk's receipt survives ordinary subsequent guest file changes.
        receipt = system_record(image)
        if receipt and receipt == {
            "sequence": p["sequence"],
            "epoch": p["epoch"],
            "active": p["active"],
            "root": state["root"],
        }:
            finalize(home, state)
            p = None
        elif not candidate.exists():
            raise ValueError(
                "publication incomplete: candidate missing and old receipt still active"
            )
    if a.action == "status":
        print(json.dumps(state, indent=2))
    elif a.action in ("stage", "rollback"):
        if not a.value:
            raise ValueError("bundle/URL or recovery digest required")
        prepare(image, home, state, a.value, a.action == "rollback")
    elif not p:
        raise ValueError("no pending transaction")
    elif a.action == "cancel":
        event(state, "cancelled")
        state.pop("pending")
        save(home, state)
        candidate.unlink(missing_ok=True)
    else:
        if digest(candidate) != p["candidate"] or digest(image) != p["base"]:
            raise ValueError("disk changed since staging; cancel and restage")
        if p["expires"] is not None and time.time() >= p["expires"]:
            raise ValueError("metadata expired since staging")
        if a.action in ("trial", "review"):
            p["healthy"] = False
            save(home, state)
        if a.action == "review":
            if not interactive_review(home, state, a.display, a.qmp, a.serial):
                event(state, "review cancelled")
                state.pop("pending")
                save(home, state)
                candidate.unlink()
                print("Cancelled; original disk remains active")
                return
            if digest(candidate) != p["candidate"] or digest(image) != p["base"]:
                raise ValueError("disk changed during review")
            if time.time() >= p["expires"]:
                raise ValueError("system metadata expired")
            p["healthy"] = True
        if a.action == "trial":
            try:
                trial(candidate, state["firmware"])
            except (OSError, ValueError):
                event(state, "trial failed")
                save(home, state)
                raise
            p["healthy"] = True
            event(state, "boot reached login")
            save(home, state)
            print("Trial reached installed login; explicit confirm required")
        elif p["healthy"]:
            p["publishing"] = True
            save(home, state)
            os.replace(candidate, image)
            sync(image.parent)
            sync(home)
            finalize(home, state)
            print("Confirmed")
        else:
            raise ValueError("no successful trial boot")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument(
        "action",
        choices=(
            "enroll",
            "stage",
            "trial",
            "review",
            "confirm",
            "rollback",
            "cancel",
            "status",
        ),
    )
    parser.add_argument("value", nargs="?")
    parser.add_argument(
        "--firmware",
        choices=("bios", "uefi"),
        help="trial firmware for this image (enrollment only; default bios)",
    )
    parser.add_argument(
        "--display", choices=("gtk", "none"), help="interactive review display"
    )
    parser.add_argument("--qmp", type=Path, help="local QMP socket for headless review")
    parser.add_argument(
        "--serial", type=Path, help="new local serial transcript for headless review"
    )
    a = parser.parse_args()
    if a.firmware and a.action != "enroll":
        parser.error("--firmware is recorded on enrollment")
    image = a.image.absolute()
    if a.serial:
        with a.serial.open("xb"):
            pass
    if a.qmp and (a.qmp.exists() or "," in str(a.qmp)):
        parser.error("new local QMP socket required")
    if not stat.S_ISREG(image.lstat().st_mode) or "," in str(image):
        parser.error("expected a regular raw image without commas in path")
    home = image.with_name(image.name + ".updates")
    if a.action == "enroll":
        home.mkdir(mode=0o700, exist_ok=True)
    if (
        home.is_symlink()
        or home.stat().st_mode & 0o077
        or home.stat().st_uid != os.getuid()
    ):
        parser.error("private owner-only update directory required")
    with (home / "lock").open("a+b") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with locked_image(image):
            execute(image, home, a)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as e:
        raise SystemExit(str(e))

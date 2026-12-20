"""Host-only Ed25519 delegation and signing. Inputs are explicit local files."""

import argparse
import hashlib
import json
import os
import re
import struct
from pathlib import Path

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from system_update import MAX_SYSTEM

ROLES = {"system": 1, "packages": 2}


def key(path):
    k = serialization.load_pem_private_key(path.read_bytes(), password=None)
    if not isinstance(k, Ed25519PrivateKey):
        raise TypeError("Ed25519 private key required")
    return k


def text(value):
    data = value.encode("ascii")
    return bytes([len(data)]) + data


def name(value):
    if not re.fullmatch(r"[a-z][a-z0-9._-]{0,31}", value):
        raise ValueError(f"invalid package or file name: {value!r}")
    return text(value)


def snapshot(path):
    packages = json.loads(path.read_text())
    if len(packages) > 32:
        raise ValueError("maximum 32 packages")
    out = bytearray([len(packages)])
    for pkg in packages:
        out += name(pkg["name"]) + struct.pack("<I", pkg["version"])
        deps = pkg.get("requires", {})
        out.append(len(deps))
        for dep, minimum in deps.items():
            out += name(dep) + struct.pack("<I", minimum)
        conflicts = pkg.get("conflicts", [])
        out.append(len(conflicts))
        for other in conflicts:
            out += name(other)
        out.append(len(pkg["files"]))
        for dest, source in pkg["files"].items():
            directory = path.resolve().parent
            file = (directory / source).resolve()
            if Path(source).is_absolute() or not file.is_relative_to(directory):
                raise ValueError(
                    "package sources must stay inside the manifest directory"
                )
            if not file.is_file() or file.stat().st_size > 480 * 1024:
                raise ValueError("expected bounded regular file")
            data = file.read_bytes()
            out += name(dest) + struct.pack("<I", len(data)) + data
            if len(out) > 480 * 1024:
                raise ValueError("package snapshot exceeds bank")
    return bytes(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    gen = sub.add_parser("keygen")
    gen.add_argument("output", type=Path)
    cert = sub.add_parser("delegate")
    cert.add_argument("root", type=Path)
    cert.add_argument("public_hex")
    cert.add_argument("role", choices=ROLES)
    cert.add_argument("epoch", type=int)
    cert.add_argument("expires", type=int, help="exclusive UTC Unix timestamp")
    cert.add_argument("output", type=Path)
    sign = sub.add_parser("sign")
    for n in ("delegate", "certificate", "input", "output"):
        sign.add_argument(n, type=Path)
    sign.add_argument("sequence", type=int)
    sign.add_argument("expires", type=int)
    sign.add_argument("changelog")
    sign.add_argument(
        "--notices", type=Path, help="system kernel dependency notice archive"
    )
    a = parser.parse_args()
    if a.action == "keygen":
        k = Ed25519PrivateKey.generate()
        with os.fdopen(
            os.open(a.output, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb"
        ) as f:
            f.write(
                k.private_bytes(
                    serialization.Encoding.PEM,
                    serialization.PrivateFormat.PKCS8,
                    serialization.NoEncryption(),
                )
            )
        print(k.public_key().public_bytes_raw().hex())
        return
    if a.action == "delegate":
        pub = bytes.fromhex(a.public_hex)
        if len(pub) != 32 or a.epoch < 1:
            parser.error("invalid public key or epoch")
        body = (
            b"VORYKEY1" + struct.pack("<BQQ", ROLES[a.role], a.epoch, a.expires) + pub
        )
        bundle = body + key(a.root).sign(body)
    else:
        k = key(a.delegate)
        cert = a.certificate.read_bytes()
        if (
            len(cert) != 121
            or cert[:8] != b"VORYKEY1"
            or cert[8] not in ROLES.values()
            or cert[25:57] != k.public_key().public_bytes_raw()
        ):
            parser.error("certificate does not match delegate")
        if not re.fullmatch(r"[ -~]{1,96}", a.changelog) or a.sequence < 1:
            parser.error("invalid sequence or changelog")
        if cert[8] == 2:
            payload = snapshot(a.input)
        else:
            if a.notices is None:
                parser.error("system updates require --notices")
            kernel = a.input.read_bytes()
            payload = (
                b"VORYIMG1"
                + struct.pack("<I", len(kernel))
                + kernel
                + a.notices.read_bytes()
            )
        body = (
            cert
            + b"VORYX641"
            + struct.pack("<BQQI", 1, a.sequence, a.expires, len(payload))
            + hashlib.sha256(payload).digest()
            + text(a.changelog)
        )
        bundle = body + k.sign(body) + payload
        if len(bundle) > (480 * 1024 if cert[8] == 2 else MAX_SYSTEM):
            parser.error("bundle too large")
    with a.output.open("xb") as file:
        file.write(bundle)


if __name__ == "__main__":
    main()

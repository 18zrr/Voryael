"""Inventory the pinned candidate trees. Reading source does not run upstream build scripts."""

import argparse
import gzip
import hashlib
import json
import re
import subprocess
import tempfile
import tomllib
from pathlib import Path

from build_apps import LUA, NAMES, PICO, PICO_BUILD, PYTHON, ROOT, WORK, build, checkout

PINS = {
    "redox-os/ion": "e9b3ca48b7ab6444498d5c3aa902d471ce29f759",
    "alacritty/vte": "d1734759ab57493d4de707c4ec20523e386e746d",
    "helix-editor/helix": "ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4",
    "image-rs/image": "e70e9fe5073f4b298a33b72993847241a8eaaca6",
    "kyren/piccolo": "ce709eb1dae5c543cbc78e7e12bb80249d88c55f",
    "RustPython/RustPython": "1ad89e3f718a13ef8bbe610729d9da9b5f6be0de",
    "wasmi-labs/wasmi": "b54d17712f5769c7e370a4347c4fe72e76c7c957",
    "redox-os/orbclient": "861606ee7aaca28e87dc2836f228e7b6b203dec4",
    "asterinas/asterinas": "9712aa12f34f022364dee30293bbc41bef15b5fc",
}


def inventory(repo, pin):
    root = checkout(repo, pin)
    entries = (
        subprocess.check_output(["git", "-C", root, "ls-files", "-s", "-z"])
        .decode()
        .split("\0")
    )
    notices = {}
    files = {}
    manifests = {}
    locks = {}
    for entry in filter(None, entries):
        attr, name = entry.split("\t", 1)
        mode, oid, _ = attr.split()
        path = Path(name)
        record = {"blob": oid, "mode": mode}
        files[name] = record
        if re.search(r"licen[sc]e|copying|copyright|notice", path.name, re.IGNORECASE):
            notices.setdefault(str(path.parent), []).append(name)
        if mode not in ("100644", "100755"):
            continue  # Do not dereference an upstream symlink/submodule.
        if path.name in ("Cargo.toml", "Cargo.lock"):
            # Keep full feature and target-specific edges, including build,
            # development and unselected options. Not a guest link graph.
            with (root / path).open("rb") as f:
                try:
                    data = tomllib.load(f)
                except tomllib.TOMLDecodeError:
                    record["manifest"] = "nonliteral template; inspect git blob"
                else:
                    (locks if path.name == "Cargo.lock" else manifests)[name] = data
        if path.suffix.lower() in (".rs", ".h", ".c", ".s", ".cpp", ".py", ".toml"):
            text = (root / path).read_text(errors="replace")
            spdx = re.findall(r"SPDX-License-Identifier:\s*([^\n\"<>]+)", text)
            if spdx:
                record["inline_spdx"] = sorted({s.strip(" */") for s in spdx})
            credits = [
                line.strip()[:300]
                for line in text.splitlines()
                if re.search(r"copyright\s+(?:\(c\)\s*)?\d{4}", line, re.IGNORECASE)
            ]
            if credits:
                record["inline_copyright"] = credits
    for name, record in files.items():
        record["ancestor_notice_files"] = [
            p for d in Path(name).parents for p in notices.get(str(d), [])
        ]
    return {"commit": pin, "files": files, "manifests": manifests, "lockfiles": locks}


def linked_objects():
    """Relink privately; report only when the ELFs match the installed build."""
    pico = checkout(
        "picolibc/picolibc", PICO, ROOT / "target/servo-qa/port-dev/pico-src"
    )
    lua = checkout("lua/lua", LUA)
    mp = checkout("micropython/micropython", PYTHON)
    sources = {}
    for row in json.loads((PICO_BUILD / "compile_commands.json").read_text()):
        filename = Path(row["directory"], row["file"]).resolve().relative_to(pico)
        sources.setdefault(Path(row["output"]).name, set()).add(filename)
    result = {}
    with tempfile.TemporaryDirectory(dir=WORK) as tmp:
        stage = Path(tmp)
        binaries = build(stage, lua, mp, WORK / "sysroot", link_maps=True)
        for name in NAMES:
            data = (binaries / name).read_bytes()
            if data != (WORK / "bin" / name).read_bytes():
                raise ValueError(f"{name}: relink differs from installed build")
            text = (stage / f"{name}.map").read_text()
            objects = sorted(set(re.findall(r"(\S+(?:\.o|\.a\(.+?\.o\))):\(\.", text)))
            members = set(re.findall(r"libc\.a\(([^)]+)\):\(\.", text))
            selected = []
            for member in sorted(members):
                matches = sources[member]
                if len(matches) != 1:
                    raise ValueError(f"{member}: ambiguous Picolibc source {matches}")
                (path,) = matches
                selected.append(str(path))
            result[name] = {
                "elf_sha256": hashlib.sha256(data).hexdigest(),
                "section_objects": [Path(obj).name for obj in objects],
                "picolibc_sources": selected,
            }
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--links",
        action="store_true",
        help="also verify and inventory installed ELF links",
    )
    args = parser.parse_args()
    audit = {repo: inventory(repo, pin) for repo, pin in PINS.items()}
    if args.links:
        audit["linked_objects"] = linked_objects()
    audit["linked_crates"] = json.loads(
        subprocess.check_output(
            [
                "cargo",
                "metadata",
                "--format-version=1",
                "--locked",
                "--manifest-path",
                ROOT / "userland/apps/Cargo.toml",
            ]
        )
    )
    dest = WORK / "source-audit.json.gz"
    with (
        dest.open("wb") as raw,
        gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as out,
    ):
        out.write(json.dumps(audit, sort_keys=True, default=str).encode())
    print(
        f"{sum(len(audit[r]['files']) for r in PINS)} tracked paths, {len(PINS)} revisions: {dest}"
    )

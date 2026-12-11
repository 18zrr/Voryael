"""Bundle the source inputs of the statically linked installer, including uncommitted local sources."""
import hashlib
import json
import subprocess
import sys
import tomllib
import zipfile
from pathlib import Path


def cargo(*args):
    return subprocess.check_output(["cargo", *args], text=True)


def bundle(output):
    root = Path.cwd()
    graph = json.loads(cargo("metadata", "--locked", "--format-version=1", "--features",
                             "voryael-kernel/installer-media", "--filter-platform", "x86_64-unknown-linux-gnu"))
    packages = {(p["name"], p["version"]): p for p in graph["packages"]}
    locks = {(p["name"], p["version"]): p for p in tomllib.loads(Path("Cargo.lock").read_text())["package"]}
    dependencies = cargo("tree", "--locked", "-p", "voryael-kernel", "--features", "installer-media",
                         "-e", "normal,build", "--no-dedupe", "--prefix", "none", "--format", "{p}")
    files = {Path(p) for p in ("Cargo.toml", "Cargo.lock", "LICENSE", "release-codenames.txt",
                                "kernel/Makefile", "kernel/linker-limine.ld", "kernel/linker.ld",
                                "docs/keybinds.txt", "build_installer.sh", "build_iso.sh",
                                "tools/make_iso.py", "tools/release_metadata.py",
                                "tools/installer_sources.py", "tools/generate_ui_art.py",
                                "tools/generate_font.py", "tools/generate_branding.py")}
    files.update(Path("LICENSES").glob("*"))
    files.update(Path("installer/slint").rglob("*"))
    for package in packages.values():
        if package["id"] not in graph["workspace_members"]:
            continue
        directory = Path(package["manifest_path"]).parent.relative_to(root)
        files.update(directory.glob("Cargo.toml"))
        files.update(directory.glob("build.rs"))
        for folder in ("src", "examples"):
            files.update((directory / folder).rglob("*"))
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED) as archive:
        for path in sorted(files):
            if path.is_file():
                archive.write(path)
        inventory = []
        for line in sorted(set(dependencies.splitlines())):
            name, version, *_ = line.split()
            key = name, version.removeprefix("v")
            package = packages[key]
            if not package["source"]:
                continue
            src = Path(package["manifest_path"]).parent
            crate = src.parents[2] / "cache" / src.parent.name / (src.name + ".crate")
            checksum = hashlib.sha256(crate.read_bytes()).hexdigest()
            if checksum != locks[key]["checksum"]:
                raise ValueError(f"{crate} differs from Cargo.lock")
            archive.write(crate, "crates/" + crate.name, compress_type=zipfile.ZIP_STORED)
            inventory.append(f"{name} {version}  {checksum}  {package['license']}")
        archive.writestr("crates/INVENTORY.txt", "\n".join(inventory) + "\n")


if __name__ == "__main__":
    bundle(sys.argv[1])

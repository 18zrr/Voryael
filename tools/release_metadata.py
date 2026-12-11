"""Read canonical OS release metadata (Python 3.11+); never choose a codename."""
import argparse
import os
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parent.parent


def workspace_package():
    return tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]


def metadata():
    version = workspace_package()["version"]
    series = ".".join(version.split(".")[:2])
    names = dict(line.split("=", 1) for line in
                 (ROOT / "release-codenames.txt").read_text().splitlines() if line)
    if series not in names:
        raise ValueError(f"Unassigned series {series}: request codename approval")
    return version, names[series]


def live_iso():
    version, codename = metadata()
    return ROOT / f"voryael-v{version}-{codename.lower()}-x86_64-live.iso"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("field", choices=["title", "version", "codename", "iso", "bios", "uefi", "repository"])
    args = parser.parse_args()
    if args.field == "repository":
        print(os.environ.get("VORYAEL_REPOSITORY_URL") or workspace_package()["repository"])
        return
    version, codename = metadata()
    stem = f"voryael-v{version}-{codename.lower()}-x86_64"
    print({
        "title": f"Voryael v{version} — {codename}",
        "version": version, "codename": codename,
        "iso": stem + ".iso", "bios": stem + "-bios.img", "uefi": stem + "-uefi.img",
    }[args.field])


if __name__ == "__main__":
    main()

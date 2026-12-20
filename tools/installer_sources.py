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
                             "voryael-kernel/installer-media,voryael-kernel/installed-system,voryael-kernel/ext4-qualification",
                             "--filter-platform", "x86_64-unknown-linux-gnu"))
    packages = {(p["name"], p["version"]): p for p in graph["packages"]}
    locks = {(p["name"], p["version"]): p for p in tomllib.loads(Path("Cargo.lock").read_text())["package"]}
    dependencies = cargo("tree", "--locked", "-p", "voryael-kernel", "--features", "installer-media,installed-system,ext4-qualification",
                         "-e", "normal,build", "--no-dedupe", "--prefix", "none", "--format", "{p}")
    files = {Path(p) for p in ("Cargo.toml", "Cargo.lock", ".cargo/config.toml", "LICENSE", "release-codenames.txt",
                                "kernel/Makefile", "kernel/linker-limine.ld", "kernel/linker.ld",
                                "docs/keybinds.txt", "build_installer.sh", "build_iso.sh",
                                "tools/make_iso.py", "tools/release_metadata.py", "tools/archive_iso.py",
                                 "tools/installer_sources.py", "tools/account_notices.py", "tools/system_update.py",
                                 "tools/sign_update.py", "tools/package_media.py",
                                 "boot/firmware/iwlwifi-so-a0-gf-a0-89.ucode", "boot/firmware/iwlwifi-so-a0-gf-a0.pnvm",
                                 "boot/firmware/LICENCE.iwlwifi_firmware",
                                "tools/generate_ui_art.py", "tools/build_apps.py", "userland/examples/foreground.c",
                                "tools/test_stylo_port.py", "tools/data_image.py", "tools/test_browser_port.py",
                                "tools/test_native_run.py", "tools/servo_c_sysroot.py", "tools/servo_network_test.py",
                                "tools/servo_dns_test.py", "userland/browser/welcome.html",
                                "tools/generate_font.py", "tools/generate_branding.py")}
    files.update(Path("LICENSES").glob("*"))
    files.update(Path("boot/firmware").glob("iwlwifi-*-72.*"))
    # Include the networking gates and the guest/installer fixtures they import.
    files.update(map(Path, ("tools/test_network.py", "tools/test_network_bridge.py",
                            "tools/test_network_policy.py", "tools/test_browser_failover.py",
                            "tools/test_wifi_discovery.py", "tools/qemu_cpu.py",
                              "tools/bench_kernel.py", "tools/fixtures/kernel_bench.c", "tools/fixtures/kernel_mix.c",
                               "tools/fixtures/kernel_messages.c", "tools/fixtures/kernel_timing.c",
                             "tools/check_kernel.py", "tools/test_apps_stage.py", "tools/package_sdk.py",
                             "tools/fixtures/foreground_window.rs", "userland/examples/endpoint.c",
                             "userland/examples/system_info.c", "docs/native-app-abi.md",
                            "tools/test_hardware.py", "tools/test_iommu.py", "tools/test_core.py", "tools/fixtures/ipc_pair.c",
                             "tools/test_kernel_platform.py", "tools/test_ext4.py", "tools/fixtures/pressure.c",
                            "tools/fixtures/xstate.c", "tools/fixtures/async_read.c",
                            "tools/test_zenith_app.py", "tools/fixtures/poll.c", "tools/fixtures/signal_wait.c",
                            "tools/test_desktop_polish.py", "tools/test_graphics_stage.py",
                            "tools/test_installer.py", "tools/test_installer_media.py",
                            "tools/test_servo_desktop.py", "tools/test_update_stage.py",
                            "tools/test_ext4_installer.py", "tools/test_aurora_pointer.py",
                            "boot/limine-native.conf", "boot/firmware/iwlwifi-cc-a0-77.ucode",
                            "boot/wallpaper.png")))
    files.update(Path("installer/slint").rglob("*"))
    files.update(Path("userland/include").rglob("*"))
    files.update(Path("userland/browser/port").rglob("*"))
    files.update(Path("userland/browser/servo").glob("*"))
    files.update(path for path in Path("userland/apps").rglob("*") if "target" not in path.parts)
    for package in packages.values():
        if package["id"] not in graph["workspace_members"]:
            continue
        directory = Path(package["manifest_path"]).parent.relative_to(root)
        files.update(directory.glob("Cargo.toml"))
        files.update(directory.glob("build.rs"))
        for folder in ("src", "examples", "tests"):
            files.update((directory / folder).rglob("*"))
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED) as archive:
        for path in sorted(files):
            if path.is_file() and "__pycache__" not in path.parts:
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

#!/usr/bin/env python3
"""Build Servo's pinned Stylo for Zenith and execute its CSS worker in QEMU."""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import shlex
import subprocess
import tarfile
import tempfile
import tomllib
import zlib
from urllib.request import urlopen

from test_browser_port import PORT, NATIVE_FLAGS, native_build_env, pack_notices, verify_static
from test_native_run import ROOT, run
from servo_c_sysroot import build_c_sysroot, build_cxx_sysroot, build_clang_driver, stage_crate, PORT_CRATES, ENGINE_ONLY_CRATES
from servo_network_test import verify_guest_fetch, verify_tcp_descriptors, verify_webview_http
from servo_dns_test import verify_guest_dns


STYLO = "9ff55800b10ca9ba9174b81b175a53bf7cf50369"
SERVO = "394406230be6aacf7afc13a622a3ab27076c0c60"


def stage_engine(work, checkout, stylo, full_engine):
    """Stage libservo from its pinned Git tree and lockfile, with native target patches."""
    servo = work / "servo"
    servo.mkdir()
    archive = work / "servo.tar"
    subprocess.run(["git", "-C", checkout, "archive", "-o", archive, SERVO, "Cargo.toml",
                    "Cargo.lock", "README.md", "LICENSE", "LICENSE_WHATWG_SPECS", "components", "ffi", "ports", "resources",
                    "support", "tests/capi", "tests/unit"], check=True)
    subprocess.run(["tar", "-xf", archive, "-C", servo], check=True)
    subprocess.run(["patch", "--batch", "--fuzz=0", "-p1", "-i", PORT / "servo-swgl.patch"],
                   cwd=servo, check=True)
    for source in ("swgl_surface.rs", "rendering_context_zenith.rs"):
        shutil.copyfile(PORT / source, servo / "components/shared/paint" / source)
    if full_engine:
        # Both users of gaol compile their sandbox code only with multiprocess.
        subprocess.run(["patch", "--batch", "--fuzz=0", "-p1", "-i", PORT / "servo-0.9.0.patch"],
                       cwd=servo, check=True)
        subprocess.run(["patch", "--batch", "--fuzz=0", "-p1", "-i", PORT / "servo-platform.patch"],
                       cwd=servo, check=True)
        shutil.copyfile(PORT / "zenith_fonts.rs", servo / "components/shared/fonts/zenith_fonts.rs")
        shutil.copyfile(PORT / "font_list_zenith.rs", servo / "components/fonts/platform/freetype/font_list_zenith.rs")
    # All Stylo workspace siblings must refer to the same patched source.
    # Keep every version/checksum in the original Servo lockfile.
    with (servo / "Cargo.toml").open("a") as manifest:
        manifest.write('\n[patch."https://github.com/servo/stylo"]\n')
        for crate in sorted(stylo.glob("*/Cargo.toml")):
            name = tomllib.loads(crate.read_text())["package"]["name"]
            manifest.write(f'{name} = {{ path = "../stylo/{crate.parent.name}" }}\n')
    lock = servo / "Cargo.lock"
    content = lock.read_text().replace(f'source = "git+https://github.com/servo/stylo?rev={STYLO}#{STYLO}"\n', "")
    packages = tomllib.loads(content)["package"]
    patches = []
    crates = PORT_CRATES | ENGINE_ONLY_CRATES if full_engine else PORT_CRATES
    for name, version in crates.items():
        pinned = next(p for p in packages if p["name"] == name and p["version"] == version)
        stage_crate(work, name, version, pinned["checksum"])
        content = content.replace(f'source = "{pinned["source"]}"\nchecksum = "{pinned["checksum"]}"\n', "")
        patches.append(f'{name} = {{ path = "../{name}-{version}" }}\n')
    lock.write_text(content)
    manifest = servo / "Cargo.toml"
    manifest.write_text(manifest.read_text().replace("[patch.crates-io]\n",
                        "[patch.crates-io]\n" + "".join(patches)))
    return servo


def check_engine(servo, env):
    subprocess.run(["cargo", "check", "--manifest-path", servo / "Cargo.toml", "--locked", "--release",
                    "--keep-going", "-p", "servo", "--no-default-features", "--features",
                    "bundled,aws-lc-rs,harfrust,ipc-channel/force-inprocess", *NATIVE_FLAGS], cwd=ROOT, env=env, check=True)


def toolchain_notices(work):
    return [
        (work / "picolibc/COPYING.picolibc", "picolibc/COPYING.picolibc"),
        (PORT / "libc/picolibc-1.8.12.patch", "picolibc/zenith.patch"),
        *((work / "llvm" / sub / "LICENSE.TXT", f"llvm/{sub}/LICENSE.TXT")
          for sub in ("libc", "libcxx", "libcxxabi", "compiler-rt")),
        (PORT / "libc/libcxx-23.1.5.patch", "llvm/zenith.patch"),
    ]


def mozjs_notices(work):
    """Include the interpreter's notices and the pinned files omitted by its crate archive."""
    engine = work / "mozjs_sys-153.8.0-0"
    notices = []
    # The published mozjs_sys archive references these two upstream notices
    # but omits their contents. Preserve the versions shipped with this engine.
    for path, digest, name in [
        ("mozilla-firefox/firefox/FIREFOX_153_8_0esr_RELEASE/toolkit/content/license.html",
         "c236062699b8ef1a19aa5149da0d3a33ed26fd05fb10e40afb4d692571edd64e", "toolkit/content/license.html"),
        ("unicode-org/icu/21d1eb0f306e1141c10931e914dfc038c06121da/LICENSE",
         "e55522d81edc687a341a4411e0776e54ca654e90147f354a90458aaced4116af", "intl/icu/LICENSE"),
    ]:
        with urlopen("https://raw.githubusercontent.com/" + path, timeout=60) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"{name} does not match the pinned notice")
        notice = work / Path(path).name
        notice.write_bytes(data)
        notices.append((notice, f"{engine.name}/mozjs/{name}"))
    for path in (engine / "mozjs").rglob("LICENSE*"):
        relative = path.relative_to(engine)
        if path.is_file() and "python" not in relative.parts:
            notices.append((path, f"{engine.name}/{relative}"))
    return notices


def test_js_runtime(work, env, sysroot):
    """Evaluate launch-granted scripts and check exceptions and grant denial."""
    app = work / "js-probe"
    shutil.copytree(PORT / "js-probe", app)
    (app / "Cargo.toml.in").rename(app / "Cargo.toml")
    shutil.copyfile(PORT / "syscall.rs", app / "syscall.rs")
    subprocess.run(["cargo", "build", "--release", "--locked", *NATIVE_FLAGS], cwd=app, env=env, check=True)
    binary = Path(env["CARGO_TARGET_DIR"]) / "x86_64-zenith/release/zenith-js-probe"
    verify_static(binary)
    notices = toolchain_notices(work) + mozjs_notices(work)
    for name in ("libc", "mozjs_sys", "bindgen"):
        version = (PORT_CRATES | ENGINE_ONLY_CRATES)[name]
        notices.append((PORT / f"libc/{name}-{version}.patch", f"{name}-{version}/zenith.patch"))
    archive = pack_notices(work, sysroot, app / "Cargo.toml", notices)
    kernel = work / "kernel.bin"
    subprocess.run(["make", "-C", ROOT / "kernel", "image-limine", f"LIMINE_IMAGE={kernel}",
                    "CARGO_BUILD_FLAGS=--locked --features native-run"], check=True)
    doc = work / "document.js"
    for script, expected, status in [
        ("Array.from({length:4000}, (_, i) => i % 17).reduce((a,b) => a+b, 0)", "SpiderMonkey result: 31970", 0),
        ("const state={n:12}; state.n*=7; state.n", "SpiderMonkey result: 84", 0),
        ("let = ;", "JavaScript exception", 1),
        ("throw new Error('test exception')", "JavaScript exception", 1),
    ]:
        doc.write_text(script)
        run(work, [("app", binary), ("doc", doc)], [expected, f"[runelf] status={status}"],
            entry="zenapp", mode="zenapp-document", kernel=kernel, extra_files=[("notices.zip", archive)])
    run(work, [("app", binary), ("doc", doc)], ["script read failed", "[runelf] status=1"],
        entry="zenapp", kernel=kernel, extra_files=[("notices.zip", archive)])


def stage_webview(servo, env):
    """Use the same workspace lockfile and target patches for the embedder and engine."""
    app = servo / "ports/zenith-probe"
    shutil.copytree(PORT / "webview-probe", app)
    (app / "Cargo.toml.in").rename(app / "Cargo.toml")
    shutil.copyfile(PORT / "syscall.rs", app / "syscall.rs")
    shutil.copyfile(PORT / "window_abi.rs", app / "window_abi.rs")
    shutil.copyfile(PORT / "fetch.rs", app / "fetch.rs")
    subprocess.run(["patch", "--batch", "--fuzz=0", "-p1", "-i", PORT / "servo-webview-probe.patch"],
                   cwd=servo, check=True)
    metadata = subprocess.check_output(["cargo", "-Zjson-target-spec", "metadata", "--locked",
                                        "--format-version=1", "--filter-platform", PORT / "x86_64-zenith.json"],
                                       cwd=app, env=env)
    fontsan = next(p for p in json.loads(metadata)["packages"] if p["name"] == "fontsan")
    font = Path(fontsan["manifest_path"]).parent / "tests/data/FiraSans-Regular.ttf"
    shutil.copyfile(font, app / font.name)
    return app


def build_webview(work, servo, env, sysroot):
    """Build the static embedder and its matching notices."""
    app = stage_webview(servo, env)
    subprocess.run(["cargo", "build", "-p", "zenith-webview-probe", "--locked", "--release", *NATIVE_FLAGS],
                   cwd=app, env=env, check=True)
    binary = work / "browser.elf"
    subprocess.run(["llvm-strip", "-o", binary,
                    Path(env["CARGO_TARGET_DIR"]) / "x86_64-zenith/release/zenith-webview-probe"], check=True)
    verify_static(binary)
    archive = webview_notices(work, servo, sysroot)
    return binary, archive


def verify_webview_build(work, binary, archive):
    kernel = work / "kernel.bin"
    subprocess.run(["make", "-C", ROOT / "kernel", "image-limine", f"LIMINE_IMAGE={kernel}",
                    "CARGO_BUILD_FLAGS=--locked --features native-run"], check=True)
    verify_webview(work, binary, kernel, archive)
    verify_webview_http(work, binary, kernel, archive)
    verify_guest_fetch(work, binary, kernel, archive, webview=True)


def browser_bundle():
    """Key the ISO build cache by the target sources, patches and pinned build recipes."""
    digest = hashlib.sha256()
    files = [*PORT.rglob("*"), ROOT / "userland/include/zenith.h",
             ROOT / "userland/browser/servo/SOURCE.md", ROOT / "userland/browser/servo/LICENSE",
             *(ROOT / "tools" / name for name in ("servo_c_sysroot.py", "test_browser_port.py", "test_stylo_port.py"))]
    for path in sorted(p for p in files if p.is_file()):
        digest.update(str(path.relative_to(ROOT)).encode() + b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return ROOT / "target/browser" / digest.hexdigest()


def export_browser(binary, archive, bundle):
    # Publish both files together. Concurrent builds of the same source may
    # race to publish; a complete existing directory is reusable.
    if browser_bundle() != bundle:
        raise RuntimeError("Browser build inputs changed during compilation; rebuild before exporting")
    bundle.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=bundle.parent) as tmp:
        stage = Path(tmp) / "bundle"
        stage.mkdir()
        shutil.copyfile(binary, stage / "browser.elf")
        shutil.copyfile(archive, stage / "notices.zip")
        try:
            stage.rename(bundle)
        except OSError:
            if not all((bundle / name).is_file() for name in ("browser.elf", "notices.zip")):
                raise
    print(f"Native Browser: {bundle}")


def webview_notices(work, servo, sysroot):
    return pack_notices(work, sysroot, servo / "ports/zenith-probe/Cargo.toml", [
        *toolchain_notices(work), *mozjs_notices(work),
        (servo / "LICENSE_WHATWG_SPECS", "servo/LICENSE_WHATWG_SPECS"),
        (servo / "resources/resource_protocol/license.html", "servo/third-party.html"),
        (PORT.parent / "servo/LICENSE", "swgl-0.70.0/LICENSE"),
        (PORT / "libc/sqlite-vfs.c", "libsqlite3-sys-0.36.0/sqlite3/zenith-vfs.c"),
        (PORT / "libc/mio_zenith.rs", "mio-1.2.5/src/sys/zenith.rs"),
        *((PORT / name, "servo/zenith/" + name) for name in (
            "servo-platform.patch", "servo-swgl.patch", "servo-0.9.0.patch", "servo-webview-probe.patch",
            "rendering_context_zenith.rs", "swgl_surface.rs", "font_list_zenith.rs", "zenith_fonts.rs")),
        (PORT / "stylo-thread.patch", "stylo/zenith.patch"),
        *((PORT / f"libc/{name}-{version}.patch", f"{name}-{version}/zenith.patch")
          for name, version in (PORT_CRATES | ENGINE_ONLY_CRATES).items())])


def verify_webview(work, binary, kernel, archive):
    doc = work / "document.html"
    for html, color in [
        ("<style>html { background: #ca4018 }</style><title>First</title>", "ca4018ff"),
        ("<style>body { margin: 0 } section { height: 100vh; background: #275bd6 }</style>"
         "<section>Second document</section>", "275bd6ff"),
        ("<body style='background: red'><script>document.body.style.backgroundColor = "
         "'rgb(' + [13, 49, 93].map(n => n * 2).join(',') + ')'</script>", "1a62baff"),
    ]:
        doc.write_text("<!doctype html>" + html)
        run(work, [("app", binary), ("doc", doc)], ["Servo WebView 160x120 center #" + color,
            "[runelf] status=0"], entry="zenapp", mode="zenapp-document", kernel=kernel,
            extra_files=[("notices.zip", archive)])
    run(work, [("app", binary), ("doc", doc)], ["document not granted", "[runelf] status=1"],
        entry="zenapp", kernel=kernel, extra_files=[("notices.zip", archive)])
    doc.write_text("<!doctype html><style>body{margin:0;background:white;color:black}"
                   "span{position:absolute;top:8px;font:40px 'Fira Sans',sans-serif}</style>"
                   "<span style='left:8px'>A</span><span style='left:88px'>g</span>")
    serial = run(work, [("app", binary), ("doc", doc)], ["Servo WebView 160x120 center #ffffffff",
                 "[runelf] status=0"], entry="zenapp", mode="zenapp-document", kernel=kernel,
                 extra_files=[("notices.zip", archive)])
    regions = re.findall(r"Servo region x=(\d+) ink=(\d+) hash=([0-9a-f]{16})", serial)
    if ([x for x, _, _ in regions] != ["0", "80"]
            or any(not 25 <= int(count) <= 1200 for _, count, _ in regions)
            or regions[0][2] == regions[1][2]):
        raise RuntimeError(f"Expected two distinct visible glyphs in the WebView: {regions}")
    css = work / "palette.css"
    css.write_text("html{background:#a7d56c}")
    bundle = work / "assets.tar"
    with tarfile.open(bundle, "w", format=tarfile.USTAR_FORMAT) as assets:
        assets.add(css, arcname="styles/palette.css")
    doc.write_text("<!doctype html><style>html{background:#7138a2}</style>"
                   "<link rel='stylesheet' href='styles/palette.css'>")
    modules = [("app", binary), ("doc", doc), ("assets.tar", bundle)]
    for grant, color in [(True, "a7d56cff"), (False, "7138a2ff")]:
        mode = "zenapp-document" + (" zenapp-resources" if grant else "")
        run(work, modules, [f"Servo WebView 160x120 center #{color}", "[runelf] status=0"],
            entry="zenapp", mode=mode, kernel=kernel, extra_files=[("notices.zip", archive)])


def test_engine_runtime(work, env, sysroot):
    """Boot the mixed Rust/C runtime against compressed input supplied as a launch grant."""
    app = work / "libc-probe"
    shutil.copytree(PORT / "libc-probe", app)
    (app / "Cargo.toml.in").rename(app / "Cargo.toml")
    for shared in ("syscall.rs", "swgl_surface.rs", "fetch.rs"):
        shutil.copyfile(PORT / shared, app / shared)
    obj = work / "abi.o"
    subprocess.run(["clang", *shlex.split(env["CFLAGS_x86_64_zenith"]), "-c", app / "abi.c", "-o", obj], check=True)
    cpp_obj = work / "locale.o"
    subprocess.run(["clang++", *shlex.split(env["CXXFLAGS_x86_64_zenith"]), "-c", app / "locale.cpp",
                    "-o", cpp_obj], check=True)
    env["CARGO_ENCODED_RUSTFLAGS"] += f"\x1f-Clink-arg={obj}\x1f-Clink-arg={cpp_obj}"
    subprocess.run(["cargo", "build", "--release", "--locked", *NATIVE_FLAGS], cwd=app, env=env, check=True)
    binary = Path(env["CARGO_TARGET_DIR"]) / "x86_64-zenith/release/servo-runtime-probe"
    verify_static(binary)
    notices = pack_notices(work, sysroot, app / "Cargo.toml", [
        *toolchain_notices(work),
        (PORT.parent / "servo/LICENSE", "swgl-0.70.0/LICENSE"),
        (PORT / "libc/mio_zenith.rs", "mio-1.2.5/src/sys/zenith.rs"),
        (PORT / "libc/sqlite-vfs.c", "libsqlite3-sys-0.36.0/sqlite3/zenith-vfs.c"),
        *((PORT / f"libc/{name}-{version}.patch", f"{name}-{version}/zenith.patch")
          for name, version in PORT_CRATES.items())])
    kernel = work / "kernel.bin"
    subprocess.run(["make", "-C", ROOT / "kernel", "image-limine", f"LIMINE_IMAGE={kernel}",
                    "CARGO_BUILD_FLAGS=--locked --features native-run"], check=True)
    doc = work / "doc"
    metadata = subprocess.check_output(["cargo", "-Zjson-target-spec", "metadata", "--locked", "--format-version=1",
                                        "--filter-platform", PORT / "x86_64-zenith.json"], cwd=app, env=env)
    fontsan = next(p for p in json.loads(metadata)["packages"] if p["name"] == "fontsan")
    font = Path(fontsan["manifest_path"]).parent / "tests/data/FiraSans-Regular.ttf"
    for data, expected, status in [
        (zlib.compress("guest runtime ✓".encode()), ["worker decoded: guest runtime ✓"], 0),
        (zlib.compress(b"another compressed page"), ["worker decoded: another compressed page"], 0),
        (b"not a zlib stream", ["invalid zlib document"], 1),
        (zlib.compress(b"font\0" + font.read_bytes()), ["sanitized font: 1334 glyphs", "WebRender A:", "WebRender g:"], 0),
        (zlib.compress(b"font\0broken font"), ["invalid font"], 1),
        (zlib.compress(b"paint\0\xff\x00\x00"), ["WebRender: 512 pixels #ff0000 on black"], 0),
        (zlib.compress(b"paint\0\x00\xff\x80"), ["WebRender: 512 pixels #00ff80 on black"], 0),
    ]:
        doc.write_bytes(data)
        run(work, [("app", binary), ("doc", doc)], [*expected, f"[runelf] status={status}"],
            entry="zenapp", mode="zenapp-document", kernel=kernel, extra_files=[("notices.zip", notices)])
    verify_guest_fetch(work, binary, kernel, notices)
    verify_tcp_descriptors(work, binary, kernel, notices)
    verify_guest_dns(work, binary, kernel, notices)
    disk = work / "profile.img"
    with disk.open("wb") as file:
        file.truncate(32 * 1024 * 1024)
    url = "https://example.org/bookmarks?label=nebula"
    for command, grant, expected, status in [
        ("read", False, ["profile unavailable:"], 1),
        ("save " + url, True, ["saved bookmark: " + url], 0),
        ("interrupt", True, [], 42),
        ("read", True, ["reopened bookmark: " + url], 0),
    ]:
        doc.write_bytes(zlib.compress(b"profile\0" + command.encode()))
        run(work, [("app", binary), ("doc", doc)], [*expected, f"[runelf] status={status}"],
            entry="zenapp", mode="zenapp-document" + (" zenapp-profile" if grant else ""),
            kernel=kernel, disk=disk, extra_files=[("notices.zip", notices)])


def main():
    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rust-library", type=Path, default=sysroot / "lib/rustlib/src/rust/library")
    parser.add_argument("--stylo-source", default="https://github.com/servo/stylo",
                        help="upstream URL or local Git checkout containing the pinned revision")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--check-engine", type=Path, metavar="SERVO_CHECKOUT",
                        help="cross-check the full Servo library instead of running the Stylo-only guest test")
    modes.add_argument("--test-engine-runtime", type=Path, metavar="SERVO_CHECKOUT",
                        help="boot Servo's native allocator, channels and compression libraries")
    modes.add_argument("--test-js-runtime", type=Path, metavar="SERVO_CHECKOUT",
                        help="boot Servo's SpiderMonkey interpreter and evaluate launch-granted scripts")
    modes.add_argument("--test-webview", type=Path, metavar="SERVO_CHECKOUT",
                        help="link the native Servo embedder and check offline WebView screenshots")
    modes.add_argument("--iso-browser", action="store_true", help="build or reuse the native Browser ISO bundle")
    modes.add_argument("--bundle-path", action="store_true", help="print the expected Browser build directory")
    parser.add_argument("--servo-source", type=Path, help="local pinned Servo checkout for --iso-browser")
    parser.add_argument("--export-browser", action="store_true", help="cache the executable after --test-webview passes")
    parser.add_argument("--picolibc-source", default="https://github.com/picolibc/picolibc",
                        help="upstream URL or local Git checkout of Picolibc (engine modes only)")
    parser.add_argument("--llvm-source", default="https://github.com/llvm/llvm-project",
                        help="upstream URL or local LLVM checkout for libc++ (engine modes only)")
    args = parser.parse_args()
    if args.bundle_path:
        print(browser_bundle())
        return
    if args.export_browser and not args.test_webview:
        parser.error("--export-browser requires --test-webview")
    bundle = browser_bundle() if args.iso_browser or args.export_browser else None
    if args.iso_browser and all((bundle / name).is_file() for name in ("browser.elf", "notices.zip")):
        return
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        source = work / "stylo"
        subprocess.run(["git", "init", "-q", source], check=True)
        remote = Path(args.stylo_source)
        remote = str(remote.resolve()) if remote.is_dir() else args.stylo_source
        subprocess.run(["git", "fetch", "-q", "--depth=1", remote, STYLO], cwd=source, check=True)
        subprocess.run(["git", "checkout", "-q", "--detach", STYLO], cwd=source, check=True)
        subprocess.run(["git", "apply", PORT / "stylo-thread.patch"], cwd=source, check=True)
        env = native_build_env(work, args.rust_library.resolve())
        env.setdefault("CARGO_BUILD_JOBS", str(min(6, os.cpu_count() or 1)))
        checkout = args.check_engine or args.test_js_runtime or args.test_engine_runtime or args.test_webview
        if args.iso_browser:
            checkout = args.servo_source or work / "upstream"
            if not args.servo_source:
                subprocess.run(["git", "init", "-q", checkout], check=True)
                subprocess.run(["git", "fetch", "--depth=1", "https://github.com/servo/servo", SERVO], cwd=checkout, check=True)
        if checkout:
            servo = stage_engine(work, checkout.resolve(), source,
                                 full_engine=args.test_engine_runtime is None)
            build_c_sysroot(work, env, args.picolibc_source)
            build_cxx_sysroot(work, env, args.llvm_source)
            build_clang_driver(work, env)
            if args.check_engine:
                check_engine(servo, env)
            elif args.test_webview or args.iso_browser:
                binary, archive = build_webview(work, servo, env, sysroot)
                if args.test_webview:
                    verify_webview_build(work, binary, archive)
                if args.export_browser or args.iso_browser:
                    export_browser(binary, archive, bundle)
            elif args.test_js_runtime:
                test_js_runtime(work, env, sysroot)
            else:
                test_engine_runtime(work, env, sysroot)
            return
        app = work / "stylo-probe"
        shutil.copytree(PORT / "stylo-probe", app)
        (app / "Cargo.toml.in").rename(app / "Cargo.toml")
        shutil.copyfile(PORT / "runtime.rs", app / "runtime.rs")
        shutil.copyfile(PORT / "syscall.rs", app / "syscall.rs")
        subprocess.run(["cargo", "build", "--release", "--locked", *NATIVE_FLAGS],
                       cwd=app, env=env, check=True)
        binary = Path(env["CARGO_TARGET_DIR"]) / "x86_64-zenith/release/stylo-probe"
        verify_static(binary)
        notices = pack_notices(work, sysroot, app / "Cargo.toml",
                               [(PORT.parent / "servo/LICENSE", "stylo/LICENSE"),
                                (PORT / "stylo-thread.patch", "stylo/zenith.patch")])
        kernel = work / "kernel.bin"
        subprocess.run(["make", "-C", str(ROOT / "kernel"), "image-limine", f"LIMINE_IMAGE={kernel}",
                        "CARGO_BUILD_FLAGS=--locked --features native-run"], check=True)
        document = work / "declarations"
        for css, result in [
            ("width:invalid; width:17px !important; width:5px", "width: 17px !important;"),
            ("padding:1px 2px 1px 2px; unknown-thing:0", "padding: 1px 2px;"),
        ]:
            document.write_text(css)
            run(work, [("app", binary), ("doc", document)], [f"Stylo worker: {result}\n", "[runelf] status=0"],
                entry="zenapp", mode="zenapp-document", kernel=kernel, extra_files=[("notices.zip", notices)])


if __name__ == "__main__":
    main()

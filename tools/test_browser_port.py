#!/usr/bin/env python3
"""Build the native HTML document probe against a private Rust 1.100.0 sysroot and boot it."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from test_native_run import ROOT, run


PORT = ROOT / "userland/browser/port"


def pack_notices(work, sysroot, manifest=None, extra=()):
    """Keep package and toolchain notices with the test executable."""
    metadata = subprocess.check_output(
        ["cargo", "-Zjson-target-spec", "metadata", "--locked", "--format-version", "1",
         "--filter-platform", str(PORT / "x86_64-zenith.json")],
        cwd=manifest.parent if manifest else ROOT, env=dict(os.environ, RUSTC_BOOTSTRAP="1"))
    archive = work / "notices.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, strict_timestamps=False) as out:
        for name in ("SOURCE.md", "LICENSE"):
            out.write(PORT.parent / "servo" / name, "servo/" + name)
        for path in [PORT / "rust-1.100.0.patch", PORT / "rust-document.patch", *sorted((PORT / "std").glob("*.rs"))]:
            out.write(path, "rust/zenith/" + str(path.relative_to(PORT)))
        for path, name in extra:
            out.write(path, name)
        rust = sysroot / "share/doc/rust"
        out.write(rust / "COPYRIGHT-library.html", "rust/COPYRIGHT-library.html")
        for notice in sorted((rust / "licenses").glob("*.txt")):
            out.write(notice, "rust/licenses/" + notice.name)
        for package in json.loads(metadata)["packages"]:
            directory = Path(package["manifest_path"]).parent
            prefix = f"{package['name']}-{package['version']}/"
            for notice in sorted(directory.iterdir()):
                if notice.is_file() and notice.name.upper().startswith(("LICENSE", "COPY", "NOTICE")):
                    out.write(notice, prefix + notice.name)
            for path in {"libz-sys": ["src/zlib/LICENSE"], "zstd-sys": ["zstd/LICENSE"],
                         "fontsan": ["src/deps/ots/LICENSE", "src/deps/lz4/lib/LICENSE",
                                     "tests/data/LICENSE"],
                         "freetype-sys": ["freetype2/LICENSE.TXT", "freetype2/docs/FTL.TXT",
                                          "freetype2/src/bdf/README", "freetype2/src/pcf/README",
                                          "freetype2/src/gzip/zlib.h", "libpng/LICENSE"],
                         "aws-lc-sys": ["aws-lc/LICENSE"]}.get(package["name"], ()):
                out.write(directory / path, prefix + path)
    return archive


def native_build_env(work, library):
    version = subprocess.check_output(["rustc", "-V"], text=True).split()
    if version[1] != "1.100.0" or not (library / "std/src/lib.rs").is_file():
        raise SystemExit("Supply rustc 1.100.0 and its unmodified rust-src library (--rust-library).")
    # Never patch an installed toolchain. Cargo 1.100's build-std source
    # override selects only this invocation's private copy.
    private = work / "library"
    shutil.copytree(library, private)
    subprocess.run(["patch", "--batch", "--fuzz=0", "-p1", "-i", str(PORT / "rust-1.100.0.patch")],
                   cwd=private, check=True)
    subprocess.run(["patch", "--batch", "--fuzz=0", "-p1", "-i", str(PORT / "rust-document.patch")],
                   cwd=private, check=True)
    shutil.copyfile(PORT / "std/zenith.rs", private / "std/src/sys/pal/zenith.rs")
    shutil.copyfile(PORT / "std/net.rs", private / "std/src/sys/net/connection/zenith.rs")
    shutil.copyfile(PORT / "std/fs.rs", private / "std/src/sys/fs/zenith.rs")
    shutil.copyfile(PORT / "std/os_net.rs", private / "std/src/os/zenith.rs")
    target = work / "target"
    return dict(os.environ, RUSTC_BOOTSTRAP="1", __CARGO_TESTS_ONLY_SRC_ROOT=str(private),
               CARGO_TARGET_DIR=str(target), CARGO_TARGET_X86_64_ZENITH_RUSTFLAGS=
               '--check-cfg=cfg(zenith_picolibc) --cfg getrandom_backend="custom"')


NATIVE_FLAGS = ["-Zjson-target-spec", "-Zbuild-std=std,panic_abort",
                "-Zbuild-std-features=compiler-builtins-mem", "--target", str(PORT / "x86_64-zenith.json")]


def verify_static(binary):
    headers = subprocess.check_output(["readelf", "-lW", binary], text=True)
    if "INTERP" in headers or "DYNAMIC" in headers or "RWE" in headers:
        raise RuntimeError("expected a static ELF with separate writable and executable segments")


def main():
    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rust-library", type=Path,
                        default=sysroot / "lib/rustlib/src/rust/library")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        env = native_build_env(work, args.rust_library.resolve())
        subprocess.run(["cargo", "build", "--locked", "--release", "-p", "browser",
                        "--examples", *NATIVE_FLAGS], cwd=ROOT, env=env, check=True)
        examples = Path(env["CARGO_TARGET_DIR"]) / "x86_64-zenith/release/examples"
        probe = examples / "document_probe"
        verify_static(probe)
        verify_static(examples / "thread_probe")
        notices = pack_notices(work, sysroot)
        kernel = work / "kernel.bin"
        subprocess.run(["make", "-C", str(ROOT / "kernel"), "image-limine",
                        f"LIMINE_IMAGE={kernel}", "CARGO_BUILD_FLAGS=--locked --features native-run"],
                       check=True)
        doc = work / "doc"
        modules = [("app", probe), ("doc", doc)]

        def boot(expected, status=0, grant=True):
            run(work, modules, [*expected, f"[runelf] status={status}"],
                mode="zenapp-document" if grant else "", entry="zenapp", kernel=kernel,
                extra_files=[("notices.zip", notices)])

        # A non-UTF8 input spanning several syscall reads; also verify the
        # document grant cannot be inferred merely from a second module.
        doc.write_bytes(b"<meta charset=windows-1252>" + b" " * 4100 +
                        b"<!-- <title>comment</title> --><title>Guest &amp; \x80</title>")
        boot(["encoding: windows-1252", "title: Guest & €"])
        boot(["document read failed"], 1, grant=False)
        doc.write_bytes("<title>Another &#x2605; document</title>".encode("utf-16"))
        boot(["title: Another ★ document"])
        shutil.copyfile(ROOT / "userland/browser/welcome.html", doc)
        boot(["encoding: UTF-8", "title: Browser"])
        doc.write_bytes(b" " * 65537)
        boot(["document exceeds 64 KiB"], 1)
        run(work, [("app", examples / "thread_probe")],
            ["native std threads: TLS, destructors, wait/wake, join, stack reuse and timeout passed",
             "[runelf] status=0"], entry="zenapp", kernel=kernel, extra_files=[("notices.zip", notices)])


if __name__ == "__main__":
    main()

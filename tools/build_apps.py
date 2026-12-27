"""Link the installed x86_64 foreground packages as freestanding static PIEs."""

import concurrent.futures
import fcntl
import json
import os
import re
import shutil
import subprocess
import tarfile
import tempfile
import zipfile
from pathlib import Path
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "userland/apps"
WORK = ROOT / "target/apps-stage"
PICO_BUILD = WORK / "picolibc-pic"
PICO = "2ae376c6cdf4fef90ca2388ecf7a07457fa63cff"
LUA = "6e22fedb74cf0c9b6656e9fce8b7331db847c605"
PYTHON = "f498a16c7db6d4b2de200b3e0856528dfe0613c3"
NAMES = (
    "terminal",
    "code",
    "photos",
    "wasm",
    "echo",
    "upper",
    "sample",
    "lua",
    "python",
    "scene",  # private layout service, outside the user package catalog
)


def run(*cmd, **kwargs):
    subprocess.run(cmd, check=True, **kwargs)


def checkout(repo, pin, existing=None):
    path = WORK / "src" / repo.split("/")[-1]
    if not path.exists() and existing and existing.is_dir():
        path = existing
    if not path.exists():
        path.mkdir(parents=True)
        run("git", "init", "-q", path)
        run("git", "-C", path, "fetch", "--depth=1", f"https://github.com/{repo}", pin)
        run("git", "-C", path, "checkout", "--detach", "FETCH_HEAD")
    head = subprocess.check_output(
        ["git", "-C", path, "rev-parse", "HEAD"], text=True
    ).strip()
    if head != pin or subprocess.check_output(
        ["git", "-C", path, "status", "--porcelain"]
    ):
        raise ValueError(f"{path}: clean checkout of {pin} required")
    return path


def libc(pico):
    dest = WORK / "sysroot"
    build = PICO_BUILD
    if not (build / "build.ninja").exists():
        run(
            "meson",
            "setup",
            build,
            pico,
            "--cross-file",
            ROOT / "userland/browser/port/libc/zenith-cross.ini",
            f"--prefix={dest}",
            "--libdir=lib",
            "--buildtype=minsize",
            "-Dc_args=-fPIC",
            "-Db_staticpic=true",
            "-Dspecsdir=none",
            "-Dmultilib=false",
            "-Dthread-local-storage=false",
            "-Dthread-local-storage-api=false",
            "-Dsemihost=false",
            "-Dos-linux=false",
            "-Dos-fallback=false",
            "-Dpicocrt=false",
            "-Dstdio-locking=false",
        )
    run("meson", "compile", "-C", build, "-j8")
    run("meson", "install", "-C", build, "--no-rebuild", "--quiet")
    return dest


def build(stage, lua, mp, sysroot, *, link_maps=False):
    target = WORK / "rust"
    manifest = APP / "Cargo.toml"
    run(
        "cargo",
        "build",
        "--release",
        "--locked",
        "--manifest-path",
        manifest,
        "--target-dir",
        target,
        env=dict(os.environ, RUSTFLAGS="-C relocation-model=pic -C no-redzone=yes"),
    )
    flags = [
        "clang",
        "--target=x86_64-unknown-none-elf",
        f"--sysroot={sysroot}",
        "-isystem",
        sysroot / "include",
        "-I",
        ROOT / "userland/include",
        "-I",
        APP,
        "-Oz",
        "-ffreestanding",
        "-fPIE",
        "-fno-stack-protector",
        "-mno-red-zone",
        "-ffunction-sections",
        "-fdata-sections",
        "-DNDEBUG",
    ]

    def objects(files, options=()):
        def compile_one(src):
            obj = stage / (src.stem + ".o")
            run(*flags, *options, "-c", src, "-o", obj)
            return obj

        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            return list(pool.map(compile_one, files))

    base = (lua / "lbaselib.c").read_text()
    # Do not compile a public entry that accepts bytecode or opens host paths.
    for fn in ("dofile", "loadfile", "load"):
        row = f'  {{"{fn}", luaB_{fn}}},\n'
        if base.count(row) != 1:
            raise ValueError("unreviewed Lua base library")
        base = base.replace(row, "")
    (stage / "lbaselib.c").write_text(base)
    lua_files = [
        "lapi",
        "lauxlib",
        "lcode",
        "lctype",
        "ldebug",
        "ldo",
        "ldump",
        "lfunc",
        "lgc",
        "llex",
        "lmem",
        "lobject",
        "lopcodes",
        "lparser",
        "lstate",
        "lstring",
        "ltable",
        "ltablib",
        "ltm",
        "lundump",
        "lutf8lib",
        "lvm",
        "lzio",
    ]
    lua_objects = objects(
        [lua / f"{n}.c" for n in lua_files]
        + [stage / "lbaselib.c", APP / "lua_main.c"],
        [
            "-I",
            lua,
            "-include",
            APP / "lua_config.h",
            "-Dluai_makeseed(L)=((unsigned)zen_call(17,0,0))",
        ],
    )
    shutil.copyfile(APP / "mpconfigport.h", stage / "mpconfigport.h")
    run("make", "-f", mp / "ports/embed/embed.mk", f"MICROPYTHON_TOP={mp}", cwd=stage)
    embed = stage / "micropython_embed"
    py_files = [
        *sorted((embed / "py").glob("*.c")),
        embed / "shared/runtime/gchelper_generic.c",
        embed / "port/embed_util.c",
        APP / "python_main.c",
    ]
    py_objects = objects(py_files, ["-I", embed, "-I", embed / "port"])
    filters = objects([APP / "filters.c"])
    sample = objects([ROOT / "userland/examples/foreground.c"])
    apps = stage / "bin"
    apps.mkdir()
    for name in NAMES:
        start = objects([APP / "start.c"], [f"-DAPP_MAIN={name}_main"])
        libs = {
            "echo": filters,
            "upper": filters,
            "sample": sample,
            "lua": lua_objects,
            "python": py_objects,
        }.get(name, [target / "release/libvoryael_tools.a"])
        run(
            "ld.lld",
            "--static",
            "-pie",
            "--no-dynamic-linker",
            "-Bsymbolic",
            "-z", "text",
            "-z", "relro",
            "-z", "now",
            "--gc-sections",
            "-s",
            *([f"-Map={stage}/{name}.map"] if link_maps else []),
            "-z",
            "separate-code",
            "-o",
            apps / name,
            *start,
            *libs,
            sysroot / "lib/libc.a",
            target / "release/libvoryael_tools.a",
        )
        # A hosted interpreter or relocation needing symbol resolution
        # would be unusable by the capability-scoped native launcher.
        image = apps / name
        headers = subprocess.check_output(["readelf", "-Wldr", image], text=True)
        if (image.read_bytes()[16:20] != b"\x03\0>\0" or "INTERP" in headers or
                "NEEDED" in headers or "RWE" in headers or any(
                    "R_X86_64_" in row and "R_X86_64_RELATIVE " not in row
                    for row in headers.splitlines())):
            raise RuntimeError(f"{name}: unsupported static PIE layout")
    with tarfile.open(stage / "apps.tar", "w", format=tarfile.USTAR_FORMAT) as tar:
        for name in NAMES:
            data = apps / name
            info = tarfile.TarInfo(name)
            info.size = data.stat().st_size
            with data.open("rb") as f:
                tar.addfile(info, f)
    return apps


def notices(dest, pico, lua, mp):
    graph = json.loads(
        subprocess.check_output(
            [
                "cargo",
                "metadata",
                "--locked",
                "--format-version=1",
                "--manifest-path",
                APP / "Cargo.toml",
            ]
        )
    )
    with zipfile.ZipFile(dest, "x", zipfile.ZIP_DEFLATED) as out:
        out.write(ROOT / "LICENSES/DejaVu.txt", "font/DejaVu.txt")
        out.write(ROOT / "LICENSES/Noctalia-MIT.txt", "scene/Noctalia-MIT.txt")
        rust = Path(
            subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
        )
        out.write(
            rust / "share/doc/rust/COPYRIGHT-library.html",
            "rust/COPYRIGHT-library.html",
        )
        out.write(pico / "COPYING.picolibc", "picolibc/COPYING")
        out.write(lua / "lua.h", "lua/lua.h")
        out.write(mp / "LICENSE", "micropython/LICENSE")

        def headers(prefix, paths):
            texts = set()
            for path in paths:
                text = path.read_text(errors="replace")
                for block, lines in re.findall(
                    r"(/\*.*?\*/)|((?:(?:^//[^\n]*\n))+)",
                    text,
                    re.DOTALL | re.MULTILINE,
                ):
                    notice = block or lines
                    if re.search(
                        r"copyright|SPDX-License-Identifier", notice, re.IGNORECASE
                    ):
                        texts.add(notice)
            out.writestr(prefix + "/source-notices.txt", "\n\n".join(sorted(texts)))

        headers(
            "micropython",
            [
                *mp.glob("py/*.[ch]"),
                *mp.glob("ports/embed/port/*.[ch]"),
                mp / "shared/runtime/gchelper_generic.c",
                mp / "shared/runtime/gchelper.h",
            ],
        )
        reviewed = {
            "arrayvec",
            "bitflags",
            "libm",
            "linked_list_allocator",
            "memchr",
            "spin",
            "vte",
            "wasmi",
            "wasmi_core",
            "wasmi_ir",
            "wasmi_collections",
            "wasmparser",
        }
        for pkg in graph["packages"]:
            if not pkg["source"]:
                continue
            if pkg["name"] not in reviewed or pkg["license"] not in (
                "Apache-2.0 OR MIT",
                "MIT OR Apache-2.0",
                "MIT/Apache-2.0",
                "Apache-2.0/MIT",
                "MIT",
                "Unlicense OR MIT",
                "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
            ):
                raise ValueError(f"review dependency notices: {pkg['id']}")
            source = Path(pkg["manifest_path"]).parent
            prefix = f"{pkg['name']}-{pkg['version']}"
            licenses = [
                p
                for p in source.rglob("*")
                if p.is_file()
                and p.name.upper().startswith(
                    ("LICENSE", "COPYING", "NOTICE", "COPYRIGHT")
                )
            ]
            if not licenses and pkg["name"] in (
                "wasmi",
                "wasmi_core",
                "wasmi_ir",
                "wasmi_collections",
                "wasmparser",
            ):
                parser = pkg["name"] == "wasmparser"
                repo, pin = (
                    (
                        "bytecodealliance/wasm-tools",
                        "e66235859a6ec0502bf6f9dcc358953eda4cafcc",
                    )
                    if parser
                    else (
                        "wasmi-labs/wasmi",
                        "b3e24c1ceb635df8248406784ff6970a550b8013",
                    )
                )
                if (
                    json.loads((source / ".cargo_vcs_info.json").read_text())["git"][
                        "sha1"
                    ]
                    != pin
                ):
                    raise ValueError(f"{prefix}: review new release")
                for name in ["LICENSE-MIT", "LICENSE-APACHE"] + (
                    ["LICENSE-Apache-2.0_WITH_LLVM-exception"] if parser else []
                ):
                    cache = WORK / "licenses" / pin / name
                    if not cache.is_file():
                        cache.parent.mkdir(parents=True, exist_ok=True)
                        with urlopen(
                            f"https://raw.githubusercontent.com/{repo}/{pin}/{name}",
                            timeout=30,
                        ) as f:
                            cache.write_bytes(f.read())
                    out.write(cache, f"{prefix}/{name}")
                headers(prefix, (source / "src").rglob("*.rs"))
                continue
            if not licenses:
                raise ValueError(f"missing license files for {prefix}")
            for p in licenses:
                out.write(p, f"{prefix}/{p.relative_to(source)}")
            headers(prefix, (source / "src").rglob("*.rs"))
        out.writestr(
            "ADAPTATIONS.txt",
            "Lua: restricted base registry, private allocator and stdout hooks.\n"
            "MicroPython: minimum embed configuration, separate compile/exception and stdout entry.\n"
            "Picolibc: no TLS or OS. Wasmi: no-std portable dispatcher, validation and fuel.\n"
            "vte: no-std parser. DejaVu Sans Mono glyphs rasterized for a 6x10 cell.\n",
        )


def main():
    pico = checkout(
        "picolibc/picolibc", PICO, ROOT / "target/servo-qa/port-dev/pico-src"
    )
    lua = checkout("lua/lua", LUA)
    mp = checkout("micropython/micropython", PYTHON)
    with tempfile.TemporaryDirectory(dir=WORK) as tmp:
        stage = Path(tmp)
        apps = build(stage, lua, mp, libc(pico))
        notices(stage / "app-licenses.zip", pico, lua, mp)
        for name in NAMES:
            (WORK / "bin").mkdir(exist_ok=True)
            os.replace(apps / name, WORK / "bin" / name)
        for name in ("app-licenses.zip", "apps.tar"):
            os.replace(stage / name, WORK / name)


if __name__ == "__main__":
    WORK.mkdir(exist_ok=True, parents=True)
    with (WORK / "build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        main()

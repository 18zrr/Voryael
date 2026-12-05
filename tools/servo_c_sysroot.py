"""Build the target C library used by the native Servo port in a private directory."""
import hashlib
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tarfile
from urllib.request import urlopen

from test_browser_port import PORT, ROOT


PICOLIBC = "2ae376c6cdf4fef90ca2388ecf7a07457fa63cff"
PORT_CRATES = {"libc": "0.2.191", "wr_glyph_rasterizer": "0.70.1", "freetype-sys": "0.23.0",
               "aws-lc-sys": "0.47.0", "rustls-platform-verifier": "0.7.1", "libsqlite3-sys": "0.36.0",
               "swgl": "0.70.0", "mio": "1.2.5", "tokio": "1.54.1", "hyper-util": "0.1.21"}
ENGINE_ONLY_CRATES = {"imsz": "0.4.1", "mozjs_sys": "153.8.0-0", "bindgen": "0.72.1",
                      "url": "2.5.9", "inventory": "0.3.25"}
LIBC = PORT / "libc"
LLVM = "392dfff97d29b59d77e5cac6d4b6ef2585fe7117"


def build_c_sysroot(work, env, remote):
    """Install Picolibc, replace its bare-metal lock hooks and select it for target builds."""
    source = work / "picolibc"
    build = work / "pico-build"
    root = work / "c-sysroot"
    subprocess.run(["git", "init", "-q", source], check=True)
    if Path(remote).is_dir():
        remote = Path(remote).resolve()
    subprocess.run(["git", "fetch", "-q", "--depth=1", remote, PICOLIBC], cwd=source, check=True)
    subprocess.run(["git", "checkout", "-q", "--detach", PICOLIBC], cwd=source, check=True)
    subprocess.run(["git", "apply", LIBC / "picolibc-1.8.12.patch"], cwd=source, check=True)
    subprocess.run(["meson", "setup", build, source, "--cross-file", LIBC / "zenith-cross.ini",
                    f"--prefix={root}", "--libdir=lib", "--buildtype=release", "-Dspecsdir=none",
                    "-Dmultilib=false", "-Dthread-local-storage=true", "-Dthread-local-storage-api=false",
                    "-Dsemihost=false", "-Dos-linux=false", "-Dos-fallback=true", "-Dpicocrt=false",
                    "-Dstdio-locking=true", "-Dmb-capable=true", "-Dio-long-long=true", "-Dinitfini=true"], check=True)
    subprocess.run(["meson", "compile", "-C", build, "-j", env.get("CARGO_BUILD_JOBS", "4")], check=True)
    subprocess.run(["meson", "install", "-C", build, "--no-rebuild", "--quiet"], check=True)
    flags = ["--target=x86_64-unknown-none-elf", f"--sysroot={root}", "-isystem", str(root / "include"),
             "-mno-red-zone", "-ftls-model=local-exec", "-D__zenith__=1", "-D_POSIX_MONOTONIC_CLOCK=200809L"]
    # Replace the archive member itself: a library search must never resolve
    # libc's lock functions to Picolibc's default single-thread no-ops.
    shutil.copyfile(ROOT / "userland/include/zenith.h", root / "include/zenith.h")
    shutil.copyfile(LIBC / "pthread.h", root / "include/pthread.h")
    shutil.copyfile(LIBC / "pthread_types.h", root / "include/sys/zenith_pthread_types.h")
    hooks = work / "libc_misc_lock.c.o"
    subprocess.run(["clang", *flags, "-std=gnu11", "-O2", "-Wall", "-Wextra", "-Werror",
                    "-ffunction-sections", "-fdata-sections",
                    "-c", LIBC / "zenith.c", "-o", hooks], check=True)
    thread_obj = work / "zenith-pthread.o"
    subprocess.run(["clang", *flags, "-std=gnu11", "-O2", "-Wall", "-Wextra", "-Werror",
                    "-ffunction-sections", "-fdata-sections", "-c", LIBC / "pthread.c", "-o", thread_obj], check=True)
    document_obj = work / "zenith-document.o"
    subprocess.run(["clang", *flags, "-std=gnu11", "-O2", "-Wall", "-Wextra", "-Werror",
                    "-ffunction-sections", "-fdata-sections", "-c", LIBC / "document.c", "-o", document_obj], check=True)
    subprocess.run(["llvm-ar", "rs", root / "lib/libc.a", hooks, thread_obj, document_obj], check=True)
    # libc++abi emits an ELF dependent-library record for pthread. All
    # pthread symbols already belong to this process's single C runtime.
    (root / "lib/libpthread.a").symlink_to("libc.a")
    # cc-rs splits CFLAGS on spaces by default; enable shell escaping so paths
    # containing spaces still refer to the private sysroot.
    env.update(CC_x86_64_zenith="clang", CXX_x86_64_zenith="clang++", AR_x86_64_zenith="llvm-ar",
               CFLAGS_x86_64_zenith=shlex.join(flags), CXXFLAGS_x86_64_zenith=shlex.join(flags),
               BINDGEN_EXTRA_CLANG_ARGS_x86_64_zenith=shlex.join(flags),
               CC_SHELL_ESCAPED_FLAGS="1", LIBZ_SYS_STATIC="1")
    # Use Cargo's unit-separator encoding so the linker search path is one argument.
    rustflags = env.pop("CARGO_TARGET_X86_64_ZENITH_RUSTFLAGS")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join([*rustflags.split(), "--cfg", "zenith_picolibc",
                                                  "-L", f"native={root}/lib", "-Clink-arg=-lc",
                                                  "-Clink-arg=--undefined=zen_rust_thread_cleanup"])


def build_cxx_sysroot(work, env, remote):
    """Build libc++ and its ABI library with the Zenith pthread backend."""
    src, build, root = work / "llvm", work / "cxx-build", work / "c-sysroot"
    parts = ["runtimes", "cmake", "llvm/cmake", "llvm/utils/lit", "llvm/utils/llvm-lit",
             "libc/shared", "libc/src/__support", "libc/hdr", "libc/include",
             "libcxx/include", "libcxx/src", "libcxx/cmake", "libcxx/vendor", "libcxx/docs",
             "libcxx/modules", "libcxx/utils", "libcxxabi/src", "libcxxabi/include", "libcxxabi/cmake",
             "compiler-rt/cmake", "compiler-rt/include", "compiler-rt/lib/builtins", "compiler-rt/lib/crt"]
    subprocess.run(["git", "init", "-q", src], check=True)
    if Path(remote).is_dir():
        # A clone of a shallow, partial repository can ask its upload-pack
        # for every blob in LLVM. Read just the pinned sparse tree directly
        # from the local object store; the build never writes to that store.
        objects = subprocess.check_output(["git", "rev-parse", "--path-format=absolute",
                                           "--git-path", "objects"], cwd=remote, text=True).strip()
        (src / ".git/objects/info/alternates").write_text(objects + "\n")
        (src / ".git/shallow").write_text(LLVM + "\n")
    else:
        subprocess.run(["git", "remote", "add", "origin", remote], cwd=src, check=True)
        subprocess.run(["git", "fetch", "-q", "--depth=1", "--filter=blob:none", "origin", LLVM], cwd=src, check=True)
    subprocess.run(["git", "sparse-checkout", "set", "--sparse-index", *parts], cwd=src, check=True)
    subprocess.run(["git", "checkout", "-q", "--detach", LLVM], cwd=src, check=True)
    subprocess.run(["git", "apply", LIBC / "libcxx-23.1.5.patch"], cwd=src, check=True)
    subprocess.run(["cmake", "-S", src / "runtimes", "-B", build, "-G", "Ninja",
                    f"-DCMAKE_TOOLCHAIN_FILE={LIBC}/cxx-runtime.cmake", f"-DCMAKE_INSTALL_PREFIX={root}",
                    "-DCMAKE_BUILD_TYPE=Release", "-DLLVM_ENABLE_RUNTIMES=libcxx;libcxxabi",
                    "-DLLVM_DEFAULT_TARGET_TRIPLE=x86_64-unknown-none-elf", "-DLLVM_ENABLE_PER_TARGET_RUNTIME_DIR=OFF",
                    "-DRUNTIMES_USE_LIBC=picolibc", "-DLIBCXX_CXX_ABI=libcxxabi",
                    "-DLIBCXX_ENABLE_SHARED=OFF", "-DLIBCXX_ENABLE_EXCEPTIONS=OFF", "-DLIBCXX_ENABLE_RTTI=OFF",
                    "-DLIBCXX_ENABLE_FILESYSTEM=OFF", "-DLIBCXX_ENABLE_LOCALIZATION=ON",
                    "-DLIBCXX_ENABLE_RANDOM_DEVICE=OFF", "-DLIBCXX_ENABLE_TIME_ZONE_DATABASE=OFF",
                    "-DLIBCXX_HAS_PTHREAD_API=ON", "-DLIBCXX_INCLUDE_TESTS=OFF", "-DLLVM_INCLUDE_DOCS=OFF",
                    "-DLIBCXXABI_ENABLE_SHARED=OFF", "-DLIBCXXABI_ENABLE_EXCEPTIONS=OFF",
                    "-DLIBCXXABI_BAREMETAL=ON", "-DLIBCXXABI_INCLUDE_TESTS=OFF",
                    "-DLIBCXXABI_USE_LLVM_UNWINDER=OFF", "-DLIBCXXABI_SILENT_TERMINATE=ON"],
                   env=dict(env, ZENITH_C_SYSROOT=str(root)), check=True)
    subprocess.run(["ninja", "-C", build, "-j", env.get("CARGO_BUILD_JOBS", "4"), "cxx_static", "cxxabi_static"],
                   env=dict(env, ZENITH_C_SYSROOT=str(root)), check=True)
    shutil.copytree(build / "include/c++/v1", root / "include/c++/v1")
    for lib in ("libc++.a", "libc++abi.a"):
        shutil.copyfile(build / "lib" / lib, root / "lib" / lib)
    env["CXXFLAGS_x86_64_zenith"] = shlex.join([
        "-nostdinc++", "-isystem", str(root / "include/c++/v1"), *shlex.split(env["CFLAGS_x86_64_zenith"]),
        "-fno-exceptions", "-fno-rtti", "-D_GNU_SOURCE", "-D_LIBCPP_DISABLE_VISIBILITY_ANNOTATIONS"])
    # One final link for every C++ translation unit. cc-rs otherwise emits
    # repeated static:-bundle modifiers when a crate builds several archives.
    env["CXXSTDLIB_x86_64_zenith"] = ""
    env["CARGO_ENCODED_RUSTFLAGS"] += "\x1f-Clink-arg=-lc++\x1f-Clink-arg=-lc++abi"


def build_clang_driver(work, env):
    """Provide a native Clang driver with usable link defaults for C/C++ configure probes."""
    root = work / "c-sysroot"
    builtins = work / "builtins"
    compiler_env = dict(env, ZENITH_C_SYSROOT=str(root))
    subprocess.run(["cmake", "-G", "Ninja", "-S", work / "llvm/compiler-rt/lib/builtins", "-B", builtins,
                    f"-DCMAKE_TOOLCHAIN_FILE={LIBC}/cxx-runtime.cmake", "-DCMAKE_BUILD_TYPE=Release",
                    "-DCMAKE_ASM_COMPILER=clang", "-DCMAKE_ASM_COMPILER_TARGET=x86_64-unknown-none-elf",
                    "-DCOMPILER_RT_DEFAULT_TARGET_ONLY=ON", "-DCOMPILER_RT_BAREMETAL_BUILD=ON",
                    "-DLLVM_RUNTIMES_BUILD=ON"], env=compiler_env, check=True)
    subprocess.run(["ninja", "-C", builtins, "-j", env.get("CARGO_BUILD_JOBS", "4"), "builtins"],
                   env=compiler_env, check=True)
    resource = root / "clang"
    target_libs = resource / "lib/x86_64-unknown-none-elf"
    target_libs.mkdir(parents=True)
    headers = Path(subprocess.check_output(["clang", "-print-resource-dir"], text=True).strip()) / "include"
    (resource / "include").symlink_to(headers, target_is_directory=True)
    shutil.copyfile(builtins / "lib/generic/libclang_rt.builtins-x86_64.a", target_libs / "libclang_rt.builtins.a")
    # Rust invokes LLD directly; libc++ locale formatting needs Clang's
    # 128-bit integer to x87 long-double conversions on x86-64.
    env["CARGO_ENCODED_RUSTFLAGS"] += f"\x1f-Clink-arg={target_libs}/libclang_rt.builtins.a"
    subprocess.run(["clang", *shlex.split(env["CFLAGS_x86_64_zenith"]), "-c", LIBC / "crt0.c",
                    "-o", root / "lib/crt0.o"], check=True)
    drivers = root / "bin"
    drivers.mkdir()
    for tool, cxx in (("clang", False), ("clang++", True)):
        config = drivers / f"{tool}.cfg"
        flags = ["--target=x86_64-unknown-none-elf", f"--sysroot={root}", f"-resource-dir={resource}",
                 f"-B{root}/lib", "-D__zenith__=1", "-mno-red-zone", "-ftls-model=local-exec",
                 "-D_POSIX_MONOTONIC_CLOCK=200809L", "-fuse-ld=lld", "$-Wl,--image-base=0x400000,-z,separate-code"]
        if cxx:
            flags.extend(["-stdlib=libc++", "-fno-exceptions", "-fno-rtti", "-D_GNU_SOURCE",
                          "-D_LIBCPP_DISABLE_VISIBILITY_ANNOTATIONS", "$-lc++abi"])
        config.write_text("\n".join(map(shlex.quote, flags)) + "\n")
        # Configure tests don't consistently inherit CFLAGS. A driver makes
        # the same target headers and libraries visible during detection.
        driver = drivers / f"zenith-{tool}"
        driver.write_text(f"#!/bin/sh\nexec {tool} --config={shlex.quote(str(config))} \"$@\"\n")
        driver.chmod(0o755)
        env["CXX_x86_64_zenith" if cxx else "CC_x86_64_zenith"] = str(driver)
    env["CPP_x86_64_zenith"] = shlex.join([str(drivers / "zenith-clang"), "-E"])


def stage_crate(work, name, version, checksum):
    """Apply a Zenith platform patch to the archive identified by Servo's lockfile."""
    directory = f"{name}-{version}"
    filename = directory + ".crate"
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
    archive = next(cache.glob("*/" + filename), None)
    if not archive:
        archive = work / filename
        with urlopen(f"https://static.crates.io/crates/{name}/{filename}", timeout=60) as response:
            with archive.open("wb") as out:
                shutil.copyfileobj(response, out)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != checksum:
        raise ValueError(f"{filename} does not match Servo's lockfile")
    with tarfile.open(archive) as crate:
        crate.extractall(work, filter="data")
    subprocess.run(["patch", "--batch", "--fuzz=0", "-p1", "-i", LIBC / (directory + ".patch")],
                   cwd=work / directory, check=True)
    if name == "libsqlite3-sys":
        shutil.copyfile(LIBC / "sqlite-vfs.c", work / directory / "sqlite3/zenith-vfs.c")
    if name == "mio":
        shutil.copyfile(LIBC / "mio_zenith.rs", work / directory / "src/sys/zenith.rs")

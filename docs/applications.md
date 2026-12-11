# Installed applications: source decisions

Reviewed checkouts under `target/apps-stage/src`. These candidates are software
components: none establishes PCI device support. Guest display/input uses the
existing Voryael compositor, PS/2 and USB paths. Upstream tests named here are
coverage references, not guest test results.

| Candidate (Git commit) | Source, dependencies, tests and disposition |
|---|---|
| Ion `e9b3ca48b7ab6444498d5c3aa902d471ce29f759` | `src/lib/shell/` couples job execution to Unix file descriptors, signals and process groups; `src/binary` uses Redox liner. Graph includes git calc/liner/small, nix, regex. Shell integration tests in `tests`. Root MIT; no Ion files imported. Use foreground byte streams and a small command grammar. |
| vte `d1734759ab57493d4de707c4ec20523e386e746d` | `src/lib.rs` decodes streaming UTF-8/control sequences into `Perform`; `tests/demo.vte` and inline parser tests. `arrayvec` and `memchr` without std suffice; no PTY or font backend. Dual MIT/Apache; use locked no-std release for Terminal. |
| Helix `ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4` | `helix-core/src/{history,transaction,syntax,search}.rs`: rope transactions and tree-sitter queries; frontend, LSP and loader require host facilities. `helix-view/tests` and integration `tests`. Root MPL-2.0; LSP types, WHATWG fixtures and some runtime queries carry separate licenses. No editor source, grammar, theme or test corpus imported. |
| image `e70e9fe5073f4b298a33b72993847241a8eaaca6` | `src/codecs/bmp/decoder.rs` uses seekable std I/O; core graph includes moxcms, num-traits and bytemuck, numerous optional decoders. `tests/images` and fuzz targets; individual fixture licenses include WPT and the TGA test suite. Root MIT/Apache. No image code or fixture imported; implement a narrow checked BMP decoder. |
| Piccolo `ce709eb1dae5c543cbc78e7e12bb80249d88c55f` | `src` stackless VM; `tests/fuel.rs`, golden scripts. Requires pinned git `gc-arena`, rand, ahash, anyhow and allocator-api2; the existing freestanding target lacks its std/entropy integration. MIT and separate CC0 text; no files imported. Use upstream PUC Lua source-mode interpreter instead. |
| RustPython `1ad89e3f718a13ef8bbe610729d9da9b5f6be0de` | `crates/vm/src/{import,vm}` plus compiler, object model, std library and platform crates; `extra_tests`, `Lib/test`. MIT root; CPython-derived library, profiling, regex, documentation and artwork have independent notices. No files imported. MicroPython's embed port has a configurable compiler, GC arena and much smaller host API. |
| Wasmi `b54d17712f5769c7e370a4347c4fe72e76c7c957` | `crates/wasmi` engine/store/linker, `wasmi_core`, `wasmi_ir`, `wasmi_collections`, wasmparser, spin and libm; `crates/wast` and interpreter tests. Wasmi MIT/Apache; wasmparser additionally has LLVM-exception terms. Use locked release with validation and portable dispatch, no WASI crate or JIT. |
| OrbClient `861606ee7aaca28e87dc2836f228e7b6b203dec4` | `src` includes Redox libredox or SDL2 host window backends, event and renderer types; `examples`. Default unifont and optional image assets are separate from MIT first-party source. No source, glyphs or SDL imported. Use app-local RGBA surface and copied input. |
| Asterinas `9712aa12f34f022364dee30293bbc41bef15b5fc` | `kernel/core/src/device/pty` implements Linux tty/ioctl, line discipline, master/slave and polling over Asterinas kernel devices/OSTD; regression tests include `pty_blocking.c`, `signal_char.c`, `termios2.c`. Root MPL and per-file SPDX overrides, separate test licenses. No code or Linux ABI imported. |

Runtime alternatives: Lua 5.4.8 `6e22fedb74cf0c9b6656e9fce8b7331db847c605`
(`lua.h` copyright/license applies to core), MicroPython 1.25.0
`f498a16c7db6d4b2de200b3e0856528dfe0613c3` (`py`, `ports/embed`, generic
GC helper only; keep upstream per-file notices). Neither imports drivers,
test assets, host process bindings or native extension loaders.

### License and build evidence

`python3 tools/audit_apps.py` inventories **10,960 tracked paths** in the nine
candidate checkouts: object ID, inline SPDX/copyright notices where found,
ancestor notice files, and all Cargo manifests and lockfiles. The compressed
report is `target/apps-stage/source-audit.json.gz`. Ancestor notices are
evidence to inspect, not declarations that every file has the same license.
For example, `orbclient/res/unifont-license.txt` has GPL/font-exception terms;
`kernel/core/src/device/pty/master.rs` in Asterinas explicitly says MPL-2.0.
Neither is used. See each row above for the device/test boundary.

The **shipped** vte 0.15.0 crate is from `3b3da71c34cc1256c7e20981cf03f8eb95e08ffc`;
Wasmi 2.0.5 and its three internal crates are from `b3e24c1ceb635df8248406784ff6970a550b8013`.
These differ from the development revisions reviewed above. wasmparser 0.228.0
is from `e66235859a6ec0502bf6f9dcc358953eda4cafcc`. `userland/apps/Cargo.lock`
pins registry checksums. The no-std runtime graph also contains `arrayvec`,
`memchr`, `bitflags`, `spin`, `linked_list_allocator` and `libm`. The builder
collects their license texts and source notices, including the musl-derived
math files. For releases missing license files in the `.crate`, it checks
the release Git ID and retrieves the texts from that exact tree.

After building the installer, `python3 tools/audit_apps.py --links` also
relinks each of its nine programs, compares the stripped ELF bytes and
records the input objects contributing sections to each ELF. The nine
matches in `linked_objects` resolve to **46 distinct Picolibc translation
units** across the programs. These include the x86-64 memory and setjmp
wrappers, Ryu conversions, BSD stdio, Cygnus string routines, Arm allocation
and math routines and fdlibm-derived math. The paths in the report refer to
the compiled translation units; their included implementation/header files
are covered by the pinned checkout and its `COPYING.picolibc` file list.

Picolibc `2ae376c6cdf4fef90ca2388ecf7a07457fa63cff` is built without TLS,
Linux OS hooks, semihosting or stdio locks. Its full component-level copyright
file is included. Its listed AGPL cross-file generator and GPL printf tests
are not linked into these ELFs. The font comes from DejaVu Sans Mono, not
OrbClient. `app-licenses.zip` includes the Python/C/Rust library notices,
font license and adaptation record. It's nested in `accounts.zip` on the
installer and installed ESP and in the signed system-update workflow.

### Use on an installed system

**Terminal** in Start opens the userspace terminal. The existing system
console is also available for administration; prefix a foreground line there
with `run`. In Terminal type `echo hello | upper > greeting`, then
`upper < greeting`. Up/Down navigate 16 history entries; Tab completes an
unambiguous bundled command. Ctrl+U accepts a Unicode scalar in hex, then
Enter. UTF-8 output goes through vte; the renderer implements CR, LF,
backspace, basic SGR foreground colors, cursor positioning and line/screen
clearing. The bitmap covers part of Latin, Greek and Cyrillic; other scalars
remain in the byte stream and have a fallback glyph. No general VT/xterm
compatibility, IME or bidirectional layout.

**Code** opens `untitled.txt` from Start, or up to four named documents via
`code notes.txt script.py`. A new document isn't created until save.
Tab switches tabs, arrows/Home/End move on UTF-8 boundaries, Ctrl+U composes
a scalar, Ctrl+F searches, Ctrl+Z undoes the last edit per tab, and Ctrl+S
saves. The highlighter distinguishes quoted text, numbers and `#` comments.
Escape asks for a second press before discarding unsaved changes. LSP is
deferred: the foreground job broker isn't a persistent language-server API.

**Photos** opens the Explorer picker from Start. Open a `.bmp`, or type
`photos filename.bmp`. Supported input is a ≤256 KiB, uncompressed 24-bit
Windows BITMAPINFOHEADER BMP, ≤1024×1024, with checked stride, orientation
and data extent. `+`/`=` and `-` zoom, `r` rotates by 90°, `q`/Escape exits.
Explorer also opens `.txt`, `.md`, `.rs`, `.py` and `.lua` in Code. HTML
retains its native Servo association. Foreground UI is keyboard-driven and
modal; these tools do not claim independent continuously repainting windows.

| Runtime | Supported interface and limits |
|---|---|
| `lua FILE` | PUC Lua 5.4.8 text compiler/VM, base functions except `load`, `loadfile`, `dofile`; `table` and `utf8`. `print` writes the bounded stream. No `io`, `os`, `package`, debug library, binary chunks or dynamic modules. 32 KiB script, 384 KiB allocator arena. |
| `python FILE` | MicroPython 1.25 embed VM: source compilation, functions, integers, containers, loops, exceptions, `print` and built-in `gc`. Minimum ROM configuration with Unicode strings; no filesystem imports, `socket`, `subprocess`, native emitters or CPython extension ABI. 32 KiB script, 256 KiB GC heap, 48 KiB checked interpreter stack. |
| `wasm FILE` | Validated Wasmi module, ≤32 KiB, exported `main: () -> i32`. 50,000 fuel units, one memory ≤64 KiB, one table ≤128 elements, 64 call depth, 16 KiB VM value stack. Typed imports `voryael.print_i32(i32)->i32` and `voryael.doc_byte(i32,i32)->i32` use only granted stdout/document operations. Unknown imports fail at instantiation. No WASI. |

Lua and Python provide `read_doc(handle,offset)` (up to 4096 bytes) and
`save_doc(handle,bytes)`; Python reads/writes bytes, Lua uses byte strings.
For example, `--read=greeting python script.py` grants only document 0.
Scripts have no spawn or network binding. External native programs can
request a separately granted TCP endpoint. Source input can also arrive
through `<` or a pipe instead of a named file.

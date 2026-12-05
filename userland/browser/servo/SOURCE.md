# Source and licensing

`encoding.rs` contains the HTML byte-stream prescan, attribute scanner and XML
encoding fallback from Servo's
[`components/script/dom/servoparser/encoding.rs`](https://github.com/servo/servo/blob/394406230be6aacf7afc13a622a3ab27076c0c60/components/script/dom/servoparser/encoding.rs).
The import list and one let-chain are adapted for the standalone Rust 2021
crate. The file retains its MPL-2.0 notice; the upstream license is in
[`LICENSE`](LICENSE). The surrounding Servo DOM, JS tracing and async decoder
are not included.

The HTML tokenizer and tree builder are unmodified `html5ever` 0.40.1, the
version in that Servo revision's lockfile. The acceptance probe uses the
html5ever project's `markup5ever_rcdom` sink. These crates and `encoding_rs`
are resolved from their original distributions, with checksums in the
workspace `Cargo.lock`. Their original notices and licenses remain in those
distributions. The native test ISO carries their notices in `NOTICES.ZIP`.
`../port/rust-1.100.0.patch` and `../port/rust-document.patch` target Rust's
MIT/Apache-2.0 standard library; both are applied to a private copy.
The Live ISO contains the statically linked native Servo embedder in
`BROWSER.ELF`. Its `NOTICES.ZIP` includes source references, upstream license
texts, dependency notices and the target patches. The standalone parser
above is a separate development probe.

`../port/stylo-thread.patch` targets the [Stylo revision pinned by
Servo 0.9.0](https://github.com/servo/stylo/tree/9ff55800b10ca9ba9174b81b175a53bf7cf50369).
It adds Zenith's thread handle to `style/global_style_data.rs` (MPL-2.0).
The development Stylo ISO carries the license, patch, source reference and
dependency notices alongside its executable.

The mixed-language runtime uses [Picolibc 1.8.12](https://github.com/picolibc/picolibc/tree/2ae376c6cdf4fef90ca2388ecf7a07457fa63cff)
and the `libc` 0.2.191 Rust crate pinned by Servo. The patches under
`../port/libc/` handle null pointers in Picolibc's allocation-size query
and declare its ABI for Rust. `zenith.c` supplies the platform services.
The runtime test ISO includes `COPYING.picolibc`, both patches, the Servo
MPL, the Rust dependency licenses and the bundled zlib and Zstandard licenses.

LLVM [llvmorg-23.1.5](https://github.com/llvm/llvm-project/tree/392dfff97d29b59d77e5cac6d4b6ef2585fe7117)
provides libc++, libc++abi and the ELF compiler builtins for C toolchain
checks. The runtime probe carries the LLVM runtime licenses and its Zenith
clock patch. OpenType Sanitizer and the OFL-licensed Fira Sans test font are
from `fontsan` 0.7.0. Portions of the rasterizer are copyright © 1996–2024
The FreeType Project (www.freetype.org). All rights reserved. The probe uses
FreeType under the FreeType License. The test image includes that license,
the bundled libpng license and the FreeType and WebRender target patches.

The guest TLS check uses `aws-lc-sys` 0.47.0 (`aws-lc/LICENSE` includes
third-party notices), Rustls 0.23.46 and `rustls-platform-verifier` 0.7.1.
The Zenith patches select native `getentropy`/pthreads and the upstream
WebPKI root-store backend. No host certificate bundle is copied into the ISO.

The transport probe uses the pinned Mio 1.2.5, Tokio 1.54.1 and hyper-util
0.1.21. `../port/libc/mio_zenith.rs` implements selection on Zenith's
process-owned descriptors. The runtime test image includes their original
licenses, target patches and the selector source. Scapy is only used by
the host-side DHCP/DNS test fixture.

WebRender 0.70.1 and SWGL 0.70.0 run in guest userspace. The test image
carries the MPL-2.0 license for SWGL, its target patch, and WebRender's
notices. `../port/servo-swgl.patch` selects the guest rendering context.

The SQLite amalgamation comes from `libsqlite3-sys` 0.36.0, used through
`rusqlite` 0.38.0 as in Servo. `../port/libc/sqlite-vfs.c` registers the
Zenith profile VFS and the target patch selects SQLite's pthread mutexes.
The test ISO includes the crate notices, VFS source and patch.

`../port/servo-0.9.0.patch` makes the existing `multiprocess` feature the
dependency gate for `gaol` in Servo and its constellation. It does not change
the sandbox implementation. `mozjs_sys-153.8.0-0.patch` under `../port/libc/`
adapts the pinned SpiderMonkey build, targeting the interpreter and the
Zenith C ABI. These Servo and SpiderMonkey changes are MPL-2.0. The host
`bindgen-0.72.1.patch` avoids estimating a concrete layout for an
uninstantiated C++ union template. The JS test ISO includes the patch,
SpiderMonkey's third-party notices, Mozilla's 153.8.0 ESR license index and
the license for the ICU source revision identified by its `GIT-INFO`.

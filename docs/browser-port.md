# Browser on Voryael

Open **Start → Browser**, type `browser` in the shell (**Super+Enter**), or enter a web address
in **Voryael Search** (Super+Space). Explorer opens `.html` and `.htm` files in
Browser.

## Voryael v0.7.1 — Pulsar

Browser stores its database under `BrowserData` in the active ext4 profile.
Live uses RAM unless [USB persistence](wiki/Filesystems.md#live-profiles)
is selected. Downloads use separate, non-overwriting names in `Downloads`.

The [development installer](filesystem-overhaul-progress.md#pulsar-kernel-media)
includes Browser for the installed desktop. For QEMU use
`-nic user,model=virtio-net-pci -rtc base=utc` with `-accel kvm -cpu host`
or `-cpu max` under TCG. `e1000` and `e1000e` also passed external HTTP
and HTTPS checks. The host can share a wireless uplink via NAT.

Check **Settings → Network** for a lease and resolver. Try
`nslookup example.com` and `https example.com` in the shell. New connections
use the [network manager's routes](wifi.md#ethernet-and-virtual-machines).
If a link drops, reload the page after the replacement route becomes
available. Check `date` and the certificate if HTTPS fails. The controlled
[TLS tests](overhaul-progress.md#verification) cover trust, hostname and
expiry. The physical Intel wireless path is [UNTESTED].

[DONE] The [installed Browser failover test](../tools/test_browser_failover.py)
interrupted a request while the server was holding the response. Packet
captures and rendered pages confirmed that new requests used E1000e
during the outage and VirtIO after DHCP recovery. An established TCP
connection stays bound to its original interface.

## Voryael v0.6.0 — Eclipse (published Live ISO)

The graphical BIOS Live ISO contains the executable, start page and
license archive. Boot it with a CPU exposing RDRAND and an e1000 NIC:

```sh
qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -boot d -cdrom voryael-v0.6.0-eclipse-x86_64-live.iso
```

That release required a compatible data disk for downloads and persistent bookmarks
and history. Without one, the browser can still browse and use a session
profile. The text recovery entry and the separate disk-image builds do not
load the Browser modules.

## Controls

| Action | Shortcut |
|---|---|
| Enter an address (bare hosts use HTTPS) | Ctrl+L, then Enter |
| Back / forward / reload | Alt+Left / Alt+Right / Ctrl+R |
| New / next / close tab | Ctrl+T / Ctrl+Tab / Ctrl+W |
| Bookmark a page / open bookmarks / open history | Ctrl+D / Ctrl+B / Ctrl+H |
| Download the current HTTP(S) URL / cancel an active download | Ctrl+S |

## Engine and platform

`BROWSER.ELF` embeds the [`servo` 0.9.0 library](https://github.com/servo/servo/tree/394406230be6aacf7afc13a622a3ab27076c0c60).
Servo parses HTML, builds its scriptable DOM, executes JavaScript in the
SpiderMonkey interpreter, styles and lays out the document with Stylo, and
paints through WebRender and SWGL in a native CPL3 process. The embedder
registers a sanitized Fira Sans font and uses FreeType to rasterize glyphs.
The window manager draws the controls, delivers input and presents the
selected WebView's pixels. There is no host display service or Linux guest.

* **Network:** Servo uses Hyper, Tokio and Mio on Voryael TCP and DNS through
  the guest NIC. TLS uses AWS-LC, guest entropy, guest UTC and the bundled
  WebPKI roots. Correct guest time matters. Only screenshot-test boots accept
  a separately granted test CA. Updating the default roots requires a rebuild.
* **Files:** The start page is an immutable boot module. Explorer grants
  a snapshot of the selected document (up to 1 MiB); web content cannot
  name arbitrary disk files. An Explorer selection does not grant sibling
  stylesheets or images. The separate probe ABI can grant a read-only
  subresource archive explicitly. One Browser window can retain eight
  snapshots. Close it to release them. When the input queue is full,
  a rejected navigation leaves the address field editable for retry.
* **Profile:** Bookmarks and the 96 most recent distinct HTTP(S) URLs use
  SQLite rollback journals in `BrowserData/browser.sqlite`. Browsing history
  omits embedded URL credentials. Site storage is in memory. A trusted
  download action allows one completed response (at most 512 KiB) to be
  created in `Downloads`; collisions get numbered names. Download saves the
  current URL. Automatic attachment downloads and a download queue are not
  implemented. The profile and downloads stay on the account volume
  acquired at launch. Replacing `Downloads` during a transfer invalidates
  that request. Each trusted download action authorizes one save attempt.
* **Isolation and limits:** The browser runs outside the kernel and yields
  to the desktop on timer slices. Up to eight tabs share one address space and
  one software painter; there is no per-site process sandbox or JS JIT.
  The broker uses the [native thread and descriptor limits](native-app-abi.md).
  The default per-process quotas are 512 threads, eight outbound IPv4
  sockets, eight DNS queries and 16 profile files. Memory and address space
  can limit operation sooner. Viewports above 1280×800 are scaled. Complex public sites,
  video/audio, extensions, broad font coverage and general-purpose browser
  compatibility have not been qualified.

### Build and verify

`./build_iso.sh` builds Browser from pinned sources on a cache miss. The
first build requires Rust **1.100.0** and matching `rust-src`, Git, GNU patch
and binutils, Python 3.11+ with `pycdlib`, CMake, Meson, Ninja, Clang,
libclang, LLD, LLVM archive/strip tools, and Limine. Use a spacious build
volume for `TMPDIR` and allow time for SpiderMonkey and the full Servo link.
The Cargo lockfile, Stylo revision, Picolibc and LLVM revisions are pinned;
the build fetches source and notices. Only private copies of the Rust
standard library and C/C++ sysroot are patched. A source-keyed ELF and
matching `notices.zip` are cached under `target/browser`.

```sh
./build_iso.sh --live
python3 tools/test_servo_desktop.py voryael-v0.6.0-eclipse-x86_64-live.iso  # requires QEMU and Pillow
python3 tools/test_stylo_port.py --test-webview /path/to/servo-checkout
```

For local source mirrors the ISO builder accepts `--servo-source`,
`--stylo-source`, `--picolibc-source`, `--llvm-source` and
`--rust-library /path/to/rust/library`. `--test-webview` runs independent
QEMU boots with different documents, DOM changes, distinct glyphs, resource
grant/denial, HTTP redirects and valid/invalid HTTPS certificates. The test
peer supplies content; the guest computes and renders the result.
`--export-browser` on that command caches the executable after the gates pass.

The desktop test drives QEMU's keyboard and pointer and checks the **actual
desktop framebuffer**. It also examines the guest data disk for downloaded
bytes and the SQLite rows, reopens a bookmark after reboot, and checks that
the same action works without a disk. It opens a URL from Voryael Search with
Browser closed, scrolls the page down and up, and checks that a newly loaded
page honors the desktop's reduced-motion setting. A public-network check
with the same kernel and Browser executable loaded
`https://example.org/` with the default trust store and reported its document
title, **Example Domain**. Earlier runtime gates remain available:
`tools/test_browser_port.py` for document/thread ABI, and `tools/test_stylo_port.py`
with `--test-engine-runtime` (including DNS and crash recovery; needs Scapy and
OpenSSL) or `--test-js-runtime` for interpreter tests.

See the [application ABI](native-app-abi.md) and
[source and licensing notes](../userland/browser/servo/SOURCE.md). The ISO's
`NOTICES.ZIP` includes the Servo, SpiderMonkey, Stylo, Rust, Picolibc, LLVM,
FreeType, Fira Sans and target dependency notices and platform patches.

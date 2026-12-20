# RustOS networking port — Voryael v0.7.0 — Pulsar

Source: [RustOS-Dev/RustOS](https://github.com/RustOS-Dev/RustOS/tree/13da1511b819006b231795f96184be3968767b49),
revision `13da1511b819006b231795f96184be3968767b49`. Copyright the
RustOS contributors. GPL-2.0-or-later; see `RustOS-GPL-2.0.txt`.
Voryael adaptations dated 2026-12-20:

- `crates/wlan` → `drivers/network/wlan`: native IEEE 802.11 station,
  crypto adapters, protocol tests; additional profile envelope, validation,
  key handling and firmware tests.
- `src/drivers/wifi/iwlwifi/{fw,mvm}.rs` → `drivers/network/wlan/src/`;
  `mod.rs` and `trans.rs` → `kernel/src/wifi/iwl/`. The Voryael port uses
  BSP polling, PCI D0, native coherent DMA, PIT/TSC, native entropy, message
  interrupts and the Voryael network registry. No RustOS LinuxKPI or ioctl ABI.
- `src/drivers/net/e1000.rs`, VirtIO network and PCI transport and `src/net`
  informed the per-controller implementations in `kernel/src/e1000.rs`,
  `kernel/src/net/virtio.rs` and `kernel/src/net.rs`. Voryael retains its
  smoltcp 0.12, application ABI and shared PCI capability parser.

The combined kernel with these components is conveyed under GPLv3
(`GPL-3.0.txt`); this does not change the licensing of independent works
or the original MIT files. Corresponding kernel/installer sources, build
inputs, Cargo lockfile and checked dependency archives accompany media in
`installer-source.zip` (Live: `kernel-source.zip`). Rebuild from its root
with `./build_installer.sh` or `./build_iso.sh --live` and the documented
host toolchain. Crate license expressions are in `crates/INVENTORY.txt`;
the installed `accounts.zip` contains RustCrypto dependency notices.

Intel firmware is a separate work, redistributed as unchanged binary files
under `boot/firmware/LICENCE.iwlwifi_firmware` (`iwl-license.txt` on media).
See `drivers/network/wlan/build.rs` for SHA-256 pins from RustOS
`firmware/stock.list` and linux-firmware `20260916`, directory
`intel/iwlwifi/`. Local `-72.pnvm` suffixes distinguish the pinned PNVM
from the existing API 89 input. The Sierra/So and Ty runtime files and PNVM
are embedded as byte arrays for offline operation, with no firmware source
or modification implied. Linux iwlwifi v6.17 firmware interface definitions
were consulted as references; no Linux driver or kernel code was imported.

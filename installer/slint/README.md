# Voryael installer frontend

The `.slint` files in this directory derive from
[Archinstall-ZFS](https://github.com/okhsunrog/archinstall_zfs/tree/28b294fa0f60a18c36f073afc5ad06e6065efdfc/slint-ui)
(`28b294fa0f60a18c36f073afc5ad06e6065efdfc`, GPLv3). On 2026-12-11
the Voryael port retained its Catppuccin tokens, components, welcome cards,
disk overview, wizard shell, text dialog and installation log/status panel.
The host build compiles these views to Rust and embeds bitmap fonts and SVG
images. The Voryael controller replaces the upstream Linux processes,
network and storage models, pager, shell and package downloads.

The upstream lock pins Slint `1.19.0` at
`f80fc5d422bb4498146193ed99b2767d2dfcab0f`. Both the guest and the local
reference renderer instead use the checksummed crates.io `1.19.1` release
(`5d235f5fbf237c74d18c1c6af4dd1821fe46acd0`). Slint is used under its
GPL-3.0-only option. The icons carry the Lucide/Feather notices in
`assets/icons/LICENSE.lucide`; both Liberation faces are distributed under
`assets/fonts/LICENSE.liberation`. See `COPYING` for GPLv3.

The installer kernel and Slint are one linked binary. When conveying it,
provide corresponding source for the combined work, including modifications,
build scripts, assets, license texts and notices. A URL for the unmodified
upstream projects alone does not provide the modified source. The installer
ISO carries `INSTALLER-SOURCE.ZIP`: the workspace sources and the original
locked `.crate` archives (including license files) for the kernel's host
build tools and guest dependencies. To relink, extract the ZIP, allow Cargo
to resolve the locked registry index or use a populated Cargo cache, and run
`make -C kernel image-limine 'CARGO_BUILD_FLAGS=--locked --features installer-media'`
with Rust, GNU as and ld. The separate installed payload retains its own
package, firmware, Browser and bootloader notices. No new terms are applied
to those separate works.

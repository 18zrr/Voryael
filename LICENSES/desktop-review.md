# Desktop source review

## Pulsar native dock

This port includes adaptations from
[Noctalia](https://github.com/noctalia-dev/noctalia/tree/1e839fb8884973ca91afc80d9cb0f27478c8b87a/src/shell/dock),
copyright (c) 2026 Noctalia Authors, [MIT](Noctalia-MIT.txt). Preserve that
notice with distributions. `noctalia.txt` is carried on both ISO variants
and in the installed ESP; the installer source archive includes this review
and the original license.

| Upstream source | Voryael adaptation |
|---|---|
| `dock_model.cpp` (`buildDockSnapshot`, `keepRunningItemOrder`, `windowsForDockItem`), `pinned_apps.cpp` | `gui/voryael-ui/src/dock/model.rs` and `kernel/src/wm/dock/mod.rs`: resolve ordered pins first, append survivors in previous order then new running identities, group window handles and track focus/minimized state. Native catalog IDs and bit sets replace desktop files, class names, lookup caches and foreign handles. |
| `dock.cpp` (`activateOrLaunchItem`, `endDrag`), `dock_items.cpp`, `dock_context_menu.cpp` | `kernel/src/wm/dock/input.rs`, `model.rs`: launch / single-window toggle / cycle by actual focus order; press capture, rest insertion boundary, erase, adjust forward index, insert and suppress click. Native menu and Explorer instance actions; synchronous profile commits on release. |
| `dock_geometry.cpp`, `dock_instance.cpp`, `smart_auto_hide.h`, `config_schema_dock.cpp` | `geometry.rs`, `config.rs`, WM dock instance: axis-relative content sizing, edge margins, hover headroom, trigger, reversible slide and visibility policy. One selected logical output at a time; no Wayland layer surface, D-Bus service or external config daemon. |
| `icon_shadow.cpp`, overlap, pin and shadow tests | Reviewed behavior and boundary cases. Voryael uses its own rasterizer, shadows, glyph masks, tests and compositor caches. No upstream shaders or artwork. |

Mathematical/behavioral references (no GPL implementation or assets copied):
[KDE Latte Dock](https://github.com/KDE/latte-dock/tree/55bef1d25df3245d507a8fb36803e9b67c53ebd5)
and [Latte Dock NG](https://github.com/ruizhi-lab/latte-dock-ng/tree/b5ddedf338f432a0abc8726ff04efddde72a5b99).
Reviewed `ParabolicEffect.qml`, `ParabolicItem.qml`, `VisibilityManager.qml`,
task animations, `app/view/parabolic.cpp` and NG `autotests/parabolicmathtest.cpp`.
The inspected Latte implementation is GPL-2.0-or-later. The complementary
three-item zoom weights, cumulative offsets and stationary-pointer hysteresis
are independently expressed in integer Rust using Voryael's clock and motion
primitives. No Qt, Plasma or Quickshell dependencies. The Rust COSMIC app-list
alternative was unsuitable for direct use (GPL-3.0-only, libcosmic/Wayland
and host integration). No new third-party Rust dependencies.

## Earlier desktop review

Advanced Afterglow review (source inspection only, no code or assets imported):

| Source and revision | Scope and integration decision |
|---|---|
| KDE/plasma-desktop `6a803bdcc574` | Panel containment and configuration, GPL-2.0-or-later QML; Qt/KDE runtime unsuitable for a freestanding compositor. |
| pop-os/cosmic-epoch `8653f82a0094`, pop-os/libcosmic `b126d48f19c6` | Session submodules and MPL-2.0 library navigation/theme model. Keep semantic roles; avoid the Wayland/Iced stack. |
| noctalia-dev/noctalia-shell `98966b3fbdb0` | MIT C++ bar and Control Center; compositor and D-Bus service dependencies. Use native status providers. |
| iced-rs/iced `1778a675d318` | MIT theme and button state model. std and window/renderer dependencies preclude direct use. |
| material-components/material-web `86a9ab8b346e` | Apache-2.0 switch states, track tokens and focus treatment. Lit, CSS and DOM are web-only. |
| slint-ui/slint `185e1a90501b` | Rust manifest and licensing; retain existing pinned GPL installer software backend. Adding a second scene/input lifecycle for the desktop is unnecessary. |

Review inputs under `target/visual/upstream/` are host evidence only.

The [source evaluation](../docs/visual-overhaul-progress.md#upstream-review)
records candidate revisions. This change imports no candidate sources,
artwork or new crates. Existing notices for the installer, Browser, kernel,
drivers, fonts and application archives remain applicable and unchanged.

Pulsar also reviewed the MIT [virtio-drivers input module](https://github.com/rcore-os/virtio-drivers/blob/master/src/device/input.rs)
(manifest 0.13.0; HAL, queue, zerocopy and safe-mmio dependencies), QEMU's
VirtIO input and GPU handlers and virglrenderer protocol definitions for
interoperability. Voryael uses its own PCI, DMA and queue code. No source
from these projects is bundled. Pillow and optional rsvg-convert are host
tools only. Local observations and the resolved installed dependency list
are in `target/pulsar/upstream/`.


## Existing kernel dependency declarations

Generated from locked Cargo metadata with installed-system enabled and the
x86_64 Linux host filter used for the freestanding Limine build. This lists
resolved third-party declarations including build dependencies. It does
not assert every package is linked. The no_std UI crate has no dependencies.
Separate Browser, SDK, installer and firmware notices are outside this table.

| Crate | Version | Cargo license field |
|---|---|---|
| argon2 | 0.6.0 | MIT OR Apache-2.0 |
| base64ct | 1.8.3 | Apache-2.0 OR MIT |
| bitflags | 1.3.2 | MIT/Apache-2.0 |
| blake2 | 0.11.0 | MIT OR Apache-2.0 |
| block-buffer | 0.12.1 | MIT OR Apache-2.0 |
| byteorder | 1.5.1 | Unlicense OR MIT |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 |
| cmov | 0.5.4 | Apache-2.0 OR MIT |
| cpufeatures | 0.3.1 | MIT OR Apache-2.0 |
| crypto-common | 0.2.2 | MIT OR Apache-2.0 |
| ctutils | 0.4.8 | Apache-2.0 OR MIT |
| curve25519-dalek-derive | 0.1.1 | MIT/Apache-2.0 |
| curve25519-dalek | 5.1.0 | BSD-3-Clause |
| defmt-macros | 1.2.0 | MIT OR Apache-2.0 |
| defmt-parser | 1.1.0 | MIT OR Apache-2.0 |
| defmt | 0.3.101 | MIT OR Apache-2.0 |
| defmt | 1.2.0 | MIT OR Apache-2.0 |
| digest | 0.11.3 | MIT OR Apache-2.0 |
| ed25519-dalek | 3.0.0 | BSD-3-Clause |
| ed25519 | 3.0.0 | Apache-2.0 OR MIT |
| hash32 | 0.3.1 | MIT OR Apache-2.0 |
| heapless | 0.8.0 | MIT OR Apache-2.0 |
| hybrid-array | 0.4.15 | MIT OR Apache-2.0 |
| linked_list_allocator | 0.10.6 | Apache-2.0/MIT |
| lock_api | 0.4.14 | MIT OR Apache-2.0 |
| managed | 0.8.0 | 0BSD |
| password-hash | 0.6.1 | MIT OR Apache-2.0 |
| phc | 0.6.1 | Apache-2.0 OR MIT |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| rustc_version | 0.4.1 | MIT OR Apache-2.0 |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 |
| semver | 1.0.28 | MIT OR Apache-2.0 |
| sha2 | 0.11.3 | MIT OR Apache-2.0 |
| signature | 3.0.0 | Apache-2.0 OR MIT |
| smoltcp | 0.12.0 | 0BSD |
| spinning_top | 0.2.5 | MIT/Apache-2.0 |
| stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 |
| subtle | 2.6.1 | BSD-3-Clause |
| syn | 2.0.119 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| thiserror-impl | 2.0.21 | MIT OR Apache-2.0 |
| thiserror | 2.0.21 | MIT OR Apache-2.0 |
| typenum | 1.20.1 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| zeroize | 1.9.2 | Apache-2.0 OR MIT |

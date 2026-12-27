# Voryael Installer and first run

The two dedicated Pulsar kernels share one freestanding, single-threaded
software renderer. `installer-media` has the deployment controller;
`installed-system` has the first-run controller and
authentication. Neither runs a browser to render these screens.

On the development installer the final confirmation field accepts two
explicit policies. `ERASE` checks the whole target. `FRESH` is for known
new blank disks only: it checks installation areas and may miss other
data, which can be lost. Retry requires the same policy. Setup reports
progress and estimated time for the current step, and accepts Cancel
through payload verification. From ext4 provisioning onward, setup
continues servicing input while completing the ordered writes and readback.

## Upstream and reuse ledger

Chromium [login resources](https://chromium.googlesource.com/chromium/src/+/109d80b848a8da0275b1a4d8fad79452007c76cc/chrome/browser/resources/chromeos/login/)
and [design notes](https://chromium.googlesource.com/chromium/src/+/109d80b848a8da0275b1a4d8fad79452007c76cc/docs/login/oobe.md)
at `109d80b848a8da0275b1a4d8fad79452007c76cc`. Copyright The Chromium Authors.
BSD terms: [license](../../LICENSES/chromium-oobe.txt). Files under
`chromium/` are verbatim build inputs. The host needs Python 3; no npm,
network access or JavaScript execution is involved.

| Source relative to `login/` | Treatment and runtime consumer |
|---|---|
| `screens/oobe/{welcome,oobe_network}.{html,ts}` | Compile screen registration, step names, handler bindings and action IDs. `setup/install.rs` supplies local options, Colemak, automatic Ethernet and offline continuation. `setup/profiles.rs` provides optional Intel Wi-Fi, masked input and encrypted transfer to first run. |
| `screens/common/os_install.{html,ts}` | Compile all five states, loading flag, confirmation and service-log modal effects and focus targets. Start on Back, then focus submit on typing; restore focus to the log link on close. Replace Mojo status and log service with `setup/deploy.rs`, readback and phase logs. |
| `screens/osauth/local_password_setup.{html,ts}` | Compile password and progress dialogs and back/submit events. `setup/first_run.rs` validates before dispatch, clears fields on show, keeps secrets out of the renderer and replaces tokens with local Argon2id enrollment. |
| `screens/common/theme_selection.{html,ts}` | Compile overview, next and return. Substitute real Afterglow artwork, accent and motion controls for Ash theme preferences. |
| `components/dialogs/oobe_adaptive_dialog.html`, `oobe.css` | Compile responsive header clamps and transition duration. Port title, subtitle, content and navigation to a single Slint surface. |
| `display_manager.ts`, `components/mixins`, buttons, loading dialogs | Behavioral ports: hide/reset/show, focus, step dispatch, dialog controls and progress in `setup/ui.rs` and `ui/app.slint`. No DOM, WebUI, ChromeVox or Google assets. |
| [platform2 installer](https://chromium.googlesource.com/chromiumos/platform2/+/6a1b89b982c5a18a11775ebfd599992ac3fa0204/installer/) | Reviewed `chromeos-install`, `libinstall`, post-install and EFI. No code imported. Linux devices, subprocesses, ChromeOS slots and vboot replaced with native device, GPT, ext4 and Limine services. See `DECISIONS.md`. |

Measurement: compare each relative path under `chromium/` byte-for-byte
with the pinned archive, count newline characters with `wc -l`, then
count generated `Step::binding` and `dispatch` arms in `OUT_DIR/screens.rs`.
12 unchanged inputs (3,239 lines), five screen registrations and their
`defaultUIStep()` returns, 13 of 15
declared step values (87%; excludes advanced options and Quick Start),
23 compiled event bindings. All 23 handler names have native call sites.
The host extracts 62 unique localization keys; `setup/ui.rs` supplies
21 English/Spanish mappings for the supported controls. Count the
generated `Message` variants and the `text` match arms, excluding its
wildcard. Other native labels are local. The compiler extracts selected statements,
not surrounding JS control flow. These counts describe the selected
inputs, **not** a percentage of executable code or of all ChromeOS OOBE.
The loader, policy, native controls, hardware routes and deployment are
Rust/Slint. Google-specific actions and unsupported platform services are
not dispatched. Section-close handlers return to the native caller when
language, region or accessibility is nested inside another step. No Chromium
or platform2 executable is linked. The source review covered 307 files in
the login archive; 12/307 (~3.9% by file count) are direct build inputs.
No platform2 source file is a build input.

## Distribution

Slint 1.19.1 uses its GPL-3.0-only option; see `COPYING`. Liberation Sans
and Mono use SIL OFL 1.1 (`assets/fonts/LICENSE.liberation`). `mark.png`
is derived from the project's original spark artwork. The ISO provides
`INSTALLER-SOURCE.ZIP` with local source, build scripts, license texts and
locked kernel Cargo archives, Browser port patches, app inputs and the
unmodified Intel firmware, its separate binary notice and the
[RustOS port notices](../../LICENSES/RustOS.md). Preserve the
corresponding source for **both**
linked kernels when distributing them. Rebuild with `./build_iso.sh` using
the toolchain in the repository README. Building the separate Browser and
apps can require external upstream downloads; the OOBE compiler itself
is offline. The build hashes the completed
192 MiB template and embeds its digest in the deployment kernel; mixing
artifacts from different builds is refused. This checks consistency, not
the authenticity of the boot medium.

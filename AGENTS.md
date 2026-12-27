# Voryael project instructions

Follow all existing instructions in `DEVELOPMENT_RULES.md`, `INTERFACES.md`,
`ARCHITECTURE.md`, and `DECISIONS.md`. This policy supplements them.

## Project identity

Voryael is an independent operating system written primarily in Rust, with
assembly for the boot entry points. It has its own custom monolithic x86_64
kernel, its own graphical environment (**Voryael UI**, **Afterglow** theme) and
a native Rust **ext4/JBD2** implementation. It is not a Linux distribution
and no native component may depend on a Linux compatibility layer.

- Repository: https://github.com/18zrr/Voryael
- Development branch: `overhaul/rebirth`
- Published release: **Voryael v0.7.0 — Pulsar**
- Current development identity: **Voryael v0.7.1 — Pulsar**

Continue from the existing codebase. Do not restart the project from scratch.
Preserve existing working functionality, component and application names,
branding, architecture and visual identity.

## Permanent release codename policy

Official format: **Voryael v<version> — <codename>**.
Current development identity: **Voryael v0.7.1 — Pulsar**.

| Version series | Codename |
|---|---|
| 0.1.x | Genesis |
| 0.2.x | Horizon |
| 0.3.x | Nightfall |
| 0.4.x | Aurora |
| 0.5.x | Nebula |
| 0.6.x | Eclipse |
| 0.7.x | Pulsar |
| 0.8.x | Equinox |
| 0.9.x | Solstice |
| 1.0.x | Ascension |
| 1.1.x | Polaris |
| 1.2.x | Vega |
| 1.3.x | Orion |
| 1.4.x | Andromeda |
| 1.5.x | Supernova |
| 2.0.x | Infinity |

1. Every major/minor series must use its assigned codename. Patch releases
   retain that codename; never invent alternatives for listed series.
2. Request approval for an unassigned series. Never bump the version without
   an explicit request.
3. Keep version and codename synchronized across code, configuration and
   documentation. The centralized version is `workspace.package.version` in
   `Cargo.toml`; `release-codenames.txt` is the machine-readable registry.
   Kernel metadata inherits that version and validates the registry at build.
4. Release codenames are separate from the desktop environment (Voryael UI),
   theme (Afterglow), and wallpaper artwork.
5. During release preparation check source constants, build configuration,
   kernel information, Settings, About, terminal output, boot screens,
   README.md, RELEASE_NOTES.md, STATUS.md, relevant wiki pages, GitHub titles,
   and generated distribution filenames.
6. GitHub titles use the official format. Obtain the title with
   `python3 tools/release_metadata.py title`. Artifact names use lowercase
   codenames, e.g. `voryael-v0.7.1-pulsar-x86_64.iso`. Keep semantic-version
   Git tags such as `v0.3.1`; never rename existing tags.
7. ASCII-only framebuffer fonts may display `-` instead of the em dash.
   Preserve the canonical Unicode title in metadata and documentation.
8. Do not rename unrelated files, Rust modules or internal APIs. Preserve all
   existing project instructions. Do not create releases, commit or push
   changes without explicit authorization for that action.

Run `cargo build --workspace --locked`, `cargo test --workspace --locked`,
and metadata checks when integrating release identity changes.

## Sources of truth

Read this file, `DEVELOPMENT_RULES.md`, `STATUS.md`, `ARCHITECTURE.md`,
`INTERFACES.md`, `DECISIONS.md`, `ROADMAP.md`, `RELEASE_NOTES.md`,
`docs/overhaul-progress.md`, `docs/visual-overhaul-progress.md`,
`docs/DESIGN_LANGUAGE.md` and the relevant `docs/wiki/` pages, then check
recent Git history, before changing code.

Treat the working tree, Git history, documentation and current test results as
the evidence. Existing source code does not prove that a feature works.
Release results describe the bytes that were published, not the current working
tree. Never present emulated hardware support as verified physical hardware
support.

## Documentation set

Maintain these files instead of creating duplicates of them:

- `AGENTS.md` — permanent agent instructions.
- `DEVELOPMENT_RULES.md` — development rules and conventions.
- `Cargo.toml` — centralized workspace version.
- `release-codenames.txt` — official codename registry.
- `README.md` — project overview and installation instructions.
- `STATUS.md` — current verified development status.
- `RELEASE_NOTES.md` — release history and changes.
- `ARCHITECTURE.md` — system architecture.
- `INTERFACES.md` — system interfaces and ABI contracts.
- `DECISIONS.md` — technical decisions.
- `ROADMAP.md` — development roadmap.
- `docs/overhaul-progress.md` — modernization progress.
- `docs/visual-overhaul-progress.md` — desktop modernization progress.
- `docs/DESIGN_LANGUAGE.md` — visual identity and design standards.
- `docs/wiki/` — project documentation.
- `LICENSES/` — third-party licenses and notices.

After every significant development task, update the relevant documents with
the actual implementation, test results, limitations and remaining work. Keep
them detailed enough that another agent or a new session can continue without
losing context. Record technical decisions in `DECISIONS.md` and third-party
license notices in `LICENSES/`.

## Repository layout

Preserve the existing directory organization instead of introducing new ones:

- `boot/` — bootloader configuration.
- `kernel/` — custom kernel and architecture-specific code.
- `drivers/` — hardware drivers.
- `filesystem/storage/` — native ext4/JBD2, VFS and external filesystem drivers.
- `gui/voryael-ui/` — graphical environment.
- `installer/` — native graphical installer.
- `userland/` — native applications and SDK.
- `update/` — system update functionality.
- `tools/` — build tools, signing tools and test scripts.
- `docs/` — documentation and verification records.
- `target/` — build artifacts and development test evidence.

All crates remain members of the single Cargo workspace rooted at `Cargo.toml`.

## Development status conventions

Use these markers wherever a status is recorded, and distinguish source-level
implementation, successful compilation, automated test verification, QEMU
verification and physical hardware verification:

- `[DONE]` — implemented and verified.
- `[WIP]` — work in progress.
- `[PARTIAL]` — partially implemented.
- `[TODO]` — planned.
- `[BUG]` — known issue.
- `[BLOCKED]` — blocked by another issue.
- `[UNTESTED]` — implemented but unverified.

Never mark incomplete or placeholder functionality as completed. Never
fabricate successful builds, test results or hardware support.

## Build and verification

Use the existing scripts and verification procedures:

```bash
cargo build --workspace --locked
cargo test --workspace --locked
./build.sh
./test_build.sh
./build_image.sh
./build_uefi_image.sh
./build_iso.sh
./build_iso.sh --live
```

Run the tests relevant to each development task, and use QEMU for operating
system verification whenever appropriate. When modifying the graphical
environment, verify the rendered output rather than relying on compilation
alone. When modifying drivers, document which devices and environments were
actually tested. Preserve verification logs, screenshots, test results and
temporary artifacts in the appropriate `target/` subdirectories.

## Rust and open-source policy

Prioritize native Rust implementations. Before writing complex functionality
from scratch, investigate existing open-source Rust projects in the relevant
area: drivers, networking, Wi-Fi, Bluetooth, graphics, window management,
filesystems, browsers, applications, installers and system utilities.

Before integrating external code:

- Review its license and verify compatibility with Voryael's architecture.
- Review its dependencies and upstream implementation quality.
- Preserve required attribution and add the notices to `LICENSES/`.
- Record the technical decision in `DECISIONS.md`.

Prefer proven implementations when they can be safely adapted, but do not
import whole external projects when only a small component is required, and do
not introduce a Linux dependency into native operating system components.

## Permanent development rules

- Preserve existing working functionality and do not duplicate implementations.
- Do not revert unrelated local changes and do not rewrite working components
  unnecessarily.
- Fix underlying issues rather than hiding errors; avoid temporary placeholders
  presented as final implementations.
- Maintain documentation and preserve official project branding, application
  and component names.
- Do not change versions or codenames without permission.
- Do not create Git commits, push changes or publish GitHub releases without
  permission.
- Do not delete historical ISO files without permission.
- Do not introduce unrelated features during a specific task.
- Maintain compatibility between existing system components and prioritize
  stability, performance and maintainability.
- Clearly communicate incomplete functionality and technical limitations.

## Mandatory ISO storage and build artifacts

Keep new ISOs in the project directory (the repository root) **and** in the
permanent secondary archive. `build_iso.sh` and `build_installer.sh` use
`/mnt/data/Voryael-files/All-iso` by default, and the versioned ISO plus the
latest `voryael.iso` alias are copied there. `VORYAEL_ISO_ARCHIVE_DIR`
overrides the destination; preserve that configuration and do not change the
archive location without explicit permission. Live ISOs are written by
`build_iso.sh --live`; installer ISOs come from `build_installer.sh` (or
`build_iso.sh` without `--live`).

This applies to installer and Live images, development builds and official
releases alike. The secondary directory is a permanent archive and never
replaces the project directory.

Artifact naming uses the authorized version number and its lowercase codename:

- `voryael-v<version>-<codename>-x86_64-installer.iso`
- `voryael-v<version>-<codename>-x86_64-live.iso`
- `voryael-v<version>-<codename>-x86_64-bios.img`
- `voryael-v<version>-<codename>-x86_64-uefi.img`
- `voryael-v<version>-<codename>-SHA256SUMS`

For the current series: `voryael-v0.7.1-pulsar-x86_64-installer.iso`,
`voryael-v0.7.1-pulsar-x86_64-live.iso`.

1. Always maintain a copy of every successfully generated ISO in both
   locations, and create the secondary archive directory if it is missing.
2. Never overwrite or delete published release artifacts. For unpublished
   local development builds of the current version, replace the canonical
   versioned ISO and aliases in place after building a verified staging copy;
   do not accumulate hash-suffixed copies. Remove superseded development ISOs
   only on explicit request.
3. Update the latest `voryael.iso` alias in both directories and keep installer
   and Live images separately identifiable.
4. Verify SHA256 checksums after copying and ensure both copies are identical.
5. If either destination is unavailable, report the error explicitly. Never
   claim successful archival unless both copies exist and have been verified.

After every successful ISO build, report: current version and codename, ISO
type, filename, file size, SHA256 checksum, absolute path in the project
directory, absolute path in the archive directory, and build/verification
status.

## Task reporting

After every completed development task, provide a concise report containing:

- Implemented functionality.
- Modified files.
- Fixed bugs.
- Technical decisions.
- Compilation results.
- Test results.
- QEMU verification results, if performed.
- Known limitations.
- Remaining work.
- Generated artifacts and their absolute paths, if applicable.

Update the existing development documentation so that future sessions can
recover the current project state.

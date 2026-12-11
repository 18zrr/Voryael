# Release identity

Published release: **[Voryael v0.6.0 — Eclipse](https://github.com/18zrr/Voryael/releases/tag/v0.6.0)**.
The previous release is ZenithOS v0.5.0 — Nebula.

The v0.6.0 source is tagged `v0.6.0`; the installer evidence is in the
[Eclipse record](../eclipse-installer.md). Physical AX211 wireless and
native Intel blitter acceptance remain open.

The OS version is `workspace.package.version` in the root `Cargo.toml`.
`kernel/Cargo.toml` inherits it. The official major/minor codename registry is
`release-codenames.txt`; patch releases never select a different codename.
Other crates have independent component versions, not OS release versions.

`kernel/build.rs` validates the version series and generates the kernel's
release labels. An unassigned series fails the build: ask for approval rather
than inventing a codename. The current framebuffer fonts support ASCII, so
screens use a hyphen in place of the canonical title's em dash.

`python3 tools/release_metadata.py title` prints the official GitHub release
title. The `iso`, `bios` and `uefi` fields print canonical artifact filenames:

- `voryael-v0.6.0-eclipse-x86_64.iso`
- `voryael-v0.6.0-eclipse-x86_64-bios.img`
- `voryael-v0.6.0-eclipse-x86_64-uefi.img`

New short aliases are `voryael.iso`, `voryael.img` and `voryael-uefi.img`.
Existing `zenithos-*` releases, short `zenith*` images and Git tags retain
their original names.

`python3 tools/release_metadata.py repository` reports the configured
repository URL. `VORYAEL_REPOSITORY_URL` overrides it without changing Git
remotes; the default is the existing repository from `Cargo.toml`.

Voryael UI is the desktop environment, Afterglow is a theme, and Nightfall is
the 0.3.x release codename. The existing Nightfall landscape is artwork; it
need not be renamed when the OS enters a new series.

Follow the complete policy and integration checklist in
[AGENTS.md](../../AGENTS.md) and
[DEVELOPMENT_RULES.md](../../DEVELOPMENT_RULES.md).
Do not bump versions, create a release, commit, or push without authorization.

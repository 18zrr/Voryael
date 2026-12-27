# Release identity

Current development identity is **Voryael v0.7.1 — Pulsar**.

Published release: **[Voryael v0.7.1 — Pulsar](https://github.com/18zrr/Voryael/releases/tag/v0.7.1)**.
The previous published releases are
[Voryael v0.7.0 — Pulsar](https://github.com/18zrr/Voryael/releases/tag/v0.7.0)
and Voryael v0.6.0 — Eclipse.

The published sources are tagged `v0.7.1`, `v0.7.0` and `v0.6.0`; older
installer evidence is in the [Eclipse record](../eclipse-installer.md).
Physical AX211 wireless and native Intel blitter acceptance remain open.

The OS version is `workspace.package.version` in the root `Cargo.toml`.
`kernel/Cargo.toml` inherits it. The official major/minor codename registry is
`release-codenames.txt`; patch releases never select a different codename.
The installer UI and updater crates also inherit it. Other crates use
independent component versions.

`kernel/build.rs` validates the version series and generates the kernel's
release labels. An unassigned series fails the build: ask for approval rather
than inventing a codename. The current framebuffer fonts support ASCII, so
screens use a hyphen in place of the canonical title's em dash.

`python3 tools/release_metadata.py title` prints the official GitHub release
title. The `iso` field prints the compatibility alias. The installer and
Live images have separate names:

- `voryael-v0.7.1-pulsar-x86_64-installer.iso` (`./build_iso.sh`)
- `voryael-v0.7.1-pulsar-x86_64-live.iso` (`./build_iso.sh --live`)
- `voryael-v0.7.1-pulsar-x86_64.iso` (installer alias)
- `voryael-v0.7.1-pulsar-x86_64-bios.img`
- `voryael-v0.7.1-pulsar-x86_64-uefi.img`

The `voryael.iso` alias follows the last successful ISO build. Use the
explicit `-installer.iso` and `-live.iso` names to select a specific type.
The short disk aliases are `voryael.img` and `voryael-uefi.img`.
Existing `zenithos-*` releases, short `zenith*` images and Git tags retain
their original names.

`python3 tools/release_metadata.py repository` reports the configured
repository URL. `VORYAEL_REPOSITORY_URL` overrides it without changing Git
remotes; the default is the existing repository from `Cargo.toml`.

Voryael UI is the desktop environment, Afterglow is a theme, and Nightfall is
the 0.3.x release codename. Wallpaper names such as Lone Pine and the earlier
Nightfall landscape are independent of release codenames.

Follow the complete policy and integration checklist in
[AGENTS.md](../../AGENTS.md) and
[DEVELOPMENT_RULES.md](../../DEVELOPMENT_RULES.md).
Do not bump versions, create a release, commit, or push without authorization.

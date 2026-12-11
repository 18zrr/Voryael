# Updating an installed Voryael VM

System updates work on a **stopped, explicitly selected 192 MiB installer-created raw image**. A host manager prepares a candidate beside the disk. Packages are managed inside the installed guest. Neither operation updates an installer or Live ISO. The default build has no enrolled repository.

## Trust and provisioning

Use `/usr/bin/python3` with `cryptography` on the signing machine. `keygen` creates an exclusive, mode-0600 PEM file and prints only its public key. Keep the root offline. Use separate delegates for packages and kernels; move only public keys, certificates and signed `.vup` files to clients. For example, in a private host directory, with `sign` pointing to the repository's `tools/sign_update.py`:

```sh
root=$(/usr/bin/python3 "$sign" keygen root.pem)
system=$(/usr/bin/python3 "$sign" keygen system.pem)
packages=$(/usr/bin/python3 "$sign" keygen packages.pem)
expires=$(date -u -d '+30 days' +%s)
/usr/bin/python3 "$sign" delegate root.pem "$system" system 1 "$expires" system.cert
/usr/bin/python3 "$sign" delegate root.pem "$packages" packages 1 "$expires" packages.cert
```

In the repository, build the target with **only** `VORYAEL_UPDATE_ROOT` set to the authenticated 64-digit public root. An optional `VORYAEL_PACKAGE_URL` supplies a specific `https://…/update.vup` address to the Settings repository button; it requires a pinned root. There is no discovery or trust-on-first-download. To produce a system bundle, set `work` to your private host directory and `root` to the public key above:

```sh
VORYAEL_UPDATE_ROOT="$root" make -C kernel image-limine \
    "LIMINE_IMAGE=$work/system.bin" 'CARGO_BUILD_FLAGS=--locked --features installed-system'
python3 tools/account_notices.py "$work/accounts.zip"
/usr/bin/python3 tools/sign_update.py sign "$work/system.pem" "$work/system.cert" \
    "$work/system.bin" "$work/system.vup" 1 "$expires" "Installed updater and package store" \
    --notices "$work/accounts.zip"
```

Choose a **strictly increasing sequence per role**; it is a build number independent of the OS version. Rotate a delegate by issuing its replacement at a higher epoch and publishing a newer sequence under it. Once that bundle commits, an older epoch cannot advance the channel. The root is fixed out of band: this format does not implement TUF root rollover, thresholds or immediate revocation before a client has seen newer metadata. Verification needs trustworthy UTC. A restored VM **and** restored host state have no hardware replay counter.

## System install, confirmation and recovery

```sh
python3 tools/system_update.py "$disk" enroll "$root"
python3 tools/system_update.py "$disk" stage "$work/system.vup"
python3 tools/system_update.py "$disk" status
python3 tools/system_update.py "$disk" review
```

Enroll with `--firmware uefi` for an OVMF VM (defaults to BIOS). A UEFI trial uses the host's read-only OVMF code and a private copy of its variable template.

`stage` also takes an explicit HTTPS URL, validates the peer and hostname using the host trust store, refuses redirects, counts bytes and verifies the signed content. It checks the existing GPT and account marker, copies the image, edits only a bounded copy of its ESP, and reads back the new `system.bin` and `accounts.zip`. Both private profiles, the account sector, bootloader, firmware and bundled Servo stay on the copy. Keep the owner-only `<disk>.updates/` directory with the disk.

`review` boots another disposable copy with the signed release on read-only virtual USB. Log in as the first account. **Settings → Updater → Verify release** checks the release again in the guest and shows its sequence, verified byte count and changelog. **Approve boot** publishes the pre-reviewed candidate; **Cancel trial** or closing the VM discards the pending update. Files edited in the review VM are disposable. Alternatively, `trial` checks for installed login in a snapshot and `confirm` is the separate host-operator decision. This headless check does not exercise every application. `cancel` is available before publication. A changed base or candidate, an expired release, or an unsuccessful trial prevents promotion.

`status` includes the previous system-payload SHA-256. To recover, run `rollback DIGEST`, then `trial` and `confirm`. This re-stages **only the previous kernel and notices onto a copy of the current data disk**. The highest accepted sequence/epoch stays in place. The pending record and atomic image replacement permit restart after interruption. The current implementation is a QEMU/regular-file workflow; it does not switch physical-disk boot slots from a running guest.

## Packages

A package set is a signed catalog and desired state. The first commit installs its members. An example signing manifest in `$work/set.json`:

```json
[
  {"name":"manual","version":1,"files":{"notes":"notes.txt"}},
  {"name":"guide","version":2,"requires":{"manual":1},"files":{}}
]
```

```sh
/usr/bin/python3 tools/sign_update.py sign "$work/packages.pem" "$work/packages.cert" \
    "$work/set.json" "$work/update.vup" 1 "$expires" "Add manual and guide"
python3 tools/package_media.py "$root" "$work/update.vup" "$work/packages.img"
```

The media tool also accepts an explicit HTTPS URL instead of a local path. It verifies the certificate, signatures, size, hash and expiration before creating the output image. Optional `--sequence` and `--epoch` set minimums on the transport machine; the guest always enforces its own committed floor.

Attach `packages.img` as read-only xHCI USB storage. In **Settings → Updater**, select **USB bundle**, inspect the changelog and byte counts, then **Apply staged set** or **Cancel**. For wired delivery, download `update.vup` using the native Browser's Download control over HTTPS, then select **Downloads bundle**. The **Repository (HTTPS)** button opens an explicitly provisioned address. **Profile bundle** checks `/update.vup` in the current account. Optional **Login checks** inspect that profile file for availability only; they do not install or contact a server. An ordinary local file from any transport still needs both signatures.

| Guest terminal | Effect |
|---|---|
| `pkg status`, `pkg history` | Active set and two on-disk commit receipts. |
| `pkg check`, `pkg usb`, `pkg downloads` | Verify and stage from the selected input. `pkg check /Downloads/1-update.vup` selects a collision-renamed download. |
| `pkg list`, `pkg available` | Installed members or all members of the committed catalog. |
| `pkg remove guide`, `pkg install guide` | Stage a change in the current catalog. Removal cannot break a dependency. Install required members first. |
| `pkg commit`, `pkg cancel` | Publish the verified selection, or discard the pending operation. |
| `cat /packages/manual/notes`, `pkg read manual/notes` | Read an installed, package-owned regular file. The latter prints a bounded text preview. |

Only the first account may change the shared store. The read-only `/packages` mount never overlays a pre-existing profile entry of the same name. The terminal reader is also available in that case. Newer sets update files and remove absent names; local deselections carry forward by package name. There are no package hooks, symlinks, device nodes or arbitrary destination paths. A static foreground ELF in an enabled package can be launched explicitly with `run /packages/NAME/FILE`; installing it does not execute it. A private profile directory named `packages` does not qualify as a signed executable source.

`pkg system` lists the nine system packages supplied with the installed kernel.
`pkg remove system:photos` or `pkg install system:photos`, followed by
`pkg commit`, changes launch availability for both accounts. `pkg cancel`
discards the pending change. The trusted kernel already contains these
bytes; enabling them does not require an external repository root. Downloaded
packages still require delegation/signature verification. Bytes 92–95 of the
existing checksummed receipts store a little-endian disabled-system-app mask
(previously zero). Staging a signed catalog preserves this mask. File removal
from the external package view and removal of a launchable system package
are tested separately. The installed kernel and its notices travel together
through the existing host-managed system update/rollback path.

## On-disk and wire formats

* All integers are little-endian. `VORYKEY1` signs a role byte (`1` system, `2` packages), `u64` epoch and exclusive UTC expiry, and 32-byte delegate key. The 64-byte Ed25519 root signature follows. The delegate signs the entire certificate plus `VORYX641`, ABI byte `1`, `u64` sequence and expiry, `u32` length, SHA-256, and length-prefixed changelog. Then come the 64-byte signature and exactly the declared payload. The earlier expiry governs. See `update/src/lib.rs`.
* System bundles are at most 8 MiB. `VORYIMG1`, kernel length and x86_64 ELF bytes precede the notice ZIP (copied as a file, never extracted). Package bundles are at most 480 KiB, with up to 32 packages, byte-counted regular basenames, `u32` versions/lengths and explicit dependencies/conflicts.
* Inside the existing account GPT partition, LBA 2048 remains exclusively the account record. Package banks are 2050–3009 and 3010–3969; alternating 512-byte receipts are at 2049 and 3970. A receipt records bank, sequence, epoch, length, digest, commit time, transaction number and selection. A staged write affects only the inactive bank. The new receipt is written after flush and readback. Boot chooses the highest intact `(sequence, transaction)`; corruption of its payload fails closed. Cancelling or rebooting before commit leaves the old view active.
* LBA 4029 records the system's accepted floor, active sequence, root and changelog. LBA 4030 is the per-trial decision ticket **only on the disposable review copy**. All three record types include a SHA-256 checksum for damage detection, not a local-disk authentication key. Old images migrate only when the unused account extension is zero; unknown contents are refused.

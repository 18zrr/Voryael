# Getting Started

The local Pulsar ext4 installer accepts a **blank 192 MiB–50 GiB disk**.
Use **Install Voryael**, choose regional settings, review the automatic
Ethernet connection or continue offline, then select the target and choose one or two profile volumes. Type
`ERASE` at final review. Remove the ISO. First boot creates local accounts,
names the machine and saves personalization before opening the desktop.
See [current instructions](../../README.md#install-voryael) and the [installer, recovery
and migration guide](../filesystem-overhaul-progress.md#installer-and-recovery-guide).
The published downloads below predate that storage work.

## Boot the published version

Download the **installer ISO** from [Voryael v0.6.0 — Eclipse](https://github.com/18zrr/Voryael/releases/tag/v0.6.0).
The separately named **Live ISO** in the same release includes Browser and
needs no host browser. From the download directory:

```bash
qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -boot d -cdrom voryael-v0.6.0-eclipse-x86_64-installer.iso
qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -boot d -cdrom voryael-v0.6.0-eclipse-x86_64-live.iso
```

The installer image installs to a blank 192 MiB ATA disk and reboots into the
installed system; the Live image opens the desktop directly. In the Live
image, open **Start → Browser** or type `keybinds` in Terminal. The separate
BIOS and UEFI disk images boot the installed desktop; neither bundles Browser.
For a source build, check out `v0.6.0` and install the
[Browser build dependencies](../browser-port.md#build-and-verify).

## Prerequisites

- Rust toolchain with `cargo` and `rustc` (edition 2021).
- QEMU with x86_64 emulation (`qemu-system-x86_64`).
- GNU `as` and `ld` for the assembly boot entry points.
- Limine installed (`limine --print-datadir` must work) for boot images.
- `mkfs.ext4` and `debugfs` for the ext4 test partition (used by the image scripts).
- `mkntfs` and `ntfscp` for the NTFS fixture in the BIOS and UEFI disk images.
- `pycdlib` for the ISO: `python3 -m pip install pycdlib`.

The `x86_64-unknown-none` Rust target is optional. When it is not installed,
the build scripts verify sources on the host target and say so.

## Build and test

```bash
cargo build --workspace
cargo test --workspace
```

The locked workspace suite passed **61 tests** for v0.6.0.

## Build the applications

```bash
./build.sh
```

## Boot options

| Method | Command |
|---|---|
| QEMU PVH direct load (text only) | `cd kernel && make qemu` |
| BIOS disk image | `./build_image.sh` then `qemu-system-x86_64 -drive format=raw,file=voryael.img -serial stdio` |
| UEFI disk image | `./build_uefi_image.sh` then the OVMF command printed by the script (use `-m 512M`) |
| Bootable ISO | `./build_iso.sh` then `qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -cdrom voryael.iso -boot d -serial stdio` |

The branch's default ISO opens the installer. To boot its installed desktop,
follow the [blank target example](../../README.md#install-voryael) and
remove the ISO after installation. The developer BIOS/UEFI images and
separately built `--live` ISO bring up the graphical desktop.

Use Tab or arrows to move focus, Enter to activate and Esc to go back.
**Language & keyboard** includes a typing test. **Power & tools** includes
read-only disk inspection. Use `-nic user,model=virtio-net-pci` for automatic
Ethernet. **Disconnect and continue offline** disables both transports.
See [experimental Wi-Fi and optional profile transfer](../wifi.md).
Click **Select disk** or press Enter. Disk errors appear on the same screen;
choose **Rescan** to retry. Choose the account count when planning the disk.
First-run passwords require 4–16 printable ASCII characters.
If the length or confirmation is wrong, enter the password again.
After readback verification succeeds, remove the ISO and press Enter to
restart. In the installed desktop use `lock` to suspend the session or
`logout` to return to login with a clean session.

For installer-only USB preferences, create a **new file** with
`python3 tools/make_installer_prefs.py prefs.img`. Attach it to the installer
VM with `-device qemu-xhci,id=x -drive if=none,id=p,file=prefs.img,format=raw
-device usb-storage,bus=x.0,drive=p`. Use **Power & tools** to save or load using
the printed ID. No password, username or desktop files are saved to it.

The Live ISO supports both SeaBIOS and OVMF. QEMU's direct PVH/multiboot
load provides no linear framebuffer, so it stays text-only.

QEMU's default PS/2 mouse works out of the box. Add `-usb -device usb-mouse` to
any QEMU command to attach a USB HID mouse as well; the serial log then reports
`[usb] HID mouse ready ep=0x81 packet=4 interval=10 addr=1`.

UEFI was verified with 512 MiB of guest RAM. With 128 MiB the Limine loader
reports `High memory allocator: Out of memory` before the kernel starts:

```bash
cp /usr/share/edk2/x64/OVMF_VARS.4m.fd /tmp/voryael-vars.fd
qemu-system-x86_64 -m 512M \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd \
  -drive if=pflash,format=raw,file=/tmp/voryael-vars.fd \
  -drive format=raw,file=voryael-uefi.img -serial stdio
```

## What you should see

The verbose boot log goes to COM1 serial only. On screen, Voryael shows a
brief splash and then a Windows 11-inspired desktop: a blue gradient wallpaper,
a centred [dock](../desktop_manual.md#dock) with Launchpad and pinned apps, and the Terminal window
active. The serial log confirms the compositor with a line like:

```
[wm] compositor 1024x768, mouse=1
```

The terminal shows:

```
voryael> keybinds
```

At the `voryael> ` prompt, type `help` for the command list. Commands read real
data from implemented subsystems:

- `sysinfo` — boot mode, display resolution, memory, MAC and link status
- `pci` — PCI devices found by configuration-space enumeration
- `mem` — usable memory and region count from the Limine memory map
- `net` — MAC, link status, IP and gateway
- `gpu` — detected NVIDIA GPU (detection/probing only, no driver)
- `acpi` — ACPI RSDP pointer
- `history` — recently entered commands
- `version`, `about`, `echo <text>`, `uptime`, `clear`, `flip`

Backspace edits the line; Up/Down recall history; Enter runs the command.
The terminal only receives typing while its window is focused.

## Desktop controls

| Action | Input |
|---|---|
| Move the pointer | PS/2 mouse, or USB HID mouse with `-usb -device usb-mouse` |
| Focus / raise a window | Click it |
| Move a window | Drag its title bar |
| Resize a window | Drag the bottom-right grip |
| Minimise / maximise / restore / close | Window title-bar buttons |
| Restore a minimised app | Click its dock icon or select a grouped window |
| Configure the dock | Settings → Dock or Super+Space, type `dock`, Enter |
| Navigate dock apps | F6, arrows, Enter; Space opens actions |
| Open Launchpad | Click the Voryael mark, tap **Super**, or press **Shift+F1** |
| Search Launchpad | Type while it is open |
| Pin or unpin an app | Right-click a Launchpad tile or select it and press **Insert** |
| Reorder pins | Drag an icon in the dock or use **Ctrl+arrows** after **F6** |
| Choose a menu entry | Arrow keys, or click a tile |
| Launch | **Enter**, or click the tile |
| Close Launchpad | **Esc**, or click outside the panel |
| Change accent colour | Settings window → accent swatch |
| Cycle display orientation | **F12** |

In Eclipse the installer runs directly from the installation ISO. **Disks**
on the installed desktop is read-only. See the [installer guide](../eclipse-installer.md).

Full boot diagnostics remain available on serial (`-serial stdio`).

## VM display orientation

If the desktop appears rotated or mirrored, press **F12** in the VM. The first
press applies a 180° rotation; further presses cycle through the orientations.
For a permanent setting, rebuild with `VORYAEL_FB_FLIP=xy ./build_iso.sh`.

See [Troubleshooting](Troubleshooting.md) for more.

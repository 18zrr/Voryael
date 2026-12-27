# Display settings

## Resolution from Settings

Open **Settings → Display** on the desktop. The card provides:

- presets for **720p (1280×720)**, **1080p (1920×1080)**,
  **1440p (2560×1440)** and **4K (3840×2160)**;
- a **Custom** field: click it, type `WIDTHxHEIGHT`, then press Enter or Apply.

Mode changes happen live. The desktop, wallpaper, windows and dock are
recomposited at the new size without rebooting.

### QEMU and VirtualBox

Live switching uses the **Bochs VBE dispi interface** at I/O ports
`0x1CE`/`0x1CF`:

- QEMU standard VGA: PCI `1234:1111`;
- VirtualBox VBE: PCI `80EE:BEEF`.

The backend is detected at boot and shown on the Settings card as
`Bochs VBE`. The adapter's video-memory size is checked before switching, the
requested mode is read back, and the previous mode is restored if the adapter
rejects it. Unsupported requests show a message in the card instead of leaving
the display in a broken state.

Custom modes must be 640×480 or larger, no larger than 3840×2160, no more
than 8,294,400 pixels total, with a width divisible by 8 and an even height.
The last two rules come from the Bochs interface; native GPU drivers round
modes such as 1366×768, which this kernel does not do.

For 4K in QEMU, provide enough virtual video memory:

```sh
qemu-system-x86_64 -m 1024 -cpu max -vga std -global VGA.vgamem_mb=64 \
  -cdrom voryael-v0.7.1-pulsar-x86_64-live.iso -boot d
```

The compositor sizes three surfaces for the active viewport, keeping
enough capacity to return to the firmware mode. Before changing hardware
mode it checks that all three surfaces fit. A failed allocation leaves
the previous desktop usable. At 4K the three surfaces total about 95 MiB.
Higher resolutions increase CPU rendering cost. The optional firmware/VirtIO desktop has [per-output integer scale
controls](../../INTERFACES.md#graphics-controls) in the terminal.

### Physical PCs

A physical PC uses the framebuffer supplied by Limine at boot. **Live mode
switching is not implemented there** because it requires a native GPU display
driver, EDID/mode validation and display-link programming. The Settings card
reports `Firmware only`, and attempting a preset returns an error rather than
pretending to switch.

The Live ISO offers four startup modes:

| Entry | Requested framebuffer mode |
| --- | --- |
| Voryael | 1920×1080 (Full HD), or your configured custom default |
| Safe graphics | 800×600 |
| Text recovery console | 1024×768 |
| [Live with persistence](Filesystems.md#live-profiles) | 1920×1080 |

BIOS VBE or UEFI GOP must expose the requested mode; Limine may use a fallback
when it is unavailable. Settings always shows the actual framebuffer
dimensions. On supported adapters, the normal desktop restores a resolution
previously saved to a persistent profile. Ordinary Live and Try sessions
lose display changes on reboot.

For a custom boot default, run on the build host:

```sh
python3 tools/configure_display.py 1920x1080
./build_iso.sh --live
```

Use `./build_image.sh` or `./build_uefi_image.sh` instead if distributing a
disk image. These scripts recreate their output images. The tool changes only
the normal entry and preserves the safe graphics and text recovery entries.

### Shell fallback

The text shell exposes the same backend for recovery and verification:

```text
display              current size and backend
display 1920x1080    switch mode
```

## Monitor refresh rate

**Settings → Display → Preferred rate** shows the
monitor's preferred refresh in whole Hz (for example, `60 Hz`). The guest
reads the preferred progressive timing from the display identification data
(EDID) supplied at boot. When it is missing or unsupported, the field says
`Not reported`. This describes the monitor's preference, not a measurement
of the active mode.

**Monitor-Hz switching is not implemented.** Bochs VBE has
no refresh-rate register: QEMU's virtual display has no host-refresh
programming, and a physical panel's timing is owned by its GPU driver.

The compositor uses a 100 Hz timer to schedule at most 30 frames/s in Economy
and 60 in other presets. These are software limits, independent of the
monitor's refresh rate. They do not provide vertical synchronisation.

Changing physical refresh requires GPU-specific display drivers, EDID mode
validation and display-link programming. NVIDIA support currently
detects/probes the device only. No release should claim native NVIDIA/AMD/Intel
mode setting or arbitrary monitor-Hz support.

## Verified

QEMU standard VGA with BIOS/ISO boot verified live switching to 1280×720,
1920×1080, 2560×1440, 3840×2160 and custom 1600×900, including the Settings
preset buttons and custom field. 4K used `-global VGA.vgamem_mb=64`.
VirtualBox, VMware and physical hardware were not available for verification.

# Troubleshooting

## The desktop is rotated or mirrored

Symptom: the taskbar appears at the top, icons/colours are reversed, or text
reads backwards. This is a framebuffer orientation difference in the VM, not a
text rendering bug.

Fix: **press F12 once** in the VM. The first press applies a 180° rotation;
further presses cycle through mirror-X, flip-Y, and normal, printing the active
mode each time. For a permanent setting, rebuild with
`VORYAEL_FB_FLIP=xy ./build_iso.sh`. See [Graphics](Graphics.md).

## The mouse does not move the cursor

- PS/2 works by default. For USB input, add `-usb -device usb-mouse` to the QEMU
  command; `-device usb-mouse` without `-usb` fails with
  `No 'usb-bus' bus found`.
- Check the serial log for `[usb] HID mouse ready ep=0x81`. A boot with no USB
  controller logs `[usb] controllers found: 0x0`. `[wm] compositor ... mouse=0`
  means no pointing device initialised.
- USB support is UHCI only; EHCI/xHCI controllers, USB keyboards, hubs, hotplug
  and multiple HID devices are not supported.
- In QEMU, make sure the display is shown (drop `-display none`); a headless VM
  still runs the desktop but you cannot interact with it.
- If the pointer moves but clicks miss, remember the compositor runs at
  1024×768; a scaled or rotated display changes where you must click. See
  [Graphics](Graphics.md).

## No graphical desktop (text shell only)

The graphical desktop needs a Limine-provided linear framebuffer. It appears on
the BIOS disk image, the UEFI disk image and the ISO. QEMU's direct PVH load
(`make qemu`) has no framebuffer and intentionally stays text-only.

## Text does not appear on screen

Serial output works but the framebuffer is blank. Check that the bootloader
supplied a linear framebuffer tag; the on-screen console initialises only when
one is present. Output is always mirrored to COM1 serial, so a kernel booted with
`-serial stdio` can be diagnosed even without graphics.

## ISO will not boot

- Confirm `./build_iso.sh` completed and `voryael.iso` exists.
- The v0.5.0 Live ISO is intentionally padded to 128 MiB; removing the padding
  can make SeaBIOS/QEMU fail to read it. Use the provided script.
- Boot with `-cdrom voryael.iso -boot d`. If ATAPI is slow, give the VM more time
  before expecting the shell prompt.
- The disk images (`voryael.img`, `voryael-uefi.img`) are the primary tested
  targets if ISO booting is unreliable in a particular VM.

## Limine tools not found

`build_image.sh` and `build_iso.sh` need a Limine installation. Verify with
`limine --print-datadir`. If Limine is missing, install it or point the scripts
at an installed datadir.

## `pycdlib` missing

`build_iso.sh` fails at ISO creation. Install with:

```bash
python3 -m pip install pycdlib
```

## Build fails about the bare-metal target

If a build reports a missing `x86_64-unknown-none` target, note that `rustup` is
not installed here. The scripts fall back to verifying sources on the host
target and say so; images are built from the host static library. This does not
prevent the standard local build and boot flow.

## Networking does not complete

e1000 transmit works and ARP/DHCP/UDP/TCP frames are constructed and sent, but
the receive path has never received a packet in QEMU. End-to-end networking is
unproven — see [Drivers](Drivers.md).

## A USB device is not detected

UHCI supports HID keyboard and mouse input and root-port hotplug.
EHCI/xHCI controllers and hubs are not supported. Attach a mouse
with `-usb -device usb-mouse` and look for the `[usb] HID mouse ready` line in
the serial log. See [Drivers](Drivers.md).

## UEFI boot stops in the Limine loader

With too little guest RAM, the Limine loader prints
`High memory allocator: Out of memory` before the kernel runs. UEFI was verified
with **512 MiB**; start QEMU with `-m 512M`. See
[Getting Started](Getting-Started.md).

See also [Status](Status.md) for the verified feature baseline.

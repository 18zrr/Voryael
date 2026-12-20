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
- For xHCI, try `-device qemu-xhci,id=x -device usb-mouse,bus=x.0` and
  look for `[xhci] boot mouse ready`. Check `devices` for report counts.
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

Use `-serial stdio` to see the COM1 boot log. A Limine framebuffer boot
uses Terminal or the recovery renderer; the VGA text buffer will not
mirror that output. Without a usable framebuffer the kernel selects VGA
text at startup. Try `echo visible` and `cat` on a known short text file.
Both should display text on the active console. The scheduler heartbeat
and raw trace records are serial-only.

## Kernel panic or stalled desktop

If the shell responds, run `kstats` and save the COM1 output. Check
`stalls`, the per-CPU counts and the last numeric events. A stall counts
a missing heartbeat for 500 ticks; it does not identify which subsystem
caused the delay. `devices` shows the controller and DMA state.

For `KERNEL PANIC`, keep the full line, especially `build=`, `at=` or
`rip=`, and `trace=`. Match the build ID with `readelf -n` on the exact
kernel ELF. Installer, installed and Live kernels differ even at the
same version. `at=` line numbers are hexadecimal. Use
`addr2line -C -f -e KERNEL_ELF ADDRESS` for kernel code addresses.
Release binaries may resolve only the function. An empty trace is
possible: the walker stops at the current stack page or an invalid
frame. See [build IDs](../overhaul-progress.md#kernel-continuation)
and the [optional VM journal](../../INTERFACES.md#crash-journal).

## ISO will not boot

- Confirm `./build_iso.sh` completed and `voryael.iso` exists.
- The v0.5.0 Live ISO is intentionally padded to 128 MiB; removing the padding
  can make SeaBIOS/QEMU fail to read it. Use the provided script.
- On SeaBIOS, try `-cdrom voryael.iso -boot d`. On KVM/OVMF, emulated
  ATAPI sometimes took over 120 seconds before kernel entry. If the
  Voryael banner never appears, replace the optical arguments with
  `-device virtio-scsi-pci,id=scsi -drive file=voryael.iso,media=cdrom,if=none,id=optical,format=raw,readonly=on -device scsi-cd,drive=optical,bus=scsi.0,bootindex=1`.
  This uses the firmware's CD driver. Keep the installation target on a
  [supported native controller](Drivers.md).
- For a slow **disk-only** OVMF boot, check serial output. If it stops at
  `BdsDxe: starting Boot...` or Limine is still loading the executable,
  compare the same disk using `-accel tcg,thread=multi -cpu max` in place
  of `-accel kvm -cpu host`. Keep the selected disk controller and boot
  order. See [the ATA probes](../filesystem-overhaul-progress.md#supplementary-kernel-disk-probes)
  for timings. The development disk images use a different data layout
  from the installed ext4 system.
- If OVMF reports `Not Found` for an installed NVMe disk, or Limine
  reports it cannot open `boot():/system.bin`, check the GPT and FAT32
  ESP before reinstalling. The ESP is GPT 5, and its offset depends on
  disk capacity. In the [NVMe firmware investigation](../filesystem-overhaul-progress.md#nvme-firmware-investigation),
  a byte-verified disk reached first run with the same OVMF variables
  under multi-thread TCG. Keep the NVMe controller at its original PCI
  address and the same namespace when changing accelerators.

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

Install `x86_64-unknown-none` for the **same Rust version** as the compiler
or supply a matching local sysroot using the [Cargo target configuration](Build-System.md#cargo-workspace).
The image scripts link a `no_std` static library built with the host
toolchain. A successful image build alone does not verify the separate
freestanding target builds.

## Networking does not complete

In Pulsar, attach `-nic user,model=virtio-net-pci`, `e1000` or `e1000e`.
Use `net list` in the system console (**Super+Enter**). Check carrier, a lease and the
default route, then try `ping 10.0.2.2` on QEMU's default NAT network.
Test `nslookup example.com` and check `date` before `https example.com`.
VMXNET3 has no driver. VMs using the host's wireless uplink normally see
Ethernet. See [network troubleshooting](../wifi.md#troubleshooting).

## A USB device is not detected

UHCI supports HID keyboard and mouse input and root-port hotplug.
For USB storage, use xHCI bulk-only media, LUN zero. EHCI and UAS are
unsupported. Check the guest serial log for enumeration or transfer
timeouts. See [Drivers](Drivers.md).

## UEFI boot stops in the Limine loader

With too little guest RAM, the Limine loader prints
`High memory allocator: Out of memory` before the kernel runs. UEFI was verified
with **512 MiB**; start QEMU with `-m 512M`. See
[Getting Started](Getting-Started.md).

See also [Status](Status.md) for the verified feature baseline.

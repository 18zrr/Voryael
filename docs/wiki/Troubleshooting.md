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

- Verify the [named installer or Live image](Release-Identity.md) with
  `sha256sum -c voryael-v0.7.1-pulsar-SHA256SUMS` when both are present.
  `voryael.iso` follows the last build and can refer to either image.
- Keep the ISO padding; removing it can make SeaBIOS/QEMU fail to read
  the disc. Use the provided scripts.
- On SeaBIOS, try `-cdrom voryael-v0.7.1-pulsar-x86_64-installer.iso -boot d`.
  On KVM/OVMF, emulated
  ATAPI sometimes took over 120 seconds before kernel entry. If the
  Voryael banner never appears, replace the optical arguments with
  `-device virtio-scsi-pci,id=scsi -drive file=voryael-v0.7.1-pulsar-x86_64-installer.iso,media=cdrom,if=none,id=optical,format=raw,readonly=on -device scsi-cd,drive=optical,bus=scsi.0,bootindex=1`.
  This uses the firmware's CD driver. Keep the installation target on a
  [supported native controller](Drivers.md).
- For a slow **disk-only** OVMF boot, check serial output. If it stops at
  `BdsDxe: starting Boot...` or Limine is still loading the executable,
  compare the same disk using `-accel tcg,thread=multi -cpu max` in place
  of `-accel kvm -cpu host`. Keep the selected disk controller and boot
  order. The [current disk-only tests](../filesystem-overhaul-progress.md#disk-only-firmware-timings)
  reached the ATA login after 43–44 seconds on both accelerators. Most
  of that time elapsed before the kernel banner. The development disk
  images in the [earlier ATA probes](../filesystem-overhaul-progress.md#supplementary-kernel-disk-probes)
  use a different data layout from the installed ext4 system.
- If OVMF reports `Not Found` for an installed NVMe disk, or Limine
  reports it cannot open `boot():/system.bin`, check the GPT and FAT32
  ESP before reinstalling. The ESP is GPT 5, and its offset depends on
  disk capacity. In the [NVMe firmware investigation](../filesystem-overhaul-progress.md#nvme-firmware-investigation),
  a byte-verified disk reached first run with the same OVMF variables
  under multi-thread TCG. Keep the NVMe controller at its original PCI
  address and the same namespace when changing accelerators.

### Cold OVMF diagnostics

On the development host, QEMU 11.2.0 sometimes paused before OVMF
started the loader. A standalone EFI program reproduced the discovery
error on a GPT disk without Voryael. The host sometimes stopped watching
a pending notification. A private QEMU build with the proposed event
monitor fix passed 24/24 boots; the matching stock build passed 22/24.
The installed emulator was left unchanged. See the [host tests and
firmware timings](../overhaul-progress.md#separating-firmware-delays-from-kernel-startup).
Preserve the failed disk and serial output. A failed discovery alone
does not establish that the account filesystem needs repair.

For a slow BIOS restart, also try a single guest with no other test
VMs running. In a separate six-guest experiment, reads continued while
the initial kernel banner missed its deadline. Record the last serial
line, the boot device, the accelerator and any failed block reads.

For a **stopped, disposable test image** created by the installer tests,
run the following from the repository root on a Linux KVM test host.
Use a new output directory each time. This example expects enrollment
to have completed. Add `--first-run` for the setup prompt. Use `--ata`
or `--ahci` for disks installed on those routes.

```sh
python3 tools/test_ovmf_boot.py target/ovmf-cold --kvm --nvme target/test-install/blank.img --trials 4
```

The test uses the project's QEMU test dependencies, `mtools` and
`OVMF_CODE.4m.fd` / `OVMF_VARS.4m.fd` under `/usr/share/edk2/x64`
or `--firmware DIR`. Each boot gets a fresh variable store and temporary
overlay. Compare `before-monitor.log`, `result.json` and the initial
`trace_bytes` of `trace`. `after_monitor` is a later block-statistics
query. Connecting QMP can itself change a stalled boot. The test returns
failure if any boot misses its target.

For an optional paired comparison, build the launcher with the host's
libseccomp development files:

```sh
cc -O2 tools/ovmf_poll_control.c -lseccomp -o target/ovmf-poll
python3 tools/test_ovmf_boot.py target/ovmf-pairs --kvm --nvme target/test-install/blank.img --trials 4 --control target/ovmf-poll
```

The launcher makes `io_uring_setup` return `ENOSYS` for the control
process and its descendants. Check the recorded `rings` and `epoll`
samples to confirm the backends actually differed. The comparison is
diagnostic; keep both sets of results.

## Setup spends a long time checking every sector

`ERASE` checks the entire disk before writing, even when the host allocated
almost no storage to a sparse virtual disk. The time shown is for the current
step. On a new disposable disk you created and know to be blank, you can
cancel during this initial check and start again with `FRESH`. It skips
unused profile space and can miss data that will be lost. Never use it
to bypass a warning about existing data.

After copying starts, use the same ISO, device, profile sizes and
confirmation word for a retry. If the controller is offline, preserve
the image and check the underlying storage before restarting. An interrupted
format cannot be retried in place. See the [recovery guide](../filesystem-overhaul-progress.md#installer-and-recovery-guide).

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

## Live changes disappeared after reboot

Ordinary Live, text recovery and Try sessions use RAM. For a persistent
Live session, select **Live with persistence** with one [prepared USB
disk](Filesystems.md#live-profiles) attached. Before saving, check for
`USB (persistent)` under **Settings → Storage**. If the page says
`RAM (temporary)`, keep the session running until you have copied any
important data out. A missing, ambiguous or unusable USB profile cannot
be enabled in the current session.

## A file copy was interrupted

Keep the original. Check the destination directory for a private
`.copy-*.part`. An incomplete file can remain there after journal replay.
Verify the source and available space before retrying. If `fscheck /`
fails, stop the guest and preserve the original disk. For a stopped
installed VM, follow [offline repair](../filesystem-overhaul-progress.md#offline-repair).

## UEFI boot stops in the Limine loader

With too little guest RAM, the Limine loader prints
`High memory allocator: Out of memory` before the kernel runs. The developer
disk booted with **512 MiB**. For installation, use at least **1 GiB**. See
[Getting Started](Getting-Started.md).

See also [Status](Status.md) for the verified feature baseline.

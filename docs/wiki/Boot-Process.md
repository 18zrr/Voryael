# Boot Process

Voryael supports PVH direct load, disk images for BIOS and UEFI, and a
dual-firmware Live ISO. See the [rebrand test record](../overhaul-progress.md).

The [Pulsar development installer ISO](../filesystem-overhaul-progress.md#pulsar-kernel-media)
uses Limine, BIOS boot and the FAT32 ESP. Setup moves GPT 5 (ESP) and
GPT 6 (ext4 root) together to make room for the profiles on larger disks.
The development installer supports 192 MiB through 2 TiB. The [blank
check choice](../filesystem-overhaul-progress.md#installer-and-recovery-guide)
is bound to the interrupted-copy receipt. Only successful system and profile
readback permits publication of the first-run locator.
The installed kernel checks both GPT copies against the selected disk capacity,
opens the UUID-selected GPT 6 root, verifies `/etc/accounts` and authenticates
before opening the selected profile by GPT slot and expected filesystem
UUID. A verified `VINITEXT`/`VOOBE001` pair opens first-run setup instead
of login. Enrollment publishes `VROOTEXT`/`VACCEXT4` before the owner's
desktop opens. Missing or invalid records never request new credentials.
The desktop sees that profile at `/`. Live starts with an ext4 profile in
RAM unless the operator chooses [USB persistence](Filesystems.md#live-profiles)
or explicitly supplies a developer fixture.

On the [tested development images](../visual-overhaul-progress.md#pulsar-kernel-media-checks),
normal Live and Installer **Try Voryael** start the desktop with Terminal
closed. Press **Super+Enter** to open it. Safe graphics keeps the firmware
display and declines `gpu on`. Text recovery starts at the framebuffer
console. Safe and text entries skip AP initialization even if the virtual
machine exposes several CPUs. A normal boot can also fall back to the
console if the initial compositor allocation fails.

## 1. QEMU PVH direct load

- `kernel/src/arch/x86_64/startup.s` contains a Xen PVH ELF note
  (`XEN_ELFNOTE_PHYS32_ENTRY`).
- QEMU loads the ELF at its linked address and enters in 32-bit protected mode.
- The trampoline sets up a GDT, enables PAE/SSEFXSR/long mode, installs identity
  page tables, switches to a 512 KiB stack reserved in the ELF's BSS and
  calls Rust `kernel_main`. A one-page fault probe at virtual 4 GiB uses a
  separate directory above the low identity map. Both the stack and probe
  backing move with the linked image.
- Direct PVH uses the 80×25 VGA text buffer. The check reads `kstats`
  from the guest's text cells as well as serial. On graphical boots
  the kernel sends visible output to Terminal or the recovery renderer
  and skips the VGA text buffer. COM1 carries the full boot log.

Run with `make -C kernel qemu` (512 MiB) or use the automated `--pvh`
[kernel check](Build-System.md#kernel-checkpoints).

## 2. Limine BIOS disk image

`build_image.sh` creates `voryael.img`:

- MBR disk with a FAT16 partition containing `limine-bios.sys`, `limine.conf`,
  and the native Limine kernel.
- `limine bios-install` writes the BIOS stages into the MBR.

## 3. Limine UEFI disk image

`build_uefi_image.sh` creates `voryael-uefi.img` with an EFI System Partition
containing `/EFI/BOOT/BOOTX64.EFI`, the config, and the kernel. Tested with OVMF.

## 4. Bootable ISO

`build_iso.sh` uses `pycdlib` to create an ISO9660 image with Limine's
`limine-bios-cd.bin` and `limine-uefi-cd.bin` as El Torito no-emulation boot
images. The default ISO starts the installer kernel with the offline disk
image as a module. Its second entry runs the same installer at 800×600;
the third is read-only diagnostics and omits the payload. The
separately built `--live` image loads Browser on its graphical entries.

## Native Limine protocol

`kernel/src/arch/x86_64/limine.s` contains the request markers and requests for:

- base revision
- linear framebuffer
- HHDM
- RSDP
- memory map
- executable addresses, modules, SMP and firmware inventory

Limine's root remains available for AP startup. The kernel installs a
private CR3 with the HHDM offset preserved, low identity aliases removed
and executable mappings protected. See [Memory Management](Memory-Management.md).

## Boot splash

After the framebuffer is initialised, `framebuffer::splash_init()` paints a
Deepin-inspired boot screen: a framed logo, the `VORYAEL` title, a tagline and
a progress bar. `splash_step()` updates the status text and progress as real
subsystems initialise. After `wm::init()` sets up the compositor the
finished splash stays visible for 80 PIT ticks, with interrupts enabled.
`boot_complete()` switches the screen to the desktop.

## Kernel entry

`kernel_main()` initializes, in order:

1. COM1, display discovery and selection of framebuffer or VGA text,
   boot-entry validation and early paging.
2. Physical memory and process tracking; on Limine, BSP state, privilege
   stacks, syscall MSRs and the protected supervisor root.
3. IDT, PIC, PS/2 and PIT, then interrupts. `init_platform` discovers ACPI
   tables, starts eligible APs and configures interrupt routing before PCI
   discovery, DMA policy, wireless inventory, USB and Ethernet.
4. On installer media, privileged setup. Try continues with a temporary
   volume. Display, networking and block initialization follow the selected
   boot path. Installed systems enroll or authenticate before mounting the
   private desktop profile and applying the account's network preference.
5. After optional development probes, finish the splash with interrupt
   waits and start the [preemptible desktop tasks](Scheduling.md).

KVM/OVMF optical qualification uses a VirtIO-SCSI CD to avoid intermittent
pre-kernel ATAPI delays. Firmware loads the image; installed disks use the
native controller selected at setup. See [troubleshooting](Troubleshooting.md#iso-will-not-boot).

See [Kernel](Kernel.md) for subsystem details.

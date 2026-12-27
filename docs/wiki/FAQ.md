# FAQ

## Is Voryael based on Linux?

No. It is an independent x86_64 OS with a custom monolithic Rust kernel,
native filesystem drivers including ext4/JBD2, and its own framebuffer desktop. A Linux compatibility
layer is not implemented and is out of scope. See
[Architecture](Architecture.md).

## Which languages are used?

Rust (edition 2021) for the kernel and libraries, and assembly for the x86_64
boot entry points. See [Development Guide](Development-Guide.md).

## How do I boot it?

```bash
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh --live
qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -cdrom voryael-v0.7.1-pulsar-x86_64-live.iso -boot d -serial stdio
```

This boots the Live desktop with a temporary ext4 profile. To keep files
between boots, see [Live profiles](Filesystems.md#live-profiles).
For installation, build `./build_iso.sh` and follow the
[blank disk example](../../README.md#install-voryael). `cd kernel && make qemu`
(PVH direct load) boots the text shell only, because that path has no linear
framebuffer. See [Getting Started](Getting-Started.md).

## Why is the Live ISO 128 MiB?

The ISO carries the native Browser executable and license archive. The builder
pads the image for BIOS CD reads. See [Build System](Build-System.md).

## The display is upside down or mirrored — is the renderer broken?

No. The console clears cells and scrolls correctly; the whole framebuffer is
rotated by the VM. Press **F12** to cycle orientation (first press = 180°), or
rebuild with `VORYAEL_FB_FLIP=xy ./build_iso.sh`. See
[Troubleshooting](Troubleshooting.md) and [Graphics](Graphics.md).

## Does networking work?

Yes. Use **VirtIO-Net** with NAT in a Pulsar VM, even if the host uses
Wi-Fi. The [Browser](../browser-port.md) fetched HTTP and certificate-validated
HTTPS over VirtIO-Net, E1000 and E1000e in QEMU. The [Intel station
driver](../wifi.md) still needs physical radio testing.

## Do USB devices work?

UHCI and xHCI support boot-protocol keyboards and mice. QEMU xHCI
checks include unplug/replug, a hub keyboard and bulk-only storage
including an optical disc. EHCI is unsupported. See [Drivers](Drivers.md).

## Do the mouse and window manager work?

Yes on the Limine BIOS, UEFI and ISO boot paths. The desktop is a software
compositor: a PS/2 mouse on IRQ12 or a USB HID boot-protocol mouse on UHCI or xHCI
moves the cursor, and windows can be focused, dragged, resized, minimised,
maximised, restored and closed. Both devices share one event queue, and the
System Monitor shows the active source. The Start menu opens with **F1** or a
click, and supports typing to search. See [Graphics](Graphics.md).

## Can I run the bundled apps inside the OS?

Yes. Browser runs as a native user process on the graphical Live ISO. Terminal,
Explorer and Settings are kernel-hosted desktop apps. See [Userland](Userland.md).

## Is there a GPU driver?

No native GPU driver. Graphics come from Limine's VBE/GOP framebuffer and all
composition is software. On QEMU standard VGA and VirtualBox VBE, Settings can
change resolution live through the Bochs VBE interface. Physical GPUs still use
the boot-time mode; `nvidia.rs` only detects GPUs and reads boot registers.
There is a window manager, but it is CPU-drawn, not GPU-accelerated. See
[Display Settings](Display-Settings.md) and [Graphics](Graphics.md).

## What is the current test status?

The [development record](../filesystem-overhaul-progress.md#current-verification)
lists the locked build, automated tests, QEMU installations, journal recovery
and Linux interoperability checks. See [Status](Status.md) for the distinction
between the development tree and the [published release](Release-Notes.md).

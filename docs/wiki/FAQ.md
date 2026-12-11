# FAQ

## Is Voryael based on Linux?

No. It is an independent x86_64 OS with a custom monolithic Rust kernel, its own
filesystem (Voryael FS), and its own framebuffer desktop. A Linux compatibility
layer is not implemented and is out of scope. See
[Architecture](Architecture.md).

## Which languages are used?

Rust (edition 2021) for the kernel and libraries, and assembly for the x86_64
boot entry points. See [Development Guide](Development-Guide.md).

## How do I boot it?

```bash
cargo build --workspace && cargo test --workspace
./build_iso.sh
qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -cdrom voryael.iso -boot d -serial stdio
```

Omitting `-display none` shows the graphical desktop. `cd kernel && make qemu`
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

Yes. The [Browser](../browser-port.md) fetched HTTP and certificate-validated
HTTPS pages using the guest e1000 NIC in QEMU. The transport supports IPv4.

## Do USB devices work?

Partially. The UHCI host controller is initialised and a USB HID boot-protocol
mouse is supported: the driver resets the port, enumerates the device through
control transfers, selects the boot protocol, and polls its interrupt endpoint
from the shell loop. It moves the cursor and clicks like the PS/2 mouse.
UHCI also supports keyboard input and root-port hotplug. EHCI and xHCI
are not supported. See [Drivers](Drivers.md).

## Do the mouse and window manager work?

Yes on the Limine BIOS, UEFI and ISO boot paths. The desktop is a software
compositor: a PS/2 mouse on IRQ12 or a USB HID boot-protocol mouse on UHCI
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

The locked workspace build passed, as did all 61 workspace tests for the
v0.6.0 development tree. The installer ISO completes a BIOS and UEFI disk
install and the installed disk boots to the login prompt; the Live image
reaches the graphical desktop. See
[Status](Status.md) and [Release Notes](Release-Notes.md).

# Graphics

The [desktop guide](../desktop_manual.md) describes the two-panel layout,
color editor, fonts, motion profiles and solid fallback. See the
[preference contract](../desktop-style.md) for ZP9 and VT2.

See [Display settings](Display-Settings.md) for live resolution switching in
QEMU/VirtualBox, the Full HD boot default, custom modes and monitor
refresh-rate limitations.

Voryael graphics come from a **Limine-provided linear framebuffer** (VBE on
BIOS, GOP on UEFI). A guest driver can present the software compositor to a
secondary VirtIO GPU. See [graphics controls](../../INTERFACES.md#graphics-controls).

## Framebuffer

- The native Limine protocol requests a linear framebuffer tagged type
  `MB2_FRAMEBUFFER_TYPE_RGB`, parsed by `kernel/src/limine.rs` and
  `kernel/src/framebuffer.rs`.
- Modes are requested by Limine at boot and can be changed live from Settings
  on Bochs VBE adapters (QEMU standard VGA and VirtualBox VBE). Pitch and
  address come from the bootloader tag; the Bochs backend updates dimensions
  and pitch after a successful mode switch.
- The kernel preserves the framebuffer mapping and HHDM offset in its private
  supervisor root (see [Memory Management](Memory-Management.md)).

## Desktop

The Afterglow desktop is a software compositing environment implemented in
`kernel/src/wm.rs`.

- **Wallpapers**: first run and **Settings → Style** share six built-in
  images. The default is Lone Pine. Click the current name beside the accent
  swatches to change it. The renderer fills the viewport with a centered
  crop, preserving the original proportions.
- **Compositor**: the selected JPEG is decoded and cached on initialization,
  wallpaper selection and mode changes. On a scene redraw the wallpaper,
  visible windows, dock, Start menu and the mouse cursor are composed
  into RAM. The visible area of one 1024×768
  32-bit surface occupies 3 MiB. Three surfaces follow the active viewport,
  up to 3840×2160. The compositor compares against retained pixels to
  submit changed spans. A refused resize keeps the existing viewport.
  If the original buffers cannot be allocated, the framebuffer recovery
  console remains available. See the [low-memory checks](../visual-overhaul-progress.md#desktop-under-memory-pressure).
  Passive cursor movement uses a separate fast path. Fully covered windows
  can be skipped if their shadows, corner cutouts and output clip permit.
  Overview shows public application marks and geometry, including the
  direction of a scrolled-out column. It never saves client thumbnails.
- **Extended layout**: one firmware and one VirtIO output can share a
  strip at the shorter logical height. The wider logical head hosts
  horizontal panels and shell overlays, so control labels stay together
  across a scale change. Snap previews use the head under the pointer.
  See the [QEMU checks](../visual-overhaul-progress.md#advanced-afterglow--pulsar-working-tree).
- **Dirty redraws**: a frame is only composed when something changed (input,
  focus, window state, menu state, caret blink or clock minute). The preset
  schedules up to 30 or 60 frames per second, independently of monitor Hz.
- **Windows**: Terminal, Explorer, Monitor, Settings, About, Control Center and Browser. Each has a title
  bar with a pictogram, minimise / maximise / close buttons, rounded
  corners, a drop shadow while floating, and a bottom-right resize grip.
  Clicking a window focuses and raises it; dragging the title bar moves it;
  dragging the grip resizes it within the screen bounds.
- **Typography**: desktop labels use proportional DejaVu Sans;
  Terminal and recovery keep fixed-width text. Run `python3 tools/generate_ui_art.py`
  with Pillow, rsvg-convert and DejaVu Sans installed to regenerate the glyphs,
  icons and Bibata Modern Classic pointer.
- **Dock**: a configurable four-edge panel with Launchpad, pinned and running apps,
  running/focused indicators and hover feedback, a link-status indicator, and
  a real-time clock read from CMOS. The clock asks for a repaint when the
  minute changes, so it advances without input.
- **Launchpad**: click the Voryael mark or tap **Super**. Type to filter and
  use arrows and Enter to launch. Right-click a tile or use Insert to change
  its pin. Escape or a click outside the panel closes it.
- **Settings**: Ctrl+F searches page names and related terms. Four swatches
  set an accent seed. Super+P opens the full palette and panel editor.

The verbose boot log is suppressed on screen: `boot_complete()` switches to
the compositor only after all subsystems are ready, so the screen opens on a
clean desktop instead of debug spam. Full logs still go to COM1 serial.

The boot splash (see [Boot Process](Boot-Process.md)), standalone installer,
installed first run and authentication run outside the ordinary desktop
scene. Installer and first run use the [Slint software backend](../../installer/slint/README.md).
The installed desktop has a separate read-only **Disks** view.

## Mouse

- PS/2 mouse on IRQ12 (`kernel/src/mouse.rs`), three-byte packet assembly with
  the always-set bit validated, sign-extended X/Y deltas, and left, right and
  middle buttons.
- USB HID boot-protocol mouse on UHCI (`kernel/src/usb.rs`): the controller and
  root port are reset, the device is enumerated through endpoint-0 control
  transfers, switched to the boot protocol, and its interrupt IN endpoint is
  polled from the shell loop. Reports provide the same three buttons and X/Y
  deltas. PCI config space disables PS/2 legacy routing so HID reports reach the
  driver.
- xHCI also accepts boot HID, including tested detach and reattach. Device
  interrupts are acknowledged separately from report processing.
- These devices feed one shared queue (128 entries). The cursor is clamped to the
  screen and drawn by the compositor; the shell loop drains the queue, so
  neither the PS/2 interrupt handler nor USB polling draws.
- The System Monitor shows the active source (`USB HID, 3-button`,
  `PS/2, 3-button`, or `USB HID + PS/2`) and the cursor position.

## Text console

`kernel/src/framebuffer.rs` implements the console drawn inside the Terminal
window:

- Antialiased 10×20 DejaVu Sans Mono glyphs from `font.rs`, generated by
  `tools/generate_font.py`, with a 10 px column pitch and 20 px row pitch. No
  scaling is applied.
- Glyph coverage is alpha-blended over the composited background, so edges stay
  smooth on the wallpaper, window backgrounds and menus.
- Up to four shell tabs each have a 100×40 shadow buffer, 480 scrollback
  rows, a cursor, input draft and history. Window size determines the
  visible grid. Background tabs do not run commands or paint.
- The compositor repaints the window background every frame, so glyphs need no
  per-cell clear and characters do not ghost or overlap.
- When the cursor passes the last visible row, the shadow buffer scrolls up by
  one row and the newly exposed row is cleared.
- `diagnostics::puts` mirrors output to COM1 serial and to this console.

## Display orientation

Some VMs present the framebuffer rotated or mirrored. Orientation is handled in
one place (`mapped()`), so all drawing — pixels, glyphs, cell clearing, desktop,
and scrolling — stays coherent.

- **Runtime:** press **F12** in the VM. The first press applies a 180° rotation;
  further presses cycle through mirror-X, flip-Y, and normal. The active mode is
  printed to the console after each press. F12 scancode (`0x58`) is captured by a
  raw-scancode ring in `keyboard.rs` and handled in the shell loop in `task.rs`.
- **Permanent:** rebuild with `VORYAEL_FB_FLIP=xy ./build_iso.sh`. Valid values
  are `x`, `y`, and `xy`; omit for the default orientation used by QEMU.

See [Troubleshooting](Troubleshooting.md) for display problems.

## Limitations

- `nvidia.rs` only detects devices and reads boot
  registers (no GSP firmware, engine programming, or mode setting). All
  compositing is done on the CPU.
- Software framebuffer with live switching on Bochs VBE VMs; extended
  output supports integer scale on a firmware/secondary VirtIO pair.
  Physical Intel modesetting is not supported. Window snapping, tiling
  and animations are supported. Alt+Tab cycles open windows;
  Alt+Shift+Tab reverses direction.
- Mouse input works over PS/2 and USB HID. See the [xHCI tests](../overhaul-progress.md#stage-xhci-and-nvme).
  Desktop contact gestures require a compatible VirtIO multitouch device.
- The graphical desktop needs a Limine-provided linear framebuffer. QEMU's
  direct PVH/multiboot load has none and stays on the text shell.

### Development compositor

Settings → System and Monitor report CPU composition with the active
presentation path. A two-pass box blur runs on 4×4 area averages inside
the clipped backdrop. Three size classes retain scratch (up to 512 KiB
per class) and exact input/output pixels. Ultra interpolates the filter
field. Lock clears cached scene samples. Oversize regions and scratch allocation failure use opaque
panels. Liquid Glass offsets samples within the clipped backdrop for subtle
software refraction. Economy, high contrast and safe graphics disable filtering.
There is no VSync guarantee or hardware scene renderer. See [measurements](../visual-overhaul-progress.md).

On `virtio-gpu-gl-pci`, `gpu blit` after `gpu on` uses an independent
VirGL context, dirty texture upload, fenced nearest-neighbor blit and flush.
`gpu verify` compares five 32×32 tiles read back from the output texture.
`gpu status` reports the blit count. `gpu 2d` returns to CPU expansion;
`gpu off` restores firmware. This is optional GPU presentation of CPU
frames, including transitions. It does not accelerate the blur kernel.

## Pulsar dock

The [native dock](../desktop_manual.md#dock) can follow the shell display
or target the left or right logical head. One instance is painted at a time.
Window reservations are stable during magnification and auto-hide. The
detached workspace selector is shown when there is room. Blur, refraction
and reflections are software effects. VirtIO/VirGL presentation does not
provide a general GPU glass shader or hardware VSync.
See the [QEMU captures and measurements](../visual-overhaul-progress.md#pulsar-native-dock).

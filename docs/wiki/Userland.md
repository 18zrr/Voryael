# Userland

## Applications

The workspace includes these application directories:

| Directory | Application |
|---|---|
| `userland/terminal/` | Terminal |
| `userland/filemanager/` | File manager |
| `userland/systemsettings/` | System settings |
| `userland/calculator/` | Calculator |
| `userland/browser/` | Browser |
| `userland/mediaplayer/` | Media player |
| `userland/systemmonitor/` | System monitor |
| `userland/apps/` | Installed foreground ELFs: Terminal, Code, Photos, filters, Lua, MicroPython and Wasmi; Rust SDK |

The graphical Live ISO bundles the static Servo executable. See the
[Browser guide](../browser-port.md) for its build and runtime requirements.

## What is real today

- The libraries compile and their meaningful logic is unit-tested.
- The **terminal** has real command parsing (not just a demo stub).
- `gui/voryael-ui/` now provides a real `Surface` software render target with
  `clear`/`fill_rect`/`get`, a shared Fluent-style dark `Theme`, and a
  `VoryaelUIManager` that renders a wallpaper, window and taskbar into that
  surface (unit-tested). The kernel's framebuffer driver is separate, so the
  crate's surface is not yet wired to the screen — it remains a model and test
  target rather than the live compositor.

## Important distinction

Host harnesses exercise application logic during development. Browser uses the
[native application ABI](../native-app-abi.md) to render pages at CPL3 and to
request input, networking and bounded filesystem access from the kernel.

`kernel/src/wm.rs` draws the compositor, taskbar, Start menu and built-in
windows; `kernel/src/task.rs` runs the administrative console. On installed
systems Start also launches **Terminal, Code and Photos**. Each runs in a
private address space and can present a copied surface. The command `run`
and Explorer file associations use the same userspace launcher. See
[installed apps](../applications.md), [foreground ABI and SDK](../native-app-abi.md#installed-foreground-abi-v1),
[Scheduling](Scheduling.md) and [Graphics](Graphics.md).

## Planned work

See [Roadmap](Roadmap.md) for the remaining platform work.

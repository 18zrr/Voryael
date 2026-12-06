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

The graphical Live ISO bundles the static Servo executable. See the
[Browser guide](../browser-port.md) for its build and runtime requirements.

## What is real today

- The libraries compile and their meaningful logic is unit-tested.
- The **terminal** has real command parsing (not just a demo stub).
- `gui/zenith-ui/` now provides a real `Surface` software render target with
  `clear`/`fill_rect`/`get`, a shared Fluent-style dark `Theme`, and a
  `ZenithUIManager` that renders a wallpaper, window and taskbar into that
  surface (unit-tested). The kernel's framebuffer driver is separate, so the
  crate's surface is not yet wired to the screen — it remains a model and test
  target rather than the live compositor.

## Important distinction

Host harnesses exercise application logic during development. Browser uses the
[native application ABI](../native-app-abi.md) to render pages at CPL3 and to
request input, networking and bounded filesystem access from the kernel.

The interactive desktop and its windows are part of the kernel, not these
crates: `kernel/src/wm.rs` draws the compositor, window manager, taskbar, Start
menu and built-in windows (Terminal, System Monitor, Settings, About), and
`kernel/src/task.rs` runs the shell loop and routes mouse and keyboard events.
The interactive shell is likewise kernel code. See [Scheduling](Scheduling.md)
and [Graphics](Graphics.md).

## Planned work

See [Roadmap](Roadmap.md) for the remaining platform work.

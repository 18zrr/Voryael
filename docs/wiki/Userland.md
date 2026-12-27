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
| `userland/apps/` | Installed ELFs: Terminal, Code, Photos, filters, Lua, MicroPython, Wasmi and the private layout client; Rust SDK |

The graphical Live ISO bundles the static Servo executable. See the
[Browser guide](../browser-port.md) for its build and runtime requirements.

## What is real today

- An installed desktop keeps one waiting `Voryael UI` process for layout.
  It exchanges geometry with the broker and has no window or file grants.
  The system console can launch [background jobs](../terminal_manual.md#background-jobs)
  independently of the foreground window.
- The isolated ELF experiment has a writable, launch-local `/tmp`.
  Threads can share full pages of temporary files and `memfd` objects.
  Closing a descriptor leaves the view valid; the launch ends all such
  storage. See the [syscall inventory](../../INTERFACES.md#elf-compatibility-and-posix-scope).
- The libraries compile and their meaningful logic is unit-tested.
- The standalone File Manager and Terminal libraries use the same private
  ext4 interface as the desktop. They start with an isolated RAM profile
  or accept a mounted profile from the caller. The host harnesses never
  mount local disks. Explorer and the system console use the active guest
  account mount.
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

The foreground broker admits one graphical stage per pipeline. A
successful frame commit gives its PID the right to request window keys.
When an editor and the command feeding it both wait for a key, the visible
editor gets the key first. Browser receives an immutable snapshot of an
Explorer selection. A download request permits one attempt in the
selected account's Downloads directory. Replacing the directory or
remounting the account invalidates that permission.

## Planned work

See [Roadmap](Roadmap.md) for the remaining platform work.

# Voryael v0.6.0 — Eclipse terminal manual

On an installed system, **Start → Terminal** opens the userspace terminal.
It launches foreground programs; for example, `echo hello | upper > greeting`
creates `greeting` in the current account. Use Up/Down for history, Tab for
command completion and Escape to return to the desktop.
See [application controls and runtime subsets](applications.md).

The following commands belong to the **system console**, recognizable by
its `voryael>` prompt. It also provides the Terminal on the graphical Live
desktop.

| Command | Operation |
|---|---|
| `help` | List implemented commands |
| `keybinds` | Show [keyboard shortcuts by app](keybinds.txt); scroll with Page Up and Page Down |
| `clear` | Clear the terminal |
| `version` | OS version, codename and boot architecture |
| `uptime` | Time since boot |
| `shutdown` | Power off Voryael |
| `restart` | Reboot Voryael |
| `date` | Firmware date/time, or RTC unavailable |
| `mem`, `meminfo` | Available kernel memory information |
| `devices` | USB reports by xHCI port (serial), NVMe read/write/flush counts and PCI message interrupt counts |
| `nvmecheck` | Check namespace bounds and read the first and last logical blocks of the selected NVMe namespace |
| `sysinfo` | System overview |
| `tasks` | Scheduled kernel task IDs and cumulative TSC ticks; current heap occupancy in bytes |
| `frames` | PIT ticks (100/s), presents, cursor-only presents and total pixels submitted since desktop initialization |
| `pwd` | Print `/` (the shell has no change-directory command) |
| `mounts` | Show mounted paths and `ro` / `rw` flags |
| `disks` | Installed session: inspect ATA identity and validated GPT ranges |
| `lock` / `logout` | Installed session: require the current user's password to resume / end the session and reboot to login |
| `run COMMAND` | Installed session: execute a foreground app or pipeline using the [native ABI](native-app-abi.md#installed-foreground-abi-v1) |
| `pkg system` | Installed session: list bundled apps and their launch availability; see [package commands](updater.md) |
| `ls [path]` | List a mounted directory, default `/` |
| `put path text` | Replace the contents of an existing writable file |
| `rename path basename` | Rename within the same directory |
| `rm path` | Remove an entry on a writable mount |
| `sync path` | Flush the mount containing the path |
| `mkdir path` | Create a directory; its parent must exist |
| `touch path` | Create an empty file; existing files retain their data |
| `cat path` | Print up to 64 KiB, replacing unsupported bytes with `.` |
| `history` | Recent commands |
| `pci`, `gpu`, `acpi` | Hardware diagnostics |
| `net` | Network status |
| `browser` | Open the native Servo browser on the graphical Live ISO |
| `about` | Print OS information |
| `echo text` | Print text |
| `display` | Show display information; accepts a supported WIDTHxHEIGHT |
| `flip` | Change display orientation |
| `pointer` | Report mouse position |

`shutdown` and `restart` take no arguments and also work in the text recovery
console. If Explorer has an unsaved draft, resolve it and run the command again.

Paths are relative to `/` unless prefixed with `/`. Console file commands
such as `cat` take the remainder as a path. Only the installed `run` command
interprets foreground pipes and redirections.
Ctrl+Shift+C copies the current input line. Ctrl+V inserts one clipboard line
only if it fits; press Enter yourself to execute it.
Filesystem errors are printed rather than simulated. Commands require a
mounted Voryael FS volume. Time is firmware time without timezone conversion.

Example:

```text
mkdir documents
touch documents/notes
ls documents
cat documents/notes
```

Use File Manager's editor to write the file. See the
[desktop guide](desktop_manual.md) for Save As and close confirmation.

# Voryael v0.7.0 — Pulsar terminal manual

On an installed system, **Start → Terminal** opens the userspace terminal.
It launches foreground programs; for example, `echo hello | upper > greeting`
creates `greeting` in the current account. Use Up/Down for history, Tab for
command completion and Escape to return to the desktop.
See [application controls and runtime subsets](applications.md).

Press **Super+Enter** or choose the dock's Terminal icon for the **system
console**, recognizable by its `voryael>` prompt. Use this shell for the
commands below. It also provides the Terminal on the graphical Live
desktop. In this window **Ctrl+Shift+T** opens a tab, **Ctrl+Tab** and
**Ctrl+Shift+Tab** switch, and **Ctrl+Shift+W** closes one of multiple
tabs. The four slots preserve drafts, command history and scrollback
independently. Commands execute serially in the same account. **Super+P →
Colors & effects** controls the text face, terminal palette and wallpaper mix.

| Command | Operation |
|---|---|
| `help` | List implemented commands |
| `keybinds` | Show [keyboard shortcuts by app](keybinds.txt); scroll with Page Up and Page Down |
| `clear` | Clear the active console (also Ctrl+L) |
| `version` | OS version, codename and boot architecture |
| `uptime` | Time since boot |
| `shutdown` | Power off Voryael |
| `restart` | Reboot Voryael |
| `date` | Firmware date/time, or RTC unavailable |
| `mem`, `meminfo` | Available kernel memory information |
| `devices` | Built-in PCI inventory, bus mastering, starts and vectors, DMA isolation state, xHCI reports (serial), NVMe transfers and PCI interrupt counts |
| `nvmecheck` | Check namespace bounds and read the first and last logical blocks of the selected NVMe namespace |
| `sysinfo` | System overview |
| `tasks` | Boot-CPU task IDs and cumulative TSC residency; current heap occupancy in bytes |
| `kstats` | Active process leases, peak simultaneous batch, monotonic nanoseconds, PIT ticks, free physical frames, heartbeat stalls and per-CPU counters. Recent trace records go to COM1. |
| `frames` | PIT ticks (100/s), scene duration percentiles, presents, cursor-only presents and total submitted pixels |
| `tile` | `on`, `off`, `toggle`, `float`, `gap N`, `margin N`, `next`, `prev`, `name TEXT`, `status` |
| `gpu` | `status`, `on`, `extend`, `left`, `right`, `1x`, `2x`, `head N`, `clear`, `blit`, `verify`, `2d`, `off`; see [Graphics](wiki/Graphics.md) |
| `pwd` | Print `/` (the shell has no change-directory command) |
| `mounts` | Show mounted paths and `ro` / `rw` flags |
| `fsinfo [path]` | Identify the mount. ext4 reports label, UUID, geometry, journal inode and metadata checksum support. |
| `fscheck [path]` | Cold, non-repairing allocation and namespace check on a qualification ext4 account. A failed check quarantines the mount. |
| `fsinfo --system` / `fscheck --system` | Qualification builds: identify the separate system root or check it without repair (first account only for checking). |
| `umount /ext4` | Flush and detach an external mount; `/fat32` and `/ntfs` are also accepted. Logout closes the installed root. |
| `disks` | Installed session: inspect selected disk capacity and GPT ranges |
| `hostname` | Installed session: show the computer name saved during first run |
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
| `cat path` | Print up to 64 KiB on the active console and COM1, replacing unsupported bytes with `.` |
| `history` | Recent commands |
| `pci`, `gpu`, `acpi` | Hardware diagnostics. `acpi` includes SMBIOS battery design capacity and nominal probe ratings when available, and valid Intel thermal margin on supported hardware. |
| `net` / `net list` | Preferred route, radio and boot files / all NICs, MAC, addresses, link, priority, DHCP lease count, gateway, DNS and byte/drop counters. `*` marks the selected interface. |
| `net up ID` / `net down ID` | Enable or disable one interface by boot-local number |
| `net dhcp ID` | Clear a static configuration and start DHCP again |
| `net static ID IP/PREFIX GW DNS` | Assign a static IPv4 configuration. Use `0.0.0.0` to omit the gateway or resolver. |
| `net priority ID N` | Set priority, 0–255; higher wins for otherwise equivalent routes |
| `ping HOST` / `nslookup HOST` | Send one ICMPv4 echo request / resolve an IPv4 address |
| `traceroute HOST` | UDP probes with increasing TTL, up to 16 hops. `*` means no matching ICMP reply. |
| `http HOST/PATH` / `https HOST/PATH` | Navigate in Browser. Supply a host, optional port and path, without scheme or credentials. |
| `wifi` / `wifi scan` / `wifi list` | [Intel Gen3](wifi.md) status, start a scan, or inspect BSSIDs, channels, dBm, security modes and SSIDs |
| `wifi on` / `wifi off` / `wifi disconnect` | Start or stop the radio / leave the current network and cancel retries |
| `wifi power on` / `wifi power off` | Request firmware power saving / full power |
| `wifi join` / `wifi save` | Installed desktop: prompt for SSID, security and masked password / save the associated profile |
| `wifi saved` / `wifi forget` | Installed desktop: prompt for the SSID to reconnect or remove |
| `pkg repository` | Installed owner: open the provisioned HTTPS package URL in Browser, if configured |
| `browser` | Open the native Servo browser on the graphical Live ISO |
| `about` | Print OS information |
| `echo text` | Print text |
| `display` | Show display information; accepts a supported WIDTHxHEIGHT |
| `flip` | Change display orientation |
| `pointer` | Report mouse position |

`shutdown` and `restart` take no arguments and also work in the text recovery
console. If Explorer has an unsaved draft, resolve it and run the command again.

`kstats` counters are cumulative. `remote` counts completed scoped work;
`peak_batch` is a high-water mark, not a CPU count. A stall records a
500-tick heartbeat gap. `free_frames` counts 4 KiB pages outside the heap.
For trace event numbers and crash records, see the [kernel contracts](../INTERFACES.md#crash-journal).
Firmware design capacity is not current charge, and thermal margin is
the distance to a threshold, not an absolute temperature.

Paths are relative to `/` unless prefixed with `/`. Console file commands
such as `cat` take the remainder as a path. Only the installed `run` command
interprets foreground pipes and redirections.
Ctrl+Shift+C copies the current input line. Ctrl+V inserts one clipboard line
only if it fits; press Enter yourself to execute it.
Filesystem errors are printed rather than simulated. Commands require a
mounted volume with the requested access. Time is firmware time without timezone conversion.

The installed owner can change interface policy. Static addresses, priorities
and link toggles are runtime settings. The automatic Ethernet preference and
explicitly saved Wi-Fi profiles survive reboot. Enter secrets only into
masked prompts; command lines appear in history and on the serial console.

On QEMU user networking with a single VirtIO NIC, try:

```text
net list
ping 10.0.2.2
nslookup example.com
https example.com
```

For an isolated LAN without a DHCP server, for example, use
`net static 0 192.168.77.2/24 0.0.0.0 0.0.0.0`. Return to automatic
addressing with `net dhcp 0`. See [network troubleshooting](wifi.md#troubleshooting).

File example:

```text
mkdir documents
touch documents/notes
ls documents
cat documents/notes
```

Use File Manager's editor to write the file. See the
[desktop guide](desktop_manual.md) for Save As and close confirmation.

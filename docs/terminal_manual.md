# Voryael v0.7.1 — Pulsar terminal manual

Graphical sessions start with Terminal closed. **Text recovery console**
still opens directly at a command prompt.

On an installed system, **Start → Terminal** opens the userspace terminal.
It launches foreground programs; for example, `echo hello | upper > greeting`
creates `greeting` in the current account. Use Up/Down for history, Tab for
command completion and Escape to return to the desktop.
See [application controls and runtime subsets](applications.md).

**Ctrl+Alt+Esc** cancels the current foreground job, including a running
pipeline or a command inside the userspace Terminal. **Super+L** ends the
job and locks the session. Save edits first: unsaved foreground changes are
discarded. Unlock with the same account.
Only one process in a pipeline can request a graphical window. If a
Terminal child is reading raw input while another stage has a visible
editor, finish the editor first. The Terminal input prompt follows it.

Press **Super+Enter** or choose the dock's Terminal icon for the **system
console**, recognizable by its `voryael>` prompt. Use this shell for the
commands below. It also provides the Terminal on the graphical Live
desktop. In this window **Ctrl+Shift+T** opens a tab, **Ctrl+Tab** and
**Ctrl+Shift+Tab** switch, and **Ctrl+Shift+W** closes one of multiple
tabs. The four slots preserve drafts, command history and scrollback
independently. Tabs share the same account and background job list. **Super+P →
Colors & effects** controls the text face, terminal palette and wallpaper mix.

## Background jobs

On an installed system, open the system console with **Super+Enter**.
For example, `bg echo hello | upper` prints a group number. Run `jobs`
to check its state, then `wait GROUP` with that number to collect `HELLO`.
Completed output occupies a job slot until you collect or discard it.

| Command | Operation |
|---|---|
| `bg [--paused] PIPELINE` | Start a pipeline with the same file and socket grants as `run`. Window grants, graphical apps and interactive input are unavailable in the background. |
| `jobs` | Show group, state, slices, charged TSC time, CPUs used and peak simultaneous stage loans. |
| `stop GROUP` / `cont GROUP` | Pause after outstanding stages return, or resume a stopped group. |
| `wait GROUP` | Wait for output. **Ctrl+Alt+Esc** interrupts the wait and leaves the job running. Resume stopped jobs first. |
| `fg GROUP` | Bring a job to the foreground or collect its completed output. **Ctrl+Alt+Esc** now cancels the foreground job. |
| `kill GROUP` | Cancel a running job or discard its receipt. Completed file saves persist. |
| `weight GROUP N` | Set a scheduling weight from 64 to 4096. The default is 1024. |
| `affinity GROUP MASK` | Set the allowed logical CPUs with a nonzero decimal mask. For example, `6` allows CPUs 1 and 2. |

Lock, logout, accepted suspend, shutdown and restart retire the account's
jobs and their pending output. A refused suspend leaves them in place.

## System console commands

| Command | Operation |
|---|---|
| `help` | List implemented commands |
| `keybinds` | Show [keyboard shortcuts by app](keybinds.txt); scroll with Page Up and Page Down |
| `clear` | Clear the active console (also Ctrl+L) |
| `version` | OS version, codename and boot architecture |
| `uptime` | Time since boot |
| `cpustat` | Sample each online CPU's topology, time spent halted and wake sources. The sampling interrupt itself can wake an idle CPU. |
| `cpufreq` | Report CPU-advertised rates and available local measurements. `-` means the measurement is unavailable. |
| `cpufreq performance` / `balanced` / `efficiency` / `restore` | Change or restore Intel HWP energy preferences where firmware enabled them. Requires the owner, or `cpu-epp` at boot on a non-account image. Virtual machines cannot change these settings. |
| `suspend` | Suspend the graphical session to idle in S0. Turn Wi-Fi off first. Press and release Esc afresh or use a supported power button. On installed systems the owner must authenticate to return. RAM stays powered. |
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
| `fsinfo [path]` | Identify the mount. Native ext4 reports label, UUID, geometry, journal inode, metadata checksum support and cache hits/misses. |
| `fscheck [path]` | Cold allocation and namespace check on an ext4 account. A failed check quarantines the mount. Small external ext4 volumes allow read-only inspection. |
| `fsinfo --system` / `fscheck --system` | Installed systems: identify the separate system root or check it without repair (first account only for checking). |
| `chmod path 600` | Set ordinary octal mode bits on an owned file or directory. The private volume still requires matching UID/GID. |
| `link path name` / `symlink path name` | Link a readable regular file in the same directory. The new name is a single component. Absolute symlink targets, `..` and loops are refused. |
| `umount /ext4` | Flush and detach an external mount; `/fat32` and `/ntfs` are also accepted. Logout closes the installed root. |
| `disks` | Installed session: inspect disk capacity, GPT ranges and ext4 summaries for the account and system volumes. |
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
| `net rescan` | Retry eligible Ethernet devices. Account systems require the owner. A device with an unconfirmed reset stays quarantined until restart. |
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

`acpi` labels supported supply, battery and thermal values by source.
`firmware` values may be constants. `EC` identifies an embedded controller
probe; `unavailable` means there is no usable sample. A `?` indicates an
unknown field. The `batteries=` and `thermal probes=` totals count SMBIOS
inventory entries separately from the ACPI objects above them. Design
capacity describes the original battery rating. CPU thermal margin
measures distance to a threshold. See [sensor limits](wiki/Drivers.md#power-and-sensors).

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

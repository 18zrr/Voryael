# Voryael v0.7.1 — Pulsar desktop guide

**Start menu (Launchpad):** tap either **Windows key** (Super) to open the
menu. Type an app name and press Enter to launch it. Tap the key again or
press Esc to dismiss. The menu responds on key release so you can still use
**Super+Space** for Search. Click a filter or use PgUp/PgDn for All, Pinned,
Recent, Work and System. Recent launch requests are session-only.

**Desktop style:** Super+P opens the live preview. Select pages on the left
or use PgUp/PgDn. Move with arrows, Enter changes the selected row. Apply
saves; Escape or a 60-second timeout rolls back the preview.

- **Colors & effects** cycles Voryael Default, Midnight, Obsidian, Aurora,
  Monochrome and Light. Picking another base clears RGB overrides. Set the
  typeface, terminal colors and wallpaper mix, motion, lift and glass here.
  Custom colors accepts six hexadecimal digits and Enter. Reset individual
  roles on the right. High contrast bypasses custom RGB and transparency.
- **Panel & motion** configures the primary dock. **Panels & alerts** adds
  the status bar with CPU, kernel heap, network status and alert count. Drag
  the four module rows to swap, or press Enter to move one forward. Drag
  the pin rows on Window rules to reorder the dock. A conflicting status
  edge uses the opposite side. Very small work areas suppress the second bar.
- **Widgets** controls three independent slots, sizes, initial placement,
  dock visibility and remembering floating-window positions across boots.
  Apply and drag a widget on the exposed desktop. Drag a window title to
  the top to maximize, a side for halves or a corner for quarters when
  space permits. Restore with the maximize button.
- **F3** opens Control Center. Compact shows common controls; Expand adds
  quality, reduced motion, tools, session commands and history. Tab/arrows
  focus, Enter activates. DND and source switches silence banners but retain
  the last eight notices. Click a banner for history or x to hide it.
- **Disks** shows the selected disk's GPT map and mounted volume information.
  It is read only. Enter returns. Multi-entry Explorer transfers show item
  progress; Esc stops between transactions. Completed entries stay committed.

**Voryael Search:** press **Super+Space**, or open **F3 → Voryael Search**.
Type to rank apps, Settings pages, Control Center and up to 64 cached entries
from the current Explorer tab. Opening Search with Explorer closed refreshes
the folder listing once. Arrows or the wheel select; Enter or a click opens a result.
Choosing a file reveals it in Explorer. Esc or an outside click dismisses Search.
Queries never run shell commands or scan the disk.
Use **Ctrl+F** in Settings or its title-bar **Search** button for just the
settings catalog. Try `wallpaper` or `resolution`. Global Search can open the overview,
toggle tiling or request a confirmed session action. Press **Ctrl+H** in Search
to enable in-memory history. **Page Up** cycles up to eight accepted queries
of at most 96 bytes. Ctrl+H again clears and disables it. Lock and logout
also clear it. In Control Center use Tab or arrows, Enter to activate, Esc to close.

**Voryael Settings:** choose a page in the sidebar (tabs on narrow windows), or
use Tab/Shift+Tab. On System, click the interval button or press Enter to
cycle Monitor's sampling interval. Settings persist in the writable user profile.
Display changes require a supported guest adapter. On **Style**, click the
wallpaper name beside the four color swatches to cycle through **Lone Pine**,
**Dunes**, **Frost**, **City Rain**, **Peaks** and **Onyx**. The desktop
updates immediately. **Restore defaults** asks before restoring the lilac
accent, Lone Pine wallpaper, Balanced preset and standard motion.
Choose **Restore** (Enter) or **Cancel** (Esc). Resolution and Monitor
preferences are unaffected. A failed save is reported as session-only.
On **About**, **Copy system information** copies the OS release, kernel
version, and architecture as plain text. The button reads **Copied** for two seconds.

In **Style**, **P** cycles Balanced, Economy, Fluid and Ultra, and **M** toggles
reduced motion. The controls below the appearance card and the quick controls
in Control Center edit the same saved preferences. Economy uses immediate
transitions, suppresses shadows and caps scheduling at 30 frames/s. The other
presets target up to 60. Safe graphics overrides visual effects for that boot.

## Dock

Open **Settings → Dock** or search for `dock` with **Super+Space**.
Choose a section or press **Enter** for Layout. Use **PgUp/PgDn** to
change sections, arrows to select, Enter to cycle. Changes preview on the
desktop. **Reset section** previews defaults for that section; **Apply**
saves, **Cancel**, Escape or 60 seconds of inactivity restores the original.

- **Layout**: edge, alignment, icon size and spacing, margins, padding,
  width, corners, output, clock/network, workspaces and dock visibility.
  Auto places a horizontal dock on the shell output and a side dock on
  the outside edge. Choose Left or Right to target a specific head. For a
  launcher and apps only, turn off **Clock & LAN** and **Workspaces**.
- **Appearance**: Theme follows the desktop material (initially frosted).
  Choose Solid, Frosted Glass, Liquid Glass or Custom to override it.
  Opacity, blur, liquid intensity and refraction show your Custom values;
  changing one selects Custom. Pick a line, dot or pill for running apps.
  Safe graphics, Economy and high contrast take priority.
- **Animations**: Balanced, Smooth, Fast, Disabled and Custom. Adjust zoom,
  lift, duration, slide, attention and launch feedback. Balanced follows
  desktop motion. Smooth uses a 240 ms base and Fast uses 80 ms. Changing
  Duration selects Custom. Disabled and reduced motion keep labels and
  window actions available without zoom or bouncing.
- **Behavior**: Visible reserves space. Auto-hide hides away from the dock.
  Intelligent checks the focused window for overlap or maximization.
  Overlap checks all visible windows. To reveal, pause at the screen edge
  aligned with the dock (two pixels, 150 ms by default). Fullscreen hiding
  is independent. Configure badges, previews and workspace filtering here.
  With **This space only** off, choosing a window on another desktop
  switches to it. With it on, Explorer can open a separate window here.
- **Pinned apps**: toggle any available launcher. In Launchpad right-click
  a tile or press Insert to change a pin. Drag a dock tile to insert it
  among pins; releasing outside cancels. An unpinned app stays while
  running unless **Show running** is off.

Click to open, focus, minimize or restore. Middle-click Explorer for another
window. Click its grouped icon to cycle. Right-click for window actions or
choose a window in the hover card. **F6** focuses apps, arrows move,
Ctrl+arrows reorder pins, Enter activates, Space opens actions, Esc cancels.
New sessions start with no windows open. Press **Super+Enter** or click
**Terminal** in the dock to open the interactive system shell. Launchpad Terminal,
Code and Photos use the installed foreground app interface. Photos starts
with file selection; Disks is modal. Only a visible Browser can supply a
live thumbnail. Other cards show window placement, space and status.
Numbers on badges count retained notices from the corresponding source.

## Desktop and panel

Press **Super+P**, choose **Appearance** in Control Center, or choose
**Desktop & panel** in Settings → Style. Click a value to cycle it. Use Tab or the
arrows and Enter with the keyboard. **Apply** saves, **Cancel** or Escape
undoes the preview. The editor rolls back after 60 seconds without changes
or keyboard navigation. **Defaults** previews a reset. The original floating
layout is the migration default. Signature uses hybrid layout. Glass increases
blur, Tiling reduces spacing, Minimal disables glass, and Performance chooses
Economy. Reduced motion is independent.

Use **Page Up/Down** or the header buttons to change pages:

- **Appearance** controls layout, wallpaper accent, alignment, panel inset,
  panel radius, glass, gaps, margins, motion and quality.
- **Panel & motion** changes edge, thickness, length, hiding, glass opacity,
  widget size, window corners, rim, spring response, accent and shadows.
  Auto hides until the pointer enters the edge band; Overlap hides when a
  window covers the panel. Hidden modes reserve no space. Choose a clock,
  system, storage, wired network or workspace card and drag it on uncovered
  wallpaper. Click the workspace card's right edge to open overview.
- **Window rules** assigns automatic, tiled, floating or pinned behavior per
  window kind. Tile applies in strip mode. Drag one Pin row onto another
  to swap them. With the keyboard, activate a Pin row, then **Move pin
  right**. Apply and open Launchpad → Pinned to see the new order.
- **Shortcuts** adds Super+letter bindings. Select an action, press Enter
  then a letter or Backspace to clear. Reserved and duplicate keys are
  rejected. Escape cancels capture. Change page to Apply.
- **Themes & icons** previews and saves four slots, exchanges `share.vtheme`,
  chooses original, symbolic or custom icons and reloads `desktop.vicons`.
  **Ctrl+E** writes `share.vicons`. File creation and confirmed deletion
  happen immediately, independently of Apply. See [formats](desktop-style.md).

### Save and share a style

1. In **Colors & effects**, select a base palette before editing RGB values.
   Under **Custom colors**, activate a role, enter six hex digits without
   `#`, then press Enter. The preview rejects unreadable combinations.
2. Select **Finish** to cycle Frosted Glass, Liquid Glass, Custom and Solid.
   Adjust **Glass** on Appearance, **Glass opacity** on Panel & motion and
   **Refraction** on Colors & effects. For a low-effects setup, select
   Performance on Appearance. High contrast forces a solid result even
   when the editor still shows your chosen glass finish.
3. Use **Themes & icons → Save new theme** in an empty slot. To duplicate
   one, preview it and save to another empty slot. **Export share.vtheme**
   creates a file at your profile root. Move an existing export first.
4. Put the file at the receiving profile's root. **Import share.vtheme**
   previews it. **Apply** keeps the result. Notification settings, extra
   widgets, saved window locations and keyboard shortcuts stay local.

To silence only screenshots, go to **Panels & alerts**, cycle **Source**
to **Screenshot**, turn **Banners** off and apply. F10 still saves the file
and F3 still shows its notification. **Reset alerts** also turns off DND.

## Window controls

- **Ctrl+Alt+T** toggles the scroll strip. Repeat it to restore floating bounds.
  **Ctrl+Alt+F** or **Super+V** floats or retiles the focused window in the strip.
  In Hybrid, newly opened About and Control Center windows float by default.
- **Super+T** toggles always-on-top and floats the window. **Super+C**
  centers a floating window. `tile name studio` assigns a session name
  (up to 12 printable ASCII characters) to an occupied workspace.
- On the supported VirtIO multitouch device, swipe three fingers horizontally
  to focus a column or vertically to switch spaces. Swipe four vertically to
  toggle overview. Spread or pinch two fingers to change tiled width.
- **Super+Left/Right** focuses columns. Hold Shift to swap columns.
  **Super+Shift+Down** joins the preceding column. **Super+Shift+Up** separates
  the focused window to the end of the strip. Use **Super+Up/Down** within a stack.
- Drag the lower-right resize handle, use **Super+-** or **Super+=** for
  column width, and **Super+W** to switch between full and standard width.
  **Super+F** enters and exits fullscreen. **Super+Enter** focuses the shell terminal.
- **Super+Page Up/Down** switches workspaces. Add Shift to move the active
  window. The numbered controls beside the panel also accept wheel input
  when there is room. The plus button leads to an empty workspace.
- **Super+Tab** opens the overview. Navigate with arrows, Enter to focus,
  Delete to request close, Escape to return. Drag a card onto a workspace
  number to move it. Super+P can rebind overview to Super+O or Super+G.
- Terminal commands `tile gap 16`, `tile margin 12`, `tile next`, `tile prev`
  and `tile status` affect the current session. Apply the editor to save spacing.
- Type e.g. `42-5` in Search for checked two-operand integer arithmetic.
  Division truncates toward zero. Search does not execute expressions as commands.
- On installed systems **Super+L** locks the session. Enter the owner’s username
  and password. F2 toggles password visibility. Do not rely on external-display
  blanking until verified on the target hardware.

**Additional display in QEMU:** with standard VGA and a secondary VirtIO GPU,
use `gpu extend`, then `gpu left` or `gpu right` to place the VirtIO output.
`gpu 2x` scales that output; `gpu off` returns to the boot framebuffer.
By default, horizontal panels, Launchpad, Search, the style editor and overview
use the wider logical display (left on a tie). **Dock → Layout → Display**
can move the dock independently. The desktop shares the shorter
logical height. You can drag windows across the join. Release at an edge
to snap on that screen. Keyboard snapping, maximize and fullscreen use
the window's screen. Fullscreen leaves the other screen inactive.
On a VirGL-capable secondary device use `gpu on`, `gpu 2x` (if the logical
mode remains at least 640×480), `gpu blit`, then `gpu verify` to sample
the scaled output. `gpu 2d` returns to CPU scaling. Lock returns to firmware.
See the [graphics controls](../INTERFACES.md#graphics-controls) for limits.

**Settings → Display → Preferred rate** shows the monitor's
preferred refresh rate in Hz, or **Not reported** if unavailable.

**Voryael Monitor:** CPU activity is the share of elapsed scheduler time spent
outside the idle task on the boot CPU. The second graph shows usage of the
kernel heap (160 MiB installed, 128 MiB on Live), not total physical RAM.
Use `kstats` in the system console for per-CPU activity and free frames.
Up to 60 samples are shown;
closing/minimizing a live Monitor resets the visible history. **Pause**
freezes the task list and graphs at the displayed sample time (seconds since
boot). Click the control or press **Space** to pause or resume. Space still
types a space in the task search. The window title shows **Paused** until
**Resume** starts a fresh interval.
Press **R** outside the search field to clear both graphs and start sampling
again. The last-sample time reads **pending** until the first fresh interval.
Scroll for storage, boot and
input details. Use `tasks` in Terminal for the raw task counters.
Press **S** to switch between CPU share (highest first) and ID (lowest first).
Press **D** to reverse the current order. Column and direction are saved on
writable ext4 profile. Missing or unsupported sort settings use ascending ID.
Ctrl+F filters names; Enter keeps
the filter and Esc clears it. Disk counters are successful 512-byte PIO
sector transfers since boot, including metadata I/O.

**Window snapping:** Ctrl+Alt+Left/Right fits the active window to half the
work area. Ctrl+Alt+Down or the titlebar restore control returns it to its
previous bounds.

**Control Center:** press F3 or click the network indicator. Open Settings or
Display, use session power actions, or inspect the last eight notifications.
Focus a history row with Tab and press Enter to open its local destination
where offered, or Delete to dismiss just that row. The same actions are
available by clicking the row or its x. Clearing history, logging out, restarting and shutting
down open a confirmation panel. Click Confirm or press Y; Esc cancels.
Volume control is unavailable. Logout clears both
notification history and the clipboard.

**Screenshot:** press **F10** to save the desktop, including the pointer, to
the root of the current ext4 profile. Press **F3** for the notification
with its filename (for example, `/Screenshot-0001.qoi`) or a save error.
Captures use lossless QOI at the guest resolution and never replace an
existing file. Explorer's **F5** refreshes the listing.

Right-click empty desktop space for Terminal, Explorer, Settings, About,
Refresh or Desktop style. Use Up/Down and Enter, or click an item; Esc dismisses the menu.
In Explorer or Monitor, click **Help** in the title bar or press **F1** to
show keyboard shortcuts for that window.
Press **Esc** or **F1** to return. Elsewhere F1 opens Launchpad; **Shift+F1**
opens it from either app as well. On short displays, wheel over the application tiles to
reveal the remaining rows; the search box and session buttons stay in place.
Arrow keys also bring the selected tile into view. Hover dock icons for labels. The clock and date use firmware
time with the configured offset; `--:--` indicates an unavailable RTC.
Click the clock or press C in Control Center to view the calendar.
Left/Right changes month, Home returns to today, Esc goes back.

**Shell Terminal:** Super+Enter focuses the desktop shell. Ctrl+Shift+T
opens a new tab; Ctrl+Tab and Ctrl+Shift+Tab cycle tabs. Ctrl+Shift+W
closes the current tab except the last. Up to four tabs keep separate
input, command history, cursor and scrollback. They share the user's
session and run commands one at a time. These controls belong to the
desktop shell, separate from the installed foreground application.

Use titlebar controls to minimize, maximize/restore or close windows. Drag
the titlebar to move a window; drag its resize handle to resize. Clicking a
running dock icon focuses/restores it, minimizes a single active window
or cycles through a group.
Closing the focused window returns to the most recently focused visible
window. Closing a background window leaves the active window in front.
Alt+Tab / Alt+Shift+Tab cycle applications. About shows release metadata,
boot mode, memory and available display/pointer information.

## Voryael Explorer

![Pulsar Explorer showing the ext4 home folder with a selected file](screenshots/pulsar/explorer.png)

The launcher still accepts `file`. Click **+** or press Ctrl+T to open a directory tab. Ctrl+Tab /
Ctrl+Shift+Tab switches, and Ctrl+W closes one (up to four). Click a breadcrumb
or use Alt+Left/Right for per-tab back/forward history. Wide browse windows
show a Locations sidebar with the volume root, subfolders from the listing, and
recent folders from the active tab. Ctrl+F filters the current folder by name on Enter;
Esc or the highlighted **Clear** button clears the filter. Click **Name** or **Kind** to sort; click the active
header again to reverse direction. Grid/List or Ctrl+G changes the view.
The active tab's view, sort column, and direction survive reboot on
installed and [persistent Live profiles](wiki/Filesystems.md#live-profiles).
Ordinary Live and Try sessions are temporary. Check **Settings → Storage →
ext4 profile** before saving. `USB (persistent)` confirms a successful
mount. `RAM (temporary)` means changes disappear on reboot, including
when the requested USB volume was unavailable. Explorer copies large
files in chunks and publishes them after flushing. If a copy is interrupted,
check for a private `.copy-*.part` before retrying. Keep the source until
you have verified the finished copy.

Click **Path** in the breadcrumb bar or press **Ctrl+L** to enter a folder path: `/` starts at the volume root, while a
relative path starts in the current tab's folder. `.` and `..` are supported.
Press **Enter** to navigate or **Esc** to cancel. A failed lookup leaves the
current listing in place; **Alt+Left** goes back after a successful jump.

The status bar counts the marked entries, or the current entry if none are
marked, against the total in the current listing. When filtering, the total
is the number of matches. Longer status messages move the count to the header.
**Ctrl+A** marks all files in the listing, including off-screen matches,
and skips folders. Use Ctrl+C or Ctrl+X, then Ctrl+V in the destination.
**Ctrl+Shift+A** clears all marks. The current row remains available for a
single-file operation.

In list view, the **Kind** column identifies folders and file types such as
Markdown, images, and configuration files. Grid cards show the same labels.
Long names are shortened to fit; Explorer keeps the extension visible when it fits.

Click the checkbox on a row or card, or press **Space**, to mark or unmark it
for transfer. The accent outline indicates the current entry; checkmarks stay
visible when you move to another entry. Ctrl+C copies the marked files
(or the current file); Ctrl+X prepares files or directories for moving.
Navigate to another directory and press Ctrl+V. Copy skips sparse holes and
creates a private file (mode `0600`). Move preserves the inode, including
directory contents. Each item appears under its final name atomically.
A collision stops the batch without overwriting; the
status reports the completed count and remaining items can be retried.
Delete and the Rename toolbar button act on the **current** row only.

Wheel over the list or grid to browse without changing the selected file.
Use arrows, Home/End and Page Up/Down to move the selection. Single-click
selects; double-click, Enter and **Open** all activate the selected entry.
Folders open in the current tab. The built-in editor opens extensionless
notes and `.txt`, `.md`, `.log`, `.cfg`, `.conf`, `.ini` and `.csv` as plain
text (case-insensitive). It checks the contents before opening. On the Live
ISO, `.htm` and `.html` open in Browser. Other
extensions show a status message. Backspace goes up; **F5** refreshes the
current directory and keeps the current and marked entries that still exist.

- N: new file; D: new folder.
- F2: rename the single marked entry, or the current entry if none are
  marked. Multiple marks must be reduced to one first. Ctrl+A clears the
  prefilled name. F2 and F5 apply only while browsing.
- C: copy a file to a new name in the same directory.
- Delete: confirmation; Enter deletes, Esc cancels.
- P: properties (type, bytes, mode and owner/group); Enter or Esc returns.
- V: preview the size and first line without opening the editor.
- E: explicitly edit an ASCII text file, regardless of extension.

Names must be single non-empty components; existing destinations are never
overwritten by Copy or Save As. Errors are shown in the status area.

## Browser

Open Browser from Launchpad, enter a web address in Voryael Search, or open
an `.html` or `.htm` file in Explorer. Ctrl+L edits the address; Ctrl+T opens
a tab and Ctrl+Tab switches tabs. Bookmarks, History and Download are in the
toolbar. [Browser controls and storage limits](browser-port.md) describes the
remaining shortcuts and the optional data disk.

## Editor

A `*` marks unsaved changes. Arrows/Home/End move the cursor; hold Shift to
select, or Ctrl+A to select all. Typing replaces the selection. Wheel
scrolls the document without moving the insertion point or changing the file.

Ctrl+C / Ctrl+X copies or cuts selected text. Ctrl+V pastes if the result
fits the document. Terminal shares this clipboard: Ctrl+Shift+C copies
the current command line; Ctrl+V inserts the first line without executing it.

Ctrl+S saves and keeps editing. Ctrl+Shift+S opens Save As: enter a new name
in the current folder, then Enter. Esc returns to the editor.
If another writer changes the file, deletes it or replaces it with a new
file, Explorer refuses the save and keeps the draft open. Use Save As with
an unused name to recover it. The original folder must still exist on the
same account volume. Reopen the other file to inspect its latest contents.

Esc or the window close control asks before losing unsaved changes:
**S** saves and closes, **D** discards, **Esc** cancels. A failed save retains
the draft. Desktop session actions also stop for an unsaved draft; resolve it
then retry the session action.

Documents are limited to 4 KiB of printable ASCII and LF newlines. There is no
Unicode editor or undo history. This editing limit does not apply to Explorer copies.

## Network and Internet

Click the dock's network indicator or press **F3**, then choose the
connection status at the top left of Control Center. You can also search
for **Network** with **Super+Space**.
Settings shows the preferred interface and its IPv4, MAC, gateway and DNS.
The installed owner can switch Ethernet, renew DHCP or use **Static IPv4**
and **Routing priority** for the selected interface. **Static IPv4** takes
three space-separated fields, for example `10.0.2.17/24 10.0.2.2 10.0.2.3`
on the default QEMU NAT subnet. **Renew DHCP** clears that static setting.
Use the [system console](terminal_manual.md) to target a different NIC. An address confirms
local configuration; check external access separately in Browser.

**Scan Wi-Fi** activates the experimental [Intel radio](wifi.md). Select a
result by SSID and security, or choose **Join hidden**, enter the SSID and
use `3` for WPA3-Personal, `2` for WPA2-Personal or `0` for open. Esc cancels
the password prompt. Check the radio status and notifications before choosing
**Save current**. **Use saved** and **Forget** prompt for an exact SSID.
**Disconnect** stops retries for this session; **Radio off** stops the
device. **Power save** changes the firmware policy. No nearby networks
appear without received beacons or probe responses. Physical association
remains unverified.

## Installed sessions

First boot opens local account setup. Choose a computer name, preview
wallpaper and accent, and decide whether to start wired networking
automatically. If you opted to transfer a network in the installer, enter
its separate transfer passphrase on first boot or press Esc to skip.
**Start Voryael** opens the owner's desktop. On later boots,
sign in with the credentials you created. **Settings → About** and the
`hostname` command show the computer name. Open **Disks** from Start to
inspect the selected disk's capacity and GPT ranges. Disks is read-only.

Use **Super+L** or `lock` in Terminal to cover the desktop and suspend
interactive dispatch. Only the current account can resume it. Use Log out
to end the session; after reboot, another account can sign in to its own
private desktop volume. The separately named Live developer image has no
account database or login screen.

# Voryael v0.6.0 — Eclipse desktop guide

**Start menu (Launchpad):** tap either **Windows key** (Super) to open the
menu. Type an app name and press Enter to launch it. Tap the key again or
press Esc to dismiss. The menu responds on key release so you can still use
**Super+Space** for Search.

**Voryael Search:** press **Super+Space**, or open **F3 → Voryael Search**.
Type to rank apps, Settings pages, Control Center and up to 64 cached entries
from the current Explorer tab. File results are available while Explorer is open
in browse mode. Arrows or the wheel select; Enter or a click opens a result.
Choosing a file reveals it in Explorer. Esc or an outside click dismisses Search.
Queries never run shell commands or scan the disk.

**Voryael Settings:** choose a page in the sidebar (tabs on narrow windows), or
use Tab/Shift+Tab. On System, click the interval button or press Enter to
cycle Monitor's sampling interval. Settings persist on writable Voryael FS.
Display changes require a supported guest adapter. On **Style**, **Restore
defaults** asks before restoring the lilac accent, Meridian wallpaper,
Balanced preset and standard motion.
Choose **Restore** (Enter) or **Cancel** (Esc). Resolution and Monitor
preferences are unaffected. A failed save is reported as session-only.
On **About**, **Copy system information** copies the OS release, kernel
version, and architecture as plain text. The button reads **Copied** for two seconds.

In **Style**, **P** cycles Balanced, Economy and Fluid, and **M** toggles
reduced motion. The controls below the appearance card and the quick controls
in Control Center edit the same saved preferences. Economy uses immediate
transitions, suppresses shadows and caps scheduling at 30 frames/s. The other
presets target up to 60. Safe graphics overrides visual effects for that boot.

**Tiling:** press **Ctrl+Alt+T** to arrange windows, or press it again to
restore their previous bounds. **Ctrl+Alt+F** floats the focused window;
drag a floating window to another output and re-tile it there. Set spacing
in the terminal with `tile gap 16`. Layout choices last for the session.

**Additional display in QEMU:** with standard VGA and a secondary VirtIO GPU,
use `gpu extend`, then `gpu left` or `gpu right` to place the VirtIO output.
`gpu 2x` scales that output; `gpu off` returns to the boot framebuffer.
See the [graphics controls](../INTERFACES.md#graphics-controls) for limits.

The desktop's upper-right badge and **Settings → Display** show the monitor's
preferred refresh rate in Hz, or **Not reported** if unavailable.

**Voryael Monitor:** CPU activity is the share of elapsed scheduler time spent
outside the idle task on the boot CPU. The second graph shows usage of the
128 MiB kernel heap, not total physical RAM. Up to 60 samples are shown;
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
writable Voryael FS. Missing or unsupported sort settings use ascending ID.
Ctrl+F filters names; Enter keeps
the filter and Esc clears it. Disk counters are successful 512-byte PIO
sector transfers since boot, including metadata I/O.

**Window snapping:** Ctrl+Alt+Left/Right fits the active window to half the
work area. Ctrl+Alt+Down or the titlebar restore control returns it to its
previous bounds.

**Control Center:** press F3 or click the dock clock. Open Settings or Display,
use session power actions, or inspect the last eight notifications. Dismiss
latest or clear history. Clearing history, logging out, restarting and shutting
down open a confirmation panel. Click Confirm or press Y; Esc cancels.
Volume control is unavailable. Logout clears both
notification history and the clipboard.

**Screenshot:** press **F10** to save the desktop, including the pointer, to
the root of the mounted Voryael FS volume. Press **F3** for the notification
with its filename (for example, `/Screenshot-0001.qoi`) or a save error.
Captures use lossless QOI at the guest resolution and never replace an
existing file. Explorer's **F5** refreshes the listing.

Right-click empty desktop space for Terminal, File Manager, Settings, About,
or Refresh. Use Up/Down and Enter, or click an item; Esc dismisses the menu.
In Explorer or Monitor, click **Help** in the title bar or press **F1** to
show keyboard shortcuts for that window.
Press **Esc** or **F1** to return. Elsewhere F1 opens Launchpad; **Shift+F1**
opens it from either app as well. On short displays, wheel over the application tiles to
reveal the remaining rows; the search box and session buttons stay in place.
Arrow keys also bring the selected tile into view. Hover dock icons for labels. The clock and date use firmware
time; `--:--` indicates an unavailable RTC. Hover over the clock for the
full date (`YYYY-MM-DD`). The tooltip updates when the date changes.

Use titlebar controls to minimize, maximize/restore or close windows. Drag
the titlebar to move a window; drag its resize handle to resize. Clicking a
running dock icon focuses/restores it, or minimizes the active window.
Closing the focused window returns to the most recently focused visible
window. Closing a background window leaves the active window in front.
Alt+Tab / Alt+Shift+Tab cycle applications. About shows release metadata,
boot mode, memory and available display/pointer information.

## Voryael Explorer

![Explorer in grid view, with folder navigation, file-type labels and a marked file](nebula-explorer.png)

The launcher still accepts `file`. Click **+** or press Ctrl+T to open a directory tab. Ctrl+Tab /
Ctrl+Shift+Tab switches, and Ctrl+W closes one (up to four). Click a breadcrumb
or use Alt+Left/Right for per-tab back/forward history. Wide browse windows
show a Locations sidebar with the volume root, subfolders from the listing, and
recent folders from the active tab. Ctrl+F filters the current folder by name on Enter;
Esc or the highlighted **Clear** button clears the filter. Click **Name** or **Kind** to sort; click the active
header again to reverse direction. Grid/List or Ctrl+G changes the view.
The active tab's view, sort column, and direction are remembered on writable
Voryael FS, including after reboot.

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
Navigate to another directory and press Ctrl+V. Copy accepts files up to
256 KiB; moving preserves the inode, including directory contents. Each item
commits atomically. A collision stops the batch without overwriting; the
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

Esc or the window close control asks before losing unsaved changes:
**S** saves and closes, **D** discards, **Esc** cancels. A failed save retains
the draft. Desktop session actions also stop for an unsaved draft; resolve it
then retry the session action.

Documents are limited to 4 KiB of printable ASCII and LF newlines. There is no
Unicode editor or undo history. File copy is limited to 256 KiB.

## Installed sessions

On an installed disk, sign in with the username and password chosen during
setup. Open **Disks** from Start to inspect the ATA model, serial, capacity
and validated GPT ranges. Disks has no format or erase button.

Use **Super+L** or `lock` in Terminal to cover the desktop and suspend
interactive dispatch. Only the current account can resume it. Use Log out
to end the session; after reboot, another account can sign in to its own
private desktop volume. The separately named Live developer image has no
account database or login screen.

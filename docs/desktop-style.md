# Desktop style and widget contract

The writable profile's `voryael.prefs` retains the ZP prefix. Version 6 uses
the first 17 bytes of version 5 with the version byte changed, followed by
these unsigned bytes in order.

| Field | Accepted values |
|---|---|
| Glass | 0 off, 1 subtle, 2 balanced, 3 strong |
| Alignment | 0 center, 1 start, 2 end |
| Inset and panel radius | 0–16 and 0–32 logical pixels |
| Layout | 0 floating, 1 tiling, 2 hybrid |
| Gap and outer margin | 0–48 each |
| Wallpaper accent | 0 manual, 1 sampled |
| Widget | 0 none, 1 clock, 2 system |
| X and Y | Two little-endian u16 coordinates, clamped during layout |
| Profile | 0 custom, 1 Signature, 2 Glass, 3 Tiling, 4 Minimal, 5 Performance |
| Overview binding | 0 Super+Tab, 1 Super+O, 2 Super+G |

Byte 4 is the wallpaper ID. The gallery cycles in the following order:
Lone Pine (2, default), Dunes (0), Frost (1), City Rain (3), Peaks (4),
Onyx (5). The first three IDs replace Meridian, Landscape and Gradient
respectively. ZP1–4 accept 0 and 1; ZP5–9 accept 0–5. Older readers can
reject a profile saved with a new ID. Record lengths stay unchanged.

The wallpaper sampler selects a chromatic sample and lifts dark channels.
It supplies the seed for the active palette. Monochrome images without
a sufficiently chromatic sample use the default dark theme accent.

## Pulsar extension and exchange

ZP v7 is 74 bytes. It retains the v6 field offsets and appends the 42 bytes
of `gui/voryael-ui/src/style.rs::Details`: edge, thickness, length step,
hide mode, opacity step, corner radius, border width, stiffness, damping,
widget size, saturation, brightness, icon mode, shadows, five launcher IDs
(a permutation), seven window rules and sixteen optional lowercase ASCII
Super bindings (zero means unbound). The original widget field gains values
3 storage, 4 wired network and 5 workspace. Preset 3 selects Ultra.
Defaults still use v5; styles that need only v6 use v6.

`one.vtheme` through `four.vtheme` and `share.vtheme` accept a 39-byte VT1
record: `VT`, byte 1, accent index, preset, reserved zero, first 14 Style
bytes and first 19 Details bytes. Import validates before preview. It does
not transfer keys, rules, reduced motion, wallpaper files or display modes.
Saving requires a new file. Delete checks the record and requires a second
activation. Cancel reverses visual changes, not explicit file operations.

### Advanced Afterglow records

ZP v8 is exactly 196 bytes. The first 74 bytes retain v7 offsets with
the version byte changed. New profiles use the shortest sufficient version.

| Offset | Bytes | Data in order |
|---|---:|---|
| 74 | 12 | Palette, surface tint, contrast, face, motion, duration (10 ms ticks), easing, lift, refraction, console colors, console wallpaper mix, icon gap |
| 86 | 28 | Seven little-endian u32 values: accent, background, panel, text, muted, line and inset. Zero inherits; otherwise RGB + 1. |
| 114 | 12 | DND, source mask, compact controls, optional edge (off/bottom/top/left/right), attached, hide, thickness, four module IDs (permutation), Explorer sidebar |
| 126 | 70 | Dock visibility, save geometry, two extra widgets (kind, size, u16 x/y), seven rectangles (u16 x/y/w/h, zero means unset) |

New exports are 79-byte VT2 records: VT1 layout with version 2 plus the
40 appearance bytes. Local policy, extra widgets, geometry and notification
settings do not cross this boundary. Lengths and fields are checked before
preview. Inconsistent custom contrast falls back to the chosen base scheme;
high contrast overrides custom colors. The contrast guard uses integer
approximation, not a compliance claim. Saving a preview to another free
slot duplicates it. There are four slots, not arbitrary filenames.

`desktop.vicons` is `VI`, byte 1, byte 7, then seven 32×32 row-major RGBA8
tiles: `terminal`, `monitor`, `settings`, `about`, `installer`, `browser`,
`files`. In **Themes & icons**, Ctrl+E exports `share.vicons`. On the host
run `python3 tools/icon_pack.py ART desktop.vicons` with matching PNG or SVG
filenames in ART (Pillow, plus rsvg-convert for SVG). Use `--extract` to
write PNGs to a new ART folder instead. Transfer the pack into the user's
volume root and reload. The guest accepts exactly 28,676 bytes; a missing
or invalid pack falls back to original artwork. Code and Photos retain their
own native masks outside VI1. No guest XML parser or executable plug-in is involved.

### Dock record

ZP v9 is exactly 237 bytes: the v8 layout with version byte 9 and this
local suffix. Fields are unsigned bytes. `gui/voryael-ui/src/dock/config.rs`
defines wire order, upper bounds and defaults; reject a malformed suffix
as a unit. The writer emits the shortest compatible profile. The v7 pin
ordinals 0–4 map to launcher IDs 0, 6, 1, 2, 3. Five-app permutations can
round-trip through VT1/VT2. Theme import preserves nonrepresentable local
pin sets and all dock-only overrides.

| Offset | Bytes | Data in order |
|---|---:|---|
| 196 | 9 | Unique launcher IDs: Terminal 0, Monitor 1, Settings 2, About 3, Disks 4, Browser 5, Explorer 6, Code 7, Photos 8. Pad the tail with 255. Unavailable entries stay stored but are omitted from the snapshot. |
| 205 | 6 | Icon size (24 + 4n), cross padding (4n), end padding (4 + 4n), tray, workspace switcher, output (auto/left/right) |
| 211 | 9 | Material (inherit/solid/frosted/liquid/custom), opacity tenths, blur, liquid intensity, refraction, shadow, border, indicator (line/dot/pill), reflection |
| 220 | 9 | Magnify, extra zoom (5% increments), motion (balanced/smooth/fast/disabled/custom), custom ticks, lift, launch, slide ticks, reduce motion, attention |
| 229 | 8 | Intelligent mode, hide fullscreen, edge delay ticks, badges, previews, show running, current space only, material icons |

Ticks are 10 ms. Shared edge, inset, radius, length, hide, thickness,
spacing and dock-enabled fields keep their v8 offsets. Custom opacity is
the requested tint; extremely different backdrops have a readability floor.
No window handles, images, jobs or animation state go into preferences.

## Built-in widgets

Three slots each support 224×100 to 368×148 logical pixels. The clock reads the RTC
at redraw with minute invalidation. The system card reads Monitor's scheduler
sample and kernel heap usage. It follows Monitor's interval and pause state
for CPU activity. Dragging writes the position on release. No external
module, WASM callback, file path, script, network request or capability token
can be supplied in the style record. This interface is limited to built-ins.

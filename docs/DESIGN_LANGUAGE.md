# Voryael Design Language

Voryael UI uses a quiet work surface, short accent lines to locate focus,
and one outlined selection per group. **Afterglow** is the theme. Pulsar
is the current development series codename.

**Lone Pine** is the default wallpaper. First run and Settings → Style cycle
through Lone Pine, Dunes, Frost, City Rain, Peaks and Onyx in that order.
Center each image and scale it uniformly to fill the surface. The 640×320
preview and the desktop can crop different edges. Keep the original colors;
the sampled accent affects controls. Limine has separate boot artwork.

## Surfaces and components

| Role | Token / treatment |
|---|---|
| Workspace | Cached artwork; no continuous wallpaper animation |
| Window | Default `#171622`; brighter title surface and accent-weighted perimeter on focus |
| Raised panel | Derived from background and text; separate sections with spacing rather than nested rims |
| Control | Tonal surface, 7 px corners; hover brightens and outlines the control |
| Selection | Tinted fill, foreground ink and an accent rim or rail; switches move the knob |
| Query / chart well | Palette-specific recessed surface; never filter client imagery |
| Text | Default `#F6F4FF` primary, `#C1BDD4` secondary; regular, compact and bold DejaVu masks |

`gui/voryael-ui/src/design.rs` resolves the six palettes and seven optional
RGB overrides. Keep text measurement and rasterization on the same face.
The terminal uses matching DejaVu Sans Mono weights in stable 10×20 cells.
The login clock has its own 32 px masks. Dialogs and desktop controls use
logical pixels; integer output scaling is a separate presentation operation.
High contrast uses solid materials. The desktop has no permanent refresh
diagnostic: Settings → Display remains the source for that information.

The desktop and setup use [Bibata Modern Classic](../LICENSES/Bibata.md)
with a black face and white rim. `tools/generate_ui_art.py` uses host
rsvg-convert and Pillow for 22×22 and 44×44 sprites in `kernel/src/pointer.rgba`.
The hotspot is (4, 1) at normal size and (8, 2) at double size. Clip
the sprite and damage rectangles at screen edges; never shift the tip.

Use an 8 px gap between related controls. Keep the title, value, and action
in that reading order. Settings tabs, Control Center actions and Search results
share control states; use the same rectangle for painting and hit-testing.
Search distinguishes applications, settings, files and folders by **text**.
On short windows, settings and notification history scroll within the body.
Decorative shadows are optional; the outline carries the panel boundary.

The shared code is in `gui/voryael-ui/src/`: `design.rs` defines state colors
and dimensions, `paint.rs` draws clipped rounded controls and panels with
cached corner distances, and `geometry.rs` describes half-open pixel bounds.
The kernel supplies the framebuffer, cached glyph masks, event routing and app
contents. These components require neither a display server nor floating point.

## Motion

The fullscreen installer and first run use a separate Slint software
surface. The adaptive dialog keeps a visible focus ring, labeled actions,
and text sizes of 16 px (compact), 18 px or 20 px (large). The wallpaper
preview uses the actual desktop renderer. The original spark artwork
and short dialog transitions stop moving with reduced motion. The
confirmation dialog opens with focus on Back. Read progress from the
deployment phase and its sector counts; omit estimates for unknown work.

Window bounds use four fixed-point springs with bounded tick catch-up.
`motion.rs` samples coverage against elapsed PIT ticks with ease-out,
linear or smooth interpolation. A target
change starts from the sampled value. Late frames skip ahead instead of
replaying missed steps. Window entry/restore, maximize/snap, the title focus
line, dock icons and the Search/confirmation panels use the same clock.
Launchpad slides up from the dock and slides back on dismissal. Its visible
tiles and session buttons move with their hit targets; the dock remains clear.
Tapping Start during either transition reverses it from its current position.
Drags are direct: grabbing an entering window takes over its displayed bounds.
Close and minimize remove the window immediately. Overview shows application
marks and scaled geometry over the wallpaper, never cached client contents.

| Quality preset | Scheduled frame ceiling | Balanced motion | Shadows |
|---|---:|---:|---|
| Balanced (default) | 60/s | 140 ms | On |
| Economy | 30/s | Immediate | Off |
| Fluid | 60/s | 200 ms | On |
| Ultra | 60/s | 200 ms | On, interpolated glass |

Smooth selects 240 ms, Fast 80 ms and Disabled immediate. Custom uses
the selected duration. Dock → Animations steps it by 20 ms, stored as
10 ms ticks. Reduced motion, Economy and safe graphics take priority.
Lift controls displacement, not frame rate.

Panel geometry is edge-relative. The same layout defines launcher targets,
tray, work area and reveal band. Window corner coverage applies to client
pixels and pointer targeting. Pinning changes stacking independently of
keyboard focus. Close/minimize transitions carry only an app mark.

The default floating dock uses a 10 px edge inset, 18 px corners and
36 px rounded application marks. A short accent line identifies the active
app, two strokes identify groups. Hover distributes extra width between the
focused mark and its two neighbors. Indicators remain anchored during lift.
The dock inherits the desktop finish by default; local Liquid Glass samples
the scene before the dock, bends the filtered image near the rim and adds
reflected color and a directional highlight. Use opaque fills in high contrast.

**Reduced motion** snaps to the end state in any preset. Safe graphics also
disables transitions, shadows and detailed artwork without overwriting the
saved choices. A ceiling is a scheduling budget, not the display refresh
rate: there is no hardware VSync or GPU compositor. When a transition has
settled, input, caret, clock and live app updates drive further frames.

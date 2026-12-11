# Voryael Design Language

Voryael UI uses a dark instrument-panel layout: a quiet work surface, short
accent lines to locate focus, and one bright selection per group. **Afterglow**
is the theme. **Meridian**, the default wallpaper, draws two sets of orbital
contours at the actual display resolution. The Nightfall landscape and the
gradient remain selectable. Eclipse is the OS series codename.

## Surfaces and components

| Role | Token / treatment |
|---|---|
| Workspace | Cached artwork; no continuous wallpaper animation |
| Window | Ink `#12192A`; brighter title bar and a short growing accent line on focus |
| Raised panel | `#182130` with a one-pixel `#283546` rim and 12 px corners |
| Control | `#1E2836`, 7 px corners; hover brightens the surface and outlines the control |
| Selection | Solid user accent with ink text; use an explicit value label for toggles |
| Query / chart well | Recessed `#111923`; keep the graph or query distinct from its panel |
| Text | `#F2F4FF` primary, `#B3BED4` secondary; monospaced cells for terminal output |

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

`motion.rs` samples a quadratic ease-out against elapsed PIT ticks. A target
change starts from the sampled value. Late frames skip ahead instead of
replaying missed steps. Window entry/restore, maximize/snap, the title focus
line, dock icons and the Search/confirmation panels use the same clock.
Launchpad slides up from the dock and slides back on dismissal. Its visible
tiles and session buttons move with their hit targets; the dock remains clear.
Tapping Start during either transition reverses it from its current position.
Drags are direct: grabbing an entering window takes over its displayed bounds.
Close and minimize remove the window immediately.

| Preset | Scheduled frame ceiling | Transition | Shadows |
|---|---:|---:|---|
| Balanced (default) | 60/s | 140 ms | On |
| Economy | 30/s | Immediate | Off |
| Fluid | 60/s | 200 ms | On |

**Reduced motion** snaps to the end state in any preset. Safe graphics also
disables transitions, shadows and detailed artwork without overwriting the
saved choices. A ceiling is a scheduling budget, not the display refresh
rate: there is no hardware VSync or GPU compositor. When a transition has
settled, input, caret, clock and live app updates drive further frames.

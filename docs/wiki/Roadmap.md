# Roadmap

This page lists planned work only. Items here are **not** claimed as working;
see [Status](Status.md) for the verified baseline.

## Near term

1. **Networking** — qualify the [Intel Gen3 port](../wifi.md) on the
   Dell AX211, then AX210 and SO/HR AX201. Expand hypervisor coverage
   and evaluate routed IPv6 beyond link-local service.
2. **Device coverage** — qualify physical xHCI, VT-d and AMD-Vi, and extend
   remapper support beyond the tested Q35 profiles. See [Drivers](Drivers.md).
3. **Scheduling** — reduce short handoff costs and allow independent
   process groups to make progress while another group services a fault
   or waits for a broker ([Scheduling](Scheduling.md)).
4. **Memory** — reduce [first-touch costs](../overhaul-progress.md#first-touch-and-handoff-costs)
   and fragmentation, and extend file-backed paging ([Memory Management](Memory-Management.md)).

## Medium term

5. **Storage** — expand asynchronous completions and power-loss tests
   on the ext4 installation path. Extend offline conversion to preserve
   enrolled signing roots, rollback state and installed package sets.
   See the [remaining storage work](../filesystem-overhaul-progress.md#remaining-production-gates).
6. **Native userland** — extend granted IPC beyond boot families and
   foreground pipelines. Move more desktop services to private
   address spaces ([Userland](Userland.md)).
7. **Window management** — qualify mixed-scale desktops on physical outputs
   ([Graphics](Graphics.md)).

## Longer term

8. **Native GPU mode setting** — requires proprietary GSP firmware and hardware
   not available in this environment; `nvidia.rs` currently only probes
   ([Drivers](Drivers.md)).
9. **Power** — validate battery and thermal readings on real embedded
   controllers and qualify firmware sleep and resume beyond software S0.
10. **Freestanding image link** — qualify boot media linked from the
    separately compiled `x86_64-unknown-none` variants.

## Guiding principle

Documentation must describe only implemented, verified features. Items are
moved from this page to [Status](Status.md) only after they are built, tested,
and boot-verified.

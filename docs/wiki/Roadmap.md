# Roadmap

This page lists planned work only. Items here are **not** claimed as working;
see [Status](Status.md) for the verified baseline.

## Near term

1. **Networking** — qualify the [Intel Gen3 port](../wifi.md) on the
   Dell AX211, then AX210 and SO/HR AX201. Expand hypervisor coverage
   and evaluate routed IPv6 beyond link-local service.
2. **Device coverage** — qualify physical xHCI and VT-d, additional
   remappers and AMD translation. See [Drivers](Drivers.md).
3. **Scheduling** — reduce short handoff costs and coordinate faults and
   brokers for parallel threads within a shared root ([Scheduling](Scheduling.md)).
4. **Memory** — reduce [first-touch costs](../overhaul-progress.md#first-touch-and-handoff-costs)
   and fragmentation, and extend file-backed paging ([Memory Management](Memory-Management.md)).

## Medium term

5. **Storage** — expand asynchronous completions and power-loss tests
   on the ext4 installation path ([Filesystems](Filesystems.md)).
6. **Native userland** — extend granted IPC beyond paired boot services
   ([Userland](Userland.md)).
7. **Window management** — qualify mixed-scale desktops on physical outputs
   ([Graphics](Graphics.md)).

## Longer term

8. **Native GPU mode setting** — requires proprietary GSP firmware and hardware
   not available in this environment; `nvidia.rs` currently only probes
   ([Drivers](Drivers.md)).
9. **Power** — add live battery telemetry and qualify suspend/resume.
10. **Freestanding image link** — qualify boot media linked from the
    separately compiled `x86_64-unknown-none` variants.

## Guiding principle

Documentation must describe only implemented, verified features. Items are
moved from this page to [Status](Status.md) only after they are built, tested,
and boot-verified.

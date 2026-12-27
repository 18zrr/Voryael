# Voryael Architecture

## Overview
Voryael is a custom operating system built from the ground up with a monolithic kernel architecture. It's designed to be completely independent of existing Linux distributions or systems.

## Components

### Desktop scene and state

`gui/voryael-ui/src/dock/` implements the freestanding Noctalia-derived
snapshot and layout, animation math and bounded configuration. One native
`kernel/src/wm/dock/` instance follows a selected logical output. It resolves
catalog IDs against the window stack and active foreground surface before
painting. The stable rest row determines drag insertion and reserved space;
the sampled row drives both hit tests and paint. `start_menu.rs` shares pin
order. Explorer owns a separate navigation, transfer, tab and draft state
per window. The focused Explorer occupies the existing shell-facing state;
other states are parked by window slot and exchanged on focus.

A foreground surface commit gives the modal job the active indicator and
settles any outgoing Launchpad or focus transition at presentation. The
broker validates and copies the full RGBA image to reusable private storage
before swapping it into `wm/surface.rs`. The compositor combines changes
until the next refresh and repaints affected rows of the retained scene.
A new owner or background damage forces full composition. The broker parks
a pending key request. Dismissal restores focus from the retained
window stack. The overview resolves its covered dock before revealing the
workspace, avoiding a second slide over the returning desktop.

The dock restores a bounded, pre-overlay underlay for isolated motion.
Client damage, scene motion, incompatible overlays or a missed allocation
fall back to the full compositor. The icon cache contains only rasterized
marks. A separate `GlassCache` compares live backdrop pixels before reuse.
Browser previews read its committed frame directly. Lock and logout revoke
the overlay, caches, captures and animation state.

The Terminal caret retains the two columns of glyph pixels it covers.
The compositor checks visibility and the retained pixels before changing
those columns, updates any overlapping dock underlay and composites the
pointer once. Other scene damage or an uncertain underlay triggers a
normal repaint. The system console and window compositor run in the
kernel. The installed Terminal, Code, Photos and Servo Browser render
through their respective private process surfaces.

The compositor in `kernel/src/wm.rs` resolves `voryael_ui::design::Appearance`
once per style change. `wm/editor.rs` owns the temporary preview, `wm/prefs.rs`
the profile transaction, and `wm/panel.rs` the secondary bar and three widget
slots. The same logical rectangles drive painting, pointer hit tests and work
area reservations. Monitor supplies cached volume samples to the desktop.
Explorer advances a queued paste one file transaction at a time.
The graphical shell dispatches tab changes to `task.rs`, which owns the
command buffers. `framebuffer.rs` keeps per-tab grids, cursors and scrollback.

### Installed foreground processes

The installed kernel carries a read-only archive of system-package ELF
files. They execute at CPL3 with independent page tables. The BSP issues
up to 32 runnable stages on distinct eligible CPUs, joins the batch, then
processes effects in pipeline order. An empty/full pipe parks the reader/writer
until its peer makes progress. `shell_task` owns one `Foreground` and
advances at most 64 rounds or one timer boundary per turn. Nested Terminal
output requests advance a single child round. The compositor, Browser and
device service paths keep running while a foreground task waits. Reserved
keys can end the job; locking drops all its grants before authentication.
Disk access, display and networking remain in the kernel; document snapshots,
copied pixels, terminal endpoints and socket descriptors are scoped to a
launch. The [ABI and limits](docs/native-app-abi.md#installed-foreground-abi-v1)
are independent of both the boot service pair and the Linux ELF experiment.

One stage can present a graphical surface. Only the PID that committed
the current surface can request graphical keys. A nested editor holding
focus gets its key before the first stage's raw Terminal request. The
broker retains that raw request until it can be serviced. Pipe storage
and endpoint ownership are reserved together, and redirected output is
private until the destination transaction succeeds.

`native/background.rs` maintains a session table of independent pipelines.
The broker elects by weighted service and places one stage per eligible
group before assigning extra stages to spare APs. A worker owns the private
`Service` until it returns to kernel CR3. The broker gathers all outstanding
stages of that group before applying pipe results in order. Other groups
can continue. Cancel drains the group's mailboxes without publishing pending
redirections. A completion counter checked with interrupts disabled closes
the race between a wake IPI and idle halt. Receipts retain only output and
error information alongside scheduling counters.

### Document and request lifetime

`fs/lease.rs` publishes mount ownership under the registry lock. A
failed publication returns the backend for finalization after the guard
is gone. `fs/document.rs` captures the selected mount, directory and
file identity. Editor and foreground saves revalidate the destination,
permissions and original contents in a single volume operation. Explorer
transfers retire each completed entry from their queue. Browser binds
profile access and selected snapshots to the window's original account
lease. `native/browser_io.rs` stages document storage, URL and event
capacity before reading a document. The input queue advances only after
the client receives a complete event.

`native/completion/tickets.rs` assigns a ticket after reserving the
queue slot and its shared state. `native/inherit/backing.rs` reserves
shared ownership and the page vector before requesting frames. Partial
construction drops exactly the frames acquired. A bulk anonymous
discard invalidates supervisor aliases by table and reloads CR3 before
releasing backing. Guest page protections survive the discard.

### Installer and installed sessions

The ISO's `installer-media` kernel branches before filesystem mounts,
app launch and the desktop scheduler. Setup polls Ethernet for DHCP while
showing the wizard; installation is independent of the network. Its offline payload is
a 192 MiB GPT template built in private regular files. `partition::install`
maps it onto a blank 192 MiB–2 TiB disk using two small GPT buffers.
It expands the profile slots, shifts the ESP and root, and regenerates
both GPT checksums. `ERASE` scans every sector. `FRESH` checks only
installation areas on explicitly confirmed new media. Each profile's
checked ranges confine writes until cold readback. The kernel hashes the
immutable module while a second CPU, if available, locates boot selectors.
Contiguous transfers use a 64 KiB window. NVMe can overlap up to eight
disjoint commands; all completions precede each durability barrier. Setup reads
the payload back and closes both the profiles and system root before
publishing first-run eligibility. `setup/deploy.rs`
checks the embedded template digest, identity, exact layout and write
authorization. `setup/first_run.rs` replaces the pending record once using
JBD2 and an independent enrollment receipt. The installed kernel validates
the layout against capacity and the account-bound split. The separate
`installed-system` kernel accepts only its installed boot configuration.
It authenticates before mounting a user's private volume or starting any
interactive task. Disks reads identity and GPT metadata; native applications
never receive a disk handle. See [layout, trust boundaries and test
commands](docs/overhaul-progress.md#stage-installer-media-accounts-and-disks).

### Voryael Kernel

PCI enumeration probes all supported Ethernet functions and one selected
Gen3 radio before the setup/installed split. `net::Manager` owns one smoltcp
interface and socket set per registered NIC. VirtIO-Net MSI-X and 82574L
MSI can notify the BSP on vector 83. Bounded descriptor processing runs
outside the ISR, with polling fallback. `net::poll` services Intel firmware
before taking the socket lock. MSI vector 82 signals progress; firmware,
authentication and recoveries stay in BSP context. A radio enters the
registry after firmware initialization and exposes Ethernet frames only
after association and required key installation. On loss, the manager
withdraws the affected addresses, routes and DNS servers and aborts its TCP
streams. Existing application descriptors remain scoped to their NIC.

Checked, page-owned physical allocations back the NIC
rings, firmware and packet buffers. Drivers stop bus mastering before
releasing device-owned queues. No Linux networking or compatibility layer
runs in Voryael. See [the port and hardware gates](docs/wifi.md).

xHCI services
Bluetooth USB commands on EP0 and events on interrupt IN in BSP task context;
each slot owns its scan state, timeout and DMA buffer until detach. See
[radio transport and current limits](docs/wifi.md).

- **Language**: Rust (with inline assembly where needed)
- **Architecture**: x86_64
- **Type**: Monolithic kernel 
- **Memory Management**: Custom allocator with paging support
- **Scheduling**: BSP desktop tasks and per-CPU native queues, with PIT
  preemption on the BSP and local APIC timers on secondary CPUs

### Filesystem
- **Installed**: separate ext4 system and account volumes with checksummed internal JBD2.
- **Live and Try**: sparse RAM-backed ext4 by default. Live can select one
  prepared USB volume; development disks opt in to a local profile.
- **Boot and external media**: Limine, ISO9660 and a FAT32 ESP. Foreign
  volumes are available through separate, bounded adapters.

`kernel/src/fs.rs` resolves a mount name to a reference-counted lease and
releases the registry lock before entering a per-volume transaction.
Detach removes the name and then revokes that particular backend. A
remount cannot redirect an old lease. Devices use partition-relative
512-byte sectors. Ordered device flushes delimit JBD2 commits,
home writes and journal clear. A separate FAT32 redo log is restricted to
explicitly provisioned volumes. NTFS and external ext4 have read-only
block adapters. See the
[mount contract and format limits](docs/wiki/Filesystems.md).

`AccountVolume` extends `FileSystem` for trusted desktop and application
brokers. `PrivateProfile` owns a UUID-checked ext4 mount and exposes only
its account subtree. The kernel supplies identity, time, bounded I/O and
controller flushes. The native `no_std` core implements standard on-disk
metadata, a bounded clean cache and full-data JBD2 with immediate
checkpointing. Failed writes and syncs retire the writer; unmount consumes
the mount before shutdown of its controller. `SystemRoot` confines UID 0
to fixed system paths. The login broker reads `/etc/accounts` from this
mount; the updater stores signed banks in `/var/packages`. Neither system
path is exposed in the desktop namespace. Independent dual receipts
select the active package bank; the host boot update publishes an entire
verified disk candidate. See [recovery order](docs/filesystem-overhaul-progress.md#journal-cache-and-recovery).

### PCI, USB and block I/O

Controller locks serialize xHCI and NVMe queues. `kernel/src/pci/device.rs`
sizes an assigned memory BAR once with address decoding disabled and restores
it before mapping. `pci/aperture.rs` checks the entire physical decoder
against RAM, protected boot ranges and prior claims, including when a driver
maps only a prefix. `pci/mmio.rs` adds supervisor-only uncached NX pages to
a 1 GiB window on demand. Register addresses remain stable. Both drivers use zeroed,
page-aligned physical frames for DMA. A controller without 64-bit addressing
must receive frames below 4 GiB. One MSI-X table entry in BAR0 or one MSI
targets the BSP; the interrupt handler counts the message and forwards a
wakeup to any armed AP. Waiters recheck the ring with IRQs masked before
`sti; hlt`. Drivers consume completions in task context, with bounded
polling when interrupts are unavailable. `smp/deferred.rs` publishes owned
requests through typed slots on eligible APs. Storage work requires two
deep stacks; a busy AP is excluded from new user placements. A ticket moves
from queued to submitted exactly once, and remains cancellable until claim.
Independent queues can advance in parallel, subject to volume serialization.

`kernel/src/xhci/` handles root ports, a single external USB2 hub level,
boot HID input, and bulk-only storage. General USB block access is read-only;
installer-media alone has a fixed-sector USB preference writer.
`kernel/src/block.rs` routes the fixed filesystem regions to ATA, the
selected NVMe namespace or ICH9 AHCI port 0. `kernel/src/ahci.rs` maps
BAR5, submits a single DMA command at a time and requires FLUSH CACHE EXT.
Boot never formats a disk. A transport timeout stops the controller and
retains its DMA pages; an uncertain write is never retried on another target.
See the [hardware ledger](docs/overhaul-progress.md#stage-xhci-and-nvme).

### Voryael Graphics and UI
- **Name**: Voryael UI
- **Design**: [Voryael Design Language](docs/DESIGN_LANGUAGE.md), Afterglow dark theme
- **Rendering**: Framebuffer graphics initially, Vulkan support planned

### Applications and tools
- **Primary**: Custom applications written in Rust or C
- **Compatibility Layer**: Future support for Linux applications via Proton/Wine
- **Voryael Installer**: `compile_oobe.py` lowers Chromium OOBE screen,
  step, event and localization bindings to Rust. Slint renders the native
  port of the adaptive and loading dialogs on both boot paths. A single
  BSP event loop services native keyboard/pointer input,
  PIT timers and software-renderer damage on the Limine framebuffer. See
  [platform, storage and licensing boundaries](installer/slint/README.md).
  Try Voryael drops setup and starts the desktop on a fresh RAM volume.
- **Voryael SDK**: the freestanding native v1 app header and example.
- **Voryael Updater**: a host manager verifies and stages a whole candidate VM
  disk. The installed kernel can independently review the signed release;
  promotion atomically replaces the stopped image after a successful trial.
- **Voryael Packages**: the installed kernel verifies bounded catalogs into
  alternating storage banks. Owner-only commits publish read-only package
  files without modifying either private profile. Signing is a host tool.
  See [update formats and operator steps](docs/updater.md).

## System Structure

```
voryael/
├── ARCHITECTURE.md         # This file  
├── ROADMAP.md              # Development roadmap 
├── DEVELOPMENT_RULES.md    # Coding standards and rules
├── INTERFACES.md           # Component interfaces
├── STATUS.md               # Current status of development
├── DECISIONS.md            # Design decisions log
├── boot/                   # Bootloader configuration  
│   └── limine.cfg          # Limine bootloader config
├── kernel/                 # Kernel source code  
│   ├── src/
│   │   ├── lib.rs          # Main entry point and initialization 
│   │   ├── memory.rs       # Memory management
│   │   ├── paging.rs       # Paging implementation
│   │   ├── interrupt.rs    # Interrupt handling
│   │   └── diagnostics.rs  # Diagnostic/logging functions
│   └── Cargo.toml          # Kernel build configuration  
├── drivers/                # Hardware driver implementations
├── filesystem/
│   └── storage/             # Native ext4/JBD2, VFS and external volumes
├── userland/               # User-space applications and tools
├── libraries/              # Shared libraries
├── gui/
│   └── voryael-ui/          # Graphical environment
├── tools/                  # Development tools
├── tests/                  # Test suite
└── docs/                   # Documentation  
```

## Kernel Components

### Platform ownership and SMP

On a normal Limine boot, `acpi/madt.rs` checks enabled local APIC/x2APIC
records in a checksummed MADT. `smp.rs` matches UIDs and APIC IDs against
the Limine MP response and releases up to 31 APs. Each CPU owns a GDT,
TSS, IDT, GS save area, 64 KiB privilege stack and 16 KiB emergency IST1
stack. The BSP allocates one exclusive 4 KiB IDT per admitted AP from
the physical pool, copies the boot gates and retains the page until
reset. A failed allocation stops admission before releasing that AP.
The IDTR points into the supervisor NX direct map. The two BSP slots in
the worker window remain unmapped. APs switch to the private kernel CR3 and two guarded worker
stacks (32 KiB each, extended to 128 KiB on storage workers). Native
builds back AP1 statically and admit more pairs according to free memory,
up to one pair per 64 MiB with a minimum of one for SMP. One publication freezes
the dense logical CPU set after startup.
`nosmp`, safe graphics, recovery and PVH retain a BSP-only path. AP
startup and TLB acknowledgement timeouts are fatal: memory cannot safely
be handed back with an unresolved reference.

Platform order is ACPI → local APIC and MP → IOAPIC or PIC → PCI scan →
remapping policy → wireless, USB and Ethernet discovery. This precedes
installer dispatch. Device messages target the BSP. APIC vectors 240–243
implement wake, range invalidation, local quantum and reschedule. A stopped one-shot timer and
`sti; hlt` park an idle AP. The BSP retains PIT mode 2 for input and ABI
ticks. `timer.rs` separately selects invariant TSC with a known CPUID ratio,
validated 64-bit HPET or PIT, and anchors realtime to the RTC. ACPI fixed
events are handled outside interrupt context with the unsaved-draft check.
SMBIOS inventory describes design capacity and nominal temperature. The
optional Intel digital sensor reports thermal **margin**, not temperature.

`smp/work.rs` lends one exclusive `Send` actor to each available CPU. It
balances eligible APs by completed groups of eight slices, preserving
locality for short exchanges. A placement conflict waits for a later wave.
The AP publishes completion before briefly checking for another loan.
Sequentially consistent publication and a final queue check protect the
transition from polling to interrupt-driven sleep. Native and compatibility groups can run several threads of
one address space simultaneously. CPU-local lanes switch on RSP0 under
one CR3, saving FS and extended state. A broker request interrupts peers.
The BSP joins them on kernel CR3 before copying data, changing mappings,
reconciling concurrent faults or delivering signals. The sole BSP lane
can service bounded operations itself. Stopped threads can migrate. This
is a scoped scheduler; independent applications still need a launcher.
Monitor reports BSP task residency; use `kstats` for AP activity.

`native/service_loan.rs` handles independent execution of installed
background stages and children of the paired IPC services. Each mailbox
transfers sole ownership of a boxed `Service`. A returned root has already
left its user page table. An atomic count of uncollected returns closes
the gap between testing readiness and halting the broker. The broker owns
the process lease and all endpoint, file and device permissions throughout.
Cancellation collects the stopped root and charges its last slice before
releasing the lease. A discarded system call has no broker side effects.

The two original IPC peers still join before the broker changes a grant.
Their children have no grants, so a child can continue while a parent
executes another call. Both families share one oldest-eligible election.
For each available CPU, `Pair::advance_children` scans the bounded child
lists, keeps a sole eligible CPU free where possible and prefers a remote
CPU for flexible work. The BSP can run one local slice. A COW fault needs
only the faulting root to stop: every other view of that frame is read-only.

The first native boot family operation hands the root group to
`native/family.rs`. Each member owns a group, inbox and independent CPU
service clocks. Placement considers constrained threads across all members
before flexible ones. A CPU requested by just one address space advances
its service floor through the same election on a single candidate. Only
contested CPUs need a candidate list. Each occupied CPU elects a weighted address space,
then its local lane selects a thread. All loans join before the broker
handles shared bytes, waits, mapping changes or process exit. Termination
releases resources and parental authority immediately; only an owned
status and identity survive until wait. A root exit tears down its tree.

The native thread owner takes usage snapshots after the lanes return their
register files. A live thread supplies its current counters. A joinable
exit copies affinity, elapsed TSC, migrations and slice count into the
result slot before the register storage can be reused. Detached exits and
successful joins release that slot. The result carries no user addresses.

`native/lane.rs` owns the CPU-local run queue and saves the outgoing FS,
extended state and user frame before electing a successor. Compute-only
native boot roots can retain remote queues for up to four PIT ticks,
including a queue pinned entirely to an AP. The BSP publishes one absolute
end for all participants, capped by the launch deadline. Expired loans
return without entering user mode. A pending broker operation, exit or
exhausted trap allowance can end a multi-CPU interval early. Each AP
checks the stop flag on a full trap. `native/peers.rs` orders CPU
admission and stop requests through one atomic word. A late arrival
that observes stop or expiry skips the election and forces short service
on the next dispatch. CPUs join on kernel
roots before the broker changes aliases, grants or ownership.

An ungranted family may retain its placement after a compute turn if
every live member wins every requested CPU and can renew. A multithreaded
ELF launch must have no outstanding timer alarm or blocked broker work.
Count live ELF contexts before lending them. Only a sole survivor can
take the direct pipe path; parked peers still count. A fully drained
pipe resets its offset to the start of its aligned 4 KiB buffer.

Under joined ownership, a vector wait reserves its entire FIFO space,
compares the words and retains resolved keys and original indices.
Slot flags suppress duplicate completions. A single expiry sweep removes
interrupted and timed-out groups. The ELF signal broker keeps a pending
mask per target and a bounded queue of payloads indexed by stable TID or
the process. A synchronous receive commits after successful copyout.

An idle BSP waiting for scoped work spins briefly, publishes its waiting
state, rechecks pending work with interrupts disabled, then uses
`sti; hlt; cli`. Each completing AP checks for waiters on both sides of
completion publication. The mailbox outlives the job; the AP cannot touch
the borrowed job after publishing completion. The 300-tick join bound
is independent of the boot process's `max-run-ticks` budget.

`scheduler.rs` charges bounded, weight-scaled service to the outgoing
entity. Tasks at or below runnable weighted-mean service are eligible;
earliest virtual deadline wins with rotating ties. Wakeups retain debt but
do not accumulate unlimited credit. Desktop and thread schedulers measure
residency on their owning CPU. Native broker pauses are excluded. The two
worker lanes use equal local timer requests. CPU placement considers
hard masks, occupancy, SMT siblings, CPUID hybrid class and locality.
Ineligible or sleeping tasks
are not chosen to fill idle time.

`smp/topology.rs` decodes CPUID locally. The published scheduler layout
groups siblings, packages and available core classes. Hard affinity and
minimum load take precedence over placement preferences. A shared load
record accounts for placements already made in this dispatch. In boot
thread groups and fork families the planner follows augmenting paths
from crowded queues to unused eligible CPUs. A path moves only planned
targets. It preserves occupancy along the path and recomputes demand
across address spaces before any CPU receives a register file. Per-CPU
idle accounting closes each HLT interval on the first interrupt. Explicit
sampling uses a generation-tagged IPI; the panel reads passive BSP data.

`scheduler::Wave` admits at most one service per available CPU. Scoped
requests, paired children and installed background stages store indices
until placement ends. A new request may move earlier winners along an
affinity path ending at a free CPU. Starting at idle CPUs and following
the reverse edges gives the mask of CPUs still open to contenders. This
keeps impossible requests out of fair elections. Only publication transfers
an address space, and collection retains the broker's callback order.

### Mapping and physical ownership

The Limine handoff root is still in use by starting APs. The BSP builds
its own supervisor root, omits the low identity map, makes the direct map NX
and splits its large leaves over kernel text and rodata to remove write
aliases. RX code, read-only data, writable requests and RW data have separate
ELF loads. Limine randomizes the relocatable kernel and direct map. The
bootstrap, kernel task, RSP0 and IST1 bottom guards are absent from both
the private kernel image and the direct map. CR0.WP is on, SMEP/SMAP
depend on CPUID, and user copies use validated supervisor aliases. PGE,
PCIDE and FSGSBASE stay off. Slot 506 holds the virtual heap, 508 uncached
MMIO and 509 the APIC and worker stacks. Native supervisor aliases prefer
507, then vacant high-half slots below 506. Each PDPT supports 512 windows.
The kernel and only the owning groups retain its PML4 entry. Removing the
last window unpublishes the entry and flushes before releasing the table.

Direct PVH entry has its own boot contract. `startup.s` switches to a
512 KiB stack in the linked image's BSS. `page_table.rs` retains the low
4 GiB identity map and prepares one absent leaf at virtual 4 GiB, backed
by a linked, aligned page on the first fault. This text-only probe has
no Limine memory map, AP handoff or general frame pool.

The BSP starts COM1, discovers the display through the entry mapping and
selects one on-screen console. VGA text at physical `0xb8000` is the
fallback when no linear framebuffer was found. Graphical boots use the
recovery renderer or the current Terminal tab. Console output never
needs the framebuffer mapping lock to decide which display is active.

`memory::Layout` sizes metadata from disjoint whole-page Limine intervals.
`paging.rs` permanently excludes that prefix from its largest span. Each
physical 4 MiB zone has an order-0..10 buddy tree and checked 16-bit reference counts.
The cap is 16,384 zones (at most 64 GiB); holes and fragmentation reduce
usable capacity. Logs separate metadata, unmanaged and available pages.
`paging/pool.rs` divides the zone metadata across 32 cache-line-aligned
banks. CPUs rotate over the banks populated at boot. An allocation first
tries eligible locks without waiting, then queues in ticket order if a
busy bank could satisfy the request. Both passes respect the device's
last addressable byte. A token records the
bank, local zone, page and order. The bank lock owns the tree and reference
counts, while one atomic page count enforces the native-window reserve
across banks. The bootstrap heap is 4 MiB. Per-CPU 512 KiB arenas hold
reclaimable slabs and a coalescing first-fit allocator. Allocations over
128 KiB use an 8 GiB guard-separated window. Aligned 2 MiB leaves are
preferred; tails and fragmented runs have 4 KiB leaves. Retired spans
retain their backing through the shared invalidation acknowledgement.

`Frame` owns a 4 KiB page. `allocate` clears it; `private` requires the
owner to initialize it before publication. Native and paired service fork
share private pages read-only; write faults copy or promote the last owner.
A 512 MiB native window owns 64 KiB chunks. An isolated page stores its
offset and frame directly, including across fork. A second page allocates
an ownership table before either owner moves. Retirement can collapse
the table back to a single frame. A fully reserved, aligned, untouched
writable interval can acquire a dense `Extent` on first write. The
fallback handles a fragmented pool and a low frame reserve.
Partial discard can split dense physical ownership without moving data.
A live bitmap tracks each chunk. Reserve
every needed run before publishing changes. Clear new bytes before exposure.
Leave 4 MiB for other frame consumers. V1 anonymous reads can alias immutable
zeros; fault-around stops at a protection change, private page or hole.
After a fully dirty 64 KiB interval, a space without a swap pager may
populate up to three more intervals beyond the faulting one. This requires
32 MiB of free frames and stays within the current page-table leaf.
Pager-backed spaces retain the single-interval limit even before the
first eviction. This keeps later reservations out of the eviction set.
Retire user and supervisor translations before freeing a backing run. Large
local retirements reload CR3. Large user stacks start with 16 private
pages and immutable zero aliases for the cold part. Stacks of up to
16 pages start with one private page. TLS is populated before admission.
On x86-64, whole private pages are cleared with `rep stosq` before
publication, without borrowing interrupted SIMD state.
ELF anonymous pages carry a distinct software bit so
discard cannot remove stacks or file data. Sparse temporary-file snapshots
reserve only populated pages before fixed replacement. Executable transitions
preflight private frames for every remaining zero leaf.

The compatibility broker holds a sorted list of shared file mappings
by virtual page. File entries pin pages of launch-local inodes. Descriptors
and aliases see the same RAM frame. A separate permission bit retains the
write ceiling through `PROT_NONE` and read-only transitions. The broker
reserves all missing pages before changing a fixed destination, detaches
both translations before reaping an inode and drops the supervisor window
before the namespace at process exit. File transfers stage aliased buffers;
large copy-outs use fragments of at most 4 KiB so a mutable slice cannot
name the same physical bytes twice. Waiters store both the matching word
and the virtual address used for revocation.
Shared anonymous entries own their own zeroed frames under the same quota.
`memfd` seals belong to the inode. An existing alias with permission to
upgrade to writable blocks the write seal even while inaccessible.

The joined file broker also owns readiness and descriptor timers.
`native/epoll.rs` indexes subscriptions by target description, poller
and registered fd. Each registration reserves a queue slot. Last close
unlinks the description's interests before reuse. Only a successful
copy-out consumes an edge or disables a one-shot subscription.
`native/timerfd.rs` orders armed, unreadable timers in a min-heap. After
the first expiration, a read computes elapsed periods in constant time
and rearms the next deadline. Broker visits service alarms; an idle
launch relies on the PIT for wakeups.

Each address space starts with a private three-page user root and one
supervisor directory. Reserve paired user and supervisor leaf tables and
backing metadata only for occupied 2 MiB regions. A failed preflight
preserves both directories. Explicit unmap trims empty pairs; stacks can
reuse table capacity. Fork copies populated hardware tables, demotes dense
backing to counted frames and removes write permission from both aliases.
Explicit segments hold independent page owners. Physical word identities
link waiters across their inherited mappings; unmap revokes local waits.

`native/mapping.rs` associates an immutable snapshot with an exact
profile grant. The joined broker installs read-only aliases and copies
modified pages individually. Only explicit sync can publish bytes through
JBD2. The ext4 cache coalesces aligned initialized reads through 64 KiB,
splitting at cached or pinned blocks. Clean eviction increments the fill
generation so that older misses cannot repopulate the LRU.

`native/swap.rs` implements optional private anonymous paging. Below
2,048 free frames the broker first tries heap reclamation and clean cache
eviction, then scans the address space using the x86 accessed bit. It can
evict up to 16 adjacent pages per fault. Each eviction writes a bounded
authenticated batch before removing aliases. Page-in authenticates before
publication and respects protection changes while a page is absent.
The pager owns an exact mount lease and a private key. Dropping it schedules
file cleanup in task context; a clean unmount also retires live paging files.
The pager allocates its index in reclaimable leaves, uses vacant slots in
ascending order and grows zeroizing transfer buffers on demand. On the first
swap creation of a new mount, ext4 checks versioned names and a transactionally
initialized recovery header against the account, UUID, inode, generation,
link count, mode and file ID before removing abandoned files. Unrecognized
entries are preserved. No key survives a reboot.

### Device and storage ownership

`pci/registry.rs` grows a sorted segment-zero registry of PCI functions,
starts, mastering and vector state. Initial probes recheck the cached
identity. Later enumeration, explicit rescans, remapper qualification and
the allocation failure fallback use live configuration reads. Owners
probe, service and stop hardware outside the registry lock.
On the qualified virtual Q35 topology, `pci/iommu.rs` installs a legacy
VT-d root or an AMD-Vi device table with one domain per DMA requester.
Only issued pages have identity IOVAs. Each requester owns its translation
root and subordinate frames. Allocation is fallible before any new branch
is linked. Empty branches, domain IDs and DMA pages are released only after
the relevant invalidation has completed.
`devices` distinguishes active translation from an unisolated platform.
See [DMA and failure contracts](INTERFACES.md#dma-and-block-completion).

Aligned ext4 reads and writes use bounded sector batches. The 16-entry NVMe
ring streams through up to eight independently owned pairs of PRP pages.
A validated completion frees only its own slot. Requests drain before a
flush. JBD2 groups consecutive payload and checkpoint blocks into transfers
of at most 64 KiB. Runs end at a wrap, discontinuity, repeated destination
or ordering boundary. All five durability flushes remain. Power-off
and restart drain deferred work, stop
networking, detach/flush filesystems and quiesce NVMe, AHCI, UHCI and
xHCI before firmware power control. Terminal shutdown paths explicitly
take ownership of touch and graphics because the caller never unwinds.

The PCI engine lifecycle distinguishes programming, live, stopped and
quarantined owners. A failed halt or drain keeps the controller's DMA
pages alive. Software S0 retires Ethernet, GPU and touch while retaining
the USB wake path and storage state. The BSP inspects the cycle bit of
the next xHCI event and the active bit of the next UHCI transfer in
owned memory on each wake. A completion or a 250 ms deadline invokes
the normal polling path. That path validates the original PCI assignment
before consuming reports or acknowledging events. A quiet ring therefore
cannot hide the loss of a controller indefinitely.
The desktop task owns the transition
and reauthenticates installed sessions. The fixed-register path checks
firmware descriptions against platform decoders; AML parsing cannot
perform arbitrary writes. See [power contracts](INTERFACES.md#power-and-session-boundaries).

### Fault reporting

Unexpected kernel traps and Rust panics bypass the console, heap and
filesystem. One CPU emits a bounded COM1 record; another CPU observing
the fatal flag in interrupt context halts. A trap records vector, masked
error/flags, CS and a kernel-text RIP when available. Rust panics record
the source basename and line, not formatted panic arguments. Up to eight
kernel code addresses are recovered from frame pointers within the current
mapped stack page. No GPR payload, CR2, user stack, heap or FPU bytes are
printed. An unavailable or damaged frame chain may produce an empty trace.
`readelf -n kernel.bin` identifies the matching linked kernel; pass the
recorded PCs to `addr2line -f -e kernel.bin` offline. Release builds may
resolve function names without line information.

A user fault has its own record and terminates only that process. The
legacy PVH demand fault remains recoverable only for a not-present kernel
data access to the designated page. `diagnostics/trace.rs` keeps 128 numeric
events and cache-line separated counters. The heartbeat watchdog records
a 500-tick stall without attempting recovery in an IRQ. With an explicitly
provisioned file-backed ivshmem page, `crash/store.rs` rotates two validated
records without filesystem I/O. See [the record layout](INTERFACES.md#crash-journal).

### Aurora runtime accounting and native desktop

The preemptible scheduler attributes timestamp-counter deltas to the outgoing
task on the boot CPU; a snapshot includes the current unfinished slice. Voryael
Monitor compares consecutive snapshots at a configured interval. Interrupt
and switch overhead are attributed to the interrupted/current task. These
are residency estimates, not instruction counts or per-core hardware counters.
The globally locked free-list allocator reports occupied bytes, including
padding. Disk statistics are read from mounted metadata without a disk scan.

Settings and Monitor are kernel-hosted clients of the compositor. Shared
chart rendering is in `voryael_ui::chart`; see the
[Aurora plan](docs/aurora-development.md) for desktop ABI dependencies.

In opt-in `voryael-app` mode (`zenapp` is an alias), a static ELF starts at CPL3 before the compositor is
initialized, using the runner's dedicated page tables and kernel trap stack.
Syscalls copy bounded buffers via the runner's mapping checks. Notification
history is a fixed-size kernel service shared with the later Control Center;
it does not require a framebuffer during posting. See the
[application ABI](docs/native-app-abi.md) for the supported interface.

On the graphical Live ISO, the desktop can launch the bundled Servo ELF at
CPL3. The window manager owns navigation controls and brokers input, framebuffer
copies, explicitly selected local documents and profile/download access. The
guest process owns DOM, script, layout and painting. Closing it returns its
physical extents to the kernel; see [Browser](docs/browser-port.md).
`process::Lease` tracks native and foreground jobs by non-recycled PID,
owner, parent and state. A partial launch drops its leases. The boot pair
uses a separate two-endpoint namespace with dynamically allocated,
waitable children and rotating batches of runnable child contexts.

### Graphics presentation

An installed session starts a private static PIE named `scene` under a
`Voryael UI` process lease. It plans launcher order, tiling on two outputs,
overview cells, workspaces and panel modules. The broker releases WM before
dispatch, validates the full reply and caches it only for matching inputs.
Rendering, input, window identities, grants and device control remain in
the kernel. Live and recovery share the allocation-free policy implementation
in `gui/voryael-ui/src/scene.rs`. Locks and shutdown retire the client.

The native compositor keeps its logical ARGB scene and cursor underlay in
RAM. Firmware presentation clips and copies into the boot framebuffer;
the opt-in secondary VirtIO backend maps logical damage into scanout pixels
and submits `TRANSFER_TO_HOST_2D` followed by `RESOURCE_FLUSH`. A single
BSP-owned split queue serializes fenced requests. Output reconfiguration
resets the device before reusing backing storage and rebuilds compositor
geometry after releasing the queue lock. The session lock returns to the
firmware console. A separate VirGL readback exercise owns its own context
and target; applications do not share kernel DMA memory. Tiling is a WM
geometry policy and uses the existing animation and input paths.

## Development Environment 

- **Target Architecture**: x86_64
- **Primary Language**: Rust
- **Bootloader**: Limine (UEFI compatible)  
- **Testing Platform**: QEMU virtual machine
- **Build System**: Cargo

This architecture provides a solid foundation for building the Voryael kernel while maintaining modularity and extensibility.

### Scrollable desktop

The hosted-testable no_std UI crate owns signed strip geometry, workspace
compaction, style decoding, spring integration and backdrop filtering.
The existing cooperative WM binds these to stable window slots and the
stacking order. Layout groups are separate from focus order. Each tiled
window keeps the original floating rectangle. Minimized windows retain their
workspace. Foreground ABI surfaces still follow the existing exclusive path.
`kernel/src/wm/wallpaper.rs` decodes the chosen embedded JPEG into a
temporary RGB buffer, then centers and scales it into the compositor's
wallpaper cache. Redraws reuse this surface. First run uses the same
renderer for its preview. Authentication constructs a fresh wallpaper
outside the desktop scene.
The installed lock can reuse the empty presentation allocation and drops
blur caches before running Argon2id. `kernel/src/touch.rs` polls optional
VirtIO contact reports in the cooperative shell. Input and GPU devices
use separate queues with shared PCI validation. The VirGL path uploads
damaged logical pixels and scales to the output resource. CPU scene data
remains available to the fallback presenter.
See [integration notes](docs/visual-overhaul-progress.md).

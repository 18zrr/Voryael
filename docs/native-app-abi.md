# Voryael x86_64 application ABI v1 (experimental)

The Voryael SDK's [`voryael.h`](../userland/include/voryael.h) exposes the
freestanding C interface. [`zenith.h`](../userland/include/zenith.h) and
the `zen_*` declarations remain supported for existing source.
[`system_info.c`](../userland/examples/system_info.c) is a complete example.
It reads kernel statistics and the release title, writes to the console,
posts a notification and exits.

ATA/NVMe selection and USB enumeration are kernel interfaces. ABI v1
programs continue to use their existing input and profile/file grants;
they receive no PCI registers, raw block handles or DMA pages.
Wireless management also stays in the kernel. ABI v1 offers no raw 802.11,
EAPOL, HCI commands, pairing keys or radio-control capability. Existing
network grants use the [native multi-interface stack](wifi.md), including
the Servo Browser. The selected interface is internal to each handle.

Graphics output selection and tiling do not change ABI v1. The window broker
still configures a software viewport and delivers viewport-relative input.
An output's scale is applied when presenting the composed image; a move
onto a 2× output does not double application pointer coordinates. There is
no application GPU context, command buffer, DRM handle or GL/Vulkan API.

Updater operations add no application syscall. The installed desktop alone
handles authenticated package selection and release review. Package ABI 1
identifies an x86_64 regular-file catalog, independently of the app ABI.
See [signed fields, mount and limits](updater.md#on-disk-and-wire-formats).

## Startup and exit

Build with `--features native-run`. Supply a Limine entry with the
`voryael-app` argument and a static x86_64 `ET_EXEC` or self-contained `ET_DYN`
ELF as its first module.
Existing `zenapp` entries and `zenapp-*` grant flags still work.
Existing call numbers and the calling convention are unchanged. The release
query now returns the current product title; clients should not use it as
an ABI discriminator. The native Browser's Rust target remains `x86_64-zenith`;
the separate `runelf` experiment retains its `/home/zenith` environment string.
This selects the Voryael dispatcher, separate from the `runelf` compatibility
dispatcher. No dynamic linker, libc, argv or environment is supplied. `_start`
receives an empty SysV-aligned stack and must call `zen_exit` rather than
return. Compile without the red zone. Static PIEs may use bounded
`R_X86_64_RELATIVE` fixups into writable loads, followed by GNU RELRO;
symbol resolution, an interpreter and relocations into TLS templates are
unsupported here. Code placement varies for PIE only. The main stack, heap
and anonymous region use independent randomized gaps when a seed is available.

`python3 tools/test_zenith_app.py` builds and boots the example, an app which
explicitly aborts, and a document/entropy/heap ABI test. All must reach the normal shell.
Requirements: the BIOS ISO dependencies, `cc`, QEMU and 2 GiB guest RAM.
Set `LIMINE_DIR` for a nonstandard installation. The test links its kernel in
a temporary directory.

## Calls

`syscall` on the executing CPU: RAX = operation; RDI, RSI, RDX and R10
are arguments. RAX holds
the signed result; RCX and R11 are clobbered. Errors: `-14` invalid buffer,
`-22` invalid argument, `-28` insufficient capacity, `-38` unknown operation.

| RAX | Wrapper | Result |
|---:|---|---|
| 0 | `zen_abi_version()` | `1` |
| 1 | `zen_exit(code)` | Terminates with an 8-bit status; never returns |
| 2 | `zen_write(ptr, len)` | At most 4096 console bytes; returns count |
| 3 | `zen_release(ptr, capacity)` | UTF-8 release title into writable user pages; returns bytes, no NUL |
| 4 | `zen_uptime_ticks()` | PIT ticks since boot (~100 Hz) |
| 5 | `zen_heap_bytes()` | Occupied **kernel** heap bytes, not app RSS |
| 6 | `zen_notify(ptr, len)` | 1–96 printable ASCII bytes to Control Center; returns 0 |
| 7 | `zen_document_read(dst, len, offset)` | Read at most 4096 bytes of an immutable launch-granted document. Returns bytes, 0 at/past EOF, or `-2` if absent. In `zenapp` mode only, add `zenapp-document` to grant module 1; module 0 is always the program. |
| 8 | `zen_random(dst, len)` | Fill up to 256 bytes with hardware random data; `-5` if the CPU source is unavailable/fails. No deterministic fallback or partial fill on error. |
| 9 | `zen_heap_grow(bytes)` | Append zeroed RW/NX pages and return their start. Nonzero multiples of 4096 only. Boot probes have a 64 MiB heap limit; the desktop Browser gets at most half the space between its ELF and stack, capped at 192 MiB. `-12` if insufficient. A failed request does not advance the heap. |
| 11 | `stream_poll()` | Yield to the kernel to service the NIC. Available to a boot app with an explicit `zenapp-network` grant. |
| 12 | `stream_connect(host, len, port)` | Start or poll one outbound TCP connection; retry with the **same** host and port after `-11`. Accepts IPv4 or a DNS name up to 253 bytes. |
| 13, 14 | `stream_send(src, len)`, `stream_recv(dst, len)` | Transfer up to 8192 / 4096 bytes respectively. May return a short count, `-11` for would-block, or zero at read EOF. |
| 15 | `wall_time()` | UTC seconds since the Unix epoch from the firmware clock, or `-1` if unavailable. |
| 16 | `stream_disconnect()` | Cancel the pending DNS query or connection and release the stream. The kernel also cleans it up on process termination. |
| 17 | `process_id()` | Positive ID assigned at process launch. Shared by all of the process's threads and stable across suspend/resume. |
| 20 | `thread_spawn(entry, arg, stack_bytes)` | Start at a mapped executable address with `arg` in RDI. Returns a positive thread ID or a negative error. Stack size 4 KiB–8 MiB. `max-threads` defaults to 512 per process, including the main thread and unjoined exited threads; address space and RAM may limit this further. |
| 21 | `thread_exit(value)` | Exit the calling thread, preserving one opaque return word for a joiner and releasing its worker stack and TLS pages. The last thread ends the process. Call 1 instead to terminate the entire process immediately. |
| 22 | `thread_join(id)` | Wait for and reap a joinable thread. Zero on success. A thread cannot join itself. |
| 23 | `thread_detach(id)` | Release the handle; the kernel reaps the thread on exit, or immediately if already exited. |
| 24, 25 | `thread_id()`, `thread_yield()` | Get the current thread's ID, or yield to another ready thread. |
| 26 | `wait_u32(address, expected, deadline)` | Atomically compare an aligned user word and park if equal. Deadline is an absolute PIT tick, `UINT64_MAX` for no timeout. Alignment (`-22`), readability (`-14`) and mismatch (`-11`) are checked first. A deadline at or before the current tick returns `-110` without joining the queue. Returns `0` on wake, `-110` on timeout. |
| 27 | `wake_u32(address, count)` | Wake at most `count` threads waiting for this address in the calling process; returns number woken. |
| 28 | `thread_join_value(id, out)` | As call 22, optionally copying the exited thread's return word to an eight-byte writable user buffer. `out = 0` discards it. |
| 29 | `thread_stack_info(id, out)` | Write two 64-bit words: lowest usable stack address and usable size of a live thread in this process. Excludes guard, TLS and alignment padding above the initial stack. `-3` for an unknown or exited thread, `-14` for an invalid output buffer. |
| 30 | `profile_open(name, len, flags)` | Open one file in `BrowserData` on the active account volume. Flags: write = 1, create = 2 (requires write), exclusive create = 4 (requires create). A nonnegative handle, including zero, is valid. `-16` if already open. |
| 31 | `profile_close(handle)` | Release exclusive access. `-16` while mapped or while I/O is pending. All handles also expire when the process exits. |
| 32, 33 | `profile_read(handle, dst, len, offset)`, `profile_write(handle, src, len, offset)` | Positional I/O, up to 64 KiB per call. Reads may stop short at EOF; each successful write commits through the filesystem journal. |
| 34, 35 | `profile_size(handle)`, `profile_truncate(handle, size)` | Get file length or set it on a writable handle. |
| 36, 37 | `profile_exists(name, len)`, `profile_delete(name, len)` | Existence returns 1 or 0. Deleting an open file returns `-16`. |
| 38 | `document_size()` | Length in bytes of the same immutable object as call 7, or `-2` if absent. Rust and Picolibc expose it read-only as `/document` and `/document.html`; separate opens have independent offsets. |
| 40 | `map(hint, length, protection, replace)` | Map zero-filled private pages and return their address. With `replace = 0`, the address is a hint. With `replace = 1`, the whole interval must already be an anonymous mapping owned by the app. |
| 41 | `protect(address, length, protection)` | Change access to owned anonymous pages without losing their contents. Supported protections are none (0), read (1), and read/write (3); all pages are non-executable. |
| 42, 43 | `unmap(address, length)`, `discard(address, length)` | Release owned anonymous pages for reuse, or clear their contents while retaining the current protection. |
| 50 | `tcp_connect(ipv4, port)` | Start an outbound IPv4 TCP connection and return its descriptor (zero is valid). Pass `10.0.2.2` as `0x0a000202`. A request made before DHCP completes has no readiness until the handshake completes or fails. Eight slots by default. |
| 51 | `tcp_ready(fd)` | Level-triggered bitmask: 1 = readable (also set for EOF), 2 = writable, 4 = connection failed. No bits while connecting. |
| 52, 53 | `tcp_send(fd, src, len)`, `tcp_recv(fd, dst, len)` | Transfer up to 8192 / 4096 bytes; short counts are allowed. `-11` means would-block. A read returns zero at orderly EOF. |
| 54 | `tcp_close(fd)` | Cancel the connection and release its descriptor. An invalid descriptor returns `-9`. |
| 55 | `dns_start(host, len)` | Start an independent DNS A query for a UTF-8 name (1–253 bytes). Returns a nonnegative query handle (eight slots by default) or `-11` before address configuration. |
| 56, 57 | `dns_result(query)`, `dns_cancel(query)` | Result is `-11` while pending, a packed IPv4 address on success, or `-2` if the resolver failed. Terminal results and cancellation release the handle. |
| 58 | `tcp_peek(fd, dst, len)` | Same buffer contract as receive, without consuming bytes. |
| 59 | `tcp_control(fd, op, arg)` | 0: packed local endpoint (`ipv4 << 16 \| port`); 1/2: get/set TCP_NODELAY; 3/4: get/set TTL (1–255); 5/6: get/set keepalive (60 s when enabled); 7: close the write half; 8: check connection (`-107` before connect or after reset). Boolean setters take 0 or 1. |
| 60 | `tcp_finish(fd)` | Retire the descriptor immediately. Its slot still counts against the quota while queued data and FIN drain. Polling and the next allocation reclaim finished or timed-out sockets (30 s limit). Process exit reclaims all slots. |
| 61 | `tcp_wait(interests, until, wake_word, expected)` | Wait for any selected socket, a wake, or an absolute uptime-tick deadline. Bits 0–7 select reads, 8–15 writes. The result uses those bits for ready interests, 16–23 for terminal errors, and 24–31 for received FIN with read interest. Timeout returns zero. Invalid descriptors return `-9`. |
| 62 | `document_resource(path, path_len, request)` | Size of a named immutable resource when `request` is null; otherwise positional read using three `u64` words `[destination, capacity, offset]`. Reads return at most 4096 bytes, zero at EOF. |
| 63 | `launch_url(dst, capacity)` | If `zenapp-url` is specified, copy a nonempty UTF-8 address of up to 2048 bytes from boot module 1. Returns length, `-2` if absent, or `-28` for insufficient capacity. Supplying an address does not grant network access. |
| 64 | `window_configuration()` | Width in bits 0–15, height in 16–31, focus in bit 32, reduced motion in bit 33. At most 1280×800. |
| 65 | `window_present(rgba, width, height)` | Copy one complete RGBA8 surface. `-11` if dimensions changed since call 64, `-12` if pixel storage cannot grow. |
| 66 | `window_event(dst, capacity)` | Dequeue four little-endian `u32` words `[kind, a, b, c]` followed by up to 2048 UTF-8 bytes. Zero means no event. A short buffer (`-28`), invalid address (`-14`) or allocation failure (`-12`) leaves the event queued. [Event definitions](../userland/browser/port/window_abi.rs). |
| 67 | `window_location(text, length, tabs)` | Report active URL and tab numbers; `tabs` packs the one-based active index in bits 0–15 and count in 16–31. |
| 68 | `download_save(name_descriptor, bytes, size)` | Consume the grant from a trusted Download event. `[name_ptr, name_len]` identifies a single sanitized name of up to 40 bytes. A null descriptor relinquishes the grant. At most 512 KiB, under `Downloads`; existing files are preserved. |
| 69 | `window_status(text, length)` | Set a UTF-8 status message of at most 128 bytes in the Browser toolbar. |
| 84 | `weight(value)` | Set this thread's weight (64–4096, initially 1024). Returns previous weight or `-22`. |
| 85 | `slices()` | Scheduling requests charged to this thread, including voluntary handoffs. This is not a time unit. |
| 86 | `vor_parent()` | Parent PID, zero for a root launch. |
| 87 | `vor_fork()` | Native boot family: return the new child PID in the parent and zero in the child. `-16` for an ineligible caller, `-11` for the process limit or `-12` for resource exhaustion. |
| 88 | `vor_wait(pid, poll)` | Wait (0) or poll (1) for one direct child. Return and consume its exit status, `-11` while alive during a poll, `-10` for an unowned or already reaped child. |
| 89 | `vor_kill(pid, signal)` | Terminate a live direct child with 9 or 15. The retained status is 128 plus the signal. |
| 90 | `vor_submit_read(handle, offset, length)` | Profile grant required. Up to 64 KiB; returns a positive ticket. |
| 91 | `vor_cancel(ticket)` | Cancel queued work. `-114` once claimed or complete. Collect the cancellation to release its slot. |
| 92 | `vor_collect(ticket, dst, capacity)` | Return transferred byte count, `-11` pending, `-125` cancelled, `-9` unknown ticket, or terminal I/O error. Failed read copy-out (`-14` or `-28`) leaves the result available for retry. For sends/writes use zero destination and capacity. |
| 93, 94 | `vor_uid()`, `vor_gid()` | Authenticated account and private primary group; boot probes use 1000. |
| 95, 96 | `vor_clock_ns(clock)`, `vor_resolution_ns(clock)` | Nanoseconds for realtime (0), monotonic (1), raw (4), coarse realtime/monotonic (5/6) or boot time (7). `-22` unsupported clock, `-5` missing realtime epoch. |
| 97–99 | `vor_affinity()`, `vor_set_affinity(mask)`, `vor_cpu()` | Current thread's allowed logical CPUs, set that mask, or CPU on which this call trapped. Bit 0 is the BSP. Requests wider than 32 bits or with no online bit return `-22`. Spawn inherits the effective mask. |
| 103, 104 | `vor_pgrp()`, `vor_session()` | Calling process's group and session IDs. |
| 105 | `vor_policy_set(policy)` | Placement hint: balanced (0), performance (1), efficiency (2). Returns previous policy or `-22`. Hard affinity wins. |
| 106, 107 | `vor_thread_tsc()`, `vor_migrations()` | Accumulated execution in TSC units at trap boundaries, or count of changes between logical CPUs. |
| 108 | `vor_interrupt(tid)` | Interrupt a parked wait, join, receive, watch, network or completion request in this process with `-4`. Returns 0, `-3` unknown thread or `-11` not parked. Does not cancel a ticket. |
| 109 | `vor_submit_write(handle, src, length, offset)` | Writable profile handle. Snapshot up to 64 KiB within the 256 KiB file bound. |
| 110 | `vor_io_wait(ticket, deadline)` | Return a ready ticket; ticket 0 selects the earliest submitted ready request. Absolute uptime ticks, zero polls. `-11` pending, `-110` expired, `-9` no matching request. |
| 111 | `vor_submit_send(fd, src, length)` | Network grant. Snapshot 1–8192 bytes. Completion reports bytes accepted by TCP, potentially a partial send. |
| 112 | `vor_submit_recv(fd, length)` | Network grant. Receive up to 1–4096 bytes; zero bytes collected means EOF. |
| 113 | `vor_resident_pages()` | Current private backing in 4 KiB pages, including original file snapshots and padding within dense runs. Excludes swapped pages, kernel metadata, tables and the immutable zero page. |
| 114 | `vor_profile_map(handle, offset, length, mode)` | Return the base of a non-executable snapshot. Page-aligned offset, nonzero length inside a file of at most 256 KiB. One view per handle. |
| 115 | `vor_profile_sync(base)` | Conditionally commit a `VOR_COMMIT` view. Return 0 on success or `-116` on a conflicting change. |
| 116 | `vor_profile_unmap(base)` | Remove this complete view and discard uncommitted changes. Unknown base: `-22`. |
| 117 | `vor_swapped_pages()` | Number of private pages currently stored on disk for this address space. |
| 118 | `vor_pageout(base, pages)` | Evict 1–16 adjacent resident private anonymous pages. Returns page count, `-95` if disabled, `-22` for an invalid range, `-28` for insufficient contiguous slots or space, `-5` for a storage failure. |
| 119 | `vor_shared_map(length, access)` | Allocate 1 byte to 16 MiB, rounded up to whole zeroed RW/NX pages. Descendants inherit `VOR_CHILD_READ` (1) or `VOR_CHILD_WRITE` (3). |
| 120 | `vor_shared_unmap(base)` | Drop this process's entire view, wake affected waiters with `-14`. Unknown base: `-22`. |
| 121 | `vor_shared_pages()` | Current explicitly shared 4 KiB pages. Excluded from call 113. |
| 122 | `vor_message_send(pid, src, length)` | Send 1–128 bytes to a direct parent or child. Returns bytes, `-11` for a full inbox or `-32` for a closed peer. |
| 123 | `vor_message_receive(pid, dst, capacity, block)` | Read one whole message from this peer. Wait (1) or poll (0). Empty poll: `-11`; drained closed peer: zero. `-28` and `-14` preserve the message. |
| 124 | `vor_process_weight(weight)` | Set this process's scheduling weight on each CPU (64–4096, initially 1024). Returns old weight or `-22`. |
| 125 | `vor_shared_wait(word, expected, deadline)` | Compare an aligned `unsigned` in an explicit segment and park on equality. Absolute uptime ticks. Mismatch: `-11`; expired: `-110`. |
| 126 | `vor_shared_wake(word, count)` | Wake up to `count` FIFO waiters on the same shared word. Returns the number woken. |
| 127 | `vor_message_watch(pid, events, deadline)` | Wait for a bit mask of `VOR_READABLE` (1), `VOR_WRITABLE` (2), `VOR_HANGUP` (4). Closure is always reported. Zero deadline polls; `-11` pending, `-110` expired. |
| 128 | `vor_process_usage(pid, out)` | Snapshot self (0 or own PID) or a direct child. The wrapper supplies an exact third argument of 104 bytes. Unknown PID: `-3`; unauthorized: `-13`. |
| 129 | `vor_table_pages()` | Number of private hardware table pages: four top-level tables plus a user and supervisor leaf for each populated 2 MiB region. Excludes shared kernel tables. |
| 130 | `vor_tcp_poll(watches, count, until)` | Sample 1–256 TCP watches and return the number of records with events. Absolute uptime-tick deadline, zero for an immediate poll. See the record layout below. |
| 131 | `vor_reclaim_zeros(base, pages)` | Scan 1–512 pages of a native anonymous mapping and return the number of resident leaves converted to demand-zero. Misalignment or invalid count: `-22`; outside the mapping: `-12`. |
| 132 | `vor_profile_refresh(base, policy)` | Reload a whole profile view from its original file. `VOR_REFRESH_CLEAN` (0) refuses to lose private copies. `VOR_REFRESH_DISCARD` (1) authorizes replacing them. Invalid base or policy: `-22`. |
| 133 | `vor_thread_usage(tid, out)` | Snapshot a thread in the calling native thread group. TID 0 selects the caller. The wrapper supplies 56 as the third argument. Returns 0 on success. |

These are additive v1 operations. `zen_call`, `zen_call3` and `zen_call4`
accept the numbers above; a launcher can restrict the set. Calls 0, 4, 17
and 24 have an integer-only return path in the v1 thread-group launcher.
Every call counts toward the CPU-local dispatch allowance of 4,096. A
pending placement or exhausted allowance sends the request to Rust. The
ELF launcher has a separate shortcut for its own `gettid` (186).
When a native boot program without device grants occupies a remote CPU,
each participating CPU may elect its own threads for up to four PIT ticks
before the next global placement. This includes a single queue pinned off
the boot CPU. A broker request, exit, exhausted allowance or absolute
program deadline ends that interval. Pending placement and timed waits
prevent renewal. The limit does not extend an I/O or desktop service interval.
Compute-only boot families can also renew after a compute turn if each
live address space wins its full placement. A network or profile grant
excludes this path. A multithreaded ELF launch can renew while no timer
deadline or blocked service needs the broker. An unread periodic timer
counts further expirations when sampled. A stopped or expired CPU that
misses admission forces a short following dispatch.

Call 133 writes seven little-endian 64-bit words to `struct vor_thread_usage`:
`tid`, `state`, `affinity`, `runtime_tsc`, `migrations`, `slices`, `detached`.
`affinity` is the allowed logical CPU mask. The counters use the same units
as calls 106, 107 and 85. `detached` is 0 or 1. Errors are `-22` for any
other record length, `-3` for an unknown or reaped TID, `-14` for an
inaccessible destination and `-12` if the kernel cannot prepare its backing.
The kernel validates the entire range before writing the first field.

| `state` | Meaning at the sampling point |
|---|---|
| 1 `VOR_RUNNABLE` | Runnable, including a family call awaiting admission |
| 2 `VOR_WAIT_WORD` | Waiting for a private word |
| 3 `VOR_JOINING` | Waiting for another thread to exit |
| 4 `VOR_WAIT_NETWORK` | Waiting for socket readiness |
| 5 `VOR_WAIT_IO` | Waiting for a completion ticket |
| 6 `VOR_WAIT_SHARED` | Waiting for a shared word |
| 7 `VOR_WAIT_CHILD` | Waiting for a child process |
| 8 `VOR_WAIT_IPC` | Waiting for a message or peer event |
| 9 `VOR_FINISHED` | Exited, with a joinable result |

TIDs are process-local. A parent uses call 128 for a child's aggregate
accounting. A snapshot neither reserves a thread nor consumes a result.
While a joinable result exists, its counters stay fixed, including after
a failed join copy. Joining or detaching the result removes it. A thread
detached while live disappears on exit. A state can change before the
observer resumes; synchronization still needs a word, message or join.

At a global placement, unblocked threads compete only on available CPUs
inside their affinity masks. If overlapping masks strand an eligible CPU,
the scheduler can move several planned threads, including threads in
different members of a fork family. A placement hint breaks ties between
eligible idle CPUs. It does not reserve a CPU. A CPU executing deferred
I/O remains online for affinity validation and rejoins placement once free.

The `zenapp` and compatibility `runelf` boot runners default to 9,000 PIT
ticks (90 seconds). `max-run-ticks=1..9000` can shorten this limit. A fork
inherits the launcher's absolute deadline. Waiting, migration, faults and
broker calls consume the same budget. Expiry returns status `512` after
the CPUs have joined; in-flight kernel work can delay that return. The
limit does not apply to the installed desktop or to an interactive Browser
session. Invalid or duplicate options select the default resource policy.
Storage and socket submissions share a process-local ticket namespace and
`max-io` quota (default 8, range 1–256); exhaustion returns `-11`.
Neither the worker nor a parked waiter retains a user pointer. Readiness
persists until collection. File operations execute in submission order
within a queue. Any idle AP with both storage stacks can service a queue;
the BSP makes synchronous progress on a one-CPU boot. A submitted request
can still be cancelled until the worker claims it. Each request
retains the exact mount and revalidates the path, inode and generation at
execution. Lookup cache eviction cannot invalidate an open descriptor.
Close, truncate and synchronous writes to a busy handle return `-16`.
Process exit cancels queued operations. A claimed transaction can finish
using its own data, under the same journal ordering as a synchronous write.
The broker advances socket operations in FIFO order per descriptor and
direction. Close terminates outstanding transfers with `-9` before reuse;
completed bytes remain collectable. A timeout does not cancel an operation.

With **both** `zenapp-document` and `zenapp-resources`, module 2 is a
read-only ustar resource bundle of at most 4 MiB. Call 62 accepts absolute
UTF-8 paths (up to 100 bytes after the leading slash) matching regular short-name
members. It neither follows links nor interprets `..`. A missing grant or file
returns `-2`. The Rust `std::fs` backend uses this namespace for local
subresources; it does not expose the disk or the Browser profile.
On the desktop, call 62 resolves only immutable snapshots selected by the
user in Explorer, `/opened/1.html` through `/opened/8.html` (1 MiB each).
The broker admits a snapshot and its navigation event together. The queue
holds 128 events and merges consecutive pointer moves. Closing Browser
revokes all selections. Profile handles, snapshots and downloads use the
account mount acquired when the window opened. Only delivery of a trusted
Download event permits one save attempt. Call 68 verifies the same Downloads
directory, or continued absence, before trying the basename and prefixes
`1-` through `63-`. Remounting or replacing the directory revokes the grant.

Calls 50–61 and 130 require `zenapp-network` (`-13` without it). TCP descriptors and
DNS handles are separate process-owned namespaces and do not share the legacy
document stream. A pending connect can change route before sending SYN.
Established connections do not migrate: link or IPv4 loss invalidates
that NIC's streams and DNS generation. Retry with a new handle. Application
DNS, deferred connect and unacknowledged TCP limits are 10, 15 and 30 seconds
respectively. There are no listening sockets, application UDP or IPv6.
Call 61 parks only the calling thread. An optional aligned 32-bit wake word
is compared with `expected` before parking: mismatch or a wake by call 27
returns `-11`. The caller increments the word before waking and recomputes
its interests after a change. A null pointer disables the comparison.

`max-sockets` (1–256) and `max-queries` (1–128) each default to eight.
Tables grow on first use and return the lowest free number. Starting a
connection or query can fail with `-24` for a process quota, `-23` for an
interface limit or `-12` for allocation failure. Each interface keeps
separate resolver slots for the legacy stream and console. A DHCP reset
invalidates outstanding tickets; consuming an old one returns `-2` and
cannot cancel a replacement. A forked child receives no network grant.

Call 61 addresses descriptors 0–7. For any descriptor use call 130 with
the SDK's eight-byte `struct vor_tcp_watch { unsigned fd; unsigned short
interests, occurred; }`. Request `VOR_TCP_READ` (1), `VOR_TCP_WRITE` (2)
or both. `VOR_TCP_ERROR` (4) and `VOR_TCP_FIN` (8) are reported even when
only write readiness was requested. Each record counts separately.
The broker captures the interests at entry and updates only `occurred`,
including writing zeros on timeout. It validates the entire writable range
before copying. Invalid counts or interests return `-22`, a watched close
or invalid descriptor `-9`, an inaccessible or revoked destination `-14`
and interruption `-4`. Errors leave the results untouched. Only the calling
thread parks; a peer can interrupt it with call 108.

Calls 40–43 round nonzero lengths up to 4096 bytes. Exact addresses must be
page aligned. The boot app can use up to 128 MiB of anonymous mappings in a
region separate from the ELF, heap, TLS and stacks. Invalid ranges fail before
any page is changed. The 512 MiB process window is virtually contiguous.
Anonymous contents start logically zero. On demand the kernel maps immutable
zeros or materializes private backing. Sparse writes can allocate one page.
Sequential accesses can populate an aligned 64 KiB writable interval.
Without an active swap pager, if all 16 preceding pages have hardware
dirty bits and at least 32 MiB is free, the kernel can populate up to
four fresh 64 KiB intervals on the same page-table leaf. A hole,
permission change, existing mapping or allocation failure stops that
extension. With a pager, each fault stays within one 64 KiB interval
so untouched following intervals remain ineligible for `vor_pageout`.
On fragmented or constrained memory the fault can use individual pages.
Thread stacks of up to 16 pages start with one private page; larger stacks
start with 16. Additional TLS pages are provisioned before dispatch.
Discard preserves protection
and may split a dense run to release interior pages. Empty runs return to
the physical allocator on discard, replacement, unmap, stack retirement or exit.
Reservation does not guarantee future writable RAM: an unsatisfied write
fault terminates this process with status 517. A user copy checks every page
first; a failed speculative allocation cannot turn a zero read into an OOM.

Call 131 skips inaccessible, already-zero, swapped and fork-shared leaves.
It preserves logical rights, virtual wait keys and nonzero data. The leaf
count can differ from the change in physical memory because a partially
used dense run may retain padding. After an allocation failure on a user
fault the joined broker can reclaim up to 64 all-zero leaves before retry.

Calls 114–116 and 132 require a profile grant. `VOR_READ_ONLY` (0) rejects writes.
`VOR_PRIVATE` (1) and `VOR_COMMIT` (2) copy on first write, including
kernel copy-out. Only the latter requires a writable handle and permits
sync. A view keeps its original bytes even if the file changes. Sync
compares the path, inode, file size and mapped bytes under one transaction
before updating the file. Conflicts preserve the private view for inspection.
The last partial page is zero padded; sync never writes that padding.
Close returns `-16` while mapped. Mapping or syncing a handle with pending
I/O also returns `-16`. Calls 40–43 cannot modify a file mapping.
Refresh keeps the base, interval and access mode. It checks the original
mount and file identity, reads the whole requested interval and reuses the
snapshot frames. Truncation below the interval or a stale selection returns
`-116`; a busy handle or protected private copy returns `-16`. Even a store
of the same byte creates a private copy. Failure leaves the previous view
intact. Success resets padding and revokes parked waits and destinations
in the replaced range. Refresh never writes the file.

`swap-pages=N` is an explicit boot policy (0–32768 per native address
space, default 0). It requires a persistent installed or developer account
disk and hardware randomness. Temporary RAM, USB, inspection and compatibility
mounts are excluded. The process receives no file capability through this
option. The broker can also evict private anonymous pages under physical
pressure. Protection, replacement, discard and unmap still apply to pages
on disk. Faulting in unreadable or unauthenticated data terminates the
process with status 518. A failed broker copy returns an error to its caller.
The first swap creation on a mount reaps matching abandoned versioned files.
The reserved header binds the account, filesystem UUID, inode, generation
and grant ID. Unknown or inconsistent files remain untouched. Reboot loses
the volatile key and tags; recovery reclaims space and cannot resume a process.

Calls 20–29 run under `zenapp`, outside the Linux compatibility dispatcher.
Stream calls 12–14 and 16 return `-13` without a network grant. The
experimental stream is process-wide. The caller serializes access and
disconnects before starting a different connection. Polling switches back
to the kernel page table; the process has no NIC register or DMA access.
Profile calls require `zenapp-profile` (`-13` without it) and a mounted
data disk. Names are single components of 1–56 ASCII letters, digits,
periods, hyphens or underscores; `.` and `..` are invalid. `max-profile-files`
(1–256, default 16) bounds both open handles (`-24`) and new creations in
`BrowserData` when the directory reaches that many entries (`-28`).
Existing entries survive a lower quota. Writes are limited to 256 KiB per file. The broker
copies user memory while peer threads are stopped.
The loader supports one x86-64 variant-II `PT_TLS` template (up to 64 KiB,
aligned start, power-of-two alignment up to one page). Each thread receives
its own initialized data, zeroed TLS tail, `FS` self-pointer and a guarded
RW/NX stack. Timer preemption and voluntary switches preserve general and
floating-point registers (including YMM on supported CPUs) and `FS` base.
Each CPU accounts elapsed execution at scheduling boundaries, excluding
native broker pauses. Waiters on the same word wake in FIFO order. Indirect
join cycles return `-35`. An expired process watchdog still terminates a
boot app if all threads are waiting.

Threads in a group can run simultaneously on distinct CPUs under the same
CR3. Use atomics or locks for shared memory. CPU-local queues handle yields
and bounded preemption directly. Broker operations interrupt and join
participating CPUs before inspecting user memory, replacing mappings or
retiring stacks. The launcher retains ownership of the group across these
barriers. A thread with no idle CPU in its allowed mask waits for one of
those CPUs to become available.

The loader validates segments and maps executable and writable pages
separately. The dispatcher validates the full user range against page
permissions before copying. An unhandled user exception terminates the
one-shot process; its status is reported on COM1. Boot then continues.

**Desktop boundary:** a graphical `browser-app zenapp-document` entry names
the program as module 0 and its start page as module 1. Opening Browser starts
one user address space; the desktop services its network, profile and window
calls between timer slices. Web content never receives a mapping of the
kernel framebuffer. Closing the window or logging out drops threads, sockets,
surface and file grants. A stopped process can be relaunched by closing and
reopening its window. Tabs share one engine process. This API is not a
general-purpose interactive ELF launcher or an interprocess messaging system.

## Native boot process families

The native `zenapp` boot runner handles calls 87–89 and 119–128 across
independently scheduled address spaces. The Browser, installed foreground
and ELF compatibility dispatchers do not grant this family interface.
Fork requires TID 1 with no other live or unjoined threads, file views or
swapped pages. Registers, TLS, job, session, placement and private memory
survive. The kernel protects shared private pages against writes through
both aliases. A first write, including a kernel copy-out, promotes a sole
owner or makes an independent copy. Neither file and network handles nor
launcher document, surface and completion capabilities pass to a child.

Explicit segments occupy the anonymous address region but only call 120
can release them. A read-only child cannot grant write access to its own
descendants. Wait keys identify the physical word, independent of each
process's virtual addresses. Changing an unrelated private page at the
same virtual address cannot wake a segment waiter. A revoked blocked
destination fails with `-14` even if a new mapping replaces it.

`max-messages` sets the total inbox capacity per process (1–1024, default
32). Messages preserve FIFO order per sender. The kernel rejects unrelated
peers with `-13` and unknown PIDs with `-3`. Drain final messages before
reaping a child: reaping also drops unread messages from that child.
Exit releases address space and grants immediately. An orphan has parent
zero and keeps the original group and session. The root launch bounds
the lifetime of the entire family.

`struct vor_usage` holds 13 little-endian 64-bit words: PID, parent, group,
session, state (running 1, waiting 2, terminated 3), live threads, runtime
in TSC units, migrations, resident, shared and swapped pages, outstanding
tickets and queued messages. Runtime sums CPU execution across threads.
Resident counts include references to COW backing, so summing the counts
across children can double-count physical memory.

## Paired service entry (`ipc-pair`)

This opt-in Limine entry takes exactly the first two boot modules as static,
x86_64 service ELFs (`ET_EXEC` or static PIE). Each has its own CR3, private load pages,
64 KiB stack and unmapped stack guard. It uses the v1 syscall instruction
and register convention, with a restricted dispatcher: ABI version (0),
exit (1), process ID (17) and the calls below. Ordinary `zenapp`,
`voryael-app` and Browser launches retain their existing dispatcher.

| Call | Arguments | Result |
|---|---|---|
| 70 | — | Caller’s launch-granted endpoint handle. |
| 71 | handle, source, length | Send 1–128 bytes to the other service. Returns bytes, `-11` for a full FIFO (eight messages unless `max-messages` is set) or `-32` for a closed peer. |
| 72 | handle, destination, capacity, block | Receive one entire message. `block=1` parks on an empty queue; `0` returns `-11`. Drained and peer closed returns zero. Capacity is at most 128. `-28` (too small) and `-14` (bad buffer) leave the message queued. |
| 73 | handle | First service only: allocate and map one zeroed RW/NX page and authorize the second service to import it. Returns its address or a negative error. |
| 74 | handle | Import the granted page RO/NX, returning its address. No grant: `-13`; already mapped: `-16`. |
| 86 | — | Parent ID, zero for either original service. |
| 87 | — | Fork a COW child of an original service. Child returns zero, parent gets the ID. Both original services and all outstanding children count against `max-procs`. |
| 88 | child, nonblocking | Wait (0) or poll (1). Returns and consumes exit status, `-11` still alive, `-10` not this parent's child. |
| 89 | child, signal | Terminate own live child with 9 or 15; wait sees `128 + signal`. |
| 97–99 | — / logical mask / — | Read affinity, set affinity (intersection with online CPUs must be nonempty), or read last logical CPU. Bit 0 is the BSP. Invalid mask: `-22`. |
| 100 | handle, bits | OR a nonzero 32-bit mask into peer events. Repeated bits coalesce. |
| 101 | handle, interest, deadline | Consume and return matching bits only. Zero deadline polls (`-11`); absolute PIT deadline expires with `-110`. Closed peer with no matching bits: `-32`. |
| 102 | handle | First service only: revoke both mappings and free the grant; `-9` if absent. |

Handles are local to the service; supplying the other endpoint's numeric
handle fails with `-9`. Shared mappings last until revocation or pair teardown.
The broker stops both original endpoints before editing the grant or copying
a message. Each child has its own page tables and no endpoint or grant.
Children inherit only private pages and placement, and support calls 0, 1,
17, 86, 97–99, 103 and 104. A fault or exit drops private frames and the inbox.
Children can keep running on other processors while a parent issues calls.
Both families share one election: the oldest eligible child goes first,
subject to its affinity. A child write fault stops that child for COW.
Signal 9 or 15 waits for the child's execution context to return before
publishing status 137 or 143. A parent's exit also retires unreaped children.
Independent services can execute concurrently on distinct CPUs. The BSP
uses the PIT and APs use a local one-shot quantum. Two empty blocking
receives with no runnable peer terminate the
pair, as does the 3,000-tick watchdog. No TLS, desktop, network, filesystem,
dynamic peer creation, handle transfer or other v1 syscalls are provided
through this entry. See `tools/fixtures/ipc_pair.c` for a freestanding example.

## Storage mount visibility

The mount table and its file-edit operations are kernel/shell interfaces.
ABI v1 grants no raw disk or general mount capability. Existing selected
documents, resources and desktop persistence use their original contracts;
`/fat32`, `/ext4` and `/ntfs` are not new process-local file descriptors.

The kernel selects the authenticated UID's private ext4 mount before starting
the desktop and Servo broker. The broker rejects symbolic links in any
component and shared regular inodes. Login, credential storage,
mount selection and USB preference writes are not application syscalls.
Lock pauses desktop dispatch; logout ends the session by rebooting.

## Installed foreground ABI v1

The installed launcher accepts little-endian static x86_64 `ET_EXEC` images
linked from `0x400000` or self-contained static PIEs. Loads occupy disjoint
pages in one 2 MiB region. Writable executable segments and interpreters
are rejected. The guarded 64 KiB stack has a separate randomized location.
No TLS, process-wide shared
heap, dynamic linking or inherited file/socket descriptors. Entry is a
SysV-aligned function, not `main(argc,argv)`; exit via syscall 1. The
launcher checks either a shipped system package's receipt bit or the actual
read-only signed package mount, even if a private directory is named
`packages`. A load failure leaves the other processes' pages intact.

The `run` console command and Terminal share the same broker. `[flags] APP
[arguments]` can have a leading-stage `< input`, up to `max-stages` stages
(64 by default) joined
with `|`, and final `> output`. There is no shell quoting, globbing, command
substitution or environment expansion. Explorer passes its selected path
directly without interpreting metacharacters. A process can't grant itself
any of the following flags:

| Grant | Effect |
|---|---|
| `--read=PATH` / `--edit=PATH` | Up to four numbered document snapshots, each ≤64 KiB. Edit may select a new path on the current user's native volume. Save compares the previously selected contents (or absence) and replaces atomically. |
| `--window` | One modal 320×200 RGBA8 surface and foreground key events. A system UI app receives this grant at launch. Each pipeline admits at most one window, including implicit grants. |
| `--tcp=IPv4:port` | Nonblocking outbound TCP to that exact numeric endpoint. Eight process-local socket slots by default; no DNS, multi-socket wait, listening, UDP or access to Browser's connections. |

| Call | Foreground contract |
|---|---|
| 0, 1, 17 | ABI version 1, exit status, process ID. |
| 2, 7, 38 | Write stdout, read stdin `(dst,len,offset)`, snapshot size. On a pipe the offset must equal bytes consumed; size/seeking returns `-29`. Each pipe holds **4096 bytes**; writers park when full, readers park when empty, return zero after drain on exit. Closed reader returns `-32`. |
| 50–54, 58 | `connect`, `ready`, `send`, `recv`, `close`, `peek` use the v1 registers above; at most 4096 bytes per transfer. Unselected destinations return `-13`. |
| 64, 65, 79 | Surface configuration, present, blocking key. ASCII/control or Left/Right/Up/Down/Home/End/Delete = 256–262 and `F(n)` = `300+n`. There is no writable kernel mapping. |
| 75, 76 | Read raw argument bytes `(dst,len,offset)`; number of document grants. |
| 77, 78 | Read `(handle,dst,len,offset)`; save `(handle,src,len)`. A failed or stale save doesn't change the document. |
| 80, 81, 82 | Terminal only: start `(line,len)`; pump/read `(dst,len)` yielding bytes, zero at completion or `-11` for input; supply a key `(key)`. One child job, no recursive launcher grant. |
| 83 | Read a raw foreground terminal key; only granted to the first child of an interactive Terminal job with no redirected stdin. This is a byte-stream/key terminal, not POSIX `termios`. |
| 86 | Parent PID for a Terminal child; zero for a top-level launch. |
| 93–96 | Account identity, group and clocks as above. |
| 97–99 | `vor_affinity()`, `vor_set_affinity(mask)`, `vor_cpu()` as for paired services. |
| 103, 104 | Process group and session IDs. |

For foreground call 65, success accepts a complete 256,000-byte image.
The caller can immediately reuse its bytes. The next desktop refresh
presents the latest accepted image; intermediate commits may be combined.
An inaccessible fragment (`-14`) or failed staging allocation (`-12`) leaves
the last accepted image intact. Dismissal is conditional on the owner PID.
Call 79 requires the caller to own the current surface. Before the first
successful presentation it returns `-13`. A nested program can take over
from Terminal, which presents its own frame again when it resumes.
If the first stage is waiting on 83 and a later stage is waiting on 79,
the visible graphical request takes priority. Terminal receives `-11`
for the pending raw input after the graphical reader yields control.

The desktop advances a foreground job for up to 64 rounds or one timer
boundary per turn. A job that still has work remains eligible after the
compositor and scheduler run. Waiting for input or for a background group
allows the processor to idle. A nested Terminal job advances
one child round per output request. **Ctrl+Alt+Esc** cancels the entire
foreground job, including a CPU-bound application. **Super+L** drops the
job, descendants and grants before authenticating the same account. Save
changes before locking. A shell `run` command receives one prompt on
completion; menu and Explorer launches do not own a shell prompt.

Transfers default to ≤4096 bytes except full-frame presentation and document
save. Stdout is capped at 256 KiB per process. Redirection publishes on whole
job success. The parent directory, mount and existing file must still have
their launch identities. If the file was absent, creation is exclusive.
Editors also compare the previous bytes. Exhausting 500
user timer slices or 200,000 broker turns terminates the child. Waiting at the
keyboard is not charged as CPU time. A multi-stage job can hit the shared
frame-pool limit earlier than its nominal per-image maximum. A child fault,
pipe failure or exhaustion drops the job, sockets, endpoint queues and page
mappings. This profile does not expose signals, app thread creation or
application server discovery.

The kernel dispatches up to 32 runnable stages on distinct eligible CPUs,
then executes broker callbacks in pipeline order. A conflict uses a later
wave. The lease registry assigns positive non-recycled IDs and validates
the parent's owner; every exit, cancellation or partial launch releases the
lease when the job is dropped. Browser uses the thread-group contract;
its surface, profile and network brokers stay on the BSP.

The installed system console also accepts `bg [--paused] PIPELINE`. A
background launch cannot own a window or read interactive keys. The
session schedules groups by charged CPU time and can dispatch independent
stages on spare APs. A process lease and all grants stay with the broker.
Only a private execution context transfers to a worker. Completion releases
the roots and retains bounded output until collection. [Job control](terminal_manual.md#background-jobs)
is a console facility; a program cannot grant itself those commands.

The installed `scene` client is private to Voryael UI. Its two-operation
protocol uses calls 7 and 2, each transferring a complete 640-byte `VSC1`
packet. It has no application launch, document, input or presentation grant.
The desktop validates sequence, launcher order, counts, padding and geometry
before using a reply. Unavailable or failed clients use the local layout
implementation until the next session.

Build the external kit with `python3 tools/package_sdk.py`. The versioned
archive contains C headers, a no-std Rust crate, startup code, examples and
standalone build instructions. [Application controls and runtime subsets](applications.md).

## Separate ELF compatibility experiment

`runelf` uses a different dispatch table and a 16-byte aligned process
entry stack, with no C return address. It has no host kernel dependency.
The x86-64 subset includes read-only ustar-backed files, private mappings,
`mprotect`/`munmap`, output, identity, clock and sleep calls, shared-VM
`clone` and `clone3`, FS/TLS, clear-TID, yield, futex compare/wake/timeout and bitsets,
4 KiB pipes, eventfd, descriptor duplication, selected `fcntl` operations,
`readv`/`writev` (16 vectors), `poll`, `ppoll`, `select` and `pselect6`. `max-threads` and
`max-fds` apply. Pipe writes through 4 KiB are atomic; a full nonblocking
pipe returns `-11`. Blocked calls retain validated ranges and descriptor
generations. Reuse gives `-9` or `POLLNVAL`, and buffer revocation gives
`-14`. Timers wake at interrupt granularity.
Calls 203/204 select or read a thread's affinity (TID 0 means current).
Only the low 32 bits select CPUs. A successful read writes and returns eight
bytes; supply at least eight bytes and a multiple of eight. Call 309 writes
the logical CPU and node zero to non-null output pointers. The single-group
execution and migration rules above apply here too. `brk` growth and
non-executable anonymous `mmap` use demand-zero backing. `MAP_FIXED_NOREPLACE`
rejects overlaps, including `PROT_NONE`. `MADV_DONTNEED` applies to private
non-executable anonymous mappings. Private temporary-file views copy the
populated pages and preserve sparse holes. Executable transitions require
private backing first. Writable private `MAP_POPULATE` reserves backing
before replacing any old mapping. `madvise` (28) supports `MADV_PAGEOUT`
(21) on private NX anonymous mappings: only identical zero pages can
be reclaimed. `MADV_POPULATE_READ` (22) primes readable aliases;
`MADV_POPULATE_WRITE` (23) requires write access throughout and reserves
all demand-zero holes before publishing private frames.

`clone3` (435) accepts 64–4096 bytes of `clone_args`, with unsupported
extension bytes zero. It takes a stack base and byte length. It shares
the thread-only admission path of `clone` (56), including checked TLS and
TID stores. PID selection, pidfd, cgroup, exit signals and detached
operation are unavailable. `getpriority`/`setpriority` (140/141) select
a live thread, the launch group or its UID. The raw read returns
`20 - nice`; children inherit nice. Unprivileged callers can increase
nice through 19. A priority increase returns `-13` before any change.

`MAP_SHARED` accepts `/tmp` files and `memfd` objects. The page-rounded
interval must fit entirely inside the file. Holes in the interval consume
the file's data quota at map time. A writable view requires a read/write
description; `mprotect` cannot exceed that right or enable execution.
`PROT_NONE` retains the reservation. Separate mappings and descriptor reads
see writes immediately. `msync` (26) validates the interval and flags;
these RAM objects have no persistent writeback. Closing the last descriptor
or removing the name leaves the mapped bytes live. Truncation or hole
punching that would remove any mapped byte returns `-16` (`EBUSY`).
After partial unmap, disjoint ranges can be removed. Failed fixed replacements
retain the original mapping. `MAP_SHARED | MAP_ANONYMOUS` requires offset
zero and allocates non-executable zeroed pages against `tmp-pages`. No
descriptor is required. Shared archive and persistent disk views are unavailable.

`/tmp` is a private in-memory tree shared by this launch's threads.
`tmp-pages` sets its data quota (0–32,768 pages; default 4,096). It
supports descriptor-relative traversal, directories, `getdents64`, working
directory changes, creation, rename, unlink, append, positional and
vectored I/O, sparse seeks, truncate, hole punching, modes and `umask`.
Open descriptions survive unlink. `dup` shares offsets; a detached working
directory cannot modify a replacement. `memfd_create` uses the same quota.
`MFD_ALLOW_SEALING` enables additions through `F_ADD_SEALS`; otherwise
the initial seal is `F_SEAL_SEAL`. `F_GET_SEALS` reports the shared inode
state. Shrink, grow, write and future-write seals are supported.
`F_SEAL_WRITE` requires all write-capable shared mappings to be gone.
`F_SEAL_FUTURE_WRITE` preserves existing mapping rights. See the
[compatibility inventory](../INTERFACES.md#elf-compatibility-and-posix-scope).
`getrlimit`, `setrlimit` and `prlimit64` support `RLIMIT_NOFILE` within
the boot ceiling. Existing descriptors survive a soft limit reduction.
The archive remains read-only. Exiting the launch discards the tree.

The following numbers apply only to `runelf`:

| Calls | Contract |
|---|---|
| 16, 72 | `FIONREAD` writes a 32-bit pipe byte count. `F_GETPIPE_SZ` returns 4096. `FIONBIO` changes the shared description; `FIOCLEX` and `FIONCLEX` change only the selected descriptor. |
| 23, 270 | Raw `select` and `pselect6`. Three optional 64-bit-word bitsets, bounded by the launch ceiling. Relative timeval or timespec. The sixth pselect argument points to a mask pointer and length. Only an originally writable timeout can receive a remainder. |
| 295, 296, 327, 328 | `preadv`, `pwritev`, `preadv2`, `pwritev2`. A positional transfer leaves the shared cursor unchanged. Offset `-1` on v2 selects the cursor. Writes on v2 accept `RWF_APPEND` or `RWF_NOAPPEND`. |
| 213, 291, 233 | `epoll_create`, `epoll_create1`, `epoll_ctl`. Watch pipe ends, event counters and timer descriptors. ADD, DEL and MOD use the open description and numeric fd together. No nested queues. |
| 232, 281, 441 | `epoll_wait`, `epoll_pwait`, `epoll_pwait2`. Packed records contain a 32-bit event mask and 64-bit user data. Timeouts use milliseconds or, for 441, a relative timespec pointer. Temporary masks are eight bytes. |
| 283, 286, 287 | `timerfd_create`, `timerfd_settime`, `timerfd_gettime`. Clocks 0, 1 and 7; relative or absolute deadlines. A 32-byte `itimerspec` holds interval then value. An eight-byte read consumes the accumulated expiration count. No cancel-on-clock-set support. |

Level-triggered results rotate after delivery. Edge-triggered records wait
for a new notification; one-shot records require MOD to rearm. At most
`max-fds` watches can be registered across the launch (`-28` when full).
Closing the last duplicate removes its registrations. A copy failure
preserves the queue. Closing or replacing a blocked wait's own descriptor
returns `-9`; replacing its destination returns `-14`. Sleeping epoll calls
require space for the requested batch up to the launch watch limit. Select
snapshots descriptor numbers and generations and preflights all output
sets before writing any. Alarm checks occur
at broker boundaries, including the 100 Hz tick when all threads sleep.

Signal calls 13–15, 34, 62, 127–131, 200, 234 and 297 cover actions,
masks, return, pause, suspension with a temporary mask, alternate stacks,
process/thread delivery and pending bits. Handler installation requires
executable non-writable handler and restorer addresses, `SA_RESTORER`
and an eight-byte mask. `SA_SIGINFO`, `SA_ONSTACK`, `SA_NODEFER` and `SA_RESETHAND`
are supported. Nesting is limited to eight saved contexts per thread. The
kernel restores its own saved registers, SIMD, FS and mask. Interrupted
waits return `-4`; relative sleeps can return their remaining interval.

With `SA_SIGINFO` (4) the x86-64 handler receives the number in RDI,
a pointer to the 128-byte sender record in RSI and a pointer to a
`ucontext` snapshot in RDX. It contains the interrupted alternate-stack
state, 23 general register slots starting at byte 40, a pointer to
64-byte-aligned floating-point state at byte 224 and the prior mask at
byte 296. A temporary wait mask does not replace that prior mask. The
snapshot describes asynchronous delivery: trap number, error code and
CR2 are zero. Unused x87 registers, x87 instruction and data pointers,
opcode and reserved bytes are omitted or zeroed. AVX launches additionally
report `UC_FP_XSTATE`, the standard YMM high halves and both xstate magic
words. The handler may inspect or change these copies; `rt_sigreturn`
uses the original kernel context. A frame that cannot fit on the selected
writable stack terminates the launch with status 139. Nested frames leave
the 128-byte red zone intact. Allocate stack space for every nested frame
and for the handler's own stack use.

`rt_sigtimedwait` (128) consumes one matching signal, returning
its signal number or `-11` on timeout. An optional 128-byte result
reports PID 1, the launch UID, origin and value. A failed copy leaves
the signal pending. The lowest matching number wins, with a thread
event first on a tie. Standard signals 1–31 coalesce per target and keep
the first value. Signals 32–64 queue in arrival order per target and
number. `rt_sigqueueinfo` (129) targets PID 1. `rt_tgsigqueueinfo`
(297) also requires a live TID in that launch. Both accept only
`SI_QUEUE` (-1 at offset 8 in a 128-byte record) and copy the 64-bit
value at offset 24. Supplied credentials and padding are discarded.
`max-signals=1..4096` (default 128) limits realtime and payload records
across the launch. Exhaustion returns `-11`. Ordinary standard signals
need no queue storage. Exit discards the thread's pending records.

`futex_waitv` (449) accepts 1–128 consecutive 24-byte entries: 64-bit
expected value, 64-bit address, 32-bit flags and a zero reserved word.
Use a 32-bit value, a four-byte-aligned readable word and `FUTEX_32` (2)
optionally combined with `FUTEX_PRIVATE_FLAG` (128). Syscall flags are
zero. The optional timeout is an absolute timespec on clock 0 or 1.
Mismatch returns `-11`, expiry `-110`, invalid layout `-22`, inaccessible
storage `-14` and allocation failure `-12`. Success returns the original
zero-based row index, including after requeue. A wake consumes one
thread and cancels all sibling subscriptions, including duplicate aliases.
No descriptor memory remains borrowed during the wait.

Futex waits support requeue and compare-requeue. `FUTEX_WAKE_OP` updates
the secondary word and compares its previous signed value before the
conditional wake. Shared file aliases match
the same aligned word unless `FUTEX_PRIVATE_FLAG` is set. Unmapping the
waiter's own address cancels its wait with `-14`; a successful requeue
transfers this check to the destination address. The non-PI robust list
uses a 24-byte head and at most 2,048 traversed entries plus the pending
operation. The high two bits of a lock word are reserved for waiters and
owner death. PI operations, automatic restart,
user-directed edits to the return context, general process groups, job control, `exec`
and general POSIX `fork` are unavailable. The service fork above has a different contract.

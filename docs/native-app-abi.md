# Zenith x86_64 application ABI v1 (experimental)

[`zenith.h`](https://github.com/18zrr/ZenithOS/blob/v0.5.0/userland/include/zenith.h) is the freestanding C interface;
[`system_info.c`](https://github.com/18zrr/ZenithOS/blob/v0.5.0/userland/examples/system_info.c) is a complete example.
It reads kernel statistics and the release title, writes to the console,
posts a notification and exits.

## Startup and exit

Build with `--features native-run`. Supply a Limine entry with the `zenapp`
command-line argument and a static x86_64 `ET_EXEC` ELF as its first module.
This selects the Zenith dispatcher, separate from the `runelf` compatibility
dispatcher. No dynamic linker, libc, argv or environment is supplied. `_start`
receives an empty SysV-aligned stack and must call `zen_exit` rather than
return. Compile without PIE or the red zone.

`python3 tools/test_zenith_app.py` builds and boots the example, an app which
explicitly aborts, and a document/entropy/heap ABI test. All must reach the normal shell.
Requirements: the BIOS ISO dependencies, `cc`, QEMU and 2 GiB guest RAM.
Set `LIMINE_DIR` for a nonstandard installation. The test links its kernel in
a temporary directory.

## Calls

`syscall` on the boot CPU: RAX = operation; RDI, RSI, RDX and R10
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
| 20 | `thread_spawn(entry, arg, stack_bytes)` | Start at a mapped executable address with `arg` in RDI. Returns a positive thread ID or a negative error. Stack size 4 KiB–8 MiB; maximum 32 slots per process, including the main thread and unjoined exited threads. |
| 21 | `thread_exit(value)` | Exit the calling thread, preserving one opaque return word for a joiner and releasing its worker stack and TLS pages. The last thread ends the process. Call 1 instead to terminate the entire process immediately. |
| 22 | `thread_join(id)` | Wait for and reap a joinable thread. Zero on success. A thread cannot join itself. |
| 23 | `thread_detach(id)` | Release the handle; the kernel reaps the thread on exit, or immediately if already exited. |
| 24, 25 | `thread_id()`, `thread_yield()` | Get the current thread's ID, or yield to another ready thread. |
| 26 | `wait_u32(address, expected, deadline)` | Atomically compare an aligned user word and park if equal. Deadline is an absolute PIT tick, `UINT64_MAX` for no timeout. Returns `0` on wake, `-11` on mismatch, `-110` on timeout. |
| 27 | `wake_u32(address, count)` | Wake at most `count` threads waiting for this address in the calling process; returns number woken. |
| 28 | `thread_join_value(id, out)` | As call 22, optionally copying the exited thread's return word to an eight-byte writable user buffer. `out = 0` discards it. |
| 29 | `thread_stack_info(id, out)` | Write two 64-bit words: lowest usable stack address and usable size of a live thread in this process. Excludes guard, TLS and alignment padding above the initial stack. `-3` for an unknown or exited thread, `-14` for an invalid output buffer. |
| 30 | `profile_open(name, len, flags)` | Open one file in `BrowserData` on the mounted Zenith FS. Flags: write = 1, create = 2 (requires write), exclusive create = 4 (requires create). A nonnegative handle, including zero, is valid. `-16` if already open. |
| 31 | `profile_close(handle)` | Release exclusive access. All handles also expire when the process exits. |
| 32, 33 | `profile_read(handle, dst, len, offset)`, `profile_write(handle, src, len, offset)` | Positional I/O, up to 64 KiB per call. Reads may stop short at EOF; each successful write commits through the filesystem journal. |
| 34, 35 | `profile_size(handle)`, `profile_truncate(handle, size)` | Get file length or set it on a writable handle. |
| 36, 37 | `profile_exists(name, len)`, `profile_delete(name, len)` | Existence returns 1 or 0. Deleting an open file returns `-16`. |
| 38 | `document_size()` | Length in bytes of the same immutable object as call 7, or `-2` if absent. Rust and Picolibc expose it read-only as `/document` and `/document.html`; separate opens have independent offsets. |
| 40 | `map(hint, length, protection, replace)` | Map zero-filled private pages and return their address. With `replace = 0`, the address is a hint. With `replace = 1`, the whole interval must already be an anonymous mapping owned by the app. |
| 41 | `protect(address, length, protection)` | Change access to owned anonymous pages without losing their contents. Supported protections are none (0), read (1), and read/write (3); all pages are non-executable. |
| 42, 43 | `unmap(address, length)`, `discard(address, length)` | Release owned anonymous pages for reuse, or clear their contents while retaining the current protection. |
| 50 | `tcp_connect(ipv4, port)` | Start an outbound IPv4 TCP connection and return its descriptor (zero is valid). Pass `10.0.2.2` as `0x0a000202`. A request made before DHCP completes has no readiness until the handshake completes or fails. Maximum eight socket slots; `-24` if full. |
| 51 | `tcp_ready(fd)` | Level-triggered bitmask: 1 = readable (also set for EOF), 2 = writable, 4 = connection failed. No bits while connecting. |
| 52, 53 | `tcp_send(fd, src, len)`, `tcp_recv(fd, dst, len)` | Transfer up to 8192 / 4096 bytes; short counts are allowed. `-11` means would-block. A read returns zero at orderly EOF. |
| 54 | `tcp_close(fd)` | Cancel the connection and release its descriptor. An invalid descriptor returns `-9`. |
| 55 | `dns_start(host, len)` | Start an independent DNS A query for a UTF-8 name (1–253 bytes). Returns a query handle (0–7), `-11` before DHCP, or `-24` when full. |
| 56, 57 | `dns_result(query)`, `dns_cancel(query)` | Result is `-11` while pending, a packed IPv4 address on success, or `-2` if the resolver failed. Terminal results and cancellation release the handle. |
| 58 | `tcp_peek(fd, dst, len)` | Same buffer contract as receive, without consuming bytes. |
| 59 | `tcp_control(fd, op, arg)` | 0: packed local endpoint (`ipv4 << 16 \| port`); 1/2: get/set TCP_NODELAY; 3/4: get/set TTL (1–255); 5/6: get/set keepalive (60 s when enabled); 7: close the write half; 8: check connection (`-107` before connect or after reset). Boolean setters take 0 or 1. |
| 60 | `tcp_finish(fd)` | Retire the descriptor immediately. Allow up to 30 s for queued data and FIN before reclaiming the socket on a subsequent allocation. Process exit reclaims all slots. |
| 61 | `tcp_wait(interests, until, wake_word, expected)` | Wait for any selected socket, a wake, or an absolute uptime-tick deadline. Bits 0–7 select reads, 8–15 writes. The result uses those bits for ready interests, 16–23 for terminal errors, and 24–31 for received FIN with read interest. Timeout returns zero. Invalid descriptors return `-9`. |
| 62 | `document_resource(path, path_len, request)` | Size of a named immutable resource when `request` is null; otherwise positional read using three `u64` words `[destination, capacity, offset]`. Reads return at most 4096 bytes, zero at EOF. |
| 63 | `launch_url(dst, capacity)` | If `zenapp-url` is specified, copy a nonempty UTF-8 address of up to 2048 bytes from boot module 1. Returns length, `-2` if absent, or `-28` for insufficient capacity. Supplying an address does not grant network access. |
| 64 | `window_configuration()` | Width in bits 0–15, height in 16–31, focus in bit 32, reduced motion in bit 33. At most 1280×800. |
| 65 | `window_present(rgba, width, height)` | Copy one complete RGBA8 surface. `-11` if dimensions changed since call 64. |
| 66 | `window_event(dst, capacity)` | Dequeue four little-endian `u32` words `[kind, a, b, c]` followed by up to 2048 UTF-8 bytes. Zero means no event; `-28` leaves the event queued. [Event definitions](https://github.com/18zrr/ZenithOS/blob/v0.5.0/userland/browser/port/window_abi.rs). |
| 67 | `window_location(text, length, tabs)` | Report active URL and tab numbers; `tabs` packs the one-based active index in bits 0–15 and count in 16–31. |
| 68 | `download_save(name_descriptor, bytes, size)` | Consume the grant from a trusted Download event. `[name_ptr, name_len]` identifies a single sanitized name of up to 40 bytes. A null descriptor relinquishes the grant. At most 512 KiB, under `Downloads`; existing files are preserved. |
| 69 | `window_status(text, length)` | Set a UTF-8 status message of at most 128 bytes in the Browser toolbar. |

With **both** `zenapp-document` and `zenapp-resources`, module 2 is a
read-only ustar resource bundle of at most 4 MiB. Call 62 accepts absolute
UTF-8 paths (up to 100 bytes after the leading slash) matching regular short-name
members. It neither follows links nor interprets `..`. A missing grant or file
returns `-2`. The Rust `std::fs` backend uses this namespace for local
subresources; it does not expose the disk or the Browser profile.
On the desktop, call 62 resolves only immutable snapshots selected by the
user in Explorer, under `/opened/`. Closing Browser revokes all selections.

Calls 50–61 require `zenapp-network` (`-13` without it). TCP descriptors and
DNS handles are separate process-owned namespaces and do not share the legacy
document stream. There are no listening sockets, application UDP or IPv6.
Call 61 parks only the calling thread. An optional aligned 32-bit wake word
is compared with `expected` before parking: mismatch or a wake by call 27
returns `-11`. The caller increments the word before waking and recomputes
its interests after a change. A null pointer disables the comparison.

Calls 40–43 round nonzero lengths up to 4096 bytes. Exact addresses must be
page aligned. The boot app can use up to 128 MiB of anonymous mappings in a
region separate from the ELF, heap, TLS and stacks. Invalid ranges fail before
any page is changed. The loader reserves a contiguous region from the Limine
usable-memory map at launch. Unmapping makes space available within the
process; closing the process releases the entire reservation.

Calls 20–29 run under `zenapp`, outside the Linux compatibility dispatcher.
Stream calls 12–14 and 16 return `-13` without a network grant. The
experimental stream is process-wide. The caller serializes access and
disconnects before starting a different connection. Polling switches back
to the kernel page table; the process has no NIC register or DMA access.
Profile calls require `zenapp-profile` (`-13` without it) and a mounted
data disk. Names are single components of 1–56 ASCII letters, digits,
periods, hyphens or underscores; `.` and `..` are invalid. The boot broker
limits creation to 16 files and writes to 256 KiB per file. It services
requests on the kernel stack and page table while guest threads are paused.
The loader supports one x86-64 variant-II `PT_TLS` template (up to 64 KiB,
aligned start, power-of-two alignment up to one page). Each thread receives
its own initialized data, zeroed TLS tail, `FS` self-pointer and a guarded
RW/NX stack. Timer preemption and voluntary switches preserve general and
floating-point registers and `FS` base. An expired process watchdog still
terminates an app if all threads are waiting.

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

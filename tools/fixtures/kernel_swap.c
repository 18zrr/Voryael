/* Anonymous paging is opt-in. The process has no account file grant. */
#include "voryael.h"
typedef unsigned long word;
enum { PAGE = 4096, RUN = 16 * PAGE };
static volatile unsigned char *p;
static unsigned ready, go;
static word deadline;

static void wait_for(unsigned *flag) {
    while (!__atomic_load_n(flag, __ATOMIC_ACQUIRE)) {
        if (zen_uptime_ticks() > deadline) zen_exit(60);
        zen_call(25, 0, 0);
    }
}
static void peer(word cpu) {
    if (vor_set_affinity(cpu)) zen_exit(18);
    __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    wait_for(&go);
    __atomic_fetch_add((unsigned *)(p + 32), 1, __ATOMIC_SEQ_CST);
    zen_call(21, 33, 0);
    __builtin_unreachable();
}
static unsigned char pattern(unsigned i) {
    return (i * 13 + (i >> 12) * 29 + 7) & 255;
}

void _start(void) {
    const word size = 128UL << 20;
    long addr = zen_call4(40, 0, size, 3, 0);
    if (addr < 0 || vor_swapped_pages()) zen_exit(1);
#ifndef ASYNC
    if (zen_call3(30, (word)"ordered", 7, 0) != -13) zen_exit(1);
#endif
    word base = (addr + RUN - 1) & ~(word)(RUN - 1);
#ifdef ASYNC
    /* Keep both dirty runs and their untouched neighbour in one leaf.
     * A random leaf boundary could otherwise hide excess fault-around. */
    const word leaf = 512 * PAGE;
    base = (addr + leaf - 1) & ~(leaf - 1);
#endif
    p = (void *)base;
    long initial = vor_resident_pages();
#ifdef ASYNC
    long fd = zen_call3(30, (word)"paged", 5, 3);
    if (fd < 0) zen_exit(20);
    for (unsigned i = 0; i < 2 * RUN; ++i) p[i] = pattern(i);
    if (vor_resident_pages() != initial + 32 ||
        vor_pageout((void *)(base + 2 * RUN), 1) != -22 || vor_swapped_pages()) zen_exit(28);
    if (vor_pageout((void *)base, 16) != 16) zen_exit(21);
    long write = vor_submit_write(fd, (void *)base, RUN, 0);
    if (write <= 0 || vor_swapped_pages()) zen_exit(22);
    for (unsigned i = 0; i < RUN; ++i) p[i] = 0;
    long read = vor_submit_read(fd, 0, RUN);
    if (read <= write || vor_pageout((void *)base, 16) != 16 ||
        vor_reclaim_zeros((void *)base, 16) || vor_swapped_pages() != 16) zen_exit(23);
    if (vor_io_wait(read, zen_uptime_ticks() + 2000) != read ||
        vor_collect(write, 0, 0) != RUN || vor_collect(read, (void *)base, RUN - 1) != -28 ||
        zen_call3(41, base, RUN, 1) || vor_collect(read, (void *)base, RUN) != -14 ||
        vor_swapped_pages() != 16 || zen_call3(41, base, RUN, 3) ||
        vor_collect(read, (void *)base, RUN) != RUN || vor_swapped_pages()) zen_exit(24);
    for (unsigned i = 0; i < 2 * RUN; ++i)
        if (p[i] != pattern(i)) zen_exit(25);
    /* Free part of the full 128 MiB reservation for the file snapshot. */
    if (zen_call(42, base + 2 * RUN, RUN)) zen_exit(26);
    long view = vor_profile_map(fd, 0, RUN, VOR_PRIVATE);
    if (view < 0) zen_exit(26);
    *(volatile unsigned char *)view = 47;
    if (vor_pageout((void *)view, 1) != -22 || vor_profile_unmap((void *)view) ||
        zen_call(31, fd, 0) || vor_resident_pages() != initial + 32) zen_exit(27);
    static const char ok[] = "async snapshots and retried completion across page-in passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
#elif defined(SPARSE)
    /* A large policy must not commit a full set of records. Exercise a
     * 1-page I/O buffer, all reverse-map leaves, record leaf transitions,
     * removal in reverse order, and regrowth after the last page-in. */
    for (unsigned pass = 0; pass < 2; ++pass) {
        for (unsigned i = 0; i < 16; ++i) {
            unsigned off = i * 2048 * PAGE;
            p[off] = i + 81;
            p[off + PAGE - 1] = i + 36;
            if (vor_pageout((void *)(base + off), 1) != 1) zen_exit(66);
        }
        for (unsigned i = 0; i < 16; ++i) {
            unsigned off = (i * 2048 + 16) * PAGE;
            for (unsigned j = 0; j < RUN; ++j) p[off + j] = pattern(j) ^ i;
            if (vor_pageout((void *)(base + off), 16) != 16) zen_exit(67);
        }
        if (vor_reclaim_zeros((void *)base, 32) || vor_swapped_pages() != 272 ||
            vor_resident_pages() != initial) zen_exit(68);
        for (unsigned i = 16; i--;) {
            unsigned off = i * 2048 * PAGE;
            if (p[off] != i + 81 || p[off + PAGE - 1] != i + 36) zen_exit(69);
            for (unsigned j = 0; j < RUN; ++j)
                if (p[off + RUN + j] != (pattern(j) ^ i)) zen_exit(70);
            if (zen_call(43, base + off, PAGE) ||
                zen_call(43, base + off + RUN, RUN)) zen_exit(71);
        }
        if (vor_swapped_pages() || vor_resident_pages() != initial) zen_exit(72);
    }
    static const char ok[] = "sparse paging indexes reclaimed and regrown\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
#elif defined(FRAGMENT)
    for (unsigned i = 0; i < 2 * RUN; ++i) p[i] = pattern(i);
    if (vor_pageout((void *)base, 16) != 16) zen_exit(61);
    for (unsigned i = 0; i < 16; i += 2)
        if (zen_call(43, base + i * PAGE, PAGE)) zen_exit(62);
    if (vor_swapped_pages() != 8 || vor_pageout((void *)(base + RUN), 9) != -28 ||
        vor_pageout((void *)(base + RUN), 8) != 8 || vor_swapped_pages() != 16) zen_exit(63);
    for (unsigned i = 0; i < 2 * RUN; ++i) {
        unsigned char want = (i < RUN && !(i & PAGE)) ? 0 : pattern(i);
        if (p[i] != want) zen_exit(64);
    }
    if (vor_swapped_pages()) zen_exit(65);
    static const char ok[] = "eight disjoint swap slots reused and restored\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
#elif defined(READ_ERROR) || defined(WRITE_ERROR)
    /* Commit more than the clean LRU can hold before stopping the
     * controller. The first page must really be read from storage. */
    for (unsigned i = 0; i < 9 * RUN; ++i) p[i] = pattern(i);
    for (unsigned i = 0; i < 8; ++i)
        if (vor_pageout((void *)(base + i * RUN), 16) != 16) zen_exit(50);
    if (vor_swapped_pages() != 128 || vor_resident_pages() != initial + 16) zen_exit(51);
    static const char arm[] = "128 pages committed; ready for device fault\n";
    zen_write(arm, sizeof arm - 1);
    word until = zen_uptime_ticks() + 150;
    while (zen_uptime_ticks() < until) zen_call(25, 0, 0);
#ifdef READ_ERROR
    /* Failed broker access keeps the slot owned. A mandatory hardware
     * fault must terminate this process instead of supplying zeroes. */
    if (zen_call(3, base, 256) != -14 || vor_swapped_pages() != 128) zen_exit(52);
    unsigned char value = p[17];
    zen_exit(53 + (value == pattern(17)));
#else
    if (vor_pageout((void *)(base + 8 * RUN), 16) != -5 ||
        vor_swapped_pages() != 128 || vor_resident_pages() != initial + 16) zen_exit(55);
    for (unsigned i = 8 * RUN; i < 9 * RUN; ++i)
        if (p[i] != pattern(i)) zen_exit(56);
    if (zen_call(42, base, 9 * RUN) || vor_swapped_pages() ||
        vor_resident_pages() != initial) zen_exit(57);
    static const char ok[] = "failed writeback retained all 65536 resident bytes\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
#endif
#elif defined(PRESSURE) || defined(EXHAUST)
    /* Stop only after the hardware fault path itself has evicted pages. */
#ifdef EXHAUST
    const long target = 17;
#else
    const long target = 128;
#endif
    unsigned n = 0;
    for (; n < 32000 && vor_swapped_pages() < target; n += 16) {
        for (unsigned i = n; i < n + 16; ++i) {
            p[i * PAGE] = (i % 251) + 1;
            p[i * PAGE + PAGE - 1] = (i % 239) + 1;
        }
    }
    long evicted = vor_swapped_pages();
    if (evicted < target || n < 2048 || vor_resident_pages() + evicted != initial + n)
        zen_exit(40);
#ifdef EXHAUST
    if (evicted != target || vor_pageout((void *)(base + (n - 1) * PAGE), 1) != -28)
        zen_exit(44);
    static const char full[] = "automatic paging reached 17 slots; continuing pressure\n";
    zen_write(full, sizeof full - 1);
    for (; n < 32000; ++n) p[n * PAGE] = 77;
    zen_exit(45);
#endif
    /* Give the working set room before checking every surviving byte. */
    if (zen_call(42, base + (n / 2) * PAGE, (n - n / 2) * PAGE)) zen_exit(41);
    for (unsigned i = 0; i < n / 2; ++i) {
        if (p[i * PAGE] != (i % 251) + 1 || p[i * PAGE + PAGE - 1] != (i % 239) + 1)
            zen_exit(42);
    }
    if (vor_swapped_pages() || zen_call(42, base, n / 2 * PAGE) ||
        vor_resident_pages() != initial) zen_exit(43);
    static const char ok[] = "pressure evicted and restored anonymous pages\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
#else
    for (unsigned i = 0; i < 2 * RUN; ++i) p[i] = pattern(i);
    *(volatile unsigned *)(p + 32) = 0;
    long out = vor_pageout((void *)base, 16);
    if (out == -95) {
        if (vor_swapped_pages() || p[3] != pattern(3)) zen_exit(2);
        zen_exit(95);
    }
    if (out != 16 || vor_swapped_pages() != 16 || vor_resident_pages() != initial + 16)
        zen_exit(3);
#ifdef INTERRUPTED
    static const char pause[] = "swap transaction committed; awaiting interruption\n";
    zen_write(pause, sizeof pause - 1);
    for (;;) __asm__ volatile ("pause");
#endif
#ifdef PROTECT
    if (zen_call3(41, base, RUN, 1)) zen_exit(30);
    p[0] = 31;
    zen_exit(31);
#endif
    if (vor_pageout((void *)(base + 1), 1) != -22 ||
        vor_pageout((void *)base, 17) != -22 || vor_pageout((void *)base, 1) != -22 ||
        vor_pageout((void *)(base + 2 * RUN), 1) != -22 ||
        vor_pageout((void *)(base + RUN), 1) != -28 ||
        vor_pageout((void *)&deadline, 1) != -22) zen_exit(4);
    if (zen_call3(41, base, RUN, 0) || zen_call(3, base, 256) != -14 ||
        vor_swapped_pages() != 16 || zen_call3(41, base, RUN, 3)) zen_exit(5);
    deadline = zen_uptime_ticks() + 1000;
    long id = zen_call3(20, (word)peer, vor_affinity() & 2 ? 2 : 1, 16384);
    if (id <= 1 || vor_set_affinity(1)) zen_exit(6);
    wait_for(&ready);
    __atomic_store_n(&go, 1, __ATOMIC_RELEASE);
    __atomic_fetch_add((unsigned *)(p + 32), 1, __ATOMIC_SEQ_CST);
    if (zen_call(22, id, 0) || *(volatile unsigned *)(p + 32) != 2 || vor_swapped_pages())
        zen_exit(7);
    for (unsigned i = 0; i < 2 * RUN; ++i)
        if ((i < 32 || i > 35) && p[i] != pattern(i)) zen_exit(8);
    /* The broker must page in before validating a waiter or writing bytes. */
    if (vor_pageout((void *)base, 1) != 1 || zen_call3(26, base + 32, 99, 0) != -11 ||
        vor_swapped_pages() || vor_pageout((void *)base, 2) != 2 ||
        zen_call(3, base + PAGE - 1, 256) <= 1 || vor_swapped_pages() ||
        p[PAGE - 2] != pattern(PAGE - 2) || p[PAGE + 256] != pattern(PAGE + 256))
        zen_exit(9);
    if (vor_pageout((void *)(base + RUN), 16) != 16 ||
        zen_call3(41, base + RUN, RUN, 1) || p[RUN + 47] != pattern(RUN + 47) ||
        zen_call(3, base + RUN, 256) != -14 || vor_swapped_pages()) zen_exit(10);
    if (vor_pageout((void *)(base + RUN), 16) != 16 ||
        zen_call(43, base + RUN, 4 * PAGE) || vor_swapped_pages() != 12 ||
        zen_call4(40, base + RUN + 4 * PAGE, 4 * PAGE, 3, 1) != base + RUN + 4 * PAGE ||
        vor_swapped_pages() != 8 || p[RUN] || p[RUN + 4 * PAGE] ||
        zen_call(42, base + RUN, RUN) || vor_swapped_pages()) zen_exit(11);
    if (vor_pageout((void *)base, 16) != 16 || vor_resident_pages() != initial) zen_exit(12);
    static const char ok[] = "swap COW boundaries, permissions, copy and slot reuse passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0); /* Teardown must also reap currently evicted pages. */
#endif
}

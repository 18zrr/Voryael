/* Sparse faults and partial demotion in a guest smaller than the mapping.
 * The native backing counter excludes page tables and the shared zero page. */
#include "voryael.h"
typedef unsigned long word;
enum { PAGE = 4096, BLOCK = 65536, COUNT = 2046, DENSE = 256 };
static long stack_baseline;

static void check_exclusions(void) {
    long addr = zen_call4(40, 0, BLOCK, 3, 0);
    if (addr < 0) zen_exit(45);
    volatile unsigned char *p = (void *)addr;
    p[0] = 0;
    if (zen_call3(41, addr, PAGE, 0) || vor_reclaim_zeros((void *)addr, 1) ||
        zen_call3(41, addr, PAGE, 3) || p[0]) zen_exit(46);
    long child = vor_fork();
    if (!child) {
        if (vor_reclaim_zeros((void *)addr, 1)) zen_exit(47);
        p[0] = 0;
        if (vor_reclaim_zeros((void *)addr, 1) != 1 || p[0]) zen_exit(48);
        p[0] = 91;
        zen_exit(55);
    }
    if (child < 1 || vor_wait(child, 0) != 55 || p[0] ||
        vor_reclaim_zeros((void *)addr, 1)) zen_exit(49);
    p[0] = 0;
    if (vor_reclaim_zeros((void *)addr, 1) != 1 || zen_call(42, addr, BLOCK)) zen_exit(50);
    long shared = zen_call(119, PAGE, 3);
    if (shared < 0 || vor_reclaim_zeros((void *)shared, 1) != -12 ||
        zen_call(120, shared, 0)) zen_exit(51);
    static const char ok[] = "reclaim skipped inaccessible, shared and inherited COW pages\n";
    zen_write(ok, sizeof ok - 1);
}

static void check_zero_reclaim(void) {
    long addr = zen_call4(40, 0, 3 * BLOCK, 3, 0);
    if (addr < 0) zen_exit(41);
    word base = (addr + BLOCK - 1) & ~(word)(BLOCK - 1);
    volatile unsigned char *p = (void *)base;
    long before = vor_resident_pages();
    // Prime the previous two pages so a sequential store fills a dense
    // extent. Retain one byte in its last page and downgrade the first.
    for (unsigned j = 14; j < 32; ++j) p[j * PAGE] = 0;
    p[32 * PAGE - 1] = 77;
    void *start = (void *)(base + BLOCK);
    if (vor_resident_pages() != before + 18 || zen_call3(41, (word)start, PAGE, 1) ||
        vor_reclaim_zeros(start, 0) != -22 || vor_reclaim_zeros(start, 513) != -22 ||
        vor_reclaim_zeros((void *)(base + 1), 1) != -22 ||
        vor_reclaim_zeros(start, 16) != 15 || vor_resident_pages() != before + 3 ||
        vor_reclaim_zeros(start, 16) || p[BLOCK] || p[32 * PAGE - 1] != 77 ||
        zen_call(3, (word)start, 64) != -14) zen_exit(42);
    p[17 * PAGE] = 88;
    if (p[17 * PAGE] != 88 || p[BLOCK] || p[18 * PAGE] ||
        zen_call(42, base + 15 * PAGE, PAGE) ||
        vor_reclaim_zeros((void *)(base + 14 * PAGE), 2) != -12 ||
        vor_reclaim_zeros((void *)(base + 14 * PAGE), 1) != 1) zen_exit(43);
    if (zen_call(42, addr, base + 15 * PAGE - addr) ||
        zen_call(42, (word)start, addr + 3 * BLOCK - (word)start) ||
        vor_resident_pages() != before) zen_exit(44);
    static const char ok[] = "zero reclamation, retained byte, read-only aliases and refault passed\n";
    zen_write(ok, sizeof ok - 1);
}

static void check_run(void) {
    long addr = zen_call4(40, 0, 3 * BLOCK, 3, 0);
    if (addr < 0) zen_exit(31);
    word base = (addr + BLOCK - 1) & ~(word)(BLOCK - 1);
    volatile unsigned char *p = (void *)base;
    long cost = vor_resident_pages();
    // Prime the supervisor's zero alias without touching the user PTE.
    // Two consecutive stores lead into a completely unused aligned run.
    if (zen_call3(26, base + 23 * PAGE, 99, 0) != -11) zen_exit(32);
    p[14 * PAGE] = 10;
    p[15 * PAGE] = 20;
    if (p[16 * PAGE] || vor_resident_pages() != cost + 18) zen_exit(33);
    for (unsigned j = 16; j < 32; ++j) {
        if (p[j * PAGE]) zen_exit(34);
        p[j * PAGE] = j;
    }
    if (zen_call3(26, base + 23 * PAGE, 0, zen_uptime_ticks() + 1) != -11) zen_exit(35);
    // Keep only one frame of the former dense run. Fork, write to the
    // inherited frame and promote its neighbour independently in the child.
    if (zen_call(43, base + 14 * PAGE, 9 * PAGE) ||
        zen_call(43, base + 24 * PAGE, 8 * PAGE) || vor_resident_pages() != cost + 1) zen_exit(36);
    long child = vor_fork();
    if (!child) {
        if (p[23 * PAGE] != 23 || p[24 * PAGE]) zen_exit(37);
        p[23 * PAGE] = 88;
        p[24 * PAGE] = 77;
        if (p[23 * PAGE] != 88 || p[24 * PAGE] != 77) zen_exit(38);
        zen_exit(42);
    }
    if (child < 1 || vor_wait(child, 0) != 42 || p[23 * PAGE] != 23 || p[24 * PAGE]) zen_exit(39);
    p[23 * PAGE] = 44;
    if (p[23 * PAGE] != 44 || zen_call(42, addr, 3 * BLOCK) || vor_resident_pages() != cost)
        zen_exit(40);
}

static void check_stream(void) {
    /* A fresh 2 MiB leaf permits four aligned extents. Verify the exact
     * bound as well as every reason to stop before the next extent. */
    const word leaf = 512 * PAGE;
    for (unsigned test = 0; test < 6; ++test) {
        long addr = zen_call4(40, 0, 3 * leaf, 3, 0);
        if (addr < 0) zen_exit(52);
        word base = (addr + leaf - 1) & ~(leaf - 1);
        if (test == 1) base += leaf - 2 * BLOCK;
        volatile unsigned char *p = (void *)base;
        word boundary = base + 2 * BLOCK + 7 * PAGE;
        if (test == 2 && zen_call3(41, boundary, PAGE, 1)) zen_exit(53);
        if (test == 3) p[boundary - base] = 91;
        if (test == 4 && zen_call(42, boundary, PAGE)) zen_exit(54);
        long before = vor_resident_pages();
        unsigned first = test == 5 ? 14 : 0;
        for (unsigned i = first; i < 16; ++i) p[i * PAGE] = 1;
        if (p[BLOCK] || vor_resident_pages() != before + 16 - first + (test ? 16 : 64))
            zen_exit(55);
        if ((test == 2 && (p[boundary - base] || zen_call(3, boundary, 32) != -14)) ||
            (test == 3 && p[boundary - base] != 91) ||
            (test == 4 && zen_call4(40, boundary, PAGE, 3, 0) != (long)boundary)) zen_exit(56);
        if (zen_call(42, addr, 3 * leaf)) zen_exit(57);
    }
    static const char ok[] = "dense stream: dirty history, 256 KiB cap, leaf, protection, data and hole passed\n";
    zen_write(ok, sizeof ok - 1);
}

static void check_stack(word size) {
    word range[2];
    if (zen_call(29, zen_call(24, 0, 0), (word)range) ||
        range[1] < size - PAGE || range[1] > size + PAGE) zen_exit(24);
    volatile unsigned char *p = (void *)range[0];
    long before = vor_resident_pages();
    if (size == 4 * PAGE && before != stack_baseline + 1) zen_exit(30);
    if (before >= 128 || p[0] || p[PAGE] || p[size / 2] ||
        zen_call(3, range[0] - 1, 256) != -14 || vor_resident_pages() != before) zen_exit(25);
    p[0] = 97;
    if (p[0] != 97 || p[PAGE] || vor_resident_pages() != before + 1 ||
        zen_call(3, range[0] + 2 * PAGE - 1, 256) <= 1 ||
        vor_resident_pages() != before + 3 || !p[2 * PAGE] ||
        zen_call(43, range[0], PAGE) != -12) zen_exit(26);
    if (size != 1 << 20) {
        zen_call(21, 97, 0);
        __builtin_unreachable();
    }
    long child = vor_fork();
    if (!child) {
        if (p[0] != 97 || p[size / 2]) zen_exit(27);
        p[0] = 1;
        p[size / 2] = 2;
        zen_exit(42);
    }
    if (child < 1 || vor_wait(child, 0) != 42 || p[0] != 97 || p[size / 2]) zen_exit(28);
}

void _start(void) {
    const word size = 128UL << 20;
    long tables = vor_table_pages();
    if (tables != 8 && tables != 10) zen_exit(17);
    long addr = zen_call4(40, 0, size, 3, 0);
    if (addr < 0) zen_exit(1);
    /* A 128 MiB interval spans either 64 or 65 hardware leaf pairs. */
    long extra = 2 * (64 + !!(addr & ((2 << 20) - 1)));
    if (vor_table_pages() != tables + extra) zen_exit(18);
    word base = (addr + BLOCK - 1) & ~(word)(BLOCK - 1);
    volatile unsigned char *p = (void *)base;
    long initial = vor_resident_pages();
    if (initial < 16 || initial >= 64) zen_exit(2);
    for (unsigned i = 0; i < COUNT; i++) {
        if (p[i * BLOCK]) zen_exit(3);
        p[i * BLOCK] = (i % 251) + 1;
    }
    if (vor_resident_pages() != initial + COUNT) zen_exit(4);
    if (zen_call(43, base, DENSE * BLOCK)) zen_exit(5);
    if (vor_resident_pages() != initial + COUNT - DENSE) zen_exit(6);
    for (unsigned i = 0; i < DENSE * BLOCK; i += PAGE) {
        if (p[i]) zen_exit(7);
        p[i] = (i / PAGE % 251) + 1;
    }
    if (vor_resident_pages() != initial + COUNT + 15 * DENSE) zen_exit(8);
    /* Keep two non-adjacent pages of each dense run, repeatedly discarding
     * the interior and checking both surviving values and zero aliases. */
    for (unsigned i = 0; i < DENSE; i++) {
        if (zen_call(43, base + i * BLOCK + PAGE, BLOCK - 2 * PAGE)) zen_exit(9);
    }
    if (vor_resident_pages() != initial + COUNT + DENSE) zen_exit(10);
    for (unsigned i = 0; i < COUNT; i++) {
        unsigned off = i * BLOCK;
        if (i >= DENSE) {
            if (p[off] != (i % 251) + 1) zen_exit(11);
        } else {
            if (p[off] != (16 * i % 251) + 1 ||
                p[off + 15 * PAGE] != ((16 * i + 15) % 251) + 1) zen_exit(12);
            for (unsigned n = 1; n < 15; n++) if (p[off + n * PAGE]) zen_exit(13);
            /* Copy through the broker across two noncontiguous pages. */
            word dst = base + off + 3 * PAGE - 1;
            long len = zen_call(3, dst, 256);
            if (len <= 1 || !p[off + 3 * PAGE - 1] || !p[off + 3 * PAGE]) zen_exit(14);
        }
    }
    if (vor_resident_pages() != initial + COUNT + 3 * DENSE) zen_exit(15);
    if (zen_call(42, addr, size) || vor_resident_pages() != initial ||
        vor_table_pages() != tables) zen_exit(16);
    /* A single discard spans partial chunks and leaf tables with mixed
     * protections. Neither the two neighbors nor read permissions change. */
    long range = zen_call4(40, 0, 520 * PAGE, 3, 0);
    if (range < 0) zen_exit(19);
    p = (void *)range;
    for (unsigned j = 0; j < 520; j++) p[j * PAGE] = 77;
    if (zen_call3(41, range + 2 * PAGE, PAGE, 1) ||
        zen_call3(41, range + 3 * PAGE, PAGE, 0) ||
        zen_call(43, range + PAGE, 518 * PAGE)) zen_exit(20);
    if (p[0] != 77 || p[519 * PAGE] != 77 || p[2 * PAGE] ||
        vor_resident_pages() != initial + 2 ||
        zen_call(3, range + 2 * PAGE, 256) != -14 ||
        zen_call(3, range + 3 * PAGE, 256) != -14 ||
        zen_call3(41, range + 3 * PAGE, PAGE, 3)) zen_exit(21);
    for (unsigned j = 1; j < 519; j++) if (p[j * PAGE]) zen_exit(22);
    p[3 * PAGE] = 91;
    if (p[3 * PAGE] != 91 || p[2 * PAGE] || p[4 * PAGE] ||
        zen_call(42, range, 520 * PAGE) || vor_resident_pages() != initial ||
        vor_table_pages() != tables) zen_exit(23);
    check_zero_reclaim();
    check_exclusions();
    check_stream();
    check_stack(1 << 20);
    check_run();
    stack_baseline = vor_resident_pages();
    // Alternate small and large stacks at the same top. Exercise promotion
    // from one frame on a store and on a copyout straddling a page boundary.
    for (unsigned i = 0; i < 8; ++i) {
        word bytes = (i & 1) ? 4 * PAGE : 8 << 20;
        long t = zen_call3(20, (word)check_stack, bytes, bytes);
        word value;
        if (t <= 1 || zen_call(28, t, (word)&value) || value != 97 ||
            vor_resident_pages() != stack_baseline) zen_exit(29);
    }
    static const char ok[] = "demand stacks, guard, copyout and fork isolation passed\n"
                             "sparse pages, dense demotion, copyout and reclamation passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

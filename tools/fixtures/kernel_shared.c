/* Race read and write faults across multiple CPUs on the same anonymous
 * pages. Simultaneous atomic increments must survive fault-around, repeated
 * discard, protection changes, migration and reuse of the address range. */
#include "voryael.h"
typedef unsigned long word;
enum { PAGES = 48, ROUNDS = 8 };
static unsigned *shared;
static unsigned ncpus, ready, go, complete, seen;
static long ids[32];

static void spin(unsigned *value, unsigned target) {
    word limit = zen_uptime_ticks() + 1000;
    while (__atomic_load_n(value, __ATOMIC_ACQUIRE) < target) {
        if (zen_uptime_ticks() > limit) zen_exit(22);
        zen_call(25, 0, 0);
    }
}

static void check(unsigned round) {
    for (unsigned page = 0; page < PAGES; ++page) {
        unsigned *p = shared + page * 1024;
        if (__atomic_fetch_add(p, 1, __ATOMIC_SEQ_CST) >= ncpus) zen_exit(5);
        if (__atomic_fetch_add(p + 1023, 1, __ATOMIC_SEQ_CST) >= ncpus) zen_exit(6);
    }
    __atomic_fetch_add(&complete, 1, __ATOMIC_RELEASE);
}

static void worker(word i) {
    if (vor_set_affinity(1u << i) || vor_cpu() != i) zen_exit(2);
    __atomic_fetch_or(&seen, 1u << i, __ATOMIC_ACQ_REL);
    __atomic_fetch_add(&ready, 1, __ATOMIC_RELEASE);
    for (unsigned round = 1; round <= ROUNDS; ++round) {
        spin(&go, round);
        check(round);
    }
    if (vor_set_affinity(1) || vor_cpu() || vor_migrations() < 1) zen_exit(7);
    zen_call(21, i, 0);
    __builtin_unreachable();
}

void _start(void) {
    unsigned mask = vor_affinity();
    ncpus = 32 - __builtin_clz(mask);
    long addr = zen_call4(40, 0, PAGES * 4096, 3, 0);
    if (addr < 0) zen_exit(1);
    shared = (void *)addr;
    for (unsigned i = 1; i < ncpus; ++i) {
        ids[i] = zen_call3(20, (word)worker, i, 16384);
        if (ids[i] < 2) zen_exit(3);
    }
    if (vor_set_affinity(1)) zen_exit(4);
    spin(&ready, ncpus - 1);
    if ((__atomic_load_n(&seen, __ATOMIC_ACQUIRE) | 1) != mask) zen_exit(8);
    for (unsigned round = 1; round <= ROUNDS; ++round) {
        __atomic_store_n(&go, round, __ATOMIC_RELEASE);
        check(round);
        spin(&complete, round * ncpus);
        if (zen_call3(41, addr, PAGES * 4096, 1)) zen_exit(9);
        for (unsigned j = 0; j < PAGES; ++j) {
            unsigned *p = shared + 1024 * j;
            if (*p != ncpus || p[1023] != ncpus) zen_exit(10);
        }
        if (zen_call3(41, addr, PAGES * 4096, 3) ||
            zen_call(43, addr, PAGES * 4096)) zen_exit(11);
    }
    for (unsigned i = 1; i < ncpus; ++i) {
        word value = 0;
        if (zen_call(28, ids[i], (word)&value) || value != i) zen_exit(12);
    }
    if (zen_call(42, addr, PAGES * 4096)) zen_exit(13);
    if (zen_call4(40, addr, PAGES * 4096, 3, 0) != addr) zen_exit(14);
    for (unsigned i = 0; i < PAGES * 1024; ++i) if (shared[i]) zen_exit(15);
    static const char ok[] = "shared faults, protection, discard and migration passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

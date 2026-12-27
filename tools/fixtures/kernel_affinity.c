/* A movable leader must not strand an eligible CPU behind a chain of
 * narrower masks. Every worker stays runnable until the final sample. */
#include "voryael.h"
typedef unsigned long word;
struct state { unsigned ready, stop, error; };
static struct state *state;
static unsigned width;

static void worker(word i) {
    unsigned mask = width < 2 ? 1 : (i == 1 || width == 2 ? 3 : 6);
    if (vor_set_affinity(mask)) zen_exit(12);
    __atomic_fetch_add(&state->ready, 1, __ATOMIC_ACQ_REL);
    while (!__atomic_load_n(&state->stop, __ATOMIC_ACQUIRE)) {
        long cpu = vor_cpu();
        if (cpu < 0 || cpu >= 32 || !(mask & (1u << cpu)))
            __atomic_store_n(&state->error, 1, __ATOMIC_RELEASE);
        zen_call(25, 0, 0);
    }
}

static void thread(word i) {
    worker(i);
    zen_call(21, 0, 0);
    __builtin_unreachable();
}

static void run(int family, unsigned high) {
    if (vor_set_affinity(1) || vor_cpu()) zen_exit(1);
    *state = (struct state){0};
    long child = family ? vor_fork() : 0;
    if (child < 0) zen_exit(2);
    long tids[4];
    if (!child) {
        for (unsigned i = 1 + family; i <= 3; i++) {
            tids[i] = zen_call3(20, (word)thread, i, 16384);
            if (tids[i] < 2) zen_exit(3);
        }
    }
    if (family && !child) {
        worker(1);
    } else {
        while (__atomic_load_n(&state->ready, __ATOMIC_ACQUIRE) != 3)
            zen_call(25, 0, 0);
        struct vor_thread_usage first, last;
        if (vor_thread_usage(0, &first) || first.affinity != 1 || first.tid != 1) zen_exit(16);
        for (unsigned i = 0; i < 64; ++i) {
            if (vor_set_affinity(1) || vor_cpu()) zen_exit(4);
            if (vor_set_affinity(1 | (1u << high))) zen_exit(5);
            long actual = vor_cpu();
            if (width >= 4 && actual != high) zen_exit(6 + family);
            if (actual != 0 && actual != high) zen_exit(8);
        }
        if (width >= 4 && vor_migrations() < 127) zen_exit(9);
        if (vor_thread_usage(1, &last) || last.state != VOR_RUNNABLE ||
            last.affinity != (1u | (1u << high)) || last.runtime_tsc <= first.runtime_tsc ||
            last.slices <= first.slices || last.migrations < first.migrations ||
            (width >= 4 && last.migrations - first.migrations < 127) ||
            last.migrations > (word)vor_migrations()) zen_exit(17);
        __atomic_store_n(&state->stop, 1, __ATOMIC_RELEASE);
    }
    if (!child) {
        for (unsigned i = 1 + family; i <= 3; i++)
            if (zen_call(22, tids[i], 0)) zen_exit(10);
        if (family) zen_exit(41);
    } else if (vor_wait(child, 0) != 41) zen_exit(11);
    if (__atomic_load_n(&state->error, __ATOMIC_ACQUIRE)) zen_exit(13);
}

void _start(void) {
    unsigned mask = vor_affinity();
    if (!mask) zen_exit(14);
    unsigned high = 31 - __builtin_clz(mask);
    width = high + 1;
    long page = vor_shared_map(4096, VOR_CHILD_WRITE);
    if (page < 0) zen_exit(15);
    state = (struct state *)page;
    run(0, high);
    run(1, high);
    static const char ok[] = "affinity: 128 placement changes across local and family queues passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

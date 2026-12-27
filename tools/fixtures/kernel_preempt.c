/* Two pinned CPU queues, two CPU-bound threads each. No voluntary yields
 * during the measured interval. Sample the shared tick infrequently enough
 * that a scalar syscall budget cannot be the only preemption mechanism. */
#include "voryael.h"
typedef unsigned long word;
enum { MEMBERS = 4, TICKS = 48 };
static unsigned high, arrived;
static word start;
static struct {
    word work;
    unsigned seen;
    unsigned char padding[52];
} __attribute__((aligned(64))) sample[MEMBERS];

static void compete(word id) {
    unsigned cpu = (id & 1) ? high : 0;
    if (vor_set_affinity(1u << cpu) || vor_cpu() != cpu) zen_exit(2);
    word tid = zen_call(24, 0, 0);
    if (tid != id + 1) zen_exit(3);
    if (__atomic_add_fetch(&arrived, 1, __ATOMIC_ACQ_REL) == MEMBERS)
        __atomic_store_n(&start, zen_uptime_ticks() + 4, __ATOMIC_RELEASE);
    word begin;
    while (!(begin = __atomic_load_n(&start, __ATOMIC_ACQUIRE))) zen_call(25, 0, 0);
    word previous = 0, x = id + 1;
    for (;;) {
        for (unsigned j = 0; j < 65536; ++j) x = 1664525 * x + 1013904223;
        __asm__ volatile ("" : "+r"(x) :: "memory");
        word tick = zen_uptime_ticks();
        if (tick >= begin + TICKS) break;
        if (tick >= begin && tick != previous) {
            if ((word)zen_call(24, 0, 0) != tid || vor_cpu() != cpu) zen_exit(4);
            sample[id].seen++;
            previous = tick;
        }
    }
    sample[id].work = x;
    if (id) {
        zen_call(21, id + 50, 0);
        __builtin_unreachable();
    }
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    long all = vor_affinity();
    if (all <= 0) zen_exit(1);
    high = 31 - __builtin_clz((unsigned)all);
    for (word i = 1; i < MEMBERS; ++i)
        if (zen_call3(20, (word)compete, i, 16384) != (long)i + 1) zen_exit(5);
    compete(0);
    for (word i = 1; i < MEMBERS; ++i) {
        word value;
        if (zen_call(28, i + 1, (word)&value) || value != i + 50) zen_exit(6);
    }
    for (unsigned i = 0; i < MEMBERS; ++i)
        if (sample[i].seen < TICKS / 8 || !sample[i].work) zen_exit(7 + i);
    static const char ok[] = "four pinned threads preempted without voluntary yields\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

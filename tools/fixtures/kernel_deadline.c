/* A boot process cannot renew its 90 s wall deadline by returning to
   the broker. Keep using the scalar clock across multiple trap budgets. */
#include "voryael.h"

static unsigned started;

static void peer(unsigned long cpu) {
    if (vor_set_affinity(cpu) || vor_cpu() == 0) zen_exit(11);
    __atomic_store_n(&started, 1, __ATOMIC_RELEASE);
    for (;;) __asm__ volatile ("pause");
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    unsigned long all = vor_affinity();
    if (all & 2) {
        if (zen_call3(20, (unsigned long)peer, 2, 16384) != 2) zen_exit(10);
        while (!__atomic_load_n(&started, __ATOMIC_ACQUIRE)) zen_call(25, 0, 0);
    }
    if (vor_set_affinity(1) || vor_cpu() != 0) zen_exit(7);
    long start = zen_uptime_ticks();
    while (zen_uptime_ticks() - start < 8980) {}
    static const char mark[] = "deadline: final broker call\n";
    if (zen_write(mark, sizeof(mark) - 1) != sizeof(mark) - 1) zen_exit(8);
    if (all & 2) {
        static const char parallel[] = "deadline: peer running without traps\n";
        zen_write(parallel, sizeof parallel - 1);
    }
    while (zen_uptime_ticks() - start < 9050) {
        for (unsigned i = 0; i < 8192; ++i) __asm__ volatile ("pause");
    }
    zen_exit(9);
}

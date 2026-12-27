/* A sleeping task, an AP-only queue and a fork family all use the same
 * absolute launch limit. Reaching zen_exit in any participant is a failure. */
#include "voryael.h"

static unsigned parked;
static long origin;

static void compute(unsigned long peer) {
    if (vor_cpu() != 1 || zen_call(24, 0, 0) != (long)peer + 1) zen_exit(2);
    if (peer) {
        static const char message[] = "timeout: remote thread running\n";
        zen_write(message, sizeof message - 1);
    }
    while (zen_uptime_ticks() - origin < 140)
        for (unsigned j = 0; j < 65536; ++j) __asm__ volatile ("pause");
    zen_exit(3);
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    origin = zen_uptime_ticks();
    long mask = vor_affinity();
    if (mask == 1) {
        static const char message[] = "timeout: parked until launch boundary\n";
        zen_write(message, sizeof message - 1);
        zen_call3(26, (unsigned long)&parked, 0, origin + 96);
        zen_exit(4);
    }
    if (mask == 3) {
        if (vor_set_affinity(2) || zen_call3(20, (unsigned long)compute, 1, 16384) != 2)
            zen_exit(5);
        compute(0);
    }
    /* Spend part of the launch budget before forking. The child cannot
     * restart that budget or resume a parent waiting past the deadline. */
    while (zen_uptime_ticks() - origin < 32) __asm__ volatile ("pause");
    long pid = vor_fork();
    if (pid < 0) zen_exit(6);
    if (!pid) {
        static const char message[] = "timeout: child inherited deadline\n";
        zen_write(message, sizeof message - 1);
        zen_call3(26, (unsigned long)&parked, 0, origin + 120);
        zen_exit(7);
    }
    vor_wait(pid, 0);
    zen_exit(8);
}

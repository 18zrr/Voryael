#ifndef KERNEL_WAIT_H
#define KERNEL_WAIT_H

#include "voryael.h"

/* Use only when the observer controls the operation that ends the wait.
 * The helper neither interrupts the target nor consumes a join result. */
static struct vor_thread_usage expect_state(unsigned long tid, enum vor_thread_state state,
                                            unsigned long deadline) {
    struct vor_thread_usage t;
    for (;;) {
        if (zen_uptime_ticks() >= deadline || vor_thread_usage(tid, &t) || t.tid != tid)
            zen_exit(60);
        if (t.state == state) return t;
        if (t.state != VOR_RUNNABLE) zen_exit(61);
        zen_call(25, 0, 0);
    }
}
#endif

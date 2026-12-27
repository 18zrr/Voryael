/* Keep the parent runnable on CPU 0 while a mobile peer requests each
   placement class. The harness independently checks QMP socket/core IDs. */
#include "voryael.h"
typedef unsigned long word;
static unsigned ready, done, choices[5], moves;
static word deadline;

static void await(unsigned *flag) {
    while (!__atomic_load_n(flag, __ATOMIC_ACQUIRE)) {
        if (zen_uptime_ticks() > deadline) zen_exit(2);
        __asm__ volatile ("pause");
    }
}

static void peer(word allowed) {
    await(&ready);
    if (vor_affinity() != allowed || vor_policy_set(VOR_BALANCED) != VOR_BALANCED) zen_exit(3);
    choices[0] = vor_cpu();
    if (vor_policy_set(VOR_EFFICIENCY) != VOR_BALANCED) zen_exit(4);
    choices[1] = vor_cpu();
    if (vor_policy_set(VOR_PERFORMANCE) != VOR_EFFICIENCY) zen_exit(5);
    choices[2] = vor_cpu();
    unsigned last = 31 - __builtin_clz((unsigned)allowed);
    if (vor_set_affinity(1u << last) || vor_policy_set(VOR_EFFICIENCY) != VOR_PERFORMANCE)
        zen_exit(6);
    choices[3] = vor_cpu();
    if (choices[3] != last || vor_set_affinity(allowed)) zen_exit(7);
    choices[4] = vor_cpu();
    long migrations = vor_migrations();
    if (migrations < 1 || migrations > 99) zen_exit(8);
    moves = migrations;
    __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
    zen_call(21, 21, 0);
    __builtin_unreachable();
}

void _start(void) {
    word allowed = vor_affinity();
    if (allowed < 15 || vor_cpu() != 0) zen_exit(1);
    deadline = zen_uptime_ticks() + 500;
    long tid = zen_call3(20, (word)peer, allowed, 16384);
    if (tid < 2 || vor_set_affinity(1) || vor_cpu() != 0) zen_exit(9);
    __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    await(&done);
    word status;
    if (zen_call(28, tid, (word)&status) || status != 21 || vor_cpu() != 0) zen_exit(10);
    char msg[] = "placements=00 00 00 00 00\nmoves=00\n";
    for (unsigned i = 0; i < 5; ++i) {
        if (choices[i] >= 32) zen_exit(11);
        msg[11 + i * 3] += choices[i] / 10;
        msg[12 + i * 3] += choices[i] % 10;
    }
    msg[sizeof msg - 4] += moves / 10;
    msg[sizeof msg - 3] += moves % 10;
    zen_write(msg, sizeof msg - 1);
    zen_exit(0);
}

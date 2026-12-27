/* Quotas count runnable threads, waiters and unjoined results. A failed
 * spawn/join must neither consume a TID nor resurrect a recycled slot. */
#include "kernel_wait.h"
typedef unsigned long word;
enum { WORKERS = 80, CYCLES = 10000 };
static word ids[WORKERS], stacks[WORKERS][2];
static unsigned started, released, exited;
static word pid;

static void park(word n) {
    word id = zen_call(24, 0, 0);
    if (id <= 1 || zen_call(17, 0, 0) != pid) zen_exit(2);
    if (zen_call(29, id, (word)stacks[n])) zen_exit(3);
    word local = (word)&id;
    if (local < stacks[n][0] || local >= stacks[n][0] + stacks[n][1]) zen_exit(4);
    __atomic_fetch_add(&started, 1, __ATOMIC_RELEASE);
    while (!__atomic_load_n(&released, __ATOMIC_ACQUIRE)) {
        long rc = zen_call3(26, (word)&released, 0, zen_uptime_ticks() + 500);
        if (rc && rc != -11) zen_exit(5);
    }
    __atomic_fetch_add(&exited, 1, __ATOMIC_RELEASE);
    zen_call(21, n * 13 + 19, 0);
    __builtin_unreachable();
}

static void once(word n) {
    zen_call(21, n ^ 0x5987, 0);
    __builtin_unreachable();
}

static void held(word unused) {
    if (zen_call3(26, (word)&released, 1, zen_uptime_ticks() + 500) != -4) zen_exit(26);
    zen_call(21, 17, 0);
    __builtin_unreachable();
}

static void detach(word last) {
    struct vor_thread_usage t;
    word until = zen_uptime_ticks() + 400;
    long id = zen_call3(20, (word)held, 0, 16384);
    if (id != last + 1 || expect_state(id, VOR_WAIT_WORD, until).detached ||
        zen_call(23, id, 0) || !expect_state(id, VOR_WAIT_WORD, until).detached ||
        zen_call(22, id, 0) != -22 || vor_interrupt(id)) zen_exit(27);
    for (;;) {
        long result = vor_thread_usage(id, &t);
        if (result == -3) break;
        if (result || t.tid != id || t.state != VOR_RUNNABLE || !t.detached ||
            zen_uptime_ticks() >= until) zen_exit(28);
        zen_call(25, 0, 0);
    }
    long next = zen_call3(20, (word)once, 0, 4096);
    if (next != id + 1 || expect_state(next, VOR_FINISHED, until).detached ||
        vor_thread_usage(id, &t) != -3 || zen_call(23, next, 0) ||
        vor_thread_usage(next, &t) != -3 || zen_call(22, next, 0) != -3) zen_exit(29);
}

static void snapshot(void) {
    struct vor_thread_usage t;
    if (sizeof t != 56 || vor_thread_usage(0, &t) || t.tid != 1 ||
        t.state != VOR_RUNNABLE || !t.detached || t.affinity != 1 ||
        !t.runtime_tsc || !t.slices || vor_thread_usage(~0UL, &t) != -3 ||
        zen_call3(133, 1, (word)&t, sizeof t - 1) != -22 ||
        zen_call3(133, 1, (word)&t, sizeof t + 1) != -22 ||
        vor_thread_usage(1, (void *)~0UL) != -14) zen_exit(21);
    long base = zen_call4(40, 0, 8192, 3, 0);
    if (base < 0) zen_exit(22);
    struct vor_thread_usage *p = (void *)(base + 4096 - 8);
    p->tid = 0x1234;
    if (zen_call3(41, base + 4096, 4096, 1) ||
        vor_thread_usage(1, p) != -14 || p->tid != 0x1234 ||
        zen_call3(41, base + 4096, 4096, 3) ||
        vor_thread_usage(1, p) || p->tid != 1 || p->runtime_tsc < t.runtime_tsc ||
        p->slices <= t.slices || zen_call(42, base, 8192)) zen_exit(23);
}

void _start(void) {
    pid = zen_call(17, 0, 0);
    if (!pid || vor_parent() || vor_pgrp() != pid || vor_session() != pid) zen_exit(1);
    if (vor_policy_set(VOR_EFFICIENCY) != VOR_BALANCED ||
        vor_policy_set(VOR_PERFORMANCE) != VOR_EFFICIENCY ||
        vor_policy_set(VOR_BALANCED) != VOR_PERFORMANCE || zen_call(105, 3, 0) != -22) zen_exit(6);
    if (vor_set_affinity(1)) zen_exit(7);
    snapshot();
    word last = 1;
    for (unsigned i = 0; i < WORKERS; ++i) {
        long id = zen_call3(20, (word)park, i, 16384);
        if (id != last + 1) zen_exit(8);
        ids[i] = last = id;
    }
    if (zen_call3(20, (word)once, 0, 4096) != -11) zen_exit(9);
    word deadline = zen_uptime_ticks() + 400;
    while (__atomic_load_n(&started, __ATOMIC_ACQUIRE) != WORKERS) {
        if (zen_uptime_ticks() > deadline) zen_exit(10);
        zen_call(25, 0, 0);
    }
    for (unsigned i = 0; i < WORKERS; ++i) {
        struct vor_thread_usage t = expect_state(ids[i], VOR_WAIT_WORD, deadline);
        if (t.affinity != 1 || !t.runtime_tsc || !t.slices || t.detached) zen_exit(24);
        for (unsigned j = 0; j < i; ++j)
            if (stacks[i][0] == stacks[j][0]) zen_exit(11);
    }
    __atomic_store_n(&released, 1, __ATOMIC_RELEASE);
    long woken = zen_call(27, (word)&released, WORKERS + 1);
    if (woken != WORKERS) zen_exit(12);
    struct vor_thread_usage final = expect_state(ids[0], VOR_FINISHED, deadline);
    struct vor_thread_usage again;
    if (zen_call(28, ids[0], -1UL) != -14) zen_exit(13);
    if (!final.runtime_tsc || !final.slices || final.affinity != 1 || final.detached ||
        vor_thread_usage(ids[0], &again) || again.tid != final.tid || again.state != final.state ||
        again.runtime_tsc != final.runtime_tsc || again.migrations != final.migrations ||
        again.slices != final.slices || again.affinity != final.affinity || again.detached)
        zen_exit(25);
    for (int i = WORKERS - 1; i >= 0; --i) {
        word value = 0;
        if (zen_call(28, ids[i], (word)&value) || value != i * 13 + 19 ||
            zen_call(22, ids[i], 0) != -3) zen_exit(14);
    }
    if (__atomic_load_n(&exited, __ATOMIC_ACQUIRE) != WORKERS ||
        vor_thread_usage(ids[0], &again) != -3) zen_exit(15);
    if (zen_call3(26, (word)&started, WORKERS, zen_uptime_ticks() + 2) != -110 ||
        zen_call(27, (word)&started, 1)) zen_exit(16);
    for (unsigned i = 0; i < CYCLES; ++i) {
        word value = 0;
        long id = zen_call3(20, (word)once, i, 4096);
        if (id != last + 1 || zen_call(22, last, 0) != -3 ||
            zen_call(28, id, (word)&value) || value != (i ^ 0x5987)) zen_exit(17);
        last = id;
    }
    if (vor_thread_usage(ids[0], &again) != -3) zen_exit(18);
    detach(last);
    if (vor_thread_tsc() <= 0 || vor_migrations() < 0) zen_exit(20);
    static const char counts[] = "thread snapshots: 80 parked, final accounting and stale IDs passed\n";
    zen_write(counts, sizeof counts - 1);
    static const char ok[] = "80 waiters, quota, timeout and 10000 joins passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

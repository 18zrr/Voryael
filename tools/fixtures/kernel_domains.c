/* Process scheduling, shared wait identities, IPC readiness and reaping.
 * The two weighted competitors must both execute on CPU 0. If an AP is
 * present, a third thread in the parent occupies an uncontested CPU. */
#include "kernel_wait.h"
#include "kernel_epochs.h"
typedef unsigned long word;
enum { PAGE = 4096, TICKS = 180 };
static unsigned *shared, *removed;
static word deadline;
static unsigned local, app_ready, stopping;
static long parent;

static void report(const char *label, unsigned n) {
    char buf[64];
    unsigned i = 0, scale = 1;
    while (*label) buf[i++] = *label++;
    buf[i++] = '=';
    while (scale <= n / 10) scale *= 10;
    do { buf[i++] = '0' + n / scale % 10; } while ((scale /= 10));
    buf[i++] = '\n';
    zen_write(buf, i);
}
static void store(unsigned *p, unsigned value) { __atomic_store_n(p, value, __ATOMIC_RELEASE); }
static unsigned load(unsigned *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static void check_time(void) {
    if (zen_uptime_ticks() > deadline) zen_exit(60);
}
static void pause_until(unsigned *flag) {
    while (!load(flag)) {
        check_time();
        zen_call(25, 0, 0);
    }
}
static void expect_wait(long pid) {
    struct vor_usage usage;
    do {
        check_time();
        if (vor_process_usage(pid, &usage) || usage.pid != pid || usage.parent != parent ||
            usage.session != parent || usage.group != parent || usage.threads != 1 ||
            usage.shared_pages != 2 ||
            usage.swapped_pages || usage.tickets || usage.messages) zen_exit(1);
    } while (usage.state != VOR_WAITING);
    /* The broker demotes dense runs on fork. The child should own exactly
       the image leaves and the 16 hot stack pages, plus two separate grants. */
    report("child_resident", usage.resident_pages);
}
static void watch(void) {
    struct vor_usage usage;
    long id = vor_fork();
    word value = 0;
    if (!id) {
        if (vor_process_usage(parent, &usage) != -13 || vor_shared_wait(shared, 0, deadline) ||
            vor_message_watch(parent, VOR_WRITABLE, 0) != VOR_WRITABLE) zen_exit(2);
        value = 1234567;
        if (vor_message_send(parent, &value, 8) != 8) zen_exit(3);
        zen_exit(39);
    }
    if (id < 1 || vor_process_usage(-1, &usage) != -3 || vor_process_usage(id, (void *)1) != -14 ||
        zen_call3(128, id, (word)&usage, 32) != -22) zen_exit(4);
    expect_wait(id);
    if (vor_message_watch(id, 0, 0) != -22 || vor_message_watch(id, VOR_READABLE, 0) != -11 ||
        vor_message_watch(id, VOR_READABLE, zen_uptime_ticks() + 3) != -110 ||
        vor_shared_wake(shared + 1, 1) != 0 || vor_shared_wake(shared, 0) != 0 ||
        vor_shared_wake(shared, 1) != 1 || vor_shared_wake(shared, 1) != 0) zen_exit(5);
    if (!(vor_message_watch(id, VOR_READABLE, deadline) & VOR_READABLE) ||
        vor_message_watch(id, VOR_HANGUP, deadline) != VOR_HANGUP ||
        vor_message_watch(id, VOR_READABLE, 0) != (VOR_READABLE | VOR_HANGUP) ||
        vor_message_send(id, &value, 8) != -32 || vor_process_usage(id, &usage) ||
        usage.state != VOR_TERMINATED || usage.threads || !usage.runtime_tsc ||
        usage.resident_pages || usage.shared_pages) zen_exit(6);
    if (vor_message_receive(id, &value, 8, 1) != 8 || value != 1234567 ||
        vor_message_receive(id, &value, 8, 1) != 0 || vor_wait(id, 0) != 39 ||
        vor_process_usage(id, &usage) != -3 || vor_message_watch(id, 1, 0) != -3) zen_exit(7);
}
static void wait_peer(word interrupt) {
    if (vor_shared_wait(removed, 0, deadline) != (interrupt ? -4 : -14)) zen_exit(8);
    zen_call(21, 33, 0);
    __builtin_unreachable();
}
static void revoke(void) {
    if (vor_shared_wait(shared, 1, deadline) != -11 ||
        vor_shared_wait(shared, 0, zen_uptime_ticks() + 2) != -110 ||
        vor_shared_wait(&local, 0, deadline) != -14 ||
        vor_shared_wake((void *)((word)shared + 1), 1) != -22 || vor_set_affinity(1)) zen_exit(9);
    for (unsigned i = 0; i < 2; ++i) {
        long tid = zen_call3(20, (word)wait_peer, i, 16384);
        if (tid < 2) zen_exit(10);
        expect_state(tid, VOR_WAIT_SHARED, deadline);
        if (!i) {
            if (vor_shared_unmap(removed) ||
                vor_shared_map(PAGE, VOR_CHILD_WRITE) != (long)removed) zen_exit(11);
        } else if (vor_interrupt(tid)) zen_exit(10);
        word result;
        if (vor_shared_wake(removed, 1) || zen_call(28, tid, (word)&result) || result != 33)
            zen_exit(12);
    }
}
static void orphan(void) {
    long id = vor_fork();
    if (id < 0) zen_exit(13);
    if (!id) {
        long own = zen_call(17, 0, 0);
        long next = vor_fork();
        if (next < 0) zen_exit(14);
        if (next) {
            store(shared + 1, next);
            zen_exit(40);
        }
        while (vor_parent() == own) check_time();
        if (vor_parent() || vor_session() != parent || vor_pgrp() != parent) zen_exit(15);
        store(shared + 2, 1);
        zen_exit(0);
    }
    if (vor_wait(id, 0) != 40) zen_exit(16);
    pause_until(shared + 2);
    if (vor_wait(load(shared + 1), 1) != -10 || vor_kill(load(shared + 1), 9) != -10)
        zen_exit(17);
}
static void background(word cpu) {
    if (vor_set_affinity(1u << cpu) || vor_cpu() != cpu) zen_exit(18);
    store(&app_ready, 1);
    while (!load(&stopping)) {
        __atomic_fetch_add(shared + 3, 1, __ATOMIC_RELAXED);
        __asm__ volatile ("pause");
    }
    zen_call(21, 0, 0);
    __builtin_unreachable();
}
static void weighted(unsigned mask) {
    long id = vor_fork();
    if (id < 0 || vor_cpu()) zen_exit(19);
    long tid = 0;
    if (id) {
        if (mask != 1) {
            store(&app_ready, 0);
            tid = zen_call3(20, (word)background, 31 - __builtin_clz(mask), 16384);
            if (tid < 2) zen_exit(20);
            pause_until(&app_ready);
        }
        store(shared + 4, 1);
    } else {
        if (vor_process_weight(2048) != 1024) zen_exit(21);
        pause_until(shared + 4);
        store(shared + 5, zen_uptime_ticks() + 8);
    }
    pause_until(shared + 5);
    unsigned origin = load(shared + 5);
    unsigned char *seen = (unsigned char *)(shared + 64);
    for (;;) {
        long tick = zen_uptime_ticks() - origin;
        if (tick >= TICKS) break;
        if (tick >= 0) seen[(id ? 0 : TICKS) + tick] = 1;
        cpu_work();
    }
    if (!id) zen_exit(41);
    store(&stopping, 1);
    if (vor_wait(id, 0) != 41 || (tid && (zen_call(22, tid, 0) || !load(shared + 3))))
        zen_exit(22);
    unsigned totals[2] = {0, 0};
    for (int i = 0; i < TICKS; ++i) {
        if (seen[i] && seen[TICKS + i]) zen_exit(23);
        totals[0] += seen[i];
        totals[1] += seen[TICKS + i];
    }
    report("root_epochs", totals[0]);
    report("child_epochs", totals[1]);
    unsigned epochs = totals[0] + totals[1];
    if (epochs < TICKS * 9 / 10 || totals[0] * 60 < epochs * 17 ||
        totals[0] * 60 > epochs * 23) zen_exit(24);
}
void _start(void) {
    unsigned mask = vor_affinity();
    parent = zen_call(17, 0, 0);
    deadline = zen_uptime_ticks() + 1500;
    shared = (void *)vor_shared_map(PAGE, VOR_CHILD_WRITE);
    removed = (void *)vor_shared_map(PAGE, VOR_CHILD_WRITE);
    if ((long)shared < 1 || (long)removed < 1) zen_exit(25);
    watch();
    revoke();
    orphan();
    weighted(mask);
    struct vor_usage usage;
    if (vor_process_usage(0, &usage) || usage.pid != parent || usage.parent ||
        usage.threads != 1 || usage.state != VOR_RUNNING || !usage.runtime_tsc ||
        usage.shared_pages != 2 || usage.messages || usage.tickets) zen_exit(26);
    static const char ok[] = "shared waits, readiness, orphan adoption and process fairness passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

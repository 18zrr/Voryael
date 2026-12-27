/* Thread ownership failures including single-queue revocation. */
#include "kernel_wait.h"
typedef unsigned long word;
static word ids[2], survivor, deadline;
static unsigned started, waitword;
static word *destination;

static void yield(void) {
    if (zen_uptime_ticks() > deadline) zen_exit(60);
    zen_call(25, 0, 0);
}
static void done(word value) {
    zen_call(21, value, 0);
    __builtin_unreachable();
}
static void cycle(word i) {
    while (!__atomic_load_n(&started, __ATOMIC_ACQUIRE)) yield();
    word value = 0;
    if (zen_call(22, ids[i], 0) != -35) zen_exit(1);
    long result = zen_call(28, ids[1-i], (word)&value);
    if (result == -35) done(37);
    if (result || value != 37) zen_exit(2);
    __atomic_store_n(&survivor, ids[i], __ATOMIC_RELEASE);
    done(38);
}
static void parked(word unused) {
    if (zen_call3(26, (word)&waitword, 0, deadline) != -4) zen_exit(3);
    if (zen_call(27, (word)&waitword, 1)) zen_exit(4);
    done(39);
}
static void intr_join(word unused) {
    while (vor_interrupt(1) == -11) yield();
    done(40);
}
static void check_empty(word unused) {
    if (zen_call(27, (word)&waitword, 1)) zen_exit(11);
    done(42);
}
static void replace(word base) {
    expect_state(1, VOR_JOINING, deadline);
    if (zen_call(42, base + 4096, 4096) ||
        zen_call4(40, base + 4096, 4096, 3, 0) != base + 4096) zen_exit(5);
    __builtin_memcpy(destination, "revision", 8);
    done(41);
}
static void join(word id, word expected) {
    word value = 0;
    if (zen_call(28, id, (word)&value) || value != expected || vor_interrupt(id) != -3)
        zen_exit(expected);
}
void _start(void) {
    if (vor_set_affinity(1) || vor_interrupt(1) != -11 || vor_interrupt(~0UL) != -3)
        zen_exit(6);
    deadline = zen_uptime_ticks() + 500;
    for (unsigned i = 0; i < 2; ++i) ids[i] = zen_call3(20, (word)cycle, i, 16384);
    __atomic_store_n(&started, 1, __ATOMIC_RELEASE);
    while (!__atomic_load_n(&survivor, __ATOMIC_ACQUIRE)) yield();
    join(survivor, 38);
    word id = zen_call3(20, (word)parked, 0, 16384);
    while (vor_interrupt(id) == -11) yield();
    join(id, 39);
    id = zen_call3(20, (word)intr_join, 0, 16384);
    if (zen_call(22, id, 0) != -4) zen_exit(7);
    join(id, 40);
    long base = zen_call4(40, 0, 8192, 3, 0);
    if (base < 0) zen_exit(8);
    destination = (void *)(base + 4092);
    id = zen_call3(20, (word)replace, base, 16384);
    if (zen_call(28, id, (word)destination) != -14) zen_exit(9);
    join(id, 41);
    if (__builtin_memcmp(destination, "revision", 8)) zen_exit(10);
    // A peer can run before the next broker sweep. It must never find
    // a waiter whose deadline had already passed before admission.
    if (zen_call3(26, (word)&waitword, 1, 0) != -11 ||
        zen_call3(26, (word)&waitword + 1, 0, 0) != -22 ||
        zen_call3(26, 0, 0, 0) != -14) zen_exit(12);
    for (unsigned i = 0; i < 256; ++i) {
        word past = i & 1 ? zen_uptime_ticks() : 0;
        id = zen_call3(20, (word)check_empty, 0, 16384);
        if ((long)id <= 1 || zen_call3(26, (word)&waitword, 0, past) != -110) zen_exit(13);
        join(id, 42);
        if (zen_call(27, (word)&waitword, 1)) zen_exit(14);
    }
    static const char expired[] = "256 expired native waits refused before publication\n";
    zen_write(expired, sizeof expired - 1);
    static const char ok[] = "join cycles, interruption and stale copyout passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

/* Two pinned threads. Time an actual unblock and a two-way baton pass.
   The IRQ can land between a store and a wake: retain only samples for
   which both syscalls confirmed that a parked peer was made runnable. */
#include "voryael.h"
typedef unsigned long word;
enum { ROUNDS = 256, SAMPLES = 128 };
static unsigned turn;
static word start, latency[ROUNDS], elapsed[ROUNDS];
static unsigned woke[ROUNDS], reply[ROUNDS];

static inline word now(void) {
    unsigned lo, hi;
    __asm__ volatile ("lfence; rdtsc; lfence" : "=a"(lo), "=d"(hi) :: "memory");
    return ((word)hi << 32) | lo;
}

static void await(unsigned mine) {
    while (__atomic_load_n(&turn, __ATOMIC_ACQUIRE) != mine) {
        long r = zen_call3(26, (word)&turn, 1 - mine, zen_uptime_ticks() + 100);
        if (r && r != -11) zen_exit(2);
    }
}

static unsigned pass(unsigned next) {
    __atomic_store_n(&turn, next, __ATOMIC_RELEASE);
    long count = zen_call(27, (word)&turn, 1);
    if (count < 0 || count > 1) zen_exit(3);
    return count;
}

static void peer(word unused) {
    if (vor_cpu() != 0) zen_exit(4);
    for (unsigned i = 0; i < ROUNDS; ++i) {
        await(1);
        latency[i] = now() - start;
        reply[i] = pass(0);
    }
    zen_call(21, 0, 0);
    __builtin_unreachable();
}

static void report(const char *label, word value) {
    char buf[64];
    unsigned i = 0;
    while (*label) buf[i++] = *label++;
    buf[i++] = '=';
    word scale = 1;
    while (scale <= value / 10) scale *= 10;
    do { buf[i++] = '0' + value / scale % 10; } while ((scale /= 10));
    buf[i++] = '\n';
    if (zen_write(buf, i) != i) zen_exit(5);
}

void _start(void) {
    if (vor_set_affinity(1) || vor_cpu() != 0) zen_exit(1);
    long tid = zen_call3(20, (word)peer, 0, 16384);
    if (tid <= 0) zen_exit(6);
    for (unsigned i = 0; i < ROUNDS; ++i) {
        start = now();
        woke[i] = pass(1);
        await(0);
        elapsed[i] = now() - start;
    }
    if (zen_call(22, tid, 0)) zen_exit(7);
    unsigned samples = 0;
    for (unsigned i = 1; i < ROUNDS && samples < SAMPLES; ++i) {
        if (woke[i] && reply[i]) {
            report("wake", latency[i]);
            report("roundtrip", elapsed[i]);
            ++samples;
        }
    }
    zen_exit(samples == SAMPLES ? 0 : 8);
}

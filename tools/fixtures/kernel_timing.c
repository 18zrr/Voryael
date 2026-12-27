/* Freestanding CPL3 clock checks and timer-driven service measurements. */
#include "voryael.h"
#include "kernel_epochs.h"

typedef unsigned long word;

static inline word now(void) {
    unsigned lo, hi;
    __asm__ volatile ("lfence; rdtsc; lfence" : "=a"(lo), "=d"(hi) :: "memory");
    return ((word)hi << 32) | lo;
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
    if (zen_write(buf, i) != i) zen_exit(2);
}

#ifdef CLOCKS
#include <cpuid.h>

__attribute__((force_align_arg_pointer)) void _start(void) {
    unsigned a, b, c, d, limit = __get_cpuid_max(0, 0);
    if (!__get_cpuid(0x80000007, &a, &b, &c, &d)) d = 0;
    report("invariant", (d >> 8) & 1);
    a = b = c = d = 0;
    if (limit >= 0x15) __cpuid_count(0x15, 0, a, b, c, d);
    report("denominator", a);
    report("numerator", b);
    report("crystal", c);
    a = b = c = d = 0;
    if (limit >= 0x16) __cpuid_count(0x16, 0, a, b, c, d);
    report("base_mhz", a);
    report("peak_mhz", b);

    if (vor_resolution_ns(8) != -22 || vor_clock_ns(8) != -22) zen_exit(3);
    if (vor_set_affinity(1) || vor_cpu() != 0) zen_exit(4);
    long last = vor_clock_ns(1);
    if (last < 0 || vor_resolution_ns(1) <= 0) zen_exit(5);
    for (unsigned i = 0; i < 32; ++i) {
        unsigned cpu = (i + 1) % 2;
        if (vor_set_affinity(1u << cpu) || vor_cpu() != cpu) zen_exit(6);
        long start = vor_clock_ns(1), raw = vor_clock_ns(4), boot = vor_clock_ns(7);
        long coarse = vor_clock_ns(6), end = vor_clock_ns(1);
        if (start < last || raw < start || boot < raw || end < boot || coarse > end ||
            coarse % 10000000 || coarse + 10000000 <= boot || vor_resolution_ns(6) != 10000000)
            zen_exit(7);
        last = end;
    }

    long tick = zen_uptime_ticks();
    while (tick == zen_uptime_ticks()) {}
    tick = zen_uptime_ticks();
    word tsc = now();
    long a0 = vor_clock_ns(1), epoch = vor_clock_ns(0), coarse = vor_clock_ns(5);
    while (zen_uptime_ticks() - tick < 25) {}
    long a1 = vor_clock_ns(1), end = vor_clock_ns(0), ticks = zen_uptime_ticks() - tick;
    word delta = now() - tsc;
    if (epoch < 1000000000000000000L || end < epoch || coarse + 10000000 <= epoch ||
        coarse > end || vor_resolution_ns(5) != 10000000) zen_exit(8);
    report("resolution", vor_resolution_ns(1));
    report("wall", epoch);
    report("mono", a1 - a0);
    report("wall_delta", end - epoch);
    report("ticks", ticks);
    report("tsc", delta);
    zen_exit(0);
}
#else
enum { EDGES = 96, TICKS = 180 };
static word spanning[EDGES], normal[EDGES], origin;
static unsigned char observed[2][TICKS];
static long weight;

/* Bracket the last old and first new tick. The last same-tick pair can
   include IRQ work returning from the last old call, so take two earlier,
   non-overlapping calls as the control. Don't log or yield while sampling. */
static void clock_probe(void) {
    word prev = 0, control = 0;
    unsigned same = 0;
    long last = -1;
    for (unsigned i = 0; i < EDGES;) {
        word a = now();
        long tick = zen_uptime_ticks();
        word b = now();
        if (tick == last) {
            if (++same == 16) control = b - prev;
        } else {
            if (control && same > 17) {
                if (tick != last + 1) zen_exit(3);
                normal[i] = control;
                spanning[i++] = b - prev;
            }
            control = 0;
            same = 0;
        }
        prev = a;
        last = tick;
    }
}

/* Neither worker yields or sleeps. Count distinct PIT epochs in which each
   ran, leaving six epochs to bring both into the runnable set. */
static void measure(word id) {
    word start;
    do { start = __atomic_load_n(&origin, __ATOMIC_ACQUIRE); } while (!start);
    for (;;) {
        word tick = zen_uptime_ticks();
        if (tick >= start) {
            if (tick - start >= TICKS) break;
            observed[id][tick - start] = 1;
        }
        cpu_work();
    }
}

static void child(word arg) {
    weight = zen_call(84, arg, 0);
    if (weight != -38 && weight != 1024) zen_exit(4);
    __atomic_store_n(&origin, zen_uptime_ticks() + 6, __ATOMIC_RELEASE);
    measure(1);
    zen_call(21, 100, 0);
    __builtin_unreachable();
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    /* A PIT epoch represents service by exactly one thread only if both
       are bound to CPU 0. A separate workload tests concurrent execution. */
    if (vor_set_affinity(1) || vor_cpu() != 0) zen_exit(8);
    clock_probe();
    long tid = zen_call3(20, (word)child, 2048, 16384);
    if (tid <= 0) zen_exit(5);
    measure(0);
    word result = 0;
    if (zen_call(28, tid, (word)&result) || result != 100) zen_exit(6);
    unsigned count[2] = {0}, gap[2] = {0}, longest[2] = {0};
    for (unsigned t = 0; t < TICKS; ++t) {
        if (observed[0][t] + observed[1][t] != 1) {
            report("bad_epoch", t);
            report("reporters", observed[0][t] + observed[1][t]);
            zen_exit(7);
        }
        for (int n = 0; n < 2; ++n) {
            count[n] += observed[n][t];
            gap[n] = observed[n][t] ? 0 : gap[n] + 1;
            if (gap[n] > longest[n]) longest[n] = gap[n];
        }
    }
    report("weighted", weight == 1024);
    report("parent", count[0]);
    report("child", count[1]);
    report("parent_gap", longest[0]);
    report("child_gap", longest[1]);
    for (unsigned i = 0; i < EDGES; ++i) {
        report("edge", spanning[i]);
        report("control", normal[i]);
    }
    zen_exit(0);
}
#endif

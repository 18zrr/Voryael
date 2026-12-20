/* Identical freestanding binaries for both sides of the comparison. */
#include "zenith.h"
typedef unsigned long word;
static unsigned char data[4096], out[4096];

static word now(void) {
    unsigned lo, hi;
    __asm__ volatile ("lfence; rdtsc; lfence" : "=a"(lo), "=d"(hi) :: "memory");
    return ((word)hi << 32) | lo;
}

static void stop(unsigned status) {
#ifdef PIPE
    zen_call(60, status, 0);
#else
    zen_exit(status);
#endif
    __builtin_unreachable();
}

static void report(const char *label, word delta) {
    char line[80];
    unsigned i = 0;
    while (*label) line[i++] = *label++;
    line[i++] = '=';
    word scale = 1;
    while (scale <= delta / 10) scale *= 10;
    do { line[i++] = '0' + (delta / scale) % 10; } while ((scale /= 10));
    line[i++] = '\n';
#ifdef PIPE
    if (zen_call3(1, 1, (word)line, i) != i) stop(2);
#else
    if (zen_write(line, i) != i) stop(2);
#endif
}

#ifndef PIPE
static volatile unsigned progress;
static void worker(word count) {
    for (unsigned i = 0; i < count; ++i) {
        ++progress;
        if (zen_call(25, 0, 0)) stop(3);
    }
    zen_call(21, 0, 0);
    __builtin_unreachable();
}
#endif

__attribute__((force_align_arg_pointer)) void _start(void) {
    for (unsigned i = 0; i < sizeof data; ++i) data[i] = i * 7 + 11;
#ifdef PIPE
    int pair[2];
    if (zen_call(22, (word)pair, 0)) stop(1);
    word a = now();
    for (unsigned i = 0; i < 2048; ++i) {
        data[127] = i;
        if (zen_call3(1, pair[1], (word)data, 128) != 128 ||
            zen_call3(0, pair[0], (word)out, 128) != 128 ||
            out[127] != data[127] || out[0] != 11) stop(4);
    }
    report("pipe2048", now() - a);
#else
    word a = now();
    long tid = zen_call3(20, (word)worker, 2048, 16384);
    if (tid < 1) stop(1);
    for (unsigned i = 0; i < 2048; ++i)
        if (zen_call(25, 0, 0)) stop(5);
    if (zen_call(22, tid, 0) || progress != 2048) stop(6);
    word b = now();
    long fd = zen_call3(30, (word)"probe", 5, 3);
    if (fd < 0) stop(7);
    word c = now();
    for (unsigned i = 0; i < 8; ++i) {
        data[4095] = i;
        if (zen_call4(33, fd, (word)data, 4096, 0) != 4096) stop(8);
    }
    word d = now();
    for (unsigned i = 0; i < 32; ++i)
        if (zen_call4(32, fd, (word)out, 4096, 0) != 4096 || out[4095] != 7) stop(9);
    word e = now();
    for (unsigned i = 0; i < 4096; ++i)
        if (data[i] != out[i]) stop(10);
    if (zen_call(31, fd, 0)) stop(11);
    /* Sample actual timer delivery rather than assuming a TSC frequency. */
    long tick = zen_uptime_ticks();
    while (zen_uptime_ticks() == tick) {}
    tick = zen_uptime_ticks();
    word first = now();
    while (zen_uptime_ticks() - tick < 25) {}
    word last = now();
    report("yield4096", b-a);
    report("write4k8", d-c);
    report("read4k32", e-d);
    report("pit25", last-first);
#endif
    stop(0);
}

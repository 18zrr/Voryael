/* Freestanding, unchanged v1 workloads for old and new kernels. */
#include "voryael.h"

typedef unsigned long word;
static word now(void) {
    unsigned lo, hi;
    __asm__ volatile ("lfence; rdtsc; lfence" : "=a"(lo), "=d"(hi) :: "memory");
    return ((word)hi << 32) | lo;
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
    if (zen_write(line, i) != i) zen_exit(8);
}

static void worker(word value) {
    zen_call(21, value, 0);
    __builtin_unreachable();
}

void _start(void) {
    word a = now();
    for (unsigned i = 0; i < 8192; ++i)
        if (zen_abi_version() != 1) zen_exit(1);
    word b = now();
    for (unsigned i = 0; i < 128; ++i) {
        word ret = 0;
        long id = zen_call3(20, (word)worker, i, 16384);
        if (id < 0 || zen_call(28, id, (word)&ret) || ret != i) zen_exit(2);
    }
    word c = now();
    long addr = zen_call4(40, 0, 4096 * 2048, 3, 0);
    if (addr < 0) zen_exit(3);
    word d = now();
    volatile unsigned char *p = (void *)addr;
    for (unsigned i = 0; i < 2048; ++i) {
        if (p[4096 * i]) zen_exit(4);
        p[4096 * i] = 42;
    }
    word e = now();
    if (zen_call(43, addr, 4096 * 2048)) zen_exit(5);
    for (unsigned i = 0; i < 2048; ++i)
        if (p[4096 * i]) zen_exit(6);
    if (zen_call(42, addr, 4096 * 2048)) zen_exit(7);
    word f = now();
    report("syscall8192", b-a);
    report("spawn_join128", c-b);
    report("map2048", d-c);
    report("touch2048", e-d);
    report("discard_read_unmap2048", f-e);
    zen_exit(0);
}

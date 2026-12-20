/* Keep disjoint register patterns live across actual user traps and yields. */
#include "voryael.h"

static int avx;
static volatile int spinning, resumed;

static void busy(unsigned long unused) {
    if (vor_set_affinity(2) || vor_cpu() != 1) zen_exit(19);
    spinning = 1;
    /* No voluntary trap: the local AP timer must return to the broker. */
    while (!resumed) __asm__ volatile ("pause" ::: "memory");
    if (vor_cpu() != 1) zen_exit(20);
    zen_call(21, 4321, 0);
    __builtin_unreachable();
}
static unsigned long tls(void) {
    unsigned long self;
    __asm__ volatile ("movq %%fs:0,%0" : "=r"(self));
    return self;
}

static void check(unsigned long id) {
    unsigned long src[4] = {id, id+1, id+2, id+3}, dst[4];
    unsigned long self = tls();
    if (!self || vor_affinity() != 3 || vor_set_affinity(0) != -22 ||
        vor_set_affinity(4) != -22) zen_exit(10);
    if (avx)
        __asm__ volatile ("vmovdqu %0, %%ymm7" :: "m"(src) : "xmm7");
    else
        __asm__ volatile ("movdqu %0, %%xmm7" :: "m"(src) : "xmm7");
    for (unsigned i = 0; i < 2048; ++i) {
        if (i < 32 && vor_set_affinity(1u << (i % 2))) zen_exit(11);
        if (i == 32 && vor_set_affinity(1)) zen_exit(12);
        if (zen_call(25, 0, 0)) zen_exit(2);
        if (i < 32 && (vor_cpu() != i % 2 || tls() != self)) zen_exit(13);
        if (avx)
            __asm__ volatile ("vmovdqu %%ymm7, %0" : "=m"(dst));
        else
            __asm__ volatile ("movdqu %%xmm7, %0" : "=m"(dst));
        for (int j = 0; j < (avx ? 4 : 2); ++j)
            if (src[j] != dst[j]) zen_exit(3);
    }
}

static void child(unsigned long id) {
    check(id);
    zen_call(21, 123, 0);
    __builtin_unreachable();
}

void _start(void) {
    long start = zen_call(95, 1, 0);
    if (start < 0 || zen_call(95, 0, 0) < 1000000000000000000L ||
        zen_call(96, 1, 0) <= 0 || zen_call(95, 8, 0) != -22) zen_exit(7);
    if (zen_call(84, 0, 0) != -22 || zen_call(84, 1536, 0) != 1024) zen_exit(8);
    unsigned a, b, c, d;
    __asm__ volatile ("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "a"(1));
    if ((c & (3u << 27)) == (3u << 27)) {
        __asm__ volatile ("xgetbv" : "=a"(a), "=d"(d) : "c"(0));
        avx = (a & 6) == 6;
    }
    unsigned long result = 0;
    if (zen_call(95, 1, 0) < start) zen_exit(9);
    long id = zen_call3(20, (unsigned long)child, 4000, 16384);
    if (id < 0) zen_exit(1);
    check(1000);
    if (zen_call(28, id, (unsigned long)&result) || result != 123) zen_exit(4);
    /* A real AP fault and a BSP broker call must both resume on the AP. */
    if (vor_set_affinity(2)) zen_exit(14);
    long addr = zen_call4(40, 0, 4096, 3, 0);
    if (addr < 0 || *(volatile unsigned *)addr) zen_exit(15);
    *(volatile unsigned *)addr = 0xabcdef;
    if (zen_call(30, 0, 0) != -13 || vor_cpu() != 1 ||
        *(volatile unsigned *)addr != 0xabcdef) zen_exit(16);
    if (vor_set_affinity(1) || vor_cpu() || zen_call(42, addr, 4096)) zen_exit(17);
    id = zen_call3(20, (unsigned long)busy, 0, 16384);
    if (id < 0) zen_exit(18);
    while (!spinning) zen_call(25, 0, 0);
    resumed = 1;
    if (zen_call(28, id, (unsigned long)&result) || result != 4321) zen_exit(21);
    zen_write("Thread migration and remote fault passed\n", 41);
    zen_write(avx ? "AVX preserved\n" : "SSE preserved\n", 14);
    zen_exit(0);
}

/* Keep disjoint register patterns live across actual user traps and yields. */
#include "voryael.h"

static int avx;
static volatile int spinning, resumed;

/* Keep DF and AC live across a full syscall, a scalar query and a real
 * timer interrupt. Use aligned, eight-byte stack accesses while AC is set.
 * The kernel must see DF=AC=0, and IRET must restore both user flags. */
static void flags(void) {
    unsigned long after, interrupted;
    __asm__ volatile (
        "pushfq; orq $0x40400,(%%rsp); popfq;"
        "mov $25,%%eax; syscall; pushfq; pop %0;"
        "mov $4,%%eax; syscall; lea 2(%%rax),%%rdx;"
        "1: mov $4,%%eax; syscall; cmp %%rdx,%%rax; jb 1b;"
        "pushfq; pop %1; pushfq; andq $-263169,(%%rsp); popfq"
        : "=&r"(after), "=&r"(interrupted)
        : : "rax", "rdx", "rcx", "r11", "cc", "memory");
    if ((after & interrupted & 0x40400) != 0x40400) zen_exit(22);
}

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

/* Keep all 16 registers live together. A single syscall sequence covers
 * the local return, a scalar query and a broker migration to the other CPU.
 * The compiler must not use a vector temporary between load and snapshot. */
static void vectors(unsigned long id) {
    unsigned long src[64], dst[64];
    for (unsigned i = 0; i < 64; ++i)
        src[i] = 0xf13da218bc4e0937UL * (i + id);
#define ROUNDTRIP(move, reg, size) \
    __asm__ volatile ( \
        ".irp n,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15\n" \
        move " " size "*\\n(%0),%%" reg "\\n\n.endr\n" \
        "mov $25,%%eax; syscall; mov $24,%%eax; syscall;" \
        "mov $98,%%eax; syscall;" \
        ".irp n,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15\n" \
        move " %%" reg "\\n," size "*\\n(%1)\n.endr\n" \
        :: "r"(src), "r"(dst), "D"(1UL << cpu) \
        : "rax","rcx","r11","cc","memory","xmm0","xmm1","xmm2","xmm3", \
          "xmm4","xmm5","xmm6","xmm7","xmm8","xmm9","xmm10","xmm11", \
          "xmm12","xmm13","xmm14","xmm15")
    for (int cpu = 1; cpu >= 0; --cpu) {
        if (avx) ROUNDTRIP("vmovdqu", "ymm", "32");
        else ROUNDTRIP("movdqu", "xmm", "16");
        if (vor_cpu() != cpu) zen_exit(25);
        for (unsigned i = 0; i < (avx ? 64 : 32); ++i)
            if (src[i] != dst[i]) zen_exit(26);
    }
#undef ROUNDTRIP
}

static void check(unsigned long id) {
    unsigned long src[4] = {id, id+1, id+2, id+3}, dst[4];
    unsigned mxcsr = 0x1f80 | (id == 1000 ? 0x2000 : 0x4000), observed;
    unsigned short control = 0x037f | (id == 1000 ? 0x400 : 0x800), saved;
    int number = id, popped;
    unsigned long self = tls();
    if (!self || vor_affinity() != 3 || vor_set_affinity(0) != -22 ||
        vor_set_affinity(4) != -22) zen_exit(10);
    vectors(id);
    __asm__ volatile ("fldcw %0; ldmxcsr %1; fildl %2"
                      :: "m"(control), "m"(mxcsr), "m"(number) : "st");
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
        __asm__ volatile ("fnstcw %0; stmxcsr %1" : "=m"(saved), "=m"(observed));
        if (saved != control || observed != mxcsr) zen_exit(23);
    }
    __asm__ volatile ("fistpl %0" : "=m"(popped) :: "st");
    if (popped != number) zen_exit(24);
}

static void child(unsigned long id) {
    check(id);
    zen_call(21, 123, 0);
    __builtin_unreachable();
}

void _start(void) {
    flags();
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

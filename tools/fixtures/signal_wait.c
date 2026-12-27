/* Traps on the isolated ELF path. No libc or host signal implementation. */
#include "zenith.h"
typedef unsigned long word;
static volatile int calls;
static unsigned futex, live = 1, release;
static char stack[16384] __attribute__((aligned(16)));
static const word delay[] = {0, 10000000};

static void stop(unsigned status) {
    zen_call(231, status, 0);
    __builtin_unreachable();
}

__attribute__((naked)) static void restore(void) {
    __asm__ volatile ("mov $15,%eax; syscall; ud2");
}

static void caught(int sig) {
    if (sig != 10) stop(20);
    ++calls;
    __asm__ volatile ("pxor %%xmm6,%%xmm6" ::: "xmm6");
}

static void child(void) {
    word mask = 2;
    unsigned cpu = 99, node = 99;
    if (zen_call3(203, 0, 8, (word)&mask) ||
        zen_call3(309, (word)&cpu, (word)&node, 0) || cpu != 1 || node) stop(12);
    if (zen_call(186, 0, 0) != 2 || zen_call(35, (word)delay, 0) ||
        zen_call3(234, 1, 1, 10)) stop(11);
    /* Remain alive until the interrupted thread has observed us. */
    while (!__atomic_load_n(&release, __ATOMIC_ACQUIRE)) {
        long rc = zen_call4(202, (word)&release, 128, 0, 0);
        if (rc && rc != -11) stop(14);
    }
    zen_call(60, 0, 0);
    __builtin_unreachable();
}

/* The ELF process entry, unlike a C function, has no return address. */
__attribute__((force_align_arg_pointer)) void _start(void) {
    word mask = 0;
    if (zen_call3(203, 0, 8, (word)&mask) != -22 ||
        zen_call3(204, 0, 8, (word)&mask) != 8 || mask != 3 ||
        zen_call3(204, 2, 8, (word)&mask) != -3 ||
        zen_call3(309, ~0UL, 0, 0) != -14) stop(13);
    word action[] = {(word)caught, 0x04000000, (word)restore, 0};
    word set = 1 << 9, pending = 0;
    if (zen_call4(13, 9, (word)action, 0, 8) != -22 ||
        zen_call4(13, 10, (word)action, 0, 8)) stop(1);
    if (zen_call4(14, 0, (word)&set, 0, 8) || zen_call(200, 1, 10) ||
        zen_call(127, (word)&pending, 8) || set != pending || calls) stop(2);
    word reg;
    __asm__ volatile ("movq %0,%%xmm6" :: "r"(set) : "xmm6");
    if (zen_call4(14, 1, (word)&set, 0, 8) || calls != 1) stop(3);
    __asm__ volatile ("movq %%xmm6,%0" : "=r"(reg));
    if (reg != set || zen_call(15, 0, 0) != -22 || zen_call(62, 2, 0) != -3) stop(4);
    if (zen_call4(202, (word)&futex, 128, 1, (word)delay) != -11 ||
        zen_call4(202, (word)&futex, 128, 0, (word)delay) != -110 ||
        zen_call3(202, (word)&futex, 129, 1) != 0) stop(5);
    if (zen_call(35, (word)delay, 0)) stop(6);
    /* A real thread interrupts a sleeping peer. The child has a new
       stack, so branch to it without returning through the caller frame. */
    long tid;
    register word r10 __asm__("r10") = (word)&live; /* CLONE_CHILD_CLEARTID */
    __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                      : "=a"(tid) : "0"(56L), "D"(0x210f00L), "S"(stack+sizeof stack),
                        "d"(child), "r"(r10)
                      : "rcx", "r11", "cc", "memory");
    word longer[] = {1, 0};
    if (tid != 2 || zen_call(35, (word)longer, 0) != -4 || calls != 2) stop(7);
    if (zen_call(24, 0, 0) || zen_call(200, 2, 0)) stop(8);
    __atomic_store_n(&release, 1, __ATOMIC_RELEASE);
    if (zen_call3(202, (word)&release, 129, 1) < 0) stop(15);
    /* Yield is CPU-local. The clear-TID store and wake establish exit. */
    while (__atomic_load_n(&live, __ATOMIC_ACQUIRE)) {
        long rc = zen_call4(202, (word)&live, 128, 1, (word)longer);
        if (rc && rc != -11) stop(16);
    }
    if (zen_call(200, 2, 0) != -3) stop(17);
    stop(0);
}

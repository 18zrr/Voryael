/* Isolated compatibility ABI. No libc, host descriptors or native grants. */
#include "zenith.h"
typedef unsigned long word;
enum { N = 40, PAIRS = 80 };
static unsigned char stacks[N][8192] __attribute__((aligned(16)));
static word tls[N], mask;
static unsigned ready, gate, cleared[N], seen;
static int handles[PAIRS][2];
struct pollfd { int fd; short events, revents; };
struct iovec { void *base; word len; };

__attribute__((noreturn)) static void stop(unsigned status) {
    zen_call(231, status, 0);
    __builtin_unreachable();
}

static long futex(unsigned *addr, word op, word val, word bits) {
    register word r10 __asm__("r10") = 0;
    register word r9 __asm__("r9") = bits;
    long result;
    __asm__ volatile ("syscall" : "=a"(result) : "0"(202L), "D"(addr), "S"(op|128),
                      "d"(val), "r"(r10), "r"(r9) : "rcx", "r11", "cc", "memory");
    return result;
}

static void child(void) {
    long tid = zen_call(186, 0, 0);
    if (tid < 2 || tid > N+1) stop(2);
    unsigned i = tid - 2, cpu = i % (32 - __builtin_clz((unsigned)mask));
    word local = 1UL << cpu;
    if (zen_call3(203, 0, 8, (word)&local)) stop(3);
    unsigned actual = ~0U;
    if (zen_call3(309, (word)&actual, 0, 0) || actual != cpu) stop(4);
    __atomic_fetch_or(&seen, 1U << actual, __ATOMIC_RELAXED);
    cleared[i] = tid;
    if (zen_call(218, (word)&cleared[i], 0) != tid) stop(5);
    tls[i] = 0x7f230000UL + i;
    if (zen_call(158, 0x1002, (word)&tls[i])) stop(6);
    __asm__ volatile ("movq %0,%%xmm13" :: "r"(tls[i]) : "xmm13");
    __atomic_fetch_add(&ready, 1, __ATOMIC_RELEASE);
    while (!__atomic_load_n(&gate, __ATOMIC_ACQUIRE)) {
        long rc = futex(&gate, 9, 0, 1UL << (i % 2));
        if (rc && rc != -11) stop(7);
    }
    word in_fs, simd, base = 0;
    __asm__ volatile ("movq %%fs:0,%0; movq %%xmm13,%1" : "=r"(in_fs), "=r"(simd));
    if (zen_call(158, 0x1003, (word)&base) || base != (word)&tls[i] ||
        simd != tls[i] || in_fs != simd) stop(8);
    zen_call(60, 0, 0);
    __builtin_unreachable();
}

static long spawn(unsigned i) {
    long tid;
    __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                      : "=a"(tid) : "0"(56L), "D"(0x10f00L), "S"(stacks[i]+sizeof stacks[i]),
                        "d"(child) : "rcx", "r11", "cc", "memory");
    return tid;
}

static void threads(void) {
    if (zen_call3(204, 0, 8, (word)&mask) != 8 || !mask) stop(9);
    for (unsigned i = 0; i < N; ++i) if (spawn(i) != 2+i) stop(10);
    if (spawn(0) != -11) stop(11);
    while (__atomic_load_n(&ready, __ATOMIC_ACQUIRE) != N) zen_call(24, 0, 0);
    // Update a sleeping thread. A mixed group request that would raise
    // that thread's priority must leave the other 40 weights unchanged.
    long uid = zen_call(102, 0, 0);
    if (uid <= 0 || zen_call(140, 0, 0) != 20 || zen_call(140, 1, 2) != -3 ||
        zen_call(140, 2, uid+1) != -3 || zen_call(140, 3, 0) != -22 ||
        zen_call3(141, 0, 0, -1) != -13 || zen_call3(141, 0, N+1, 5) ||
        zen_call(140, 0, N+1) != 15 || zen_call(140, 1, 0) != 20 ||
        zen_call3(141, 1, 1, 4) != -13 || zen_call(140, 0, 2) != 20 ||
        zen_call3(141, 2, uid, 5) || zen_call(140, 2, 0) != 15 ||
        zen_call(140, 0, 0) != 15) stop(36);
    if (seen != mask || futex(&gate, 10, N, 4) != 0 || futex(&gate, 10, N, 0) != -22) stop(12);
    __atomic_store_n(&gate, 1, __ATOMIC_RELEASE);
    long even = futex(&gate, 10, N, 1), odd = futex(&gate, 10, N, 2);
    if (even < 0 || even > N/2 || odd < 0 || odd > N/2 || even+odd < N-2) stop(13);
    for (unsigned i = 0; i < N; ++i) {
        unsigned value;
        while ((value = __atomic_load_n(&cleared[i], __ATOMIC_ACQUIRE))) {
            long rc = futex(&cleared[i], 0, value, 0);
            if (rc && rc != -11) stop(14);
        }
        if (zen_call(200, 2+i, 0) != -3 || zen_call(140, 0, 2+i) != -3) stop(15);
    }
}

static unsigned parent_id, child_id, leave;
static word cookie = 0x55cc1234;

static void versioned_child(void) {
    word local;
    __asm__ volatile ("movq %%fs:0,%0" : "=r"(local));
    if (local != cookie || (unsigned)zen_call(186, 0, 0) != child_id ||
        child_id != parent_id || zen_call(140, 0, 0) != 15 ||
        zen_call3(141, 0, child_id, 200) || zen_call(140, 0, 0) != 1 ||
        zen_call(140, 0, 1) != 15 || zen_call3(141, 0, 0, 18) != -13) stop(27);
    while (!__atomic_load_n(&leave, __ATOMIC_ACQUIRE)) {
        long rc = futex(&leave, 0, 0, 0);
        if (rc && rc != -11) stop(28);
    }
    zen_call(60, 0, 0);
    __builtin_unreachable();
}

static void versioned_threads(void) {
    word args[12] = {0x1390f00, 0, (word)&child_id, (word)&parent_id,
                     0, (word)stacks[0], sizeof stacks[0], (word)&cookie};
    args[11] = 1;
    if (zen_call(435, (word)args, 63) != -22 || zen_call(435, (word)args, 4097) != -7 ||
        zen_call(435, (word)args, sizeof args) != -7 || zen_call(435, -1, 64) != -14) stop(29);
    args[11] = 0;
    args[2] = -1;
    if (zen_call(435, (word)args, 64) != -14 || parent_id) stop(30);
    args[2] = (word)&child_id;
    args[6] = -1;
    if (zen_call(435, (word)args, 88) != -22 || parent_id || child_id) stop(31);
    args[6] = sizeof stacks[0];
    for (unsigned i = 0; i < 4; ++i) {
        const word sizes[] = {64, 80, 88, 96};
        long tid;
        leave = 0;
        __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                          : "=a"(tid) : "0"(435L), "D"(args), "S"(sizes[i]),
                            "d"(versioned_child) : "rcx", "r11", "cc", "memory");
        if (tid != N + 2 + i || parent_id != tid || child_id != tid) stop(32);
        __atomic_store_n(&leave, 1, __ATOMIC_RELEASE);
        if (futex(&leave, 1, 1, 0) < 0) stop(33);
        while (__atomic_load_n(&child_id, __ATOMIC_ACQUIRE)) {
            long rc = futex(&child_id, 0, tid, 0);
            if (rc && rc != -11) stop(34);
        }
        if (zen_call(200, tid, 0) != -3) stop(35);
    }
    static const char ok[] = "ELF: clone3 size checks, TLS, TID publication and exit wake passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void descriptors(void) {
    for (unsigned i = 0; i < PAIRS; ++i)
        if (zen_call(293, (word)handles[i], 0x80800)) stop(16);
    if (zen_call(22, (word)handles[0], 0) != -24 || zen_call(290, 0, 0) != -24) stop(17);
    for (unsigned i = 1; i < PAIRS; ++i)
        if (zen_call(3, handles[i][0], 0) || zen_call(3, handles[i][1], 0)) stop(18);
    int rd = handles[0][0], wr = handles[0][1];
    long dup = zen_call(32, wr, 0);
    if (dup < 0 || zen_call(72, wr, 1) != 1 || zen_call(72, dup, 1) ||
        zen_call3(72, dup, 4, 0) || zen_call(72, wr, 3) != 1 ||
        zen_call3(292, dup, 99, 0x80000) != 99 || zen_call(72, 99, 1) != 1 ||
        zen_call(33, wr, wr) != wr || zen_call(3, wr, 0) || zen_call(3, dup, 0)) stop(19);
    struct iovec vec[2] = {{"AB", 2}, {"CD", 2}};
    if (zen_call3(20, 99, (word)vec, 2) != 4) stop(20);
    char out[4] = {0};
    vec[0] = (struct iovec){out, 1};
    vec[1] = (struct iovec){(void *)-1UL, 3};
    if (zen_call3(19, rd, (word)vec, 2) != -14 || out[0]) stop(21);
    vec[1].base = out+1;
    if (zen_call3(19, rd, (word)vec, 2) != 4 || __builtin_memcmp(out, "ABCD", 4)) stop(22);
    if (zen_call3(0, rd, (word)out, 4) != -11 || zen_call(3, 99, 0) ||
        zen_call3(0, rd, (word)out, 4) != 0 || zen_call(3, rd, 0)) stop(23);
    int fd = zen_call(290, 2, 0x801);
    word value = 0, max = ~0UL - 1;
    struct pollfd p = {fd, 5, 0};
    if (fd < 0 || zen_call3(7, (word)&p, 1, 0) != 1 || p.revents != 5 ||
        zen_call3(0, fd, ~0UL, 8) != -14 || zen_call3(0, fd, (word)&value, 8) != 8 ||
        value != 1 || zen_call3(0, fd, (word)&value, 8) != 8 ||
        zen_call3(0, fd, (word)&value, 8) != -11 ||
        zen_call3(1, fd, (word)&max, 8) != 8 || zen_call3(1, fd, (word)&value, 8) != -11 ||
        zen_call3(7, (word)&p, 1, 0) != 1 || p.revents != 1 || zen_call(3, fd, 0)) stop(24);
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    long base = zen_call(12, 0, 0);
    if (base <= 0 || zen_call(12, base+8193, 0) != base+8193) stop(25);
    volatile unsigned char *p = (void *)base;
    p[8192] = 7;
    if (zen_call(12, base, 0) != base || zen_call(12, base+8193, 0) != base+8193 ||
        p[8192] || zen_call(12, base, 0) != base) stop(26);
    descriptors();
    threads();
    versioned_threads();
    static const char priorities[] = "ELF: priority inheritance, group admission and retired TIDs passed\n";
    zen_call3(1, 1, (word)priorities, sizeof priorities - 1);
    static const char ok[] = "ELF: 40 clones, TLS, SIMD, futex subsets, 80 pipes, eventfd and brk passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
    stop(0);
}

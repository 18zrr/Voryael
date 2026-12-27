/* Require two pairs of pinned threads to alternate without voluntary yields,
 * futex wakeups or a polling syscall. The native pairs have separate CR3s;
 * the raw ELF pairs use the same root. Keep the two ABIs separate. */
#include "voryael.h"
#include "kernel_epochs.h"
typedef unsigned long word;
enum { ROUNDS = 24 };
struct rendezvous {
    unsigned arrived, left, turn[2];
};
static struct rendezvous *shared;
static unsigned high;
#ifdef ELF
static struct rendezvous local;
static unsigned char stacks[3][8192] __attribute__((aligned(16)));
static word cookies[4];
static unsigned cleared[4];
#else
static __thread volatile word stamp = 71;
static word pid;
#endif

__attribute__((noreturn)) static void stop(unsigned status) {
#ifdef ELF
    zen_call(231, status, 0);
#else
    zen_exit(status);
#endif
    __builtin_unreachable();
}

static unsigned load(unsigned *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static void arrive(unsigned *p) { __atomic_fetch_add(p, 1, __ATOMIC_ACQ_REL); }

static void run(word slot) {
    unsigned rank = slot >> 1;
    unsigned cpu = (slot & 1) ? high : 0;
    word cookie = 0x1234a000 + slot;
#ifdef ELF
    word mask = 1UL << cpu;
    if (zen_call3(203, 0, 8, (word)&mask)) stop(4);
    if (slot) {
        cleared[slot] = slot + 1;
        if (zen_call(218, (word)&cleared[slot], 0) != slot + 1) stop(5);
    }
    cookies[slot] = cookie;
    if (zen_call(158, 0x1002, (word)&cookies[slot])) stop(6);
#else
    if (stamp != 71 || vor_cpu() != cpu) stop(7);
    stamp = cookie;
#endif
    __asm__ volatile ("movq %0,%%xmm13" :: "r"(cookie) : "xmm13");
    arrive(&shared->arrived);
    while (load(&shared->arrived) != 4) cpu_work();
    unsigned *turn = &shared->turn[slot & 1];
    for (unsigned i = 0; i < ROUNDS; ++i) {
        while (load(turn) != i * 2 + rank) cpu_work();
        word xmm;
        __asm__ volatile ("movq %%xmm13,%0" : "=r"(xmm));
        if (xmm != cookie) stop(8);
#ifdef ELF
        word fs;
        __asm__ volatile ("movq %%fs:0,%0" : "=r"(fs));
        if (fs != cookie || zen_call(186, 0, 0) != slot + 1) stop(9);
#else
        if (stamp != cookie || zen_call(17, 0, 0) != pid ||
            zen_call(24, 0, 0) != rank + 1 || vor_cpu() != cpu) stop(10);
#endif
        arrive(turn);
    }
    arrive(&shared->left);
    while (load(&shared->left) != 4) cpu_work();
#ifdef ELF
    unsigned actual = ~0U;
    if (zen_call3(309, (word)&actual, 0, 0) || actual != cpu) stop(11);
    if (slot) {
        zen_call(60, 0, 0);
        __builtin_unreachable();
    }
#else
    if (rank) {
        zen_call(21, cookie, 0);
        __builtin_unreachable();
    }
#endif
}

#ifdef ELF
static void child(void) {
    long tid = zen_call(186, 0, 0);
    if (tid < 2 || tid > 4) stop(12);
    run(tid - 1);
    stop(13);
}
#endif
__attribute__((force_align_arg_pointer)) void _start(void) {
#ifdef ELF
    word mask = 0;
    if (zen_call3(204, 0, 8, (word)&mask) != 8 || !mask) stop(1);
    high = 31 - __builtin_clz((unsigned)mask);
    shared = &local;
#if defined(ARMED) || defined(EXPIRED)
    /* A pending deadline blocks renewal. Once the periodic timer is
     * readable the count must continue to advance until it is consumed. */
#ifdef ARMED
    word time[] = {0, 10000000, 60, 0};
#else
    word time[] = {0, 10000000, 0, 10000000};
#endif
    long timer = zen_call(283, 1, 0x800);
    if (timer < 3 || zen_call4(286, timer, 0, (word)time, 0)) stop(14);
#endif
    for (unsigned i = 0; i < 3; ++i) {
        long tid;
        __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                          : "=a"(tid) : "0"(56L), "D"(0x10f00L), "S"(stacks[i]+sizeof stacks[i]),
                            "d"(child) : "rcx", "r11", "cc", "memory");
        if (tid != 2 + i) stop(2);
    }
    run(0);
    for (unsigned i = 1; i < 4; ++i)
        while (load(&cleared[i])) zen_call(24, 0, 0);
#if defined(ARMED) || defined(EXPIRED)
    word count;
#ifdef ARMED
    if (zen_call(287, timer, (word)time) || time[0] || time[1] != 10000000 ||
        time[2] < 30 || time[2] >= 60 || time[3] >= 1000000000 ||
        zen_call3(0, timer, (word)&count, 8) != -11) stop(15);
    /* Leave this descriptor open until group exit. */
#else
    if (zen_call3(0, timer, (word)&count, 8) != 8 || count < 2 || zen_call(3, timer, 0)) stop(15);
#endif
#endif
    static const char ok[] = "ELF: 96 pinned handoffs, TLS and SIMD passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
#else
    long mask = vor_affinity();
    if (mask <= 0) stop(1);
    high = 31 - __builtin_clz((unsigned)mask);
    long address = vor_shared_map(4096, VOR_CHILD_WRITE);
    if (address < 0) stop(2);
    shared = (struct rendezvous *)address;
    long id = vor_fork();
    if (id < 0) stop(3);
    pid = zen_call(17, 0, 0);
    unsigned who = !id;
    if (vor_set_affinity(1u << (who ? high : 0)) ||
        zen_call3(20, (word)run, who + 2, 16384) != 2) stop(16);
    run(who);
    word result;
    if (zen_call(28, 2, (word)&result) || result != 0x1234a002 + who) stop(17);
    if (!id) stop(41);
    if (vor_wait(id, 0) != 41 || vor_wait(id, 0) != -10) stop(18);
    if (load(&shared->turn[0]) != 48 || load(&shared->turn[1]) != 48 ||
        vor_shared_unmap(shared)) stop(19);
    static const char ok[] = "family: 96 pinned handoffs, TLS and SIMD passed\n";
    zen_write(ok, sizeof ok - 1);
#endif
    stop(0);
}

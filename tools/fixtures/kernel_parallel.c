/* Distinguish shared-root execution from lending one context to another CPU.
   The sender and receiver perform 256 ordered handshakes with no scheduling
   syscalls between their initial and final timer queries. */
#include "voryael.h"
typedef unsigned long word;
static unsigned sent, received, done, ready, cpu;
static word pid, parent_tls;

static word tls(void) {
    word p;
    __asm__ volatile ("movq %%fs:0,%0" : "=r"(p));
    return p;
}

static void peer(word target) {
    if (vor_set_affinity(1u << target) || vor_cpu() != target) zen_exit(2);
    if (zen_call(17, 0, 0) != pid || zen_call(24, 0, 0) == 1 || !tls() || tls() == parent_tls)
        zen_exit(3);
    cpu = target;
    __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE)) {
        unsigned value = __atomic_load_n(&sent, __ATOMIC_ACQUIRE);
        __atomic_store_n(&received, value, __ATOMIC_RELEASE);
        __asm__ volatile ("pause");
    }
    if (vor_cpu() != target || zen_call(17, 0, 0) != pid) zen_exit(4);
    zen_call(21, 6789, 0);
    __builtin_unreachable();
}

void _start(void) {
    long all = vor_affinity();
    if (all <= 0 || !tls()) zen_exit(1);
    parent_tls = tls();
    pid = zen_call(17, 0, 0);
    unsigned target = 31 - __builtin_clz((unsigned)all);
    long child = zen_call3(20, (word)peer, target, 16384);
    if (child <= 1 || vor_set_affinity(1) || vor_cpu()) zen_exit(5);
    word timeout = zen_uptime_ticks() + 200;
    while (!__atomic_load_n(&ready, __ATOMIC_ACQUIRE)) {
        if (zen_uptime_ticks() > timeout) zen_exit(6);
        zen_call(25, 0, 0);
    }
    if (cpu != target) zen_exit(7);
    unsigned seq = 0, progress = 0, overlap = 0;
    long start = zen_uptime_ticks();
    while (zen_uptime_ticks() - start < 24 && overlap < 3) {
        long tick = zen_uptime_ticks();
        unsigned initial = progress;
        do {
            __atomic_store_n(&sent, ++seq, __ATOMIC_RELEASE);
            while (__atomic_load_n(&received, __ATOMIC_ACQUIRE) != seq) {
                if (zen_uptime_ticks() != tick) break;
                __asm__ volatile ("pause");
            }
            if (zen_uptime_ticks() != tick) break;
            ++progress;
        } while (progress - initial < 256);
        if (progress - initial == 256 && zen_uptime_ticks() == tick) ++overlap;
    }
    __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
    word ret = 0;
    if (zen_call(28, child, (word)&ret) || ret != 6789 || tls() != parent_tls || vor_cpu()) zen_exit(8);
    if (overlap == 3) {
        if (!target) zen_exit(9);
        static const char ok[] = "shared root: concurrent handshakes\n";
        zen_write(ok, sizeof ok - 1);
    } else {
        static const char ok[] = "shared root: serialized control\n";
        zen_write(ok, sizeof ok - 1);
    }
    zen_exit(0);
}

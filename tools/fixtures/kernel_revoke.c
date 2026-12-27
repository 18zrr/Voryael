/* The remote CPU keeps a hot writable translation. Only let it write again
 * after the owner has received a successful mprotect result. */
#include "voryael.h"
typedef unsigned long word;
static unsigned ready, retired;
static volatile unsigned *data;
static void worker(word target) {
    if (vor_set_affinity(1u << target) || vor_cpu() != target) zen_exit(2);
    *data = 77;
    __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    while (!__atomic_load_n(&retired, __ATOMIC_ACQUIRE)) __asm__ volatile ("pause");
    *data = 99;
    zen_exit(3);
}
void _start(void) {
    unsigned mask = vor_affinity();
    long addr = zen_call4(40, 0, 4096, 3, 0);
    if (addr < 0) zen_exit(1);
    data = (void *)addr;
    long tid = zen_call3(20, (word)worker, 31 - __builtin_clz(mask), 16384);
    if (tid <= 1 || vor_set_affinity(1)) zen_exit(4);
    while (!__atomic_load_n(&ready, __ATOMIC_ACQUIRE)) zen_call(25, 0, 0);
    if (*data != 77 || zen_call3(41, addr, 4096, 1)) zen_exit(5);
    static const char ok[] = "write access revoked\n";
    zen_write(ok, sizeof ok - 1);
    __atomic_store_n(&retired, 1, __ATOMIC_RELEASE);
    zen_call(22, tid, 0);
    zen_exit(6);
}

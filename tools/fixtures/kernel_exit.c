/* Exit the entire process on a different CPU while a peer never yields. */
#include "voryael.h"
typedef unsigned long word;
static unsigned spinning;
static void peer(word cpu) {
    if (vor_set_affinity(1u << cpu) || vor_cpu() != cpu) zen_exit(2);
    while (!__atomic_load_n(&spinning, __ATOMIC_ACQUIRE)) zen_call(25, 0, 0);
    static const char msg[] = "process exit from peer\n";
    zen_write(msg, sizeof msg - 1);
    if (vor_cpu() != cpu) zen_exit(3);
    zen_exit(77);
}
void _start(void) {
    unsigned cpu = 31 - __builtin_clz((unsigned)vor_affinity());
    if (zen_call3(20, (word)peer, cpu, 8192) < 0 || vor_set_affinity(1)) zen_exit(1);
    __atomic_store_n(&spinning, 1, __ATOMIC_RELEASE);
    for (;;) __asm__ volatile ("pause" ::: "memory");
}

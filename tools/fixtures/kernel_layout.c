/* Only the fixture exports its own user-space addresses. */
#include "zenith.h"
typedef unsigned long word;
static word value = 0x927401UL;
static word *const sealed __attribute__((used, section(".data.rel.ro"))) = &value;
static __thread word local = 17;

static void report(const char *label, word address) {
    char line[48];
    unsigned n = 0;
    while (*label) line[n++] = *label++;
    line[n++] = '=';
    for (int i = 60; i >= 0; i -= 4)
        line[n++] = "0123456789abcdef"[(address >> i) & 15];
    line[n++] = '\n';
    if (zen_write(line, n) != n) zen_exit(1);
}

static void peer(word parent) {
    if ((word)&local == parent || local != 17) zen_exit(2);
    ++local;
    zen_call(21, local, 0);
    __builtin_unreachable();
}

void _start(void) {
    word stack[2], result = 0;
    word *relocated;
    __asm__ volatile ("movq (%1),%0" : "=r"(relocated) : "r"(&sealed) : "memory");
    if (relocated != &value || *relocated != 0x927401UL || local != 17) zen_exit(3);
    if (zen_call(29, 1, (word)stack) || (word)stack < stack[0] ||
        (word)stack >= stack[0] + stack[1]) zen_exit(4);
    long heap = zen_heap_grow(4096);
    long map = zen_call4(40, 0, 4096, 3, 0);
    if (heap < 0 || map <= heap || map >= stack[0]) zen_exit(5);
    local = 88;
    long id = zen_call3(20, (word)peer, (word)&local, 16384);
    if (id < 2 || zen_call(28, id, (word)&result) || result != 18 || local != 88) zen_exit(6);
    unsigned char fresh[32] = {0};
    long rc = zen_random(fresh, sizeof fresh);
    unsigned a, b, c, d;
    __asm__ volatile ("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "0"(1));
    unsigned sources = (c >> 30) & 1;
    __asm__ volatile ("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "0"(7), "2"(0));
    sources |= ((b >> 18) & 1) << 1;
    report("sources", sources);
#ifdef NO_CPU_ENTROPY
    if (rc != -5) zen_exit(7);
#else
    if (rc != sizeof fresh) zen_exit(7);
#endif
    report("text", (word)_start);
    report("tls", (word)&local);
    report("stack", stack[0]);
    report("heap", heap);
    report("map", map);
#if defined(RELRO)
    __asm__ volatile ("movq $0,(%0)" :: "r"(&sealed) : "memory");
#elif defined(GUARD)
    *(volatile char *)(stack[0] - 1) = 0;
#elif defined(NX)
    *(volatile unsigned char *)heap = 0xc3;
    ((void (*)(void))heap)();
#else
    zen_exit(0);
#endif
    zen_exit(8);
}

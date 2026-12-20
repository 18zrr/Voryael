/* Use only the original paired-service ABI. The broker grants neither
 * stdout nor files, so the two exit statuses encode one elapsed time. */
#include "zenith.h"
typedef unsigned long word;

static word now(void) {
    unsigned lo, hi;
    __asm__ volatile ("lfence; rdtsc; lfence" : "=a"(lo), "=d"(hi) :: "memory");
    return ((word)hi << 32) | lo;
}

static void send(word handle, word value) {
    if (zen_call3(71, handle, (word)&value, sizeof(value)) != sizeof(value))
        zen_exit(255);
}

static word receive(word handle) {
    word value;
    if (zen_call4(72, handle, (word)&value, sizeof(value), 1) != sizeof(value))
        zen_exit(255);
    return value;
}

void _start(void) {
    word handle = zen_call(70, 0, 0);
    if (handle != 1 && handle != 2) zen_exit(255);
    /* Each side sends first. The numbered receive validates all transfers.
     * The first service samples both timestamps on the BSP. */
    word start = now();
    for (word i = 0; i < 512; i++) {
        send(handle, (i << 2) | handle);
        if (receive(handle) != ((i << 2) | (3 - handle))) zen_exit(255);
    }
    if (handle == 1) {
        word delta = (now() - start) >> 16;
        if (!delta || delta >= 255 * 255) zen_exit(255);
        send(handle, delta / 255);
        zen_exit(delta % 255);
    }
    zen_exit(receive(handle));
}

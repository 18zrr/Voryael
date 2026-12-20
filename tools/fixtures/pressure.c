/* Exercise committed and demand-zero pages across physical extent boundaries. */
#include "voryael.h"

void _start(void) {
    const unsigned long size = 128UL << 20;
    long addr = zen_call4(40, 0, size, 3, 0);
    if (addr < 0) zen_exit(1);
    volatile unsigned char *p = (void *)addr;
    /* A supervisor read of an uncommitted page, then user and kernel writes. */
    if (zen_call3(26, addr, 1, 0) != -11) zen_exit(2);
    p[0] = 45;
    if (zen_call3(26, addr, 0, 0) != -11) zen_exit(3);
    if (zen_call3(41, addr, 4096, 0) || zen_call3(41, addr, 4096, 3) || p[0] != 45)
        zen_exit(4);
    if (zen_call(43, addr, 4096) || p[0]) zen_exit(5);
    zen_write("committing extents\n", 19);
    for (unsigned pass = 0; pass < 3; ++pass) {
        for (unsigned long i = 0; i < size; i += 65536) {
            if (p[i] || p[i + 65535]) zen_exit(6);
            p[i] = (i >> 16) | 1;
            p[i + 65535] = 90 + pass;
        }
        for (unsigned long i = 0; i < size; i += 65536) {
            if (p[i] != (unsigned char)((i >> 16) | 1) || p[i + 65535] != 90 + pass)
                zen_exit(7);
        }
        if (zen_call(43, addr, size)) zen_exit(8);
    }
    if (zen_call(42, addr, size)) zen_exit(9);
    zen_exit(0);
}

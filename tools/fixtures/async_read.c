#include "voryael.h"
void _start(void) {
    long fd = zen_call3(30, (unsigned long)"queue", 5, 3);
    if (fd == -13) zen_exit(13);
    if (fd < 0 || zen_call4(33, fd, (unsigned long)"abc", 3, 0) != 3) zen_exit(1);
    long ticket[8];
    for (unsigned i = 0; i < 8; ++i)
        if ((ticket[i] = zen_call3(90, fd, 0, 3)) <= 0) zen_exit(2);
    if (zen_call3(90, fd, 0, 3) != -11) zen_exit(3);
    if (zen_call(91, ticket[7], 0)) zen_exit(4);
    if (zen_call(31, fd, 0) != -16) zen_exit(5);
    long mem = zen_call4(40, 0, 8192, 3, 0);
    if (mem < 0 || vor_io_wait(ticket[0], zen_uptime_ticks() + 500) != ticket[0] ||
        zen_call3(92, ticket[0], ~0UL, 3) != -14) zen_exit(6);
    char *dst = (void *)(mem + 4095);
    for (unsigned i = 0; i < 7; ++i) {
        if (vor_io_wait(ticket[i], zen_uptime_ticks() + 500) != ticket[i] ||
            zen_call3(92, ticket[i], (unsigned long)dst, 3) != 3) zen_exit(7);
        if (dst[0] != 'a' || dst[1] != 'b' || dst[2] != 'c') zen_exit(8);
    }
    if (zen_call(92, ticket[7], 0) != -125 || zen_call(92, ticket[7], 0) != -9) zen_exit(9);
    if (zen_call(31, fd, 0) || zen_call(93, 0, 0) != 1000) zen_exit(10);
    zen_write("async read passed\n", 18);
    zen_exit(0);
}

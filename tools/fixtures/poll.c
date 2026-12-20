/* Only for the separate x86-64 ELF compatibility entry. */
#include "zenith.h"
struct pollfd { int fd; short events, revents; };
static void stop(unsigned status) {
    zen_call(60, status, 0);
    __builtin_unreachable();
}
static unsigned char source[4096], dest[4096];
__attribute__((force_align_arg_pointer)) void _start(void) {
    int pair[2];
    if (zen_call(22, (unsigned long)pair, 0)) stop(1);
    struct pollfd p[] = {{pair[0],1,0}, {pair[1],4,0}, {-1,1,1}, {95,1,0}};
    if (zen_call3(7, (unsigned long)p, 4, 0) != 2 || p[0].revents ||
        p[1].revents != 4 || p[2].revents || p[3].revents != 32) stop(2);
    if (zen_call3(7, (unsigned long)p, 1, 15) != 0) stop(3);
    if (zen_call3(1, pair[1], (unsigned long)"X", 1) != 1 || zen_call(3, pair[1], 0)) stop(4);
    if (zen_call3(7, (unsigned long)p, 1, 0) != 1 || p[0].revents != 17) stop(5);
    if (zen_call3(7, ~0UL, 1, 0) != -14) stop(6);
    if (zen_call3(0, pair[0], (unsigned long)dest, 2) != 1 || dest[0] != 'X' ||
        zen_call3(0, pair[0], (unsigned long)dest, 2) != 0 || zen_call(3, pair[0], 0)) stop(7);
    if (zen_call(293, (unsigned long)pair, 0x800)) stop(8);
    for (unsigned i = 0; i < sizeof source; ++i) source[i] = 17 + 3*i;
    /* A small write is atomic even with wraparound and insufficient space. */
    if (zen_call3(1, pair[1], (unsigned long)source, 4000) != 4000 ||
        zen_call3(1, pair[1], (unsigned long)source, 128) != -11 ||
        zen_call3(0, pair[0], (unsigned long)dest, 3970) != 3970 ||
        zen_call3(1, pair[1], (unsigned long)source, 3911) != 3911 ||
        zen_call3(0, pair[0], ~0UL, 3941) != -14 ||
        zen_call3(0, pair[0], (unsigned long)dest, 4096) != 3941) stop(9);
    for (unsigned i = 0; i < 3941; ++i)
        if (dest[i] != source[i < 30 ? i + 3970 : i - 30]) stop(10);
    if (zen_call(3, pair[0], 0) || zen_call3(1, pair[1], (unsigned long)source, 1) != -32) stop(11);
    stop(0);
}

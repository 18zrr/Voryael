/* Exercise independent descriptor readiness before linking a Tokio backend. */
#include "zenith.h"

static void wait_ready(long fd, int bit)
{
    unsigned long interest = 1UL << (fd + (bit == 2 ? 8 : 0));
    long events = zen_call4(61, interest, zen_uptime_ticks() + 500, 0, 0);
    if (events < 0 || (events & 0x00ffffffUL) != interest) zen_exit(2);
}

void _start(void)
{
    unsigned char port[2], reply;
    if (zen_document_read(port, 2, 0) != 2) zen_exit(1);
    long sockets[2];
    for (int i = 0; i < 2; ++i) {
        long fd;
        do {
            fd = zen_call(50, 0x0a000202UL, 256 * port[0] + port[1]);
            if (fd == -11) zen_call(11, 0, 0);
        } while (fd == -11);
        if (fd == -13) zen_exit(13);
        if (fd < 0 || (i == 1 && fd == sockets[0])) zen_exit(3);
        sockets[i] = fd;
        wait_ready(fd, 2);
        unsigned epoch = 17;
        if (zen_call4(61, 1UL << fd, ~0UL, (unsigned long)&epoch, 16) != -11) zen_exit(9);
        unsigned long until = zen_uptime_ticks() + 3;
        if (zen_call4(61, 1UL << fd, until, (unsigned long)&epoch, 17) || zen_uptime_ticks() < until) zen_exit(10);
        if (zen_call3(53, fd, (unsigned long)&reply, 1) != -11) zen_exit(4);
        unsigned char request = 'A' + i;
        if (zen_call3(52, fd, (unsigned long)&request, 1) != 1) zen_exit(5);
    }
    // Both servers wait for the other request before either replies.
    for (int i = 1; i >= 0; --i) {
        long fd = sockets[i];
        wait_ready(fd, 1);
        if (zen_call3(53, fd, (unsigned long)&reply, 1) != 1 || reply != 'a' + i) zen_exit(6);
        wait_ready(fd, 1);
        if (zen_call3(53, fd, (unsigned long)&reply, 1) != 0) zen_exit(7);
        if (zen_call(54, fd, 0) || zen_call(51, fd, 0) != -9) zen_exit(8);
    }
    static const char report[] = "two independent TCP replies and EOF\n";
    zen_write(report, sizeof(report) - 1);
    zen_exit(0);
}

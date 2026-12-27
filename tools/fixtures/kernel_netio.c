/* A receive must never consume bytes from a replacement connection. */
#include "voryael.h"
typedef unsigned long word;
static unsigned short port;
static long connection(void) {
    long fd = vor_connect(0x0a000202UL, port);
    if (fd == -13) {
        if (vor_submit_send(0, "x", 1) != -13 || vor_submit_recv(0, 1) != -13 ||
            vor_cancel(1) != -13 || vor_io_wait(0, 0) != -13) zen_exit(18);
        zen_exit(13);
    }
    if (fd < 0 || fd >= 8) zen_exit(2);
    word mask = 1UL << (fd + 8);
    if (zen_call4(61, mask, zen_uptime_ticks() + 1200, 0, 0) != mask) zen_exit(3);
    return fd;
}
static void await(long id) {
    if (id <= 0 || vor_io_wait(id, zen_uptime_ticks() + 500) != id ||
        vor_io_wait(id, 0) != id) zen_exit(4);
}
void _start(void) {
    unsigned char doc[2];
    if (zen_document_read(doc, 2, 0) != 2) zen_exit(1);
    port = doc[0] * 256 + doc[1];
    long old = connection(), waiting[24];
    if (vor_submit_read(0, 0, 1) != -13 || vor_submit_write(0, "x", 1, 0) != -13 ||
        vor_submit_recv(98, 1) != -9 || vor_submit_send(old, (void *)~0UL, 4) != -14 ||
        vor_submit_recv(old, 0) != -22 || vor_submit_send(old, "x", 8193) != -22)
        zen_exit(5);
    for (int i = 0; i < 24; ++i) {
        waiting[i] = vor_submit_recv(old, 4096);
        if (waiting[i] <= 0 || (i && waiting[i] <= waiting[i-1])) zen_exit(6);
    }
    if (vor_submit_recv(old, 1) != -11 || vor_io_wait(0, 0) != -11 ||
        vor_io_wait(waiting[1], zen_uptime_ticks() + 3) != -110) zen_exit(7);
    for (int i = 1; i < 24; ++i)
        if (vor_cancel(waiting[i]) || vor_io_wait(0, 0) != waiting[i] ||
            vor_collect(waiting[i], 0, 0) != -125) zen_exit(8);
    if (vor_close(old)) zen_exit(9);
    long fd[2] = {connection(), connection()}, send[2], recv[2];
    if (fd[0] != old || fd[1] == old || vor_io_wait(waiting[0], 0) != waiting[0] ||
        vor_collect(waiting[0], 0, 0) != -9) zen_exit(10);
    for (int i = 0; i < 2; ++i) {
        recv[i] = vor_submit_recv(fd[i], 1);
        unsigned char byte = 'A' + i;
        send[i] = vor_submit_send(fd[i], &byte, 1);
        byte = 0;
        await(send[i]);
        if (vor_collect(send[i], 0, 0) != 1) zen_exit(11);
    }
    for (int i = 1; i >= 0; --i) {
        unsigned char reply = 0;
        await(recv[i]);
        if (vor_cancel(recv[i]) != -114 || vor_collect(recv[i], 0, 0) != -28 ||
            vor_collect(recv[i], (void *)-1UL, 1) != -14 ||
            vor_collect(recv[i], &reply, 1) != 1 || reply != 'a' + i) zen_exit(12);
        long eof = vor_submit_recv(fd[i], 1);
        await(eof);
        if (vor_collect(eof, &reply, 1) != 0 || vor_close(fd[i])) zen_exit(14);
    }
    static const char ok[] = "async TCP, 24 tickets, FIFO, cancellation, reuse and EOF passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

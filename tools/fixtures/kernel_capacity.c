/* Keep enough simultaneous handles to force table growth and cache turnover.
 * A four-byte document selects a test, its exact quota and a loopback port. */
#include "kernel_wait.h"
typedef unsigned long word;
typedef struct vor_tcp_watch Watch;
static unsigned limit, port;
static word base, due;
static Watch *dest;

static int differs(const char *a, const char *b) {
    for (unsigned i = 0; i < 5; ++i) if (a[i] != b[i]) return 1;
    return 0;
}

static void profile(void) {
    char name[] = "grant000";
    for (unsigned i = 0; i < limit; ++i) {
        name[5] = '0' + i / 100;
        name[6] = '0' + (i / 10) % 10;
        name[7] = '0' + i % 10;
        if (zen_call3(30, (word)name, 8, 7) != i) zen_exit(2);
        if (i == 0 && zen_call4(33, i, (word)"first", 5, 0) != 5) zen_exit(3);
    }
    if (zen_call3(30, (word)"grant000", 8, 0) != -16 ||
        zen_call3(30, (word)"overflow", 8, 7) != -24 ||
        zen_call(36, (word)"overflow", 8)) zen_exit(4);
    char buf[5];
    if (zen_call4(32, 0, (word)buf, 5, 0) != 5 || differs(buf, "first"))
        zen_exit(5);
    long last = limit - 1;
    long write = vor_submit_write(last, "final", 5, 0);
    if (write <= 0 || vor_io_wait(write, due) != write || vor_collect(write, 0, 0) != 5)
        zen_exit(6);
    long view = vor_profile_map(last, 0, 5, VOR_PRIVATE);
    if (view < 0 || differs((void *)view, "final") ||
        zen_call(31, last, 0) != -16 || vor_profile_unmap((void *)view)) zen_exit(7);
    if (zen_call(31, 0, 0) || zen_call3(30, (word)"overflow", 8, 7) != -28 ||
        zen_call(37, (word)"grant000", 8) || zen_call3(30, (word)"overflow", 8, 7) ||
        zen_call(34, 0, 0) || zen_call(34, last, 0) != 5) zen_exit(8);
    for (unsigned i = 0; i < limit; ++i)
        if (zen_call(31, i, 0) || zen_call(31, i, 0) != -9) zen_exit(9);
}

static void queries(void) {
    static const char name[] = "probe.invalid";
    for (unsigned i = 0; i < limit; ++i) {
        long id;
        do {
            id = zen_call(55, (word)name, sizeof name - 1);
            if (zen_uptime_ticks() >= due) zen_exit(10);
        } while (id == -11);
        if (id != i) zen_exit(11);
    }
    if (zen_call(55, (word)name, sizeof name - 1) != -24 ||
        zen_call(57, limit-1, 0) || zen_call(57, limit-1, 0) != -9 ||
        zen_call(55, (word)name, sizeof name - 1) != limit-1) zen_exit(12);
    for (unsigned i = 0; i < limit; ++i)
        if (zen_call(57, i, 0) || zen_call(56, i, 0) != -9) zen_exit(13);
}

static void reset_queries(void) {
    /* Hold the first ticket across DHCP reset. A new process descriptor
     * will alias its old resolver slot before we cancel the stale ticket. */
    static const char name[] = "probe.invalid";
    static const char mark[] = "pending resolver ticket\n";
    for (unsigned round = 0; round < 4; ++round) {
        long id;
        do {
            id = zen_call(55, (word)name, sizeof name - 1);
            if (zen_uptime_ticks() >= due) zen_exit(36);
        } while (id == -11);
        if (id != 0) zen_exit(37);
        zen_write(mark, sizeof mark - 1);
        do {
            id = zen_call(55, (word)name, sizeof name - 1);
            if (id == 1) {
                if (zen_call(57, id, 0)) zen_exit(38);
                zen_call(25, 0, 0);
            } else if (id != -11) zen_exit(39);
            if (zen_uptime_ticks() >= due) zen_exit(40);
        } while (id != -11);
        do {
            id = zen_call(55, (word)name, sizeof name - 1);
            if (zen_uptime_ticks() >= due) zen_exit(41);
        } while (id == -11);
        if (id != 1 || zen_call(56, 0, 0) != -2 || zen_call(57, 0, 0) != -9 ||
            zen_call(57, 1, 0) || zen_call(57, 1, 0) != -9) zen_exit(42);
    }
}

static void draining(void) {
    /* A single slot must carry every complete request through FIN. */
    static const char msg[] = "stream";
    for (unsigned round = 0; round < 64; ++round) {
        long id;
        do {
            id = vor_connect(0x0a000202UL, port);
            if (zen_uptime_ticks() >= due) zen_exit(43);
        } while (id == -24);
        Watch watch = {0, VOR_TCP_WRITE, 0};
        if (id != 0 || vor_tcp_poll(&watch, 1, due) != 1 ||
            watch.occurred != VOR_TCP_WRITE) zen_exit(44);
        if (vor_send(0, msg, sizeof msg - 1) != sizeof msg - 1 ||
            zen_call(60, 0, 0) || vor_ready(0) != -9 ||
            vor_tcp_poll(&watch, 1, 0) != -9) zen_exit(45);
    }
    /* The final connect proves that the last retirement also completed. */
    long id;
    do {
        id = vor_connect(0x0a000202UL, port);
        if (zen_uptime_ticks() >= due) zen_exit(46);
    } while (id == -24);
    if (id != 0 || vor_close(id)) zen_exit(47);
}

static void connect_fd(unsigned fd) {
    Watch watch = {fd, VOR_TCP_WRITE, 0};
    if (vor_connect(0x0a000202UL, port) != fd) zen_exit(14);
    if (vor_tcp_poll(&watch, 1, due) != 1 || watch.occurred != VOR_TCP_WRITE) zen_exit(15);
}

enum { INTERRUPT, REVOKE, REUSE, MUTATE };
static void interrupt_ticket(word unused) {
    expect_state(1, VOR_WAIT_IO, due);
    if (vor_interrupt(1)) zen_exit(48);
    zen_call(21, 0, 0);
    __builtin_unreachable();
}
static void alter(word action) {
    expect_state(1, VOR_WAIT_NETWORK, due);
    long fd = limit - 1;
    if (action == INTERRUPT) {
        if (vor_interrupt(1)) zen_exit(16);
    } else if (action == REVOKE) {
        if (zen_call4(40, base + 4096, 4096, 3, 1) != base + 4096) zen_exit(17);
        dest->occurred = 99;
    } else if (action == REUSE) {
        if (vor_close(fd)) zen_exit(18);
        connect_fd(fd);
    } else {
        dest->fd = 0;
        dest->interests = VOR_TCP_WRITE;
        long id = vor_submit_send(fd, "S", 1);
        if (id <= 0 || vor_io_wait(id, due) != id || vor_collect(id, 0, 0) != 1) zen_exit(19);
    }
    zen_call(21, 33, 0);
    __builtin_unreachable();
}

static void sockets(void) {
    Watch w[256];
    for (unsigned i = 0; i < limit; ++i) {
        connect_fd(i);
        w[i] = (Watch){i, VOR_TCP_WRITE, 0};
    }
    if (vor_connect(0x0a000202UL, port) != -24 || vor_tcp_poll(w, limit, 0) != limit ||
        vor_tcp_poll(w, 0, 0) != -22 || vor_tcp_poll(w, 257, 0) != -22 ||
        vor_tcp_poll((void *)~0UL, 1, 0) != -14) zen_exit(20);
    for (unsigned i = 0; i < limit; ++i)
        if (w[i].occurred != VOR_TCP_WRITE || w[i].fd != i) zen_exit(21);
    long last = limit - 1;
    w[last] = (Watch){~0u, VOR_TCP_READ, 0};
    w[0].occurred = 88;
    if (vor_tcp_poll(w, limit, 0) != -9 || w[0].occurred != 88) zen_exit(22);
    w[0].interests = 4;
    if (vor_tcp_poll(w, 1, 0) != -22 || vor_ready(~0UL) != -9 || vor_close(~0UL) != -9)
        zen_exit(23);
    base = zen_call4(40, 0, 8192, 3, 0);
    dest = (void *)(base + 4092);
    if ((long)base < 0 || vor_set_affinity(1)) zen_exit(24);
    *dest = (Watch){last, VOR_TCP_READ, 0xffff};
    if (vor_tcp_poll(dest, 1, zen_uptime_ticks()+3) || dest->occurred ||
        zen_call3(41, base + 4096, 4096, 1) || vor_tcp_poll(dest, 1, 0) != -14 ||
        zen_call3(41, base + 4096, 4096, 3)) zen_exit(25);
    for (int op = INTERRUPT; op <= MUTATE; ++op) {
        *dest = (Watch){last, VOR_TCP_READ, 0xffff};
        long ticket = op == REUSE ? vor_submit_recv(last, 1) : 0;
        if (op == REUSE) {
            long helper = zen_call3(20, (word)interrupt_ticket, 0, 16384);
            if (ticket <= 0 || helper < 2 || vor_io_wait(ticket, due) != -4 ||
                zen_call(22, helper, 0) || vor_io_wait(ticket, 0) != -11) zen_exit(49);
        }
        long tid = zen_call3(20, (word)alter, op, 16384);
        if (tid < 2) zen_exit(26);
        long result = vor_tcp_poll(dest, 1, due);
        word value = 0;
        if (zen_call(28, tid, (word)&value) || value != 33) zen_exit(27);
        if (op == INTERRUPT && (result != -4 || dest->occurred != 0xffff)) zen_exit(28);
        if (op == REVOKE && (result != -14 || dest->occurred != 99)) zen_exit(29);
        if (op == REUSE && (result != -9 || dest->occurred != 0xffff || ticket <= 0 ||
                            vor_collect(ticket, 0, 0) != -9)) zen_exit(30);
        if (op == MUTATE && (result != 1 || !(dest->occurred & VOR_TCP_READ) ||
                             dest->fd != 0 || dest->interests != VOR_TCP_WRITE)) zen_exit(31);
    }
    char byte;
    long id = vor_submit_recv(last, 1);
    if (id <= 0 || vor_io_wait(id, due) != id || vor_collect(id, &byte, 1) != 1 || byte != 's')
        zen_exit(32);
    *dest = (Watch){last, VOR_TCP_READ, 0};
    if (vor_tcp_poll(dest, 1, due) != 1 || dest->occurred != (VOR_TCP_FIN | VOR_TCP_READ) ||
        vor_recv(last, &byte, 1) || zen_call(60, last, 0) || vor_ready(last) != -9 ||
        vor_close(last) != -9 || zen_call(42, base, 8192)) zen_exit(33);
    for (long i = 0; i < last; ++i)
        if (vor_close(i)) zen_exit(34);
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    unsigned char input[4];
    if (zen_document_read(input, 4, 0) != 4) zen_exit(1);
    limit = input[1] ? input[1] : 256;
    port = input[2] * 256 + input[3];
    due = zen_uptime_ticks() + 4500;
    if (input[0] == 1) profile();
    else if (input[0] == 2) queries();
    else if (input[0] == 3) sockets();
    else if (input[0] == 4) reset_queries();
    else if (input[0] == 5) draining();
    else if (vor_tcp_poll(0, 0, 0) != -13 || zen_call(55, 0, 0) != -13 ||
             zen_call(30, 0, 0) != -13) zen_exit(35);
    static const char ok[] = "descriptor limits and access checks passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

/* Completion order, immutable write inputs and retryable read copyout. */
#include "voryael.h"
typedef unsigned long word;
#ifdef STREAM
enum { SIZE = 65536 - 29 };
static unsigned char pattern(unsigned i) {
    return i * 13 + (i >> 9) * 7 + 19;
}
#else
enum { SIZE = 16384 };
static unsigned char pattern(unsigned i) { return i * 13 + 19; }
#endif
static unsigned char result[SIZE];

static void check_bytes(void) {
    for (unsigned i = 0; i < SIZE; ++i)
        if (result[i] != pattern(i)) zen_exit(17);
}
static void check_completion(long ticket) {
    if (vor_io_wait(ticket, zen_uptime_ticks() + 1000) != ticket ||
        vor_io_wait(ticket, 0) != ticket || vor_cancel(ticket) != -114) zen_exit(3);
}
static void cpu_check(word cpus) {
    if (cpus & 2) {
        if (vor_set_affinity(2) || vor_cpu() != 1 || vor_set_affinity(1)) zen_exit(23);
    }
    zen_call(21, 33, 0);
    __builtin_unreachable();
}
void _start(void) {
    word cpus = vor_affinity();
    long fd = zen_call3(30, (word)"ordered", 7, 3);
    if (fd < 0 || vor_io_wait(0, 0) != -9 || vor_set_affinity(1)) zen_exit(1);
    if (zen_call(34, fd, 0) > 0) {
        if (zen_call4(32, fd, (word)result, SIZE, 0) != SIZE) zen_exit(2);
        check_bytes();
#ifdef STREAM_FAIL
        /* Fail a replacement of an existing, verified ext4 file. The
         * harness throttles writes only after the serial acknowledgement. */
        for (unsigned i = 0; i < SIZE; ++i) result[i] ^= 0xa5;
        static const char arm[] = "ready for write timeout\n";
        zen_write(arm, sizeof arm - 1);
        word until = zen_uptime_ticks() + 150;
        while (zen_uptime_ticks() < until) zen_call(25, 0, 0);
        long write = vor_submit_write(fd, result, SIZE, 0);
        if (write <= 0) zen_exit(30);
        check_completion(write);
        if (vor_collect(write, 0, 0) != -5 || vor_collect(write, 0, 0) != -9) zen_exit(31);
        static const char refused[] = "async replacement failed exactly once\n";
        zen_write(refused, sizeof refused - 1);
        zen_exit(0);
#endif
        static const char ok[] = "async data survived cold boot\n";
        zen_write(ok, sizeof ok - 1);
        zen_exit(0);
    }
    long addr = zen_call4(40, 0, SIZE, 3, 0);
    if (addr < 0 || vor_submit_write(fd, (void *)-1UL, 4, 0) != -14 ||
        vor_submit_write(fd, (void *)addr, 65537, 0) != -22 ||
        vor_submit_write(fd, (void *)addr, 2, 262143) != -28 ||
        vor_submit_read(fd, ~0UL, 1) != -22) zen_exit(4);
    unsigned char *buf = (void *)addr;
    for (unsigned i = 0; i < SIZE; ++i) buf[i] = pattern(i);
    long write = vor_submit_write(fd, buf, SIZE, 0);
    if (write <= 0 || zen_call(42, addr, SIZE)) zen_exit(5);
    long reads[7];
    for (int i = 0; i < 7; ++i) {
        reads[i] = vor_submit_read(fd, 0, SIZE);
        if (reads[i] <= write) zen_exit(6);
    }
    if (vor_submit_read(fd, 0, SIZE) != -11 || vor_cancel(reads[6]) ||
        vor_cancel(reads[6]) != -114 || vor_io_wait(reads[6], 0) != reads[6]) zen_exit(7);
    if (zen_call(31, fd, 0) != -16 || zen_call(35, fd, 0) != -16) zen_exit(8);
    long child = zen_call3(20, (word)cpu_check, cpus, 16384);
    if (child <= 0) zen_exit(9);
    check_completion(write);
    if (vor_io_wait(0, 0) != write || vor_collect(write, 0, 0) != SIZE ||
        vor_collect(write, 0, 0) != -9) zen_exit(10);
    for (int i = 0; i < 6; ++i) {
        long id = reads[i];
        check_completion(id);
        if (vor_collect(id, result, SIZE-1) != -28 ||
            vor_collect(id, (void *)addr, SIZE) != -14 ||
            vor_collect(id, result, SIZE) != SIZE || vor_io_wait(id, 0) != -9) zen_exit(11);
        check_bytes();
        result[3] = 0;
    }
    word value;
    if (vor_collect(reads[6], 0, 0) != -125 || vor_io_wait(0, 0) != -9 ||
        zen_call(28, child, (word)&value) || value != 33 || zen_call(31, fd, 0)) zen_exit(12);
    fd = zen_call3(30, (word)"ordered", 7, 0);
    if (fd < 0 || vor_submit_write(fd, result, 1, 0) != -13 || zen_call(31, fd, 0)) zen_exit(13);
    static const char ok[] = "async write snapshot, FIFO reads, cancellation and CPU affinity passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

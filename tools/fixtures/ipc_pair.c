/* The boot broker loads this ELF twice at the same virtual addresses. */
#include "zenith.h"

static volatile unsigned private_word;
#ifndef QUEUE_LENGTH
#define QUEUE_LENGTH 8
#endif

#ifdef MANY_CHILDREN
/* Both endpoints have a child competing for the last CPU. The first
 * endpoint cannot kill its spinner until the other endpoint's worker
 * runs to completion. The parent's grant must never appear in the child. */
static void competing_parents(long h, long all) {
    unsigned cpu = 31 - __builtin_clz((unsigned)all);
    if (h == 2 && zen_call3(101, h, 32, ~0UL) != 32) zen_exit(47);
    if (zen_call(98, 1UL << cpu, 0)) zen_exit(48);
    long id = zen_call(87, 0, 0);
    if (!id) {
        if (h == 1) for (;;) __asm__ volatile ("pause");
        for (int i = 0; i < 32; ++i) {
            if (zen_call(99, 0, 0) != cpu || zen_call(86, 0, 0) != 2 ||
                zen_call(74, h, 0) != -38 || private_word) zen_exit(49);
        }
        private_word = 73;
        zen_exit(private_word);
    }
    if (id < 3 || zen_call(98, all, 0)) zen_exit(50);
    if (h == 1) {
        if (zen_call(100, h, 32) || zen_call3(101, h, 64, ~0UL) != 64 ||
            zen_call(89, id, 9) || zen_call(88, id, 0) != 137) zen_exit(51);
    } else {
        if (zen_call(88, id, 0) != 73 || private_word || zen_call(100, h, 64)) zen_exit(52);
    }
}

/* Keep the original child test for the default ABI, then fill a configured
 * process budget while the other endpoint is waiting for its grant. */
static void check_children(long all) {
    enum { COUNT = 36 };
    long pids[COUNT];
    for (unsigned i = 0; i < COUNT; ++i) {
        long id = zen_call(87, 0, 0);
        if (!id) {
            if (zen_call(86, 0, 0) != 1 || zen_call(103, 0, 0) != 1 ||
                zen_call(104, 0, 0) != 1 || zen_call(70, 0, 0) != -38 ||
                zen_call(87, 0, 0) != -38 || private_word != 42) zen_exit(40);
            unsigned cpu = i % (32 - __builtin_clz((unsigned)all));
            if (zen_call(98, 1u << cpu, 0) || zen_call(99, 0, 0) != cpu) zen_exit(41);
            private_word = i + 81;
            zen_exit(private_word);
        }
        if (id < 3 || (i && id <= pids[i - 1])) zen_exit(42);
        pids[i] = id;
    }
    if (zen_call(87, 0, 0) != -11) zen_exit(43);
    for (int i = COUNT - 1; i >= 0; --i) {
        if (zen_call(88, pids[i], 0) != i + 81 || private_word != 42 ||
            zen_call(88, pids[i], 1) != -10) zen_exit(44);
    }
    // Keep a child in CPL3 across parent turns. The timer or cancellation
    // IPI must retire the root before the parent can collect the status.
    for (unsigned i = 0; i < 8; ++i) {
        long id = zen_call(87, 0, 0);
        if (!id) for (;;) __asm__ volatile ("pause");
        if (id < 3 || zen_call(88, id, 1) != -11 || zen_call(89, id, 8) != -22 ||
            zen_call(89, id, 9) || zen_call(89, id, 9) != -3 ||
            zen_call(88, id, 0) != 137 || zen_call(88, id, 1) != -10) zen_exit(45);
    }
}
#endif

static long receive(long handle, unsigned *word) {
    return zen_call4(72, handle, (unsigned long)word, sizeof(*word), 1);
}

static long send(long handle, unsigned *word) {
    return zen_call3(71, handle, (unsigned long)word, sizeof(*word));
}

void _start(void) {
    long h = zen_call(70, 0, 0);
    long all = zen_call(97, 0, 0);
    if (all <= 0 || zen_call(98, 0, 0) != -22 || zen_call(98, 1UL << 32, 0) != -22)
        zen_exit(20);
    unsigned mask = (h == 2 && all > 1) ? 2 : 1;
    if (zen_call(98, mask, 0) || zen_call(99, 0, 0) != mask-1 ||
        zen_call(97, 0, 0) != mask || zen_call(98, all, 0)) zen_exit(21);
    unsigned word = 0;
    if (send(3 - h, &word) != -9) zen_exit(1);
    if (zen_call3(71, h, ~0UL, 4) != -14) zen_exit(2);
    if (zen_call(100, 3 - h, 1) != -9 || zen_call(100, h, 0) != -22 ||
        zen_call3(101, h, 8, 0) != -11 || zen_call3(101, h, 8, 1) != -110) zen_exit(22);
#ifdef MANY_CHILDREN
    competing_parents(h, all);
#endif
    if (h == 1) {
        if (zen_call(73, h, 0) < 0 || zen_call(100, h, 3) ||
            zen_call3(101, h, 4, ~0UL) != 4 || zen_call(102, h, 0) ||
            zen_call(102, h, 0) != -9 || zen_call(100, h, 16)) zen_exit(23);
        private_word = 42;
        long child = zen_call(87, 0, 0);
        if (child == 0) {
            if (zen_call(86, 0, 0) != 1 || private_word != 42 || zen_call(70, 0, 0) != -38)
                zen_exit(17);
            private_word = 110;
            zen_exit(private_word);
        }
        if (child < 3 || zen_call(88, child, 0) != 110 || private_word != 42 ||
            zen_call(88, child, 0) != -10) zen_exit(18);
        child = zen_call(87, 0, 0);
        if (!child) for (;;) zen_call(0, 0, 0);
        if (zen_call(89, child, 15) || zen_call(88, child, 0) != 143) zen_exit(19);
#ifdef MANY_CHILDREN
        check_children(all);
#endif
        long mapping = zen_call(73, h, 0);
        if (mapping <= 0) zen_exit(3);
        volatile unsigned *shared = (void *)mapping;
        /* Last two bytes of the grant are readable; the next page is the
           absent stack guard. Validate the whole send before enqueueing. */
        if (zen_call3(71, h, mapping + 4094, 4) != -14) zen_exit(16);
        for (word = 0; word < QUEUE_LENGTH; ++word)
            if (send(h, &word) != sizeof(word)) zen_exit(4);
        if (send(h, &word) != -11) zen_exit(5);
        *shared = 1;
        for (unsigned i = 0; i < 256; ++i) {
            if (receive(h, &word) != sizeof(word) || word != i) zen_exit(6);
            if (send(h, &word) != sizeof(word)) zen_exit(7);
        }
        if (receive(h, &word) != 0 || private_word != 42) zen_exit(8);
#ifdef MANY_CHILDREN
        // Leave an unreaped, runnable child to the parent's exit path.
        child = zen_call(87, 0, 0);
        if (!child) for (;;) __asm__ volatile ("pause");
        if (child < 3 || zen_call(88, child, 1) != -11) zen_exit(46);
#endif
        zen_exit(0);
    }
    if (private_word || zen_call(73, h, 0) != -13 || zen_call(102, h, 0) != -13) zen_exit(9);
    if (zen_call3(101, h, 1, ~0UL) != 1 || zen_call3(101, h, 2, 0) != 2 ||
        zen_call(74, h, 0) < 0 || zen_call(100, h, 4) ||
        zen_call3(101, h, 16, ~0UL) != 16) zen_exit(24);
    private_word = 99;
    long mapping;
    do { mapping = zen_call(74, h, 0); } while (mapping == -13);
    if (mapping <= 0) zen_exit(10);
    volatile unsigned *shared = (void *)mapping;
    while (!*shared) { }
    /* A rejected receive leaves the FIFO head available for retry. */
    if (zen_call4(72, h, (unsigned long)shared, 4, 0) != -14) zen_exit(11);
    for (unsigned i = 0; i < QUEUE_LENGTH; ++i)
        if (receive(h, &word) != sizeof(word) || word != i) zen_exit(12);
    for (unsigned i = 0; i < 256; ++i) {
        word = i;
        if (send(h, &word) != sizeof(word)) zen_exit(13);
        if (receive(h, &word) != sizeof(word) || word != i) zen_exit(14);
    }
    *shared = 2;  /* read-only grant: terminate this service, wake the peer */
    zen_exit(15);
}

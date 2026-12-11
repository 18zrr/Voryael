/* The boot broker loads this ELF twice at the same virtual addresses. */
#include "zenith.h"

static volatile unsigned private_word;

static long receive(long handle, unsigned *word) {
    return zen_call4(72, handle, (unsigned long)word, sizeof(*word), 1);
}

static long send(long handle, unsigned *word) {
    return zen_call3(71, handle, (unsigned long)word, sizeof(*word));
}

void _start(void) {
    long h = zen_call(70, 0, 0);
    unsigned word = 0;
    if (send(3 - h, &word) != -9) zen_exit(1);
    if (zen_call3(71, h, ~0UL, 4) != -14) zen_exit(2);
    if (h == 1) {
        private_word = 42;
        long mapping = zen_call(73, h, 0);
        if (mapping <= 0) zen_exit(3);
        volatile unsigned *shared = (void *)mapping;
        /* Last two bytes of the grant are readable; the next page is the
           absent stack guard. Validate the whole send before enqueueing. */
        if (zen_call3(71, h, mapping + 4094, 4) != -14) zen_exit(16);
        for (word = 0; word < 8; ++word)
            if (send(h, &word) != sizeof(word)) zen_exit(4);
        if (send(h, &word) != -11) zen_exit(5);
        *shared = 1;
        for (unsigned i = 0; i < 256; ++i) {
            if (receive(h, &word) != sizeof(word) || word != i) zen_exit(6);
            if (send(h, &word) != sizeof(word)) zen_exit(7);
        }
        if (receive(h, &word) != 0 || private_word != 42) zen_exit(8);
        zen_exit(0);
    }
    if (private_word || zen_call(73, h, 0) != -13) zen_exit(9);
    private_word = 99;
    long mapping;
    do { mapping = zen_call(74, h, 0); } while (mapping == -13);
    if (mapping <= 0) zen_exit(10);
    volatile unsigned *shared = (void *)mapping;
    while (!*shared) { }
    /* A rejected receive leaves the FIFO head available for retry. */
    if (zen_call4(72, h, (unsigned long)shared, 4, 0) != -14) zen_exit(11);
    for (unsigned i = 0; i < 8; ++i)
        if (receive(h, &word) != sizeof(word) || word != i) zen_exit(12);
    for (unsigned i = 0; i < 256; ++i) {
        word = i;
        if (send(h, &word) != sizeof(word)) zen_exit(13);
        if (receive(h, &word) != sizeof(word) || word != i) zen_exit(14);
    }
    *shared = 2;  /* read-only grant: terminate this service, wake the peer */
    zen_exit(15);
}

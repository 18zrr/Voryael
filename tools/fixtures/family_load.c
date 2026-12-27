/* Reuse one parent across bounded batches. Each child has its own private
 * image, four writers and one inherited page for a family rendezvous.
 * Reuse the freestanding v1 timing fixture's decimal serial reporter. */
#define _start previous_entry
#include "kernel_bench.c"
#undef _start

enum { CHILDREN = 8, JOBS = 4, PAGES = 16, STEP = 4096 / sizeof(word) };
/* The only writable cross-process words are arrival count, release flag
 * and observed CPU bits. All other globals are private after fork. */
static unsigned *shared, mask, index, batch;
static word *local, parent, owner, limit;
static __thread volatile word stamp = 71;

static void put(unsigned *p, unsigned v) { __atomic_store_n(p, v, __ATOMIC_RELEASE); }
static unsigned get(unsigned *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }

static void wait_for(unsigned *p, unsigned goal) {
    for (;;) {
        unsigned value = get(p);
        if (value == goal) return;
        if (value > goal) zen_exit(2);
        long rc = vor_shared_wait(p, value, limit);
        if (rc && rc != -11) zen_exit(3);
    }
}

static word token(unsigned epoch, unsigned child, unsigned lane) {
    return (word)CHILDREN * JOBS * epoch + child * JOBS + lane + 1;
}

static void writer(word slot) {
    unsigned first = (index * JOBS + slot) & mask;
    unsigned second = (first + 1) & mask;
    if (vor_set_affinity(1u << first) || vor_cpu() != first || stamp != 71 || zen_call(17, 0, 0) != owner ||
        zen_call(24, 0, 0) != slot + 2)
        zen_exit(4);
    word value = token(batch, index, slot);
    stamp = value;
    if (__atomic_add_fetch(shared, 1, __ATOMIC_ACQ_REL) == CHILDREN * JOBS) {
        if (vor_shared_wake(shared, 1) < 0) zen_exit(5);
    }
    wait_for(shared + 1, 1);
    /* Race first writes to the same inherited pages. All four threads
     * must see one counter and their own data after moving CPUs. */
    for (unsigned j = 0; j < PAGES; ++j) {
        word *p = local + j * STEP;
        if (__atomic_fetch_add(p, 1, __ATOMIC_SEQ_CST) >= JOBS) zen_exit(6);
        __atomic_store_n(p + slot + 1, value + j, __ATOMIC_RELEASE);
    }
    if (vor_set_affinity(1u << second) || vor_cpu() != second || (mask && vor_migrations() < 1) ||
        stamp != value)
        zen_exit(7);
    for (unsigned j = 0; j < PAGES; ++j)
        if (__atomic_load_n(local + j * STEP + slot + 1, __ATOMIC_ACQUIRE) != value + j) zen_exit(8);
    __atomic_fetch_or(shared + 2, 1u << second, __ATOMIC_RELEASE);
    zen_call(21, value, 0);
    __builtin_unreachable();
}

static void child(unsigned number) {
    index = number;
    owner = zen_call(17, 0, 0);
    if (vor_parent() != parent || vor_session() != parent || vor_pgrp() != parent || stamp != batch + 100 ||
        vor_shared_pages() != 1 || vor_process_weight(number % 2 ? 2048 : 1024) != 1024)
        zen_exit(9);
    long ids[JOBS];
    for (unsigned i = 0; i < JOBS; ++i) {
        ids[i] = zen_call3(20, (word)writer, i, 16384);
        if (ids[i] != i + 2) zen_exit(10);
    }
    word sum = 0;
    for (unsigned i = JOBS; i-- > 0;) {
        word ret = 0;
        if (zen_call(28, ids[i], (word)&ret) || ret != token(batch, index, i) ||
            zen_call(22, ids[i], 0) != -3)
            zen_exit(11);
        sum += ret;
    }
    /* Read under a read-only mapping, restore write access and check
     * that discarding private data exposes zeroes, never parent data. */
    if (stamp != batch + 100 || zen_call3(41, (word)local, PAGES * 4096, 1)) zen_exit(12);
    for (unsigned j = 0; j < PAGES; ++j) {
        word *p = local + j * STEP;
        if (p[0] != JOBS || p[STEP - 1] != batch + j + 1) zen_exit(13);
        for (unsigned i = 0; i < JOBS; ++i)
            if (p[1 + i] != token(batch, index, i) + j) zen_exit(14);
    }
    if (zen_call3(41, (word)local, PAGES * 4096, 3) || zen_call(43, (word)local, PAGES * 4096)) zen_exit(15);
    for (unsigned j = 0; j < PAGES; ++j)
        if (local[j * STEP] || local[(j + 1) * STEP - 1]) zen_exit(16);
    word answer = 0;
    if (vor_message_send(parent, &sum, 8) != 8 || vor_message_receive(parent, &answer, 8, 1) != 8 ||
        answer != sum + owner)
        zen_exit(17);
    zen_exit(100 + index);
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    word start = zen_uptime_ticks(), total = 0, last = 0;
    limit = start + 8200;
    parent = zen_call(17, 0, 0);
    mask = vor_affinity();
    if (!mask || (mask & (mask + 1))) zen_exit(1);
    mask = (31 - __builtin_clz(mask)); /* nCPUs-1 for power-of-two guest sizes */
    shared = (void *)vor_shared_map(4096, VOR_CHILD_WRITE);
    local = (void *)zen_call4(40, 0, PAGES * 4096, 3, 0);
    if ((long)shared <= 0 || (long)local <= 0) zen_exit(18);
    word next = 500;
    for (batch = 0;; ++batch) {
        long children[CHILDREN];
        put(shared, 0);
        put(shared + 1, 0);
        put(shared + 2, 0);
        stamp = batch + 100;
        for (unsigned j = 0; j < PAGES; ++j)
            local[(j + 1) * STEP - 1] = batch + j + 1;
        for (unsigned j = 0; j < CHILDREN; ++j) {
            long pid = vor_fork();
            if (!pid) child(j);
            if (pid < 1 || pid <= last) zen_exit(19);
            last = children[j] = pid;
        }
        /* Nine live processes fill the configured quota. No child
         * can complete until the parent releases the entire family. */
        if (vor_fork() != -11) zen_exit(20);
        wait_for(shared, CHILDREN * JOBS);
        put(shared + 1, 1);
        long woken = vor_shared_wake(shared + 1, CHILDREN * JOBS);
        if (woken < 0 || woken > CHILDREN * JOBS) zen_exit(21);
        for (unsigned i = 0; i < CHILDREN; ++i) {
            long pid = children[i];
            word sum = 0;
            if (vor_message_receive(pid, &sum, 8, 1) != 8) {
                report("child_error", vor_wait(pid, 1));
                zen_exit(22);
            }
            if (sum != JOBS * token(batch, i, 0) + JOBS * (JOBS - 1) / 2) zen_exit(23);
            total += sum;
            sum += pid;
            if (vor_message_send(pid, &sum, 8) != 8) zen_exit(24);
        }
        for (unsigned j = CHILDREN; j-- > 0;) {
            struct vor_usage info;
            long pid = children[j];
            if (vor_wait(pid, 0) != 100 + j || vor_process_usage(pid, &info) != -3 || vor_wait(pid, 1) != -10)
                zen_exit(25);
        }
        if (get(shared + 2) != (unsigned)vor_affinity() || stamp != batch + 100) zen_exit(26);
        for (unsigned j = 0; j < PAGES; ++j) {
            word *p = local + j * STEP;
            if (p[STEP - 1] != batch + j + 1) zen_exit(27);
            for (unsigned k = 0; k <= JOBS; ++k)
                if (p[k]) zen_exit(28);
        }
        struct vor_usage info;
        if (vor_process_usage(0, &info) || info.pid != parent || info.threads != 1 || info.messages ||
            info.tickets || info.shared_pages != 1)
            zen_exit(29);
        word passed = zen_uptime_ticks() - start;
        if (passed >= next) {
            report("completed", batch + 1);
            report("ticks", passed);
            next = passed + 500;
        }
        if (passed >= 4500) break;
    }
    if (vor_shared_unmap(shared) || zen_call(42, (word)local, PAGES * 4096)) zen_exit(30);
    report("batches", batch + 1);
    report("last", last);
    report("sum", total);
    report("duration", zen_uptime_ticks() - start);
    zen_exit(0);
}

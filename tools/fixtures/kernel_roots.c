/* Keep more than one full PDPT of independent address spaces alive. Every
 * child holds references to its inherited text, data and stack until wake. */
#include "kernel_wait.h"
typedef unsigned long word;
enum { PAGE = 4096, CHILDREN = 520, WORKERS = 4, ROUNDS = 32 };
static long ids[CHILDREN];
static unsigned *shared;
static unsigned private[PAGE / sizeof(unsigned)] __attribute__((aligned(PAGE)));
static unsigned role;
static long parent;
static word deadline;

static void check_time(void) {
    if (zen_uptime_ticks() > deadline) zen_exit(60);
}
static void store(unsigned *p, unsigned value) { __atomic_store_n(p, value, __ATOMIC_RELEASE); }
static unsigned load(unsigned *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static void arrive(unsigned *p) { __atomic_fetch_add(p, 1, __ATOMIC_ACQ_REL); }
static void wait_for(unsigned *p, unsigned expected) {
    while (load(p) != expected) {
        check_time();
        /* Cross a real broker boundary even on a single CPU. */
        if (vor_table_pages() < 8) zen_exit(1);
    }
}
static void writer(word lane) {
    arrive(&shared[0]);
    wait_for(&shared[0], WORKERS * 2);
    for (unsigned j = 0; j < ROUNDS; j++) {
        unsigned value = role * 1000 + lane * ROUNDS + j;
        store(private + 1 + lane * ROUNDS + j, value);
        arrive(private);
        if (zen_call(25, 0, 0)) zen_exit(2);
    }
    zen_call(21, lane + 20, 0);
    __builtin_unreachable();
}
static void peers(void) {
    long child = vor_fork();
    if (child < 0) zen_exit(3);
    role = child ? 1 : 2;
    long threads[WORKERS];
    for (unsigned i = 0; i < WORKERS; i++) {
        threads[i] = zen_call3(20, (word)writer, i, 16384);
        if (threads[i] < 2) zen_exit(4);
    }
    for (unsigned i = 0; i < WORKERS; i++) {
        word result;
        if (zen_call(28, threads[i], (word)&result) || result != i + 20) zen_exit(5);
    }
    if (load(private) != WORKERS * ROUNDS) zen_exit(6);
    for (unsigned i = 0; i < WORKERS * ROUNDS; i++)
        if (load(private + 1 + i) != role * 1000 + i) zen_exit(7);
    if (!child) zen_exit(48);
    if (vor_wait(child, 0) != 48) zen_exit(8);
}
static void receive(word child) {
    word result = 123;
    if (vor_message_receive(child, &result, sizeof result, 1) != -4 || result != 123)
        zen_exit(9);
    zen_call(21, 100, 0);
    __builtin_unreachable();
}
static void wait_child(word child) {
    if (vor_wait(child, 0) != -4) zen_exit(33);
    zen_call(21, 101, 0);
    __builtin_unreachable();
}
static void interrupt_receive(void) {
    long child = vor_fork();
    if (child < 0) zen_exit(10);
    if (!child) {
        word value = 0;
        /* The parent's waiter must still exist when the child looks up
         * its numeric ID. No thread in this child has that ID. */
        struct vor_thread_usage t;
        while (!load(shared + 1)) { check_time(); zen_call(25, 0, 0); }
        if (vor_thread_usage(load(shared + 1), &t) != -3 ||
            vor_thread_usage(0, &t) || t.tid != 1) zen_exit(34);
        store(shared + 4, 1);
        if (vor_message_receive(parent, &value, 8, 1) != 8 || value != 723 ||
            vor_message_send(parent, &value, 8) != 8) zen_exit(11);
        zen_exit(49);
    }
    long thread = zen_call3(20, (word)receive, child, 16384);
    if (thread < 2) zen_exit(12);
    expect_state(thread, VOR_WAIT_IPC, deadline);
    long waiter = zen_call3(20, (word)wait_child, child, 16384);
    if (waiter <= thread) zen_exit(35);
    expect_state(waiter, VOR_WAIT_CHILD, deadline);
    store(shared + 1, waiter);
    wait_for(shared + 4, 1);
    if (vor_interrupt(waiter) || zen_call(22, waiter, 0)) zen_exit(36);
    word value = 723;
    if (vor_interrupt(thread) || zen_call(22, thread, 0) || vor_message_send(child, &value, 8) != 8)
        zen_exit(13);
    value = 0;
    if (vor_message_receive(child, &value, 8, 1) != 8 || value != 723 ||
        vor_wait(child, 0) != 49) zen_exit(14);
    static const char ok[] = "thread snapshots: child and IPC waits, process-local IDs passed\n";
    zen_write(ok, sizeof ok - 1);
}
static void many(long tables) {
    for (unsigned i = 0; i < CHILDREN; i++) {
        long id = vor_fork();
        if (id < 0) zen_exit(15);
        if (!id) {
            if (vor_parent() != parent || vor_table_pages() > tables ||
                load(private) != WORKERS * ROUNDS) zen_exit(16);
            store(private, i + 700);
            arrive(shared + 2);
            while (!load(shared + 3)) {
                long code = vor_shared_wait(shared + 3, 0, deadline);
                if (code && code != -11) zen_exit(17);
            }
            if (load(private) != i + 700) zen_exit(18);
            zen_exit(50 + i % 100);
        }
        if (i && id <= ids[i - 1]) zen_exit(19);
        ids[i] = id;
    }
    wait_for(shared + 2, CHILDREN);
    if (vor_fork() != -11 || load(private) != WORKERS * ROUNDS) zen_exit(20);
    /* Empty only the overflow PDPT, keeping a full first bank alive.
     * Refill it with new roots. Reused aliases must observe fresh COW
     * mappings even when an AP ran the previous occupants. */
    for (unsigned i = 511; i < CHILDREN; ++i) {
        if (vor_kill(ids[i], 9) || vor_wait(ids[i], 0) != 137) zen_exit(27);
    }
    for (unsigned i = 511; i < CHILDREN; ++i) {
        long id = vor_fork();
        if (!id) {
            if (load(private) != WORKERS * ROUNDS || vor_parent() != parent) zen_exit(28);
            store(private, i + 1800);
            arrive(shared + 2);
            while (!load(shared + 3)) {
                long code = vor_shared_wait(shared + 3, 0, deadline);
                if (code && code != -11) zen_exit(29);
            }
            if (load(private) != i + 1800) zen_exit(30);
            zen_exit(50 + i % 100);
        }
        if (id <= ids[i] || id <= ids[i - 1]) zen_exit(31);
        ids[i] = id;
    }
    wait_for(shared + 2, CHILDREN + CHILDREN - 511);
    if (vor_fork() != -11 || load(private) != WORKERS * ROUNDS) zen_exit(32);
    store(shared + 3, 1);
    if (vor_shared_wake(shared + 3, CHILDREN) < 0) zen_exit(21);
    for (unsigned i = CHILDREN; i-- > 0;)
        if (vor_wait(ids[i], 0) != 50 + i % 100) zen_exit(22);
    long last = vor_fork();
    if (!last) zen_exit(51);
    if (last <= ids[CHILDREN - 1] || vor_wait(last, 0) != 51) zen_exit(23);
}
void _start(void) {
    deadline = zen_uptime_ticks() + 6000;
    parent = zen_call(17, 0, 0);
    shared = (void *)vor_shared_map(PAGE, VOR_CHILD_WRITE);
    if ((long)shared < 1) zen_exit(24);
    peers();
    interrupt_receive();
    long tables = vor_table_pages();
    if (tables < 10 || tables > 14) zen_exit(25);
    many(tables);
    if (vor_shared_unmap(shared)) zen_exit(26);
    static const char ok[] = "520 children, directory reuse, threaded COW, interrupted receive and wait passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

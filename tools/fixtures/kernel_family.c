/* Distinct CR3s with the same virtual layout. Forty private 5 MiB copies
 * would exceed this guest's RAM even before accounting for page tables. */
#include "voryael.h"
typedef unsigned long word;
enum { PAGE = 4096, HEAP = 4 << 20, CHILDREN = 40, MAIL = 12 };
static volatile word local = 0x1122334455667788UL;
static long children[CHILDREN];
static unsigned stop, waitword;
static word deadline;
static volatile unsigned char *anon, *heap;
static unsigned *shared, *readonly;

static void check_time(void) {
    if (zen_uptime_ticks() > deadline) zen_exit(60);
}
static void store(unsigned *p, unsigned value) { __atomic_store_n(p, value, __ATOMIC_RELEASE); }
static unsigned load(unsigned *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static void peer(word arg) {
    if (arg == 0) {
        while (!load(&stop)) {
            long status = zen_call3(26, (word)&waitword, 0, deadline);
            if (status && status != -11) zen_exit(2);
        }
    } else {
        if (vor_message_receive(arg, (void *)anon, 8, 1) != -14) zen_exit(3);
    }
    zen_call(21, 33, 0);
    __builtin_unreachable();
}
static void exercise_overlap(long parent, long id, unsigned remote) {
    if (id == 0) {
        if (vor_parent() != parent || vor_pgrp() != parent || vor_session() != parent ||
            zen_call(17, 0, 0) <= parent || zen_call(24, 0, 0) != 1 || vor_uid() != 1000 ||
            vor_shared_pages() != 3 || load(readonly) != 41) zen_exit(4);
        if (vor_set_affinity(1u << remote) || vor_cpu() != remote) zen_exit(5);
        if (zen_call(38, 0, 0) != -13 || vor_connect(0, 123) != -13 ||
            zen_call3(30, (word)"denied", 6, 3) != -13 ||
            zen_call(3, (word)readonly, 64) != -14 || vor_kill(parent, 9) != -10)
            zen_exit(6);
        /* This includes a supervisor copy across two inherited heap pages. */
        if (zen_release((void *)(heap + PAGE - 1), 128) < 2 || heap[PAGE - 1] != 'V' ||
            zen_call3(41, (word)anon, PAGE, 3) || anon[0] != 19 || anon[PAGE] != 27)
            zen_exit(7);
        anon[0] = 65;
        if (zen_call(43, (word)anon + PAGE, PAGE) || anon[PAGE] || anon[2 * PAGE]) zen_exit(8);
        local = 59;
        store(shared, 1);
        while (!load(shared + 3)) {
            store(shared + 2, load(shared + 1));
            __asm__ volatile ("pause");
        }
        if (local != 59 || heap[PAGE] != 'o' || anon[0] != 65 ||
            vor_shared_unmap(shared) || vor_shared_pages() != 1) zen_exit(9);
        zen_exit(34);
    }
    if (id < 1 || vor_set_affinity(1) || vor_cpu()) zen_exit(10);
    while (!load(shared)) {
        check_time();
        long result = vor_wait(id, 1);
        if (result != -11) zen_exit(result > 0 ? result : 11);
    }
    unsigned seq = 0, overlap = 0;
    long start = zen_uptime_ticks();
    while (zen_uptime_ticks() - start < 30 && overlap < 3) {
        long tick = zen_uptime_ticks();
        unsigned replies = 0;
        do {
            store(shared + 1, ++seq);
            while (load(shared + 2) != seq && zen_uptime_ticks() == tick)
                __asm__ volatile ("pause");
            if (zen_uptime_ticks() != tick) break;
            ++replies;
        } while (replies < 128);
        if (replies == 128 && zen_uptime_ticks() == tick) ++overlap;
    }
    store(shared + 3, 1);
    if (!!remote != (overlap == 3)) zen_exit(12);
    if (vor_wait(id, 0) != 34 || vor_wait(id, 0) != -10 || local != 0x1122334455667788UL ||
        heap[PAGE - 1] || heap[PAGE] != 7 || zen_call3(41, (word)anon, PAGE, 3) ||
        anon[0] != 19 || anon[PAGE] != 27) zen_exit(13);
    static const char ok[] = "distinct roots: concurrent handshakes\n";
    static const char serial[] = "distinct roots: serialized control\n";
    if (remote) zen_write(ok, sizeof ok - 1); else zen_write(serial, sizeof serial - 1);
}
static void messages(long parent) {
    long id = vor_fork();
    word value;
    if (id == 0) {
        for (word i = 0; i < MAIL; ++i) {
            value = i + 81;
            if (vor_message_send(parent, &value, 8) != 8) zen_exit(14);
        }
        if (vor_message_send(parent, &value, 8) != -11) zen_exit(15);
        store(shared + 4, 1);
        if (vor_message_receive(parent, &value, 8, 1) != 8 || value != 319) zen_exit(16);
        /* Let the parent observe both threads blocked, then wake just the
         * remapper. A flag before receive cannot prove kernel admission. */
        long tid = zen_call3(20, (word)peer, parent, 16384);
        if (tid < 2 || vor_set_affinity(1) || vor_shared_wait(shared + 6, 0, deadline))
            zen_exit(22);
        if (zen_call4(40, (word)anon, PAGE, 3, 1) != (long)anon) zen_exit(23);
        store(shared + 7, 1);
        if (zen_call(28, tid, (word)&value) || value != 33 || anon[0] ||
            vor_message_receive(parent, (void *)anon, 8, 1) != 8 ||
            *(volatile word *)anon != 320) zen_exit(23);
        zen_exit(35);
    }
    if (id < 1 || vor_message_send(id, (void *)1, 8) != -14 ||
        vor_message_send(id, &value, 129) != -22) zen_exit(17);
    while (!load(shared + 4)) {
        check_time();
        long result = vor_wait(id, 1);
        if (result != -11) zen_exit(result > 0 ? result : 18);
    }
    if (vor_message_receive(id, &value, 4, 1) != -28 ||
        vor_message_receive(id, (void *)1, 8, 0) != -14) zen_exit(19);
    for (word i = 0; i < MAIL; ++i) {
        if (vor_message_receive(id, &value, 8, 0) != 8 || value != i + 81) zen_exit(20);
    }
    if (vor_message_receive(id, &value, 8, 0) != -11) zen_exit(21);
    value = 319;
    if (vor_message_send(id, &value, 8) != 8) zen_exit(24);
    struct vor_usage usage;
    do {
        check_time();
        if (vor_process_usage(id, &usage) || usage.state == VOR_TERMINATED) zen_exit(22);
    } while (usage.state != VOR_WAITING || usage.threads != 2);
    if (usage.messages || vor_shared_wake(shared + 6, 1) != 1) zen_exit(22);
    while (!load(shared + 7)) { check_time(); zen_call(25, 0, 0); }
    value = 320;
    if (vor_message_send(id, &value, 8) != 8 || vor_message_receive(id, &value, 8, 1) ||
        anon[0] != 19 ||
        vor_wait(id, 0) != 35 || vor_message_send(id, &value, 8) != -3) zen_exit(24);
    static const char ok[] = "parked receive revoked, replacement reused\n";
    zen_write(ok, sizeof ok - 1);
}
static void many(long parent) {
    for (unsigned i = 0; i < CHILDREN; ++i) {
        long id = vor_fork();
        if (!id) {
            if (i && vor_message_send(children[0], &i, sizeof i) != -13) zen_exit(25);
            word msg;
            heap[i * PAGE] = i + 63;
            if (vor_message_receive(parent, &msg, sizeof msg, 1) != 8 ||
                msg != i + 91 || heap[i * PAGE] != i + 63) zen_exit(26);
            __atomic_fetch_add(shared + 5, 1, __ATOMIC_SEQ_CST);
            zen_exit(100 + i);
        }
        if (id < 1 || (i && id <= children[i - 1])) zen_exit(27);
        children[i] = id;
    }
    if (vor_fork() != -11) zen_exit(28);
    for (unsigned i = 0; i < CHILDREN; ++i) {
        word msg = i + 91;
        if (vor_message_send(children[i], &msg, sizeof msg) != 8) zen_exit(29);
    }
    for (int i = CHILDREN - 1; i >= 0; --i) {
        if (vor_wait(children[i], 0) != 100 + i || heap[i * PAGE] != (unsigned char)(i + 6))
            zen_exit(30);
    }
    if (load(shared + 5) != CHILDREN) zen_exit(31);
}
void _start(void) {
    deadline = zen_uptime_ticks() + 3000;
    long parent = zen_call(17, 0, 0);
    unsigned mask = vor_affinity();
    if (parent < 1 || !mask || vor_parent() || vor_process_weight(0) != -22 ||
        vor_process_weight(2048) != 1024 || vor_process_weight(1024) != 2048) zen_exit(32);
    long tid = zen_call3(20, (word)peer, 0, 16384);
    if (tid < 2 || vor_fork() != -16) zen_exit(33);
    store(&stop, 1);
    store(&waitword, 1);
    zen_call(27, (word)&waitword, 1);
    if (zen_call(22, tid, 0)) zen_exit(34);
    heap = (void *)zen_heap_grow(HEAP);
    anon = (void *)zen_call4(40, 0, 16 * PAGE, 3, 0);
    shared = (void *)vor_shared_map(PAGE + 1, VOR_CHILD_WRITE);
    readonly = (void *)vor_shared_map(PAGE, VOR_CHILD_READ);
    if ((long)heap < 0 || (long)anon < 0 || (long)shared < 0 || (long)readonly < 0 ||
        vor_shared_pages() != 3 || vor_shared_map(0, VOR_CHILD_WRITE) != -22 ||
        vor_shared_unmap(shared + 1) != -22 || zen_call(42, (word)shared, PAGE) != -12 ||
        zen_call3(41, (word)readonly, PAGE, 3) != -12 || load(shared)) zen_exit(35);
    for (unsigned i = 0; i < HEAP / PAGE; ++i) heap[i * PAGE] = i + 6;
    store(readonly, 41);
    anon[0] = 19;
    anon[PAGE] = 27;
    if (zen_call3(41, (word)anon, PAGE, 0)) zen_exit(36);
    exercise_overlap(parent, vor_fork(), 31 - __builtin_clz(mask));
    if (vor_set_affinity(mask)) zen_exit(37);
    messages(parent);
    if (vor_set_affinity(mask)) zen_exit(38);
    many(parent);
    long id = vor_fork();
    if (!id) { store(readonly, 99); zen_exit(39); }
    if (id < 1 || vor_wait(id, 0) != 270 || load(readonly) != 41) zen_exit(40);
    id = vor_fork();
    if (!id) {
        word msg;
        vor_message_receive(parent, &msg, 8, 1);
        zen_exit(41);
    }
    if (id < 1 || vor_kill(id, 1) != -22 || vor_kill(id, 9) || vor_kill(id, 9) != -3 ||
        vor_wait(id, 0) != 137 || vor_wait(id, 1) != -10) zen_exit(42);
    if (vor_shared_unmap(shared) || vor_shared_unmap(readonly) || vor_shared_pages()) zen_exit(43);
    static const char ok[] = "40 children, private COW, inherited segments, IPC and wait passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

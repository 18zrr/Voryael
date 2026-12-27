/* Private ELF compatibility process. All descriptors belong to this launch.
 * The helper only runs after the main thread has entered a blocking call. */
#include "zenith.h"
typedef unsigned long word;
struct pollfd { int fd; short events, revents; };
struct iovec { void *base; word len; };
static unsigned char stack[16384] __attribute__((aligned(16)));
static unsigned live, entered, operation;
static volatile unsigned caught, nested;
static int ev, spare, pair[2];
static word mapped, value, canary;
static struct pollfd watch;
static struct iovec vec;
static const word delay[] = {0, 30000000};
enum { RAISE = 1, REUSE, REPLACE, PROTECT, CHANGE_IOV, CHANGE_WATCH, INTERRUPT, CLEAR, CLOSE,
        REQUEUE, ROBUST, REPLACE_SLEEP, CHANGE_SET };
static unsigned from, to, ack, done;
struct mutex { unsigned owner, pad; word next; };
static struct mutex locks[4];
static word robust[3];

__attribute__((noreturn)) static void stop(unsigned status) {
    zen_call(231, status, 0);
    __builtin_unreachable();
}

static long call6(word nr, word a, word b, word c, word d, word e, word f) {
    register word r10 __asm__("r10") = d;
    register word r8 __asm__("r8") = e;
    register word r9 __asm__("r9") = f;
    long result;
    __asm__ volatile ("syscall" : "=a"(result) : "0"(nr), "D"(a), "S"(b), "d"(c),
                      "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "cc", "memory");
    return result;
}

__attribute__((naked)) static void restore(void) {
    __asm__ volatile ("mov $15,%eax; syscall; ud2");
}

static void handler(int sig) {
    if (sig == 12) { ++nested; return; }
    if (sig != 10 || caught != nested) stop(2);
    ++caught;
    if (zen_call(200, 1, 12) || caught != nested) stop(3);
}

static void worker(void) {
    while (!__atomic_load_n(&entered, __ATOMIC_ACQUIRE)) zen_call(24, 0, 0);
    if (zen_call(35, (word)delay, 0)) stop(4);
    word data = 42;
    switch (operation) {
    case RAISE:
        if (zen_call3(1, ev, (word)&data, 8) != 8) stop(5);
        break;
    case CHANGE_SET:
        *(volatile word *)mapped = 1UL << spare;
        if (zen_call3(1, ev, (word)&data, 8) != 8) stop(127);
        break;
    case REUSE:
        if (zen_call(33, spare, ev) != ev) stop(6);
        break;
    case REPLACE:
        if (call6(9, mapped, 4096, 3, 0x32, -1, 0) != (long)mapped) stop(7);
        break;
    case PROTECT:
        if (zen_call3(10, mapped, 4096, 1)) stop(8);
        break;
    case CHANGE_IOV:
        vec.base = &canary;
        if (zen_call3(1, pair[1], (word)&data, 8) != 8) stop(9);
        break;
    case CHANGE_WATCH:
        watch.fd = spare;
        watch.events = 0;
        if (zen_call3(1, ev, (word)&data, 8) != 8) stop(10);
        break;
    case INTERRUPT:
        if (zen_call3(234, 1, 1, 10)) stop(11);
        break;
    case CLEAR:
        if (zen_call(218, mapped, 0) <= 1) stop(12);
        if (call6(9, mapped, 4096, 3, 0x32, -1, 0) != (long)mapped) stop(13);
        *(volatile word *)mapped = 0x12345678;
        if (zen_call3(1, ev, (word)&data, 8) != 8) stop(14);
        break;
    case CLOSE:
        if (zen_call(3, pair[1], 0)) stop(15);
        break;
    case REQUEUE:
        if (call6(202, (word)&from, 137, 0, 0, 0, 4)) stop(56);
        __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
        break;
    case ROBUST: {
        unsigned tid = zen_call(186, 0, 0);
        for (int i = 0; i < 4; ++i) {
            locks[i].owner = (i == 1 ? 1 : tid) | 0x80000000U;
            locks[i].next = i < 2 ? (word)&locks[i+1].next : (word)&locks[i].next;
        }
        robust[0] = (word)&locks[0].next;
        robust[1] = -8L;
        robust[2] = (word)&locks[3].next;
        // The third node has a self-cycle and a PI tag. Skip it but
        // process the pending mutex even when traversal is cut short.
        locks[1].next |= 1;
        if (zen_call(273, (word)robust, 24)) stop(57);
        __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
        while (!__atomic_load_n(&ack, __ATOMIC_ACQUIRE)) zen_call(24, 0, 0);
        break;
    }
    case REPLACE_SLEEP:
        if (call6(9, mapped, 4096, 3, 0x32, -1, 0) != (long)mapped) stop(58);
        *(volatile word *)mapped = 0x1234;
        if (zen_call3(234, 1, 1, 10)) stop(59);
        break;
    default: stop(16);
    }
    zen_call(60, 0, 0);
    __builtin_unreachable();
}

static long start(unsigned op) {
    operation = op;
    entered = 0;
    live = 1;
    register word r10 __asm__("r10") = (word)&live;
    long tid;
    __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                      : "=a"(tid) : "0"(56L), "D"(0x210f00L), "S"(stack+sizeof stack),
                        "d"(worker), "r"(r10) : "rcx", "r11", "cc", "memory");
    if (tid <= 1) stop(17);
    __atomic_store_n(&entered, 1, __ATOMIC_RELEASE);
    return tid;
}

static void join(void) {
    while (__atomic_load_n(&live, __ATOMIC_ACQUIRE)) {
        long rc = zen_call4(202, (word)&live, 128, 1, 0);
        if (rc && rc != -11) stop(18);
    }
}

static void mutexes(void) {
    word head = ~0UL, len = 0;
    if (zen_call(273, (word)robust, 23) != -22 || zen_call(273, -1, 24) != -14 ||
        zen_call3(274, 0, (word)&head, -1) != -14 || head != ~0UL ||
        zen_call3(274, 0, (word)&head, (word)&len) || head || len != 24) stop(60);
    start(REQUEUE);
    if (call6(202, (word)&from, 132, 0, 1, (word)&to, 1) != -11 ||
        call6(202, (word)&from, 131, 0, 1, (word)&from, 0) != -22 ||
        call6(202, (word)&from, 131, 0, 1, (word)&to+1, 0) != -22 ||
        call6(202, (word)&from, 131, 0, 1, -4L, 0) != -14) stop(61);
    long rc;
    do {
        rc = call6(202, (word)&from, 132, 0, 1, (word)&to, 0);
        if (!rc) zen_call(24, 0, 0);
    } while (!rc);
    if (rc != 1 || zen_call3(202, (word)&from, 129, 1) ||
        call6(202, (word)&to, 138, 1, 0, 0, 2) ||
        call6(202, (word)&to, 131, 0, 1, (word)&from, 0) != 1 ||
        call6(202, (word)&from, 138, 1, 0, 0, 4) != 1) stop(62);
    join();
    if (!__atomic_exchange_n(&done, 0, __ATOMIC_ACQ_REL)) stop(63);
    // Move the waiter onto the second word before comparing its old
    // value. Invalid operations and a false comparison must leave it there.
    start(REQUEUE);
    do {
        rc = call6(202, (word)&from, 132, 0, 1, (word)&to, 0);
        if (!rc) zen_call(24, 0, 0);
    } while (!rc);
    if (rc != 1 || call6(202, (word)&from, 133, 1, 1, (word)&to, 0x60000000) != -38 ||
        call6(202, (word)&from, 133, 1, 1, (word)&to, 0x80020000) != -22 ||
        call6(202, (word)&from, 133, 1, 1, (word)&to+1, 0) != -22 ||
        call6(202, (word)&from, 133, 1, 1, -4L, 0) != -14 ||
        call6(202, (word)&from, 133, 1, 1, (word)&to, 0x10fff001) || to != ~0U ||
        call6(202, (word)&from, 133, 1, 1, (word)&to, 0x12001000) != 1 || to) stop(145);
    join();
    if (!__atomic_exchange_n(&done, 0, __ATOMIC_ACQ_REL)) stop(146);
    static const char wake_ok[] = "ELF: atomic futex operation and signed conditional wake passed\n";
    zen_call3(1, 1, (word)wake_ok, sizeof wake_ok - 1);
    long tid = start(ROBUST);
    while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE)) zen_call(24, 0, 0);
    if (zen_call3(274, tid, (word)&head, (word)&len) || head != (word)robust || len != 24) stop(64);
    __atomic_store_n(&ack, 1, __ATOMIC_RELEASE);
    rc = zen_call4(202, (word)&locks[0], 128, tid | 0x80000000U, 0);
    if (rc && rc != -11) stop(65);
    join();
    if (locks[0].owner != 0xc0000000U) stop(66);
    if (locks[1].owner != 0x80000001U) stop(70);
    if (locks[2].owner != (tid | 0x80000000U)) stop(71);
    if (locks[3].owner != 0xc0000000U) stop(72);
    if (zen_call3(274, tid, (word)&head, (word)&len) != -3) stop(73);
    static const char ok[] = "ELF: futex requeue, robust owner death and pending lock passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static word alt, outer;
static volatile unsigned onstack;

static void stacked(int sig) {
    word info[3], mask;
    word sp = (word)&info;
    if (sig != 14 || sp < alt || sp >= alt + 16384 ||
        zen_call(131, 0, sp) || info[0] != alt || info[1] != 1 || info[2] != 16384 ||
        zen_call(131, sp, 0) != -1 || zen_call4(14, 0, 0, (word)&mask, 8) ||
        (mask & (1 << 13))) stop(46);
    if (!onstack) {
        outer = sp;
        ++onstack;
        if (zen_call(200, 1, 14) || onstack != 2 || info[1] != 1) stop(47);
    } else {
        if (onstack != 1 || sp + 128 >= outer) stop(48);
        ++onstack;
    }
}

static void signal_stack(void) {
    word stack[3], action[] = {(word)stacked, 0x4c000000, (word)restore, 0};
    alt = call6(9, 0, 16384, 3, 0x22, -1, 0);
    if ((long)alt < 0 || zen_call(131, 0, (word)stack) || stack[1] != 2) stop(49);
    stack[0] = alt;
    stack[1] = 0;
    stack[2] = 1024;
    if (zen_call(131, (word)stack, 0) != -12) stop(50);
    stack[2] = 16384;
    if (zen_call(131, (word)stack, ~0UL) != -14 ||
        zen_call(131, (word)stack, (word)stack) || stack[1] != 2 ||
        zen_call4(13, 14, (word)action, 0, 8) || zen_call(62, 0, 14) || onstack != 2 ||
        zen_call(131, 0, (word)stack) || stack[1] || stack[0] != alt) stop(51);
    // Replacing a single page invalidates the entire saved stack grant.
    if (call6(9, alt + 4096, 4096, 3, 0x32, -1, 0) != (long)alt + 4096 ||
        zen_call(131, 0, (word)stack) || stack[1] != 2 || zen_call(11, alt, 16384)) stop(52);
    action[0] = (word)handler;
    action[1] = 0x84000000;
    if (zen_call4(13, 12, (word)action, 0, 8) || zen_call(62, 1, 12) ||
        zen_call4(13, 12, 0, (word)action, 8) || action[0] || nested != 6) stop(53);
    static const char ok[] = "ELF: pause, mask restoration and nested alternate signal stack passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void signals(void) {
    word action[] = {(word)handler, 0x04000000, (word)restore, 0};
    word mask = 1 << 9, empty = 0, now = 0;
    if (zen_call4(13, 10, (word)action, 0, 8) || zen_call4(13, 12, (word)action, 0, 8) ||
        zen_call4(14, 2, (word)&mask, 0, 8) || zen_call(62, 1, 10)) stop(19);
    if (call6(271, 0, 0, (word)delay, (word)&empty, 4, 0) != -22 ||
        call6(271, 0, 0, (word)delay, -1, 8, 0) != -14 || caught) stop(20);
    if (call6(271, 0, 0, (word)delay, (word)&empty, 8, 0) != -4 || nested != 1 ||
        zen_call4(14, 0, 0, (word)&now, 8) || now != mask) stop(21);
    if (call6(271, 0, 0, (word)delay, (word)&empty, 8, 0) ||
        zen_call4(14, 0, 0, (word)&now, 8) || now != mask) stop(22);
    start(INTERRUPT);
    if (call6(271, 0, 0, 0, (word)&empty, 8, 0) != -4 || nested != 2 ||
        zen_call4(14, 0, 0, (word)&now, 8) || now != mask) stop(23);
    join();
    if (zen_call4(14, 2, (word)&empty, 0, 8)) stop(24);
    start(INTERRUPT);
    if (zen_call3(0, ev, (word)&value, 8) != -4 || caught != 3 || nested != 3) stop(25);
    join();
    start(INTERRUPT);
    if (zen_call(34, 0, 0) != -4 || caught != 4 || nested != 4) stop(54);
    join();
    if (zen_call4(14, 2, (word)&mask, 0, 8) || zen_call(62, 1, 10) ||
        zen_call(130, (word)&empty, 4) != -22 || zen_call(130, ~0UL, 8) != -14 ||
        zen_call(130, (word)&empty, 8) != -4 || caught != 5 || nested != 5 ||
        zen_call4(14, 2, (word)&empty, (word)&now, 8) || now != mask) stop(55);
    signal_stack();
    word duration[] = {2, 0}, left[] = {9, 9};
    action[0] = (word)handler;
    if (zen_call4(13, 12, (word)action, 0, 8)) stop(67);
    nested = caught;
    start(INTERRUPT);
    if (zen_call(35, (word)duration, (word)left) != -4 || left[0] >= 2 ||
        left[1] >= 1000000000 || !(left[0] | left[1]) || caught != 6 || nested != 6) stop(68);
    join();
    start(REPLACE_SLEEP);
    if (zen_call4(230, 1, 0, (word)duration, mapped) != -14 ||
        *(volatile word *)mapped != 0x1234 || caught != 7 || nested != 7) stop(69);
    join();
}

/* Leave the ring four bytes short of its end. Both fragments must be
 * preflighted even on the single-thread, single-buffer RSP0 path. */
static void wrapped(void) {
    int fds[2];
    static unsigned char scratch[4096];
    long base = call6(9, 0, 8192, 3, 0x22, -1, 0);
    if (base < 0 || zen_call(293, (word)fds, 0x800)) stop(39);
    if (zen_call3(1, fds[1], (word)scratch, 4092) != 4092 ||
        zen_call3(0, fds[0], (word)scratch, 4092) != 4092) stop(40);
    unsigned *cross = (void *)(base + 4092);
    cross[0] = 1234;
    cross[1] = 5678;
    if (zen_call3(10, base+4096, 4096, 0) ||
        zen_call3(1, fds[1], (word)cross, 8) != -14 ||
        zen_call3(0, fds[0], (word)scratch, 8) != -11) stop(41);
    if (zen_call3(10, base+4096, 4096, 1) ||
        zen_call3(1, fds[1], (word)cross, 8) != 8) stop(42);
    cross[0] = 99;
    if (zen_call3(0, fds[0], (word)cross, 8) != -14 || cross[0] != 99 ||
        zen_call3(0, fds[0], ~0UL, 8) != -14) stop(43);
    if (zen_call3(10, base+4096, 4096, 3)) stop(44);
    cross[1] = 88;
    if (zen_call3(0, fds[0], (word)cross, 8) != 8 ||
        cross[0] != 1234 || cross[1] != 5678 || zen_call(11, base, 8192) ||
        zen_call(3, fds[0], 0) || zen_call(3, fds[1], 0)) stop(45);
}

struct event { unsigned flags; word tag; } __attribute__((packed));
static long control(int ep, int op, int fd, unsigned flags, word tag) {
    struct event e = {flags, tag};
    return zen_call4(233, ep, op, fd, op == 2 ? ~0UL : (word)&e);
}
static long next(int ep, struct event *events, int nr, int timeout) {
    return zen_call4(232, ep, (word)events, nr, timeout);
}

static word split_count(int fd) {
    word data = ~0UL;
    struct iovec pieces[] = {{(void *)-1L, 0}, {&data, 3}, {(void *)-1L, 5}};
    if (zen_call3(19, fd, (word)pieces, 3) != -14 || data != ~0UL) stop(98);
    pieces[2].base = (char *)&data + 3;
    if (zen_call3(19, fd, (word)pieces, 3) != 8) stop(99);
    return data;
}

static void many_events(int ep) {
    enum { N = 256 };
    int fds[N];
    struct event rows[13];
    // Queue in reverse order, remove queued watches on final close, then
    // consume with short reads. No reordered, duplicate or stale records.
    for (unsigned i = 0; i < N; ++i) {
        fds[i] = zen_call(290, 0, 0);
        if (fds[i] < 0 || control(ep, 1, fds[i], 1 | (1u << 31), i)) stop(100);
    }
    for (int i = N - 1; i >= 0; --i) {
        word v = 1UL + i;
        if (zen_call3(1, fds[i], (word)&v, 8) != 8) stop(101);
    }
    for (int i = 0; i < N; i += 2) if (zen_call(3, fds[i], 0)) stop(102);
    for (int i = N - 1; i > 0;) {
        long n = next(ep, rows, 13, 0);
        if (n != (i >= 25 ? 13 : (i+1)/2)) stop(103);
        for (long j = 0; j < n; ++j, i -= 2) {
            if (rows[j].flags != 1 || rows[j].tag != (word)i ||
                split_count(fds[i]) != (word)i + 1 || zen_call(3, fds[i], 0)) stop(104);
        }
    }
    if (next(ep, rows, 1, 0)) stop(105);
}

static void alias_queues(int ep) {
    enum { N = 511 };
    int fds[N], other = zen_call(291, 0, 0);
    int counter = zen_call(290, 1, 0);
    static struct event rows[N + 1];
    if (counter < 0 || other < 0 || control(ep, 1, spare, 1, N) ||
        control(other, 1, spare, 1, N)) stop(128);
    for (unsigned i = 0; i < N; ++i) {
        fds[i] = zen_call(32, counter, 0);
        if (fds[i] < 0 || control(ep, 1, fds[i], i & 1 ? 4 : 1, i) ||
            control(other, 1, fds[i], 1, i)) stop(129);
    }
    // Both queues share a full watch budget. Draining the counter prunes
    // only read interests, leaving the writable aliases in FIFO order.
    if (control(ep, 1, ev, 1, 1) != -28 || split_count(counter) != 1 ||
        next(ep, rows, N + 1, 0) != 1 + N / 2 || rows[0].tag != N) stop(130);
    for (unsigned i = 1; i < N; i += 2)
        if (rows[1 + i / 2].tag != i || rows[1 + i / 2].flags != 4) stop(131);
    if (next(other, rows, N + 1, 0) != 1 || rows[0].tag != N) stop(132);
    for (int i = 0; i < N; ++i) if (zen_call(3, fds[i], 0)) stop(133);
    word one = 1;
    if (zen_call3(1, counter, (word)&one, 8) != 8 ||
        next(other, rows, N + 1, 0) != N + 1 || rows[0].tag != N) stop(134);
    for (unsigned i = 0; i < N; ++i) if (rows[i + 1].tag != i) stop(135);
    if (zen_call(3, counter, 0) || next(ep, rows, N + 1, 0) != 1 || rows[0].tag != N ||
        next(other, rows, N + 1, 0) != 1 || rows[0].tag != N ||
        control(ep, 3, spare, 0, 0) || next(ep, rows, 1, 0) ||
        control(ep, 2, spare, 0, 0) || control(ep, 1, ev, 1, 5) ||
        control(ep, 2, ev, 0, 0) || zen_call(3, other, 0)) stop(136);
    static const char ok[] = "ELF: 1024 watches, alias drain, final close and quota recovery passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void timers(int ep) {
    struct event row;
    word spec[4] = {0, 0, 0, 25000000}, old[4], count = 0;
    long t = zen_call(283, 1, 0x80800);
    if (t < 0 || zen_call(72, t, 1) != 1 || zen_call(283, 3, 0) != -22 ||
        zen_call(283, 1, 4) != -22 || zen_call3(0, t, (word)&count, 8) != -11 ||
        zen_call3(0, t, (word)&count, 4) != -22 || control(ep, 1, t, 1, 94)) stop(90);
    if (zen_call4(286, t, 0, (word)spec, ~0UL) != -14 ||
        zen_call(287, t, (word)old) || old[2] || old[3] ||
        zen_call4(286, t, 0, (word)spec, (word)spec) || spec[3] ||
        next(ep, &row, 1, -1) != 1 || row.tag != 94 || row.flags != 1) stop(91);
    if (zen_call3(0, t, ~0UL, 8) != -14 || next(ep, &row, 1, 0) != 1 ||
        split_count(t) != 1 || next(ep, &row, 1, 0)) stop(92);
    long dup = zen_call(32, t, 0);
    spec[3] = 1000000000;
    if (dup < 0 || zen_call4(286, t, 0, (word)spec, 0) != -22) stop(93);
    // A past monotonic absolute deadline must account for multiple misses.
    spec[1] = 5000000;
    spec[3] = 1;
    if (zen_call4(286, dup, 1, (word)spec, 0) || zen_call(3, t, 0) ||
        next(ep, &row, 1, 1000) != 1 || row.tag != 94 ||
        zen_call(287, dup, (word)old) || old[1] != spec[1] || old[2] ||
        !old[3] || old[3] > spec[1] ||
        zen_call(35, (word)delay, 0) || zen_call3(0, dup, (word)&count, 8) != 8 || count < 6)
        stop(94);
    spec[1] = spec[3] = 0;
    if (zen_call4(286, dup, 0, (word)spec, (word)old) || old[1] != 5000000 ||
        next(ep, &row, 1, 40) || zen_call3(72, dup, 4, 0)) stop(95);
    spec[3] = 20000000;
    if (zen_call4(286, dup, 0, (word)spec, 0) || zen_call3(0, dup, (word)&count, 8) != 8 ||
        count != 1 || next(ep, &row, 1, 0)) stop(96);
    struct pollfd p = {dup, 1, 0};
    if (zen_call4(286, dup, 0, (word)spec, 0) || zen_call3(7, (word)&p, 1, -1) != 1 ||
        p.revents != 1 || zen_call4(286, dup, 0, (word)spec, 0) || zen_call(3, dup, 0) ||
        next(ep, &row, 1, 35)) stop(97);
    // Starting at UNIX second one yields exactly floor(now) expirations,
    // even for periods before the machine booted.
    word before[2], after[2], from_epoch[] = {1, 0, 1, 0};
    t = zen_call(283, 0, 0x800);
    if (t < 0 || zen_call(228, 0, (word)before) || before[0] < 1000 ||
        control(ep, 1, t, 1, 100) || zen_call4(286, t, 1, (word)from_epoch, 0) ||
        next(ep, &row, 1, 0) != 1 || row.tag != 100) stop(106);
    count = split_count(t);
    if (zen_call(228, 0, (word)after) || count < before[0] || count > after[0] ||
        zen_call(3, t, 0)) stop(107);
}

static void event_queues(void) {
    enum { ONCE = 1u << 30, EDGE = 1u << 31 };
    struct event rows[2];
    long ep = zen_call(291, 0x80000, 0);
    long other = zen_call(213, 1, 0);
    if (ep < 0 || other < 0 || zen_call(72, ep, 1) != 1 || zen_call(291, 1, 0) != -22 ||
        zen_call(213, 0, 0) != -22 || control(ep, 1, ep, 1, 0) != -22 ||
        control(ep, 1, other, 1, 0) != -95 || control(ep, 1, 1, 1, 0) != -1 ||
        control(ep, 2, ev, 0, 0) != -2 || control(ep, 3, ev, 1, 0) != -2 ||
        next(ep, rows, 0, 0) != -22 || next(ep, rows, 1, 0)) stop(74);
    if (control(ep, 1, ev, ONCE | 1, ~42UL) || control(ep, 1, ev, 1, 0) != -17 ||
        control(other, 1, ev, EDGE | 1, 2)) stop(75);
    // An empty queue must reject a missing output page before sleeping.
    if (next(ep, (void *)~0UL, 1, 1000) != -14 ||
        next(ep, (void *)(mapped + 4084), 2, 1000) != -14) stop(126);
    start(RAISE);
    if (next(ep, rows, 2, 1000) != 1 ||
        rows[0].flags != 1 || rows[0].tag != ~42UL || next(ep, rows, 1, 0)) stop(76);
    join();
    if (next(other, rows, 1, 0) != 1 || rows[0].tag != 2 || next(other, rows, 1, 0) ||
        control(ep, 3, ev, 1, 3) || control(ep, 1, spare, 1, 4)) stop(77);
    struct pollfd p = {ep, 1, 0};
    if (zen_call3(7, (word)&p, 1, 0) != 1 || p.revents != 1) stop(78);
    for (unsigned i = 0; i < 10; ++i) {
        if (next(ep, rows, 1, 0) != 1 || rows[0].tag != 3 + i % 2) stop(79);
    }
    // A failed copy spanning two pages must preserve both queue positions.
    if (next(ep, (void *)(mapped + 4084), 2, 0) != -14 ||
        next(ep, rows, 2, 0) != 2 || rows[0].tag != 3 || rows[1].tag != 4 ||
        control(ep, 2, spare, 0, 0) || control(ep, 2, ev, 0, 0)) stop(80);
    word one = 1;
    if (zen_call3(1, ev, (word)&one, 8) != 8 || next(other, rows, 1, 0) != 1 ||
        next(other, rows, 1, 0) || zen_call3(0, ev, (word)&value, 8) != 8 ||
        value != 43 || zen_call(3, other, 0)) stop(81);
    // A registration survives closing its numeric descriptor while a dup
    // owns the old description. Reuse must permit an unrelated registration.
    int fd = zen_call(290, 1, 0), dup = zen_call(32, fd, 0);
    if (fd < 0 || dup < 0 || control(ep, 1, fd, 1, 5) || zen_call(3, fd, 0) ||
        zen_call(290, 1, 0) != fd || control(ep, 1, fd, 1, 6) ||
        next(ep, rows, 2, 0) != 2 || rows[0].tag != 5 || rows[1].tag != 6 ||
        zen_call(3, dup, 0) || next(ep, rows, 2, 0) != 1 || rows[0].tag != 6 ||
        zen_call(3, fd, 0) || next(ep, rows, 2, 0)) stop(82);
    int fds[2], bytes = 0;
    if (zen_call(22, (word)fds, 0) || zen_call(72, fds[1], 1032) != 4096 ||
        control(ep, 1, fds[0], EDGE | 1, 7) || zen_call3(1, fds[1], (word)&one, 8) != 8 ||
        zen_call3(16, fds[0], 0x541b, (word)&bytes) || bytes != 8 ||
        zen_call3(0, fds[0], (word)&value, 8) != 8 || next(ep, rows, 2, 0) ||
        zen_call(3, fds[1], 0) || next(ep, rows, 2, 0) != 1 || rows[0].flags != 16 ||
        rows[0].tag != 7 || zen_call(3, fds[0], 0)) stop(83);
    start(REPLACE);
    if (next(ep, (void *)mapped, 1, -1) != -14) stop(84);
    join();
    word mask = 1 << 9, empty = 0, after;
    if (zen_call4(14, 2, (word)&mask, 0, 8) || zen_call(62, 1, 10) ||
        call6(281, ep, (word)rows, 2, -1, (word)&empty, 4) != -22 ||
        call6(281, ep, (word)rows, 2, -1, (word)&empty, 8) != -4 ||
        caught != 8 || nested != 8 || call6(441, ep, (word)rows, 1, (word)delay, (word)&empty, 8) ||
        zen_call4(14, 2, (word)&empty, (word)&after, 8) || after != mask) stop(85);
    timers(ep);
    many_events(ep);
    alias_queues(ep);
    if (zen_call(3, ep, 0)) stop(86);
    static const char burst[] = "ELF: 256 watches, split counters and realtime overruns passed\n";
    zen_call3(1, 1, (word)burst, sizeof burst - 1);
    static const char ok[] = "ELF: epoll level, edge, one-shot, aliases, timerfd and signal masks passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

#include "kernel_select.h"

static void synchronous_signals(void) {
    word both = (1 << 9) | (1 << 11), first = 1 << 9, second = 1 << 11;
    word zero[2] = {0}, bad[2] = {0, 1000000000}, pending, prior, after;
    int info[32];
    for (unsigned i = 0; i < 32; ++i) info[i] = -1;
    if (zen_call4(14, 2, (word)&both, (word)&prior, 8) || prior ||
        zen_call4(128, (word)&both, 0, (word)zero, 4) != -22 ||
        zen_call4(128, (word)&both, 0, (word)bad, 8) != -22 ||
        zen_call4(128, ~0UL, 0, 0, 8) != -14 ||
        zen_call4(128, (word)&both, 0, (word)zero, 8) != -11) stop(137);
    if (zen_call(200, 1, 12) || zen_call(200, 1, 12) || zen_call(62, 1, 10) ||
        zen_call4(128, (word)&both, ~0UL, (word)zero, 8) != -14 ||
        zen_call(127, (word)&pending, 8) || pending != both) stop(138);
    if (zen_call4(128, (word)&both, (word)info, (word)zero, 8) != 10 ||
        info[0] != 10 || info[1] || info[2] || info[3] || info[4] != 1 ||
        info[5] != zen_call(102, 0, 0)) stop(139);
    for (unsigned i = 6; i < 32; ++i) if (info[i]) stop(140);
    if (zen_call4(128, (word)&first, 0, (word)zero, 8) != -11 ||
        zen_call4(128, (word)&second, (word)info, 0, 8) != 12 ||
        info[0] != 12 || info[2] != -6 || zen_call(127, (word)&pending, 8) || pending ||
        zen_call4(128, (word)&both, 0, (word)delay, 8) != -11) stop(141);
    start(INTERRUPT);
    if (zen_call4(128, (word)&both, (word)info, 0, 8) != 10 ||
        info[0] != 10 || info[2] != -6 || caught != 9 || nested != 9) stop(142);
    join();
    start(REPLACE);
    if (zen_call4(128, (word)&both, mapped, 0, 8) != -14 || *(volatile word *)mapped ||
        zen_call4(14, 2, (word)&prior, (word)&after, 8) || after != both) stop(143);
    join();
    start(INTERRUPT);
    if (zen_call4(128, (word)&second, 0, 0, 8) != -4 || caught != 10 || nested != 10) stop(144);
    join();
    static const char ok[] = "ELF: synchronous signal wait, sender, timeout and revocation passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    wrapped();
    ev = zen_call(290, 0, 0);
    spare = zen_call(290, 9, 0);
    mapped = call6(9, 0, 4096, 3, 0x22, -1, 0);
    if (ev < 0 || spare < 0 || (long)mapped < 0 || zen_call(22, (word)pair, 0)) stop(26);
    signals();
    mutexes();
    event_queues();
    select_masks();
    synchronous_signals();
    start(RAISE);
    if (zen_call3(0, ev, (word)&value, 8) != 8 || value != 42) stop(27);
    join();
    start(REPLACE);
    if (zen_call3(0, ev, mapped, 8) != -14 || *(volatile word *)mapped) stop(28);
    join();
    start(PROTECT);
    if (zen_call3(0, ev, mapped, 8) != -14 || zen_call3(10, mapped, 4096, 3)) stop(29);
    join();
    vec = (struct iovec){ &value, 8 };
    canary = 99;
    value = 0;
    start(CHANGE_IOV);
    if (zen_call3(19, pair[0], (word)&vec, 1) != 8 || value != 42 || canary != 99) stop(30);
    join();
    watch = (struct pollfd){ ev, 1, 0 };
    start(CHANGE_WATCH);
    if (zen_call3(7, (word)&watch, 1, 1000) != 1 || watch.revents != 1 ||
        watch.fd != spare || watch.events || zen_call3(0, ev, (word)&value, 8) != 8) stop(31);
    join();
    start(REUSE);
    if (zen_call3(0, ev, (word)&value, 8) != -9) stop(32);
    join();
    if (zen_call(3, ev, 0)) stop(33);
    ev = zen_call(290, 0, 0);
    watch = (struct pollfd){ ev, 1, 0 };
    start(REUSE);
    if (zen_call3(7, (word)&watch, 1, -1) != 1 || watch.revents != 32) stop(34);
    join();
    if (zen_call(3, ev, 0) || zen_call3(0, spare, (word)&value, 8) != 8 || value != 9) stop(35);
    ev = zen_call(290, 0, 0);
    start(CLOSE);
    if (zen_call3(0, pair[0], (word)&value, 8) != 0) stop(36);
    join();
    long tid = start(CLEAR);
    if (zen_call3(0, ev, (word)&value, 8) != 8) stop(37);
    while (zen_call(200, tid, 0) == 0) zen_call(24, 0, 0);
    if (*(volatile word *)mapped != 0x12345678 || zen_call(11, mapped, 4096)) stop(38);
    static const char ok[] = "ELF: blocking pipes, eventfd, ppoll, nested signals and revocation passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
    stop(0);
}

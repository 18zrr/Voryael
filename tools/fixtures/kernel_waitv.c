/* The helper requeues the first key as a rendezvous: it cannot perform
 * the test action until every element is parked. No timing assumptions. */
#include "zenith.h"
typedef unsigned long word;
struct entry { word value, address; unsigned flags, reserved; };
static struct entry rows[128];
static unsigned keys[129], live, operation, caught;
static word left, right;
static unsigned char stack[16384] __attribute__((aligned(16)));
enum { LAST, ALIAS, PRIVATE, DUPLICATE, MOVE, WAKE_OP, INTERRUPT, REVOKE };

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

static long waitv(unsigned n, const word *deadline, unsigned clock) {
    return call6(449, (word)rows, n, 0, (word)deadline, clock, 0);
}

static long wake(word addr) { return zen_call3(202, addr, 129, 128); }

__attribute__((naked)) static void restore(void) {
    __asm__ volatile ("mov $15,%eax; syscall; ud2");
}

static void handler(int sig) {
    if (sig != 10) stop(1);
    ++caught;
}

static void helper(void) {
    long n;
    do {
        n = call6(202, (word)keys, 132, 0, 1, (word)&keys[128], 0);
        if (!n) zen_call(24, 0, 0);
    } while (!n);
    if (n != 1 || wake((word)keys)) stop(2);
    // The kernel must never revisit this input after parking.
    rows[127].address = ~0UL;
    switch (operation) {
    case LAST:
        if (call6(202, (word)&keys[127], 138, 1, 0, 0, 0x80) != 1) stop(3);
        break;
    case ALIAS:
        if (wake(left) || zen_call3(202, right + 4, 1, 1) ||
            zen_call3(202, right, 1, 1) != 1) stop(4);
        break;
    case PRIVATE:
        if (zen_call3(202, left, 1, 1) || wake(right) || wake(left) != 1) stop(5);
        break;
    case DUPLICATE:
        if (zen_call3(202, right, 1, 8) != 1) stop(6);
        break;
    case MOVE:
        if (call6(202, left, 3, 0, 1, right + 4, 0) != 1 ||
            zen_call3(202, right, 1, 1) || zen_call3(202, left + 4, 1, 1) != 1) stop(7);
        break;
    case WAKE_OP:
        // Both words match but belong to one vector. Add one to the
        // second word and wake it conditionally on its old value of zero.
        if (call6(202, (word)&keys[9], 133, 1, 1, (word)&keys[10], 0x10001000) != 1 ||
            keys[10] != 1) stop(8);
        break;
    case INTERRUPT:
        if (zen_call3(234, 1, 1, 10)) stop(9);
        break;
    case REVOKE:
        if (call6(202, left, 3, 0, 1, right + 4, 0) != 1 ||
            call6(9, right, 4096, 3, 0x32, -1, 0) != (long)right ||
            zen_call3(202, left + 4, 1, 1)) stop(10);
        break;
    default: stop(11);
    }
    if (wake((word)&keys[128]) || wake((word)&keys[1])) stop(12);
    zen_call(60, 0, 0);
    __builtin_unreachable();
}

static void run(unsigned op, long expected) {
    operation = op;
    live = 1;
    keys[10] = 0;
    rows[127] = (struct entry){0, (word)&keys[127], 130, 0};
    rows[57] = (struct entry){0, left, op == PRIVATE ? 130 : 2, 0};
    rows[63] = (struct entry){0, op == DUPLICATE ? right : (word)&keys[63], 2, 0};
    register word r10 __asm__("r10") = (word)&live;
    long tid;
    __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                      : "=a"(tid) : "0"(56L), "D"(0x210f00L), "S"(stack+sizeof stack),
                        "d"(helper), "r"(r10) : "rcx", "r11", "cc", "memory");
    if (tid <= 1 || waitv(128, 0, 1) != expected) stop(20 + op);
    while (__atomic_load_n(&live, __ATOMIC_ACQUIRE)) zen_call(24, 0, 0);
    if (rows[127].address != ~0UL || wake((word)&keys[127]) ||
        zen_call3(202, left, 1, 1) || wake(left)) stop(30 + op);
}

static void validate(void) {
    word zero[2] = {0, 0}, bad[2] = {0, 1000000000};
    if (waitv(0, 0, 1) != -22 || waitv(129, 0, 1) != -22 ||
        call6(449, (word)rows, 1, 1, 0, 0, 0) != -22 ||
        call6(449, -8L, 1, 0, 0, 0, 0) != -14 ||
        waitv(1, (void *)-1, 1) != -14 || waitv(1, bad, 1) != -22 ||
        waitv(1, zero, 2) != -22) stop(40);
    for (unsigned i = 0; i < 128; ++i) {
        rows[i].value = 1;
        if (waitv(128, zero, 1) != -11 || wake((word)keys)) stop(41);
        rows[i].value = 0;
    }
    struct entry *last = &rows[127];
    last->reserved = 1;
    if (waitv(128, zero, 1) != -22) stop(42);
    last->reserved = 0;
    last->flags = 128;
    if (waitv(128, zero, 1) != -22) stop(43);
    last->flags = 130;
    last->address++;
    if (waitv(128, zero, 1) != -22) stop(44);
    last->address = -4L;
    if (waitv(128, zero, 1) != -14) stop(45);
    last->address = (word)&keys[127];
    last->value = 1UL << 32;
    if (waitv(128, zero, 1) != -22) stop(46);
    last->value = 0;
    for (unsigned clock = 0; clock < 2; ++clock) {
        word until[2], after[2];
        if (waitv(128, zero, clock) != -110 || zen_call(228, clock, (word)until)) stop(47);
        until[1] += 30000000;
        if (until[1] >= 1000000000) { ++until[0]; until[1] -= 1000000000; }
        if (waitv(128, until, clock) != -110 || zen_call(228, clock, (word)after) ||
            after[0] < until[0] || (after[0] == until[0] && after[1] < until[1]) ||
            wake((word)keys) || wake(last->address)) stop(48);
    }
}

static void absolute_waits(void) {
    const unsigned clocks[] = {0, 1, 7};
    for (unsigned i = 0; i < 3; ++i) {
        unsigned clock = clocks[i];
        long fd = zen_call(283, clock, 0);
        if (fd < 3) stop(52);
        for (unsigned op = 0; op < (i == 2 ? 2 : 3); ++op) {
            word spec[4] = {0}, *until = spec + 2, after[2], count;
            if (zen_call(228, clock, (word)until)) stop(53);
            until[1] += 20000000;
            if (until[1] >= 1000000000) { ++until[0]; until[1] -= 1000000000; }
            if (op == 0) {
                if (zen_call4(230, clock, 1, (word)until, ~0UL)) stop(54);
            } else if (op == 1) {
                if (zen_call4(286, fd, 1, (word)spec, 0) ||
                    zen_call3(0, fd, (word)&count, 8) != 8 || count != 1) stop(55);
            } else {
                if (call6(202, (word)keys, clock ? 137 : 393, 0, (word)until, 0, 1) != -110 ||
                    wake((word)keys)) stop(56);
            }
            if (zen_call(228, clock, (word)after) || after[0] < until[0] ||
                (after[0] == until[0] && after[1] < until[1])) stop(57);
        }
        if (zen_call(3, fd, 0)) stop(58);
    }
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    for (unsigned i = 0; i < 128; ++i) rows[i] = (struct entry){0, (word)&keys[i], 130, 0};
    validate();
    absolute_waits();
    word action[] = {(word)handler, 0x04000000, (word)restore, 0};
    long fd = zen_call(319, (word)"vector", 0);
    if (zen_call4(13, 10, (word)action, 0, 8) || fd < 3 || zen_call(77, fd, 4096)) stop(49);
    left = call6(9, 0, 4096, 3, 1, fd, 0);
    right = call6(9, 0, 4096, 3, 1, fd, 0);
    if ((long)left < 0 || (long)right < 0 || left == right || zen_call(3, fd, 0)) stop(50);
    run(LAST, 127);
    run(ALIAS, 57);
    run(PRIVATE, 57);
    run(DUPLICATE, 57);
    run(MOVE, 57);
    run(WAKE_OP, 9);
    run(INTERRUPT, -4);
    run(REVOKE, -14);
    if (caught != 1 || zen_call(11, left, 4096) || zen_call(11, right, 4096)) stop(51);
    static const char ok[] = "ELF: 128 futex waits, aliases, moves, signals, deadlines and revocation passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok-1);
    stop(0);
}

/* Included by kernel_blocking.c with the main thread's eventfd empty.
 * The helper has its own stack and cannot use the test's local masks. */
static void select_masks(void) {
    enum { HIGH = 999 };
    const word high = 1UL << (HIGH % 64), empty = 0, bit = 1UL << ev;
    word r[16] = {0}, w[16] = {0}, x[16] = {0}, zero[2] = {0};
    word old[2], lower[2] = {16, 1024};
    if (zen_call(33, spare, HIGH) != HIGH || zen_call4(302, 0, 7, (word)lower, (word)old)) stop(108);
    r[0] = bit;
    r[15] = w[15] = x[15] = high | (1UL << 63);
    if (call6(23, HIGH + 1, (word)r, (word)w, (word)x, (word)zero, 0) != 2 ||
        r[0] || r[15] != high || w[15] != high || x[15] ||
        zen_call(160, 7, (word)old) || zen_call(3, HIGH, 0)) stop(109);
    // Test all input sets before changing any output, even when another
    // set is already ready. A closed descriptor in exceptfds is EBADF.
    r[0] = bit | (1UL << spare);
    r[15] = 0;
    x[15] = high;
    if (call6(23, HIGH + 1, (word)r, 0, (word)x, (word)zero, 0) != -9 ||
        call6(23, 64, (word)r, 0, ~0UL, (word)zero, 0) != -14 ||
        r[0] != (bit | (1UL << spare)) || x[15] != high) stop(110);
    // A single address can supply both masks. The second result must be
    // derived from the initial mask, including bits the read set clears.
    r[0] = bit;
    if (call6(23, 64, (word)r, (word)r, 0, (word)zero, 0) != 1 || r[0] != bit) stop(111);
    word bad[2] = {0, 1000000};
    if (call6(23, 0, ~0UL, ~0UL, ~0UL, (word)zero, 0) ||
        call6(23, -1, 0, 0, 0, 0, 0) != -22 || call6(23, 1025, 0, 0, 0, 0, 0) != -22 ||
        call6(23, 0, 0, 0, 0, (word)bad, 0) != -22 ||
        call6(270, 0, 0, 0, 0, (word)zero, ~0UL) != -14) stop(112);
    bad[1] = 1000000000;
    if (call6(270, 0, 0, 0, 0, (word)bad, 0) != -22) stop(113);

    int fds[2], flags = 1;
    if (zen_call(22, (word)fds, 0)) stop(114);
    long dup = zen_call(32, fds[0], 0);
    if (dup < 0 || zen_call3(16, dup, 0x5421, ~0UL) != -14 || zen_call(72, fds[0], 3) ||
        zen_call3(16, dup, 0x5421, (word)&flags) || zen_call(72, fds[0], 3) != 0x800 ||
        zen_call3(0, fds[0], (word)&value, 8) != -11 || zen_call(16, dup, 0x5451) ||
        zen_call(72, dup, 1) != 1 || zen_call(72, fds[0], 1) || zen_call(16, dup, 0x5450) ||
        zen_call(72, dup, 1)) stop(115);
    flags = 0;
    if (zen_call3(16, fds[0], 0x5421, (word)&flags) || zen_call(72, dup, 3) ||
        zen_call(3, fds[1], 0)) stop(116);
    r[0] = x[0] = (1UL << fds[0]) | (1UL << dup);
    if (call6(23, 64, (word)r, 0, (word)x, 0, 0) != 2 || x[0] ||
        r[0] != ((1UL << fds[0]) | (1UL << dup)) || zen_call(3, fds[0], 0) ||
        zen_call(3, dup, 0)) stop(117);

    word mask = 1UL << 9, arg[2] = {(word)&empty, 4}, restored;
    word timeout[2] = {2, 0};
    if (zen_call4(14, 2, (word)&mask, 0, 8) || zen_call(62, 1, 10) ||
        call6(270, 0, 0, 0, 0, (word)timeout, (word)arg) != -22 || caught != 8) stop(118);
    arg[1] = 8;
    if (call6(270, 0, 0, 0, 0, (word)timeout, (word)arg) != -4 ||
        caught != 9 || nested != 9 || !(timeout[0] | timeout[1]) || timeout[0] > 2 ||
        timeout[1] >= 1000000000 || zen_call4(14, 0, 0, (word)&restored, 8) || restored != mask) stop(119);
    r[0] = bit;
    timeout[0] = 0;
    timeout[1] = 20000;
    if (call6(23, 64, (word)r, 0, 0, (word)timeout, 0) || r[0] || timeout[0] || timeout[1]) stop(120);
    *(volatile word *)mapped = bit;
    start(REPLACE);
    if (call6(270, 64, mapped, 0, 0, 0, (word)arg) != -14 || *(volatile word *)mapped ||
        zen_call4(14, 0, 0, (word)&restored, 8) || restored != mask) stop(121);
    join();
    r[0] = bit;
    start(REUSE);
    if (call6(270, 64, (word)r, 0, 0, 0, (word)arg) != -9 || r[0] != bit ||
        zen_call4(14, 2, (word)&empty, (word)&restored, 8) || restored != mask) stop(122);
    join();
    if (zen_call(3, ev, 0) || zen_call(290, 0, 0) != ev) stop(123);
    timeout[0] = 2;
    *(volatile word *)mapped = bit;
    start(CHANGE_SET);
    if (call6(23, 64, mapped, 0, 0, (word)timeout, 0) != 1 ||
        *(volatile word *)mapped != bit || timeout[0] >= 2 || timeout[1] >= 1000000 ||
        !(timeout[0] | timeout[1]) || zen_call3(0, ev, (word)&value, 8) != 8 || value != 42) stop(124);
    join();
    long timer = zen_call(283, 1, 0);
    word alarm[] = {0, 0, 0, 20000000};
    if (timer < 0 || zen_call4(286, timer, 0, (word)alarm, 0)) stop(125);
    r[0] = 1UL << timer;
    if (call6(270, 64, (word)r, 0, 0, 0, 0) != 1 || r[0] != (1UL << timer) ||
        split_count(timer) != 1 || zen_call(3, timer, 0)) stop(126);
    static const char ok[] = "ELF: select, pselect6, sparse fd sets, ioctl and parked mask revocation passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

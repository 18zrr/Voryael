/* File snapshots are separate from anonymous mappings. Exercise overlapping
 * COW stores, the broker's write path, explicit publication and conflicts. */
#include "kernel_wait.h"
typedef unsigned long word;
enum { PAGE = 4096, SIZE = 4 * PAGE, LEN = 2 * PAGE + 17 };
static unsigned char expected[SIZE], result[SIZE];
static unsigned ready, go;
static unsigned char *view;
static long deadline;

static void pause_until(unsigned *flag) {
    while (!__atomic_load_n(flag, __ATOMIC_ACQUIRE)) {
        if (zen_uptime_ticks() > deadline) zen_exit(60);
        zen_call(25, 0, 0);
    }
}
static void worker(word remote) {
    if (vor_set_affinity(remote)) zen_exit(35);
    __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    pause_until(&go);
    __atomic_fetch_add((unsigned *)(view + 64), 1, __ATOMIC_SEQ_CST);
    zen_call(21, 0, 0);
    __builtin_unreachable();
}

static void wait_on_view(word key) {
    if (zen_call3(26, key, 2, deadline) != -14) zen_exit(40);
    zen_call(21, 0xabcdef, 0);
    __builtin_unreachable();
}

static void refresh_parked(word target) {
    expect_state(1, VOR_JOINING, deadline);
    expect_state(target, VOR_WAIT_WORD, deadline);
    if (zen_call(28, target, ~0UL) != -22 || vor_profile_refresh(view, VOR_REFRESH_CLEAN) != -16 ||
        zen_call(28, target, ~0UL) != -22 || view[LEN] != 93) zen_exit(42);
    // Both waits must be revoked by this one successful refresh.
    if (vor_profile_refresh(view, VOR_REFRESH_DISCARD)) zen_exit(43);
    zen_call(21, 0, 0);
    __builtin_unreachable();
}

static void check_revocation(void) {
    deadline = zen_uptime_ticks() + 500;
    view[LEN] = 93;
    word key = (word)(view + 64);
    long target = zen_call3(20, (word)wait_on_view, key, 16384);
    long helper = zen_call3(20, (word)refresh_parked, target, 16384);
    word result = 0;
    if (target < 2 || helper <= target ||
        zen_call(28, target, (word)(view + PAGE - 4)) != -14 ||
        zen_call(22, helper, 0) || zen_call(28, target, (word)&result) ||
        result != 0xabcdef || zen_call(27, key, 1) || view[LEN] ||
        vor_profile_refresh(view, VOR_REFRESH_CLEAN)) zen_exit(44);
    for (unsigned i = PAGE - 4; i < PAGE + 4; ++i)
        if (view[i] != expected[PAGE + i]) zen_exit(45);
    static const char ok[] = "refresh revoked a parked word and cross-page join destination\n";
    zen_write(ok, sizeof ok - 1);
}
static void verify(long fd) {
    if (zen_call4(32, fd, (word)result, SIZE, 0) != SIZE) zen_exit(3);
    for (unsigned i = 0; i < SIZE; i++) if (result[i] != expected[i]) zen_exit(4);
}
static void committed(void) {
    expected[PAGE + 64] = 2;
    expected[2 * PAGE + 32] = 0x9b;
    expected[3 * PAGE + 16] = 0x3c;
    expected[PAGE + 7] = 19;
    expected[PAGE] = 0x57;
}
void _start(void) {
    long fd = zen_call3(30, (word)"mapped", 6, 3);
    if (fd == -13) {
        if (vor_profile_map(0, 0, 1, VOR_PRIVATE) != -13 || vor_profile_sync(0) != -13 ||
            vor_profile_refresh(0, VOR_REFRESH_CLEAN) != -13 ||
            vor_profile_unmap(0) != -13) zen_exit(31);
        zen_exit(13);
    }
    if (fd < 0) zen_exit(1);
    for (unsigned i = 0; i < SIZE; i++) expected[i] = i * 29 + 7;
    for (int i = 0; i < 4; i++) expected[PAGE + 64 + i] = 0;
    if (zen_call(34, fd, 0) > 0) {
        committed();
        verify(fd);
        static const char ok[] = "mapped data survived cold boot\n";
        zen_write(ok, sizeof ok - 1);
        zen_exit(0);
    }
    if (zen_call4(33, fd, (word)expected, SIZE, 0) != SIZE || zen_call(31, fd, 0)) zen_exit(2);
    fd = zen_call3(30, (word)"mapped", 6, 0);
    if (fd < 0 || vor_profile_map(fd, PAGE, LEN, VOR_COMMIT) != -13 ||
        vor_profile_map(fd, 1, LEN, VOR_PRIVATE) != -22 ||
        vor_profile_map(fd, 0, 0, VOR_PRIVATE) != -22 ||
        vor_profile_map(fd, PAGE, SIZE, VOR_PRIVATE) != -22 ||
        vor_profile_map(fd, ~0UL - PAGE + 1, PAGE, VOR_PRIVATE) != -22) zen_exit(5);
    long base = vor_profile_map(fd, PAGE, LEN, VOR_READ_ONLY);
    if (base < 0 || zen_call(3, base, 256) != -14 ||
        zen_call3(41, base, PAGE, 3) != -12 || zen_call(42, base, PAGE) != -12 ||
        zen_call(43, base, PAGE) != -12 || zen_call4(40, base, PAGE, 3, 1) != -12 ||
        zen_call(31, fd, 0) != -16 || vor_profile_map(fd, PAGE, LEN, VOR_PRIVATE) != -16)
        zen_exit(6);
    view = (void *)base;
    if (vor_profile_refresh(view, VOR_REFRESH_CLEAN) || zen_call(3, base, 256) != -14 ||
        vor_profile_refresh(view + 1, VOR_REFRESH_DISCARD) != -22 || zen_call(132, base, 2) != -22)
        zen_exit(36);
    for (unsigned i = 0; i < LEN; i++) if (view[i] != expected[i + PAGE]) zen_exit(7);
    for (unsigned i = LEN; i < 3 * PAGE; i++) if (view[i]) zen_exit(8);
#ifdef CHECK_RO
    *(volatile unsigned char *)base = 1;
    zen_exit(32);
#endif
    if (vor_profile_sync(view) != -13 || vor_profile_unmap(view + PAGE) != -22 ||
        vor_profile_unmap(view) || vor_profile_unmap(view) != -22) zen_exit(9);
    long initial = vor_resident_pages();
    base = vor_profile_map(fd, PAGE, LEN, VOR_PRIVATE);
    if (base < 0 || vor_resident_pages() != initial + 3) zen_exit(10);
    view = (void *)base;
    if (zen_call(3, base + PAGE - 1, 256) <= 1 || vor_resident_pages() != initial + 5)
        zen_exit(11);
    view[LEN - 1] = 1;
    if (vor_resident_pages() != initial + 6 || vor_profile_sync(view) != -13) zen_exit(12);
    if (vor_profile_refresh(view, VOR_REFRESH_CLEAN) != -16 || view[LEN - 1] != 1 ||
        vor_profile_refresh(view, VOR_REFRESH_DISCARD) || vor_resident_pages() != initial + 3 ||
        view[LEN - 1] != expected[PAGE + LEN - 1]) zen_exit(37);
    verify(fd);
    if (vor_profile_unmap(view) || vor_resident_pages() != initial || zen_call(31, fd, 0)) zen_exit(14);
    fd = zen_call3(30, (word)"mapped", 6, 1);
    base = vor_profile_map(fd, PAGE, LEN, VOR_COMMIT);
    if (base < 0) zen_exit(15);
    view = (void *)base;
    deadline = zen_uptime_ticks() + 500;
    long id = zen_call3(20, (word)worker, vor_affinity() & 2 ? 2 : 1, 16384);
    if (id < 2 || vor_set_affinity(1)) zen_exit(16);
    pause_until(&ready);
    __atomic_store_n(&go, 1, __ATOMIC_RELEASE);
    __atomic_fetch_add((unsigned *)(view + 64), 1, __ATOMIC_SEQ_CST);
    if (zen_call(22, id, 0) || *(unsigned *)(view + 64) != 2) zen_exit(17);
    view[PAGE + 32] = 0x9b;
    view[LEN - 1] = 0x3c;
    view[LEN] = 0xff; /* Padding must never reach the file. */
    verify(fd);
    if (vor_profile_sync(view) || view[LEN] || vor_resident_pages() != initial + 3) zen_exit(18);
    view[7] = 19;
    if (vor_profile_sync(view) || vor_profile_sync(view)) zen_exit(19);
    committed();
    if (zen_call4(33, fd, (word)(expected + PAGE), 1, PAGE) != 1) zen_exit(20);
    view[37] ^= 0xff;
    if (vor_profile_sync(view) != -116 || vor_profile_refresh(view, VOR_REFRESH_CLEAN) != -16 ||
        view[0] == expected[PAGE] || view[37] == expected[PAGE + 37]) zen_exit(38);
    view[LEN] = 42;
    if (vor_profile_refresh(view, VOR_REFRESH_DISCARD) || view[LEN] ||
        view[0] != expected[PAGE] || view[37] != expected[PAGE + 37] ||
        vor_resident_pages() != initial + 3 || vor_profile_sync(view)) zen_exit(39);
    // Truncation below the grant must preserve the entire old view.
    view[37] = 42;
    if (zen_call(35, fd, PAGE) || vor_profile_refresh(view, VOR_REFRESH_DISCARD) != -116 ||
        view[37] != 42 || view[LEN - 1] != 0x3c ||
        zen_call4(33, fd, (word)(expected + PAGE), SIZE - PAGE, PAGE) != SIZE - PAGE ||
        vor_profile_refresh(view, VOR_REFRESH_DISCARD) || view[37] != expected[PAGE + 37])
        zen_exit(21);
    check_revocation();
    if (vor_profile_unmap(view) || vor_resident_pages() != initial) zen_exit(46);
    static const char refreshed[] = "profile refresh, dirty refusal, padding and truncation rollback passed\n";
    zen_write(refreshed, sizeof refreshed - 1);
    verify(fd);
    base = vor_profile_map(fd, PAGE, LEN, VOR_COMMIT);
    if (base < 0) zen_exit(22);
    *(volatile unsigned char *)base = 0; /* Exit discards the dirty view. */
    static const char ok[] = "file COW, concurrent writes, conditional commit and stale view passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

/* Isolated x86-64 ELF namespace. Boot with max-fds=12 tmp-pages=4. */
#include "zenith.h"
typedef unsigned long word;
enum { PAGE = 4096, CREATE = 64, EXCL = 128, TRUNC = 512, APPEND = 1024 };
static const char a[] = "/tmp/first", b[] = "/tmp/second";
static unsigned char buf[PAGE * 2];
struct vec { void *base; word size; };
struct info {
    word dev, ino, links;
    unsigned mode, uid, gid, pad;
    word device, size, block, blocks, rest[9];
};
static struct info st;

// GCC can lower even fixed-size __builtin_memcmp calls to an external
// symbol as this freestanding fixture grows. There is no linked libc.
int memcmp(const void *left, const void *right, word length) {
    const unsigned char *x = left, *y = right;
    for (word i = 0; i < length; ++i) {
        if (x[i] != y[i]) return (int)x[i] - (int)y[i];
    }
    return 0;
}

__attribute__((noreturn)) static void stop(unsigned status) {
    zen_call(231, status, 0);
    __builtin_unreachable();
}

static long call6(word op, word a1, word a2, word a3, word a4, word a5, word a6) {
    register word r10 __asm__("r10") = a4;
    register word r8 __asm__("r8") = a5;
    register word r9 __asm__("r9") = a6;
    long result;
    __asm__ volatile ("syscall" : "=a"(result) : "0"(op), "D"(a1), "S"(a2),
                      "d"(a3), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "cc", "memory");
    return result;
}

static long open(const char *name, word mode) {
    return zen_call3(2, (word)name, mode, 0666);
}
static long pos(word fd) { return zen_call3(8, fd, 0, 1); }
static long size(word fd) {
    if (zen_call(5, fd, (word)&st)) stop(1);
    return st.size;
}

static void memory(void) {
    const word length = 128UL << 20;
    long a = call6(9, 0, length, 3, 0x22, ~0UL, 0);
    if (a < 0) stop(36);
    volatile unsigned char *p = (void *)a;
    for (word i = 0; i < length; i += PAGE * 257) {
        if (p[i] || p[i + PAGE - 1]) stop(37);
        p[i] = 17;
    }
    p[PAGE] = 81;
    if (zen_call3(28, a, 17 * PAGE - 1, 23) || p[PAGE] != 81 || p[0] != 17 ||
        zen_call3(28, a, 17 * PAGE, 21) || p[PAGE] != 81 || p[0] != 17 ||
        zen_call3(10, a, PAGE * 3, 1) || p[PAGE] != 81 ||
        zen_call3(28, a, PAGE * 4, 22) || zen_call3(28, a, PAGE, 23) != -22 ||
        zen_call3(318, a + 2 * PAGE, 8, 0) != -14 ||
        zen_call3(28, a + 1, PAGE, 4) != -22 ||
        zen_call3(28, a, 2 * PAGE, 4) || p[0] || p[PAGE] ||
        zen_call3(318, a, 1, 0) != -14) stop(38);
    if (zen_call3(10, a, PAGE * 3, 0) || zen_call3(28, a, PAGE, 22) != -22 ||
        zen_call3(318, a, 1, 0) != -14 ||
        zen_call3(10, a, PAGE * 3, 3) ||
        zen_call3(318, a + PAGE - 1, 2, 0) != 2 || p[2 * PAGE]) stop(39);
    p[0] = 18;
    if (zen_call3(10, a, 3 * PAGE, 5) || p[0] != 18 || p[2 * PAGE] ||
        zen_call3(10, a, PAGE, 7) != -22 || zen_call3(10, a, 3 * PAGE, 3)) stop(40);
    if (call6(9, a, PAGE, 3, 0x8032, ~0UL, 0) != a || p[0]) stop(41);
    p[0] = 63;
    if (zen_call(11, a + PAGE, PAGE) || zen_call3(28, a, 2 * PAGE, 4) != -12 ||
        zen_call3(28, a, 2 * PAGE, 21) != -12 || zen_call3(28, a, 2 * PAGE, 23) != -12 ||
        p[0] != 63) stop(42);
    // MAP_FIXED_NOREPLACE cannot silently choose another address or
    // overwrite even the last page of a partially occupied interval.
    const word exact = 0x100022;
    if (call6(9, a + 1, PAGE, 3, exact, -1, 0) != -22 ||
        call6(9, a, PAGE, 3, exact, -1, 0) != -17 || p[0] != 63 ||
        call6(9, a + PAGE, 2 * PAGE, 3, exact, -1, 0) != -17 ||
        call6(9, a + PAGE, PAGE, 0, exact, -1, 0) != a + PAGE ||
        call6(9, a + PAGE, PAGE, 3, exact | 16, -1, 0) != -17 ||
        zen_call3(318, a + PAGE, 8, 0) != -14 || zen_call(11, a, length)) stop(43);
    static const char ok[] = "ELF: 128 MiB lazy mmap, protection and discard passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void namespace(void) {
    if (open(a, 0) != -2 || open("/tmp/../secret", CREATE | 2) != -22 ||
        open("/tmp/.", CREATE) != -22 || open("/profile/private", CREATE | 1) != -30 ||
        zen_call(95, 077, 0) != 022) stop(2);
    long fd = zen_call4(257, -100, (word)a, CREATE | EXCL | 2, 0666);
    if (fd != 3 || size(fd) || st.mode != 0100600 || st.links != 1 ||
        open(a, CREATE | EXCL | 2) != -17) stop(3);
    word first = st.ino;
    long copy = zen_call(32, fd, 0), independent = open(a, 0);
    if (copy != 4 || independent != 5 || zen_call3(1, independent, (word)"x", 1) != -9 ||
        zen_call3(1, copy, (word)"abc", 3) != 3 || pos(fd) != 3 || pos(independent)) stop(4);
    if (zen_call4(18, fd, (word)"Z", 1, 1) != 1 || pos(copy) != 3 ||
        zen_call4(17, independent, (word)buf, 3, 0) != 3 || pos(independent) ||
        __builtin_memcmp(buf, "aZc", 3)) stop(5);
    if (zen_call(91, copy, 0400) || open(a, 2) != -13 || zen_call(21, (word)a, 2) != -13 ||
        zen_call(76, (word)a, 0) != -13 || zen_call(90, (word)a, 0600) ||
        zen_call3(72, copy, 4, APPEND) || zen_call(72, fd, 3) != (APPEND | 2) ||
        zen_call3(8, copy, 0, 0) || zen_call3(1, fd, (word)"d", 1) != 1 || pos(copy) != 4) stop(6);
    long old = zen_call(85, (word)b, 0600);
    if (old < 0 || zen_call3(0, old, (word)buf, 1) != -9 ||
        zen_call3(1, old, (word)"old", 3) != 3 ||
        call6(316, -100, (word)a, -100, (word)b, 1, 0) != -17 ||
        zen_call(82, (word)a, (word)b) || size(old) != 3 || st.links || st.ino == first ||
        zen_call(4, (word)b, (word)&st) || st.ino != first || st.size != 4 ||
        zen_call3(263, -100, (word)b, 0) || open(b, 0) != -2 || size(fd) != 4 || st.links ||
        zen_call3(0, independent, (word)buf, 4) != 4 || __builtin_memcmp(buf, "aZcd", 4)) stop(7);
    if (zen_call3(436, 3, ~0UL, 4) || zen_call(72, copy, 1) != 1 ||
        zen_call3(436, 3, ~0UL, 0) || zen_call(3, fd, 0) != -9) stop(8);
}

static void file_view(void) {
    // The guest has only 96 MiB of RAM and the inode may hold four pages.
    // A snapshot larger than RAM must retain its holes and survive close.
    const word length = 128UL << 20, offset = 1UL << 37;
    long fd = zen_call(319, (word)"view", 1);
    if (fd != 3 || zen_call(77, fd, offset+length) ||
        zen_call4(18, fd, (word)"X", 1, offset+PAGE+1) != 1 ||
        zen_call4(18, fd, (word)"Y", 1, offset+length-1) != 1) stop(51);
    long base = call6(9, 0, length, 3, 0x22, -1, 0);
    if (base < 0) stop(52);
    volatile unsigned char *p = (void *)base;
    p[0] = 13;
    p[PAGE + 1] = 77;
    p[2 * PAGE] = 64;
    p[length - 2] = 31;
    if (call6(9, base, length, 3, 0x40012, fd, offset) != -95 ||
        call6(9, base, length, 3, 0x12, fd, 0x7ffffffffffff000UL) != -75 ||
        p[0] != 13 || p[PAGE+1] != 77 || p[2*PAGE] != 64 || p[length-2] != 31) stop(53);
    if (call6(9, base, length, 3, 0x12, fd, offset) != base ||
        p[0] || p[PAGE+1] != 'X' || p[2*PAGE] || p[length-2] || p[length-1] != 'Y') stop(54);
    p[0] = 83;
    p[PAGE+1] = 67;
    if (zen_call3(28, base, PAGE, 4) != -22 || p[0] != 83 ||
        zen_call4(17, fd, (word)buf, 1, offset) != 1 || buf[0] ||
        zen_call4(17, fd, (word)buf, 1, offset+PAGE+1) != 1 || buf[0] != 'X' ||
        zen_call(77, fd, 0) || zen_call(3, fd, 0) ||
        p[PAGE+1] != 67 || p[length-1] != 'Y' || zen_call(11, base, length)) stop(55);
    static const char ok[] = "ELF: 128 MiB sparse file replacement and private holes passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void replacement_pressure(void) {
    // Cover a full dense chunk, two partial chunks with a live neighbour
    // each, and a single releasable frame in a separate chunk.
    const word length = 128UL << 20, chunk = 16 * PAGE;
    long region = call6(9, 0, length, 3, 0x22, -1, 0);
    if (region < 0) stop(56);
    word base = (region + chunk - 1) & ~(chunk - 1);
    volatile unsigned char *p = (void *)base;
    long fd = zen_call(319, (word)"rollback", 0);
    const word offsets[] = {0, 14 * PAGE, 17 * PAGE, 33 * PAGE};
    for (word i = 0; i < 4; ++i) {
        if (zen_call4(18, fd, (word)("ABCD" + i), 1, offsets[i]) != 1) stop(57);
    }
    if (zen_call(77, fd, 3 * chunk) || zen_call3(10, base, chunk, 5) ||
        zen_call3(10, base, chunk, 3)) stop(58);
    for (word i = 1; i <= 3; ++i) {
        if (zen_call3(10, base + i * chunk, PAGE, 5) ||
            zen_call3(10, base + i * chunk, PAGE, 3)) stop(59);
    }
    p[0] = 77;
    p[PAGE] = 82;
    p[chunk] = 83;
    p[2 * chunk] = 84;
    if (zen_call3(10, base, PAGE, 1)) stop(60);

    // RX materializes private pages. Converge on the actual admission
    // boundary, independent of CPU count and the randomized image layout.
    word cursor = base + 4 * chunk;
    for (word step = 512 * PAGE; step >= PAGE; step /= 2) {
        while (cursor + step <= region + length) {
            long r = zen_call3(10, cursor, step, 5);
            if (r == -12) break;
            if (r) stop(61);
            cursor += step;
        }
    }
    if (cursor <= base + 4 * chunk || cursor + PAGE > region + length ||
        zen_call3(10, base + 17 * PAGE, PAGE, 5) != -12 ||
        zen_call(11, base + 3 * chunk, PAGE)) stop(62);
    // There is room for the first new file page only. Failed reservation
    // must release it, retain the previous data and preserve read-only PTEs.
    for (int n = 0; n < 8; ++n) {
        if (call6(9, base, 3 * chunk, 3, 0x12, fd, 0) != -12 ||
            call6(9, base, 3 * chunk, 3, 0x8032, -1, 0) != -12 ||
            zen_call3(28, base + chunk, 2 * chunk, 23) != -12 ||
            zen_call3(309, base + PAGE, base + 18 * PAGE - 1, 0) != -12 ||
            p[0] != 77 || p[PAGE] != 82 || p[chunk] != 83 || p[2 * chunk] != 84 ||
            p[17 * PAGE] || p[33 * PAGE] || zen_call3(318, base, 1, 0) != -14)
            stop(63);
    }
    if (zen_call3(10, base + 33 * PAGE, PAGE, 5) ||
        zen_call3(10, base + 17 * PAGE, PAGE, 5) != -12) stop(64);
    // The last frame has gone to the RX page. A real user write fault
    // can still succeed by recovering zeros from the first dense chunk.
    p[17 * PAGE] = 123;
    if (p[17 * PAGE] != 123 || p[0] != 77 || p[PAGE] != 82 || p[chunk] != 83 ||
        p[2 * chunk] != 84 || zen_call3(28, base + 18 * PAGE, 2 * PAGE, 23) ||
        zen_call3(28, base, 2 * chunk, 21) || p[17 * PAGE] != 123 ||
        p[18 * PAGE] || zen_call3(318, base, 1, 0) != -14) stop(130);
    // Keep an RX interval between the previous scan and a second pool of
    // reclaimable zero pages. Force multiple 64-page batches, then put the
    // only remaining candidates behind the cursor to require wraparound.
    if (cursor < base + 64 * chunk || cursor + 224 * PAGE > region + length ||
        zen_call3(10, cursor - 160 * PAGE, 160 * PAGE, 1)) stop(131);
    volatile unsigned char *tail = (void *)cursor;
    for (unsigned i = 0; i < 160; ++i) tail[i * PAGE] = i + 1;
    if (zen_call3(10, base + 4 * chunk, 64 * PAGE, 3)) stop(132);
    for (unsigned i = 160; i < 224; ++i) tail[i * PAGE] = i + 1;
    for (unsigned i = 0; i < 224; ++i) if (tail[i * PAGE] != i + 1) stop(133);
    if (p[17 * PAGE] != 123 || p[4 * chunk] || p[cursor - base - PAGE] ||
        zen_call3(318, cursor - PAGE, 1, 0) != -14) stop(134);
    static const char pressure[] = "ELF: prefault rollback and zero reclaim under frame pressure passed\n";
    zen_call3(1, 1, (word)pressure, sizeof pressure - 1);
    if (zen_call(11, base + 4 * chunk, cursor - base - 4 * chunk) ||
        call6(9, base, 3 * chunk, 0, 0x12, fd, 0) != (long)base ||
        zen_call3(1, 1, base, 1) != -14 || zen_call3(10, base, 3 * chunk, 5)) stop(65);
    for (word i = 0; i < 4; ++i) {
        if (p[offsets[i]] != "ABCD"[i]) stop(66);
    }
    if (p[PAGE] || p[chunk] || p[2 * chunk] || zen_call3(10, base, 3 * chunk, 3) ||
        zen_call(3, fd, 0) || zen_call(11, region, length)) stop(67);
    static const char ok[] = "ELF: partial sparse reservation rollback, RX conversion and retry passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void positioned_vectors(void) {
    const word gap = (1UL << 37) + PAGE - 2;
    struct vec v[] = {{"xy", 2}, {(void *)-1UL, 0}, {"zw", 2}};
    struct vec out[] = {{buf, 1}, {buf + 1, 3}};
    long fd = zen_call(319, (word)"vectors", 0), dup = zen_call(32, fd, 0);
    if (fd != 3 || dup != 4 ||
        call6(296, fd, (word)v, 3, gap, 0, 0) != 4 || size(fd) != (long)gap + 4 ||
        st.blocks != 16 || pos(dup) || call6(295, dup, (word)out, 2, gap, 0, 0) != 4 ||
        __builtin_memcmp(buf, "xyzw", 4) || pos(fd)) stop(116);
    v[2].base = (void *)-1UL;
    out[1].base = (void *)-1UL;
    buf[0] = 88;
    if (call6(296, fd, (word)v, 3, 0, 0, 0) != -14 ||
        call6(295, fd, (word)out, 2, gap, 0, 0) != -14 || buf[0] != 88 ||
        call6(296, fd, (word)v, 17, 0, 0, 0) != -22 ||
        call6(295, fd, (word)out, 0, -1, 0, 0) != -22 ||
        call6(327, fd, (word)out, 2, 0, 0, 8) != -95 ||
        call6(328, fd, (word)v, 1, 0, 0, 0x30) != -22 || pos(fd) ||
        size(fd) != (long)gap + 4 || st.blocks != 16) stop(117);
    v[2].base = "zw";
    out[1].base = buf + 1;
    if (zen_call(77, fd, 0) || call6(328, fd, (word)v, 3, -1, 0, 0) != 4 ||
        pos(dup) != 4 || call6(328, dup, (word)v, 1, 0, 0, 0x10) != 2 ||
        pos(fd) != 4 || size(fd) != 6 || call6(327, fd, (word)out, 2, -1, 0, 0) != 2 ||
        pos(dup) != 6 || buf[0] != 'x' || buf[1] != 'y') stop(118);
    if (zen_call3(72, dup, 4, APPEND) ||
        call6(328, fd, (word)(v + 2), 1, 0, 0, 0x20) != 2 || size(fd) != 6 ||
        call6(296, fd, (word)v, 1, 0, 0, 0) != 2 || size(fd) != 8 || pos(dup) != 6 ||
        call6(327, fd, (word)out, 2, 0, 0, 0) != 4 || __builtin_memcmp(buf, "zwzw", 4) ||
        zen_call3(436, 3, ~0UL, 0)) stop(119);
    int pair[2];
    if (zen_call(22, (word)pair, 0) || pair[0] != 3 || pair[1] != 4 ||
        call6(296, pair[1], (word)v, 3, 0, 0, 0) != -29 ||
        call6(328, pair[1], (word)v, 3, -1, 0, 0) != 4 ||
        call6(327, pair[0], (word)out, 2, -1, 0, 0) != 4 ||
        __builtin_memcmp(buf, "xyzw", 4) || zen_call3(436, 3, ~0UL, 0)) stop(120);
    // Leave only one descriptor free. The first pipe end must be unwound
    // on every failure, including when a dup2 occupies a high slot.
    fd = zen_call(319, (word)"holes", 0);
    if (fd != 3 || zen_call(33, fd, 11) != 11 || zen_call3(72, fd, 1030, 8) != 8) stop(121);
    for (int i = 4; i <= 9; ++i)
        if (i != 8 && zen_call(32, fd, 0) != i) stop(122);
    for (int i = 0; i < 32; ++i)
        if (zen_call(22, (word)pair, 0) != -24 || zen_call(32, fd, 0) != 10 ||
            zen_call(3, 10, 0)) stop(123);
    if (zen_call(3, 6, 0) || zen_call(22, (word)pair, 0) || pair[0] != 6 || pair[1] != 10 ||
        zen_call3(436, 3, ~0UL, 0)) stop(124);
    static const char ok[] = "ELF: positioned vectors, append overrides and descriptor rollback passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void sparse(void) {
    long fd = zen_call(319, (word)"anon", 1);
    long gap = 1L << 37;
    if (fd != 3 || zen_call(72, fd, 1) != 1 || size(fd) || st.links ||
        zen_call(77, fd, gap + PAGE) || size(fd) != gap + PAGE || st.blocks ||
        zen_call3(8, fd, 0, 3) != -6 || zen_call3(8, fd, 1, 4) != 1) stop(9);
    if (zen_call4(18, fd, (word)"data", 4, gap + 1) != 4 ||
        zen_call3(8, fd, PAGE, 3) != gap || zen_call3(8, fd, gap, 4) != gap + PAGE ||
        zen_call4(17, fd, (word)buf, 6, gap - 1) != 6 ||
        __builtin_memcmp(buf, "\0\0data", 6)) stop(10);
    if (zen_call3(8, fd, PAGE - 1, 0) != PAGE - 1) stop(11);
    struct vec v[] = {{"AB", 2}, {(void *)-1UL, 2}};
    if (zen_call3(20, fd, (word)v, 2) != -14 || pos(fd) != PAGE - 1 ||
        size(fd) != gap + PAGE || st.blocks != 8) stop(12);
    v[1].base = "CD";
    if (zen_call3(20, fd, (word)v, 2) != 4 || pos(fd) != PAGE + 3 ||
        zen_call4(18, fd, (word)buf, PAGE * 2, PAGE * 2) != -28 ||
        size(fd) != gap + PAGE || st.blocks != 24 || pos(fd) != PAGE + 3) stop(13);
    long other = open(a, CREATE | 2);
    if (other != 4 || zen_call3(1, other, (word)"xyz", 3) != 3 ||
        zen_call4(18, fd, (word)"zz", 2, PAGE * 2 - 1) != -28 ||
        zen_call4(17, fd, (word)buf, 1, PAGE * 2 - 1) != 1 || buf[0]) stop(14);
    if (zen_call(77, fd, PAGE + 1) || zen_call(77, fd, PAGE + 3) ||
        zen_call4(17, fd, (word)buf, 4, PAGE - 1) != 4 ||
        __builtin_memcmp(buf, "AB\0\0", 4)) stop(15);
    long map = call6(9, 0, PAGE * 2, 3, 2, fd, 0);
    if (map <= 0 || __builtin_memcmp((char *)map + PAGE - 1, "AB\0\0", 4)) stop(16);
    ((volatile char *)map)[PAGE] = 'Q';
    if (zen_call4(17, fd, (word)buf, 1, PAGE) != 1 || buf[0] != 'B' ||
        zen_call(3, fd, 0) || ((volatile char *)map)[PAGE] != 'Q' ||
        zen_call(11, map, PAGE * 2)) stop(17);
    // Exhaust the descriptor policy. Both O_TRUNC and creation are atomic.
    while (zen_call(32, other, 0) >= 0) {}
    if (open(a, TRUNC | 1) != -24 || open(b, CREATE | 2) != -24 || size(other) != 3 ||
        zen_call3(436, 3, ~0UL, 0) || open(b, 0) != -2 ||
        open(a, TRUNC | 2) != 3 || size(3) || zen_call(87, (word)a, 0) || zen_call(3, 3, 0)) stop(18);
}

static unsigned char stack[16384] __attribute__((aligned(16)));
static void directories(void) {
    const word directory = 65536;
    long root = open("/tmp", directory);
    if (root != 3 || size(root) || st.mode != 0040700 || st.links != 2 ||
        zen_call3(258, root, (word)"left", 0777) ||
        zen_call(83, (word)"/tmp/right", 0700) || size(root) || st.links != 4) stop(25);
    long left = zen_call4(257, root, (word)"left", directory, 0);
    long right = open("/tmp/right", directory);
    if (left != 4 || right != 5 || zen_call3(258, left, (word)"nested", 0700) ||
        zen_call4(257, left, (word)"../right", 0, 0) != -22 ||
        zen_call4(257, 99, (word)"missing", 0, 0) != -9 ||
        zen_call3(0, left, (word)buf, 1) != -21 ||
        zen_call(84, (word)"/tmp/left", 0) != -39 ||
        zen_call4(264, root, (word)"left", left, (word)"nested/new") != -22) stop(26);
    long fd = zen_call4(257, left, (word)"nested/data", CREATE | 2, 0666);
    if (fd != 6 || zen_call3(1, fd, (word)"first", 5) != 5 ||
        zen_call4(18, fd, (word)"next", 4, PAGE) != 4 ||
        zen_call4(18, fd, (word)"last", 4, PAGE * 2) != 4 ||
        zen_call4(285, fd, 3, 2, PAGE * 2) ||
        size(fd) != PAGE * 2 + 4 || st.blocks != 16 || pos(fd) != 5 ||
        zen_call4(17, fd, (word)buf, 5, 0) != 5 || __builtin_memcmp(buf, "fi\0\0\0", 5) ||
        zen_call4(17, fd, (word)buf, 4, PAGE * 2) != 4 || __builtin_memcmp(buf, "\0\0st", 4) ||
        zen_call3(8, fd, PAGE, 3) != PAGE * 2) stop(27);
    word ino = st.ino;
    if (zen_call4(264, left, (word)"nested/data", right, (word)"data") ||
        zen_call4(262, right, (word)"data", (word)&st, 0) || st.ino != ino ||
        zen_call4(257, fd, (word)"data", 0, 0) != -20 ||
        zen_call3(268, root, (word)"right", 0600) ||
        zen_call4(257, right, (word)"data", 0, 0) != -13 || zen_call(91, right, 0700)) stop(28);
    // getdents64 shares directory cookies across dup; faults do not
    // consume a record. dot and dot-dot are each 24 bytes.
    long copy = zen_call(32, right, 0);
    if (copy != 7 || zen_call3(217, right, (word)buf, 23) != -22 ||
        zen_call3(217, right, ~0UL, 24) != -14 || pos(copy) != 0 ||
        zen_call3(217, right, (word)buf, 48) != 48 || buf[18] != 4 ||
        __builtin_memcmp(buf + 19, ".\0", 2) || __builtin_memcmp(buf + 43, "..\0", 3) ||
        zen_call3(217, copy, (word)buf, 256) != 24 || buf[18] != 8 ||
        __builtin_memcmp(buf + 19, "data", 5) || zen_call3(217, right, (word)buf, 256)) stop(29);
    if (call6(316, root, (word)"left", left, (word)"nested", 2, 0) != -22 ||
        call6(316, root, (word)"left", root, (word)"right", 2, 0)) stop(34);
    if (zen_call(6, (word)"/tmp/left/data", (word)&st) || st.ino != ino ||
        zen_call(6, (word)"/tmp/left/data", ~0UL) != -14 ||
        zen_call(6, (word)"/tmp/right/data", (word)&st) != -2) stop(35);
    if (
        zen_call4(439, right, (word)"data", 6, 0) ||
        zen_call3(263, right, (word)"data", 0) || size(fd) != PAGE * 2 + 4 || st.links ||
        zen_call3(263, root, (word)"left", 0x200) || size(right) || st.links ||
        zen_call4(257, right, (word)"detached", CREATE | 2, 0600) != -2 ||
        zen_call3(263, left, (word)"nested", 0x200) || zen_call(84, (word)"/tmp/right", 0) ||
        zen_call3(436, 3, ~0UL, 0)) stop(30);
    // A terminated name ending exactly at the end of a mapped page
    // succeeds without needing access to any byte of the following page.
    long ptr = call6(9, 0, 2 * PAGE, 3, 34, -1, 0);
    if (ptr < 0 || zen_call3(10, ptr + PAGE, PAGE, 0)) stop(31);
    char *end = (char *)(ptr + PAGE - 5);
    __builtin_memcpy(end, "/tmp", 5);
    if (open(end, directory) != 3) stop(32);
    end[4] = '/';
    if (open(end, directory) != -14 || zen_call(11, ptr, 2 * PAGE) || zen_call(3, 3, 0)) stop(33);
}

static void working_directory(void) {
    if (zen_call(79, (word)buf, sizeof buf) != 2 || buf[0] != '/' || buf[1] ||
        zen_call(80, (word)"/tmp", 0) || zen_call(83, (word)"stage", 0700) ||
        zen_call(80, (word)"stage", 0) || zen_call(79, (word)buf, 10) != -34 ||
        zen_call(79, ~0UL, 32) != -14 || zen_call(79, (word)buf, 11) != 11 ||
        __builtin_memcmp(buf, "/tmp/stage", 11)) stop(44);
    long dir = open(".", 65536), fd = zen_call4(257, -100, (word)"note", CREATE | 2, 0600);
    if (dir != 3 || fd != 4 || zen_call(81, fd, 0) != -20 || zen_call(81, 11, 0) != -9 ||
        zen_call(82, (word)"/tmp/stage", (word)"/tmp/moved") ||
        zen_call(79, (word)buf, sizeof buf) != 11 || __builtin_memcmp(buf, "/tmp/moved", 11) ||
        zen_call(80, (word)"..", 0) || zen_call(4, (word)"moved/note", (word)&st) ||
        zen_call(91, dir, 0600) || zen_call(81, dir, 0) != -13 || zen_call(91, dir, 0700) ||
        zen_call(81, dir, 0) || zen_call(87, (word)"note", 0) || size(fd) || st.links) stop(45);
    // Closing every descriptor does not release the cwd. Recreating the
    // same name must not let a detached cwd mutate its replacement.
    if (zen_call3(436, 3, ~0UL, 0) || zen_call(84, (word)"/tmp/moved", 0) ||
        zen_call(83, (word)"/tmp/moved", 0700) || zen_call(79, (word)buf, sizeof buf) != -2 ||
        open("note", CREATE | 2) != -2 || zen_call(80, (word)"..", 0) != -2 ||
        zen_call(80, (word)"/", 0) || zen_call(84, (word)"tmp/moved", 0)) stop(46);
}

static void limits(void) {
    word old[2], next[2] = {3, 12};
    int pair[2];
    if (zen_call(97, 7, (word)old) || old[0] != 12 || old[1] != 12 ||
        zen_call(33, 1, 11) != 11 || zen_call4(302, 9, 7, 0, (word)old) != -3 ||
        zen_call4(302, 0, 7, (word)next, ~0UL) != -14 ||
        zen_call4(302, 1, 7, (word)next, (word)next) || next[0] != 12 || next[1] != 12 ||
        zen_call(32, 1, 0) != -24 || zen_call(33, 1, 3) != -9 ||
        zen_call3(72, 1, 0, 4) != -22 || open(a, CREATE | 2) != -24 ||
        zen_call(72, 11, 3) != 1 || zen_call(3, 11, 0)) stop(47);
    next[0] = 4;
    next[1] = 8;
    if (zen_call(160, 7, (word)next) || zen_call(22, (word)pair, 0) != -24 ||
        open(a, 0) != -2 || zen_call(32, 1, 0) != 3 || zen_call(3, 3, 0) ||
        zen_call(160, 7, (word)old) != -1) stop(48);
    next[0] = 9;
    if (zen_call(160, 7, (word)next) != -22 || zen_call4(302, 0, 7, 0, (word)old) ||
        old[0] != 4 || old[1] != 8) stop(49);
    next[0] = 8;
    if (zen_call(160, 7, (word)next)) stop(50);
    static const char ok[] = "ELF: exclusive mappings, detached cwd and descriptor limits passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void shared_file(void) {
    long fd = open(a, CREATE | EXCL | 2), ro = open(a, 0);
    if (fd != 3 || ro != 4 || zen_call(77, fd, 5 * PAGE)) stop(68);
    long base = call6(9, 0, 6 * PAGE, 3, 0x22, -1, 0);
    if (base < 0) stop(69);
    volatile unsigned char *p = (void *)base;
    p[0] = 71;
    // Five pages exceed the four-page quota. Neither holes nor the
    // previous private mapping may change if admission fails.
    if (call6(9, base, 5 * PAGE, 3, 17, fd, 0) != -28 ||
        call6(9, base, PAGE, 3, 17, ro, 0) != -13 ||
        call6(9, base, PAGE, 5, 17, fd, 0) != -13 ||
        call6(9, base, PAGE, 1, 17, fd, 5 * PAGE) != -22 ||
        p[0] != 71 || size(fd) != PAGE * 5 || st.blocks) stop(70);
    if (call6(9, base, PAGE * 2, 3, 17, fd, PAGE) != base ||
        call6(9, base + 2 * PAGE, PAGE, 1, 17, ro, PAGE) != base + 2 * PAGE ||
        call6(9, base + 3 * PAGE, PAGE, 0, 17, fd, PAGE) != base + 3 * PAGE ||
        call6(9, base + 4 * PAGE, PAGE, 3, 17, fd, PAGE) != base + 4 * PAGE ||
        p[0] || p[2 * PAGE] || size(fd) != PAGE * 5 || st.blocks != 16) stop(71);
    // One forbidden leaf must reject the entire permission change.
    if (zen_call3(10, base, 3 * PAGE, 5) != -13 ||
        zen_call3(10, base + 2 * PAGE, 2 * PAGE, 3) != -13 ||
        zen_call3(318, base + 2 * PAGE, 4, 0) != -14 ||
        zen_call3(318, base + 3 * PAGE, 4, 0) != -14 ||
        zen_call3(10, base + 3 * PAGE, PAGE, 3)) stop(72);
    p[5] = 83;
    if (p[PAGE * 2 + 5] != 83 || p[PAGE * 3 + 5] != 83 ||
        zen_call4(17, ro, (word)buf, 1, PAGE + 5) != 1 || buf[0] != 83 ||
        zen_call4(18, fd, (word)"abcde", 5, PAGE) != 5 ||
        __builtin_memcmp((void *)p, "abcdeS", 6)) stop(73);
    // Both sides of the I/O can alias. Check overlapping writes, then
    // a large copyout to two adjacent views of the same physical page.
    if (zen_call4(18, fd, base, 5, PAGE + 1) != 5 ||
        __builtin_memcmp((void *)p, "aabcde", 6) ||
        zen_call4(17, ro, base, 5, PAGE + 1) != 5 ||
        __builtin_memcmp((void *)p, "abcdee", 6)) stop(74);
    p[PAGE] = 'Z';
    if (zen_call4(17, fd, base + PAGE * 3, 2 * PAGE, PAGE) != 2 * PAGE ||
        p[0] != 'Z' || p[PAGE * 2 + 1] || p[PAGE * 3] != 'Z' ||
        zen_call3(26, base, 2 * PAGE, 4) || zen_call3(26, base, PAGE, 5) != -22 ||
        zen_call3(26, base + 1, PAGE, 4) != -22 ||
        zen_call3(28, base, PAGE, 4) != -22) stop(75);
    if (open(a, TRUNC | 2) != -16 || zen_call(77, fd, 2 * PAGE) != -16 ||
        zen_call4(285, fd, 3, PAGE - 1, 2) != -16 ||
        zen_call4(285, fd, 3, 3 * PAGE, PAGE) || zen_call(77, fd, 3 * PAGE) ||
        zen_call(11, base + PAGE, PAGE) || zen_call(77, fd, 2 * PAGE) ||
        zen_call3(26, base, 2 * PAGE, 4) != -12) stop(76);
    // Replacing an alias by a private snapshot must detach the old
    // supervisor alias, including on a writable-to-writable conversion.
    if (call6(9, base, PAGE, 3, 18, fd, PAGE) != base || p[0] != 'Z') stop(77);
    p[0] = 86;
    if (p[2 * PAGE] != 'Z' || zen_call(87, (word)a, 0) ||
        zen_call(3, fd, 0) || zen_call(3, ro, 0)) stop(78);
    long other = zen_call(319, (word)"other", 0);
    if (other != 3 || zen_call(77, other, PAGE * 4) ||
        call6(9, base + PAGE * 2, PAGE * 4, 3, 17, other, 0) != -28 ||
        p[2 * PAGE] != 'Z' || p[3 * PAGE] != 'Z') stop(79);
    p[3 * PAGE] = 37;
    if (p[2 * PAGE] != 37 || p[4 * PAGE] != 37 ||
        call6(9, base + 2 * PAGE, PAGE * 3, 3, 0x32, -1, 0) != base + PAGE * 2 ||
        p[3 * PAGE] || call6(9, base, 4 * PAGE, 3, 17, other, 0) != base ||
        p[0] || zen_call(3, other, 0) || zen_call(11, base, 6 * PAGE)) stop(80);
    static const char ok[] = "ELF: shared tmp and memfd aliases, permissions, I/O and lifetime passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void sealing(void) {
    enum { ADD = 1033, GET = 1034, LOCK = 1, SHRINK = 2, GROW = 4, WRITE = 8, FUTURE = 16 };
    long fd = zen_call(319, (word)"fixed", 0);
    if (fd != 3 || zen_call(72, fd, GET) != LOCK || zen_call3(72, fd, ADD, WRITE) != -1 ||
        zen_call(3, fd, 0) || zen_call(319, (word)"bad", 4) != -22) stop(100);
    fd = open(a, CREATE | EXCL | 2);
    if (fd != 3 || zen_call(87, (word)a, 0) || zen_call(72, fd, GET) != -22 ||
        zen_call3(72, fd, ADD, LOCK) != -22 || zen_call(3, fd, 0)) stop(101);
    fd = zen_call(319, (word)"seals", 3);
    long copy = zen_call(32, fd, 0);
    if (fd != 3 || copy != 4 || zen_call(72, fd, 1) != 1 || zen_call(72, copy, 1) ||
        zen_call3(72, fd, ADD, 0x40 | LOCK) != -22 || zen_call(72, copy, GET) ||
        zen_call(77, fd, 3 * PAGE) || zen_call3(72, copy, ADD, GROW) ||
        zen_call(77, fd, 4 * PAGE) != -1 || zen_call(77, fd, 2 * PAGE) ||
        zen_call4(18, fd, (word)"ab", 2, 2 * PAGE - 1) != -1 ||
        size(copy) != 2 * PAGE || st.blocks || zen_call3(1, fd, (word)"a", 1) != 1) stop(102);
    long base = call6(9, 0, PAGE, 0, 1, fd, 0);
    if (base < 0 || zen_call3(72, copy, ADD, WRITE | LOCK) != -16 ||
        zen_call(72, fd, GET) != GROW || zen_call3(72, fd, ADD, FUTURE | SHRINK) ||
        zen_call(77, copy, PAGE) != -1 || zen_call(77, copy, 2 * PAGE) ||
        zen_call3(10, base, PAGE, 3)) stop(103);
    // A pre-existing writable capability survives FUTURE_WRITE, including
    // across a protection change. New shared views must lack that right.
    volatile unsigned char *p = (void *)base;
    if (*p != 'a') stop(104);
    *p = 'z';
    struct vec v[] = {{(void *)p, 1}, {(void *)"b", 1}};
    if (zen_call3(1, fd, (word)"x", 1) != -1 ||
        zen_call3(20, copy, (word)v, 2) != -1 || pos(copy) != 1 ||
        zen_call4(18, copy, (word)"b", 1, 0) != -1 ||
        zen_call4(285, copy, 3, 0, PAGE) != -1 || zen_call(3, fd, 0) ||
        call6(9, base, PAGE, 3, 17, copy, PAGE) != -1 || *p != 'z' ||
        zen_call3(72, copy, ADD, WRITE) != -16) stop(105);
    long read = call6(9, 0, 2 * PAGE, 1, 1, copy, 0);
    volatile unsigned char *r = (void *)read;
    if (read < 0 || r[0] != 'z' || r[PAGE] || zen_call3(10, read, PAGE, 3) != -13 ||
        zen_call3(318, read, 1, 0) != -14 || zen_call(11, base, PAGE) ||
        zen_call3(72, copy, ADD, WRITE | LOCK) || zen_call(72, copy, GET) != 31 ||
        zen_call3(72, copy, ADD, 0) != -1) stop(106);
    long priv = call6(9, 0, PAGE, 3, 2, copy, 0);
    if (priv < 0 || zen_call(3, copy, 0)) stop(107);
    *(volatile char *)priv = 'q';
    if (r[0] != 'z' || zen_call(11, priv, PAGE) || zen_call(11, read, 2 * PAGE)) stop(108);
    fd = zen_call(319, (word)"independent", 2);
    if (fd != 3 || zen_call(72, fd, GET) || zen_call3(72, fd, ADD, WRITE) ||
        zen_call(77, fd, PAGE) || zen_call3(1, fd, (word)"y", 1) != -1 ||
        call6(9, 0, PAGE, 3, 1, fd, 0) != -1 || zen_call(77, fd, 0) || zen_call(3, fd, 0)) stop(109);
    static const char ok[] = "ELF: inode seals, alias ceilings and private copies passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}

static void shared_anonymous(void) {
    const word shared = 0x21, fixed = shared | 16;
    long base = call6(9, 0, 4 * PAGE - 1, 3, shared, -1, 0);
    if (base < 0) stop(110);
    volatile unsigned char *p = (void *)base;
    for (unsigned i = 0; i < 4; i++) {
        if (p[PAGE * i]) stop(111);
        p[PAGE * i] = 9 + i;
    }
    if (call6(9, base, PAGE, 3, fixed, -1, 0) != -28 || p[0] != 9 ||
        call6(9, base, PAGE, 1, fixed, -1, PAGE) != -22 ||
        zen_call3(10, base, PAGE, 5) != -13 || zen_call3(26, base, 4 * PAGE, 4) ||
        zen_call(11, base + PAGE, 2 * PAGE) ||
        call6(9, base + PAGE, 2 * PAGE, 0, shared | 0x100000, -1, 0) != base + PAGE ||
        zen_call3(318, base + PAGE, 1, 0) != -14 ||
        zen_call3(10, base + PAGE, 2 * PAGE, 3) || p[0] != 9 || p[PAGE] ||
        p[2 * PAGE] || p[3 * PAGE] != 12 || zen_call(11, base, 4 * PAGE)) stop(112);
}

static long writers[2];
static unsigned done, phase;
static word left, right, shared_word;
static void append(int i) {
    for (unsigned j = 0; j < 256; ++j) {
        if (zen_call(186, 0, 0) != i + 1 ||
            zen_call3(1, writers[i], (word)(i ? "bbbb" : "aaaa"), 4) != 4) stop(19);
        zen_call(24, 0, 0);
    }
}
static void child(void) {
    append(1);
    __atomic_store_n((unsigned *)(shared_word + 4), 373, __ATOMIC_RELEASE);
    if (call6(202, shared_word, 0, 0, 0, 0, 0)) stop(113);
    __atomic_store_n((unsigned *)(left + 16), 72, __ATOMIC_RELEASE);
    if (call6(202, left, 9, 0, 0, 0, 4)) stop(81);
    if (__atomic_load_n((unsigned *)(left + 20), __ATOMIC_ACQUIRE) != 93) stop(82);
    __atomic_store_n(&phase, 1, __ATOMIC_RELEASE);
    if (call6(202, left, 128, 0, 0, 0, 0)) stop(83);
    if (call6(202, left + 8, 0, 0, 0, 0, 0) != -14) stop(84);
    __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
    zen_call(60, 0, 0);
    __builtin_unreachable();
}
static void shared_wait(void) {
    // Prove an alias matches at the very same offset, while preserving
    // bitsets, the private flag and the target virtual address on requeue.
    long n;
    do {
        n = zen_call3(202, shared_word, 1, 1);
        if (!n) zen_call(24, 0, 0);
    } while (!n);
    if (n != 1 || __atomic_load_n((unsigned *)(shared_word + 4), __ATOMIC_ACQUIRE) != 373 ||
        zen_call(11, shared_word, PAGE)) stop(114);
    static const char anon[] = "ELF: anonymous shared quota, partial reuse and futex wake passed\n";
    zen_call3(1, 1, (word)anon, sizeof anon - 1);
    do {
        n = call6(202, right, 4, 0, 1, right + 4, 0);
        if (!n) zen_call(24, 0, 0);
    } while (!n);
    if (n != 1 || __atomic_load_n((unsigned *)(right + 16), __ATOMIC_ACQUIRE) != 72 ||
        call6(202, left + 4, 3, 0, 1, right + 4, 0) != -22 ||
        call6(202, left + 4, 10, 1, 0, 0, 2) ||
        call6(202, right + 4, 129, 1, 0, 0, 0)) stop(85);
    __atomic_store_n((unsigned *)(right + 20), 93, __ATOMIC_RELEASE);
    if (call6(202, left + 4, 10, 1, 0, 0, 4) != 1) stop(86);
    while (!__atomic_load_n(&phase, __ATOMIC_ACQUIRE)) zen_call(24, 0, 0);
    do {
        if (zen_call3(202, right, 129, 1) || zen_call3(202, left, 1, 1)) stop(87);
        n = zen_call3(202, left, 129, 1);
        if (!n) zen_call(24, 0, 0);
    } while (!n);
    if (n != 1) stop(88);
    do {
        n = call6(202, right + 8, 3, 0, 1, right + 12, 0);
        if (!n) zen_call(24, 0, 0);
    } while (!n);
    if (n != 1 || zen_call(11, right, PAGE) || zen_call3(202, left + 12, 1, 1)) stop(89);
    while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE)) zen_call(24, 0, 0);
    if (zen_call(11, left, PAGE)) stop(90);
    static const char ok[] = "ELF: shared futex aliases, private waits, requeue and revocation passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
}
__attribute__((force_align_arg_pointer)) void _start(void) {
    memory();
    namespace();
    positioned_vectors();
    sparse();
    file_view();
    replacement_pressure();
    shared_file();
    sealing();
    shared_anonymous();
    directories();
    working_directory();
    limits();
    writers[0] = open(b, CREATE | APPEND | 2);
    writers[1] = open(b, APPEND | 1);
    if (writers[0] != 3 || writers[1] != 4) stop(20);
    long fd = zen_call(319, (word)"sync", 0);
    if (fd != 5 || zen_call(77, fd, PAGE)) stop(91);
    left = call6(9, 0, PAGE, 3, 1, fd, 0);
    right = call6(9, 0, PAGE, 3, 1, fd, 0);
    if ((long)left < 0 || (long)right < 0 || left == right || zen_call(3, fd, 0)) stop(92);
    shared_word = call6(9, 0, PAGE, 3, 0x21, -1, 0);
    if ((long)shared_word < 0) stop(115);
    long tid;
    __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                      : "=a"(tid) : "0"(56L), "D"(0x10f00L), "S"(stack + sizeof stack),
                        "d"(child) : "rcx", "r11", "cc", "memory");
    if (tid != 2) stop(21);
    append(0);
    shared_wait();
    if (size(3) != 2048 || zen_call4(17, 3, (word)buf, sizeof buf, 0) != 2048) stop(22);
    int count = 0;
    for (int j = 0; j < 2048; j += 4) {
        if (!__builtin_memcmp(buf + j, "aaaa", 4)) ++count;
        else if (__builtin_memcmp(buf + j, "bbbb", 4)) stop(23);
    }
    if (count != 256) stop(24);
    static const char ok[] = "ELF: private tmp, sparse quota, rename, mmap and 512 atomic appends passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok - 1);
    stop(0);
}

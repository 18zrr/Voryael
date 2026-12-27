/* Isolated x86-64 ELF signal routing. The launch permits four queued records. */
#include "zenith.h"
typedef unsigned long word;
struct info {
    int number, error, code, padding, pid, uid;
    word value, unused[12];
};
_Static_assert(sizeof(struct info) == 128, "x86-64 siginfo");
static const word mask = (1UL << 63) | (1UL << 31) | (1UL << 9);
static const word zero[2];
static unsigned live, caught;
static unsigned char stack[16384] __attribute__((aligned(16)));

__attribute__((noreturn)) static void stop(unsigned status) {
    zen_call(231, status, 0);
    __builtin_unreachable();
}

static long send(word tid, unsigned sig, word val) {
    struct info s;
    /* Supply wrong credentials, signal number, errno and padding. */
    for (unsigned i = 0; i < sizeof s; ++i) ((unsigned char *)&s)[i] = 0xa5;
    s.code = -1;
    s.value = val;
    return tid ? zen_call4(297, 1, tid, sig, (word)&s) : zen_call3(129, 1, sig, (word)&s);
}

static void take(unsigned sig, int code, word value, unsigned fail) {
    struct info s;
    if (zen_call4(128, (word)&mask, (word)&s, (word)zero, 8) != sig ||
        s.number != (int)sig || s.error || s.code != code || s.padding || s.pid != 1 ||
        s.uid != zen_call(102, 0, 0) || s.value != value) stop(fail);
    for (unsigned i = 0; i < 12; ++i) if (s.unused[i]) stop(fail);
}

__attribute__((naked)) static void restore(void) {
    __asm__ volatile ("mov $15,%eax; syscall; ud2");
}

static void handler(int sig) {
    if (sig != 32) stop(28);
    ++caught;
}

struct context {
    word flags, link, base, active, size, regs[23], fp, reserved[8], blocked[16];
};
_Static_assert(__builtin_offsetof(struct context, blocked) == 296, "x86-64 uc_sigmask");
#ifdef SMALL_ALTSTACK
static unsigned char alternate[2048] __attribute__((aligned(4096)));
#else
static unsigned char alternate[16384] __attribute__((aligned(4096)));
#endif
static volatile unsigned delivered;
static word outer, avx;
static const word pattern[] = {0x1122334455667788, 77, 89, 0x9988776655443322};

static void detailed(int sig, struct info *s, struct context *uc) {
    word local = (word)&s, base = (word)alternate;
    if (s->number != sig || s->code != -1 || s->pid != 1 || s->error || s->padding ||
        s->uid != zen_call(102, 0, 0) || uc->link || uc->base != base ||
        uc->size != sizeof alternate || uc->active != delivered ||
        local < base || local >= base + sizeof alternate ||
        (word)uc < local || (word)s < (word)(uc+1) || uc->fp < (word)(s+1) ||
        uc->fp % 64 || uc->fp + (avx ? 836 : 512) > base + sizeof alternate ||
        uc->flags != 6 + avx || uc->regs[18] != (0x1bUL << 48 | 0x23) ||
        !(uc->regs[17] & 0x200) || !uc->regs[16]) stop(30);
    for (unsigned i = 0; i < 12; ++i) if (s->unused[i]) stop(31);
    for (unsigned i = 1; i < 16; ++i) if (uc->blocked[i]) stop(32);
    for (unsigned i = 0; i < 8; ++i) if (uc->reserved[i]) stop(33);
    unsigned char *fp = (void *)uc->fp;
    if (sig == 32 && !delivered) {
        if (s->value != pattern[0] || uc->blocked[0] != mask || uc->regs[13] != -4UL ||
            uc->regs[15] == 0 || (uc->regs[15] >= base && uc->regs[15] < base + sizeof alternate) ||
            __builtin_memcmp(fp + 160 + 7*16, pattern, 16)) stop(34);
        if (avx && (__builtin_memcmp(fp + 576 + 7*16, pattern+2, 16) ||
                    __builtin_memcmp(fp + 464, "SXPF", 4) ||
                    __builtin_memcmp(fp + 832, "EXPF", 4))) stop(35);
        outer = (word)uc;
        ++delivered;
#ifdef SMALL_ALTSTACK
        static const char entering[] = "ELF: entering nested signal with 2048-byte stack\n";
        zen_call3(1, 1, (word)entering, sizeof entering-1);
#endif
        if (send(1, 64, pattern[3]) || delivered != 2 || s->value != pattern[0]) stop(36);
    } else if (sig == 64 && delivered == 1) {
        if (s->value != pattern[3] || uc->blocked[0] != ((1UL<<31) | (1UL<<9)) ||
            uc->regs[15] >= outer || uc->fp + (avx ? 836 : 512) + 128 > uc->regs[15]) stop(37);
        ++delivered;
    } else stop(38);
    // Neither the snapshot nor a handler's own SIMD changes may replace
    // the kernel's saved return state, even in a nested handler.
    __asm__ volatile ("pxor %%xmm7,%%xmm7" ::: "xmm7");
    for (unsigned i = 0; i < (avx ? 836u : 512u); ++i) ((volatile unsigned char *)fp)[i] = 0xff;
    for (unsigned i = 0; i < sizeof *uc; ++i) ((volatile unsigned char *)uc)[i] = 0xff;
}

static void ordinary(int sig, struct info *s, struct context *uc) {
    const unsigned char *fp = (void *)uc->fp;
    if (sig != 10 || s->number != sig || s->code != (delivered == 2 ? 0 : -6) ||
        s->value || s->pid != 1 || s->uid != zen_call(102, 0, 0) || uc->active != 2 ||
        uc->base || uc->size || uc->blocked[0] || uc->regs[13] ||
        uc->fp + (avx ? 836 : 512) + 128 > uc->regs[15]) stop(42);
    // FLD1 places the logical top in the last physical x87 register.
    if (fp[4] != 0x80 || fp[39] != 0x80 || fp[40] != 0xff || fp[41] != 0x3f) stop(43);
    for (unsigned i = 5; i < 24; ++i) if (fp[i]) stop(44);
    for (unsigned i = 42; i < 160; ++i) if (fp[i]) stop(45);
    __asm__ volatile ("fninit" ::: "st");
    ++delivered;
}

static void inspect_normal(void) {
    word disabled[] = {0, 2, 0};
    word action[] = {(word)ordinary, 0x04000004, (word)restore, 0};
    if (zen_call(131, (word)disabled, 0) || zen_call4(13, 10, (word)action, 0, 8)) stop(46);
    for (unsigned i = 0; i < 2; ++i) {
        long result;
        word popped, changed;
        // No compiler-generated stack accesses between planting and
        // verifying the red-zone canaries. The handler resets the FPU.
        __asm__ volatile (
            "fninit; fld1; mov $16,%%ecx;"
            "1: movq $0x13579,-136(%%rsp,%%rcx,8); loop 1b;"
            "syscall; mov $16,%%ecx; xor %%edx,%%edx;"
            "2: cmpq $0x13579,-136(%%rsp,%%rcx,8); je 3f; inc %%edx; 3: loop 2b;"
            "fstpl %2"
            : "=a"(result), "=d"(changed), "=m"(popped)
            : "0"(i ? 200L : 62L), "D"(1L), "S"(10L)
            : "rcx", "r11", "cc", "memory", "st");
        if (result || changed || delivered != 3+i || popped != 0x3ff0000000000000UL) stop(47);
    }
    static const char ok[] = "ELF: SI_USER, SI_TKILL, red zone and x87 restoration passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok-1);
}

static void inspect_frames(void) {
    word alt[] = {(word)alternate, 0, sizeof alternate};
    word action[] = {(word)detailed, 0x0c000004, (word)restore, 1UL << 9};
    word after = 0, dst[4];
    unsigned a,b,c,d;
    __asm__ volatile ("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "a"(1));
    if ((c & (3u << 27)) == (3u << 27)) {
        __asm__ volatile ("xgetbv" : "=a"(a), "=d"(d) : "c"(0));
        avx = (a & 6) == 6;
    }
    if (zen_call(131, (word)alt, 0) || zen_call4(13, 32, (word)action, 0, 8) ||
        zen_call4(13, 64, (word)action, 0, 8) || zen_call4(14, 2, (word)&mask, 0, 8) ||
        send(0, 32, pattern[0]) || delivered) stop(39);
    long result;
#define SUSPEND(move, reg) \
    __asm__ volatile (move " %2,%%" reg "7; syscall; " move " %%" reg "7,%1" \
        : "=a"(result), "=m"(dst) : "m"(pattern), "0"(130L), "D"(zero), "S"(8L) \
        : "rcx", "r11", "cc", "memory", "xmm7")
    if (avx) SUSPEND("vmovdqu", "ymm");
    else SUSPEND("movdqu", "xmm");
#undef SUSPEND
    if (result != -4 || delivered != 2 || zen_call4(14, 2, (word)zero, (word)&after, 8) ||
        after != mask || zen_call(15, 0, 0) != -22) stop(40);
    for (unsigned i = 0; i < (avx ? 4u : 2u); ++i) if (dst[i] != pattern[i]) stop(41);
    static const char ok[] = "ELF: nested SA_SIGINFO, alternate stack, mask and SIMD restoration passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok-1);
}

static void child(void) {
    word tid = zen_call(186, 0, 0);
    word set = 1UL << 63;
    struct info s;
    if (zen_call4(128, (word)&set, (word)&s, 0, 8) != 64 || s.value != tid ||
        s.code != -1 || send(1, 32, tid) || send(tid, 64, 77)) stop(19);
    // Exit with a pending payload. Neither the record nor its quota
    // charge may survive the reuse of the thread table slot.
    zen_call(60, 0, 0);
    __builtin_unreachable();
}

static void roundtrip(word id) {
    live = 1;
    register word r10 __asm__("r10") = (word)&live;
    long tid;
    __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                      : "=a"(tid) : "0"(56L), "D"(0x210f00L), "S"(stack+sizeof stack),
                        "d"(child), "r"(r10) : "rcx", "r11", "cc", "memory");
    if (tid != (long)id || send(id, 64, id)) stop(20);
    while (__atomic_load_n(&live, __ATOMIC_ACQUIRE)) zen_call(24, 0, 0);
    if (send(id, 64, 0) != -3) stop(21);
    take(32, -1, id, 22);
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    struct info bad = {0};
    word pending;
    if (zen_call4(14, 2, (word)&mask, 0, 8) ||
        zen_call3(129, 1, 32, (word)&bad) != -1 ||
        zen_call3(129, 1, 32, ~0UL) != -14 ||
        zen_call4(297, 1, 1, 32, ~0UL) != -14 ||
        zen_call3(129, 2, 32, (word)&bad) != -3 ||
        send(1, 65, 0) != -22 || send(1, 0, 0)) stop(1);
    if (send(0, 64, ~0UL) || send(0, 64, 0) || send(1, 32, 13) ||
        send(0, 10, 14) || send(0, 10, 15) || send(1, 32, 16) != -11 ||
        zen_call4(128, (word)&mask, ~0UL, (word)zero, 8) != -14 ||
        zen_call(127, (word)&pending, 8) || pending != mask) stop(2);
    take(10, -1, 14, 3);
    if (send(1, 32, 16)) stop(4);
    take(32, -1, 13, 5);
    take(32, -1, 16, 6);
    take(64, -1, ~0UL, 7);
    if (zen_call(127, (word)&pending, 8) || pending != (1UL << 63)) stop(8);
    take(64, -1, 0, 9);
    if (zen_call(200, 1, 32) || zen_call3(234, 1, 1, 32) || zen_call(62, 1, 32) ||
        send(0, 32, 123)) stop(10);
    take(32, -6, 0, 11);
    take(32, -6, 0, 12);
    take(32, 0, 0, 13);
    take(32, -1, 123, 14);
    for (word i = 2; i < 130; ++i) roundtrip(i);
    word ignore[4] = {1, 0, 0, 0};
    word action[4] = {(word)handler, 0x04000000, (word)restore, 0};
    for (unsigned i = 0; i < 4; ++i) if (send(i & 1, 32, i)) stop(23);
    if (zen_call4(13, 32, (word)ignore, 0, 8) || send(1, 32, 88) ||
        zen_call(127, (word)&pending, 8) || pending ||
        zen_call4(13, 32, (word)action, 0, 8)) stop(24);
    for (unsigned i = 0; i < 4; ++i) if (send(0, 32, i)) stop(25);
    if (zen_call4(14, 2, (word)zero, 0, 8) || caught != 4) stop(26);
    if (zen_call4(128, (word)&mask, 0, (word)zero, 8) != -11) stop(27);
    inspect_frames();
    inspect_normal();
    static const char ok[] = "ELF: realtime FIFO, sender validation, quota, 128 retirements and handler delivery passed\n";
    zen_call3(1, 1, (word)ok, sizeof ok-1);
    stop(0);
}

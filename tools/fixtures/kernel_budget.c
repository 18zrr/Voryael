/* Deliberately saturate register-only calls, without yields. The budget
 * allows several elections per tick. Compare charged CPU service, not the
 * number of PIT epochs seen by each competitor. */
#include "voryael.h"
typedef unsigned long word;
enum { TICKS = 100 };
struct results {
    word origin, elapsed[2], batches[2], pid[2], tid[2];
    unsigned char seen[2][TICKS];
};
static struct results *r;

static void report(const char *label, word value) {
    char buf[64];
    unsigned n = 0;
    word scale = 1;
    while (*label) buf[n++] = *label++;
    while (scale <= value / 10) scale *= 10;
    do { buf[n++] = '0' + value / scale % 10; } while ((scale /= 10));
    buf[n++] = '\n';
    if (zen_write(buf, n) != n) zen_exit(1);
}

static void sample(unsigned i) {
    word pid = zen_call(17, 0, 0), tid = zen_call(24, 0, 0);
    if (!pid || !tid || vor_cpu()) zen_exit(2);
    r->pid[i] = pid;
    r->tid[i] = tid;
    if (i) __atomic_store_n(&r->origin, zen_uptime_ticks() + 6, __ATOMIC_RELEASE);
    word origin;
    do { origin = __atomic_load_n(&r->origin, __ATOMIC_ACQUIRE); } while (!origin);
    while (zen_uptime_ticks() < origin) {}
    word start = zen_call(106, 0, 0), batches = 0, prev = 0;
    for (;;) {
        word tick = zen_uptime_ticks() - origin;
        if (tick >= TICKS) break;
        if (tick < prev) zen_exit(3);
        prev = tick;
        r->seen[i][tick] = 1;
        if (zen_call(0, 0, 0) != 1 || zen_call(17, 0, 0) != pid ||
            zen_call(24, 0, 0) != tid) zen_exit(4);
        ++batches;
    }
    r->elapsed[i] = zen_call(106, 0, 0) - start;
    r->batches[i] = batches;
}

static void thread(word arg) {
    if (zen_call(84, 2048, 0) != 1024) zen_exit(5);
    sample(1);
    zen_call(21, 0, 0);
    __builtin_unreachable();
}

static void check(unsigned family) {
    unsigned both = 0, covered = 0;
    for (unsigned j = 0; j < TICKS; ++j) {
        both += r->seen[0][j] && r->seen[1][j];
        covered += r->seen[0][j] || r->seen[1][j];
    }
    word a = r->elapsed[0], b = r->elapsed[1];
    report("light_tsc=", a);
    report("heavy_tsc=", b);
    report("shared_epochs=", both);
    report("covered_epochs=", covered);
    report("light_batches=", r->batches[0]);
    report("heavy_batches=", r->batches[1]);
    if (covered < 90 || !a || !b || a * 60 < (a + b) * 17 || a * 60 > (a + b) * 23 ||
        r->batches[0] < 4096 || r->batches[1] < 4096 ||
        (r->pid[0] != r->pid[1]) != family || (!family && r->tid[0] == r->tid[1])) zen_exit(6);
}

void _start(void) {
    if (vor_set_affinity(1)) zen_exit(7);
    r = (void *)vor_shared_map(4096, VOR_CHILD_WRITE);
    if ((long)r < 1) zen_exit(8);
    long tid = zen_call3(20, (word)thread, 0, 16384);
    if (tid <= 1) zen_exit(9);
    sample(0);
    if (zen_call(22, tid, 0)) zen_exit(10);
    check(0);
    ++r;  /* independent zeroed record in this same shared page */
    long id = vor_fork();
    if (id < 0) zen_exit(11);
    if (!id) {
        if (vor_process_weight(2048) != 1024) zen_exit(12);
        sample(1);
        zen_exit(41);
    }
    sample(0);
    if (vor_wait(id, 0) != 41) zen_exit(13);
    check(1);
    static const char ok[] = "scalar budget, thread and process service passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

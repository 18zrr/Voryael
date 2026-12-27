/* Deliberately leave room for only part of a child's table tree. A failed
 * fork must preserve every parent mapping and release its process lease. */
#include "voryael.h"
typedef unsigned long word;
enum { PAGE = 4096, MAX = 96, COUNT = 32 };
static long runs[MAX];
static volatile unsigned char private[PAGE] __attribute__((aligned(PAGE)));

void _start(void) {
    long initial = vor_table_pages();
    long addr = zen_call4(40, 0, 32 << 20, 3, 0);
    if (addr < 0) zen_exit(1);
    volatile unsigned char *p = (void *)addr;
    for (unsigned j = 0; j < COUNT; j++) p[j << 20] = 100 + j;
    private[4] = 49;
    unsigned n = 0;
    for (word width = 8 << 20; width >= 8 * PAGE; width /= 2) {
        for (;;) {
            long r = vor_shared_map(width, VOR_CHILD_WRITE);
            if (r == -12) break;
            if (r < 0 || n >= MAX) zen_exit(2);
            runs[n++] = r;
            *(volatile word *)r = width;
        }
    }
    long tables = vor_table_pages(), pages = vor_resident_pages();
    if (!n || tables < initial + COUNT) zen_exit(3);
    for (unsigned i = 0; i < 32; i++) {
        if (vor_fork() != -12 || vor_table_pages() != tables ||
            vor_resident_pages() != pages || private[4] != 49 + i) zen_exit(4);
        private[4]++;
        for (unsigned j = 0; j < COUNT; j++) {
            if (p[j << 20] != 100 + j + i) zen_exit(5);
            p[j << 20]++;
        }
    }
    while (n) {
        long r = runs[--n];
        if (*(volatile word *)r < 8 * PAGE || vor_shared_unmap((void *)r)) zen_exit(6);
    }
    if (vor_shared_pages()) zen_exit(7);
    long child = vor_fork();
    if (!child) {
        for (unsigned j = 0; j < COUNT; j++) {
            if (p[j << 20] != 132 + j) zen_exit(8);
            p[j << 20] = 47;
        }
        zen_exit(42);
    }
    if (child < 1 || vor_wait(child, 0) != 42 || private[4] != 81) zen_exit(9);
    for (unsigned j = 0; j < COUNT; j++)
        if (p[j << 20] != 132 + j) zen_exit(10);
    if (zen_call(42, addr, 32 << 20) || vor_table_pages() != initial) zen_exit(11);
    static const char ok[] = "32 failed forks preserved mappings and quota; retry passed\n";
    zen_write(ok, sizeof ok - 1);
    zen_exit(0);
}

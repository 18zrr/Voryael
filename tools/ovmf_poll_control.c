/* Optional Linux host control for test_ovmf_boot.py --control.
 * Request QEMU's built-in fallback fd monitor for just this invocation.
 * No kernel, disk, host settings or other processes are modified.
 * Build: cc -O2 tools/ovmf_poll_control.c -lseccomp -o target/ovmf-poll
 */
#include <errno.h>
#include <seccomp.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fputs("usage: ovmf-poll QEMU [ARGS...]\n", stderr);
        return 2;
    }
    scmp_filter_ctx filter = seccomp_init(SCMP_ACT_ALLOW);
    if (!filter) {
        fputs("cannot initialize the control filter\n", stderr);
        return 1;
    }
    int rc = seccomp_rule_add(filter, SCMP_ACT_ERRNO(ENOSYS), SCMP_SYS(io_uring_setup), 0);
    if (!rc) rc = seccomp_load(filter);
    seccomp_release(filter);
    if (rc) {
        fprintf(stderr, "cannot apply the control filter: %s\n", strerror(-rc));
        return 1;
    }
    execvp(argv[1], argv + 1);
    perror(argv[1]);
    return 1;
}

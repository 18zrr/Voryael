/* Platform services for statically linked Picolibc on the Zenith app ABI. */
#include <errno.h>
#include <malloc.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/lock.h>
#include <sys/mman.h>
#include <sys/time.h>
#include <unistd.h>
#include "zenith.h"

struct __lock { pthread_mutex_t mutex; };
struct __lock __lock___libc_recursive_mutex = { .mutex.type = PTHREAD_MUTEX_RECURSIVE };

void __retarget_lock_acquire_recursive(_LOCK_T lock)
{
    if (pthread_mutex_lock(&lock->mutex)) zen_exit(2);
}

void __retarget_lock_release_recursive(_LOCK_T lock)
{
    if (pthread_mutex_unlock(&lock->mutex)) zen_exit(2);
}

void __retarget_lock_init_recursive(_LOCK_T *lock)
{
    *lock = calloc(1, sizeof(**lock));
    if (!*lock)
        zen_exit(2); /* Picolibc's lock initializer has no error return. */
    (*lock)->mutex.type = PTHREAD_MUTEX_RECURSIVE;
}

void __retarget_lock_close_recursive(_LOCK_T lock) { free(lock); }
void __retarget_lock_init(_LOCK_T *lock) { __retarget_lock_init_recursive(lock); }
void __retarget_lock_close(_LOCK_T lock) { __retarget_lock_close_recursive(lock); }
void __retarget_lock_acquire(_LOCK_T lock) { __retarget_lock_acquire_recursive(lock); }
void __retarget_lock_release(_LOCK_T lock) { __retarget_lock_release_recursive(lock); }

/* Picolibc owns the process heap. Retain the tail of the last mapped page
 * for subsequent byte-sized sbrk requests. A failed growth leaves it intact. */
void *sbrk(ptrdiff_t increment)
{
    static uintptr_t current, end;
    void *result = (void *)-1;
    __LIBC_LOCK();
    if (increment < 0) {
        errno = EINVAL;
        goto out;
    }
    size_t available = end - current;
    if (!end || (size_t)increment > available) {
        size_t need = (size_t)increment - available;
        size_t pages = need ? (need + 4095) & ~(size_t)4095 : 4096;
        long start = zen_heap_grow(pages);
        if (start < 0) {
            errno = ENOMEM;
            goto out;
        }
        if (!end)
            current = (uintptr_t)start;
        else if (end != (uintptr_t)start)
            zen_exit(2); /* Two independent allocators cannot own the break. */
        end = (uintptr_t)start + pages;
    }
    result = (void *)current;
    current += (size_t)increment;
out:
    __LIBC_UNLOCK();
    return result;
}

/* Hooks consumed by Zenith's std::alloc::System. Servo queries usable
 * sizes for Rust and C pointers, so both must come from this same heap. */
void *zen_alloc(size_t size, size_t align)
{
    return align <= _Alignof(max_align_t) ? malloc(size) : memalign(align, size);
}

void zen_dealloc(void *ptr, size_t size, size_t align)
{
    (void)size;
    (void)align;
    free(ptr);
}

int getentropy(void *dst, size_t size)
{
    if (!size)
        return 0;
    if (size > 256 || zen_random(dst, size) != (long)size) {
        errno = EIO;
        return -1;
    }
    return 0;
}

void zen_fill_random(unsigned char *dst, size_t size)
{
    while (size) {
        size_t chunk = size > 256 ? 256 : size;
        if (getentropy(dst, chunk) < 0)
            zen_exit(2);
        dst += chunk;
        size -= chunk;
    }
}

void _exit(int status)
{
    zen_exit((unsigned char)status);
    __builtin_unreachable();
}

/* The boot-app ABI supports terminating the current process, but has no
 * signal handlers or asynchronous signal delivery. */
int raise(int signo)
{
    if (signo == SIGABRT) zen_exit(128 + SIGABRT);
    errno = ENOTSUP;
    return -1;
}

extern int zen_stdio_open(int fd);
static FILE output, errors;
static int console_put(char c, FILE *stream)
{
    return write(stream == &errors ? STDERR_FILENO : STDOUT_FILENO, &c, 1) == 1 ? 0 : _FDEV_ERR;
}
static FILE output = FDEV_SETUP_STREAM(console_put, NULL, NULL, _FDEV_SETUP_WRITE);
static FILE errors = FDEV_SETUP_STREAM(console_put, NULL, NULL, _FDEV_SETUP_WRITE);
/* Boot apps have no input descriptor. Reads from the standard C stream see EOF. */
static int input_eof(FILE *stream) { (void)stream; return _FDEV_EOF; }
static FILE input = FDEV_SETUP_STREAM(NULL, input_eof, NULL, _FDEV_SETUP_READ);
FILE *const stdin = &input;
FILE *const stdout = &output;
FILE *const stderr = &errors;

ssize_t write(int fd, const void *buf, size_t size)
{
    if ((fd != STDOUT_FILENO && fd != STDERR_FILENO) || !zen_stdio_open(fd)) {
        errno = EBADF;
        return -1;
    }
    if (!size)
        return 0;
    long written = zen_write(buf, size < 4096 ? size : 4096);
    if (written < 0) {
        errno = EFAULT;
        return -1;
    }
    return written;
}

int clock_gettime(clockid_t clock, struct timespec *out)
{
    if (clock == CLOCK_MONOTONIC) {
        long ticks = zen_uptime_ticks();
        *out = (struct timespec){ticks / 100, ticks % 100 * 10000000};
        return 0;
    }
    if (clock == CLOCK_REALTIME) {
        long seconds = zen_call(15, 0, 0);
        if (seconds >= 0) {
            *out = (struct timespec){seconds, 0};
            return 0;
        }
        errno = EIO;
    } else {
        errno = EINVAL;
    }
    return -1;
}

int gettimeofday(struct timeval *out, void *zone)
{
    (void)zone;
    struct timespec ts;
    if (clock_gettime(CLOCK_REALTIME, &ts)) return -1;
    *out = (struct timeval){ts.tv_sec, ts.tv_nsec / 1000};
    return 0;
}

static int vm_result(long result)
{
    if (result >= 0) return 0;
    errno = (int)-result;
    return -1;
}

void *mmap(void *address, size_t length, int prot, int flags, int fd, off_t offset)
{
    if ((flags & ~MAP_FIXED) != (MAP_PRIVATE | MAP_ANONYMOUS) || fd != -1 || offset != 0) {
        errno = ENOTSUP;
        return MAP_FAILED;
    }
    long result = zen_call4(40, (unsigned long)address, length, prot, !!(flags & MAP_FIXED));
    return vm_result(result) == 0 ? (void *)result : MAP_FAILED;
}
int mprotect(void *address, size_t length, int prot)
{
    return vm_result(zen_call3(41, (unsigned long)address, length, prot));
}
int munmap(void *address, size_t length)
{
    return vm_result(zen_call(42, (unsigned long)address, length));
}
int madvise(void *address, size_t length, int advice)
{
    if (advice != POSIX_MADV_DONTNEED) {
        errno = ENOTSUP;
        return -1;
    }
    return vm_result(zen_call(43, (unsigned long)address, length));
}

long sysconf(int name)
{
    switch (name) {
    case _SC_PAGESIZE: return 4096;
    case _SC_NPROCESSORS_ONLN:
    case _SC_NPROCESSORS_CONF: return 1; /* All app threads run on the boot CPU. */
    default: errno = EINVAL; return -1;
    }
}

pid_t getpid(void) { return (pid_t)zen_call(17, 0, 0); }

int nanosleep(const struct timespec *duration, struct timespec *remaining)
{
    (void)remaining; /* The native wait has no signal interruption. */
    if (duration->tv_sec < 0 || duration->tv_nsec < 0 || duration->tv_nsec >= 1000000000L) {
        errno = EINVAL;
        return -1;
    }
    if (duration->tv_sec || duration->tv_nsec) {
        unsigned word = 0;
        unsigned long ticks, deadline = zen_uptime_ticks();
        unsigned long fraction = (duration->tv_nsec + 9999999) / 10000000 + 1;
        if (__builtin_mul_overflow((unsigned long)duration->tv_sec, 100UL, &ticks) ||
            __builtin_add_overflow(deadline, ticks, &deadline) ||
            __builtin_add_overflow(deadline, fraction, &deadline))
            deadline = UINT64_MAX - 1;
        while (zen_call3(26, (unsigned long)&word, 0, deadline) != -110) {}
    }
    return 0;
}

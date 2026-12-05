#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>
#include "zenith.h"

_Static_assert(sizeof(off_t) == sizeof(int64_t) && (off_t)-1 < 0, "Rust off_t ABI");
_Static_assert(ENOSPC == 28 && sizeof(uintptr_t) == sizeof(void *), "Rust libc constants and pointer ABI");
_Static_assert(sizeof(clockid_t) == sizeof(unsigned long) && CLOCK_MONOTONIC == 4, "Rust clock ABI");
_Static_assert(sizeof(struct timespec) == 16 && offsetof(struct timespec, tv_nsec) == 8, "Rust timespec ABI");

/* Deliberately use errno from C: the main thread and worker must not share it. */
int *probe_errno(void) { return &errno; }

long probe_read(void *dst, size_t count, size_t offset) { return zen_document_read(dst, count, offset); }

int probe_document_streams(void)
{
    struct stat st;
    if (stat("/document", &st) || !S_ISREG(st.st_mode) || st.st_size < 1) return 1;
    if (open("/document", O_WRONLY) != -1 || errno != EROFS) return 2;
    if (open("/other", O_RDONLY) != -1 || errno != ENOENT) return 3;
    int a = open("/document", O_RDONLY), b = open("/document", O_RDONLY);
    char first, last, expected;
    if (a < 0 || b < 0 || a == b || lseek(a, -1, SEEK_END) != st.st_size - 1) return 4;
    if (read(a, &last, 1) != 1 || read(a, &last, 1) != 0 ||
        probe_read(&expected, 1, st.st_size - 1) != 1 || last != expected) return 5;
    if (read(b, &first, 1) != 1 || probe_read(&expected, 1, 0) != 1 || first != expected) return 6;
    if (close(a) || read(a, &first, 1) != -1 || errno != EBADF || close(b)) return 7;
    return 0;
}

static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static pthread_rwlock_t rw = PTHREAD_RWLOCK_INITIALIZER;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static pthread_key_t key;
static unsigned entered, ready, value, initialized;
static atomic_uint destructed;
static int valid_stack(size_t minimum)
{
    pthread_attr_t attr;
    void *base;
    size_t size;
    if (pthread_getattr_np(pthread_self(), &attr) || pthread_attr_getstack(&attr, &base, &size))
        return 0;
    uintptr_t offset = (uintptr_t)&attr - (uintptr_t)base;
    return size >= minimum && offset < size && !pthread_attr_destroy(&attr);
}

static void init(void) { ++initialized; }
static void drop(void *p)
{
    if (p == &value) atomic_fetch_add(&destructed, 1);
}
static void *worker(void *data)
{
    int ok = valid_stack(1024 * 1024) && !pthread_setspecific(key, data) && !pthread_once(&once, init);
    pthread_mutex_lock(&mutex);
    ++entered;
    pthread_cond_broadcast(&cv);
    while (!ready) pthread_cond_wait(&cv, &mutex);
    pthread_mutex_unlock(&mutex);
    pthread_rwlock_wrlock(&rw);
    ++value;
    pthread_rwlock_unlock(&rw);
    return ok ? pthread_getspecific(key) : NULL;
}

int probe_pthreads(void)
{
    pthread_t a, b;
    void *result;
    if (!valid_stack(512 * 1024)) return 7;
    if (pthread_key_create(&key, drop) || pthread_create(&a, NULL, worker, &value) ||
        pthread_create(&b, NULL, worker, &value)) return 1;
    pthread_mutex_lock(&mutex);
    while (entered < 2) pthread_cond_wait(&cv, &mutex);
    if (pthread_mutex_trylock(&mutex) != EBUSY) return 2;
    pthread_rwlock_rdlock(&rw);
    if (pthread_rwlock_trywrlock(&rw) != EBUSY) return 11;
    ready = 1;
    pthread_cond_broadcast(&cv);
    pthread_mutex_unlock(&mutex);
    sched_yield(); /* Workers contend on the held read lock. */
    if (value) return 3;
    pthread_rwlock_unlock(&rw);
    if (pthread_join(a, &result) || result != &value ||
        pthread_join(b, &result) || result != &value) return 4;
    if (value != 2 || initialized != 1 || atomic_load(&destructed) != 2) return 5;
    if (pthread_rwlock_trywrlock(&rw) || pthread_rwlock_unlock(&rw)) return 12;
    struct timespec past = {0, 0};
    pthread_mutex_lock(&mutex);
    int rc = pthread_cond_timedwait(&cv, &mutex, &past);
    pthread_mutex_unlock(&mutex);
    if (rc != ETIMEDOUT) return 6;
    pthread_attr_t dead;
    if (pthread_getattr_np(a, &dead) != ESRCH) return 8;
    pthread_condattr_t attr;
    pthread_cond_t timer;
    if (pthread_condattr_init(&attr) || pthread_condattr_setclock(&attr, CLOCK_MONOTONIC) ||
        pthread_cond_init(&timer, &attr) || pthread_condattr_destroy(&attr)) return 9;
    long deadline = zen_uptime_ticks() + 3;
    struct timespec until = {deadline / 100, (deadline % 100) * 10000000};
    pthread_mutex_lock(&mutex);
    rc = pthread_cond_timedwait(&timer, &mutex, &until);
    pthread_mutex_unlock(&mutex);
    return rc == ETIMEDOUT && zen_uptime_ticks() >= deadline && !pthread_cond_destroy(&timer) ? 0 : 10;
}

int probe_rust_worker_key(void) { return pthread_setspecific(key, &value); }
int probe_rust_worker_exited(void)
{
    return atomic_load(&destructed) == 3 && pthread_key_delete(key) == 0;
}

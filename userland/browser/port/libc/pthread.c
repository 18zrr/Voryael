#include "pthread.h"
#include "zenith.h"
#include <errno.h>
#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/lock.h>

static void wake(void *word, unsigned count) { zen_call(27, (unsigned long)word, count); }
static long wait_word(void *word, unsigned value, unsigned long deadline)
{
    return zen_call3(26, (unsigned long)word, value, deadline);
}

pthread_t pthread_self(void)
{
    static _Thread_local pthread_t tid;
    if (!tid)
        tid = zen_call(24, 0, 0);
    return tid;
}

int pthread_equal(pthread_t a, pthread_t b) { return a == b; }
int sched_yield(void) { zen_call(25, 0, 0); return 0; }

int pthread_attr_init(pthread_attr_t *attr) { *attr = (pthread_attr_t){ .stack_size = 1024 * 1024 }; return 0; }
int pthread_attr_destroy(pthread_attr_t *attr) { (void)attr; return 0; }
int pthread_attr_setstacksize(pthread_attr_t *attr, size_t size)
{
    if (size < 4096 || size > 8 * 1024 * 1024)
        return EINVAL;
    attr->stack_size = size;
    return 0;
}

struct entry { void *(*run)(void *); void *arg; };
static void start(void *opaque)
{
    struct entry work = *(struct entry *)opaque;
    free(opaque);
    pthread_exit(work.run(work.arg));
}

int pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*fn)(void *), void *arg)
{
    struct entry *entry = malloc(sizeof(*entry));
    if (!entry)
        return EAGAIN;
    *entry = (struct entry){fn, arg};
    long id = zen_call3(20, (unsigned long)start, (unsigned long)entry, attr ? attr->stack_size : 1024 * 1024);
    if (id < 0) {
        free(entry);
        return id == -22 ? EINVAL : EAGAIN;
    }
    *thread = id;
    return 0;
}

static int handle_error(long rc)
{
    switch (rc) {
    case 0: return 0;
    case -3: return ESRCH;
    case -35: return EDEADLK;
    case -14: return EFAULT;
    default: return EINVAL;
    }
}
int pthread_join(pthread_t id, void **out) { return handle_error(zen_call(28, id, (unsigned long)out)); }
int pthread_detach(pthread_t id) { return handle_error(zen_call(23, id, 0)); }

int pthread_getattr_np(pthread_t thread, pthread_attr_t *attr)
{
    struct { uintptr_t base; size_t size; } info;
    int rc = handle_error(zen_call(29, thread, (unsigned long)&info));
    if (!rc) *attr = (pthread_attr_t){ .stack_size = info.size, .stack_base = (void *)info.base };
    return rc;
}

int pthread_attr_getstack(const pthread_attr_t *attr, void **base, size_t *size)
{
    *base = attr->stack_base;
    *size = attr->stack_size;
    return 0;
}

int pthread_mutexattr_init(pthread_mutexattr_t *attr) { attr->type = PTHREAD_MUTEX_NORMAL; return 0; }
int pthread_mutexattr_destroy(pthread_mutexattr_t *attr) { (void)attr; return 0; }
int pthread_mutexattr_settype(pthread_mutexattr_t *attr, int type)
{
    if (type != PTHREAD_MUTEX_NORMAL && type != PTHREAD_MUTEX_RECURSIVE)
        return EINVAL;
    attr->type = type;
    return 0;
}
int pthread_mutex_init(pthread_mutex_t *lock, const pthread_mutexattr_t *attr)
{
    *lock = (pthread_mutex_t)PTHREAD_MUTEX_INITIALIZER;
    if (attr)
        lock->type = attr->type;
    return 0;
}
int pthread_mutex_destroy(pthread_mutex_t *lock)
{
    return __atomic_load_n(&lock->state, __ATOMIC_RELAXED) ? EBUSY : 0;
}

/* State 0 is free, 1 held, and 2 held with possible waiters. Only the
 * owner touches depth; thread IDs remain unique after a stack is reused. */
int pthread_mutex_trylock(pthread_mutex_t *lock)
{
    unsigned long tid = pthread_self();
    if (lock->type == PTHREAD_MUTEX_RECURSIVE && __atomic_load_n(&lock->owner, __ATOMIC_RELAXED) == tid) {
        if (lock->depth == UINT_MAX)
            return EAGAIN;
        ++lock->depth;
        return 0;
    }
    unsigned expected = 0;
    if (!__atomic_compare_exchange_n(&lock->state, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
        return EBUSY;
    __atomic_store_n(&lock->owner, tid, __ATOMIC_RELAXED);
    lock->depth = 1;
    return 0;
}

int pthread_mutex_lock(pthread_mutex_t *lock)
{
    int rc = pthread_mutex_trylock(lock);
    if (rc != EBUSY)
        return rc;
    while (__atomic_exchange_n(&lock->state, 2, __ATOMIC_ACQUIRE) != 0)
        wait_word(&lock->state, 2, ULONG_MAX);
    __atomic_store_n(&lock->owner, pthread_self(), __ATOMIC_RELAXED);
    lock->depth = 1;
    return 0;
}

int pthread_mutex_unlock(pthread_mutex_t *lock)
{
    if (__atomic_load_n(&lock->owner, __ATOMIC_RELAXED) != pthread_self())
        return EPERM;
    if (--lock->depth == 0) {
        __atomic_store_n(&lock->owner, 0, __ATOMIC_RELAXED);
        if (__atomic_exchange_n(&lock->state, 0, __ATOMIC_RELEASE) == 2)
            wake(&lock->state, 1);
    }
    return 0;
}

int pthread_condattr_init(pthread_condattr_t *attr) { *attr = (pthread_condattr_t){0}; return 0; }
int pthread_condattr_destroy(pthread_condattr_t *attr) { (void)attr; return 0; }
int pthread_condattr_setclock(pthread_condattr_t *attr, clockid_t clock)
{
    if (clock != CLOCK_MONOTONIC && clock != CLOCK_REALTIME) return EINVAL;
    attr->monotonic = clock == CLOCK_MONOTONIC;
    return 0;
}

int pthread_cond_init(pthread_cond_t *cond, const pthread_condattr_t *attr)
{
    if (attr && attr->shared) return ENOTSUP;
    cond->sequence = 0;
    cond->monotonic = attr && attr->monotonic;
    return 0;
}
int pthread_cond_destroy(pthread_cond_t *cond) { (void)cond; return 0; }

static int notify(pthread_cond_t *cond, unsigned count)
{
    __atomic_add_fetch(&cond->sequence, 1, __ATOMIC_RELEASE);
    wake(&cond->sequence, count);
    return 0;
}
int pthread_cond_signal(pthread_cond_t *cond) { return notify(cond, 1); }
int pthread_cond_broadcast(pthread_cond_t *cond) { return notify(cond, UINT_MAX); }

static int cond_wait(pthread_cond_t *cond, pthread_mutex_t *mutex, unsigned long deadline)
{
    unsigned sequence = __atomic_load_n(&cond->sequence, __ATOMIC_ACQUIRE);
    int rc = pthread_mutex_unlock(mutex);
    if (rc) return rc;
    long waited = wait_word(&cond->sequence, sequence, deadline);
    rc = pthread_mutex_lock(mutex);
    return rc ? rc : waited == -110 ? ETIMEDOUT : 0;
}
int pthread_cond_wait(pthread_cond_t *cond, pthread_mutex_t *mutex)
{
    return cond_wait(cond, mutex, ULONG_MAX);
}
int pthread_cond_timedwait(pthread_cond_t *cond, pthread_mutex_t *mutex, const struct timespec *until)
{
    if (until->tv_nsec < 0 || until->tv_nsec >= 1000000000L) return EINVAL;
    long now = 0;
    unsigned long deadline = 0;
    if (!cond->monotonic) {
        now = zen_call(15, 0, 0);
        if (now < 0) return EIO;
        deadline = zen_uptime_ticks();
    }
    if (until->tv_sec >= now) {
        unsigned long seconds = until->tv_sec - now;
        unsigned long fraction = (until->tv_nsec + 9999999) / 10000000;
        if (__builtin_mul_overflow(seconds, 100UL, &seconds) ||
            __builtin_add_overflow(deadline, seconds, &deadline) ||
            __builtin_add_overflow(deadline, fraction, &deadline))
            deadline = ULONG_MAX - 1;
    }
    return cond_wait(cond, mutex, deadline);
}

int pthread_rwlock_init(pthread_rwlock_t *lock, const pthread_rwlockattr_t *attr)
{
    if (attr && attr->shared) return ENOTSUP;
    lock->state = 0;
    return 0;
}
int pthread_rwlock_destroy(pthread_rwlock_t *lock)
{
    return __atomic_load_n(&lock->state, __ATOMIC_RELAXED) ? EBUSY : 0;
}
int pthread_rwlock_tryrdlock(pthread_rwlock_t *lock)
{
    int count = __atomic_load_n(&lock->state, __ATOMIC_RELAXED);
    while (count >= 0) {
        if (count == INT_MAX) return EAGAIN;
        if (__atomic_compare_exchange_n(&lock->state, &count, count + 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return 0;
    }
    return EBUSY;
}
int pthread_rwlock_rdlock(pthread_rwlock_t *lock)
{
    int rc;
    while ((rc = pthread_rwlock_tryrdlock(lock)) == EBUSY)
        wait_word(&lock->state, -1, ULONG_MAX);
    return rc;
}
int pthread_rwlock_trywrlock(pthread_rwlock_t *lock)
{
    int expected = 0;
    return __atomic_compare_exchange_n(&lock->state, &expected, -1, 0,
                                       __ATOMIC_ACQUIRE, __ATOMIC_RELAXED) ? 0 : EBUSY;
}
int pthread_rwlock_wrlock(pthread_rwlock_t *lock)
{
    int expected = 0;
    while (!__atomic_compare_exchange_n(&lock->state, &expected, -1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
        wait_word(&lock->state, expected, ULONG_MAX);
        expected = 0;
    }
    return 0;
}
int pthread_rwlock_unlock(pthread_rwlock_t *lock)
{
    if (__atomic_load_n(&lock->state, __ATOMIC_RELAXED) < 0) {
        __atomic_store_n(&lock->state, 0, __ATOMIC_RELEASE);
    } else if (__atomic_sub_fetch(&lock->state, 1, __ATOMIC_RELEASE) != 0) {
        return 0;
    }
    wake(&lock->state, UINT_MAX);
    return 0;
}

int pthread_once(pthread_once_t *once, void (*init)(void))
{
    unsigned expected = 0;
    if (__atomic_compare_exchange_n(once, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) {
        init();
        __atomic_store_n(once, 2, __ATOMIC_RELEASE);
        wake(once, UINT_MAX);
    } else {
        while (__atomic_load_n(once, __ATOMIC_ACQUIRE) != 2)
            wait_word(once, 1, ULONG_MAX);
    }
    return 0;
}

/* Key generations prevent a deleted key from inheriting another thread's
 * still-live value. No user destructor runs with the registry lock held. */
#define KEYS 128
static struct { pthread_key_t key; int used; void (*drop)(void *); } keys[KEYS];
static _Thread_local struct { pthread_key_t key; void *value; } values[KEYS];

int pthread_key_create(pthread_key_t *out, void (*drop)(void *))
{
    int rc = EAGAIN;
    __LIBC_LOCK();
    for (unsigned i = 0; i < KEYS; ++i) {
        if (!keys[i].used && keys[i].key <= ULONG_MAX - KEYS) {
            keys[i].key = keys[i].key ? keys[i].key + KEYS : KEYS + i;
            keys[i].drop = drop;
            keys[i].used = 1;
            *out = keys[i].key;
            rc = 0;
            break;
        }
    }
    __LIBC_UNLOCK();
    return rc;
}
int pthread_key_delete(pthread_key_t key)
{
    unsigned i = key % KEYS;
    __LIBC_LOCK();
    int valid = keys[i].used && keys[i].key == key;
    if (valid) keys[i].used = 0;
    __LIBC_UNLOCK();
    return valid ? 0 : EINVAL;
}
void *pthread_getspecific(pthread_key_t key)
{
    unsigned i = key % KEYS;
    return values[i].key == key ? values[i].value : NULL;
}
int pthread_setspecific(pthread_key_t key, const void *value)
{
    unsigned i = key % KEYS;
    __LIBC_LOCK();
    int valid = keys[i].used && keys[i].key == key;
    if (valid) {
        values[i].key = key;
        values[i].value = (void *)value;
    }
    __LIBC_UNLOCK();
    return valid ? 0 : EINVAL;
}
void zen_pthread_cleanup(void)
{
    for (unsigned pass = 0; pass < 4; ++pass) {
        int called = 0;
        for (unsigned i = 0; i < KEYS; ++i) {
            void *value = values[i].value;
            if (!value) continue;
            values[i].value = NULL;
            __LIBC_LOCK();
            void (*drop)(void *) = keys[i].used && keys[i].key == values[i].key ? keys[i].drop : NULL;
            __LIBC_UNLOCK();
            if (drop) {
                drop(value);
                called = 1;
            }
        }
        if (!called) break;
    }
}

extern void zen_rust_thread_cleanup(void) __attribute__((weak));
void pthread_exit(void *value)
{
    if (zen_rust_thread_cleanup)
        zen_rust_thread_cleanup();
    zen_pthread_cleanup();
    zen_call(21, (unsigned long)value, 0);
    __builtin_unreachable();
}

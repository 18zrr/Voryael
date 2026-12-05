/* The boot app's POSIX filesystem contains only an immutable /document,
 * when explicitly granted. SQLite uses its separate profile broker. */
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include "zenith.h"

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static struct { bool open; off_t offset; } documents[8];
static unsigned closed_stdio;

static int fail(int code) { errno = code; return -1; }
static int index_of(int fd)
{
    return fd >= 3 && fd < 3 + (int)(sizeof documents / sizeof *documents) &&
           documents[fd - 3].open ? fd - 3 : -1;
}

static long document_size(const char *path)
{
    if (strcmp(path, "/document") && strcmp(path, "/document.html")) return fail(ENOENT);
    long size = zen_call(38, 0, 0);
    return size < 0 ? fail(-size) : size;
}

int stat(const char *path, struct stat *out)
{
    long size = document_size(path);
    if (size < 0) return -1;
    *out = (struct stat){ .st_mode = S_IFREG | S_IRUSR, .st_nlink = 1, .st_size = size };
    return 0;
}

int open(const char *path, int flags, ...)
{
    if (document_size(path) < 0) return -1;
    if ((flags & (O_ACCMODE | O_CREAT | O_TRUNC)) != O_RDONLY) return fail(EROFS);
    if (flags & ~(O_CLOEXEC | O_NONBLOCK)) return fail(ENOTSUP);
    pthread_mutex_lock(&lock);
    for (unsigned i = 0; i < sizeof documents / sizeof *documents; ++i) {
        if (!documents[i].open) {
            documents[i].open = true;
            documents[i].offset = 0;
            pthread_mutex_unlock(&lock);
            return (int)i + 3;
        }
    }
    pthread_mutex_unlock(&lock);
    return fail(EMFILE);
}

/* The three inherited descriptors are never reassigned. */
int zen_stdio_open(int fd)
{
    return fd >= 0 && fd <= 2 && !(__atomic_load_n(&closed_stdio, __ATOMIC_RELAXED) & (1u << fd));
}

ssize_t read(int fd, void *dst, size_t count)
{
    if (fd == STDIN_FILENO && zen_stdio_open(fd)) return 0;
    pthread_mutex_lock(&lock);
    int i = index_of(fd);
    long n = i < 0 ? -EBADF : zen_document_read(dst, count > 4096 ? 4096 : count, documents[i].offset);
    if (n > 0) documents[i].offset += n;
    pthread_mutex_unlock(&lock);
    return n < 0 ? fail(-n) : n;
}

off_t lseek(int fd, off_t offset, int whence)
{
    if (zen_stdio_open(fd)) return fail(ESPIPE);
    pthread_mutex_lock(&lock);
    int i = index_of(fd);
    off_t result;
    if (i < 0) result = fail(EBADF);
    else {
        off_t base;
        switch (whence) {
        case SEEK_SET: base = 0; break;
        case SEEK_CUR: base = documents[i].offset; break;
        case SEEK_END: base = document_size("/document"); break;
        default: base = fail(EINVAL); break;
        }
        if (base < 0) result = -1;
        else if (__builtin_add_overflow(base, offset, &result)) result = fail(EOVERFLOW);
        else if (result < 0) result = fail(EINVAL);
        else documents[i].offset = result;
    }
    pthread_mutex_unlock(&lock);
    return result;
}

int close(int fd)
{
    if (fd >= 0 && fd <= 2) {
        unsigned mask = 1u << fd;
        return __atomic_fetch_or(&closed_stdio, mask, __ATOMIC_RELAXED) & mask ? fail(EBADF) : 0;
    }
    pthread_mutex_lock(&lock);
    int i = index_of(fd);
    if (i >= 0) documents[i].open = false;
    pthread_mutex_unlock(&lock);
    return i < 0 ? fail(EBADF) : 0;
}

int unlink(const char *path) { return document_size(path) < 0 ? -1 : fail(EROFS); }
ssize_t readlink(const char *path, char *out, size_t size)
{
    (void)out;
    (void)size;
    return document_size(path) < 0 ? -1 : fail(EINVAL);
}

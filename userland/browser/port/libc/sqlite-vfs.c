/* Zenith profile VFS for bundled SQLite. A handle holds exclusive access
 * until close. SQLite uses its rollback journal; no shared-memory/WAL or
 * mmap interfaces are advertised. Temporary tables stay in SQLite memory. */
#include "sqlite3.h"
#include "zenith.h"
#include <limits.h>
#include <stdint.h>
#include <string.h>
#include <time.h>

typedef struct {
    sqlite3_file base;
    long handle;
    int lock;
} ProfileFile;

static int close_file(sqlite3_file *f)
{
    long rc = zen_call(31, ((ProfileFile *)f)->handle, 0);
    f->pMethods = NULL;
    return rc == 0 ? SQLITE_OK : SQLITE_IOERR_CLOSE;
}

static int transfer(sqlite3_file *f, void *data, int count, sqlite3_int64 offset, int writing)
{
    unsigned char *p = data;
    if (count < 0 || offset < 0 || offset > INT64_MAX - count) return SQLITE_IOERR;
    while (count) {
        int chunk = count > 65536 ? 65536 : count;
        long n = zen_call4(writing ? 33 : 32, ((ProfileFile *)f)->handle, (unsigned long)p, chunk, offset);
        if (n != chunk) {
            if (!writing && n >= 0 && n < chunk) {
                memset(p + n, 0, count - n);
                return SQLITE_IOERR_SHORT_READ;
            }
            if (n == -28) return SQLITE_FULL;
            return writing ? SQLITE_IOERR_WRITE : SQLITE_IOERR_READ;
        }
        offset += chunk;
        p += chunk;
        count -= chunk;
    }
    return SQLITE_OK;
}
static int read_file(sqlite3_file *f, void *p, int n, sqlite3_int64 at) { return transfer(f, p, n, at, 0); }
static int write_file(sqlite3_file *f, const void *p, int n, sqlite3_int64 at) { return transfer(f, (void *)p, n, at, 1); }
static int truncate_file(sqlite3_file *f, sqlite3_int64 size)
{
    long rc = zen_call(35, ((ProfileFile *)f)->handle, size);
    if (rc == -28) return SQLITE_FULL;
    return rc == 0 ? SQLITE_OK : SQLITE_IOERR_TRUNCATE;
}
/* Every write/truncate/delete has already committed and flushed the disk. */
static int sync_file(sqlite3_file *f, int flags) { (void)f; (void)flags; return SQLITE_OK; }
static int file_size(sqlite3_file *f, sqlite3_int64 *size)
{
    long rc = zen_call(34, ((ProfileFile *)f)->handle, 0);
    if (rc < 0) return SQLITE_IOERR_FSTAT;
    *size = rc;
    return SQLITE_OK;
}
static int set_lock(sqlite3_file *f, int level) { ((ProfileFile *)f)->lock = level; return SQLITE_OK; }
static int reserved(sqlite3_file *f, int *out) { *out = ((ProfileFile *)f)->lock >= SQLITE_LOCK_RESERVED; return SQLITE_OK; }
static int control(sqlite3_file *f, int op, void *arg)
{
    if (op != SQLITE_FCNTL_LOCKSTATE) return SQLITE_NOTFOUND;
    *(int *)arg = ((ProfileFile *)f)->lock;
    return SQLITE_OK;
}
static int sector_size(sqlite3_file *f) { (void)f; return 512; }
static int characteristics(sqlite3_file *f) { (void)f; return 0; }
static const sqlite3_io_methods methods = {
    .iVersion = 1, .xClose = close_file, .xRead = read_file, .xWrite = write_file,
    .xTruncate = truncate_file, .xSync = sync_file, .xFileSize = file_size,
    .xLock = set_lock, .xUnlock = set_lock, .xCheckReservedLock = reserved,
    .xFileControl = control, .xSectorSize = sector_size, .xDeviceCharacteristics = characteristics,
};

static int open_file(sqlite3_vfs *v, const char *path, sqlite3_file *out, int flags, int *actual)
{
    (void)v;
    out->pMethods = NULL;
    if (!path || flags & (SQLITE_OPEN_DELETEONCLOSE | SQLITE_OPEN_WAL)) return SQLITE_CANTOPEN;
    int mode = (flags & SQLITE_OPEN_READWRITE ? 1 : 0) | (flags & SQLITE_OPEN_CREATE ? 2 : 0)
             | (flags & SQLITE_OPEN_EXCLUSIVE ? 4 : 0);
    long fd = zen_call3(30, (unsigned long)path, strlen(path), mode);
    if (fd == -16) return SQLITE_BUSY;
    if (fd == -28) return SQLITE_FULL;
    if (fd < 0) return SQLITE_CANTOPEN;
    *(ProfileFile *)out = (ProfileFile){ .base.pMethods = &methods, .handle = fd };
    if (actual) *actual = flags;
    return SQLITE_OK;
}
static int remove_file(sqlite3_vfs *v, const char *path, int sync_dir)
{
    (void)v; (void)sync_dir;
    long rc = zen_call(37, (unsigned long)path, strlen(path));
    if (rc == -2) return SQLITE_IOERR_DELETE_NOENT;
    return rc == 0 ? SQLITE_OK : SQLITE_IOERR_DELETE;
}
static int access_file(sqlite3_vfs *v, const char *path, int flags, int *out)
{
    (void)v; (void)flags;
    long rc = zen_call(36, (unsigned long)path, strlen(path));
    if (rc < 0) return SQLITE_IOERR_ACCESS;
    *out = rc != 0;
    return SQLITE_OK;
}
static int full_path(sqlite3_vfs *v, const char *path, int capacity, char *out)
{
    (void)v;
    size_t n = strlen(path);
    if (!n || n >= (size_t)capacity || n > 56 || strchr(path, '/') ||
        !strcmp(path, ".") || !strcmp(path, "..")) return SQLITE_CANTOPEN;
    memcpy(out, path, n + 1);
    return SQLITE_OK;
}

static int randomness(sqlite3_vfs *v, int n, char *out)
{
    (void)v;
    int done = 0;
    while (done < n) {
        int chunk = n - done > 256 ? 256 : n - done;
        if (zen_random(out + done, chunk) != chunk) break;
        done += chunk;
    }
    return done;
}
static int sleep_us(sqlite3_vfs *v, int us)
{
    (void)v;
    if (us <= 0) return 0;
    struct timespec delay = {us / 1000000, us % 1000000 * 1000L};
    long start = zen_uptime_ticks();
    if (nanosleep(&delay, NULL)) return 0;
    long ticks = zen_uptime_ticks() - start;
    return ticks > INT_MAX / 10000 ? INT_MAX : (int)(ticks * 10000);
}
static int julian_ms(sqlite3_vfs *v, sqlite3_int64 *out)
{
    (void)v;
    long now = zen_call(15, 0, 0);
    if (now < 0) return SQLITE_IOERR;
    *out = 210866760000000LL + now * 1000;
    return SQLITE_OK;
}
static int julian_days(sqlite3_vfs *v, double *out)
{
    sqlite3_int64 ms;
    int rc = julian_ms(v, &ms);
    if (rc == SQLITE_OK) *out = (double)ms / 86400000;
    return rc;
}
static int last_error(sqlite3_vfs *v, int n, char *out)
{
    (void)v;
    if (n > 0) *out = '\0';
    return 0;
}
static sqlite3_vfs profile_vfs = {
    .iVersion = 2, .szOsFile = sizeof(ProfileFile), .mxPathname = 56, .zName = "zenith",
    .xOpen = open_file, .xDelete = remove_file, .xAccess = access_file, .xFullPathname = full_path,
    .xRandomness = randomness, .xSleep = sleep_us, .xCurrentTime = julian_days,
    .xGetLastError = last_error, .xCurrentTimeInt64 = julian_ms,
};
int sqlite3_os_init(void) { return sqlite3_vfs_register(&profile_vfs, 1); }
int sqlite3_os_end(void) { return SQLITE_OK; }

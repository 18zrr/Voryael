#ifndef ZENITH_APP_H
#define ZENITH_APP_H

/* Freestanding x86_64 Zenith application ABI, version 1. */
static inline long zen_call3(long number, unsigned long arg1, unsigned long arg2, unsigned long arg3)
{
    long result;
    __asm__ volatile ("syscall" : "=a"(result)
                      : "0"(number), "D"(arg1), "S"(arg2), "d"(arg3)
                      : "rcx", "r11", "cc", "memory");
    return result;
}

static inline long zen_call(long number, unsigned long arg1, unsigned long arg2)
{
    return zen_call3(number, arg1, arg2, 0);
}

static inline long zen_call4(long number, unsigned long arg1, unsigned long arg2,
                             unsigned long arg3, unsigned long arg4)
{
    register unsigned long fourth __asm__("r10") = arg4;
    long result;
    __asm__ volatile ("syscall" : "=a"(result)
                      : "0"(number), "D"(arg1), "S"(arg2), "d"(arg3), "r"(fourth)
                      : "rcx", "r11", "cc", "memory");
    return result;
}

static inline long zen_abi_version(void) { return zen_call(0, 0, 0); }
static inline void zen_exit(unsigned char code)
{
    zen_call(1, code, 0);
    __builtin_unreachable();
}
static inline long zen_write(const void *p, unsigned long n)
{
    return zen_call(2, (unsigned long)p, n);
}
static inline long zen_release(char *p, unsigned long capacity)
{
    return zen_call(3, (unsigned long)p, capacity);
}
static inline long zen_uptime_ticks(void) { return zen_call(4, 0, 0); }
static inline long zen_heap_bytes(void) { return zen_call(5, 0, 0); }
static inline long zen_notify(const char *text, unsigned long length)
{
    return zen_call(6, (unsigned long)text, length);
}

/* Read up to 4096 bytes of the launch-granted document. Zero means EOF. */
static inline long zen_document_read(void *dst, unsigned long len, unsigned long offset)
{
    return zen_call3(7, (unsigned long)dst, len, offset);
}

/* Fill at most 256 bytes; a hardware entropy failure is reported as -5. */
static inline long zen_random(void *dst, unsigned long len)
{
    return zen_call(8, (unsigned long)dst, len);
}

/* Extend the private non-executable heap by whole pages. Returns the old end or a negative error. */
static inline long zen_heap_grow(unsigned long bytes) { return zen_call(9, bytes, 0); }

#endif

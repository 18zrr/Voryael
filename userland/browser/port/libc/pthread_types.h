#ifndef ZENITH_PTHREAD_TYPES_H
#define ZENITH_PTHREAD_TYPES_H
#include <stddef.h>

typedef unsigned long pthread_t;
typedef unsigned long pthread_key_t;
typedef unsigned pthread_once_t;
typedef struct { size_t stack_size; void *stack_base; } pthread_attr_t;
typedef struct { int type; } pthread_mutexattr_t;
typedef struct { unsigned state; unsigned depth; unsigned long owner; int type; } pthread_mutex_t;
typedef struct { unsigned sequence; int monotonic; } pthread_cond_t;
typedef struct { int state; } pthread_rwlock_t;
typedef struct { int shared; int monotonic; } pthread_condattr_t;
typedef struct { int shared; } pthread_rwlockattr_t;
#endif

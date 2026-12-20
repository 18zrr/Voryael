#ifndef VORYAEL_APP_H
#define VORYAEL_APP_H

/* Voryael SDK: the v1 declarations retain their original C names. */
#include "zenith.h"

/* Foreground profile v1. All handles are local to the launching account.
 * 7/38 read immutable stdin; 2 writes stdout (4096 bytes per transfer). */
#define VORYAEL_ABI_VERSION 1
/* Thread, foreground job and paired service masks use logical CPU indices. */
static inline long vor_affinity(void) { return zen_call(97,0,0); }
static inline long vor_set_affinity(unsigned mask) { return zen_call(98,mask,0); }
static inline long vor_cpu(void) { return zen_call(99,0,0); }
static inline long vor_parent(void) { return zen_call(86,0,0); }
static inline long vor_uid(void) { return zen_call(93,0,0); }
static inline long vor_gid(void) { return zen_call(94,0,0); }
static inline long vor_clock_ns(unsigned clock) { return zen_call(95,clock,0); }
static inline long vor_resolution_ns(unsigned clock) { return zen_call(96,clock,0); }
static inline long vor_args(void *dst, unsigned long len, unsigned long offset) {
    return zen_call3(75, (unsigned long)dst, len, offset);
}
static inline long vor_documents(void) { return zen_call(76,0,0); }
static inline long vor_read(unsigned long doc,void *dst,unsigned long len,unsigned long offset) {
    return zen_call4(77,doc,(unsigned long)dst,len,offset);
}
static inline long vor_save(unsigned long doc,const void *src,unsigned long len) {
    return zen_call3(78,doc,(unsigned long)src,len);
}
static inline long vor_key(void) { return zen_call(79,0,0); }
/* Raw terminal input, granted only to the foreground child of Terminal. */
static inline long vor_tty_key(void) { return zen_call(83,0,0); }
/* Nonblocking connected IPv4 streams. Address is the numeric network-order
 * value (e.g. 0x7f000001); the launcher must grant this exact IP and port. */
static inline long vor_connect(unsigned ip,unsigned short port) {return zen_call(50,ip,port);}
static inline long vor_ready(long fd) {return zen_call(51,fd,0);}
static inline long vor_send(long fd,const void *src,unsigned long len) {
    return zen_call3(52,fd,(unsigned long)src,len);
}
static inline long vor_recv(long fd,void *dst,unsigned long len) {
    return zen_call3(53,fd,(unsigned long)dst,len);
}
static inline long vor_close(long fd) {return zen_call(54,fd,0);}
static inline long vor_present(const void *rgba,unsigned long width,unsigned long height) {
    return zen_call3(65,(unsigned long)rgba,width,height);
}

#endif

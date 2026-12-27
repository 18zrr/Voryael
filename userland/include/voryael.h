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
static inline long vor_pgrp(void) { return zen_call(103,0,0); }
static inline long vor_session(void) { return zen_call(104,0,0); }
/* Native thread policy hint: balanced, performance or efficiency. */
enum vor_policy { VOR_BALANCED, VOR_PERFORMANCE, VOR_EFFICIENCY };
static inline long vor_policy_set(enum vor_policy policy) { return zen_call(105,policy,0); }
static inline long vor_thread_tsc(void) { return zen_call(106,0,0); }
static inline long vor_migrations(void) { return zen_call(107,0,0); }
/* Interrupt a parked wait or join within this process. No forced unwind. */
static inline long vor_interrupt(unsigned long tid) { return zen_call(108,tid,0); }
/* A snapshot within this process. Zero selects the caller. A joinable
 * thread retains its final counters until join or detach. */
enum vor_thread_state {
    VOR_RUNNABLE = 1, VOR_WAIT_WORD, VOR_JOINING, VOR_WAIT_NETWORK,
    VOR_WAIT_IO, VOR_WAIT_SHARED, VOR_WAIT_CHILD, VOR_WAIT_IPC, VOR_FINISHED
};
struct vor_thread_usage {
    unsigned long tid, state, affinity, runtime_tsc, migrations, slices, detached;
};
static inline long vor_thread_usage(unsigned long tid, struct vor_thread_usage *out) {
    return zen_call3(133,tid,(unsigned long)out,sizeof *out);
}
/* The respective profile or network capability is required.
 * The kernel copies outgoing data on submission.
 * Wait for a ticket (zero selects any), then collect it exactly once.
 * A zero deadline polls, other deadlines are absolute uptime ticks. */
static inline long vor_submit_read(long fd, unsigned long offset, unsigned long len) {
    return zen_call3(90,fd,offset,len);
}
static inline long vor_submit_write(long fd, const void *src, unsigned long len, unsigned long offset) {
    return zen_call4(109,fd,(unsigned long)src,len,offset);
}
static inline long vor_cancel(long ticket) { return zen_call(91,ticket,0); }
static inline long vor_io_wait(long ticket, unsigned long deadline) { return zen_call(110,ticket,deadline); }
static inline long vor_submit_send(long fd, const void *src, unsigned long len) {
    return zen_call3(111,fd,(unsigned long)src,len);
}
static inline long vor_submit_recv(long fd, unsigned long len) {
    return zen_call(112,fd,len);
}
static inline long vor_collect(long ticket, void *dst, unsigned long len) {
    return zen_call3(92,ticket,(unsigned long)dst,len);
}
/* Private 4 KiB backing pages, including padding within dense runs. */
static inline long vor_resident_pages(void) { return zen_call(113,0,0); }
/* Replace all-zero private pages with read-only zero aliases, preserving
 * the original mapping rights. Accepts 1..512 pages; returns leaves changed. */
static inline long vor_reclaim_zeros(void *base, unsigned long pages) {
    return zen_call(131,(unsigned long)base,pages);
}
/* One file snapshot per handle. Writes remain private until explicit
 * compare-and-commit; unmap and exit discard any uncommitted changes. */
enum vor_view { VOR_READ_ONLY, VOR_PRIVATE, VOR_COMMIT };
static inline long vor_profile_map(long fd, unsigned long offset, unsigned long length, enum vor_view mode) {
    return zen_call4(114,fd,offset,length,mode);
}
static inline long vor_profile_sync(void *base) { return zen_call(115,(unsigned long)base,0); }
static inline long vor_profile_unmap(void *base) { return zen_call(116,(unsigned long)base,0); }
/* Re-read the same inode into this view. A private copy is preserved
 * unless the caller explicitly consents to losing uncommitted changes. */
enum vor_refresh { VOR_REFRESH_CLEAN, VOR_REFRESH_DISCARD };
static inline long vor_profile_refresh(void *base, enum vor_refresh policy) {
    return zen_call(132,(unsigned long)base,policy);
}
/* Requires administrator-enabled swap on a persistent account disk. */
static inline long vor_swapped_pages(void) { return zen_call(117,0,0); }
static inline long vor_pageout(void *base, unsigned long pages) {
    return zen_call(118,(unsigned long)base,pages);
}
/* Native boot process tree. Fork is restricted to the sole main thread.
 * The child inherits private memory via COW and explicitly shared segments.
 * No file, network, document or desktop authority is inherited. */
static inline long vor_fork(void) { return zen_call(87,0,0); }
static inline long vor_wait(long pid, int poll) { return zen_call(88,pid,poll); }
static inline long vor_kill(long pid, int signal) { return zen_call(89,pid,signal); }
enum vor_inherit { VOR_CHILD_READ = 1, VOR_CHILD_WRITE = 3 };
static inline long vor_shared_map(unsigned long length, enum vor_inherit access) {
    return zen_call(119,length,access);
}
static inline long vor_shared_unmap(void *base) { return zen_call(120,(unsigned long)base,0); }
static inline long vor_shared_pages(void) { return zen_call(121,0,0); }
static inline long vor_message_send(long pid, const void *src, unsigned long len) {
    return zen_call3(122,pid,(unsigned long)src,len);
}
static inline long vor_message_receive(long pid, void *dst, unsigned long len, int block) {
    return zen_call4(123,pid,(unsigned long)dst,len,block);
}
static inline long vor_process_weight(unsigned weight) { return zen_call(124,weight,0); }
static inline long vor_shared_wait(unsigned *word, unsigned expected, unsigned long deadline) {
    return zen_call3(125,(unsigned long)word,expected,deadline);
}
static inline long vor_shared_wake(unsigned *word, unsigned long count) {
    return zen_call(126,(unsigned long)word,count);
}
enum vor_peer_event { VOR_READABLE = 1, VOR_WRITABLE = 2, VOR_HANGUP = 4 };
static inline long vor_message_watch(long pid, unsigned events, unsigned long deadline) {
    return zen_call3(127,pid,events,deadline);
}
enum vor_process_state { VOR_RUNNING = 1, VOR_WAITING = 2, VOR_TERMINATED = 3 };
struct vor_usage {
    unsigned long pid, parent, group, session, state, threads, runtime_tsc, migrations;
    unsigned long resident_pages, shared_pages, swapped_pages, tickets, messages;
};
/* Zero selects self. Only a direct outstanding child can be queried by PID. */
static inline long vor_process_usage(long pid, struct vor_usage *out) {
    return zen_call3(128,pid,(unsigned long)out,sizeof *out);
}
/* Number of process-owned hardware tables, including the supervisor alias. */
static inline long vor_table_pages(void) { return zen_call(129,0,0); }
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
/* Network-granted native threads: wait for up to 256 captured interests.
 * The deadline is absolute uptime ticks; zero polls. Only occurred changes. */
enum vor_tcp_event { VOR_TCP_READ = 1, VOR_TCP_WRITE = 2, VOR_TCP_ERROR = 4, VOR_TCP_FIN = 8 };
struct vor_tcp_watch { unsigned fd; unsigned short interests, occurred; };
static inline long vor_tcp_poll(struct vor_tcp_watch *w, unsigned long n, unsigned long deadline) {
    return zen_call3(130,(unsigned long)w,n,deadline);
}
static inline long vor_present(const void *rgba,unsigned long width,unsigned long height) {
    return zen_call3(65,(unsigned long)rgba,width,height);
}

#endif

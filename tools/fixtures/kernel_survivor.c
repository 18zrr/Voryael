/* A raw x86-64 ELF using Voryael's compatibility ABI. The main thread
 * leaves slot zero permanently. The next 128 children reuse that slot. */
#include "zenith.h"
typedef unsigned long word;
static unsigned char stacks[2][16384] __attribute__((aligned(16)));
static unsigned char source[8192+64] __attribute__((aligned(4096)));
static unsigned char output[8192+64] __attribute__((aligned(4096)));
static unsigned leader=1, alive, entered;
static int timer, rd, wr, reply[2];
struct vector { unsigned char *ptr; word len; };
struct event { unsigned flags; word tag; } __attribute__((packed));

__attribute__((noreturn)) static void stop(unsigned status) {
    zen_call(231,status,0);
    __builtin_unreachable();
}

static void check(int yes, unsigned code) { if (!yes) stop(code); }
static unsigned get(unsigned *v) { return __atomic_load_n(v,__ATOMIC_ACQUIRE); }
static void set(unsigned *v, unsigned n) { __atomic_store_n(v,n,__ATOMIC_RELEASE); }
static void send(int fd, void *p, word n) { check(zen_call3(1,fd,(word)p,n)==(long)n,11); }
static void receive(int fd, void *p, word n) { check(zen_call3(0,fd,(word)p,n)==(long)n,12); }
static void close_fd(int fd) { check(!zen_call(3,fd,0),13); }
static long clone(unsigned stack, void (*fn)(void)) {
    long tid;
    __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                      : "=a"(tid) : "0"(56L),"D"(0x10f00L),"S"(stacks[stack]+sizeof stacks[stack]),
                        "d"(fn) : "rcx","r11","cc","memory");
    return tid;
}

static void worker(void) {
    unsigned tid=get(&alive);
    check(tid>=3 && zen_call(218,(word)&alive,0)==tid,14);
    set(&entered,tid);
    word signal=0;
    receive(rd,&signal,sizeof signal);
    check(signal==tid,15);
    signal*=37;
    send(reply[1],&signal,sizeof signal);
    zen_call(60,0,0);
    __builtin_unreachable();
}

#ifdef PARKED
static int hold[2];
static unsigned gate[2];
static void confirm_parked(void) {
    /* A store just before a read doesn't prove the caller has blocked.
     * Move the subscription without waking it. Only then can we remove
     * the timer that excludes elections during setup. */
    long moved;
    do {
        register word count __asm__("r10") = 1;
        register word dest __asm__("r8") = (word)&gate[1];
        __asm__ volatile ("syscall" : "=a"(moved)
                          : "0"(202L), "D"(gate), "S"(131L), "d"(0L), "r"(count), "r"(dest)
                          : "rcx", "r11", "cc", "memory");
        if (!moved) zen_call(24,0,0);
    } while (!moved);
    check(moved==1 && !zen_call3(202,(word)gate,129,1),38);
}
static void blocked(void) {
    check(zen_call(218,(word)&alive,0)==131,34);
    check(!zen_call4(202,(word)gate,128,0,0),39);
    set(&entered,131);
    word signal=0;
    receive(hold[0],&signal,8);
    check(signal==131,35);
    zen_call(60,0,0);
    __builtin_unreachable();
}
#endif

static void expect(const unsigned char *a, const unsigned char *b, unsigned n) {
    for (unsigned i=0;i<n;++i) check(a[i]==b[i],16);
}

static void ring(void) {
    for (unsigned i=0;i<sizeof source;++i)
        source[i]=(i*103+(i>>6)*11+(i>>11)*23)^0x69;
    for (unsigned j=1;j<=256;++j) {
        unsigned split=1+(j*97)%4095;
        unsigned lead=j%63;
        unsigned char *in=source+lead,*out=output+63-lead;
        /* Deliberately leave unread bytes: the next write must wrap. */
        send(wr,in,4096);
        receive(rd,out,split);
        expect(in,out,split);
        check(zen_call3(1,wr,(word)in,split+1)==-11,17);
        struct vector src[]={{in+4096,split/2},{(void *)-1,0},{in+4096+split/2,split-split/2}};
        struct vector dst[]={{out,511},{out+511,3585}};
        struct vector bad[]={{out,1},{(void *)-1,1}};
        out[0]=0x52;
        if (split>=2) check(zen_call3(20,wr,(word)bad,2)==-14,18);
        check(zen_call3(20,wr,(word)src,3)==split,19);
        check(zen_call3(19,rd,(word)bad,2)==-14 && out[0]==0x52,20);
        check(zen_call3(19,rd,(word)dst,2)==4096,21);
        expect(in+split,out,4096);
        /* A now-empty ring must support a contiguous full-size operation. */
        send(wr,in,4096);
        receive(rd,out,4096);
        expect(in,out,4096);
        check(zen_call3(0,rd,(word)out,1)==-11,22);
        send(wr,in,1);
        check(zen_call3(1,wr,(word)(in+1),4097)==4095,23);
        receive(rd,out,4096);
        expect(in,out,4096);
    }
}

static void single(void) {
    while (get(&leader)) zen_call(24,0,0);
    check(zen_call(186,0,0)==2,24);
    int pair[2];
    check(!zen_call(22,(word)pair,0) && !zen_call(22,(word)reply,0),25);
    rd=pair[0]; wr=pair[1];
    for (unsigned t=3;t<=130;++t) {
        set(&alive,t);
        check(clone(1,worker)==t,26);
        while (get(&entered)!=t) zen_call(24,0,0);
        word x=t,y=0;
        send(wr,&x,8);
        receive(reply[0],&y,8);
        check(y==37*t,27);
        while (get(&alive)) zen_call(24,0,0);
        check(zen_call(186,0,0)==2 && zen_call(200,t,0)==-3,28);
    }
    close_fd(rd); close_fd(wr); close_fd(reply[0]); close_fd(reply[1]);
    check(!zen_call(293,(word)pair,0x800),29);
    rd=pair[0]; wr=pair[1];
    word remaining[4];
    check(!zen_call(287,timer,(word)remaining) && remaining[2]>0,30);
#ifdef PARKED
    check(!zen_call(22,(word)hold,0),36);
    set(&alive,131);
    check(clone(1,blocked)==131,37);
    confirm_parked();
#endif
#ifndef ALARM
    close_fd(timer);
#endif
#ifdef POLLER
    long ep=zen_call(291,0,0);
    struct event e={1,0x1234};
    check(ep>=3 && !zen_call4(233,ep,1,rd,(word)&e),31);
#endif
    /* No syscall or yield for at least several timer interrupts. */
    word start=__builtin_ia32_rdtsc();
    do { __asm__ volatile ("pause"); } while (__builtin_ia32_rdtsc()-start<550000000UL);
    ring();
#ifdef POLLER
    struct event reply;
    send(wr,source,1);
    check(zen_call4(232,ep,(word)&reply,1,0)==1 && reply.tag==e.tag && reply.flags==1,32);
    receive(rd,output,1);
#endif
    close_fd(wr);
    check(!zen_call3(0,rd,(word)output,8),33);
    close_fd(rd);
#ifdef POLLER
    close_fd(ep);
#endif
#ifdef PARKED
    /* Once both threads are runnable an IRQ can legitimately rotate
     * between them. Fence teardown just as we fenced the clone loop. */
    word expiry[4]={0,0,60,0};
    timer=zen_call(283,1,0x800);
    check(timer>=3 && !zen_call4(286,timer,0,(word)expiry,0),40);
    check(get(&entered)==130 && get(&alive)==131 && zen_call3(202,(word)&gate[1],129,1)==1,41);
    while (get(&entered)!=131) zen_call(24,0,0);
    word wake=131;
    send(hold[1],&wake,8);
    while (get(&alive)) zen_call(24,0,0);
    close_fd(hold[0]); close_fd(hold[1]); close_fd(timer);
    static char parked[]="ELF: confirmed parked peer, requeue and pipe wake passed\n";
    send(1,parked,sizeof parked-1);
#endif
    static char ok[]="ELF: survivor tid 2, 128 slot reuses and 256 wrapped pipe cycles passed\n";
    send(1,ok,sizeof ok-1);
    stop(0);
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    word affinity=1;
    check(!zen_call3(203,0,8,(word)&affinity),1);
    check(zen_call(218,(word)&leader,0)==1,2);
    word expiry[4]={0,0,60,0};
    timer=zen_call(283,1,0x800);
    check(timer>=3 && !zen_call4(286,timer,0,(word)expiry,0),3);
    check(clone(0,single)==2,4);
    zen_call(60,0,0);
    __builtin_unreachable();
}

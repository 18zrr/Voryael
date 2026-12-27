/* Test the compatibility pipe with an eight-descriptor ceiling. */
#include "zenith.h"
typedef unsigned long word;
struct iovec { void *base; word len; };
static unsigned char in[8192] __attribute__((aligned(4096)));
static unsigned char out[8192] __attribute__((aligned(4096)));
static unsigned char stack[16384] __attribute__((aligned(16)));
static unsigned started, live, action;
static int fds[2], alt[2];
static struct iovec vec[2];

__attribute__((noreturn)) static void quit(int status) {
    zen_call(231,status,0);
    __builtin_unreachable();
}
static void check(int ok,int status) { if (!ok) quit(status); }
static void close_fd(int fd) { check(!zen_call(3,fd,0),1); }
static void full(int fd,int n) {
    int bytes=-1;
    check(!zen_call3(16,fd,0x541b,(word)&bytes) && bytes==n,2);
}
static void same(unsigned char *a,unsigned char *b,int n) {
    for (int i=0;i<n;++i) check(a[i]==b[i],3);
}
static void write_all(int fd,void *buf,int n) {
    check(zen_call3(1,fd,(word)buf,n)==n,4);
}
static void read_all(int fd,void *buf,int n) {
    check(zen_call3(0,fd,(word)buf,n)==n,5);
}
static void close_pair(int *p) {
    close_fd(p[1]); close_fd(p[0]);
}
static void create(int *p,int first,word flags) {
    check(!zen_call(293,(word)p,flags) && p[0]==first && p[1]==first+1,6);
    check(zen_call3(72,p[0],1032,0)==4096,7);
    full(p[0],0);
}
static void allocation(void) {
    create(fds,3,0x80800);
    check(zen_call3(72,3,1,0)==1 && zen_call3(72,4,3,0)==0x801,9);
    check(zen_call(293,-1,0)==-14 && zen_call(293,(word)alt,0x400)==-22,10);
    create(alt,5,0);
    write_all(4,in,4096);
    for (int i=0;i<256;++i) {
        int canary[]={-3,-4};
        check(zen_call(22,(word)canary,0)==-24 && canary[0]==-3 && canary[1]==-4,11);
        check(zen_call(32,3,0)==7 && zen_call3(72,7,1,0)==0,12);
        full(7,4096);
        close_fd(7);
    }
    close_pair(alt);
    read_all(3,out,4096);
    same(in,out,4096);
    close_pair(fds);
}
static void wrap(void) {
    for (unsigned j=1;j<=256;++j) {
        create(fds,3,0x800);
        int first=2048+(j*73)%2048, keep=1+(j*137)%2047;
        int n=4096-keep;
        write_all(4,in,first);
        read_all(3,out,first-keep);
        same(in,out,first-keep);
        full(3,keep);
        /* Insufficient space must reject the entire aggregate write. */
        struct iovec too_long[]={{in+first,1},{in+first+1,n}};
        check(zen_call3(20,4,(word)too_long,2)==-11,13);
        full(3,keep);
        /* The first segment of the second write crosses offset 4095. */
        struct iovec fit[]={{in+first,n-1},{in+first+n-1,1}};
        check(zen_call3(20,4,(word)fit,2)==n,14);
        full(3,4096);
        check(zen_call3(0,3,-1,4096)==-14,15);
        full(3,4096);
        check(zen_call(32,4,0)==5,16);
        close_fd(4);
        read_all(3,out+17,4096);
        same(in+first-keep,out+17,4096);
        check(zen_call3(0,3,(word)out,1)==-11,17);
        write_all(5,in,4096);
        close_fd(5);
        read_all(3,out,4096);
        same(in,out,4096);
        check(!zen_call3(0,3,(word)out,1),18);
        close_fd(3);
        create(fds,3,0);
        close_fd(3);
        check(zen_call3(1,4,(word)in,1)==-32,19);
        close_fd(4);
    }
}
enum { REBIND_READ=1, REBIND_WRITE, NO_READER, CHANGE_VECTOR };
static void child(void) {
    while (!__atomic_load_n(&started,__ATOMIC_ACQUIRE)) zen_call(24,0,0);
    const word delay[]={0,30000000};
    check(!zen_call(35,(word)delay,0),20);
    if (action==REBIND_READ) {
        check(zen_call(33,5,3)==3,21);
        write_all(6,in+4096,32);
    } else if (action==REBIND_WRITE) {
        check(zen_call(33,6,4)==4,22);
    } else if (action==NO_READER) {
        close_fd(3);
    } else {
        vec[0]=(struct iovec){in+1,4095};
        unsigned char byte;
        read_all(3,&byte,1);
        check(byte==in[4096],23);
    }
    zen_call(60,0,0);
    __builtin_unreachable();
}
static void stale(unsigned op) {
    create(fds,3,0);
    create(alt,5,0);
    if (op!=REBIND_READ) write_all(4,in+4096,1);
    vec[0]=(struct iovec){in,4095};
    vec[1]=(struct iovec){in+4095,1};
    started=0;live=1;action=op;
    register word r10 __asm__("r10")=(word)&live;
    long tid;
    __asm__ volatile ("syscall; test %%rax,%%rax; jnz 1f; call *%4; ud2; 1:"
                      : "=a"(tid) : "0"(56L),"D"(0x210f00L),"S"(stack+sizeof stack),
                        "d"(child),"r"(r10) : "rcx","r11","cc","memory");
    check(tid>1,24);
    out[0]=0xc4;
    __atomic_store_n(&started,1,__ATOMIC_RELEASE);
    long rc=op==REBIND_READ ? zen_call3(0,3,(word)out,32) : zen_call3(20,4,(word)vec,2);
    check(rc==(op==CHANGE_VECTOR ? 4096 : op==NO_READER ? -32 : -9),25+op);
    while (__atomic_load_n(&live,__ATOMIC_ACQUIRE)) zen_call(24,0,0);
    if (op==REBIND_READ) {
        check(out[0]==0xc4,30);
        full(5,32);
        read_all(3,out,32);
        same(in+4096,out,32);
    } else if (op==REBIND_WRITE) {
        full(5,0); full(3,1);
        read_all(3,out,1);
        check(out[0]==in[4096] && !zen_call3(0,3,(word)out,1),31);
    } else if (op==CHANGE_VECTOR) {
        full(3,4096);
        read_all(3,out,4096);
        same(in,out,4096);
    }
    if (op==NO_READER) close_fd(4); else close_pair(fds);
    close_pair(alt);
}
__attribute__((force_align_arg_pointer)) void _start(void) {
    word affinity=1;
    check(!zen_call3(203,0,8,(word)&affinity),32);
    for (unsigned i=0;i<sizeof in;++i) in[i]=(i*103)^((i>>5)*217)^(i>>12);
    allocation();
    wrap();
    for (int i=REBIND_READ;i<=CHANGE_VECTOR;++i) stale(i);
    create(fds,3,0);close_pair(fds);
    static char ok[]="ELF: 256 pipe rollbacks, 256 wraparounds and 4 parked transfers passed\n";
    write_all(1,ok,sizeof ok-1);
    quit(0);
}

//! Bounded in-process pipes for the experimental ELF compatibility dispatcher.
use super::*;
use crate::interrupt::UserFrame;

#[derive(Clone, Copy)]
struct Pipe {
    bytes:[u8;4096], start:usize, len:usize, reader:bool, writer:bool, nonblock:bool,
}
const EMPTY:Pipe=Pipe {bytes:[0;4096],start:0,len:0,reader:false,writer:false,nonblock:false};
static mut PIPES:[Pipe;8]=[EMPTY;8];
const FIRST:u64=128;
pub(super) fn reset() {
    for pipe in unsafe { &mut *addr_of_mut!(PIPES) } { *pipe = EMPTY; }
}

fn events(fd: i32, requested: u16) -> u16 {
    if fd < 0 { return 0; }
    if matches!(fd, 1 | 2) { return requested & 4; }
    let fd = fd as u64;
    if files::open(fd) { return requested & 1; }
    let Some(index) = fd.checked_sub(FIRST) else { return 32 };
    let Some(pipe) = (unsafe { &*core::ptr::addr_of!(PIPES) }).get((index / 2) as usize)
        else { return 32 };
    if index & 1 == 0 && pipe.reader {
        (if pipe.len != 0 { requested & 1 } else { 0 }) | if !pipe.writer { 16 } else { 0 }
    } else if index & 1 != 0 && pipe.writer {
        if !pipe.reader { 8 } else if pipe.len != pipe.bytes.len() { requested & 4 } else { 0 }
    } else { 32 }
}

fn poll(s: &mut Space, user: &mut UserFrame, fx: &mut crate::cpu::State) {
    let f = &mut user.regs;
    if f.rsi > 64 { threads::cancel_poll(); f.rax = -22i64 as u64; return; }
    let n = 8 * f.rsi as usize;
    if !s.valid(f.rdi, n, true) { threads::cancel_poll(); f.rax = -14i64 as u64; return; }
    let mut buffer = [0u8; 512];
    buffer[..n].copy_from_slice(s.data(f.rdi, n).unwrap());
    let mut count = 0;
    for spec in buffer[..n].chunks_exact_mut(8) {
        let bits = events(i32::from_le_bytes(spec[..4].try_into().unwrap()),
                          u16::from_le_bytes(spec[4..6].try_into().unwrap()));
        spec[6..].copy_from_slice(&bits.to_le_bytes());
        count += u64::from(bits != 0);
    }
    if !threads::poll_wait(f.rdx as i32, count != 0, user, fx) {
        let f = &mut user.regs;
        f.rax = if s.write(f.rdi,&buffer[..n]).is_ok() { count } else { -14i64 as u64 };
    }
}
// Outside the user address range, so pipe wait keys never alias a futex.
fn wait_key(fd:u64)->u64 {u64::MAX-fd}

pub(super) fn call(s:&mut Space,u:&mut UserFrame,fx:&mut crate::cpu::State)->bool {
    if u.regs.rax == 7 { poll(s, u, fx); return true; }
    let f=&mut u.regs;
    let pipes=unsafe{&mut *addr_of_mut!(PIPES)};
    if f.rax==22 || f.rax==293 {
        let flags=if f.rax==22 {0} else {f.rsi};
        let res:i64=if flags & !(0x800|0x80000)!=0 {-22} else if let Some(i)=pipes.iter().position(|p|!p.reader && !p.writer) {
            let rd=(FIRST + i as u64*2) as u32;
            let pair=(rd as u64)|((rd as u64+1)<<32);
            if s.write(f.rdi,&pair.to_le_bytes()).is_ok() {
                pipes[i]=Pipe{reader:true,writer:true,nonblock:flags&0x800!=0,..EMPTY}; 0
            } else {-14}
        } else {-24};
        f.rax=res as u64; return true;
    }
    if !matches!(f.rax, 0 | 1 | 3) { return false; }
    let fd=f.rdi;
    if !(FIRST..FIRST+2*pipes.len() as u64).contains(&fd) {return false;}
    let p=&mut pipes[((fd-FIRST)/2) as usize];
    let write=fd%2==1;
    let peer=fd^1;
    let n=(f.rdx as usize).min(p.bytes.len());
    let res:i64=if (write&&!p.writer)||(!write&&!p.reader) {-9} else {match f.rax {
        3=>{
            if write {p.writer=false;} else {p.reader=false;}
            threads::wake(wait_key(fd));
            threads::wake(wait_key(peer)); 0
        }
        0 if !write=>{
            let n=n.min(p.len);
            if n==0 && p.writer && f.rdx!=0 {
                if p.nonblock {-11} else {threads::retry_after(wait_key(fd),u,fx);return true;}
            } else if !s.valid(f.rsi,n,true) {-14} else {
                let split = n.min(p.bytes.len() - p.start);
                s.write(f.rsi, &p.bytes[p.start..p.start+split]).unwrap();
                if n != split { s.write(f.rsi + split as u64, &p.bytes[..n-split]).unwrap(); }
                p.start = (p.start + n) % p.bytes.len();
                p.len-=n;threads::wake(wait_key(peer));n as i64
            }
        }
        1 if write=>{
            let room = p.bytes.len() - p.len;
            let n = if f.rdx <= p.bytes.len() as u64 && room < n { 0 } else { n.min(room) };
            if !p.reader {-32} else if n==0 && f.rdx!=0 {
                if p.nonblock {-11} else {threads::retry_after(wait_key(fd),u,fx);return true;}
            } else if let Some(bytes)=s.data(f.rsi,n) {
                let start = (p.start + p.len) % p.bytes.len();
                let split = n.min(p.bytes.len() - start);
                p.bytes[start..start+split].copy_from_slice(&bytes[..split]);
                p.bytes[..n-split].copy_from_slice(&bytes[split..]);
                p.len += n;
                threads::wake(wait_key(peer)); n as i64
            } else {-14}
        }
        _=>-9,
    }};
    f.rax=res as u64;
    true
}

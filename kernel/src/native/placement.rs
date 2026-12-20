//! Migration of native and compatibility threads at CPL3 boundaries.
//! A shared address space has exactly one executing thread. Its queue,
//! syscall dispatcher and PTE writer stay on the pinned BSP. The AP gets
//! only the register file, FS base and CR3, never a kernel continuation.
use super::{ipc, threads, zen_threads, ZENAPP};
use crate::{cpu, interrupt, smp, timer};
use core::sync::atomic::Ordering;

pub(super) fn mask() -> u32 {
    if ZENAPP.load(Ordering::Relaxed) { zen_threads::affinity() } else { threads::affinity() }
}

struct Slice {
    mask: u32,
    root: u64,
    fs: u64,
    frame: ipc::Context,
}

impl Slice {
    fn execute(&mut self) -> u64 {
        assert_ne!(cpu::slot(), 0);
        // SAFETY: the owner is waiting in scoped(), holding no user
        // references. Nothing on this AP accesses frame until kernel CR3
        // and the kernel FS base have both been restored.
        unsafe { ipc::captured(0, 0, self.root, &mut self.frame, true, &mut self.fs) }
    }
}

/// # Safety
/// Called only from native_enter on the BSP after a broker pause. The
/// exclusively held, aligned buffer has the same layout as the trap stack.
pub(super) unsafe extern "C" fn resume(frame: usize) {
    let user = (frame + size_of::<cpu::State>()) as *mut interrupt::UserFrame;
    run(&mut *user, &mut *(frame as *mut cpu::State));
}

/// Return to the local IRET path only when the newly selected thread can
/// execute here. IRQs may run during the join; Pin prevents rescheduling.
pub(super) fn run(user: &mut interrupt::UserFrame, fx: &mut cpu::State) {
    assert!(cpu::slot() == 0 && cpu::pinned() && !interrupt::interrupts_enabled());
    let root: u64;
    unsafe { core::arch::asm!("mov {}, cr3", out(reg) root, options(nostack)) };
    let mut tick = timer::ticks();
    loop {
        let allowed = mask();
        if allowed & 1 != 0 { return; }
        let mut slice = Slice {
            mask: allowed, root, fs: unsafe { super::rdmsr(0xc0000100) },
            frame: ipc::Context { user: *user, fx: *fx, fault: 0 },
        };
        interrupt::enable_interrupts();
        let ([status], used) = smp::scoped([Some(&mut slice)], |s| s.mask, Slice::execute);
        interrupt::disable_interrupts();
        // All AP references have retired. Never call native_finish while
        // a mailbox still points at this stack, even on a failed IRET.
        let status = status.unwrap();
        if status != ipc::SLICE { unsafe { super::native_finish(status) } }
        if timer::ticks() >= unsafe { super::DEADLINE } { unsafe { super::native_finish(512) } }
        unsafe { super::wrmsr(0xc0000100, slice.fs) };
        *user = slice.frame.user;
        *fx = slice.frame.fx;
        let origin = used.trailing_zeros() as usize;
        let quantum = user.regs.vector == 242;
        assert!(super::dispatch_trap(user, fx, origin, slice.frame.fault));
        if !ZENAPP.load(Ordering::Relaxed) {
            threads::deliver(unsafe { &mut *core::ptr::addr_of_mut!(super::SPACE) }, user, fx);
        }
        // Repeated short syscalls can beat every one-shot expiry. Bound
        // them by the BSP's tick too, without acknowledging the PIT twice.
        let now = timer::ticks();
        if !quantum && now != tick {
            if super::BOOT_NETWORK.load(Ordering::Relaxed) { super::pause(fx); }
            if ZENAPP.load(Ordering::Relaxed) { zen_threads::schedule(user, fx); }
            else {
                threads::schedule(user, fx);
                threads::deliver(unsafe { &mut *core::ptr::addr_of_mut!(super::SPACE) }, user, fx);
            }
            if super::BOOT_PROFILE.load(Ordering::Relaxed) { super::pause(fx); }
        }
        tick = now;
    }
}

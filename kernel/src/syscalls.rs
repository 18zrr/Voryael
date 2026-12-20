//! One syscall gate per logical CPU, shared by every CPL3 personality.
//! The dispatcher is selected by the kernel launcher, never by user input.
use crate::native::{rdmsr, wrmsr};

extern "C" { fn syscall_entry(); }

/// # Safety
/// Caller owns this CPU's GDT, GS, entry stack and MSRs, with IF clear.
/// The legacy PVH diagnostic path never enters CPL3.
pub(crate) unsafe fn install() {
    let features = core::arch::x86_64::__cpuid(0x80000001).edx;
    assert_eq!(features & 0x100800, 0x100800, "SYSCALL and NX required");
    // CS/SS 8:16 in kernel, CS/SS 35:27 in user mode. Clear TF, IF, DF,
    // IOPL, NT and AC before touching the supervisor stack.
    wrmsr(0xc0000081, (8u64 << 32) | (16u64 << 48));
    wrmsr(0xc0000082, syscall_entry as *const () as u64);
    wrmsr(0xc0000084, 0x47700);
    wrmsr(0xc0000080, rdmsr(0xc0000080) | (1 << 11) | 1);
}

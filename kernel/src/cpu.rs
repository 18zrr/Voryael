//! CPU-local execution state. Each slot is initialized by its owner, before
//! enabling interrupts, and remains at a fixed supervisor virtual address.
use core::arch::{asm, x86_64::{__cpuid, __cpuid_count}};
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};

pub(crate) const LIMIT: usize = 32;
// Standard format: legacy, header and YMM_Hi128. No compacted state, PKRU,
// AVX-512 or AMX components. FX-only CPUs use the same trap layout.
pub(crate) type State = [u8; 832];

#[repr(C, align(64))]
struct Local {
    slot: usize,                    // GS:0
    top: usize,                     // GS:8
    saved_rsp: usize,               // GS:16
    saved_cr3: usize,               // GS:24
    user_rsp: usize,                // GS:32
    xsave: u64,                     // GS:40
    kernel_fx: [u8; 512],           // GS:48
    scalar_abi: u64,                // GS:560, BSP v1 only
    scalar_calls: u64,              // GS:568
    gdt: [u64; 7],
    tss: [u8; 104],
}
const _: () = assert!(core::mem::offset_of!(Local, kernel_fx) == 48);
const _: () = assert!(core::mem::offset_of!(Local, scalar_abi) == 560);
const _: () = assert!(core::mem::offset_of!(Local, scalar_calls) == 568);
#[repr(align(64))]
struct Stack([u8; 65536]);
static mut STACKS: [Stack; LIMIT] = [const { Stack([0; 65536]) }; LIMIT];
// A damaged kernel stack must not turn a reportable double fault into a
// hardware reset. IST1 is never used by normal traps, syscalls or IRQs.
#[repr(align(64))]
struct Emergency([u8; 16384]);
static mut EMERGENCY: [Emergency; LIMIT] = [const { Emergency([0; 16384]) }; LIMIT];
static mut LOCAL: [Local; LIMIT] = [const { Local {
    slot: 0, top: 0, saved_rsp: 0, saved_cr3: 0, user_rsp: 0, xsave: 0,
    kernel_fx: [0; 512], scalar_abi: 0, scalar_calls: 0, gdt: [0; 7], tss: [0; 104],
} }; LIMIT];
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static FEATURES: AtomicU32 = AtomicU32::new(0);

#[repr(align(64))]
struct Depth(AtomicUsize);
static DEPTH: [Depth; LIMIT] = [const { Depth(AtomicUsize::new(0)) }; LIMIT];

/// A pending ticket pins the caller as well as an acquired lock. IRQ handlers
/// may nest pins but must never queue behind their interrupted context.
pub(crate) struct Pin(usize, core::marker::PhantomData<*mut ()>);
impl Pin {
    pub(crate) fn new() -> Self {
        let index = slot();
        DEPTH[index].0.fetch_add(1, Relaxed);
        Self(index, core::marker::PhantomData)
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        debug_assert_eq!(self.0, slot());
        DEPTH[self.0].0.fetch_sub(1, Release);
    }
}
pub(crate) fn pinned() -> bool { DEPTH[slot()].0.load(Acquire) != 0 }

/// # Safety
/// Only the BSP while entering/leaving a native process with interrupts off.
pub(crate) unsafe fn scalar_gate(enabled: bool) {
    addr_of_mut!(LOCAL[0].scalar_abi).write_volatile(u64::from(enabled));
}

pub(crate) fn scalar_calls() -> u64 {
    // Stats are collected on the BSP between calls, never in the trap.
    assert_eq!(slot(), 0);
    unsafe { core::ptr::addr_of!(LOCAL[0].scalar_calls).read_volatile() }
}

/// Read the kernel GS selector's private index. Bootstrap/PVH has only CPU 0.
#[inline]
pub(crate) fn slot() -> usize {
    if !INITIALIZED.load(Acquire) { return 0; }
    let index: usize;
    unsafe { asm!("mov {}, gs:[0]", out(reg) index, options(readonly, nostack, preserves_flags)) }
    index
}

#[repr(C, packed)]
struct Gdtr { limit: u16, base: u64 }
extern "C" { fn native_gdt(desc: *const Gdtr); }

fn xstate() -> u32 {
    if __cpuid(0).eax < 13 || __cpuid(1).ecx & (1 << 26) == 0 { return 0; }
    let mask = __cpuid_count(13, 0).eax;
    if mask & 3 != 3 { return 0; }
    let high = __cpuid_count(13, 2);
    if mask & 4 != 0 && __cpuid(1).ecx & (1 << 28) != 0 && high.ebx == 576 && high.eax == 256 {
        7
    } else {
        3
    }
}

/// # Safety
/// The boot CPU assigns each index once. Call on that CPU before loading
/// its IDT. No migration or external references to the entry stack are live.
pub(crate) unsafe fn install(index: usize) {
    let local = &mut *addr_of_mut!(LOCAL[index]);
    local.slot = index;
    // Both SYSCALL and an IRQ from ring 3 build a 176-byte UserFrame.
    // Leave 16 bytes above it so that the preceding XSAVE area is aligned.
    local.top = addr_of_mut!(STACKS[index].0) as usize + 65536 - 16;
    local.tss[4..12].copy_from_slice(&local.top.to_le_bytes());
    let emergency = addr_of_mut!(EMERGENCY[index].0) as usize + 16384 - 16;
    local.tss[36..44].copy_from_slice(&emergency.to_le_bytes());
    local.tss[102..].copy_from_slice(&104u16.to_le_bytes());
    let tss = local.tss.as_ptr() as u64;
    local.gdt = [
        0, 0x00af9a000000ffff, 0x00cf92000000ffff,
        0x00cff2000000ffff, 0x00affa000000ffff,
        103 | (tss & 0xffffff) << 16 | 0x8900_0000_0000 | (tss & 0xff000000) << 32,
        tss >> 32,
    ];
    native_gdt(&Gdtr { limit: 55, base: local.gdt.as_ptr() as u64 });
    let available = xstate();
    if index == 0 { FEATURES.store(available, Release); }
    let mask = FEATURES.load(Acquire);
    assert_eq!(available & mask, mask, "incompatible AP extended state");
    let mut cr4: u64;
    asm!("mov {}, cr4", out(reg) cr4);
    cr4 |= 0x600;
    // Every address-space transition flushes non-PCID translations.
    cr4 &= !((1 << 7) | (1 << 16) | (1 << 17)); // PGE, user FSGSBASE, PCIDE
    // User copies use supervisor aliases, never raw CPL3 addresses. The
    // kernel does not need STAC, including on user fault and signal paths.
    let features = if __cpuid(0).eax >= 7 { __cpuid_count(7, 0).ebx } else { 0 };
    if features & (1 << 7) != 0 { cr4 |= 1 << 20; }
    if features & (1 << 20) != 0 { cr4 |= 1 << 21; }
    let cr0: u64;
    asm!("mov {}, cr0", out(reg) cr0);
    asm!("mov cr0, {}", in(reg) cr0 | (1 << 16)); // supervisor write protection
    if mask != 0 {
        cr4 |= 1 << 18;
        asm!("mov cr4, {}", in(reg) cr4);
        asm!("xsetbv", in("ecx") 0, in("eax") mask, in("edx") 0);
    } else {
        asm!("mov cr4, {}", in(reg) cr4 & !(1 << 18));
    }
    local.xsave = mask.into();
    crate::native::wrmsr(0xc0000101, local as *mut Local as u64);
    crate::native::wrmsr(0xc0000102, 0);
    crate::syscalls::install();
    if index == 0 {
        INITIALIZED.store(true, Release);
        let log = crate::diagnostics::serial_puts;
        log(match mask { 7 => "[cpu] XSAVE SSE AVX", 3 => "[cpu] XSAVE SSE", _ => "[cpu] FXSAVE SSE" });
        log(" logical/package=");
        let mut logical = 1;
        let mut smt = 1;
        for leaf in [0x1f, 0xb] {
            if __cpuid(0).eax < leaf || __cpuid_count(leaf, 0).ebx == 0 { continue; }
            for sub in 0..8 {
                let info = __cpuid_count(leaf, sub);
                let count = info.ebx & 0xffff;
                if count == 0 { break; }
                if (info.ecx >> 8) & 255 == 1 { smt = count; }
                logical = logical.max(count);
            }
            break;
        }
        crate::diagnostics::serial_put_dec(logical.into());
        log(" threads/core=");
        crate::diagnostics::serial_put_dec(smt.into());
        log("\n[cpu] WP");
        if cr4 & (1 << 20) != 0 { log(" SMEP"); }
        if cr4 & (1 << 21) != 0 { log(" SMAP"); }
        log("\n");
    }
}

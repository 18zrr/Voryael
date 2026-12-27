//! x86-64 ELF handler stack. All offsets are relative to the user return
//! address. The kernel never reads this snapshot back on rt_sigreturn.

pub(super) const CONTEXT: usize = 8;
// Include room for the entire 128-byte libc sigset, then align siginfo.
pub(super) const INFO: usize = CONTEXT + 432;
const FP: usize = INFO + 128;
const LEGACY: usize = 512;
const EXTENDED: usize = 832 + 4;

pub(super) struct Layout {
    pub(super) sp: u64,
    pub(super) len: usize,
    features: u32,
}

impl Layout {
    /// Leave the interrupted red zone intact even on nested alternate
    /// stacks. A new alternate stack starts at its exclusive upper bound.
    pub(super) fn new(current: u64, alternate: Option<&core::ops::Range<u64>>,
                      switch: bool, info: bool, features: u32) -> Option<Self> {
        let active = alternate.is_some_and(|r| r.contains(&current));
        let stack = alternate.filter(|_| active || switch);
        let top = match stack {
            Some(r) if !active => r.end,
            _ => current.checked_sub(128)?,
        };
        let (sp, len) = if info {
            let size = if features & 4 != 0 { EXTENDED } else { LEGACY };
            let fp = top.checked_sub(size as u64)? & !63;
            (fp.checked_sub(FP as u64)?, FP + size)
        } else {
            ((top & !15).checked_sub(8)?, 8)
        };
        if stack.is_some_and(|r| sp < r.start) { return None; }
        Some(Self { sp, len, features })
    }

    /// Write only architecturally defined user data. FXSAVE leaves padding
    /// untouched; XSAVE may omit components in their initial state. Never
    /// expose those bytes, empty x87 slots or stale x87 instruction pointers.
    pub(super) fn context(&self, out: &mut [u8], stack: [u64; 3], regs: [u64; 23],
                          mask: u64, fx: &[u8; 832]) {
        out[CONTEXT..].fill(0);
        let avx = self.features & 4 != 0;
        let flags = 6 | u64::from(avx); // SS, strict SS, optional FP_XSTATE
        let fields = [flags, 0].into_iter().chain(stack).chain(regs).chain([self.sp + FP as u64]);
        for (dst, v) in out[CONTEXT..].chunks_exact_mut(8).zip(fields) {
            dst.copy_from_slice(&v.to_le_bytes());
        }
        out[CONTEXT+296..CONTEXT+304].copy_from_slice(&mask.to_le_bytes());
        let fp = &mut out[FP..];
        let present = if self.features == 0 { 3 } else { fx[512] & self.features as u8 };
        if present & 1 == 0 {
            fp[..2].copy_from_slice(&0x037fu16.to_le_bytes());
        } else {
            fp[..5].copy_from_slice(&fx[..5]);
            let top = (fx[3] >> 3) & 7;
            for i in 0..8 {
                if fx[4] & (1 << ((top as usize + i) % 8)) != 0 {
                    let pos = 32 + 16 * i;
                    fp[pos..pos+10].copy_from_slice(&fx[pos..pos+10]);
                }
            }
        }
        fp[24..32].copy_from_slice(&fx[24..32]);
        if present & 2 != 0 { fp[160..416].copy_from_slice(&fx[160..416]); }
        if avx {
            fp[464..468].copy_from_slice(&0x4650_5853u32.to_le_bytes());
            fp[468..472].copy_from_slice(&(EXTENDED as u32).to_le_bytes());
            fp[472..480].copy_from_slice(&7u64.to_le_bytes());
            fp[480..484].copy_from_slice(&832u32.to_le_bytes());
            fp[512] = present;
            if present & 4 != 0 { fp[576..832].copy_from_slice(&fx[576..832]); }
            fp[832..].copy_from_slice(&0x4650_5845u32.to_le_bytes());
        }
    }
}

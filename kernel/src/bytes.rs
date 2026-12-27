//! Freestanding x86-64 memory operations. These also run on entry stacks,
//! before the allocator is available and while user SIMD state is live.
use core::{arch::asm, mem::MaybeUninit, ptr};

/// # Safety
/// Both ranges cover `len` bytes. The destination must be writable and
/// either disjoint from or at/below the source. Kernel entry clears DF.
#[inline(always)]
pub(crate) unsafe fn forward(dst: *mut u8, src: *const u8, len: usize) {
    // Keep small copies inline. The string instruction pays off for saved
    // register files, scanlines and larger transfers. Neither path interprets
    // padding bytes as initialized Rust values.
    let mut i = 0;
    if len >= 256 {
        asm!("rep movsq", inout("rsi") src => _, inout("rdi") dst => _,
             inout("rcx") len / 8 => _, options(nostack, preserves_flags));
        i = len & !7;
    } else {
        while i + 8 <= len {
            let word = ptr::read_unaligned(src.add(i).cast::<MaybeUninit<u64>>());
            ptr::write_unaligned(dst.add(i).cast(), word);
            i += 8;
        }
    }
    while i < len {
        dst.add(i).cast::<MaybeUninit<u8>>().write(src.add(i).cast::<MaybeUninit<u8>>().read());
        i += 1;
    }
}

/// # Safety
/// Both ranges cover `len` bytes, the destination is writable. May overlap.
#[inline]
pub(crate) unsafe fn move_bytes(dst: *mut u8, src: *const u8, len: usize) {
    if dst.addr() == src.addr() { return; }
    if dst.addr().wrapping_sub(src.addr()) >= len {
        return forward(dst, src, len);
    }
    // Overlap with a higher destination. Never set DF: an interrupt or
    // fault can arrive between any two instructions.
    let mut i = len;
    while i >= 8 {
        i -= 8;
        let word = ptr::read_unaligned(src.add(i).cast::<MaybeUninit<u64>>());
        ptr::write_unaligned(dst.add(i).cast(), word);
    }
    while i != 0 {
        i -= 1;
        dst.add(i).cast::<MaybeUninit<u8>>().write(src.add(i).cast::<MaybeUninit<u8>>().read());
    }
}

/// # Safety
/// Both ranges contain at least `len` readable, initialized bytes.
#[inline]
pub(crate) unsafe fn compare(a: *const u8, b: *const u8, len: usize) -> i32 {
    let mut i = 0;
    while len - i >= 8 {
        let x = a.add(i).cast::<u64>().read_unaligned();
        let y = b.add(i).cast::<u64>().read_unaligned();
        if x != y {
            // Return the unsigned-byte difference at the first differing
            // address, irrespective of later bytes in this little-endian word.
            let shift = (x ^ y).trailing_zeros() & !7;
            return (x >> shift) as u8 as i32 - (y >> shift) as u8 as i32;
        }
        i += 8;
    }
    while i < len {
        let delta = i32::from(*a.add(i)) - i32::from(*b.add(i));
        if delta != 0 { return delta; }
        i += 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_mismatch_has_unsigned_byte_order_even_with_a_later_difference() {
        let mut a = [0x80u8; 104];
        let mut b = a;
        for offset in 0..8 {
            for n in 0..=96 {
                let check = || unsafe { compare(a[offset..].as_ptr(), b[7-offset..].as_ptr(), n) };
                assert_eq!(check(), 0);
                for i in 0..n {
                    a[offset+i] = 0;
                    b[7-offset+i] = 255;
                    if i + 1 < n { a[offset+i+1] = 255; }
                    let (p, q) = (a[offset..].as_ptr(), b[7-offset..].as_ptr());
                    assert_eq!(unsafe { compare(p, q, n) }, -255);
                    assert_eq!(unsafe { compare(q, p, n) }, 255);
                    assert_eq!(unsafe { compare(p, q, i) }, 0);
                    a[offset+i..=offset+i+1].fill(0x80);
                    b[7-offset+i] = 0x80;
                }
            }
        }
    }

    #[test]
    fn unaligned_copies_and_overlap_match_slice_operations() {
        let src: [u8; 8192] = core::array::from_fn(|i| (i * 43 ^ (i >> 7)) as u8);
        for len in (0..=271).chain([511, 512, 831, 832, 833, 1024, 4095, 4096]) {
            for offset in 0..16 {
                let mut dst = [99; 8192];
                let mut expected = dst;
                expected[offset..offset+len].copy_from_slice(&src[17-offset..17-offset+len]);
                unsafe { forward(dst.as_mut_ptr().add(offset), src.as_ptr().add(17-offset), len); }
                assert!(dst == expected);
                for (a, b) in [(0, offset), (offset, 0), (1, 1), (0, len)] {
                    dst = src;
                    expected = src;
                    expected.copy_within(a..a+len, b);
                    let p = dst.as_mut_ptr();
                    unsafe { move_bytes(p.add(b), p.add(a), len); }
                    assert!(dst == expected, "source={a} destination={b} length={len}");
                }
            }
        }
    }
}

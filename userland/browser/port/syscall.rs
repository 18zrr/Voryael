/// Invoke the Zenith syscall dispatcher. The caller must uphold any buffer contract.
pub unsafe fn call(number: usize, first: usize, second: usize, third: usize) -> isize {
    let result: isize;
    core::arch::asm!("syscall", inlateout("rax") number => result, in("rdi") first,
        in("rsi") second, in("rdx") third, lateout("rcx") _, lateout("r11") _,
        options(nostack));
    result
}

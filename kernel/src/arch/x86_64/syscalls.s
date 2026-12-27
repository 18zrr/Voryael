# SYSCALL does not switch stacks. The CPU-local FMASK cleared IF and AC.
# Construct the same frame as an interrupt from CPL3. isr_common recognizes
# vector 256 and will not exchange GS a second time on entry.
.section .text
.code64
.global syscall_entry
.global native_syscall
.type syscall_entry, @function
syscall_entry:
native_syscall:
    swapgs
    # One writer per naturally aligned counter. Count before choosing a
    # return path, including malformed requests delivered to Rust.
    incq %gs:568
    mov %rsp, %gs:32
    mov %gs:8, %rsp
    pushq $0x1b
    pushq %gs:32
    push %r11
    pushq $0x23
    push %rcx
    # Register-only queries never touch vector state or dereference a
    # user pointer. The signed, CPU-owned TID identifies the ABI. A zero
    # forces a full trap, including during pending placement. Keep RAX
    # intact until the last possible fallback.
    mov %gs:576, %r11
    test %r11, %r11
    jle .Lother
    test %rax, %rax
    jnz .Lnative
    mov $1, %r11d
.Lquery:
    # RCX is a syscall clobber. Keep the hardware IRET frame intact,
    # including the original RFLAGS, and validate both user addresses.
    or %gs:32, %rcx
    shr $47, %rcx
    mov (%rsp), %rcx
    jnz .Lslow
    # One CPU owns the allowance, IF is clear. Combine the test with
    # consumption; leave the last request for the Rust election path.
    subq $1, %gs:584
    jbe .Lboundary
    mov %r11, %rax
    mov 16(%rsp), %r11
    swapgs
    iretq
.Lnative:
    cmp $4, %rax
    je .Lticks
    cmp $17, %rax
    je .Lpid
    cmp $24, %rax
    je .Lquery
    jmp .Lslow
.Lother:
    jz .Lslow
    cmp $186, %rax
    jne .Lslow
    neg %r11
    jmp .Lquery
.Lpid:
    mov %gs:560, %r11
    jmp .Lquery
.Lticks:
    mov voryael_pit_ticks(%rip), %r11
    jmp .Lquery
.Lboundary:
    addq $1, %gs:584
.Lslow:
    mov 16(%rsp), %r11
    pushq $0
    pushq $256
    jmp isr_common
.section .note.GNU-stack,"",@progbits

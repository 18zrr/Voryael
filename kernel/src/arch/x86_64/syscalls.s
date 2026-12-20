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
    mov %rsp, %gs:32
    mov %gs:8, %rsp
    pushq $0x1b
    pushq %gs:32
    push %r11
    pushq $0x23
    push %rcx
    # Read-only native queries never execute a Rust instruction or touch
    # vector state. No user pointer or other register is consumed. The
    # process launcher disables this gate for ELF and brokered services.
    cmpq $0, %gs:560
    je .Lslow
    test %rax, %rax
    jz .Lversion
    cmp $4, %rax
    je .Lticks
    cmp $17, %rax
    jne .Lslow
    mov voryael_native_pid(%rip), %eax
    jmp .Lquery
.Lticks:
    mov voryael_pit_ticks(%rip), %rax
    jmp .Lquery
.Lversion:
    mov $1, %eax
.Lquery:
    # Use the hardware IRET frame, including the original user RFLAGS.
    # R11 is a syscall clobber. Reject non-user canonical addresses via
    # the ordinary trap validator before attempting the return.
    mov %gs:32, %r11
    or %rcx, %r11
    shr $47, %r11
    jnz .Lslow
    incq %gs:568
    mov 16(%rsp), %r11
    swapgs
    iretq
.Lslow:
    pushq $0
    pushq $256
    jmp isr_common
.section .note.GNU-stack,"",@progbits

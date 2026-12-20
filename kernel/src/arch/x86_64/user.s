# Offsets are those of cpu::Local. GS always addresses this CPU while in
# kernel Rust; IA32_KERNEL_GS_BASE holds it while user code runs.
.section .rodata
.balign 64
.Lclean_fx:
    .word 0x037f
    .zero 22
    .long 0x1f80
    .zero 804

.section .text
.global native_gdt
native_gdt:
    lgdt (%rdi)
    pushq $8
    lea .Lnew_cs(%rip), %rax
    push %rax
    lretq
.Lnew_cs:
    mov $16, %eax
    mov %eax, %ds
    mov %eax, %es
    mov %eax, %ss
    mov $0x28, %eax
    ltr %ax
    ret

.global native_enter
native_enter:                       # (rip, rsp, cr3, resume, remote); IF masked
    push %rbp
    push %rbx
    push %r12
    push %r13
    push %r14
    push %r15
    mov %rsp, %gs:16
    mov %cr3, %rax
    mov %rax, %gs:24
    fxsave64 %gs:48
    test %rcx, %rcx
    jz .Lfirst_entry
    mov %rdx, %cr3
    # A broker can wake an AP-affine thread. Dispatch on the saved kernel
    # stack, never using the broker's saved context as scratch stack space.
    # native_finish may return directly to our caller on another broker trap.
    test %r8, %r8
    jz .Lrestore_user
    push %rcx
    mov %rcx, %rdi
    call *%r8
    pop %rcx
.Lrestore_user:
    mov %rcx, %rsp
    mov $0x1b, %eax
    mov %eax, %ds
    mov %eax, %es
    mov %gs:40, %eax
    test %eax, %eax
    jz 1f
    xor %edx, %edx
    xrstor64 (%rsp)
    jmp 2f
1:  fxrstor64 (%rsp)
2:  addq $832, %rsp
    swapgs
    jmp isr_restore
.Lfirst_entry:
    pushq $0x1b
    push %rsi
    pushq $0x202
    pushq $0x23
    push %rdi
    mov %rdx, %cr3
    mov %gs:40, %eax
    test %eax, %eax
    jz 1f
    xor %edx, %edx
    xrstor64 .Lclean_fx(%rip)
    jmp 2f
1:  fxrstor64 .Lclean_fx(%rip)
2:
    mov $0x1b, %eax
    mov %eax, %ds
    mov %eax, %es
    xor %eax, %eax
    xor %ebx, %ebx
    xor %ecx, %ecx
    xor %edx, %edx
    xor %esi, %esi
    xor %edi, %edi
    xor %ebp, %ebp
    xor %r8d, %r8d
    xor %r9d, %r9d
    xor %r10d, %r10d
    xor %r11d, %r11d
    xor %r12d, %r12d
    xor %r13d, %r13d
    xor %r14d, %r14d
    xor %r15d, %r15d
    swapgs
    iretq

.global native_finish
native_finish:                      # (status); no live kernel guards
    cli
    cld
    mov %gs:24, %rax
    mov %rax, %cr3
    mov %gs:16, %rsp
    fxrstor64 %gs:48
    mov $16, %eax
    mov %eax, %ds
    mov %eax, %es
    mov %rdi, %rax
    pop %r15
    pop %r14
    pop %r13
    pop %r12
    pop %rbx
    pop %rbp
    ret
.section .note.GNU-stack,"",@progbits

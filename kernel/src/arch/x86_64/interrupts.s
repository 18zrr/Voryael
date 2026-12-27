# x86_64 interrupt stubs for Voryael.
# Each stub pushes (error_code, vector) and jumps to the common handler so the
# Rust handler sees a uniform InterruptFrame.

.section .text
.code64

.extern rust_interrupt_handler

.macro ISR_NOERR num
    .global isr\num
    .type isr\num, @function
isr\num:
    pushq $0
    pushq $\num
    jmp isr_common
.endm

.macro ISR_ERR num
    .global isr\num
    .type isr\num, @function
isr\num:
    pushq $\num
    jmp isr_common
.endm

# Exceptions 0-31 (error codes on 8, 10-14, 17, 21, 29, 30).
ISR_NOERR 0
ISR_NOERR 1
ISR_NOERR 2
ISR_NOERR 3
ISR_NOERR 4
ISR_NOERR 5
ISR_NOERR 6
ISR_NOERR 7
ISR_ERR 8
ISR_NOERR 9
ISR_ERR 10
ISR_ERR 11
ISR_ERR 12
ISR_ERR 13
ISR_ERR 14
ISR_NOERR 15
ISR_NOERR 16
ISR_ERR 17
ISR_NOERR 18
ISR_NOERR 19
ISR_NOERR 20
ISR_ERR 21
ISR_NOERR 22
ISR_NOERR 23
ISR_NOERR 24
ISR_NOERR 25
ISR_NOERR 26
ISR_NOERR 27
ISR_NOERR 28
ISR_ERR 29
ISR_ERR 30
ISR_NOERR 31

# PIC IRQs 0-15 mapped to vectors 32-47.
ISR_NOERR 32
ISR_NOERR 33
ISR_NOERR 34
ISR_NOERR 35
ISR_NOERR 36
ISR_NOERR 37
ISR_NOERR 38
ISR_NOERR 39
ISR_NOERR 40
ISR_NOERR 41
ISR_NOERR 42
ISR_NOERR 43
ISR_NOERR 44
ISR_NOERR 45
ISR_NOERR 46
ISR_NOERR 47
ISR_NOERR 80
ISR_NOERR 81
ISR_NOERR 82
ISR_NOERR 83
ISR_NOERR 240
ISR_NOERR 241
ISR_NOERR 242
ISR_NOERR 243
ISR_NOERR 244
ISR_NOERR 255

# Enter on Limine's AP stack; use the BSP root containing the guarded
# worker stacks before jumping onto one. User slices install their own CR3.
.global worker_entry
worker_entry:
    cli
    cld
    mov %cr0,%rax
    and $-13,%rax
    or $0x22,%rax
    mov %rax,%cr0
    mov core_root(%rip), %rax
    mov %rax, %cr3
    mov 24(%rdi), %rsp
    xor %ebp, %ebp
    mov %cr4,%rax
    or $0x600,%rax
    mov %rax,%cr4
    fninit
    ldmxcsr kernel_mxcsr(%rip)
    call worker_start
    ud2

.global isr_common
.type isr_common, @function
isr_common:
    pushq %r15
    pushq %r14
    pushq %r13
    pushq %r12
    pushq %r11
    pushq %r10
    pushq %r9
    pushq %r8
    pushq %rbp
    pushq %rdi
    pushq %rsi
    pushq %rdx
    pushq %rcx
    pushq %rbx
    pushq %rax

    movq %rsp, %rdi
    # User code may have set DF and may have live SIMD registers. Its
    # privilege-transition frame comes from the aligned TSS ring-0 stack.
    cld
    testb $3, 144(%rsp)
    jz .Lkernel_interrupt
    # SYSCALL already exchanged GS and FMASK cleared AC. For hardware
    # gates only clear AC when set by the interrupted user. RFLAGS starts
    # at byte 152; AC is bit 18. Do not require CLAC on older CPUs.
    cmpq $256, 120(%rsp)
    je 1f
    swapgs
    testb $4, 154(%rsp)
    jz 1f
    pushfq
    andq $-262145, (%rsp)
    popfq
1:  subq $832, %rsp
    mov %gs:40, %eax
    test %eax, %eax
    jz 2f
    # XSAVE does not zero the reserved header bits checked by XRSTOR.
    xor %edx, %edx
    .irp off,512,520,528,536,544,552,560,568
    movq %rdx, \off(%rsp)
    .endr
    test $4, %eax
    jz .Lsave_sse
    # cpu::xstate validated the standard 576:256 YMM_Hi128 layout and
    # enabled exactly x87, SSE and AVX. Write every component, including
    # initial state. The resulting image is also valid for XRSTOR on a
    # different CPU after a broker stop, migration, clone or signal.
    fxsave64 (%rsp)
    .irp n,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15
    vextractf128 $1, %ymm\n, 576+16*\n(%rsp)
    .endr
    movq $7, 512(%rsp)
    vzeroall
    jmp 3f
.Lsave_sse:
    xsave64 (%rsp)
    jmp 3f
2:  fxsave64 (%rsp)
    # Reset the complete x87 environment, MXCSR and all low XMMs.
    # The full caller image above remains untouched.
3:  fxrstor64 kernel_clean_fx(%rip)
    mov %rsp, %rsi
    call rust_user_interrupt_handler
    mov %gs:40, %eax
    test %eax, %eax
    jz 4f
    # A newly prepared context can have an empty XSTATE_BV. XRSTOR
    # supplies architectural initial state for any absent components.
    cmp $7, %eax
    jne .Lrestore_xsave
    cmpq $7, 512(%rsp)
    jne .Lrestore_xsave
    fxrstor64 (%rsp)
    .irp n,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15
    vinsertf128 $1, 576+16*\n(%rsp), %ymm\n, %ymm\n
    .endr
    jmp 5f
.Lrestore_xsave:
    xor %edx, %edx
    xrstor64 (%rsp)
    jmp 5f
4:  fxrstor64 (%rsp)
5:  addq $832, %rsp
    swapgs
    jmp .Lrestore_interrupt
.Lkernel_interrupt:
    # An IRQ can interrupt any instruction, not just a call boundary.
    # Preserve the interrupted SIMD state and align the Rust call stack.
    # RBX is already saved in the frame and the SysV callee preserves it.
    movq %rsp, %rbx
    andq $-16, %rsp
    subq $512, %rsp
    fxsave64 (%rsp)
    call rust_interrupt_handler
    fxrstor64 (%rsp)
    movq %rbx, %rsp

.Lrestore_interrupt:
.global isr_restore
isr_restore:
    popq %rax
    popq %rbx
    popq %rcx
    popq %rdx
    popq %rsi
    popq %rdi
    popq %rbp
    popq %r8
    popq %r9
    popq %r10
    popq %r11
    popq %r12
    popq %r13
    popq %r14
    popq %r15

    addq $16, %rsp
    iretq

# Optional power registers may trap even after CPUID qualification.
# Only the annotated instructions can return through power_msr_failed.
.global power_read_msr, power_read_instruction
.type power_read_msr, @function
power_read_msr:
    mov %edi, %ecx
power_read_instruction:
    rdmsr
    shl $32, %rdx
    or %rdx, %rax
    mov %rax, (%rsi)
    mov $1, %eax
    ret

.global power_write_request, power_write_instruction, power_msr_failed
.type power_write_request, @function
power_write_request:
    mov $0x774, %ecx
    mov %edi, %eax
    mov %rdi, %rdx
    shr $32, %rdx
power_write_instruction:
    wrmsr
    mov $1, %eax
    ret
power_msr_failed:
    xor %eax, %eax
    ret

# Cooperative context switch:
#   rdi = *mut u64 where the outgoing stack pointer is stored
#   rsi = incoming stack pointer
.global switch_context
.type switch_context, @function
switch_context:
    pushq %rbp
    pushq %rbx
    pushq %r12
    pushq %r13
    pushq %r14
    pushq %r15
    movq %rsp, (%rdi)
    movq %rsi, %rsp
    popq %r15
    popq %r14
    popq %r13
    popq %r12
    popq %rbx
    popq %rbp
    ret

.section .rodata
.balign 64
.global kernel_clean_fx
kernel_clean_fx:
    .word 0x037f
    .zero 22
.global kernel_mxcsr
kernel_mxcsr: .long 0x1f80
    .zero 804
.section .note.GNU-stack,"",@progbits

/* Separate timer preemption from the 4,096-trap dispatch budget. Burn
 * CPU on a dependency chain between samples, without yielding or sleeping.
 * Allow for all four locally scheduled 10 ms quanta on a single loan.
 * The tight-query test measures service independently below one PIT tick. */
static inline void cpu_work(void) {
    unsigned long value = 1;
    for (unsigned i = 0; i < 65536; ++i)
        __asm__ volatile ("imul $17,%0,%0" : "+r"(value) :: "cc");
}

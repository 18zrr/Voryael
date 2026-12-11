/* Call a normal C-ABI entry on the private, SysV-aligned user stack. */
#include "voryael.h"
extern int APP_MAIN(void);
/* Rust is built panic=abort. An unwinder or target-libc fatal error terminates
 * only this app; no host process or signal primitive is linked. */
void rust_eh_personality(void) { zen_exit(1); }
_Noreturn void abort(void) {
  zen_exit(1);
  __builtin_unreachable();
}
_Noreturn void _Unwind_Resume(void *unused) {
  (void)unused;
  abort();
}

void _start(void) { zen_exit(APP_MAIN()); }

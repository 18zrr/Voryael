/* Entry point for static Zenith C and C++ executables. The kernel initializes
 * the main thread's stack, TLS and BSS before invoking this function. */
#include <stdlib.h>

extern void __libc_init_array(void);
extern int main(int, char **);
void *__dso_handle = &__dso_handle;

void _start(void)
{
    char *argv[] = { NULL };
    __libc_init_array();
    exit(main(0, argv));
}

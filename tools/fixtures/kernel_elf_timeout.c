/* Raw ELF compatibility calls. A poll timeout later than the launch limit
 * must not defer termination or publish a successful return. */
#include "zenith.h"

void _start(void) {
    static const char message[] = "ELF: timeout during empty poll\n";
    zen_call3(1, 1, (unsigned long)message, sizeof message - 1);
    zen_call3(7, 0, 0, 2000);
    zen_call(231, 9, 0);
    __builtin_unreachable();
}

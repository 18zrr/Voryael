/* External SDK sample. Requires no runtime, implicit filesystem or network. */
#include "voryael.h"

int sample_main(void) {
  if (zen_abi_version() != VORYAEL_ABI_VERSION || zen_call(17, 0, 0) <= 0)
    return 1;
  if (vor_documents() != 0 || vor_save(0, "x", 1) != -13 ||
      zen_call(50, 0, 0) != -13 || zen_call(80, 0, 0) != -13)
    return 2;
  char arg[3];
  if (vor_args(arg, sizeof(arg), 0) == 3 && arg[0] == 't' && arg[1] == 't' &&
      arg[2] == 'y') {
    zen_write("Type a key: ", 12);
    long k = vor_tty_key();
    if (k < 0 || k > 127)
      return 3;
    char reply[2] = {(char)k, '\n'};
    if (zen_write(reply, 2) != 2)
      return 3;
  }
  static const char message[] = "SDK v1: private process; grants denied\n";
  return zen_write(message, sizeof(message) - 1) != sizeof(message) - 1;
}

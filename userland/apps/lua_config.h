#include "voryael.h"
#define lua_writestring(s, l) app_write(s, l)
#define lua_writeline() app_write("\n", 1)
#define lua_writestringerror(s, p) ((void)0)
#define lua_getlocaledecpoint() '.'
#define l_randomizePivot() (~0u)
static inline void app_write(const char *s, unsigned long len) {
  while (len) {
    unsigned long n = len > 4096 ? 4096 : len;
    if (zen_write(s, n) != (long)n)
      zen_exit(1);
    s += n;
    len -= n;
  }
}

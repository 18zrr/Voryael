#include "voryael.h"
#include <stddef.h>

/* A script has exactly one immutable input snapshot. */
static char source[32769];
static long read_source(void) {
  long offset = 0;
  while ((size_t)offset < sizeof(source)) {
    size_t space = sizeof(source) - offset;
    long n =
        zen_document_read(source + offset, space < 4096 ? space : 4096, offset);
    if (n == 0)
      return offset;
    if (n < 0)
      return -1;
    offset += n;
  }
  return -1;
}
